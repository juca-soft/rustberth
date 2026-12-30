//! Versões novas do RustBerth: consulta às releases do GitHub e pedido de instalação.
//!
//! O serviço não tem permissão para trocar o próprio pacote. Ele só grava um pedido em
//! `/run/rustberth/request.json`; quem baixa, confere e instala é o ajudante (ver `helper`),
//! que decide sozinho qual versão é a oficial.

use crate::{config::Config, helper, repo, settings};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::SqlitePool;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
const EVERY: Duration = Duration::from_secs(6 * 3600);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateConfig {
    /// Repositório com as releases (troque se você mantém um fork).
    pub repo: String,
    pub api_url: String,
}

impl Default for UpdateConfig {
    fn default() -> Self {
        Self { repo: "juca-soft/rustberth".into(), api_url: "https://api.github.com".into() }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub url: String,
    pub published_at: Option<String>,
    /// Instalador deste sistema. `None`: a release não tem pacote para ele.
    #[serde(skip)]
    pub asset: Option<Asset>,
}

#[derive(Debug, Clone)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

/// `v0.3.0` → (0, 3, 0). Versões de teste (`0.3.0-rc1`) não contam.
pub fn parse_version(v: &str) -> Option<(u64, u64, u64)> {
    let mut it = v.trim().trim_start_matches('v').split('.').map(|p| p.parse().ok());
    let r = (it.next()??, it.next()??, it.next()??);
    it.next().is_none().then_some(r)
}

pub fn is_newer(candidate: &str, than: &str) -> bool {
    matches!((parse_version(candidate), parse_version(than)), (Some(a), Some(b)) if a > b)
}

fn asset_name(version: &str) -> String {
    if cfg!(windows) {
        format!("rustberth-{version}-x64.msi")
    } else {
        format!("rustberth_{version}_{}.deb", if cfg!(target_arch = "aarch64") { "arm64" } else { "amd64" })
    }
}

fn parse_release(v: &Value) -> Option<Release> {
    let version = v["tag_name"].as_str()?.trim_start_matches('v').to_string();
    parse_version(&version)?;
    let name = asset_name(&version);
    let asset = v["assets"].as_array().into_iter().flatten().find(|a| a["name"] == name.as_str()).and_then(|a| {
        Some(Asset {
            url: a["browser_download_url"].as_str()?.to_string(),
            // calculado pelo GitHub no envio do arquivo
            sha256: a["digest"].as_str()?.strip_prefix("sha256:")?.to_ascii_lowercase(),
            size: a["size"].as_u64()?,
            name,
        })
    });
    Some(Release {
        version,
        notes: v["body"].as_str().unwrap_or_default().to_string(),
        url: v["html_url"].as_str().unwrap_or_default().to_string(),
        published_at: v["published_at"].as_str().map(str::to_owned),
        asset,
    })
}

/// Última release publicada. `None`: o repositório ainda não tem nenhuma.
pub async fn latest(http: &reqwest::Client, cfg: &UpdateConfig) -> Result<Option<Release>> {
    let r = http
        .get(format!("{}/repos/{}/releases/latest", cfg.api_url.trim_end_matches('/'), cfg.repo))
        .header("accept", "application/vnd.github+json")
        .header("user-agent", "rustberth")
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .context("não consegui falar com o GitHub")?;
    match r.status().as_u16() {
        404 => Ok(None),
        403 | 429 => bail!("o GitHub limitou as consultas deste servidor. Tente de novo em uma hora"),
        200 => Ok(parse_release(&r.json().await.context("resposta inválida do GitHub")?)),
        s => bail!("o GitHub respondeu {s}"),
    }
}

#[derive(Debug, Default, Clone)]
struct Known {
    release: Option<Release>,
    checked_at: Option<String>,
    error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Status {
    pub current: &'static str,
    pub latest: Option<Release>,
    pub available: bool,
    pub checked_at: Option<String>,
    pub error: Option<String>,
    /// O painel consegue instalar? Se não, `manual` diz o que fazer.
    pub can_install: bool,
    pub manual: Option<String>,
    /// Se a versão nova não responder, a anterior volta sozinha? No Windows, ainda não.
    pub can_roll_back: bool,
    /// Última operação do ajudante (em andamento, concluída ou com erro).
    pub last: Option<helper::State>,
}

pub struct Updater {
    http: reqwest::Client,
    cfg: Arc<Config>,
    known: Mutex<Known>,
}

impl Updater {
    pub fn new(cfg: Arc<Config>, http: reqwest::Client) -> Arc<Self> {
        Arc::new(Self { http, cfg, known: Mutex::default() })
    }

    pub async fn check(&self) {
        let r = latest(&self.http, &self.cfg.update).await;
        let mut k = self.known.lock().unwrap();
        k.checked_at = Some(chrono::Utc::now().to_rfc3339());
        match r {
            Ok(release) => {
                k.release = release;
                k.error = None;
            }
            Err(e) => k.error = Some(format!("{e:#}")),
        }
    }

    pub fn status(&self) -> Status {
        let k = self.known.lock().unwrap().clone();
        let available = k.release.as_ref().is_some_and(|r| is_newer(&r.version, CURRENT));
        let manual = match (&k.release, helper::available()) {
            (_, Err(why)) => Some(why),
            (Some(r), Ok(())) if available && r.asset.is_none() => Some("esta versão não tem instalador para este sistema".into()),
            _ => None,
        };
        Status {
            current: CURRENT,
            available,
            latest: k.release,
            checked_at: k.checked_at,
            error: k.error,
            can_install: manual.is_none(),
            manual,
            can_roll_back: cfg!(unix),
            last: helper::state(),
        }
    }

    /// Pede a instalação. `Err` traz o motivo para a pessoa.
    pub async fn install(&self, db: &SqlitePool) -> Result<(), String> {
        let s = self.status();
        if !s.available {
            return Err("não há versão nova para instalar".into());
        }
        if let Some(why) = s.manual {
            return Err(why);
        }
        if s.last.is_some_and(|l| l.running()) {
            return Err("já há uma atualização em andamento".into());
        }
        if repo::has_running_deploys(db).await.unwrap_or(false) {
            return Err("há um deploy em andamento. Espere terminar para atualizar".into());
        }
        helper::request(&helper::Request::Update).map_err(|e| format!("{e:#}"))
    }

    /// Consulta periódica e, se a pessoa ligou, instalação sozinha na hora escolhida.
    pub async fn run(self: Arc<Self>, db: SqlitePool) {
        // o painel acabou de subir: não compete com os projetos voltando
        tokio::time::sleep(Duration::from_secs(20)).await;
        let mut last_check: Option<std::time::Instant> = None;
        loop {
            let s = settings::load(&db, &self.cfg).await.ok();
            if s.as_ref().is_some_and(|s| s.update_check) && last_check.is_none_or(|t| t.elapsed() >= EVERY) {
                self.check().await;
                last_check = Some(std::time::Instant::now());
            }
            if let Some(s) = s.filter(|s| s.auto_update) {
                use chrono::Timelike;
                if chrono::Local::now().hour() == u32::from(s.auto_update_hour) {
                    self.auto(&db).await;
                }
            }
            tokio::time::sleep(Duration::from_secs(300)).await;
        }
    }

    async fn auto(&self, db: &SqlitePool) {
        let s = self.status();
        let Some(r) = s.latest.filter(|_| s.available && s.can_install) else { return };
        // uma versão que já falhou aqui só volta a ser tentada pela pessoa
        if s.last.is_some_and(|l| l.version.as_deref() == Some(&r.version) && l.failed()) {
            return;
        }
        tracing::info!(versao = %r.version, "atualização automática");
        if let Err(e) = self.install(db).await {
            tracing::info!("atualização adiada: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn compara_versoes() {
        assert!(is_newer("v0.10.0", "0.9.9"));
        assert!(!is_newer("0.3.0", "0.3.0"));
        assert!(!is_newer("0.2.9", "0.3.0"));
        assert!(!is_newer("0.4.0-rc1", "0.3.0"));
        assert!(!is_newer("lixo", "0.3.0"));
    }

    #[test]
    fn le_a_release() {
        let name = asset_name("9.0.0");
        let mut v = json!({ "tag_name": "v9.0.0", "body": "notas", "html_url": "u", "published_at": "2026-01-01T00:00:00Z",
            "assets": [{ "name": name, "browser_download_url": "http://x/a", "digest": "sha256:ABCD", "size": 3 }] });
        let a = parse_release(&v).unwrap().asset.unwrap();
        assert_eq!((a.sha256.as_str(), a.size), ("abcd", 3));
        // sem soma publicada, não instala
        v["assets"][0]["digest"] = Value::Null;
        assert!(parse_release(&v).unwrap().asset.is_none());
    }
}
