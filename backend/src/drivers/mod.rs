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
#[allow(dead_code)] // cfg fica disponível para drivers futuros
pub struct DeployCtx {
    pub cfg: Arc<Config>,
    pub project: Project,
    pub deployment_id: String,
    /// Pasta da release (`releases/<id>`).
    pub release_dir: PathBuf,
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
        self.project.port().unwrap_or(0)
    }
}

/// Resultado do build que precisa ser persistido no deploy.
#[derive(Default)]
pub struct BuildOutput {
    pub image_tag: Option<String>,
}

#[async_trait]
#[allow(dead_code)] // kind/restart fazem parte do contrato público
pub trait BerthDriver: Send + Sync {
    fn kind(&self) -> DriverKind;

    /// Constrói a release (install/build, venv, docker build...).
    async fn build(&self, ctx: &DeployCtx, log: &LogSink) -> Result<BuildOutput>;

    /// Coloca a release no ar (substituindo a anterior).
    async fn start(&self, ctx: &DeployCtx, log: &LogSink) -> Result<()>;

    /// Tira o projeto do ar.
    async fn stop(&self, project: &Project) -> Result<()>;

    async fn restart(&self, ctx: &DeployCtx, log: &LogSink) -> Result<()> {
        self.stop(&ctx.project).await?;
        self.start(ctx, log).await
    }

    async fn status(&self, project: &Project) -> Result<RuntimeStatus>;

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

    pub fn get(&self, kind: DriverKind) -> &dyn BerthDriver {
        match kind {
            DriverKind::Static => &self.static_site,
            DriverKind::Container => &self.container,
            DriverKind::Native => &self.native,
        }
    }
}
