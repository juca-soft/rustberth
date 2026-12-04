use crate::{
    error::{ApiError, ApiResult},
    logs::LogSink,
    models::*,
    ports, repo,
    state::AppState,
};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};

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
    let port = ports::allocate(&st.db, st.cfg.port_range).await?;
    let project = repo::insert_project(&st.db, &input, port).await?;
    sync_hostname(&st, None, &project).await;
    Ok((StatusCode::CREATED, Json(project)))
}

pub async fn update(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(input): Json<ProjectInput>,
) -> ApiResult<Json<Project>> {
    input.validate().map_err(ApiError::BadRequest)?;
    let before = repo::get_project(&st.db, &id).await?;
    if before.driver != input.driver {
        // troca de driver: derruba o que estiver rodando com o driver antigo
        let _ = st.drivers.get(before.driver).stop(&before).await;
    }
    let after = repo::update_project(&st.db, &before.id, &input).await?;
    sync_hostname(&st, before.hostname.as_deref(), &after).await;
    Ok(Json(after))
}

pub async fn remove(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<StatusCode> {
    let p = repo::get_project(&st.db, &id).await?;
    st.drivers.get(p.driver).stop(&p).await?;
    if let (Some(cf), Some(host)) = (&st.cloudflare, &p.hostname) {
        if let Err(e) = cf.unpublish(host).await {
            tracing::warn!(error = %format!("{e:#}"), "falha ao remover rota da Cloudflare");
        }
    }
    repo::delete_project(&st.db, &p.id).await?;
    let _ = tokio::fs::remove_dir_all(st.cfg.project_dir(&p.slug)).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Publica/despublica o hostname na Cloudflare quando ele muda.
/// Falha aqui não impede salvar o projeto (fica registrado no log do servidor).
async fn sync_hostname(st: &AppState, old: Option<&str>, project: &Project) {
    let Some(cf) = &st.cloudflare else { return };
    let new = project.hostname.as_deref();
    if old == new {
        return;
    }
    if let Some(old) = old {
        if let Err(e) = cf.unpublish(old).await {
            tracing::warn!(host = old, error = %format!("{e:#}"), "unpublish falhou");
        }
    }
    if let (Some(host), Some(port)) = (new, project.port()) {
        if let Err(e) = cf.publish(host, port).await {
            tracing::warn!(host, error = %format!("{e:#}"), "publish falhou");
        }
    }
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
    let dep = st.deployer.enqueue(&p, trigger, body.git_ref.as_deref()).await?;
    Ok((StatusCode::ACCEPTED, Json(dep)))
}

pub async fn start(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let p = repo::get_project(&st.db, &id).await?;
    let active = p
        .active_deployment_id
        .clone()
        .ok_or_else(|| ApiError::BadRequest("projeto ainda não tem deploy".into()))?;
    let log = control_log(&st, &p).await?;
    st.deployer.activate(&p, &active, &log).await?;
    repo::set_desired_state(&st.db, &p.id, DesiredState::Running).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn stop(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let p = repo::get_project(&st.db, &id).await?;
    st.drivers.get(p.driver).stop(&p).await?;
    repo::set_desired_state(&st.db, &p.id, DesiredState::Stopped).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn restart(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let p = repo::get_project(&st.db, &id).await?;
    st.drivers.get(p.driver).stop(&p).await?;
    start(State(st), Path(p.id)).await
}

pub async fn status(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<RuntimeStatus>> {
    let p = repo::get_project(&st.db, &id).await?;
    Ok(Json(st.drivers.get(p.driver).status(&p).await?))
}

async fn control_log(st: &AppState, p: &Project) -> ApiResult<LogSink> {
    let path = st.cfg.project_dir(&p.slug).join("logs").join("control.log");
    Ok(LogSink::open(&st.logs, &format!("control-{}", p.id), &path).await?)
}
