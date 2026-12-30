//! Automação do Cloudflare Tunnel (ingress) e DNS (CNAME).
//! Requer túnel gerenciado remotamente (criado no painel Zero Trust).

use crate::{
    config::{CloudflareConfig, Config},
    crypto::SecretBox,
    repo,
};
use anyhow::{bail, Context, Result};
use serde::Serialize;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use std::sync::{Arc, RwLock};

fn api() -> String {
    #[cfg(debug_assertions)]
    if let Ok(u) = std::env::var("RUSTBERTH_TEST_CLOUDFLARE") {
        return u;
    }
    "https://api.cloudflare.com/client/v4".into()
}

const SETTING: &str = "cloudflare";

/// Conexão em uso. A do painel vale mais que a do rustberth.toml.
#[derive(Clone)]
pub struct Slot {
    db: SqlitePool,
    secrets: SecretBox,
    http: reqwest::Client,
    file: Option<CloudflareConfig>,
    now: Arc<RwLock<Option<Cloudflare>>>,
}

#[derive(Debug, Serialize)]
pub struct Tunnel {
    pub id: String,
    pub name: String,
    pub status: String,
    /// Túnel com `config.yml` local ignora a API.
    pub remote: bool,
}

#[derive(Debug, Serialize)]
pub struct Account {
    pub id: String,
    pub name: String,
    pub tunnels: Vec<Tunnel>,
}

impl Slot {
    pub async fn load(db: &SqlitePool, secrets: &SecretBox, cfg: &Config, http: reqwest::Client) -> Result<Self> {
        let slot = Self { db: db.clone(), secrets: secrets.clone(), http, file: cfg.cloudflare.clone(), now: Default::default() };
        let saved = match repo::get_setting(db, SETTING).await? {
            Some(enc) => Some(serde_json::from_str(&secrets.decrypt(&enc)?)?),
            None => slot.file.clone(),
        };
        slot.set(saved);
        Ok(slot)
    }

    fn set(&self, c: Option<CloudflareConfig>) {
        *self.now.write().unwrap() = c.map(|c| Cloudflare::new(c, self.http.clone()));
    }

    pub fn current(&self) -> Option<Cloudflare> {
        self.now.read().unwrap().clone()
    }

    /// A conexão vem do rustberth.toml?
    pub async fn from_file(&self) -> bool {
        self.file.is_some() && matches!(repo::get_setting(&self.db, SETTING).await, Ok(None))
    }

    /// Contas e túneis que o token enxerga.
    pub async fn discover(&self, api_token: &str) -> Result<Vec<Account>> {
        let cf = Cloudflare::new(
            CloudflareConfig { api_token: api_token.into(), account_id: String::new(), tunnel_id: String::new() },
            self.http.clone(),
        );
        let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
        let mut out = vec![];
        for a in cf.call(reqwest::Method::GET, "/accounts?per_page=50", None).await?.as_array().into_iter().flatten() {
            let id = text(&a["id"]);
            let list = cf.call(reqwest::Method::GET, &format!("/accounts/{id}/cfd_tunnel?is_deleted=false&per_page=100"), None).await?;
            let tunnels = list.as_array().into_iter().flatten().map(|t| Tunnel {
                id: text(&t["id"]),
                name: text(&t["name"]),
                status: text(&t["status"]),
                remote: t["config_src"] == "cloudflare" || t["remote_config"] == true,
            });
            out.push(Account { name: text(&a["name"]), tunnels: tunnels.collect(), id });
        }
        Ok(out)
    }

    /// Confere o acesso ao túnel e guarda cifrado.
    pub async fn connect(&self, c: CloudflareConfig) -> Result<()> {
        let cf = Cloudflare::new(c.clone(), self.http.clone());
        cf.get_ingress().await.context("não consegui ler a configuração do túnel")?;
        repo::set_setting(&self.db, SETTING, Some(&self.secrets.encrypt(&serde_json::to_string(&c)?)?)).await?;
        self.set(Some(c));
        Ok(())
    }

    /// Esquece a conexão do painel. As rotas já publicadas continuam na Cloudflare.
    pub async fn disconnect(&self) -> Result<()> {
        repo::set_setting(&self.db, SETTING, None).await?;
        self.set(self.file.clone());
        Ok(())
    }
}

#[derive(Clone)]
pub struct Cloudflare {
    cfg: CloudflareConfig,
    http: reqwest::Client,
    /// O ingress é lido, alterado e gravado inteiro: uma mudança por vez.
    ingress: std::sync::Arc<tokio::sync::Mutex<()>>,
}

impl Cloudflare {
    pub fn new(cfg: CloudflareConfig, http: reqwest::Client) -> Self {
        Self { cfg, http, ingress: Default::default() }
    }

    async fn call(&self, method: reqwest::Method, path: &str, body: Option<Value>) -> Result<Value> {
        let mut req = self.http.request(method, format!("{}{path}", api())).bearer_auth(&self.cfg.api_token);
        if let Some(b) = body {
            req = req.json(&b);
        }
        let v: Value = req.send().await?.json().await.context("resposta inválida da Cloudflare")?;
        if v.get("success").and_then(|s| s.as_bool()) != Some(true) {
            let errors: Vec<&str> = v["errors"].as_array().into_iter().flatten().filter_map(|e| e["message"].as_str()).collect();
            bail!("a Cloudflare recusou: {}", if errors.is_empty() { "sem detalhes".into() } else { errors.join("; ") });
        }
        Ok(v["result"].clone())
    }

    pub fn ids(&self) -> (&str, &str) {
        (&self.cfg.account_id, &self.cfg.tunnel_id)
    }

    fn tunnel_cname(&self) -> String {
        format!("{}.cfargotunnel.com", self.cfg.tunnel_id)
    }

    async fn get_ingress(&self) -> Result<(Value, Vec<Value>)> {
        let path = format!("/accounts/{}/cfd_tunnel/{}/configurations", self.cfg.account_id, self.cfg.tunnel_id);
        let result = self.call(reqwest::Method::GET, &path, None).await?;
        let config = result.get("config").cloned().unwrap_or_else(|| json!({}));
        let ingress = config.get("ingress").and_then(|i| i.as_array()).cloned().unwrap_or_default();
        Ok((config, ingress))
    }

    async fn put_ingress(&self, mut config: Value, ingress: Vec<Value>) -> Result<()> {
        config["ingress"] = Value::Array(normalize(ingress));
        let path = format!("/accounts/{}/cfd_tunnel/{}/configurations", self.cfg.account_id, self.cfg.tunnel_id);
        self.call(reqwest::Method::PUT, &path, Some(json!({ "config": config }))).await?;
        Ok(())
    }

    async fn zone_id_for(&self, hostname: &str) -> Result<String> {
        // tenta app.cliente.com.br → cliente.com.br → com.br
        let labels: Vec<&str> = hostname.split('.').collect();
        for i in 0..labels.len().saturating_sub(1) {
            let candidate = labels[i..].join(".");
            let r = self
                .call(reqwest::Method::GET, &format!("/zones?name={candidate}"), None)
                .await?;
            if let Some(id) = r.as_array().and_then(|a| a.first()).and_then(|z| z["id"].as_str()) {
                return Ok(id.to_string());
            }
        }
        bail!("nenhuma zona da conta corresponde a {hostname}")
    }

    /// Aponta `hostname` para `127.0.0.1:<port>` (ingress + CNAME).
    pub async fn publish(&self, hostname: &str, port: u16) -> Result<()> {
        let _one = self.ingress.lock().await;
        let (config, mut ingress) = self.get_ingress().await?;
        let service = format!("http://127.0.0.1:{port}");
        ingress.retain(|r| r.get("hostname").and_then(|h| h.as_str()) != Some(hostname));
        ingress.insert(0, json!({ "hostname": hostname, "service": service }));
        self.put_ingress(config, ingress).await?;

        let zone = self.zone_id_for(hostname).await?;
        let existing = self
            .call(reqwest::Method::GET, &format!("/zones/{zone}/dns_records?type=CNAME&name={hostname}"), None)
            .await?;
        let record = json!({
            "type": "CNAME", "name": hostname, "content": self.tunnel_cname(),
            "proxied": true, "comment": "gerenciado pelo RustBerth"
        });
        match existing.as_array().and_then(|a| a.first()).and_then(|r| r["id"].as_str()) {
            Some(id) => {
                self.call(reqwest::Method::PUT, &format!("/zones/{zone}/dns_records/{id}"), Some(record)).await?;
            }
            None => {
                self.call(reqwest::Method::POST, &format!("/zones/{zone}/dns_records"), Some(record)).await?;
            }
        }
        Ok(())
    }

    /// Remove a regra de ingress e o CNAME (só se o CNAME apontar para este túnel).
    pub async fn unpublish(&self, hostname: &str) -> Result<()> {
        let _one = self.ingress.lock().await;
        let (config, mut ingress) = self.get_ingress().await?;
        ingress.retain(|r| r.get("hostname").and_then(|h| h.as_str()) != Some(hostname));
        self.put_ingress(config, ingress).await?;

        let zone = self.zone_id_for(hostname).await?;
        let existing = self
            .call(reqwest::Method::GET, &format!("/zones/{zone}/dns_records?type=CNAME&name={hostname}"), None)
            .await?;
        if let Some(rec) = existing.as_array().and_then(|a| a.first()) {
            if rec["content"].as_str() == Some(&self.tunnel_cname()) {
                let id = rec["id"].as_str().unwrap_or_default();
                self.call(reqwest::Method::DELETE, &format!("/zones/{zone}/dns_records/{id}"), None).await?;
            }
        }
        Ok(())
    }
}

/// Garante exatamente uma regra catch-all `http_status:404`, sempre no final.
fn normalize(mut ingress: Vec<Value>) -> Vec<Value> {
    ingress.retain(|r| r.get("hostname").is_some());
    ingress.push(json!({ "service": "http_status:404" }));
    ingress
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catch_all_fica_no_fim() {
        let v = normalize(vec![
            json!({"service": "http_status:404"}),
            json!({"hostname": "a.x.com", "service": "http://127.0.0.1:1"}),
        ]);
        assert_eq!(v.len(), 2);
        assert_eq!(v[1]["service"], "http_status:404");
    }
}
