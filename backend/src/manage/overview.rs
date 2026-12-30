//! O resumo que o status, o app e a API mostram.

use crate::{config::Config, models::*, repo, settings};
use anyhow::Result;
use serde_json::{json, Value};
use sqlx::SqlitePool;

pub fn project_url(p: &Project) -> Option<String> {
    match (&p.hostname, p.internal_port) {
        (Some(h), _) if !h.is_empty() => Some(format!("https://{h}")),
        (_, Some(port)) => Some(format!("http://127.0.0.1:{port}")),
        _ => None,
    }
}

/// O que está no banco. Nenhum segredo: as conexões só dizem se existem.
pub async fn stored(db: &SqlitePool, cfg: &Config) -> Result<Value> {
    let projects: Vec<Value> = repo::list_project_summaries(db)
        .await?
        .into_iter()
        .map(|s| {
            let p = &s.project;
            json!({
                "id": p.id, "slug": p.slug, "name": p.name, "driver": p.driver, "framework": p.framework,
                "desired": p.desired_state, "url": project_url(p), "deployed": p.active_deployment_id.is_some(),
                "cpu_limit": p.cpu_limit, "memory_limit_mb": p.memory_limit_mb,
                "last_deploy": s.last_status.map(|st| json!({
                    "status": st, "trigger": s.last_trigger, "commit": s.last_commit_sha,
                    "message": s.last_commit_message, "at": s.last_deployed_at,
                })),
            })
        })
        .collect();
    let deployments: Vec<Value> = repo::list_all_deployments(db, 15).await?.iter().map(deployment).collect();
    let domains: Vec<String> = repo::published_hostnames(db).await?;
    let has = |key: &'static str| async move { repo::get_setting(db, key).await.map(|v| v.is_some_and(|v| !v.is_empty())) };
    Ok(json!({
        "projects": projects,
        "deployments": deployments,
        "domains": domains,
        "settings": settings::load(db, cfg).await?,
        "first_access": repo::count_users(db).await? == 0,
        "github": has("github_app").await? || cfg.github.as_ref().is_some_and(|g| g.token.is_some()),
        "cloudflare": has("cloudflare").await? || cfg.cloudflare.is_some(),
    }))
}

pub fn deployment(d: &DeploymentRow) -> Value {
    let x = &d.deployment;
    json!({
        "id": x.id, "project": d.project_slug, "project_name": d.project_name, "status": x.status, "trigger": x.trigger,
        "environment": x.environment, "branch": x.branch, "commit": x.commit_sha, "message": x.commit_message,
        "error": x.error, "created_at": x.created_at, "finished_at": x.finished_at,
        "active": d.project_active_id.as_deref() == Some(x.id.as_str()),
    })
}
