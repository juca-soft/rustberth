//! Pipeline de deploy: fetch → build → start → healthcheck → ativar.
//!
//! Uma *instância* é a produção de um projeto ou um preview. Cada instância tem a sua fila: um
//! deploy por vez, e um pedido novo cancela os que ainda não começaram a subir.

use crate::{
    cloudflare,
    config::Config,
    crypto::SecretBox,
    drivers::{DeployCtx, Drivers},
    github::GitHub,
    logs::{runtime_log_path, LogHub, LogSink},
    models::*,
    ports::PortPool,
    proxy::Proxy,
    repo, settings, source,
};
use anyhow::{bail, Context, Result};
use sqlx::SqlitePool;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::{watch, OwnedMutexGuard};

/// Erro no log, uma linha por linha da mensagem (dicas com comandos ficam legíveis).
async fn log_error(log: &LogSink, e: &anyhow::Error) {
    for (i, l) in format!("{e:#}").lines().enumerate() {
        log.line(if i == 0 { format!("✗ {l}") } else { format!("  {l}") }).await;
    }
}

/// O deploy parou porque alguém pediu (ou porque chegou um mais novo).
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
struct Cancelled(String);

/// Já existe um deploy em andamento nesta instância.
#[derive(Debug, thiserror::Error)]
#[error("há um deploy em andamento neste projeto. Espere terminar ou cancele")]
pub struct Busy;

#[derive(Clone)]
pub struct Deployer {
    inner: Arc<Inner>,
}

pub struct Deps {
    pub cfg: Arc<Config>,
    pub db: SqlitePool,
    pub secrets: SecretBox,
    pub logs: LogHub,
    pub drivers: Arc<Drivers>,
    pub ports: PortPool,
    pub proxy: Arc<Proxy>,
    pub github: Arc<GitHub>,
    pub cloudflare: cloudflare::Slot,
}

struct Inner {
    d: Deps,
    locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// Deploys que ainda podem ser cancelados.
    cancels: Mutex<HashMap<String, watch::Sender<Option<String>>>>,
}

/// Onde o deploy roda.
#[derive(Clone)]
struct Target {
    project: Project,
    preview: Option<Preview>,
}

impl Target {
    fn key(&self) -> String {
        instance_key(&self.project, self.preview.as_ref())
    }
    fn preview_id(&self) -> Option<&str> {
        self.preview.as_ref().map(|p| p.id.as_str())
    }
    fn active(&self) -> Option<&str> {
        match &self.preview {
            Some(p) => p.active_deployment_id.as_deref(),
            None => self.project.active_deployment_id.as_deref(),
        }
    }
    /// Porta fixa: a do projeto ou a do preview.
    fn port(&self) -> u16 {
        match &self.preview {
            Some(p) => p.port.and_then(|p| u16::try_from(p).ok()).unwrap_or(0),
            None => self.project.port().unwrap_or(0),
        }
    }
}

/// Nome do container e do processo: `app` em produção, `app--branch` num preview.
/// O slug nunca tem dois hífens seguidos, então as chaves não colidem.
pub fn instance_key(project: &Project, preview: Option<&Preview>) -> String {
    match preview {
        Some(p) => format!("{}--{}", project.slug, p.slug),
        None => project.slug.clone(),
    }
}

/// Nome curto da branch para URL e container. `app` + `-` + nome cabe num rótulo de DNS (63).
fn preview_slug(project_slug: &str, branch: &str, force_hash: bool) -> String {
    use sha2::{Digest, Sha256};
    let hash = hex::encode(&Sha256::digest(branch.as_bytes())[..3]);
    let room = 62 - project_slug.len().min(40);
    let slug = slugify(branch);
    if slug.is_empty() {
        return format!("b{hash}");
    }
    if !force_hash && slug.len() <= room {
        return slug;
    }
    let cut: String = slug.chars().take(room - 7).collect();
    format!("{}-{hash}", cut.trim_end_matches('-'))
}

fn preview_hostname(project_slug: &str, slug: &str, domain: &str) -> String {
    let base: String = project_slug.chars().take(40).collect();
    format!("{}-{slug}.{domain}", base.trim_end_matches('-'))
}

impl Deployer {
    pub fn new(d: Deps) -> Self {
        Self { inner: Arc::new(Inner { d, locks: Mutex::default(), cancels: Mutex::default() }) }
    }

    fn d(&self) -> &Deps {
        &self.inner.d
    }

    fn lock_for(&self, key: &str) -> Arc<tokio::sync::Mutex<()>> {
        self.inner.locks.lock().unwrap().entry(key.to_string()).or_default().clone()
    }

    /// Trava de uma instância. A chave usa ids: o slug pode ser reaproveitado.
    fn instance_lock(&self, project_id: &str, preview_id: Option<&str>) -> Arc<tokio::sync::Mutex<()>> {
        self.lock_for(&format!("{project_id}/{}", preview_id.unwrap_or("")))
    }

    async fn target(&self, project_id: &str, preview_id: Option<&str>) -> Result<Target> {
        let project = repo::get_project(&self.d().db, project_id).await?;
        let preview = match preview_id {
            Some(id) => Some(repo::get_preview(&self.d().db, id).await?),
            None => None,
        };
        Ok(Target { project, preview })
    }

    // ------------------------------------------------------------ fila

    /// Cria o registro do deploy e o executa em segundo plano. Os deploys da mesma instância que
    /// ainda não começaram a subir são cancelados: só o mais novo interessa.
    pub async fn enqueue(
        &self,
        project: &Project,
        preview: Option<&Preview>,
        trigger: DeployTrigger,
        git_ref: Option<&str>,
        branch: Option<&str>,
    ) -> Result<Deployment> {
        let preview_id = preview.map(|p| p.id.as_str());
        let branch = branch.or(preview.map(|p| p.branch.as_str())).or(match project.source_type {
            SourceType::Local => None,
            _ if git_ref.is_none() => Some(project.branch.as_str()),
            _ => None,
        });
        // criar o registro e cancelar os antigos precisa ser uma coisa só
        let order = self.lock_for(&format!("fila/{}/{}", project.id, preview_id.unwrap_or("")));
        let _order = order.lock().await;
        let dep = repo::create_deployment(&self.d().db, &project.id, trigger, git_ref, branch, preview_id).await?;
        for old in repo::pending_deployments(&self.d().db, &project.id, preview_id).await? {
            if old.id != dep.id {
                self.cancel(&old.id, "substituído por um deploy mais novo");
            }
        }

        let (tx, rx) = watch::channel(None);
        self.inner.cancels.lock().unwrap().insert(dep.id.clone(), tx);
        let this = self.clone();
        let (pid, vid, did) = (project.id.clone(), preview_id.map(str::to_owned), dep.id.clone());
        tokio::spawn(async move {
            let result = this.queued(&pid, vid.as_deref(), &did, rx).await;
            this.inner.cancels.lock().unwrap().remove(&did);
            if let Err(e) = result {
                let db = &this.d().db;
                let saved = match e.downcast_ref::<Cancelled>() {
                    Some(c) => repo::set_deploy_cancelled(db, &did, &c.0).await,
                    None => {
                        tracing::warn!(deploy = %did, error = %format!("{e:#}"), "deploy falhou");
                        repo::set_deploy_failed(db, &did, &format!("{e:#}")).await
                    }
                };
                if let Err(e) = saved {
                    tracing::error!(deploy = %did, error = %e, "não consegui registrar o fim do deploy");
                }
                this.notify(&did, None).await;
            }
            this.d().logs.close(&did);
        });
        Ok(dep)
    }

    /// Pede o cancelamento. `false` = tarde demais (já está subindo) ou já terminou.
    pub fn cancel(&self, deploy_id: &str, reason: &str) -> bool {
        match self.inner.cancels.lock().unwrap().get(deploy_id) {
            Some(tx) => tx.send(Some(reason.to_string())).is_ok(),
            None => false,
        }
    }

    async fn cancel_pending(&self, project_id: &str, preview_id: Option<&str>, reason: &str) -> Result<()> {
        for d in repo::pending_deployments(&self.d().db, project_id, preview_id).await? {
            self.cancel(&d.id, reason);
        }
        Ok(())
    }

    async fn queued(
        &self,
        project_id: &str,
        preview_id: Option<&str>,
        deploy_id: &str,
        mut cancel: watch::Receiver<Option<String>>,
    ) -> Result<()> {
        let lock = self.instance_lock(project_id, preview_id);
        let _guard = tokio::select! {
            g = lock.lock() => g,
            r = cancelled(&mut cancel) => bail!(Cancelled(r)),
        };
        let target = self.target(project_id, preview_id).await?;
        if target.preview.as_ref().is_some_and(|p| p.closed_at.is_some()) {
            bail!(Cancelled("o preview foi encerrado".into()));
        }
        let log = LogSink::open(&self.d().logs, deploy_id, &self.log_path(&target.project, deploy_id)).await?;
        let result = self.run(&target, deploy_id, &log, cancel).await;
        if let Err(e) = &result {
            match e.downcast_ref::<Cancelled>() {
                Some(c) => log.info(format!("cancelado: {}", c.0)).await,
                None => log_error(&log, e).await,
            }
            // a release que não subiu não serve para rollback
            let dir = self.release_dir(&target.project, deploy_id);
            source::remove_release(&self.d().cfg.project_dir(&target.project.slug), &dir).await;
            let _ = repo::clear_release(&self.d().db, &dir.display().to_string()).await;
        }
        result
    }

    // ------------------------------------------------------------ pipeline

    fn release_dir(&self, project: &Project, deploy_id: &str) -> PathBuf {
        self.d().cfg.project_dir(&project.slug).join("releases").join(deploy_id)
    }

    fn log_path(&self, project: &Project, deploy_id: &str) -> PathBuf {
        self.d().cfg.project_dir(&project.slug).join("logs").join(format!("{deploy_id}.log"))
    }

    async fn ctx_for(&self, t: &Target, dep: &Deployment, port: u16) -> Result<DeployCtx> {
        let project = &t.project;
        let env = repo::get_env(&self.d().db, &self.d().secrets, &project.id).await?;
        let mut build_env = vec![];
        let mut runtime_env = vec![];
        for v in repo::env_for(env, dep.environment) {
            if matches!(v.scope, EnvScope::Build | EnvScope::Both) {
                build_env.push((v.key.clone(), v.value.clone()));
            }
            if matches!(v.scope, EnvScope::Runtime | EnvScope::Both) {
                runtime_env.push((v.key, v.value));
            }
        }
        // Driver container: o app escuta na container_port; PORT reflete isso.
        let app_port = match project.driver {
            DriverKind::Container => project.container_port.unwrap_or(port as i64),
            _ => port as i64,
        };
        let environment = match dep.environment {
            Environment::Production => "production",
            Environment::Preview => "preview",
        };
        let ours = [
            ("PORT", app_port.to_string()),
            ("RUSTBERTH_PROJECT", project.slug.clone()),
            ("RUSTBERTH_DEPLOYMENT", dep.id.clone()),
            ("RUSTBERTH_ENV", environment.to_string()),
        ];
        runtime_env.retain(|(k, _)| !ours.iter().any(|(o, _)| o == k));
        runtime_env.extend(ours.map(|(k, v)| (k.to_string(), v)));
        build_env.retain(|(k, _)| k != "CI" && k != "RUSTBERTH_ENV");
        build_env.push(("CI".into(), "1".into()));
        build_env.push(("RUSTBERTH_ENV".into(), environment.into()));

        let project_dir = self.d().cfg.project_dir(&project.slug);
        Ok(DeployCtx {
            cfg: self.d().cfg.clone(),
            project: project.clone(),
            deployment_id: dep.id.clone(),
            release_dir: dep.release_path.as_ref().map(PathBuf::from).unwrap_or_else(|| self.release_dir(project, &dep.id)),
            key: t.key(),
            port,
            runtime_log: runtime_log_path(&project_dir, t.preview.as_ref().map(|p| p.slug.as_str())),
            project_dir,
            build_env,
            runtime_env,
            image_tag: dep.image_tag.clone(),
        })
    }

    async fn run(&self, t: &Target, deploy_id: &str, log: &LogSink, mut cancel: watch::Receiver<Option<String>>) -> Result<()> {
        let db = &self.d().db;
        let project = &t.project;
        let mut dep = repo::get_deployment(db, deploy_id).await?;
        let driver = self.d().drivers.get(project.driver);

        // 1. fetch. Produção e previews dividem o mesmo clone, então um por vez. O git não é
        // interrompido no meio: deixaria travas no clone. O cancelamento vale logo depois.
        repo::set_deploy_status(db, deploy_id, DeployStatus::Fetching).await?;
        let place = t.preview.as_ref().map_or("produção".into(), |p| format!("preview de {}", p.branch));
        log.info(format!("deploy {} de {} — {place}", &deploy_id[..8], project.name)).await;
        let token = match (&project.source_type, &project.repo_url) {
            (SourceType::Github, Some(url)) => self.d().github.token_for(url).await?,
            _ => None,
        };
        let git_ref = dep.git_ref.clone().or_else(|| t.preview.as_ref().map(|p| p.branch.clone()));
        let project_dir = self.d().cfg.project_dir(&project.slug);
        let src = {
            let clone = self.lock_for(&format!("git/{}", project.id));
            let _one = tokio::select! {
                g = clone.lock() => g,
                r = cancelled(&mut cancel) => bail!(Cancelled(r)),
            };
            source::fetch(project, &project_dir, deploy_id, git_ref.as_deref(), token.as_deref(), log).await?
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
        self.notify(deploy_id, Some(log)).await;
        let ctx = self.ctx_for(t, &dep, t.port()).await?;
        let built = tokio::select! {
            b = driver.build(&ctx, log) => b?,
            r = cancelled(&mut cancel) => bail!(Cancelled(r)),
        };
        if let Some(tag) = &built.image_tag {
            repo::set_deploy_image(db, deploy_id, tag).await?;
            dep.image_tag = Some(tag.clone());
        }

        // daqui em diante não dá mais para cancelar
        self.inner.cancels.lock().unwrap().remove(deploy_id);
        if let Some(r) = cancel.borrow().clone() {
            bail!(Cancelled(r));
        }

        // 3. start, healthcheck e ativação
        self.bring_up(t, &dep, log).await?;
        log.info("✓ no ar").await;
        self.notify(deploy_id, Some(log)).await;
        self.prune(t, deploy_id).await;
        Ok(())
    }

    /// Sobe uma release já construída e vira o tráfego para ela. Se ela não responder, a versão
    /// que estava no ar continua (ou volta). Exige a trava da instância.
    async fn bring_up(&self, t: &Target, dep: &Deployment, log: &LogSink) -> Result<()> {
        let db = &self.d().db;
        let release = dep.release_path.as_deref().context("esta versão não está mais guardada. Faça um deploy novo")?;
        if !std::path::Path::new(release).exists() {
            bail!("a versão {} já foi removida do disco. Faça um deploy novo", &dep.id[..8]);
        }
        repo::set_deploy_status(db, &dep.id, DeployStatus::Starting).await?;
        let driver = self.d().drivers.get(t.project.driver);
        let side_by_side = driver.side_by_side(&t.project);
        // a reserva segura a porta até ela estar no banco
        let reservation = match side_by_side {
            true => Some(self.d().ports.reserve(db, self.d().cfg.port_range).await?),
            false => None,
        };
        let port = reservation.as_ref().map_or(t.port(), |r| r.port);
        if !side_by_side {
            // a versão nova usa a porta fixa: o proxy precisa soltá-la antes
            if let Some(active) = t.active() {
                repo::set_deploy_port(db, active, None).await?;
                self.d().proxy.sync().await?;
            }
        }
        let ctx = self.ctx_for(t, dep, port).await?;
        let log_start = std::fs::metadata(&ctx.runtime_log).map(|m| m.len()).unwrap_or(0);

        let started = async {
            driver.start(&ctx, log).await?;
            self.wait_ready(&ctx, log).await
        }
        .await;
        if let Err(e) = started {
            for l in tail_since(&ctx.runtime_log, log_start, 30) {
                log.line(format!("  │ {l}")).await;
            }
            if side_by_side {
                driver.discard(&ctx).await;
            } else {
                self.restore(t, &dep.id, log).await;
            }
            return Err(e);
        }

        repo::set_deploy_port(db, &dep.id, reservation.as_ref().map(|r| r.port)).await?;
        match &t.preview {
            Some(p) => repo::set_preview_active(db, &p.id, &dep.id).await?,
            None => {
                repo::set_active_deployment(db, &t.project.id, &dep.id).await?;
                repo::set_desired_state(db, &t.project.id, DesiredState::Running).await?;
            }
        }
        repo::supersede_others(db, &t.project.id, t.preview_id(), &dep.id).await?;
        self.d().proxy.sync().await?;
        // só depois da rota trocada: quem vê "no ar" já encontra esta versão no endereço
        repo::set_deploy_status(db, &dep.id, DeployStatus::Ready).await?;
        if side_by_side {
            // tempo para as requisições em andamento na versão antiga terminarem
            if t.active().is_some_and(|a| a != dep.id) {
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            driver.retire(&ctx, log).await;
            // a versão antiga podia estar ocupando a porta fixa
            self.d().proxy.sync().await?;
        }
        Ok(())
    }

    /// A versão nova falhou e já tinha substituído a anterior: sobe a anterior de novo.
    async fn restore(&self, t: &Target, failed: &str, log: &LogSink) {
        let driver = self.d().drivers.get(t.project.driver);
        let previous = match t.active().filter(|a| *a != failed) {
            Some(id) => repo::get_deployment(&self.d().db, id).await.ok(),
            None => None,
        };
        let Some(prev) = previous else {
            let _ = driver.stop(&t.project, &t.key()).await;
            return;
        };
        log.info("reativando a versão anterior").await;
        let back = async {
            let ctx = self.ctx_for(t, &prev, t.port()).await?;
            driver.start(&ctx, log).await
        };
        if let Err(e) = back.await {
            log.line(format!("✗ não consegui reativar a versão anterior: {e:#}")).await;
        }
    }

    /// Com `health_path`, exige 2xx. Sem ele, um container só recebe tráfego depois de responder
    /// qualquer coisa; se ficar vivo sem responder, segue com um aviso (pode não ser HTTP).
    async fn wait_ready(&self, ctx: &DeployCtx, log: &LogSink) -> Result<()> {
        let path = ctx.project.health_path.as_deref().filter(|p| !p.is_empty());
        if ctx.port == 0 || (path.is_none() && ctx.project.driver != DriverKind::Container) {
            return Ok(());
        }
        let driver = self.d().drivers.get(ctx.project.driver);
        let url = format!("http://127.0.0.1:{}{}", ctx.port, path.unwrap_or("/"));
        log.info(format!("esperando resposta em {url}")).await;
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .build()?;
        let limit = Duration::from_secs(if path.is_some() { 60 } else { 30 });
        let start = std::time::Instant::now();
        let mut last = "sem resposta".to_string();
        while start.elapsed() < limit {
            match http.get(&url).send().await {
                Ok(r) if path.is_none() || r.status().is_success() => return Ok(()),
                Ok(r) => last = format!("respondeu {}", r.status()),
                Err(_) => last = "sem resposta".into(),
            }
            if !driver.alive(ctx).await {
                bail!("a aplicação caiu logo depois de iniciar");
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        if path.is_some() {
            bail!("a verificação de saúde não deu 2xx em {}s ({last})", limit.as_secs());
        }
        log.line(format!(
            "⚠ nada respondeu na porta {} do container em {}s. Se for um serviço web, confira se ele escuta em 0.0.0.0 e na variável PORT",
            ctx.project.container_port.unwrap_or_default(),
            limit.as_secs()
        ))
        .await;
        Ok(())
    }

    // ------------------------------------------------------------ operações

    /// Trava a instância sem esperar um deploy em andamento.
    fn try_lock(&self, project_id: &str, preview_id: Option<&str>) -> Result<OwnedMutexGuard<()>> {
        self.instance_lock(project_id, preview_id).try_lock_owned().map_err(|_| Busy.into())
    }

    /// Volta para uma versão guardada: cria um registro "rollback" que reaproveita a release.
    pub async fn rollback(&self, target_id: &str) -> Result<Deployment> {
        let db = &self.d().db;
        let old = repo::get_deployment(db, target_id).await?;
        let vid = old.preview_id.as_deref();
        self.cancel_pending(&old.project_id, vid, "substituído por um rollback").await?;
        let lock = self.instance_lock(&old.project_id, vid);
        let _guard = lock.lock().await;
        let t = self.target(&old.project_id, vid).await?;
        if t.preview.as_ref().is_some_and(|p| p.closed_at.is_some()) {
            bail!("este preview já foi encerrado");
        }

        let dep =
            repo::create_deployment(db, &t.project.id, DeployTrigger::Rollback, old.git_ref.as_deref(), old.branch.as_deref(), vid).await?;
        let log = LogSink::open(&self.d().logs, &dep.id, &self.log_path(&t.project, &dep.id)).await?;
        log.info(format!("rollback para {}", &target_id[..8])).await;
        repo::set_deploy_source(
            db,
            &dep.id,
            old.release_path.as_deref().unwrap_or_default(),
            old.commit_sha.as_deref(),
            old.commit_message.as_deref(),
            old.commit_author.as_deref(),
        )
        .await?;
        if let Some(tag) = &old.image_tag {
            repo::set_deploy_image(db, &dep.id, tag).await?;
        }
        let dep = repo::get_deployment(db, &dep.id).await?;
        match self.bring_up(&t, &dep, &log).await {
            Ok(()) => log.info("✓ rollback concluído").await,
            Err(e) => {
                log_error(&log, &e).await;
                repo::set_deploy_failed(db, &dep.id, &format!("{e:#}")).await?;
            }
        }
        self.d().logs.close(&dep.id);
        Ok(repo::get_deployment(db, &dep.id).await?)
    }

    /// Sobe a versão ativa de novo (iniciar/reiniciar).
    pub async fn start(&self, project_id: &str) -> Result<()> {
        let _guard = self.try_lock(project_id, None)?;
        self.start_active(project_id, None, "control", "iniciando").await
    }

    /// Exige a trava da instância.
    async fn start_active(&self, project_id: &str, preview_id: Option<&str>, file: &str, why: &str) -> Result<()> {
        let t = self.target(project_id, preview_id).await?;
        let dep = repo::get_deployment(&self.d().db, t.active().context("este projeto ainda não tem deploy")?).await?;
        let key = format!("{file}-{}", preview_id.unwrap_or(project_id));
        let path = self.d().cfg.project_dir(&t.project.slug).join("logs").join(format!("{file}.log"));
        let log = LogSink::open(&self.d().logs, &key, &path).await?;
        log.info(why).await;
        let r = self.bring_up(&t, &dep, &log).await;
        if let Err(e) = &r {
            log_error(&log, e).await;
            // a versão continua sendo a ativa; quem falhou foi a partida
            repo::set_deploy_status(&self.d().db, &dep.id, DeployStatus::Ready).await?;
        }
        self.d().logs.close(&key);
        r
    }

    pub async fn restart(&self, project_id: &str) -> Result<()> {
        let _guard = self.try_lock(project_id, None)?;
        let t = self.target(project_id, None).await?;
        t.active().context("este projeto ainda não tem deploy")?;
        self.d().drivers.get(t.project.driver).stop(&t.project, &t.key()).await?;
        self.start_active(project_id, None, "control", "reiniciando").await
    }

    /// Tira a produção do ar. Um deploy em andamento é cancelado.
    pub async fn stop(&self, project_id: &str) -> Result<()> {
        self.cancel_pending(project_id, None, "o projeto foi parado").await?;
        let lock = self.instance_lock(project_id, None);
        let _guard = lock.lock().await;
        let t = self.target(project_id, None).await?;
        repo::set_desired_state(&self.d().db, project_id, DesiredState::Stopped).await?;
        self.d().proxy.sync().await?;
        self.d().drivers.get(t.project.driver).stop(&t.project, &t.key()).await
    }

    /// O driver do projeto mudou: o que está no ar pertence ao driver antigo.
    pub async fn driver_changed(&self, before: &Project) -> Result<()> {
        for p in repo::list_previews(&self.d().db, &before.id).await? {
            self.close_preview(before, &p, "o tipo de execução do projeto mudou").await?;
        }
        self.stop(&before.id).await
    }

    /// Para tudo, apaga o registro e os arquivos do projeto.
    pub async fn remove_project(&self, project: &Project) -> Result<()> {
        for p in repo::list_previews(&self.d().db, &project.id).await? {
            self.close_preview(project, &p, "o projeto foi removido").await?;
        }
        self.stop(&project.id).await?;
        let lock = self.instance_lock(&project.id, None);
        let _guard = lock.lock().await;
        let driver = self.d().drivers.get(project.driver);
        let mut tags: Vec<String> =
            repo::env_deployments(&self.d().db, &project.id, None).await?.into_iter().filter_map(|d| d.image_tag).collect();
        tags.dedup();
        for t in tags {
            driver.cleanup(project, Some(&t)).await;
        }
        repo::delete_project(&self.d().db, &project.id).await?;
        let _ = tokio::fs::remove_dir_all(self.d().cfg.project_dir(&project.slug)).await;
        self.d().proxy.sync().await
    }

    // ------------------------------------------------------------ previews

    /// Preview da branch: devolve o aberto, reabre um encerrado ou cria.
    pub async fn ensure_preview(&self, project: &Project, branch: &str) -> Result<Preview> {
        let db = &self.d().db;
        let lock = self.lock_for("previews");
        let _one = lock.lock().await;
        let existing = repo::find_preview(db, &project.id, branch).await?;
        if let Some(p) = existing.as_ref().filter(|p| p.closed_at.is_none()) {
            return Ok(p.clone());
        }
        let domain = settings::load(db, &self.d().cfg).await?.preview_domain;
        let mut taken: Vec<String> = repo::all_domains(db).await?.into_iter().map(|(h, _)| h).collect();
        taken.extend(repo::open_previews(db).await?.into_iter().filter_map(|p| p.hostname));
        let slugs = repo::preview_slugs(db, &project.id).await?;

        let mut chosen = None;
        for force in [false, true] {
            let slug = match &existing {
                Some(p) => p.slug.clone(),
                None => preview_slug(&project.slug, branch, force),
            };
            let host = domain.as_ref().map(|d| preview_hostname(&project.slug, &slug, d));
            if (existing.is_some() || !slugs.contains(&slug)) && !host.as_ref().is_some_and(|h| taken.contains(h)) {
                chosen = Some((slug, host));
                break;
            }
        }
        let (slug, host) = chosen.with_context(|| format!("não há endereço livre para o preview de {branch}"))?;
        let port = self.d().ports.reserve(db, self.d().cfg.port_range).await?;
        let preview = repo::upsert_preview(db, &project.id, branch, &slug, port.port, host.as_deref()).await?;
        if let (Some(cf), Some(h)) = (self.d().cloudflare.current(), &preview.hostname) {
            if let Err(e) = cf.publish(h, self.d().cfg.proxy_port()).await {
                tracing::warn!(host = %h, error = %format!("{e:#}"), "não consegui publicar o endereço do preview");
            }
        }
        Ok(preview)
    }

    /// Encerra o preview: para, apaga as releases e solta a porta e o endereço.
    pub async fn close_preview(&self, project: &Project, preview: &Preview, reason: &str) -> Result<()> {
        let db = &self.d().db;
        self.cancel_pending(&project.id, Some(&preview.id), reason).await?;
        let lock = self.instance_lock(&project.id, Some(&preview.id));
        let _guard = lock.lock().await;
        let preview = repo::get_preview(db, &preview.id).await?;
        if preview.closed_at.is_some() {
            return Ok(());
        }
        let driver = self.d().drivers.get(project.driver);
        driver.stop(project, &instance_key(project, Some(&preview))).await?;
        let project_dir = self.d().cfg.project_dir(&project.slug);
        for d in repo::env_deployments(db, &project.id, Some(&preview.id)).await? {
            if let Some(path) = &d.release_path {
                source::remove_release(&project_dir, std::path::Path::new(path)).await;
                repo::clear_release(db, path).await?;
            }
            driver.cleanup(project, d.image_tag.as_deref()).await;
        }
        repo::close_preview(db, &preview.id).await?;
        self.d().proxy.sync().await?;
        if let (Some(cf), Some(h)) = (self.d().cloudflare.current(), &preview.hostname) {
            if let Err(e) = cf.unpublish(h).await {
                tracing::warn!(host = %h, error = %format!("{e:#}"), "não consegui remover o endereço do preview");
            }
        }
        self.comment(project, &preview, &format!("**RustBerth** · preview de **{}** encerrado: {reason}.", project.name)).await;
        Ok(())
    }

    // ------------------------------------------------------------ GitHub

    /// Endereço em que a instância atende: o domínio ou a porta local.
    fn url_of(t: &Target) -> String {
        let host = match &t.preview {
            Some(p) => p.hostname.clone(),
            None => t.project.hostname.clone(),
        };
        host.map_or_else(|| format!("http://127.0.0.1:{}", t.port()), |h| format!("https://{h}"))
    }

    /// Status no commit e comentário no PR. Falha aqui não derruba o deploy.
    async fn notify(&self, deploy_id: &str, log: Option<&LogSink>) {
        let work = async {
            let db = &self.d().db;
            let dep = repo::get_deployment(db, deploy_id).await?;
            let t = self.target(&dep.project_id, dep.preview_id.as_deref()).await?;
            let (SourceType::Github, Some(repo_url)) = (t.project.source_type, &t.project.repo_url) else { return Ok(()) };
            // cancelado antes do fetch: o commit só é conhecido se veio do webhook
            let is_sha = |r: &&String| r.len() == 40 && r.chars().all(|c| c.is_ascii_hexdigit());
            let Some(sha) = dep.commit_sha.clone().or_else(|| dep.git_ref.as_ref().filter(is_sha).cloned()) else { return Ok(()) };
            let (state, text) = match dep.status {
                DeployStatus::Ready | DeployStatus::Superseded => ("success", "no ar".to_string()),
                DeployStatus::Failed => ("failure", "o deploy falhou".to_string()),
                DeployStatus::Cancelled => ("error", format!("cancelado: {}", dep.error.as_deref().unwrap_or(""))),
                _ => ("pending", "publicando…".to_string()),
            };
            let panel = settings::load(db, &self.d().cfg).await?.public_url;
            let logs = panel.map(|p| format!("{p}/deployments/{}", dep.id));
            let context = match &t.preview {
                Some(_) => format!("rustberth/{} (preview)", t.project.slug),
                None => format!("rustberth/{}", t.project.slug),
            };
            self.d().github.set_status(repo_url, &sha, state, &context, &text, logs.as_deref()).await?;
            if let Some(p) = &t.preview {
                let url = Self::url_of(&t);
                let mut body = format!(
                    "**RustBerth** · preview de **{}**\n\n| | |\n|---|---|\n| Estado | {text} |\n| Endereço | {url} |\n| Commit | `{}` |\n",
                    t.project.name,
                    &sha[..7]
                );
                if let Some(l) = logs {
                    body.push_str(&format!("| Logs | [abrir no painel]({l}) |\n"));
                }
                self.comment(&t.project, p, &body).await;
            }
            anyhow::Ok(())
        };
        let r = tokio::time::timeout(Duration::from_secs(10), work).await;
        let err = match r {
            Ok(Ok(())) => return,
            Ok(Err(e)) => format!("{e:#}"),
            Err(_) => "o GitHub demorou para responder".into(),
        };
        tracing::warn!(deploy = %deploy_id, error = %err, "não consegui avisar o GitHub");
        if let Some(log) = log {
            log.line(format!("⚠ não consegui avisar o GitHub: {err}")).await;
        }
    }

    /// Mantém um só comentário por PR.
    async fn comment(&self, project: &Project, preview: &Preview, body: &str) {
        let work = async {
            let lock = self.lock_for(&format!("comentario/{}", preview.id));
            let _one = lock.lock().await;
            let preview = repo::get_preview(&self.d().db, &preview.id).await?;
            let (Some(pr), Some(url)) = (preview.pr_number, &project.repo_url) else { return Ok(()) };
            let id = self.d().github.upsert_comment(url, pr, preview.comment_id, body).await?;
            if let Some(id) = id.filter(|i| Some(*i) != preview.comment_id) {
                repo::set_preview_comment(&self.d().db, &preview.id, id).await?;
            }
            anyhow::Ok(())
        };
        if let Err(e) = work.await {
            tracing::warn!(preview = %preview.id, error = %format!("{e:#}"), "não consegui comentar no PR");
        }
    }

    /// Push numa branch: produção se for a do projeto, senão preview.
    pub async fn on_push(&self, project: &Project, branch: &str, sha: &str) -> Result<Option<Deployment>> {
        if branch == project.branch {
            if !project.auto_deploy {
                return Ok(None);
            }
            return Ok(Some(self.enqueue(project, None, DeployTrigger::Webhook, Some(sha), Some(branch)).await?));
        }
        if !project.previews_enabled {
            return Ok(None);
        }
        self.deploy_preview(project, branch, sha, None).await
    }

    /// PR aberto ou atualizado. O GitHub também manda o push da mesma branch: o que chegar
    /// primeiro cria o deploy e o outro só liga o PR ao preview.
    pub async fn on_pull_request(&self, project: &Project, branch: &str, sha: &str, pr: i64) -> Result<Option<Deployment>> {
        if !project.previews_enabled || branch == project.branch {
            return Ok(None);
        }
        self.deploy_preview(project, branch, sha, Some(pr)).await
    }

    async fn deploy_preview(&self, project: &Project, branch: &str, sha: &str, pr: Option<i64>) -> Result<Option<Deployment>> {
        let lock = self.lock_for(&format!("webhook/{}", project.id));
        let _one = lock.lock().await;
        let preview = self.ensure_preview(project, branch).await?;
        if let Some(pr) = pr {
            repo::set_preview_pr(&self.d().db, &preview.id, pr).await?;
        }
        let last = repo::env_deployments(&self.d().db, &project.id, Some(&preview.id)).await?.into_iter().next();
        if let Some(d) = last {
            let same = d.git_ref.as_deref() == Some(sha) || d.commit_sha.as_deref() == Some(sha);
            if same && !matches!(d.status, DeployStatus::Failed | DeployStatus::Cancelled) && d.created_at >= preview.created_at {
                self.notify(&d.id, None).await; // o comentário no PR recém-aberto
                return Ok(None);
            }
        }
        Ok(Some(self.enqueue(project, Some(&preview), DeployTrigger::Webhook, Some(sha), Some(branch)).await?))
    }

    // ------------------------------------------------------------ manutenção

    async fn adopt(&self, t: &Target) -> Result<bool> {
        let dep = repo::get_deployment(&self.d().db, t.active().unwrap_or_default()).await?;
        let ctx = self.ctx_for(t, &dep, t.port()).await?;
        let path = self.d().cfg.project_dir(&t.project.slug).join("logs").join("boot.log");
        let log = LogSink::open(&self.d().logs, &format!("boot-{}", t.key()), &path).await?;
        let up = self.d().drivers.get(t.project.driver).adopt(&ctx, &log).await;
        if up {
            // a porta fixa pode ter ficado livre agora
            self.d().proxy.sync().await?;
        }
        Ok(up)
    }

    /// Guarda as `keep_releases` versões mais recentes da produção e só a atual de cada preview.
    async fn prune(&self, t: &Target, active_id: &str) {
        let db = &self.d().db;
        let Ok(deps) = repo::env_deployments(db, &t.project.id, t.preview_id()).await else { return };
        let keep = if t.preview.is_some() { 1 } else { self.d().cfg.keep_releases.max(1) };
        let active = deps.iter().find(|d| d.id == active_id).and_then(|d| d.release_path.clone());
        let mut seen: Vec<String> = active.into_iter().collect();
        let project_dir = self.d().cfg.project_dir(&t.project.slug);
        for d in deps {
            let Some(path) = d.release_path else { continue };
            if seen.contains(&path) {
                continue;
            }
            seen.push(path.clone());
            if seen.len() <= keep {
                continue;
            }
            source::remove_release(&project_dir, std::path::Path::new(&path)).await;
            let _ = repo::clear_release(db, &path).await;
            self.d().drivers.get(t.project.driver).cleanup(&t.project, d.image_tag.as_deref()).await;
        }
    }

    /// Na inicialização: sobe de novo o que deveria estar rodando.
    pub async fn reconcile(&self) {
        let db = &self.d().db;
        match repo::fail_interrupted(db).await {
            Ok(n) if n > 0 => tracing::warn!("{n} deploy(s) interrompidos pelo reinício"),
            Err(e) => tracing::error!(error = %e, "não consegui encerrar os deploys interrompidos"),
            _ => {}
        }
        let _ = self.d().proxy.sync().await;
        let mut wanted: Vec<(String, Option<String>)> = vec![];
        for p in repo::list_projects(db).await.unwrap_or_default() {
            if p.desired_state == DesiredState::Running && p.active_deployment_id.is_some() {
                wanted.push((p.id, None));
            }
        }
        for p in repo::open_previews(db).await.unwrap_or_default() {
            if p.active_deployment_id.is_some() {
                wanted.push((p.project_id, Some(p.id)));
            }
        }
        for (pid, vid) in wanted {
            // chegou um deploy antes: ele mesmo coloca a versão nova no ar
            let Ok(_guard) = self.try_lock(&pid, vid.as_deref()) else { continue };
            let Ok(t) = self.target(&pid, vid.as_deref()).await else { continue };
            // container com política de reinício, ou processo no agente
            match self.adopt(&t).await {
                Ok(true) => continue,
                Ok(false) => {}
                Err(e) => tracing::warn!(project = %t.key(), error = %format!("{e:#}"), "não consegui conferir o que está no ar"),
            }
            if let Err(e) = self.start_active(&pid, vid.as_deref(), "boot", "reiniciando após o boot do RustBerth").await {
                tracing::warn!(project = %t.key(), error = %format!("{e:#}"), "falha ao reiniciar no boot");
            }
        }
    }
}

/// Espera o pedido de cancelamento e devolve o motivo. Nunca termina se não houver um.
async fn cancelled(rx: &mut watch::Receiver<Option<String>>) -> String {
    loop {
        if let Some(r) = rx.borrow_and_update().clone() {
            return r;
        }
        if rx.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

/// Últimas linhas escritas no arquivo depois de `from`.
fn tail_since(path: &std::path::Path, from: u64, max: usize) -> Vec<String> {
    use std::io::{Read, Seek, SeekFrom};
    let read = || -> std::io::Result<Vec<u8>> {
        let mut f = std::fs::File::open(path)?;
        let len = f.metadata()?.len();
        // o arquivo pode ter sido rotacionado no caminho
        let start = if from > len { 0 } else { from }.max(len.saturating_sub(64 * 1024));
        f.seek(SeekFrom::Start(start))?;
        let mut buf = vec![];
        f.read_to_end(&mut buf)?;
        Ok(buf)
    };
    let text = String::from_utf8_lossy(&read().unwrap_or_default()).to_string();
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(max)..].iter().map(|l| l.to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nome_do_preview() {
        assert_eq!(preview_slug("app", "feature/Login", false), "feature-login");
        assert_ne!(preview_slug("app", "feature/login", true), preview_slug("app", "feature-login", true));
        assert!(preview_slug("app", "日本", false).starts_with('b'));
        let longo = "x".repeat(200);
        for p in ["app", &"p".repeat(90)] {
            let s = preview_slug(p, &longo, false);
            let host = preview_hostname(p, &s, "cliente.com");
            assert!(host.split('.').next().unwrap().len() <= 63, "{host}");
            assert!(normalize_hostname(&host).is_ok());
        }
    }
}
