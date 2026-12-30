//! Trabalho direto no banco e nos arquivos, para quando o painel está parado.
//!
//! Os dados são da conta do serviço. Quando quem chama é root, um processo com essa conta faz o
//! trabalho: mexer neles como root deixaria um link plantado ali levar para fora da pasta.

use super::overview;
use crate::{config::Config, db, helper, settings};
use anyhow::{Context, Result};
use serde_json::{Map, Value};
use std::path::PathBuf;

#[derive(clap::Subcommand)]
pub enum LocalCmd {
    /// Projetos, deploys e configurações do banco.
    State,
    /// Grava as configurações que chegam em JSON pela entrada padrão.
    Set,
    Backup {
        #[arg(long)]
        projects: bool,
    },
    /// Restaura banco, chave e projetos do arquivo que chega pela entrada padrão.
    Restore,
}

/// Lado da conta do serviço.
pub async fn run(cfg: &Config, config_path: &std::path::Path, cmd: LocalCmd) -> Result<Value> {
    match cmd {
        LocalCmd::State => {
            if !cfg.db_path().exists() {
                return Ok(Value::Null);
            }
            let db = db::connect(&cfg.db_path()).await?;
            let v = overview::stored(&db, cfg).await;
            db.close().await;
            v
        }
        LocalCmd::Set => {
            let changes: Map<String, Value> = serde_json::from_reader(std::io::stdin()).context("lendo as mudanças")?;
            let db = db::connect(&cfg.db_path()).await?;
            let r = settings::merge(&db, cfg, changes).await;
            db.close().await;
            Ok(serde_json::to_value(r?.map_err(anyhow::Error::msg)?)?)
        }
        LocalCmd::Backup { projects } => Ok(serde_json::to_value(super::backup::create(cfg, config_path, projects).await?)?),
        LocalCmd::Restore => {
            super::backup::unpack(cfg, std::io::stdin().lock())?;
            Ok(Value::Bool(true))
        }
    }
}

pub enum Input {
    Nothing,
    Json(Value),
    File(PathBuf),
}

/// Chama `rustberth local ...` com a conta do serviço.
pub async fn call(config_path: &std::path::Path, args: &[&str], input: Input) -> Result<Value> {
    let mut all = vec!["local"];
    all.extend(args);
    let mut c = helper::service_command(config_path, &all)?;
    let text = tokio::task::spawn_blocking(move || -> Result<String> {
        use std::{io::Write, process::Stdio};
        c.stdout(Stdio::piped()).stderr(Stdio::piped());
        let out = match input {
            Input::Nothing => c.stdin(Stdio::null()).output()?,
            // aberto aqui, por quem tem permissão; o outro lado só lê
            Input::File(p) => c.stdin(std::fs::File::open(&p).with_context(|| format!("abrindo {}", p.display()))?).output()?,
            Input::Json(v) => {
                let mut child = c.stdin(Stdio::piped()).spawn()?;
                child.stdin.take().context("sem entrada")?.write_all(v.to_string().as_bytes())?;
                child.wait_with_output()?
            }
        };
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().trim_start_matches("erro: ").to_string();
            anyhow::bail!("{}", if err.is_empty() { format!("terminou com {}", out.status) } else { err });
        }
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    })
    .await??;
    serde_json::from_str(text.trim()).context("resposta inválida da conta do serviço")
}
