//! Diagnóstico, configurações e ferramentas de build.

use crate::{
    error::{ApiError, ApiResult},
    settings::{self, Settings},
    state::AppState,
    system::Check,
    toolchains,
};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;

pub async fn doctor(State(st): State<AppState>) -> Json<Vec<Check>> {
    let cfg = st.cfg.clone();
    Json(tokio::task::spawn_blocking(move || crate::system::doctor(Some(&cfg))).await.unwrap_or_default())
}

pub async fn get_settings(State(st): State<AppState>) -> ApiResult<Json<Settings>> {
    Ok(Json(settings::load(&st.db, &st.cfg).await?))
}

pub async fn put_settings(State(st): State<AppState>, Json(s): Json<Settings>) -> ApiResult<Json<Settings>> {
    settings::save(&st.db, s).await?.map_err(ApiError::BadRequest)?;
    get_settings(State(st)).await
}

pub async fn toolchains(State(st): State<AppState>) -> Json<Vec<toolchains::Status>> {
    Json(st.toolchains.status().await)
}

#[derive(Deserialize, Default)]
pub struct InstallBody {
    /// Vazio = a versão fixada pelo RustBerth.
    #[serde(default)]
    pub version: Option<String>,
}

pub async fn install_toolchain(State(st): State<AppState>, Path(id): Path<String>, Json(b): Json<InstallBody>) -> ApiResult<StatusCode> {
    let tool = toolchains::tool(&id).ok_or(ApiError::NotFound)?;
    let version = b.version.filter(|v| !v.is_empty()).unwrap_or_else(|| tool.pinned.to_string());
    if !toolchains::valid_version(&version) {
        return Err(ApiError::BadRequest("versão inválida: use só números, como 26.15.1".into()));
    }
    if !st.toolchains.spawn_install(tool, version) {
        return Err(ApiError::Conflict(format!("{} já está sendo instalado", tool.name)));
    }
    Ok(StatusCode::ACCEPTED)
}
