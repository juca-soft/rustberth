//! Diagnóstico, uso da máquina, configurações, ferramentas de build, atualização e remoção.

use crate::{
    error::{ApiError, ApiResult},
    helper::{self, Keep},
    metrics::Metrics,
    settings::{self, Settings},
    state::AppState,
    system::Check,
    toolchains, updates,
};
use axum::{
    extract::{ConnectInfo, Path, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::net::SocketAddr;

pub async fn doctor(State(st): State<AppState>) -> Json<Vec<Check>> {
    let cfg = st.cfg.clone();
    Json(tokio::task::spawn_blocking(move || crate::system::doctor(Some(&cfg))).await.unwrap_or_default())
}

pub async fn get_settings(State(st): State<AppState>) -> ApiResult<Json<Settings>> {
    Ok(Json(settings::load(&st.db, &st.cfg).await?))
}

/// Muda só os campos enviados.
pub async fn put_settings(State(st): State<AppState>, Json(changes): Json<Map<String, Value>>) -> ApiResult<Json<Settings>> {
    Ok(Json(settings::merge(&st.db, &st.cfg, changes).await?.map_err(ApiError::BadRequest)?))
}

/// Tudo o que o `rustberth status` e o aplicativo mostram, numa chamada.
pub async fn overview(State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let mut v = crate::manage::overview::stored(&st.db, &st.cfg).await?;
    let projects = crate::repo::list_projects(&st.db).await?;
    let states = futures::future::join_all(projects.iter().map(|p| async {
        let s = st.drivers.get(p.driver).status(p, &p.slug).await.ok()?;
        Some((p.slug.clone(), serde_json::to_value(s).ok()?["state"].clone()))
    }))
    .await;
    for (slug, state) in states.into_iter().flatten() {
        if let Some(p) = v["projects"].as_array_mut().into_iter().flatten().find(|p| p["slug"] == slug.as_str()) {
            p["state"] = state;
        }
    }
    let engine = st.cfg.container.command.clone();
    v["docker"] = serde_json::json!(tokio::task::spawn_blocking(move || crate::system::engine_version(&engine)).await.ok().flatten());
    let mut machine = serde_json::to_value(st.metrics.snapshot()).map_err(anyhow::Error::from)?;
    machine["history"] = Value::Null;
    v["machine"] = machine;
    v["update"] = serde_json::to_value(st.updater.status()).map_err(anyhow::Error::from)?;
    Ok(Json(v))
}

pub async fn metrics(State(st): State<AppState>) -> Json<Metrics> {
    Json(st.metrics.snapshot())
}

pub async fn finish_onboarding(State(st): State<AppState>) -> ApiResult<StatusCode> {
    settings::finish_onboarding(&st.db).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn update_status(State(st): State<AppState>) -> Json<updates::Status> {
    Json(st.updater.status())
}

pub async fn check_update(State(st): State<AppState>) -> Json<updates::Status> {
    st.updater.check().await;
    Json(st.updater.status())
}

pub async fn install_update(State(st): State<AppState>) -> ApiResult<StatusCode> {
    st.updater.install(&st.db).await.map_err(ApiError::Conflict)?;
    Ok(StatusCode::ACCEPTED)
}

#[derive(Deserialize)]
pub struct UninstallBody {
    pub password: String,
    /// Nome do servidor, digitado de novo.
    pub confirm: String,
    pub keep: Keep,
}

pub async fn uninstall(
    State(st): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(b): Json<UninstallBody>,
) -> ApiResult<StatusCode> {
    helper::available().map_err(|why| ApiError::Conflict(format!("{why}. Para remover: `sudo rustberth uninstall`")))?;
    if b.confirm.trim() != settings::load(&st.db, &st.cfg).await?.server_name {
        return Err(ApiError::BadRequest("digite o nome do servidor para confirmar".into()));
    }
    super::auth::confirm_password(&st, peer, &headers, b.password).await?;
    tracing::warn!(manter = ?b.keep, "remoção do RustBerth pedida pelo painel");
    helper::request(&helper::Request::Uninstall { keep: b.keep })?;
    Ok(StatusCode::ACCEPTED)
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
