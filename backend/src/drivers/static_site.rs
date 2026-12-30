//! Driver `static`: build no host e arquivos servidos pelo próprio RustBerth,
//! um servidor HTTP por projeto em 127.0.0.1:<porta>. A troca de release é atômica.

use super::{BerthDriver, BuildOutput, DeployCtx};
use crate::{
    logs::{run_logged, shell, LogSink},
    models::{DriverKind, Project, RuntimeStatus},
};
use anyhow::{bail, Context, Result};
use async_trait::async_trait;
use axum::{body::Body, http::Request, Router};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, RwLock},
};
use tokio::task::JoinHandle;
use tower::ServiceExt;
use tower_http::services::{ServeDir, ServeFile};

struct Site {
    port: u16,
    root: Arc<RwLock<PathBuf>>,
    server: JoinHandle<()>,
}

#[derive(Default)]
pub struct StaticDriver {
    sites: Mutex<HashMap<String, Site>>,
}

#[async_trait]
impl BerthDriver for StaticDriver {
    fn kind(&self) -> DriverKind {
        DriverKind::Static
    }

    async fn build(&self, ctx: &DeployCtx, log: &LogSink) -> Result<BuildOutput> {
        let wd = ctx.work_dir();
        if let Some(cmd) = &ctx.project.install_cmd {
            log.info(format!("install: {cmd}")).await;
            run_logged(shell(cmd), &wd, &ctx.build_env, log).await.context("install falhou")?;
        }
        if let Some(cmd) = &ctx.project.build_cmd {
            log.info(format!("build: {cmd}")).await;
            run_logged(shell(cmd), &wd, &ctx.build_env, log).await.context("build falhou")?;
        }
        let out = wd.join(&ctx.project.output_dir);
        if !out.join("index.html").exists() {
            bail!("pasta de saída sem index.html: {}", out.display());
        }
        Ok(BuildOutput::default())
    }

    async fn start(&self, ctx: &DeployCtx, log: &LogSink) -> Result<()> {
        let root = ctx.work_dir().join(&ctx.project.output_dir);
        let port = ctx.port();

        // Já existe servidor na mesma porta? Só troca a pasta (zero downtime).
        let swapped = {
            let sites = self.sites.lock().unwrap();
            match sites.get(&ctx.key) {
                Some(site) if site.port == port && !site.server.is_finished() => {
                    *site.root.write().unwrap() = root.clone();
                    true
                }
                _ => false,
            }
        };
        if swapped {
            log.info("release trocada (servidor já ativo)").await;
            return Ok(());
        }

        self.stop(&ctx.project, &ctx.key).await?;
        let shared = Arc::new(RwLock::new(root));
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
            .await
            .with_context(|| format!("porta {port} ocupada"))?;

        let r = shared.clone();
        let app = Router::new().fallback(move |req: Request<Body>| {
            let root = r.read().unwrap().clone();
            async move {
                let svc = ServeDir::new(&root)
                    .append_index_html_on_directories(true)
                    .fallback(ServeFile::new(root.join("index.html"))); // SPA
                svc.oneshot(req).await
            }
        });
        let server = tokio::spawn(async move {
            if let Err(e) = axum::serve(listener, app).await {
                tracing::error!(error = %e, "servidor estático caiu");
            }
        });
        log.info(format!("servindo em http://127.0.0.1:{port}")).await;
        self.sites
            .lock()
            .unwrap()
            .insert(ctx.key.clone(), Site { port, root: shared, server });
        Ok(())
    }

    async fn stop(&self, _project: &Project, key: &str) -> Result<()> {
        if let Some(site) = self.sites.lock().unwrap().remove(key) {
            site.server.abort();
        }
        Ok(())
    }

    async fn status(&self, _project: &Project, key: &str) -> Result<RuntimeStatus> {
        let sites = self.sites.lock().unwrap();
        Ok(match sites.get(key) {
            Some(s) if !s.server.is_finished() => RuntimeStatus::Running { pid: Some(std::process::id()) },
            _ => RuntimeStatus::Stopped,
        })
    }
}
