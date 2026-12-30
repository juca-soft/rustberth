use crate::{
    error::{ApiError, ApiResult},
    models::{Deployment, DeployTrigger, Preview, SourceType},
    repo,
    state::AppState,
};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;

pub async fn list(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Vec<Deployment>>> {
    let p = repo::get_project(&st.db, &id).await?;
    Ok(Json(repo::list_deployments(&st.db, &p.id, 50).await?))
}

pub async fn get_one(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Deployment>> {
    Ok(Json(repo::get_deployment(&st.db, &id).await?))
}

pub async fn rollback(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Deployment>> {
    Ok(Json(st.deployer.rollback(&id).await?))
}

pub async fn cancel(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<StatusCode> {
    repo::get_deployment(&st.db, &id).await?;
    if !st.deployer.cancel(&id, "cancelado no painel") {
        return Err(ApiError::Conflict("tarde demais para cancelar: este deploy já está subindo ou terminou".into()));
    }
    Ok(StatusCode::ACCEPTED)
}

/// Refaz o mesmo commit no mesmo ambiente.
pub async fn redeploy(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<(StatusCode, Json<Deployment>)> {
    let old = repo::get_deployment(&st.db, &id).await?;
    let p = repo::get_project(&st.db, &old.project_id).await?;
    let preview = match &old.preview_id {
        Some(_) => {
            let branch = old.branch.as_deref().unwrap_or_default();
            Some(st.deployer.ensure_preview(&p, branch).await?)
        }
        None => None,
    };
    let trigger = if p.source_type == SourceType::Local { DeployTrigger::Local } else { DeployTrigger::Manual };
    let git_ref = old.commit_sha.as_deref().or(old.git_ref.as_deref());
    let dep = st.deployer.enqueue(&p, preview.as_ref(), trigger, git_ref, old.branch.as_deref()).await?;
    Ok((StatusCode::ACCEPTED, Json(dep)))
}

/// Leva o commit de um preview para a produção. Faz outro build: as variáveis são outras.
pub async fn promote(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<(StatusCode, Json<Deployment>)> {
    let old = repo::get_deployment(&st.db, &id).await?;
    if old.preview_id.is_none() {
        return Err(ApiError::BadRequest("este deploy já é de produção".into()));
    }
    let sha = old.commit_sha.as_deref().ok_or_else(|| ApiError::BadRequest("este deploy não tem commit".into()))?;
    let p = repo::get_project(&st.db, &old.project_id).await?;
    let dep = st.deployer.enqueue(&p, None, DeployTrigger::Manual, Some(sha), old.branch.as_deref()).await?;
    Ok((StatusCode::ACCEPTED, Json(dep)))
}

// ---------- previews ----------

pub async fn previews(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Vec<Preview>>> {
    let p = repo::get_project(&st.db, &id).await?;
    Ok(Json(repo::list_previews(&st.db, &p.id).await?))
}

#[derive(Deserialize)]
pub struct PreviewBody {
    pub branch: String,
}

/// Abre um preview à mão, sem esperar push.
pub async fn create_preview(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(b): Json<PreviewBody>,
) -> ApiResult<(StatusCode, Json<Deployment>)> {
    let p = repo::get_project(&st.db, &id).await?;
    let branch = b.branch.trim();
    if p.source_type == SourceType::Local {
        return Err(ApiError::BadRequest("projetos de pasta local não têm branches".into()));
    }
    if branch.is_empty() || branch.starts_with('-') || branch.contains(char::is_whitespace) {
        return Err(ApiError::BadRequest("informe o nome da branch".into()));
    }
    if branch == p.branch {
        return Err(ApiError::BadRequest(format!("{branch} é a branch de produção")));
    }
    let preview = st.deployer.ensure_preview(&p, branch).await?;
    let dep = st.deployer.enqueue(&p, Some(&preview), DeployTrigger::Manual, None, None).await?;
    Ok((StatusCode::ACCEPTED, Json(dep)))
}

pub async fn close_preview(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<StatusCode> {
    let preview = repo::get_preview(&st.db, &id).await?;
    let p = repo::get_project(&st.db, &preview.project_id).await?;
    st.deployer.close_preview(&p, &preview, "encerrado no painel").await?;
    Ok(StatusCode::NO_CONTENT)
}
