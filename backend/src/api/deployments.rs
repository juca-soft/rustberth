use crate::{error::ApiResult, models::Deployment, repo, state::AppState};
use axum::{
    extract::{Path, State},
    Json,
};

pub async fn list(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Vec<Deployment>>> {
    let p = repo::get_project(&st.db, &id).await?;
    Ok(Json(repo::list_deployments(&st.db, &p.id, 50).await?))
}

pub async fn get_one(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Deployment>> {
    Ok(Json(repo::get_deployment(&st.db, &id).await?))
}

pub async fn rollback(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Deployment>> {
    let target = repo::get_deployment(&st.db, &id).await?;
    let p = repo::get_project(&st.db, &target.project_id).await?;
    Ok(Json(st.deployer.rollback(&p, &target.id).await?))
}
