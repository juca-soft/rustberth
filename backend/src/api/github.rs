use crate::{
    error::{ApiError, ApiResult},
    github::{list_repos, RepoSummary},
    state::AppState,
};
use axum::{extract::State, Json};

pub async fn repos(State(st): State<AppState>) -> ApiResult<Json<Vec<RepoSummary>>> {
    let token = st
        .cfg
        .github
        .as_ref()
        .and_then(|g| g.token.as_deref())
        .ok_or_else(|| ApiError::BadRequest("GitHub não configurado ([github] token no rustberth.toml)".into()))?;
    Ok(Json(list_repos(&st.http, token).await?))
}
