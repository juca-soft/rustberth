//! Configurações editáveis pelo painel (tabela `settings`). O rustberth.toml é o valor inicial.

use crate::{config::Config, repo};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

pub const DEFAULT_RETENTION_DAYS: u64 = 30;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    /// Endereço do painel na internet, sem barra no fim. Recebe o webhook e aparece nos links.
    pub public_url: Option<String>,
    /// Domínio base dos previews (`cliente.com` → `app-branch.cliente.com`).
    pub preview_domain: Option<String>,
    pub log_retention_days: u64,
}

pub async fn load(db: &SqlitePool, cfg: &Config) -> Result<Settings> {
    Ok(Settings {
        public_url: repo::get_setting(db, "public_url").await?.or_else(|| cfg.public_url.clone()).map(trim_url).filter(|s| !s.is_empty()),
        preview_domain: repo::get_setting(db, "preview_domain").await?,
        log_retention_days: repo::get_setting(db, "log_retention_days")
            .await?
            .and_then(|v| v.parse().ok())
            .unwrap_or(DEFAULT_RETENTION_DAYS),
    })
}

/// Valida e grava. `Err` traz a mensagem para a pessoa.
pub async fn save(db: &SqlitePool, s: Settings) -> Result<std::result::Result<(), String>> {
    let public_url = s.public_url.map(trim_url).filter(|u| !u.is_empty());
    if let Some(u) = &public_url {
        let host = u.strip_prefix("https://").or_else(|| u.strip_prefix("http://"));
        if host.is_none_or(|h| h.is_empty() || h.contains('/') || h.contains(char::is_whitespace)) {
            return Ok(Err("o endereço público deve ser como https://painel.cliente.com, sem caminho".into()));
        }
    }
    let preview = match s.preview_domain.filter(|d| !d.trim().is_empty()) {
        Some(d) => match crate::models::normalize_hostname(&d) {
            Ok(d) => Some(d),
            Err(e) => return Ok(Err(e)),
        },
        None => None,
    };
    if !(1..=3650).contains(&s.log_retention_days) {
        return Ok(Err("a retenção de logs deve ficar entre 1 e 3650 dias".into()));
    }
    // vazio é gravado: vale mais que o do rustberth.toml
    repo::set_setting(db, "public_url", Some(public_url.as_deref().unwrap_or(""))).await?;
    repo::set_setting(db, "preview_domain", preview.as_deref()).await?;
    repo::set_setting(db, "log_retention_days", Some(&s.log_retention_days.to_string())).await?;
    Ok(Ok(()))
}

fn trim_url(u: String) -> String {
    u.trim().trim_end_matches('/').to_string()
}
