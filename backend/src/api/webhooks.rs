use crate::{
    error::{ApiError, ApiResult},
    github::{verify_signature, PushEvent},
    models::DeployTrigger,
    repo,
    state::AppState,
};
use axum::{body::Bytes, extract::State, http::HeaderMap, Json};
use serde_json::{json, Value};

/// POST /webhooks/github — única rota pública sem token; exige HMAC válido.
pub async fn github(State(st): State<AppState>, headers: HeaderMap, body: Bytes) -> ApiResult<Json<Value>> {
    let gh = st.cfg.github.as_ref().ok_or(ApiError::NotFound)?;
    let sig = headers.get("x-hub-signature-256").and_then(|v| v.to_str().ok());
    if !verify_signature(&gh.webhook_secret, &body, sig) {
        return Err(ApiError::Unauthorized);
    }

    match headers.get("x-github-event").and_then(|v| v.to_str().ok()) {
        Some("ping") => return Ok(Json(json!({ "ok": true, "pong": true }))),
        Some("push") => {}
        other => return Ok(Json(json!({ "ok": true, "ignored": other }))),
    }

    let ev: PushEvent = serde_json::from_slice(&body).map_err(|e| ApiError::BadRequest(e.to_string()))?;
    let Some(branch) = ev.branch() else {
        return Ok(Json(json!({ "ok": true, "ignored": "não é branch" })));
    };
    if ev.deleted == Some(true) {
        return Ok(Json(json!({ "ok": true, "ignored": "branch apagada" })));
    }

    let projects = repo::projects_for_push(&st.db, &ev.repository.full_name, branch).await?;
    let mut started = vec![];
    for p in projects {
        let dep = st.deployer.enqueue(&p, DeployTrigger::Webhook, Some(&ev.after)).await?;
        started.push(json!({ "project": p.slug, "deployment": dep.id }));
    }
    Ok(Json(json!({ "ok": true, "deployments": started })))
}
