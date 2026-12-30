use crate::{
    auth::{Limiter, Tickets}, cloudflare, config::Config, crypto::SecretBox, deploy::Deployer, drivers::Drivers, github::GitHub,
    logs::LogHub, metrics::Sampler, ports::PortPool, proxy::Proxy, toolchains::Toolchains, updates::Updater,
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
    pub cloudflare: cloudflare::Slot,
    pub toolchains: Arc<Toolchains>,
    pub limiter: Arc<Limiter>,
    pub metrics: Arc<Sampler>,
    pub updater: Arc<Updater>,
    pub tickets: Arc<Tickets>,
}
