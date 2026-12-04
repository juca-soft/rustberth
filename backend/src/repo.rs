//! Acesso ao banco (consultas SQL).

use crate::{
    crypto::SecretBox,
    models::*,
};
use anyhow::Result;
use sqlx::SqlitePool;
use uuid::Uuid;

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

// ---------- projetos ----------

pub async fn list_projects(db: &SqlitePool) -> sqlx::Result<Vec<Project>> {
    sqlx::query_as("SELECT * FROM projects ORDER BY name").fetch_all(db).await
}

pub async fn list_project_summaries(db: &SqlitePool) -> sqlx::Result<Vec<ProjectSummary>> {
    sqlx::query_as(
        "SELECT p.*, d.status AS last_status, d.commit_message AS last_commit_message,
                d.commit_sha AS last_commit_sha, d.trigger AS last_trigger, d.created_at AS last_deployed_at
         FROM projects p
         LEFT JOIN deployments d ON d.id = (
             SELECT id FROM deployments WHERE project_id = p.id ORDER BY created_at DESC LIMIT 1)
         ORDER BY COALESCE(d.created_at, p.created_at) DESC",
    )
    .fetch_all(db)
    .await
}

pub async fn list_all_deployments(db: &SqlitePool, limit: i64) -> sqlx::Result<Vec<DeploymentRow>> {
    sqlx::query_as(
        "SELECT d.*, p.name AS project_name, p.slug AS project_slug, p.active_deployment_id AS project_active_id
         FROM deployments d JOIN projects p ON p.id = d.project_id
         ORDER BY d.created_at DESC LIMIT ?",
    )
    .bind(limit)
    .fetch_all(db)
    .await
}

pub async fn get_project(db: &SqlitePool, id_or_slug: &str) -> sqlx::Result<Project> {
    sqlx::query_as("SELECT * FROM projects WHERE id = ?1 OR slug = ?1")
        .bind(id_or_slug)
        .fetch_one(db)
        .await
}

pub async fn insert_project(db: &SqlitePool, input: &ProjectInput, port: u16) -> sqlx::Result<Project> {
    let id = Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO projects (id, name, slug, driver, source_type, repo_url, branch, local_path, root_dir,
            install_cmd, build_cmd, start_cmd, output_dir, dockerfile_path, container_port, internal_port,
            hostname, health_path, auto_deploy, desktop_session, framework)
         VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
    )
    .bind(&id)
    .bind(&input.name)
    .bind(input.resolved_slug())
    .bind(input.driver)
    .bind(input.source_type)
    .bind(&input.repo_url)
    .bind(&input.branch)
    .bind(&input.local_path)
    .bind(&input.root_dir)
    .bind(&input.install_cmd)
    .bind(&input.build_cmd)
    .bind(&input.start_cmd)
    .bind(&input.output_dir)
    .bind(&input.dockerfile_path)
    .bind(input.container_port)
    .bind(port as i64)
    .bind(&input.hostname)
    .bind(&input.health_path)
    .bind(input.auto_deploy)
    .bind(input.desktop_session)
    .bind(&input.framework)
    .execute(db)
    .await?;
    get_project(db, &id).await
}

pub async fn update_project(db: &SqlitePool, id: &str, input: &ProjectInput) -> sqlx::Result<Project> {
    // O slug não muda depois de criado (pastas, containers e CLI dependem dele).
    sqlx::query(
        "UPDATE projects SET name=?, driver=?, source_type=?, repo_url=?, branch=?, local_path=?, root_dir=?,
            install_cmd=?, build_cmd=?, start_cmd=?, output_dir=?, dockerfile_path=?, container_port=?,
            hostname=?, health_path=?, auto_deploy=?, desktop_session=?, framework=?, updated_at=?
         WHERE id=?",
    )
    .bind(&input.name)
    .bind(input.driver)
    .bind(input.source_type)
    .bind(&input.repo_url)
    .bind(&input.branch)
    .bind(&input.local_path)
    .bind(&input.root_dir)
    .bind(&input.install_cmd)
    .bind(&input.build_cmd)
    .bind(&input.start_cmd)
    .bind(&input.output_dir)
    .bind(&input.dockerfile_path)
    .bind(input.container_port)
    .bind(&input.hostname)
    .bind(&input.health_path)
    .bind(input.auto_deploy)
    .bind(input.desktop_session)
    .bind(&input.framework)
    .bind(now())
    .bind(id)
    .execute(db)
    .await?;
    get_project(db, id).await
}

pub async fn delete_project(db: &SqlitePool, id: &str) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM projects WHERE id = ?").bind(id).execute(db).await?;
    Ok(())
}

pub async fn set_desired_state(db: &SqlitePool, id: &str, state: DesiredState) -> sqlx::Result<()> {
    sqlx::query("UPDATE projects SET desired_state=?, updated_at=? WHERE id=?")
        .bind(state)
        .bind(now())
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn set_active_deployment(db: &SqlitePool, project_id: &str, deploy_id: &str) -> sqlx::Result<()> {
    sqlx::query("UPDATE projects SET active_deployment_id=?, updated_at=? WHERE id=?")
        .bind(deploy_id)
        .bind(now())
        .bind(project_id)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn used_ports(db: &SqlitePool) -> sqlx::Result<Vec<i64>> {
    sqlx::query_scalar("SELECT internal_port FROM projects WHERE internal_port IS NOT NULL")
        .fetch_all(db)
        .await
}

/// Projetos que devem receber deploy por um push (repo + branch).
pub async fn projects_for_push(db: &SqlitePool, repo_full_name: &str, branch: &str) -> sqlx::Result<Vec<Project>> {
    let all: Vec<Project> = sqlx::query_as(
        "SELECT * FROM projects WHERE auto_deploy = 1 AND source_type = 'github' AND branch = ?",
    )
    .bind(branch)
    .fetch_all(db)
    .await?;
    let needle = repo_full_name.to_lowercase();
    Ok(all
        .into_iter()
        .filter(|p| {
            p.repo_url
                .as_deref()
                .map(|u| u.to_lowercase().trim_end_matches(".git").ends_with(&needle))
                .unwrap_or(false)
        })
        .collect())
}

// ---------- deploys ----------

pub async fn create_deployment(
    db: &SqlitePool,
    project_id: &str,
    trigger: DeployTrigger,
    git_ref: Option<&str>,
) -> sqlx::Result<Deployment> {
    let id = Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO deployments (id, project_id, trigger, git_ref) VALUES (?,?,?,?)")
        .bind(&id)
        .bind(project_id)
        .bind(trigger)
        .bind(git_ref)
        .execute(db)
        .await?;
    get_deployment(db, &id).await
}

pub async fn get_deployment(db: &SqlitePool, id: &str) -> sqlx::Result<Deployment> {
    sqlx::query_as("SELECT * FROM deployments WHERE id = ?").bind(id).fetch_one(db).await
}

pub async fn list_deployments(db: &SqlitePool, project_id: &str, limit: i64) -> sqlx::Result<Vec<Deployment>> {
    sqlx::query_as("SELECT * FROM deployments WHERE project_id = ? ORDER BY created_at DESC LIMIT ?")
        .bind(project_id)
        .bind(limit)
        .fetch_all(db)
        .await
}

pub async fn set_deploy_status(db: &SqlitePool, id: &str, status: DeployStatus) -> sqlx::Result<()> {
    let finished = matches!(
        status,
        DeployStatus::Ready | DeployStatus::Failed | DeployStatus::Cancelled
    );
    sqlx::query(
        "UPDATE deployments SET status = ?,
            started_at = COALESCE(started_at, CASE WHEN ? = 'fetching' THEN ? END),
            finished_at = CASE WHEN ? THEN ? ELSE finished_at END
         WHERE id = ?",
    )
    .bind(status)
    .bind(status)
    .bind(now())
    .bind(finished)
    .bind(now())
    .bind(id)
    .execute(db)
    .await?;
    Ok(())
}

pub async fn set_deploy_failed(db: &SqlitePool, id: &str, error: &str) -> sqlx::Result<()> {
    sqlx::query("UPDATE deployments SET status='failed', error=?, finished_at=? WHERE id=?")
        .bind(error)
        .bind(now())
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn set_deploy_source(
    db: &SqlitePool,
    id: &str,
    release_path: &str,
    sha: Option<&str>,
    message: Option<&str>,
    author: Option<&str>,
) -> sqlx::Result<()> {
    sqlx::query("UPDATE deployments SET release_path=?, commit_sha=?, commit_message=?, commit_author=? WHERE id=?")
        .bind(release_path)
        .bind(sha)
        .bind(message)
        .bind(author)
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn set_deploy_image(db: &SqlitePool, id: &str, tag: &str) -> sqlx::Result<()> {
    sqlx::query("UPDATE deployments SET image_tag=? WHERE id=?").bind(tag).bind(id).execute(db).await?;
    Ok(())
}

/// Marca o deploy anterior como "superseded" quando um novo fica ativo.
pub async fn supersede_others(db: &SqlitePool, project_id: &str, active_id: &str) -> sqlx::Result<()> {
    sqlx::query("UPDATE deployments SET status='superseded' WHERE project_id=? AND id<>? AND status='ready'")
        .bind(project_id)
        .bind(active_id)
        .execute(db)
        .await?;
    Ok(())
}

// ---------- env vars ----------

pub async fn get_env(db: &SqlitePool, sb: &SecretBox, project_id: &str) -> Result<Vec<EnvVar>> {
    let rows: Vec<(String, String, EnvScope)> =
        sqlx::query_as("SELECT key, value_enc, scope FROM env_vars WHERE project_id = ? ORDER BY key")
            .bind(project_id)
            .fetch_all(db)
            .await?;
    rows.into_iter()
        .map(|(key, enc, scope)| Ok(EnvVar { key, value: sb.decrypt(&enc)?, scope }))
        .collect()
}

pub async fn replace_env(db: &SqlitePool, sb: &SecretBox, project_id: &str, vars: &[EnvVar]) -> Result<()> {
    let mut tx = db.begin().await?;
    sqlx::query("DELETE FROM env_vars WHERE project_id = ?").bind(project_id).execute(&mut *tx).await?;
    for v in vars {
        sqlx::query("INSERT INTO env_vars (project_id, key, value_enc, scope) VALUES (?,?,?,?)")
            .bind(project_id)
            .bind(&v.key)
            .bind(sb.encrypt(&v.value)?)
            .bind(v.scope)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}
