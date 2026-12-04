//! Frameworks, inspeção de repositório, deploys de todos os projetos e informações do sistema.

use crate::{
    error::{ApiError, ApiResult},
    frameworks::{self, Preset},
    inspect::{self, InspectResult},
    models::{DeploymentRow, SourceType},
    repo,
    state::AppState,
};
use axum::{
    extract::{Query, State},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::PathBuf;

pub async fn list_frameworks() -> Json<Vec<Preset>> {
    Json(frameworks::presets())
}

#[derive(Deserialize)]
pub struct InspectBody {
    pub source_type: SourceType,
    pub repo_url: Option<String>,
    pub branch: Option<String>,
    pub local_path: Option<String>,
}

pub async fn inspect_repo(State(st): State<AppState>, Json(body): Json<InspectBody>) -> ApiResult<Json<InspectResult>> {
    let result = match body.source_type {
        SourceType::Local => {
            let path = PathBuf::from(body.local_path.filter(|p| !p.trim().is_empty()).ok_or_else(|| ApiError::BadRequest("informe o caminho da pasta".into()))?);
            tokio::task::spawn_blocking(move || inspect::local(&path)).await.map_err(anyhow::Error::from)?
        }
        SourceType::Github | SourceType::Git => {
            let url = body.repo_url.filter(|u| !u.trim().is_empty()).ok_or_else(|| ApiError::BadRequest("informe a URL do repositório".into()))?;
            let url = normalize_url(&url);
            let token = (body.source_type == SourceType::Github)
                .then(|| st.cfg.github.as_ref().and_then(|g| g.token.clone()))
                .flatten();
            let cache = st.cfg.data_dir.join("cache").join("inspect");
            let branch = body.branch;
            tokio::task::spawn_blocking(move || inspect::git_repo(&url, branch.as_deref(), &cache, token.as_deref()))
                .await
                .map_err(anyhow::Error::from)?
        }
    };
    result.map(Json).map_err(|e| ApiError::BadRequest(format!("{e:#}")))
}

/// `github.com/user/repo` ou `user/repo` → URL https clonável.
pub fn normalize_url(input: &str) -> String {
    let s = input.trim().trim_end_matches('/');
    if s.starts_with("http://") || s.starts_with("https://") || s.starts_with("git@") || s.starts_with("ssh://") {
        return s.to_string();
    }
    if s.starts_with("github.com/") || s.starts_with("gitlab.com/") {
        return format!("https://{s}");
    }
    if s.split('/').count() == 2 && !s.contains(' ') && !s.contains('.') {
        return format!("https://github.com/{s}.git");
    }
    s.to_string()
}

#[derive(Deserialize)]
pub struct ListQuery {
    pub limit: Option<i64>,
}

pub async fn all_deployments(State(st): State<AppState>, Query(q): Query<ListQuery>) -> ApiResult<Json<Vec<DeploymentRow>>> {
    Ok(Json(repo::list_all_deployments(&st.db, q.limit.unwrap_or(100).clamp(1, 500)).await?))
}

/// Configuração sem segredos, para a tela de Configurações.
pub async fn system_info(State(st): State<AppState>) -> Json<Value> {
    let c = &st.cfg;
    Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "listen": c.listen,
        "data_dir": c.data_dir,
        "port_range": c.port_range,
        "keep_releases": c.keep_releases,
        "container_command": c.container.command.join(" "),
        "agent_listen": c.agent.listen,
        "github": c.github.as_ref().map(|g| json!({ "token": g.token.is_some() })),
        "cloudflare": c.cloudflare.as_ref().map(|cf| json!({ "account_id": cf.account_id, "tunnel_id": cf.tunnel_id })),
    }))
}

#[cfg(test)]
mod tests {
    use super::normalize_url;

    #[test]
    fn urls() {
        assert_eq!(normalize_url("josuejuca/jucasoft-web"), "https://github.com/josuejuca/jucasoft-web.git");
        assert_eq!(normalize_url("github.com/a/b"), "https://github.com/a/b");
        assert_eq!(normalize_url("https://github.com/a/b.git/"), "https://github.com/a/b.git");
    }
}
