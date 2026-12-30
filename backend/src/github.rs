//! Integração com o GitHub: conexão por GitHub App, webhook, repositórios, status e comentários.
//!
//! O App é criado pelo painel (fluxo de manifest): cada instalação do RustBerth tem o seu, com
//! acesso só aos repositórios escolhidos. As credenciais ficam cifradas no banco. O token fixo
//! do rustberth.toml continua valendo para quem não conectar o App.

use crate::{config::GithubConfig, crypto::SecretBox, repo};
use anyhow::{anyhow, bail, Context, Result};
use base64::{
    engine::general_purpose::{STANDARD as B64, URL_SAFE_NO_PAD as B64URL},
    Engine,
};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::Sha256;
use sqlx::SqlitePool;
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

const APP_KEY: &str = "github_app";
const STATE_TTL: Duration = Duration::from_secs(3600);

/// Valida `X-Hub-Signature-256: sha256=<hex>` em tempo constante.
pub fn verify_signature(secret: &str, body: &[u8], header: Option<&str>) -> bool {
    if secret.is_empty() {
        return false;
    }
    let Some(sig) = header.and_then(|h| h.strip_prefix("sha256=")) else { return false };
    let Ok(expected) = hex::decode(sig) else { return false };
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("hmac aceita qualquer chave");
    mac.update(body);
    mac.verify_slice(&expected).is_ok()
}

/// `https://github.com/dono/nome.git`, `git@github.com:dono/nome` → `dono/nome`.
pub fn repo_full_name(url: &str) -> Option<String> {
    let s = url.trim().trim_end_matches('/').trim_end_matches(".git");
    let path = match s.split_once("://") {
        Some((_, rest)) => rest.split_once('/')?.1,
        None => s.split_once(':').map_or(s, |(_, p)| p),
    };
    let mut parts = path.rsplit('/');
    let (name, owner) = (parts.next()?, parts.next()?);
    (!name.is_empty() && !owner.is_empty()).then(|| format!("{owner}/{name}"))
}

// ---------------------------------------------------------------- eventos

#[derive(Debug, Deserialize)]
pub struct PushEvent {
    #[serde(rename = "ref")]
    pub git_ref: String,
    pub after: String,
    pub deleted: Option<bool>,
    pub repository: RepoRef,
}

#[derive(Debug, Deserialize)]
pub struct RepoRef {
    pub full_name: String,
}

impl PushEvent {
    pub fn branch(&self) -> Option<&str> {
        self.git_ref.strip_prefix("refs/heads/")
    }
}

#[derive(Debug, Deserialize)]
pub struct PullRequestEvent {
    pub action: String,
    pub number: i64,
    pub pull_request: PullRequest,
    pub repository: RepoRef,
}

#[derive(Debug, Deserialize)]
pub struct PullRequest {
    pub head: PrHead,
}

#[derive(Debug, Deserialize)]
pub struct PrHead {
    #[serde(rename = "ref")]
    pub branch: String,
    pub sha: String,
    /// `null` quando o fork foi apagado.
    pub repo: Option<RepoRef>,
}

impl PullRequestEvent {
    /// PR vindo de outro repositório: o código é de terceiros.
    pub fn from_fork(&self) -> bool {
        self.pull_request.head.repo.as_ref().is_none_or(|r| !r.full_name.eq_ignore_ascii_case(&self.repository.full_name))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepoSummary {
    pub full_name: String,
    pub clone_url: String,
    pub default_branch: String,
    pub private: bool,
    pub pushed_at: Option<String>,
    /// Projetos deste servidor que já usam o repositório.
    #[serde(default)]
    pub projects: Vec<String>,
}

// ---------------------------------------------------------------- cliente

/// Credenciais devolvidas pelo GitHub ao criar o App.
#[derive(Clone, Serialize, Deserialize)]
pub struct AppCreds {
    pub id: i64,
    pub slug: String,
    pub html_url: String,
    pub pem: String,
    #[serde(default)]
    pub webhook_secret: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Installation {
    pub id: i64,
    pub account: Account,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub repository_selection: String,
    pub suspended_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Account {
    pub login: String,
}

/// Erro com um próximo passo para a pessoa.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct Friendly(pub String);

pub struct GitHub {
    http: reqwest::Client,
    db: SqlitePool,
    secrets: SecretBox,
    cfg: Option<GithubConfig>,
    api: String,
    web: String,
    tokens: Mutex<HashMap<i64, (String, Instant)>>,
    installs: Mutex<Option<(Vec<Installation>, Instant)>>,
    /// `state` do fluxo de conexão → (origem do painel, criado em)
    states: Mutex<HashMap<String, (String, Instant)>>,
}

impl GitHub {
    pub fn new(http: reqwest::Client, db: SqlitePool, secrets: SecretBox, cfg: Option<GithubConfig>) -> Self {
        let pick = |v: Option<String>, def: &str| v.map(|u| u.trim_end_matches('/').to_string()).unwrap_or_else(|| def.into());
        let api = pick(cfg.as_ref().and_then(|c| c.api_url.clone()), "https://api.github.com");
        let web = pick(cfg.as_ref().and_then(|c| c.web_url.clone()), "https://github.com");
        Self {
            http,
            db,
            secrets,
            cfg,
            api,
            web,
            tokens: Mutex::default(),
            installs: Mutex::default(),
            states: Mutex::default(),
        }
    }

    pub fn has_fixed_token(&self) -> bool {
        self.fixed_token().is_some()
    }

    fn fixed_token(&self) -> Option<String> {
        self.cfg.as_ref().and_then(|c| c.token.clone()).filter(|t| !t.is_empty())
    }

    pub async fn app(&self) -> Result<Option<AppCreds>> {
        let Some(enc) = repo::get_setting(&self.db, APP_KEY).await? else { return Ok(None) };
        Ok(Some(serde_json::from_str(&self.secrets.decrypt(&enc)?)?))
    }

    /// Segredos aceitos no webhook: o do App e o do rustberth.toml.
    pub async fn webhook_secrets(&self) -> Result<Vec<String>> {
        let mut out: Vec<String> = self.app().await?.and_then(|a| a.webhook_secret).into_iter().collect();
        out.extend(self.cfg.as_ref().map(|c| c.webhook_secret.clone()));
        out.retain(|s| !s.is_empty());
        Ok(out)
    }

    async fn call(&self, method: reqwest::Method, path: &str, token: &str, body: Option<Value>) -> Result<Value> {
        let mut req = self
            .http
            .request(method, format!("{}{path}", self.api))
            .bearer_auth(token)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .timeout(Duration::from_secs(20));
        if let Some(b) = body {
            req = req.json(&b);
        }
        let resp = req.send().await.map_err(|e| Friendly(format!("não consegui falar com o GitHub: {}", e.without_url())))?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if status.is_success() {
            return Ok(value);
        }
        let msg = value["message"].as_str().unwrap_or("sem detalhes").to_string();
        Err(Friendly(match status.as_u16() {
            401 => "o GitHub recusou a credencial (expirada ou revogada). Reconecte em Configurações › GitHub".into(),
            403 if msg.to_lowercase().contains("rate limit") => "limite de chamadas do GitHub atingido. Tente de novo em alguns minutos".into(),
            403 => format!("o GitHub negou o acesso ({msg}). Confira as permissões do App ou do token e se a organização já aprovou o acesso"),
            404 => format!("o GitHub não encontrou o recurso, ou esta conexão não tem acesso a ele ({path})"),
            s => format!("o GitHub respondeu {s}: {msg}"),
        })
        .into())
    }

    // ------------------------------------------------------------ conexão

    /// Dados do formulário que o painel envia ao GitHub para criar o App.
    /// `origin` é o endereço por onde a pessoa abriu o painel; `public` é o da internet.
    pub fn start_connect(&self, origin: &str, public: Option<&str>, org: Option<&str>) -> Value {
        let state = crate::config::random_token();
        {
            let mut st = self.states.lock().unwrap();
            st.retain(|_, (_, t)| t.elapsed() < STATE_TTL);
            st.insert(state.clone(), (origin.to_string(), Instant::now()));
        }
        let mut manifest = json!({
            // o nome é único no GitHub inteiro
            "name": format!("RustBerth {}", &state[..6]),
            "url": public.unwrap_or(origin),
            "redirect_url": format!("{origin}/api/github/callback"),
            "setup_url": format!("{origin}/api/github/installed"),
            "setup_on_update": true,
            "public": false,
            "default_permissions": { "contents": "read", "metadata": "read", "pull_requests": "write", "statuses": "write" },
        });
        if let Some(p) = public {
            manifest["hook_attributes"] = json!({ "url": format!("{p}/webhooks/github"), "active": true });
            manifest["default_events"] = json!(["push", "pull_request"]);
        }
        let path = match org {
            Some(o) => format!("/organizations/{o}/settings/apps/new"),
            None => "/settings/apps/new".into(),
        };
        json!({ "action": format!("{}{path}?state={state}", self.web), "manifest": manifest.to_string(), "webhook": public.is_some() })
    }

    /// Volta do GitHub: troca o código pelas credenciais. Devolve para onde mandar a pessoa.
    pub async fn finish_connect(&self, code: &str, state: &str) -> Result<String> {
        let found = self.states.lock().unwrap().remove(state);
        if !found.is_some_and(|(_, t)| t.elapsed() < STATE_TTL) {
            bail!(Friendly("o pedido de conexão expirou. Comece de novo em Configurações › GitHub".into()));
        }
        if !code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') || code.is_empty() {
            bail!(Friendly("código de conexão inválido".into()));
        }
        let resp = self
            .http
            .post(format!("{}/app-manifests/{code}/conversions", self.api))
            .header("Accept", "application/vnd.github+json")
            .timeout(Duration::from_secs(20))
            .send()
            .await
            .map_err(|e| Friendly(format!("não consegui falar com o GitHub: {}", e.without_url())))?;
        if !resp.status().is_success() {
            bail!(Friendly(format!("o GitHub não confirmou a criação do App ({}). Comece de novo em Configurações › GitHub", resp.status())));
        }
        let creds: AppCreds = resp.json().await.context("resposta inesperada do GitHub")?;
        jwt(&creds, chrono::Utc::now().timestamp())?; // a chave precisa funcionar antes de ser guardada
        let enc = self.secrets.encrypt(&serde_json::to_string(&creds)?)?;
        repo::set_setting(&self.db, APP_KEY, Some(&enc)).await?;
        self.forget();
        Ok(format!("{}/installations/new", creds.html_url))
    }

    /// Desconecta: revoga o acesso no GitHub e apaga as credenciais. Projetos e deploys ficam.
    /// Devolve o que não deu para revogar.
    pub async fn disconnect(&self) -> Result<Vec<String>> {
        let mut pending = vec![];
        if let Some(app) = self.app().await? {
            let revoked = async {
                let token = jwt(&app, chrono::Utc::now().timestamp())?;
                for i in self.fetch_installations(&token).await? {
                    self.call(reqwest::Method::DELETE, &format!("/app/installations/{}", i.id), &token, None).await?;
                }
                anyhow::Ok(())
            };
            if let Err(e) = revoked.await {
                pending.push(format!("não consegui revogar no GitHub ({e:#}). Remova o App em {}", app.html_url));
            }
        }
        repo::set_setting(&self.db, APP_KEY, None).await?;
        self.forget();
        Ok(pending)
    }

    /// Esquece o que está em memória (mudou a instalação do App).
    pub fn forget(&self) {
        self.tokens.lock().unwrap().clear();
        *self.installs.lock().unwrap() = None;
    }

    async fn fetch_installations(&self, jwt: &str) -> Result<Vec<Installation>> {
        let v = self.call(reqwest::Method::GET, "/app/installations?per_page=100", jwt, None).await?;
        Ok(serde_json::from_value(v)?)
    }

    pub async fn installations(&self) -> Result<Vec<Installation>> {
        if let Some((list, at)) = self.installs.lock().unwrap().as_ref() {
            if at.elapsed() < Duration::from_secs(60) {
                return Ok(list.clone());
            }
        }
        let Some(app) = self.app().await? else { return Ok(vec![]) };
        let list = self.fetch_installations(&jwt(&app, chrono::Utc::now().timestamp())?).await?;
        *self.installs.lock().unwrap() = Some((list.clone(), Instant::now()));
        Ok(list)
    }

    /// Token da instalação (vale 1 hora no GitHub; renovado com folga).
    async fn installation_token(&self, id: i64) -> Result<String> {
        if let Some((t, at)) = self.tokens.lock().unwrap().get(&id) {
            if at.elapsed() < Duration::from_secs(50 * 60) {
                return Ok(t.clone());
            }
        }
        let app = self.app().await?.ok_or_else(|| anyhow!("GitHub não conectado"))?;
        let jwt = jwt(&app, chrono::Utc::now().timestamp())?;
        let v = self.call(reqwest::Method::POST, &format!("/app/installations/{id}/access_tokens"), &jwt, None).await?;
        let token = v["token"].as_str().context("resposta sem token")?.to_string();
        self.tokens.lock().unwrap().insert(id, (token.clone(), Instant::now()));
        Ok(token)
    }

    /// Credencial para um repositório: a do App instalado na conta dona, senão o token fixo.
    /// `None` = tentar sem credencial (repositório público).
    pub async fn token_for(&self, repo_url: &str) -> Result<Option<String>> {
        if let Some((owner, _)) = repo_full_name(repo_url).as_deref().and_then(|n| n.split_once('/')) {
            let found = self.installations().await?.into_iter().find(|i| i.account.login.eq_ignore_ascii_case(owner));
            if let Some(i) = found {
                if i.suspended_at.is_some() {
                    bail!(Friendly(format!("o acesso do RustBerth a {owner} está suspenso no GitHub. Reative em {}", i.html_url)));
                }
                return Ok(Some(self.installation_token(i.id).await?));
            }
        }
        Ok(self.fixed_token())
    }

    // ------------------------------------------------------------ repositórios

    pub async fn list_repos(&self) -> Result<Vec<RepoSummary>> {
        let mut out: Vec<RepoSummary> = vec![];
        let connected = self.app().await?.is_some();
        if connected {
            for i in self.installations().await?.into_iter().filter(|i| i.suspended_at.is_none()) {
                let token = self.installation_token(i.id).await?;
                for page in 1..=10 {
                    let v = self
                        .call(reqwest::Method::GET, &format!("/installation/repositories?per_page=100&page={page}"), &token, None)
                        .await?;
                    let list: Vec<RepoSummary> = serde_json::from_value(v["repositories"].clone())?;
                    let last = list.len() < 100;
                    out.extend(list);
                    if last {
                        break;
                    }
                }
            }
        }
        if let Some(token) = self.fixed_token() {
            for page in 1..=10 {
                let path = format!("/user/repos?per_page=100&sort=pushed&affiliation=owner,collaborator,organization_member&page={page}");
                let list: Vec<RepoSummary> = serde_json::from_value(self.call(reqwest::Method::GET, &path, &token, None).await?)?;
                let last = list.len() < 100;
                out.extend(list);
                if last {
                    break;
                }
            }
        } else if !connected {
            bail!(Friendly("GitHub não configurado".into()));
        }
        out.sort_by(|a, b| a.full_name.cmp(&b.full_name));
        out.dedup_by(|a, b| a.full_name == b.full_name);
        out.sort_by(|a, b| b.pushed_at.cmp(&a.pushed_at));
        Ok(out)
    }

    // ------------------------------------------------------------ status e comentário

    pub async fn set_status(&self, repo_url: &str, sha: &str, state: &str, context: &str, description: &str, link: Option<&str>) -> Result<()> {
        let name = repo_full_name(repo_url).context("repositório sem dono/nome")?;
        let Some(token) = self.token_for(repo_url).await? else { return Ok(()) };
        // limite de 140 caracteres do GitHub
        let description: String = description.chars().take(140).collect();
        let mut body = json!({ "state": state, "context": context, "description": description });
        if let Some(l) = link {
            body["target_url"] = json!(l);
        }
        self.call(reqwest::Method::POST, &format!("/repos/{name}/statuses/{sha}"), &token, Some(body)).await?;
        Ok(())
    }

    /// Cria o comentário ou atualiza o existente. Devolve o id dele.
    pub async fn upsert_comment(&self, repo_url: &str, pr: i64, existing: Option<i64>, body: &str) -> Result<Option<i64>> {
        let name = repo_full_name(repo_url).context("repositório sem dono/nome")?;
        let Some(token) = self.token_for(repo_url).await? else { return Ok(None) };
        let payload = json!({ "body": body });
        if let Some(id) = existing {
            let r = self.call(reqwest::Method::PATCH, &format!("/repos/{name}/issues/comments/{id}"), &token, Some(payload.clone())).await;
            if r.is_ok() {
                return Ok(Some(id));
            }
            // alguém pode ter apagado o comentário: cria outro
        }
        let v = self.call(reqwest::Method::POST, &format!("/repos/{name}/issues/{pr}/comments"), &token, Some(payload)).await?;
        Ok(v["id"].as_i64())
    }
}

/// JWT RS256 do App (validade máxima de 10 minutos no GitHub).
fn jwt(app: &AppCreds, now: i64) -> Result<String> {
    let der: String = app.pem.lines().filter(|l| !l.starts_with("-----")).map(str::trim).collect();
    let der = B64.decode(der).context("chave do App inválida")?;
    let key = ring::signature::RsaKeyPair::from_der(&der)
        .or_else(|_| ring::signature::RsaKeyPair::from_pkcs8(&der))
        .map_err(|e| anyhow!("chave do App inválida: {e}"))?;
    let claims = json!({ "iat": now - 60, "exp": now + 540, "iss": app.id.to_string() });
    let msg = format!("{}.{}", B64URL.encode(r#"{"alg":"RS256","typ":"JWT"}"#), B64URL.encode(claims.to_string()));
    let mut sig = vec![0; key.public().modulus_len()];
    key.sign(&ring::signature::RSA_PKCS1_SHA256, &ring::rand::SystemRandom::new(), msg.as_bytes(), &mut sig)
        .map_err(|_| anyhow!("falha ao assinar o JWT do App"))?;
    Ok(format!("{msg}.{}", B64URL.encode(sig)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assinatura() {
        // exemplo da documentação do GitHub
        let secret = "It's a Secret to Everybody";
        let body = b"Hello, World!";
        let sig = "sha256=757107ea0eb2509fc211221cce984b8a37570b6d7586c22c46f4379c8b043e17";
        assert!(verify_signature(secret, body, Some(sig)));
        assert!(!verify_signature(secret, b"outro", Some(sig)));
        assert!(!verify_signature(secret, body, None));
        assert!(!verify_signature("", body, Some(sig)));
    }

    #[test]
    fn nome_do_repo() {
        for u in ["https://github.com/a/b.git", "git@github.com:a/b.git", "https://github.com/a/b/", "ssh://git@github.com/a/b"] {
            assert_eq!(repo_full_name(u).as_deref(), Some("a/b"), "{u}");
        }
        assert_eq!(repo_full_name("https://github.com/"), None);
    }

    #[test]
    fn pr_de_fork() {
        let ev = |head: Value| -> PullRequestEvent {
            serde_json::from_value(json!({
                "action": "opened", "number": 1, "repository": { "full_name": "a/b" },
                "pull_request": { "head": { "ref": "x", "sha": "1", "repo": head } }
            }))
            .unwrap()
        };
        assert!(!ev(json!({ "full_name": "A/b" })).from_fork());
        assert!(ev(json!({ "full_name": "outro/b" })).from_fork());
        assert!(ev(Value::Null).from_fork());
    }
}
