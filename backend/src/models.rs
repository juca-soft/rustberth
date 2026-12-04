//! Modelos persistidos no SQLite.

use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "TEXT", rename_all = "lowercase")]
pub enum DriverKind {
    Static,
    Container,
    Native,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "TEXT", rename_all = "lowercase")]
pub enum SourceType {
    Github,
    Git,
    Local,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "TEXT", rename_all = "lowercase")]
pub enum DesiredState {
    Running,
    Stopped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "TEXT", rename_all = "lowercase")]
pub enum DeployStatus {
    Queued,
    Fetching,
    Building,
    Starting,
    Ready,
    Failed,
    Cancelled,
    Superseded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "TEXT", rename_all = "lowercase")]
pub enum DeployTrigger {
    Manual,
    Webhook,
    Local,
    Cli,
    Rollback,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "TEXT", rename_all = "lowercase")]
pub enum EnvScope {
    Build,
    Runtime,
    Both,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub slug: String,
    pub driver: DriverKind,
    pub source_type: SourceType,
    pub repo_url: Option<String>,
    pub branch: String,
    pub local_path: Option<String>,
    pub root_dir: String,
    pub install_cmd: Option<String>,
    pub build_cmd: Option<String>,
    pub start_cmd: Option<String>,
    pub output_dir: String,
    pub dockerfile_path: String,
    pub container_port: Option<i64>,
    pub internal_port: Option<i64>,
    pub hostname: Option<String>,
    pub health_path: Option<String>,
    pub auto_deploy: bool,
    pub desktop_session: bool,
    pub desired_state: DesiredState,
    pub active_deployment_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub framework: Option<String>,
}

/// Projeto com o resumo do último deploy (cards da listagem).
#[derive(Debug, Clone, Serialize, FromRow)]
pub struct ProjectSummary {
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub project: Project,
    pub last_status: Option<DeployStatus>,
    pub last_commit_message: Option<String>,
    pub last_commit_sha: Option<String>,
    pub last_trigger: Option<DeployTrigger>,
    pub last_deployed_at: Option<String>,
}

/// Deploy com o nome do projeto (listagem global).
#[derive(Debug, Clone, Serialize, FromRow)]
pub struct DeploymentRow {
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub deployment: Deployment,
    pub project_name: String,
    pub project_slug: String,
    pub project_active_id: Option<String>,
}

impl Project {
    pub fn port(&self) -> Option<u16> {
        self.internal_port.and_then(|p| u16::try_from(p).ok())
    }
}

/// Payload de criação/edição vindo do painel.
#[derive(Debug, Clone, Deserialize)]
pub struct ProjectInput {
    pub name: String,
    pub slug: Option<String>,
    pub driver: DriverKind,
    pub source_type: SourceType,
    pub repo_url: Option<String>,
    #[serde(default = "default_branch")]
    pub branch: String,
    pub local_path: Option<String>,
    #[serde(default)]
    pub root_dir: String,
    pub install_cmd: Option<String>,
    pub build_cmd: Option<String>,
    pub start_cmd: Option<String>,
    #[serde(default = "default_output_dir")]
    pub output_dir: String,
    #[serde(default = "default_dockerfile")]
    pub dockerfile_path: String,
    pub container_port: Option<i64>,
    pub hostname: Option<String>,
    pub health_path: Option<String>,
    #[serde(default = "default_true")]
    pub auto_deploy: bool,
    #[serde(default)]
    pub desktop_session: bool,
    #[serde(default)]
    pub framework: Option<String>,
}

fn default_branch() -> String {
    "main".into()
}
fn default_output_dir() -> String {
    "dist".into()
}
fn default_dockerfile() -> String {
    "Dockerfile".into()
}
fn default_true() -> bool {
    true
}

impl ProjectInput {
    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("nome obrigatório".into());
        }
        match self.source_type {
            SourceType::Github | SourceType::Git if self.repo_url.is_none() => {
                return Err("repo_url obrigatório para origem github/git".into())
            }
            SourceType::Local if self.local_path.is_none() => {
                return Err("local_path obrigatório para origem local".into())
            }
            _ => {}
        }
        match self.driver {
            DriverKind::Native if self.start_cmd.is_none() => {
                return Err("start_cmd obrigatório no driver native".into())
            }
            DriverKind::Container if self.container_port.is_none() => {
                return Err("container_port obrigatório no driver container".into())
            }
            _ => {}
        }
        if self.root_dir.contains("..") || self.output_dir.contains("..") {
            return Err("root_dir/output_dir não podem conter '..'".into());
        }
        Ok(())
    }

    pub fn resolved_slug(&self) -> String {
        slugify(self.slug.as_deref().unwrap_or(&self.name))
    }
}

pub fn slugify(s: &str) -> String {
    let mut out = String::new();
    for c in s.trim().to_lowercase().chars() {
        let c = match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            c => c,
        };
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Deployment {
    pub id: String,
    pub project_id: String,
    pub status: DeployStatus,
    pub trigger: DeployTrigger,
    pub git_ref: Option<String>,
    pub commit_sha: Option<String>,
    pub commit_message: Option<String>,
    pub commit_author: Option<String>,
    pub release_path: Option<String>,
    pub image_tag: Option<String>,
    pub error: Option<String>,
    pub created_at: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvVar {
    pub key: String,
    pub value: String,
    pub scope: EnvScope,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "lowercase", tag = "state")]
pub enum RuntimeStatus {
    Running { pid: Option<u32> },
    Stopped,
    Crashloop { restarts: u32 },
    Unknown { detail: String },
}

#[cfg(test)]
mod tests {
    use super::slugify;

    #[test]
    fn slug() {
        assert_eq!(slugify("Robô Cartório 2!"), "robo-cartorio-2");
        assert_eq!(slugify("  Site  ImoGo "), "site-imogo");
    }
}
