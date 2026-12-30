//! Abstração do ciclo de vida das aplicações.

pub mod container;
pub mod native;
pub mod static_site;

use crate::{
    config::Config,
    logs::LogSink,
    models::{DriverKind, Project, RuntimeStatus},
};
use anyhow::Result;
use async_trait::async_trait;
use std::{path::PathBuf, sync::Arc};

/// Tudo que um driver precisa para construir/subir uma release.
#[derive(Clone)]
#[allow(dead_code)] // cfg fica disponível para os drivers
pub struct DeployCtx {
    pub cfg: Arc<Config>,
    pub project: Project,
    pub deployment_id: String,
    /// Pasta da release (`releases/<id>`).
    pub release_dir: PathBuf,
    /// Instância: o slug em produção, `<slug>--<preview>` num preview. Nomeia container e processo.
    pub key: String,
    /// Porta em 127.0.0.1 onde esta versão deve atender.
    pub port: u16,
    /// stdout/stderr da aplicação.
    pub runtime_log: PathBuf,
    /// Pasta do projeto (`projects/<slug>`).
    pub project_dir: PathBuf,
    /// Env vars de build (escopo build|both).
    pub build_env: Vec<(String, String)>,
    /// Env vars de execução (escopo runtime|both) + PORT.
    pub runtime_env: Vec<(String, String)>,
    /// Tag da imagem (driver container), quando já construída.
    pub image_tag: Option<String>,
}

impl DeployCtx {
    /// Diretório de trabalho real (considera `root_dir` em monorepos).
    pub fn work_dir(&self) -> PathBuf {
        if self.project.root_dir.is_empty() {
            self.release_dir.clone()
        } else {
            self.release_dir.join(&self.project.root_dir)
        }
    }

    pub fn port(&self) -> u16 {
        self.port
    }
}

#[derive(Debug, Clone, Copy, Default, serde::Serialize)]
pub struct Usage {
    pub cpu_percent: Option<f64>,
    pub memory_mb: f64,
}

/// Resultado do build que precisa ser persistido no deploy.
#[derive(Default)]
pub struct BuildOutput {
    pub image_tag: Option<String>,
}

#[async_trait]
#[allow(dead_code)] // kind faz parte do contrato público
pub trait BerthDriver: Send + Sync {
    fn kind(&self) -> DriverKind;

    /// Constrói a release (install/build, venv, docker build...).
    async fn build(&self, ctx: &DeployCtx, log: &LogSink) -> Result<BuildOutput>;

    /// `true`: a versão nova roda ao lado da antiga, em outra porta, até o tráfego virar.
    fn side_by_side(&self, _project: &Project) -> bool {
        false
    }

    /// Coloca a release no ar em `ctx.port`. Sem `side_by_side`, substitui a anterior.
    async fn start(&self, ctx: &DeployCtx, log: &LogSink) -> Result<()>;

    /// A versão que acabou de subir continua viva?
    async fn alive(&self, _ctx: &DeployCtx) -> bool {
        true
    }

    /// O RustBerth reiniciou: se esta versão continua no ar, volta a cuidar dela. `false` = subir.
    async fn adopt(&self, ctx: &DeployCtx, _log: &LogSink) -> bool {
        matches!(self.status(&ctx.project, &ctx.key).await, Ok(RuntimeStatus::Running { .. }))
    }

    /// (`side_by_side`) O tráfego já virou: encerra as outras versões da instância.
    async fn retire(&self, _ctx: &DeployCtx, _log: &LogSink) {}

    /// (`side_by_side`) A versão nova falhou: remove só ela.
    async fn discard(&self, _ctx: &DeployCtx) {}

    /// Tira a instância do ar.
    async fn stop(&self, project: &Project, key: &str) -> Result<()>;

    async fn status(&self, project: &Project, key: &str) -> Result<RuntimeStatus>;

    /// CPU (% de um núcleo) e memória por instância.
    async fn usage(&self) -> Vec<(String, Usage)> {
        vec![]
    }

    /// Limpeza de artefatos de uma release antiga (ex.: imagem docker).
    async fn cleanup(&self, _project: &Project, _image_tag: Option<&str>) {}
}

/// Conjunto de drivers disponíveis nesta instância.
pub struct Drivers {
    pub static_site: static_site::StaticDriver,
    pub container: container::ContainerDriver,
    pub native: native::NativeDriver,
}

impl Drivers {
    pub fn new(cfg: Arc<Config>) -> Self {
        Self {
            static_site: static_site::StaticDriver::default(),
            container: container::ContainerDriver::new(cfg.clone()),
            native: native::NativeDriver::new(cfg),
        }
    }

    pub async fn usage(&self) -> Vec<(String, Usage)> {
        let (mut a, b) = tokio::join!(self.container.usage(), self.native.usage());
        a.extend(b);
        a
    }

    pub fn get(&self, kind: DriverKind) -> &dyn BerthDriver {
        match kind {
            DriverKind::Static => &self.static_site,
            DriverKind::Container => &self.container,
            DriverKind::Native => &self.native,
        }
    }
}
