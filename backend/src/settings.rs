//! Configurações editáveis pelo painel (tabela `settings`). O rustberth.toml é o valor inicial.

use crate::{config::Config, repo};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sqlx::SqlitePool;

pub const DEFAULT_RETENTION_DAYS: u64 = 30;
const ONBOARDED: &str = "onboarded";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    /// Nome que identifica este servidor no painel.
    pub server_name: String,
    /// Endereço do painel na internet, sem barra no fim. Recebe o webhook e aparece nos links.
    pub public_url: Option<String>,
    /// Domínio base dos previews (`cliente.com` → `app-branch.cliente.com`).
    pub preview_domain: Option<String>,
    pub log_retention_days: u64,
    /// Consultar o GitHub atrás de versões novas.
    pub update_check: bool,
    /// Instalar a versão nova sozinho, na hora escolhida (hora local do servidor).
    pub auto_update: bool,
    pub auto_update_hour: u8,
    /// Um backup por dia do banco, da chave e do rustberth.toml.
    pub auto_backup: bool,
    pub backup_keep: u32,
}

pub async fn load(db: &SqlitePool, cfg: &Config) -> Result<Settings> {
    let flag = |v: Option<String>, default: bool| v.map_or(default, |v| v == "1");
    Ok(Settings {
        server_name: match repo::get_setting(db, "server_name").await? {
            Some(n) => n,
            None => sysinfo::System::host_name().unwrap_or_else(|_| "RustBerth".into()),
        },
        public_url: repo::get_setting(db, "public_url").await?.or_else(|| cfg.public_url.clone()).map(trim_url).filter(|s| !s.is_empty()),
        preview_domain: repo::get_setting(db, "preview_domain").await?,
        log_retention_days: repo::get_setting(db, "log_retention_days")
            .await?
            .and_then(|v| v.parse().ok())
            .unwrap_or(DEFAULT_RETENTION_DAYS),
        update_check: flag(repo::get_setting(db, "update_check").await?, true),
        auto_update: flag(repo::get_setting(db, "auto_update").await?, false),
        auto_update_hour: repo::get_setting(db, "auto_update_hour").await?.and_then(|v| v.parse().ok()).unwrap_or(4),
        auto_backup: flag(repo::get_setting(db, "auto_backup").await?, true),
        backup_keep: repo::get_setting(db, "backup_keep").await?.and_then(|v| v.parse().ok()).unwrap_or(7),
    })
}

/// Muda só os campos enviados e devolve o resultado. `Err` de dentro traz a mensagem para a pessoa.
pub async fn merge(db: &SqlitePool, cfg: &Config, changes: Map<String, Value>) -> Result<std::result::Result<Settings, String>> {
    let mut all = serde_json::to_value(load(db, cfg).await?)?;
    for (k, v) in changes {
        if all.get(&k).is_none() {
            return Ok(Err(format!("configuração desconhecida: {k}")));
        }
        all[k] = v;
    }
    let s: Settings = match serde_json::from_value(all) {
        Ok(s) => s,
        Err(e) => return Ok(Err(format!("configuração inválida: {e}"))),
    };
    if let Err(e) = save(db, s).await? {
        return Ok(Err(e));
    }
    Ok(Ok(load(db, cfg).await?))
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
    let name = s.server_name.trim();
    if name.is_empty() || name.chars().count() > 40 {
        return Ok(Err("o nome do servidor deve ter de 1 a 40 caracteres".into()));
    }
    if s.auto_update_hour > 23 {
        return Ok(Err("a hora da atualização deve ficar entre 0 e 23".into()));
    }
    if !(1..=90).contains(&s.backup_keep) {
        return Ok(Err("guarde de 1 a 90 backups".into()));
    }
    let flag = |b: bool| Some(if b { "1" } else { "0" });
    repo::set_setting(db, "server_name", Some(name)).await?;
    repo::set_setting(db, "update_check", flag(s.update_check || s.auto_update)).await?;
    repo::set_setting(db, "auto_update", flag(s.auto_update)).await?;
    repo::set_setting(db, "auto_update_hour", Some(&s.auto_update_hour.to_string())).await?;
    repo::set_setting(db, "auto_backup", flag(s.auto_backup)).await?;
    repo::set_setting(db, "backup_keep", Some(&s.backup_keep.to_string())).await?;
    // vazio é gravado: vale mais que o do rustberth.toml
    repo::set_setting(db, "public_url", Some(public_url.as_deref().unwrap_or(""))).await?;
    repo::set_setting(db, "preview_domain", preview.as_deref()).await?;
    repo::set_setting(db, "log_retention_days", Some(&s.log_retention_days.to_string())).await?;
    Ok(Ok(()))
}

/// A pessoa já terminou o assistente do primeiro acesso? Um servidor com projetos, vindo de uma
/// versão sem assistente, também conta.
pub async fn onboarded(db: &SqlitePool) -> Result<bool> {
    Ok(repo::get_setting(db, ONBOARDED).await?.is_some() || repo::has_projects(db).await?)
}

pub async fn finish_onboarding(db: &SqlitePool) -> Result<()> {
    Ok(repo::set_setting(db, ONBOARDED, Some(&chrono::Utc::now().to_rfc3339())).await?)
}

fn trim_url(u: String) -> String {
    u.trim().trim_end_matches('/').to_string()
}
