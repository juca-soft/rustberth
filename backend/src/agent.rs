//! `rustberth agent`: roda na sessão interativa do usuário (Windows) e executa os
//! processos `native` marcados com `desktop_session`. Escuta só em loopback, com token.

use crate::{
    config::Config,
    drivers::native::process::{LocalProcessHost, ProcessHost, ProcessSpec},
    error::{ApiError, ApiResult},
};
use anyhow::{bail, Context, Result};
use axum::{
    extract::{Path, Request, State},
    middleware::{self, Next},
    response::Response,
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Clone)]
struct AgentState {
    token: Arc<String>,
    host: Arc<LocalProcessHost>,
}

pub async fn run(cfg: Config) -> Result<()> {
    if cfg.agent.token.is_empty() {
        bail!("defina [agent] token no rustberth.toml");
    }
    if !cfg.agent.listen.starts_with("127.0.0.1") && !cfg.agent.listen.starts_with("[::1]") {
        bail!("o agente só pode escutar em loopback");
    }
    let state = AgentState { token: Arc::new(cfg.agent.token.clone()), host: Arc::new(LocalProcessHost::default()) };

    let app = Router::new()
        .route("/spawn", post(spawn))
        .route("/stop/{key}", post(stop))
        .route("/status/{key}", get(status))
        .route_layer(middleware::from_fn_with_state(state.clone(), auth))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(&cfg.agent.listen)
        .await
        .with_context(|| format!("agente: não consegui escutar em {} (porta em uso?)", cfg.agent.listen))?;
    tracing::info!("agente desktop em {} (sessão do usuário {})", cfg.agent.listen, whoami());
    axum::serve(listener, app).await?;
    Ok(())
}

fn whoami() -> String {
    std::env::var("USERNAME").or_else(|_| std::env::var("USER")).unwrap_or_else(|_| "?".into())
}

async fn auth(State(st): State<AgentState>, req: Request, next: Next) -> Result<Response, ApiError> {
    let ok = req
        .headers()
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(|t| t == st.token.as_str())
        .unwrap_or(false);
    if !ok {
        return Err(ApiError::Unauthorized);
    }
    Ok(next.run(req).await)
}

async fn spawn(State(st): State<AgentState>, Json(spec): Json<ProcessSpec>) -> ApiResult<Json<Value>> {
    tracing::info!(key = %spec.key, cmd = %spec.cmdline, "spawn");
    st.host.spawn(spec).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn stop(State(st): State<AgentState>, Path(key): Path<String>) -> ApiResult<Json<Value>> {
    st.host.stop(&key).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn status(State(st): State<AgentState>, Path(key): Path<String>) -> ApiResult<Json<Value>> {
    Ok(Json(serde_json::to_value(st.host.status(&key).await?).map_err(anyhow::Error::from)?))
}
