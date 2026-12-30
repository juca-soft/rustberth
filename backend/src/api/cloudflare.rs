//! Conexão com a Cloudflare pelo painel.

use crate::{
    config::CloudflareConfig,
    error::{ApiError, ApiResult},
    state::AppState,
};
use axum::{extract::State, http::StatusCode, Json};
use serde::Deserialize;
use serde_json::{json, Value};

pub async fn status(State(st): State<AppState>) -> Json<Value> {
    let cf = st.cloudflare.current();
    Json(json!({
        "connected": cf.is_some(),
        "account_id": cf.as_ref().map(|c| c.ids().0),
        "tunnel_id": cf.as_ref().map(|c| c.ids().1),
        "from_file": st.cloudflare.from_file().await,
    }))
}

#[derive(Deserialize)]
pub struct TokenBody {
    pub api_token: String,
}

pub async fn discover(State(st): State<AppState>, Json(b): Json<TokenBody>) -> ApiResult<Json<Value>> {
    let accounts = st.cloudflare.discover(b.api_token.trim()).await.map_err(|e| ApiError::BadRequest(format!("{e:#}")))?;
    if accounts.is_empty() {
        return Err(ApiError::BadRequest("este token não enxerga nenhuma conta. Confira as permissões dele".into()));
    }
    Ok(Json(json!(accounts)))
}

pub async fn connect(State(st): State<AppState>, Json(mut c): Json<CloudflareConfig>) -> ApiResult<StatusCode> {
    c.api_token = c.api_token.trim().into();
    // os ids entram no caminho da API
    if ![&c.account_id, &c.tunnel_id].iter().all(|v| !v.is_empty() && v.chars().all(|x| x.is_ascii_alphanumeric() || x == '-')) {
        return Err(ApiError::BadRequest("escolha a conta e o túnel".into()));
    }
    st.cloudflare.connect(c).await.map_err(|e| ApiError::BadRequest(format!("{e:#}")))?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn disconnect(State(st): State<AppState>) -> ApiResult<StatusCode> {
    st.cloudflare.disconnect().await?;
    Ok(StatusCode::NO_CONTENT)
}
