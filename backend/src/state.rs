use crate::{
    auth::Limiter, cloudflare::Cloudflare, config::Config, crypto::SecretBox, deploy::Deployer, drivers::Drivers, github::GitHub,
    logs::LogHub, ports::PortPool, proxy::Proxy, toolchains::Toolchains,
};
use sqlx::SqlitePool;
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub cfg: Arc<Config>,
    pub db: SqlitePool,
    pub secrets: SecretBox,
    pub logs: LogHub,
    pub drivers: Arc<Drivers>,
    pub deployer: Deployer,
    pub ports: PortPool,
    pub proxy: Arc<Proxy>,
    pub github: Arc<GitHub>,
    pub cloudflare: Option<Cloudflare>,
    pub toolchains: Arc<Toolchains>,
    pub limiter: Arc<Limiter>,
}
