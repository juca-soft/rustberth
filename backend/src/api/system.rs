//! Diagnóstico, configurações.

use crate::{
    error::{ApiError, ApiResult},
    settings::{self, Settings},
    state::AppState,
    system::Check,
};
use axum::{
    extract::State,
    Json,
};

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
