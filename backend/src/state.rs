use crate::{
    cloudflare::Cloudflare, config::Config, crypto::SecretBox, deploy::Deployer, drivers::Drivers, logs::LogHub,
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
    pub cloudflare: Option<Cloudflare>,
    pub http: reqwest::Client,
}
