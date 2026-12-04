//! Pipeline de deploy: fetch → build → start → healthcheck → ativar.
//! Um deploy por projeto por vez (fila via mutex por projeto).

use crate::{
    config::Config,
    crypto::SecretBox,
    drivers::{DeployCtx, Drivers},
    logs::{LogHub, LogSink},
    models::*,
    repo, source,
};
use anyhow::{bail, Context, Result};
use sqlx::SqlitePool;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

/// Erro no log, uma linha por linha da mensagem (dicas com comandos ficam legíveis).
async fn log_error(log: &LogSink, e: &anyhow::Error) {
    for (i, l) in format!("{e:#}").lines().enumerate() {
        log.line(if i == 0 { format!("✗ {l}") } else { format!("  {l}") }).await;
    }
}

#[derive(Clone)]
pub struct Deployer {
    inner: Arc<Inner>,
}

struct Inner {
    cfg: Arc<Config>,
    db: SqlitePool,
    secrets: SecretBox,
    logs: LogHub,
    drivers: Arc<Drivers>,
    locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

impl Deployer {
    pub fn new(cfg: Arc<Config>, db: SqlitePool, secrets: SecretBox, logs: LogHub, drivers: Arc<Drivers>) -> Self {
        Self { inner: Arc::new(Inner { cfg, db, secrets, logs, drivers, locks: Mutex::new(HashMap::new()) }) }
    }

    fn lock_for(&self, project_id: &str) -> Arc<tokio::sync::Mutex<()>> {
        self.inner
            .locks
            .lock()
            .unwrap()
            .entry(project_id.to_string())
            .or_default()
            .clone()
    }

    /// Cria o registro do deploy e o executa em segundo plano.
    pub async fn enqueue(&self, project: &Project, trigger: DeployTrigger, git_ref: Option<&str>) -> Result<Deployment> {
        let dep = repo::create_deployment(&self.inner.db, &project.id, trigger, git_ref).await?;
        let this = self.clone();
        let (pid, did) = (project.id.clone(), dep.id.clone());
        tokio::spawn(async move {
            let lock = this.lock_for(&pid);
            let _guard = lock.lock().await;
            if let Err(e) = this.run(&pid, &did).await {
                tracing::warn!(deploy = %did, error = %format!("{e:#}"), "deploy falhou");
                let _ = repo::set_deploy_failed(&this.inner.db, &did, &format!("{e:#}")).await;
            }
            this.inner.logs.close(&did);
        });
        Ok(dep)
    }

    async fn ctx_for(&self, project: &Project, dep: &Deployment) -> Result<DeployCtx> {
        let env = repo::get_env(&self.inner.db, &self.inner.secrets, &project.id).await?;
        let mut build_env = vec![];
        let mut runtime_env = vec![];
        for v in env {
            if matches!(v.scope, EnvScope::Build | EnvScope::Both) {
                build_env.push((v.key.clone(), v.value.clone()));
            }
            if matches!(v.scope, EnvScope::Runtime | EnvScope::Both) {
                runtime_env.push((v.key, v.value));
            }
        }
        if let Some(port) = project.port() {
            // Driver container: o app escuta na container_port; PORT reflete isso.
            let app_port = match project.driver {
                DriverKind::Container => project.container_port.unwrap_or(port as i64) as u16,
                _ => port,
            };
            runtime_env.push(("PORT".into(), app_port.to_string()));
        }
        runtime_env.push(("RUSTBERTH_PROJECT".into(), project.slug.clone()));
        runtime_env.push(("RUSTBERTH_DEPLOYMENT".into(), dep.id.clone()));
        build_env.push(("CI".into(), "1".into()));

        let project_dir = self.inner.cfg.project_dir(&project.slug);
        let release_dir = dep
            .release_path
            .as_ref()
            .map(PathBuf::from)
            .unwrap_or_else(|| project_dir.join("releases").join(&dep.id));
        Ok(DeployCtx {
            cfg: self.inner.cfg.clone(),
            project: project.clone(),
            deployment_id: dep.id.clone(),
            release_dir,
            project_dir,
            build_env,
            runtime_env,
            image_tag: dep.image_tag.clone(),
        })
    }

    fn log_path(&self, project: &Project, deploy_id: &str) -> PathBuf {
        self.inner.cfg.project_dir(&project.slug).join("logs").join(format!("{deploy_id}.log"))
    }

    async fn run(&self, project_id: &str, deploy_id: &str) -> Result<()> {
        let db = &self.inner.db;
        let project = repo::get_project(db, project_id).await?;
        let mut dep = repo::get_deployment(db, deploy_id).await?;
        let log = LogSink::open(&self.inner.logs, deploy_id, &self.log_path(&project, deploy_id)).await?;
        let driver = self.inner.drivers.get(project.driver);
        let previous = project.active_deployment_id.clone();

        // 1. fetch
        repo::set_deploy_status(db, deploy_id, DeployStatus::Fetching).await?;
        log.info(format!("deploy {} de {} ({:?})", &deploy_id[..8], project.name, dep.trigger)).await;
        let project_dir = self.inner.cfg.project_dir(&project.slug);
        let token = self.inner.cfg.github.as_ref().and_then(|g| g.token.as_deref());
        let src = source::fetch(&project, &project_dir, deploy_id, dep.git_ref.as_deref(), token, &log).await;
        let src = match src {
            Ok(s) => s,
            Err(e) => {
                log_error(&log, &e).await;
                return Err(e);
            }
        };
        let release = src.release_dir.display().to_string();
        repo::set_deploy_source(
            db,
            deploy_id,
            &release,
            src.commit_sha.as_deref(),
            src.commit_message.as_deref(),
            src.commit_author.as_deref(),
        )
        .await?;
        dep.release_path = Some(release);

        // 2. build
        repo::set_deploy_status(db, deploy_id, DeployStatus::Building).await?;
        let mut ctx = self.ctx_for(&project, &dep).await?;
        let built = match driver.build(&ctx, &log).await {
            Ok(b) => b,
            Err(e) => {
                log_error(&log, &e).await;
                return Err(e);
            }
        };
        if let Some(tag) = &built.image_tag {
            repo::set_deploy_image(db, deploy_id, tag).await?;
            ctx.image_tag = Some(tag.clone());
        }

        // 3. start + 4. healthcheck
        repo::set_deploy_status(db, deploy_id, DeployStatus::Starting).await?;
        let started = async {
            driver.start(&ctx, &log).await?;
            self.healthcheck(&project, &log).await
        }
        .await;

        if let Err(e) = started {
            log_error(&log, &e).await;
            if let Some(prev) = previous {
                log.info("reativando a versão anterior").await;
                if let Err(e2) = self.activate(&project, &prev, &log).await {
                    log.line(format!("✗ rollback automático falhou: {e2:#}")).await;
                }
            }
            return Err(e);
        }

        // 5. ativar
        repo::set_deploy_status(db, deploy_id, DeployStatus::Ready).await?;
        repo::set_active_deployment(db, &project.id, deploy_id).await?;
        repo::supersede_others(db, &project.id, deploy_id).await?;
        repo::set_desired_state(db, &project.id, DesiredState::Running).await?;
        log.info("✓ no ar").await;

        self.prune(&project, deploy_id).await;
        Ok(())
    }

    async fn healthcheck(&self, project: &Project, log: &LogSink) -> Result<()> {
        let (Some(path), Some(port)) = (&project.health_path, project.port()) else {
            return Ok(());
        };
        let url = format!("http://127.0.0.1:{port}{path}");
        log.info(format!("healthcheck {url}")).await;
        let http = reqwest::Client::builder().timeout(Duration::from_secs(5)).build()?;
        for _ in 0..30 {
            if let Ok(r) = http.get(&url).send().await {
                if r.status().is_success() {
                    return Ok(());
                }
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        bail!("healthcheck não respondeu 2xx em 60s")
    }

    /// Coloca no ar uma release já construída (rollback / reinício).
    pub async fn activate(&self, project: &Project, deploy_id: &str, log: &LogSink) -> Result<()> {
        let dep = repo::get_deployment(&self.inner.db, deploy_id).await?;
        let release = dep.release_path.as_deref().context("deploy sem release")?;
        if !std::path::Path::new(release).exists() {
            bail!("release {} já foi removida", &deploy_id[..8]);
        }
        let ctx = self.ctx_for(project, &dep).await?;
        self.inner.drivers.get(project.driver).start(&ctx, log).await
    }

    /// Rollback manual: cria um registro "rollback" que reaproveita a release de `target_id`.
    pub async fn rollback(&self, project: &Project, target_id: &str) -> Result<Deployment> {
        let db = &self.inner.db;
        let target = repo::get_deployment(db, target_id).await?;
        if target.project_id != project.id {
            bail!("deploy não pertence ao projeto");
        }
        let lock = self.lock_for(&project.id);
        let _guard = lock.lock().await;

        let dep = repo::create_deployment(db, &project.id, DeployTrigger::Rollback, target.git_ref.as_deref()).await?;
        let log = LogSink::open(&self.inner.logs, &dep.id, &self.log_path(project, &dep.id)).await?;
        log.info(format!("rollback para {}", &target_id[..8])).await;
        repo::set_deploy_source(
            db,
            &dep.id,
            target.release_path.as_deref().unwrap_or_default(),
            target.commit_sha.as_deref(),
            target.commit_message.as_deref(),
            target.commit_author.as_deref(),
        )
        .await?;
        if let Some(tag) = &target.image_tag {
            repo::set_deploy_image(db, &dep.id, tag).await?;
        }
        match self.activate(project, &dep.id, &log).await {
            Ok(()) => {
                repo::set_deploy_status(db, &dep.id, DeployStatus::Ready).await?;
                repo::set_active_deployment(db, &project.id, &dep.id).await?;
                repo::supersede_others(db, &project.id, &dep.id).await?;
                repo::set_desired_state(db, &project.id, DesiredState::Running).await?;
                log.info("✓ rollback concluído").await;
            }
            Err(e) => {
                log_error(&log, &e).await;
                repo::set_deploy_failed(db, &dep.id, &format!("{e:#}")).await?;
            }
        }
        self.inner.logs.close(&dep.id);
        Ok(repo::get_deployment(db, &dep.id).await?)
    }

    /// Mantém só as `keep_releases` releases mais recentes (nunca remove a ativa).
    async fn prune(&self, project: &Project, active_id: &str) {
        let Ok(deps) = repo::list_deployments(&self.inner.db, &project.id, 200).await else { return };
        let active_path = deps.iter().find(|d| d.id == active_id).and_then(|d| d.release_path.clone());
        let mut seen_paths: Vec<String> = vec![];
        let project_dir = self.inner.cfg.project_dir(&project.slug);
        for d in deps {
            let Some(path) = d.release_path.clone() else { continue };
            if Some(&path) == active_path.as_ref() || seen_paths.contains(&path) {
                continue;
            }
            seen_paths.push(path.clone());
            if seen_paths.len() < self.inner.cfg.keep_releases {
                continue;
            }
            if std::path::Path::new(&path).exists() {
                source::remove_release(&project_dir, std::path::Path::new(&path)).await;
                self.inner.drivers.get(project.driver).cleanup(project, d.image_tag.as_deref()).await;
            }
        }
    }

    /// Na inicialização: sobe de novo os projetos que deveriam estar rodando.
    pub async fn reconcile(&self) {
        let Ok(projects) = repo::list_projects(&self.inner.db).await else { return };
        for p in projects {
            if p.desired_state != DesiredState::Running {
                continue;
            }
            let Some(active) = p.active_deployment_id.clone() else { continue };
            let driver = self.inner.drivers.get(p.driver);
            if matches!(driver.status(&p).await, Ok(RuntimeStatus::Running { .. })) {
                continue; // ex.: container com restart policy, ou processo no agente
            }
            let key = format!("boot-{}", p.id);
            let path = self.inner.cfg.project_dir(&p.slug).join("logs").join("boot.log");
            let Ok(log) = LogSink::open(&self.inner.logs, &key, &path).await else { continue };
            log.info("reiniciando após boot do RustBerth").await;
            if let Err(e) = self.activate(&p, &active, &log).await {
                log_error(&log, &e).await;
                tracing::warn!(project = %p.slug, error = %format!("{e:#}"), "falha ao reiniciar no boot");
            }
            self.inner.logs.close(&key);
        }
    }
}
