use crate::{
    error::{ApiError, ApiResult},
    drivers::Usage,
    models::*,
    repo,
    state::AppState,
};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

pub async fn list(State(st): State<AppState>) -> ApiResult<Json<Vec<ProjectSummary>>> {
    Ok(Json(repo::list_project_summaries(&st.db).await?))
}

pub async fn get_one(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Project>> {
    Ok(Json(repo::get_project(&st.db, &id).await?))
}

pub async fn create(
    State(st): State<AppState>,
    Json(input): Json<ProjectInput>,
) -> ApiResult<(StatusCode, Json<Project>)> {
    let mut input = input;
    if let Some(u) = &input.repo_url {
        input.repo_url = Some(super::catalog::normalize_url(u));
    }
    input.validate().map_err(ApiError::BadRequest)?;
    let host = match input.hostname.as_deref().filter(|h| !h.trim().is_empty()) {
        Some(h) => Some(super::domains::check_free(&st, h).await?),
        None => None,
    };
    let port = st.ports.reserve(&st.db, st.cfg.port_range).await?;
    let project = repo::insert_project(&st.db, &input, port.port).await?;
    if let Some(h) = host {
        super::domains::attach(&st, &project, &h).await?;
    }
    Ok((StatusCode::CREATED, Json(repo::get_project(&st.db, &project.id).await?)))
}

pub async fn update(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(input): Json<ProjectInput>,
) -> ApiResult<Json<Project>> {
    let mut input = input;
    if let Some(u) = &input.repo_url {
        input.repo_url = Some(super::catalog::normalize_url(u));
    }
    input.validate().map_err(ApiError::BadRequest)?;
    let before = repo::get_project(&st.db, &id).await?;
    if before.driver != input.driver {
        st.deployer.driver_changed(&before).await?;
    }
    Ok(Json(repo::update_project(&st.db, &before.id, &input).await?))
}

pub async fn remove(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<StatusCode> {
    let p = repo::get_project(&st.db, &id).await?;
    let domains = repo::list_domains(&st.db, &p.id).await?;
    st.deployer.stop(&p.id).await?;
    for d in &domains {
        super::domains::detach(&st, d).await?;
    }
    st.deployer.remove_project(&p).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// CPU e memória por instância (`slug` ou `slug--preview`).
pub async fn usage(State(st): State<AppState>) -> Json<HashMap<String, Usage>> {
    Json(st.drivers.usage().await.into_iter().collect())
}

// ---------- env ----------

pub async fn get_env(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Vec<EnvVar>>> {
    let p = repo::get_project(&st.db, &id).await?;
    Ok(Json(repo::get_env(&st.db, &st.secrets, &p.id).await?))
}

pub async fn put_env(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(vars): Json<Vec<EnvVar>>,
) -> ApiResult<StatusCode> {
    let p = repo::get_project(&st.db, &id).await?;
    for v in &vars {
        let valid = !v.key.is_empty()
            && v.key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !v.key.starts_with(|c: char| c.is_ascii_digit());
        if !valid {
            return Err(ApiError::BadRequest(format!("chave inválida: {}", v.key)));
        }
        if vars.iter().filter(|o| o.key == v.key && o.target == v.target).count() > 1 {
            return Err(ApiError::BadRequest(format!("a variável {} aparece duas vezes no mesmo ambiente", v.key)));
        }
    }
    repo::replace_env(&st.db, &st.secrets, &p.id, &vars).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------- ciclo de vida ----------

#[derive(Deserialize, Default)]
pub struct DeployBody {
    #[serde(rename = "ref")]
    pub git_ref: Option<String>,
    /// "cli" quando chamado pelo `rustberth deploy`.
    pub trigger: Option<DeployTrigger>,
}

pub async fn deploy(
    State(st): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<DeployBody>>,
) -> ApiResult<(StatusCode, Json<Deployment>)> {
    let p = repo::get_project(&st.db, &id).await?;
    let body = body.map(|b| b.0).unwrap_or_default();
    let trigger = body.trigger.unwrap_or(match p.source_type {
        SourceType::Local => DeployTrigger::Local,
        _ => DeployTrigger::Manual,
    });
    let dep = st.deployer.enqueue(&p, None, trigger, body.git_ref.as_deref(), None).await?;
    Ok((StatusCode::ACCEPTED, Json(dep)))
}

pub async fn start(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let p = repo::get_project(&st.db, &id).await?;
    st.deployer.start(&p.id).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn stop(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let p = repo::get_project(&st.db, &id).await?;
    st.deployer.stop(&p.id).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn restart(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let p = repo::get_project(&st.db, &id).await?;
    st.deployer.restart(&p.id).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn status(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<RuntimeStatus>> {
    let p = repo::get_project(&st.db, &id).await?;
    Ok(Json(st.drivers.get(p.driver).status(&p, &p.slug).await?))
}
