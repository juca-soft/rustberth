//! Driver `native`: processos direto no sistema operacional (bots, RPA, Office).
//!
//! Onde o processo roda é decidido pelo `ProcessHost`:
//! - `LocalProcessHost`: o próprio `rustberth serve` cria e supervisiona (Linux, Windows sem GUI);
//! - `AgentProcessHost`: o pedido vai para o `rustberth agent`, que roda na sessão interativa
//!   do usuário no Windows (Brave visível, Playwright headed, Office/COM).

pub mod platform;
pub mod process;

use super::{BerthDriver, BuildOutput, DeployCtx, Usage};
use crate::{
    config::Config,
    logs::{run_logged, shell, LogSink},
    models::{DriverKind, Project, RuntimeStatus},
};
use anyhow::{Context, Result};
use async_trait::async_trait;
use process::{AgentProcessHost, LocalProcessHost, ProcessHost, ProcessSpec};
use std::{path::Path, sync::Arc};

pub struct NativeDriver {
    local: Arc<LocalProcessHost>,
    agent: AgentProcessHost,
}

impl NativeDriver {
    pub fn new(cfg: Arc<Config>) -> Self {
        Self {
            local: Arc::new(LocalProcessHost::default()),
            agent: AgentProcessHost::new(&cfg.agent),
        }
    }

    /// O servidor vai sair: encerra os processos locais. O próximo início sobe todos de novo.
    pub async fn shutdown(&self) {
        let stops = self.local.groups().into_iter().map(|(key, _)| {
            let host = self.local.clone();
            async move { host.stop(&key).await }
        });
        futures::future::join_all(stops).await;
    }

    fn host(&self, project: &Project) -> &dyn ProcessHost {
        if project.desktop_session && cfg!(windows) {
            &self.agent
        } else {
            self.local.as_ref()
        }
    }
}

/// `$PORT`/`${PORT}` viram a porta interna: o mesmo comando funciona no sh e no cmd.exe.
pub fn with_port(cmd: &str, port: u16) -> String {
    cmd.replace("${PORT}", &port.to_string()).replace("$PORT", &port.to_string())
}

/// Pasta de executáveis da `.venv` (Scripts no Windows, bin no Linux).
fn venv_bin(wd: &Path) -> std::path::PathBuf {
    if cfg!(windows) {
        wd.join(".venv").join("Scripts")
    } else {
        wd.join(".venv").join("bin")
    }
}

/// Env com a `.venv` "ativada" (PATH + VIRTUAL_ENV), se existir.
fn with_venv(wd: &Path, base: &[(String, String)]) -> Vec<(String, String)> {
    let mut env = base.to_vec();
    let bin = venv_bin(wd);
    if bin.exists() {
        let sep = if cfg!(windows) { ";" } else { ":" };
        let path = std::env::var("PATH").unwrap_or_default();
        env.push(("PATH".into(), format!("{}{sep}{path}", bin.display())));
        env.push(("VIRTUAL_ENV".into(), wd.join(".venv").display().to_string()));
        env.push(("PYTHONUNBUFFERED".into(), "1".into()));
    }
    env
}

#[async_trait]
impl BerthDriver for NativeDriver {
    fn kind(&self) -> DriverKind {
        DriverKind::Native
    }

    async fn build(&self, ctx: &DeployCtx, log: &LogSink) -> Result<BuildOutput> {
        let wd = ctx.work_dir();

        // Projeto Python: cria a .venv; sem install_cmd, instala o requirements.txt sozinho.
        let is_python = wd.join("requirements.txt").exists() || wd.join("pyproject.toml").exists();
        if is_python && !wd.join(".venv").exists() {
            let python = if cfg!(windows) { "py -3" } else { "python3" };
            log.info("criando .venv").await;
            run_logged(shell(&format!("{python} -m venv .venv")), &wd, &ctx.build_env, log)
                .await
                .context("falha ao criar .venv")?;
        }
        if wd.join("requirements.txt").exists() && ctx.project.install_cmd.is_none() {
            let pip = venv_bin(&wd).join(if cfg!(windows) { "pip.exe" } else { "pip" });
            log.info("pip install -r requirements.txt").await;
            run_logged(
                shell(&format!("\"{}\" install -r requirements.txt", pip.display())),
                &wd,
                &ctx.build_env,
                log,
            )
            .await
            .context("pip install falhou")?;
        }

        let env = with_venv(&wd, &ctx.build_env);
        if let Some(cmd) = &ctx.project.install_cmd {
            let cmd = with_port(cmd, ctx.port());
            log.info(format!("install: {cmd}")).await;
            run_logged(shell(&cmd), &wd, &env, log).await.context("install falhou")?;
        }
        if let Some(cmd) = &ctx.project.build_cmd {
            let cmd = with_port(cmd, ctx.port());
            log.info(format!("build: {cmd}")).await;
            run_logged(shell(&cmd), &wd, &env, log).await.context("build falhou")?;
        }
        Ok(BuildOutput::default())
    }

    async fn start(&self, ctx: &DeployCtx, log: &LogSink) -> Result<()> {
        let wd = ctx.work_dir();
        let spec = ProcessSpec {
            key: ctx.key.clone(),
            cmdline: with_port(&ctx.project.start_cmd.clone().context("start_cmd vazio")?, ctx.port()),
            cwd: wd.clone(),
            env: with_venv(&wd, &ctx.runtime_env),
            log_path: ctx.runtime_log.clone(),
        };
        let host = self.host(&ctx.project);
        // Bots/RPA não podem rodar em dobro: para o antigo antes.
        host.stop(&spec.key).await?;
        host.spawn(spec).await?;
        log.info(format!(
            "processo iniciado via {}",
            if ctx.project.desktop_session && cfg!(windows) { "agente desktop" } else { "host local" }
        ))
        .await;
        Ok(())
    }

    async fn stop(&self, project: &Project, key: &str) -> Result<()> {
        self.host(project).stop(key).await
    }

    async fn status(&self, project: &Project, key: &str) -> Result<RuntimeStatus> {
        self.host(project).status(key).await
    }

    async fn usage(&self) -> Vec<(String, Usage)> {
        let groups = self.local.groups();
        tokio::task::spawn_blocking(move || process::usage_of(&groups)).await.unwrap_or_default()
    }
}
