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
             SELECT id FROM deployments WHERE project_id = p.id AND environment = 'production' ORDER BY created_at DESC LIMIT 1)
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
            health_path, auto_deploy, desktop_session, framework, cpu_limit, memory_limit_mb, previews_enabled)
         VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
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
    .bind(&input.health_path)
    .bind(input.auto_deploy)
    .bind(input.desktop_session)
    .bind(&input.framework)
    .bind(input.cpu_limit)
    .bind(input.memory_limit_mb)
    .bind(input.previews_enabled.unwrap_or(input.driver != DriverKind::Native))
    .execute(db)
    .await?;
    get_project(db, &id).await
}

pub async fn update_project(db: &SqlitePool, id: &str, input: &ProjectInput) -> sqlx::Result<Project> {
    // O slug não muda depois de criado (pastas, containers e CLI dependem dele).
    // Os domínios têm rotas próprias (`add_domain`/`remove_domain`).
    sqlx::query(
        "UPDATE projects SET name=?, driver=?, source_type=?, repo_url=?, branch=?, local_path=?, root_dir=?,
            install_cmd=?, build_cmd=?, start_cmd=?, output_dir=?, dockerfile_path=?, container_port=?,
            health_path=?, auto_deploy=?, desktop_session=?, framework=?, cpu_limit=?, memory_limit_mb=?,
            previews_enabled=COALESCE(?, previews_enabled), updated_at=?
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
    .bind(&input.health_path)
    .bind(input.auto_deploy)
    .bind(input.desktop_session)
    .bind(&input.framework)
    .bind(input.cpu_limit)
    .bind(input.memory_limit_mb)
    .bind(input.previews_enabled)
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

/// Portas já comprometidas: a fixa de cada projeto, as dos previews abertos e as das versões no ar.
pub async fn used_ports(db: &SqlitePool) -> sqlx::Result<Vec<i64>> {
    sqlx::query_scalar(
        "SELECT internal_port FROM projects WHERE internal_port IS NOT NULL
         UNION SELECT port FROM previews WHERE port IS NOT NULL
         UNION SELECT d.port FROM deployments d WHERE d.port IS NOT NULL AND (
            d.id IN (SELECT active_deployment_id FROM projects) OR d.id IN (SELECT active_deployment_id FROM previews))",
    )
    .fetch_all(db)
    .await
}

/// Projetos do GitHub ligados a um repositório (`dono/nome`).
pub async fn projects_for_repo(db: &SqlitePool, repo_full_name: &str) -> sqlx::Result<Vec<Project>> {
    let all: Vec<Project> = sqlx::query_as("SELECT * FROM projects WHERE source_type = 'github'").fetch_all(db).await?;
    Ok(all
        .into_iter()
        .filter(|p| {
            p.repo_url
                .as_deref()
                .and_then(crate::github::repo_full_name)
                .is_some_and(|n| n.eq_ignore_ascii_case(repo_full_name))
        })
        .collect())
}

// ---------- domínios ----------

pub async fn list_domains(db: &SqlitePool, project_id: &str) -> sqlx::Result<Vec<Domain>> {
    sqlx::query_as("SELECT * FROM domains WHERE project_id = ? ORDER BY created_at, hostname")
        .bind(project_id)
        .fetch_all(db)
        .await
}

pub async fn get_domain(db: &SqlitePool, project_id: &str, hostname: &str) -> sqlx::Result<Domain> {
    sqlx::query_as("SELECT * FROM domains WHERE project_id = ? AND hostname = ?")
        .bind(project_id)
        .bind(hostname)
        .fetch_one(db)
        .await
}

pub async fn add_domain(db: &SqlitePool, project_id: &str, hostname: &str) -> sqlx::Result<()> {
    sqlx::query("INSERT INTO domains (hostname, project_id, created_at) VALUES (?,?,?)")
        .bind(hostname)
        .bind(project_id)
        .bind(now())
        .execute(db)
        .await?;
    refresh_primary(db, project_id).await
}

pub async fn set_domain_status(db: &SqlitePool, hostname: &str, status: &str, error: Option<&str>) -> sqlx::Result<()> {
    sqlx::query("UPDATE domains SET status=?, error=? WHERE hostname=?")
        .bind(status)
        .bind(error)
        .bind(hostname)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn remove_domain(db: &SqlitePool, project_id: &str, hostname: &str) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM domains WHERE project_id = ? AND hostname = ?")
        .bind(project_id)
        .bind(hostname)
        .execute(db)
        .await?;
    refresh_primary(db, project_id).await
}

/// `projects.hostname` espelha o domínio mais antigo.
async fn refresh_primary(db: &SqlitePool, project_id: &str) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE projects SET hostname =
            (SELECT hostname FROM domains WHERE project_id = ?1 ORDER BY created_at, hostname LIMIT 1) WHERE id = ?1",
    )
    .bind(project_id)
    .execute(db)
    .await?;
    Ok(())
}

/// (domínio, projeto) de todos os projetos.
pub async fn all_domains(db: &SqlitePool) -> sqlx::Result<Vec<(String, String)>> {
    sqlx::query_as("SELECT hostname, project_id FROM domains").fetch_all(db).await
}

/// Endereços que o RustBerth publicou na Cloudflare: domínios e previews abertos.
pub async fn published_hostnames(db: &SqlitePool) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar(
        "SELECT hostname FROM domains WHERE status IN ('active', 'error') \
         UNION SELECT hostname FROM previews WHERE closed_at IS NULL AND hostname IS NOT NULL",
    )
    .fetch_all(db)
    .await
}

// ---------- previews ----------

pub async fn list_previews(db: &SqlitePool, project_id: &str) -> sqlx::Result<Vec<Preview>> {
    sqlx::query_as("SELECT * FROM previews WHERE project_id = ? AND closed_at IS NULL ORDER BY created_at DESC")
        .bind(project_id)
        .fetch_all(db)
        .await
}

pub async fn open_previews(db: &SqlitePool) -> sqlx::Result<Vec<Preview>> {
    sqlx::query_as("SELECT * FROM previews WHERE closed_at IS NULL").fetch_all(db).await
}

pub async fn get_preview(db: &SqlitePool, id: &str) -> sqlx::Result<Preview> {
    sqlx::query_as("SELECT * FROM previews WHERE id = ?").bind(id).fetch_one(db).await
}

pub async fn find_preview(db: &SqlitePool, project_id: &str, branch: &str) -> sqlx::Result<Option<Preview>> {
    sqlx::query_as("SELECT * FROM previews WHERE project_id = ? AND branch = ?")
        .bind(project_id)
        .bind(branch)
        .fetch_optional(db)
        .await
}

/// Abre (ou reabre) o preview da branch.
pub async fn upsert_preview(
    db: &SqlitePool,
    project_id: &str,
    branch: &str,
    slug: &str,
    port: u16,
    hostname: Option<&str>,
) -> sqlx::Result<Preview> {
    sqlx::query(
        "INSERT INTO previews (id, project_id, branch, slug, port, hostname) VALUES (?,?,?,?,?,?)
         ON CONFLICT (project_id, branch) DO UPDATE SET
            port = excluded.port, hostname = excluded.hostname, closed_at = NULL, active_deployment_id = NULL",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(project_id)
    .bind(branch)
    .bind(slug)
    .bind(port as i64)
    .bind(hostname)
    .execute(db)
    .await?;
    find_preview(db, project_id, branch).await?.ok_or(sqlx::Error::RowNotFound)
}

/// Liga o preview a um PR. Se o PR mudou, o comentário antigo não serve mais.
pub async fn set_preview_pr(db: &SqlitePool, id: &str, pr: i64) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE previews SET comment_id = CASE WHEN pr_number IS ?1 THEN comment_id END, pr_number = ?1 WHERE id = ?2",
    )
    .bind(pr)
    .bind(id)
    .execute(db)
    .await?;
    Ok(())
}

pub async fn set_preview_comment(db: &SqlitePool, id: &str, comment: i64) -> sqlx::Result<()> {
    sqlx::query("UPDATE previews SET comment_id = ? WHERE id = ?").bind(comment).bind(id).execute(db).await?;
    Ok(())
}

pub async fn set_preview_active(db: &SqlitePool, id: &str, deploy_id: &str) -> sqlx::Result<()> {
    sqlx::query("UPDATE previews SET active_deployment_id = ? WHERE id = ?").bind(deploy_id).bind(id).execute(db).await?;
    Ok(())
}

pub async fn close_preview(db: &SqlitePool, id: &str) -> sqlx::Result<()> {
    sqlx::query("UPDATE previews SET closed_at = ?, port = NULL, active_deployment_id = NULL WHERE id = ?")
        .bind(now())
        .bind(id)
        .execute(db)
        .await?;
    sqlx::query("UPDATE deployments SET status = 'superseded' WHERE preview_id = ? AND status = 'ready'")
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

/// Slugs já usados por previews do projeto (inclusive encerrados).
pub async fn preview_slugs(db: &SqlitePool, project_id: &str) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar("SELECT slug FROM previews WHERE project_id = ?").bind(project_id).fetch_all(db).await
}

// ---------- configurações ----------

pub async fn get_setting(db: &SqlitePool, key: &str) -> sqlx::Result<Option<String>> {
    sqlx::query_scalar("SELECT value FROM settings WHERE key = ?").bind(key).fetch_optional(db).await
}

/// Grava ou, com `None`, apaga.
pub async fn set_setting(db: &SqlitePool, key: &str, value: Option<&str>) -> sqlx::Result<()> {
    match value {
        Some(v) => {
            sqlx::query("INSERT INTO settings (key, value) VALUES (?,?) ON CONFLICT (key) DO UPDATE SET value = excluded.value")
                .bind(key)
                .bind(v)
                .execute(db)
                .await?
        }
        None => sqlx::query("DELETE FROM settings WHERE key = ?").bind(key).execute(db).await?,
    };
    Ok(())
}

// ---------- webhook ----------

/// Registra a entrega. `false` = já tinha sido processada.
pub async fn claim_delivery(db: &SqlitePool, id: &str) -> sqlx::Result<bool> {
    sqlx::query("DELETE FROM webhook_deliveries WHERE received_at < strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-30 days')")
        .execute(db)
        .await?;
    let r = sqlx::query("INSERT OR IGNORE INTO webhook_deliveries (id) VALUES (?)").bind(id).execute(db).await?;
    Ok(r.rows_affected() == 1)
}

/// O processamento falhou: uma nova entrega pode tentar de novo.
pub async fn release_delivery(db: &SqlitePool, id: &str) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM webhook_deliveries WHERE id = ?").bind(id).execute(db).await?;
    Ok(())
}

// ---------- deploys ----------

pub async fn create_deployment(
    db: &SqlitePool,
    project_id: &str,
    trigger: DeployTrigger,
    git_ref: Option<&str>,
    branch: Option<&str>,
    preview_id: Option<&str>,
) -> sqlx::Result<Deployment> {
    let id = Uuid::new_v4().to_string();
    let environment = if preview_id.is_some() { Environment::Preview } else { Environment::Production };
    sqlx::query(
        "INSERT INTO deployments (id, project_id, trigger, git_ref, branch, preview_id, environment, created_at)
         VALUES (?,?,?,?,?,?,?,?)",
    )
        .bind(&id)
        .bind(project_id)
        .bind(trigger)
        .bind(git_ref)
        .bind(branch)
        .bind(preview_id)
        .bind(environment)
        .bind(now())
        .execute(db)
        .await?;
    get_deployment(db, &id).await
}

pub async fn has_projects(db: &SqlitePool) -> sqlx::Result<bool> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM projects)").fetch_one(db).await
}

pub async fn has_running_deploys(db: &SqlitePool) -> sqlx::Result<bool> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM deployments WHERE status IN ('queued', 'fetching', 'building', 'starting'))")
        .fetch_one(db)
        .await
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

/// Deploys da produção (`None`) ou de um preview, do mais novo para o mais antigo.
pub async fn env_deployments(db: &SqlitePool, project_id: &str, preview_id: Option<&str>) -> sqlx::Result<Vec<Deployment>> {
    sqlx::query_as("SELECT * FROM deployments WHERE project_id = ? AND preview_id IS ? ORDER BY created_at DESC")
        .bind(project_id)
        .bind(preview_id)
        .fetch_all(db)
        .await
}

/// A release saiu do disco: não dá mais para voltar para ela.
pub async fn clear_release(db: &SqlitePool, path: &str) -> sqlx::Result<()> {
    sqlx::query("UPDATE deployments SET release_path = NULL WHERE release_path = ?").bind(path).execute(db).await?;
    Ok(())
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

pub async fn set_deploy_port(db: &SqlitePool, id: &str, port: Option<u16>) -> sqlx::Result<()> {
    sqlx::query("UPDATE deployments SET port=? WHERE id=?").bind(port.map(i64::from)).bind(id).execute(db).await?;
    Ok(())
}

pub async fn set_deploy_cancelled(db: &SqlitePool, id: &str, reason: &str) -> sqlx::Result<()> {
    sqlx::query("UPDATE deployments SET status='cancelled', error=?, finished_at=? WHERE id=?")
        .bind(reason)
        .bind(now())
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

/// Deploys que ainda não terminaram, do mesmo ambiente (produção ou um preview).
pub async fn pending_deployments(db: &SqlitePool, project_id: &str, preview_id: Option<&str>) -> sqlx::Result<Vec<Deployment>> {
    sqlx::query_as(
        "SELECT * FROM deployments WHERE project_id = ? AND preview_id IS ?
            AND status IN ('queued', 'fetching', 'building', 'starting') ORDER BY created_at",
    )
    .bind(project_id)
    .bind(preview_id)
    .fetch_all(db)
    .await
}

/// O servidor parou no meio destes deploys: eles não vão terminar.
pub async fn fail_interrupted(db: &SqlitePool) -> sqlx::Result<u64> {
    // já estava recebendo tráfego: só faltava registrar
    sqlx::query(
        "UPDATE deployments SET status='ready', finished_at=? WHERE status='starting' AND (
            id IN (SELECT active_deployment_id FROM projects) OR id IN (SELECT active_deployment_id FROM previews))",
    )
    .bind(now())
    .execute(db)
    .await?;
    let r = sqlx::query(
        "UPDATE deployments SET status='failed', error='interrompido pelo reinício do RustBerth', finished_at=?
         WHERE status IN ('queued', 'fetching', 'building', 'starting')",
    )
    .bind(now())
    .execute(db)
    .await?;
    Ok(r.rows_affected())
}

/// Marca o deploy anterior do mesmo ambiente como "superseded" quando um novo fica ativo.
pub async fn supersede_others(db: &SqlitePool, project_id: &str, preview_id: Option<&str>, active_id: &str) -> sqlx::Result<()> {
    sqlx::query("UPDATE deployments SET status='superseded' WHERE project_id=? AND preview_id IS ? AND id<>? AND status='ready'")
        .bind(project_id)
        .bind(preview_id)
        .bind(active_id)
        .execute(db)
        .await?;
    Ok(())
}

// ---------- env vars ----------

pub async fn get_env(db: &SqlitePool, sb: &SecretBox, project_id: &str) -> Result<Vec<EnvVar>> {
    let rows: Vec<(String, String, EnvScope, EnvTarget)> =
        sqlx::query_as("SELECT key, value_enc, scope, target FROM env_vars WHERE project_id = ? ORDER BY key, target")
            .bind(project_id)
            .fetch_all(db)
            .await?;
    rows.into_iter()
        .map(|(key, enc, scope, target)| Ok(EnvVar { key, value: sb.decrypt(&enc)?, scope, target }))
        .collect()
}

pub async fn replace_env(db: &SqlitePool, sb: &SecretBox, project_id: &str, vars: &[EnvVar]) -> Result<()> {
    let mut tx = db.begin().await?;
    sqlx::query("DELETE FROM env_vars WHERE project_id = ?").bind(project_id).execute(&mut *tx).await?;
    for v in vars {
        sqlx::query("INSERT INTO env_vars (project_id, key, value_enc, scope, target) VALUES (?,?,?,?,?)")
            .bind(project_id)
            .bind(&v.key)
            .bind(sb.encrypt(&v.value)?)
            .bind(v.scope)
            .bind(v.target)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Variáveis que valem num ambiente: a específica ganha da que vale em todos.
pub fn env_for(vars: Vec<EnvVar>, environment: Environment) -> Vec<EnvVar> {
    let wanted = match environment {
        Environment::Production => EnvTarget::Production,
        Environment::Preview => EnvTarget::Preview,
    };
    let specific: Vec<String> = vars.iter().filter(|v| v.target == wanted).map(|v| v.key.clone()).collect();
    vars.into_iter()
        .filter(|v| v.target == wanted || (v.target == EnvTarget::All && !specific.contains(&v.key)))
        .collect()
}

// ---------- usuários e sessões ----------

pub async fn count_users(db: &SqlitePool) -> sqlx::Result<i64> {
    sqlx::query_scalar("SELECT COUNT(*) FROM users").fetch_one(db).await
}

/// Id do usuário mais antigo: o administrador criado na instalação.
pub async fn first_user(db: &SqlitePool) -> sqlx::Result<Option<String>> {
    sqlx::query_scalar("SELECT id FROM users ORDER BY created_at, rowid LIMIT 1").fetch_optional(db).await
}

/// (id, hash da senha)
pub async fn find_user(db: &SqlitePool, username: &str) -> sqlx::Result<Option<(String, String)>> {
    sqlx::query_as("SELECT id, password_hash FROM users WHERE username = ?").bind(username).fetch_optional(db).await
}

/// Cria o usuário ou troca a senha dele. As sessões abertas caem.
pub async fn save_user(db: &SqlitePool, username: &str, hash: &str) -> sqlx::Result<String> {
    sqlx::query(
        "INSERT INTO users (id, username, password_hash) VALUES (?,?,?)
         ON CONFLICT (username) DO UPDATE SET password_hash = excluded.password_hash",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(username)
    .bind(hash)
    .execute(db)
    .await?;
    let id: String = sqlx::query_scalar("SELECT id FROM users WHERE username = ?").bind(username).fetch_one(db).await?;
    sqlx::query("DELETE FROM sessions WHERE user_id = ?").bind(&id).execute(db).await?;
    Ok(id)
}

pub async fn create_session(db: &SqlitePool, token_hash: &str, user_id: &str, days: i64) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM sessions WHERE expires_at < ?").bind(now()).execute(db).await?;
    let expires = (chrono::Utc::now() + chrono::Duration::days(days)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    sqlx::query("INSERT INTO sessions (token_hash, user_id, expires_at) VALUES (?,?,?)")
        .bind(token_hash)
        .bind(user_id)
        .bind(expires)
        .execute(db)
        .await?;
    Ok(())
}

/// Nome do usuário dono da sessão, se ela ainda vale.
pub async fn session_user(db: &SqlitePool, token_hash: &str) -> sqlx::Result<Option<String>> {
    sqlx::query_scalar(
        "SELECT u.username FROM sessions s JOIN users u ON u.id = s.user_id WHERE s.token_hash = ? AND s.expires_at > ?",
    )
    .bind(token_hash)
    .bind(now())
    .fetch_optional(db)
    .await
}

pub async fn delete_session(db: &SqlitePool, token_hash: &str) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM sessions WHERE token_hash = ?").bind(token_hash).execute(db).await?;
    Ok(())
}
