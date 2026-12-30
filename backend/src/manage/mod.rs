//! Gerenciamento local: o que a CLI, o app e o setup fazem na própria máquina.
//!
//! Cada comando devolve um [`Reply`] com os dados e o texto. A CLI mostra o texto ou, com
//! `--json`, os dados. O app usa a [`bridge`], que executa estes mesmos comandos e recebe os
//! dados pela entrada e saída padrão, sem abrir porta nenhuma.
//!
//! Com o painel no ar, tudo passa pela API local, com o token do rustberth.toml. Com ele parado,
//! o banco e os arquivos são lidos direto, pela conta do serviço ([`local`]).

pub mod backup;
pub mod bridge;
pub mod cli;
pub mod deploys;
pub mod local;
pub mod logs;
pub mod overview;
pub mod settings;
pub mod status;

use crate::{config::Config, helper};
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::{
    io::{BufRead, IsTerminal, Write},
    path::PathBuf,
    sync::Arc,
};

/// Algo essencial está parado (`status` e `doctor`).
pub const EXIT_DOWN: u8 = 3;

pub struct Reply {
    pub data: Value,
    pub text: String,
    pub code: u8,
}

impl Reply {
    pub fn new(data: Value, text: impl Into<String>) -> Self {
        Self { data, text: text.into(), code: 0 }
    }
    pub fn done(text: impl Into<String>) -> Self {
        let text = text.into();
        Self::new(json!({ "ok": true, "message": text.trim_start_matches("✓ ") }), text)
    }
}

/// Para onde vai o que sai enquanto o comando ainda roda.
pub trait Out: Send + Sync {
    fn event(&self, text: &str, data: Value);
}

pub struct TextOut;
impl Out for TextOut {
    fn event(&self, text: &str, _: Value) {
        println!("{text}");
    }
}

pub struct JsonOut;
impl Out for JsonOut {
    fn event(&self, _: &str, data: Value) {
        println!("{data}");
    }
}

#[derive(Clone)]
pub struct Cx {
    pub config_path: PathBuf,
    pub json: bool,
    pub yes: bool,
    /// Segredos e respostas que não podem ir nos argumentos, onde outros usuários os veriam.
    pub input: Value,
    pub out: Arc<dyn Out>,
}

impl Cx {
    pub fn cfg(&self) -> Result<Config> {
        if self.denied() {
            bail!("só o administrador lê {}. {}", self.config_path.display(), helper::admin_hint());
        }
        Config::load(&self.config_path)
    }

    /// O arquivo existe, mas este usuário não pode lê-lo.
    pub fn denied(&self) -> bool {
        std::fs::File::open(&self.config_path).is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied)
    }

    pub fn api(&self) -> Result<Api> {
        Api::new(&self.cfg()?)
    }

    pub fn secret(&self, name: &str) -> Option<String> {
        self.input[name].as_str().filter(|s| !s.is_empty()).map(str::to_owned)
    }

    /// Mostra o efeito e espera a confirmação. Sem terminal, exige `--yes`.
    pub fn confirm(&self, effect: &str) -> Result<()> {
        if self.yes {
            return Ok(());
        }
        if self.json || !std::io::stdin().is_terminal() {
            bail!("{effect} Para confirmar, repita com --yes");
        }
        print!("{effect}\nContinuar? [s/N] ");
        std::io::stdout().flush()?;
        let mut line = String::new();
        std::io::stdin().lock().read_line(&mut line)?;
        if matches!(line.trim().to_lowercase().as_str(), "s" | "sim" | "y" | "yes") {
            return Ok(());
        }
        bail!("cancelado. Nada mudou")
    }
}

/// O painel não está respondendo.
#[derive(Debug, thiserror::Error)]
#[error("o RustBerth não está respondendo. Veja o motivo com `rustberth status`")]
pub struct Offline;

/// API local, com o token de administrador do rustberth.toml.
pub struct Api {
    base: String,
    token: String,
    http: reqwest::Client,
}

impl Api {
    pub fn new(cfg: &Config) -> Result<Self> {
        let http = reqwest::Client::builder().no_proxy().connect_timeout(std::time::Duration::from_secs(3)).build()?;
        Ok(Self { base: cfg.local_url(), token: cfg.auth.admin_token.clone(), http })
    }

    pub async fn send(&self, method: reqwest::Method, path: &str, body: Option<Value>) -> Result<reqwest::Response> {
        let mut r = self.http.request(method, format!("{}/api{path}", self.base)).bearer_auth(&self.token);
        if let Some(b) = body {
            r = r.json(&b);
        }
        let r = r.send().await.map_err(|e| if e.is_connect() || e.is_timeout() { Offline.into() } else { anyhow::Error::from(e) })?;
        if r.status().is_success() {
            return Ok(r);
        }
        let status = r.status();
        let v: Value = r.json().await.unwrap_or_default();
        bail!("{}", v["error"].as_str().map_or_else(|| format!("o painel respondeu {status}"), str::to_owned))
    }

    async fn json(&self, method: reqwest::Method, path: &str, body: Option<Value>) -> Result<Value> {
        let text = self.send(method, path, body).await?.text().await?;
        if text.is_empty() { Ok(Value::Null) } else { serde_json::from_str(&text).context("resposta inválida do painel") }
    }
    pub async fn get(&self, path: &str) -> Result<Value> {
        self.json(reqwest::Method::GET, path, None).await
    }
    pub async fn post(&self, path: &str, body: Value) -> Result<Value> {
        self.json(reqwest::Method::POST, path, Some(body)).await
    }
    pub async fn put(&self, path: &str, body: Value) -> Result<Value> {
        self.json(reqwest::Method::PUT, path, Some(body)).await
    }
}

/// O nome entra em caminhos e rotas: só o formato de slug passa.
pub fn slug(project: &str) -> Result<&str> {
    if project.is_empty() || crate::models::slugify(project) != project {
        bail!("projeto inválido: {project}. Use o nome curto que aparece em `rustberth projects`");
    }
    Ok(project)
}

pub fn table(rows: &[Vec<String>]) -> String {
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    let width: Vec<usize> = (0..cols).map(|c| rows.iter().filter_map(|r| r.get(c)).map(|s| s.chars().count()).max().unwrap_or(0)).collect();
    let line = |r: &Vec<String>| {
        let cells = r.iter().enumerate().map(|(i, s)| format!("{s}{}", " ".repeat(width[i] - s.chars().count())));
        format!("  {}", cells.collect::<Vec<_>>().join("  ")).trim_end().to_string()
    };
    rows.iter().map(line).collect::<Vec<_>>().join("\n")
}

pub fn size(bytes: u64) -> String {
    let b = bytes as f64;
    if b < 1e6 { format!("{:.0} kB", (b / 1e3).max(1.0)) } else { format!("{:.1} MB", b / 1e6) }
}

/// `2026-12-30T12:00:00Z` → `30/12 09:00`, na hora do servidor.
pub fn when(at: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(at).map_or_else(|_| at.to_string(), |t| t.with_timezone(&chrono::Local).format("%d/%m %H:%M").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projeto_nao_vira_caminho() {
        assert!(slug("meu-app").is_ok());
        for ruim in ["", "../x", "a/b", "A", "a b"] {
            assert!(slug(ruim).is_err(), "{ruim}");
        }
    }

    #[test]
    fn colunas_alinhadas() {
        assert_eq!(table(&[vec!["a".into(), "b".into()], vec!["ção".into(), "d".into()]]), "  a    b\n  ção  d");
    }
}
