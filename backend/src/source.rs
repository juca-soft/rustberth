//! Obtenção do código: GitHub/git (cache + worktree) ou pasta local (cópia).

use crate::{
    logs::{run_logged, LogSink},
    models::{Project, SourceType},
};
use anyhow::{bail, Context, Result};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use std::path::{Path, PathBuf};
use tokio::process::Command;
use walkdir::WalkDir;

/// Resultado do fetch: onde o código ficou e qual commit é.
pub struct FetchedSource {
    pub release_dir: PathBuf,
    pub commit_sha: Option<String>,
    pub commit_message: Option<String>,
    pub commit_author: Option<String>,
}

/// Pastas que nunca são copiadas num deploy local.
const LOCAL_IGNORE: &[&str] = &[".git", "node_modules", ".venv", "venv", "target", "__pycache__", "dist", ".next"];

pub async fn fetch(
    project: &Project,
    project_dir: &Path,
    deploy_id: &str,
    git_ref: Option<&str>,
    github_token: Option<&str>,
    log: &LogSink,
) -> Result<FetchedSource> {
    let release_dir = project_dir.join("releases").join(deploy_id);
    match project.source_type {
        SourceType::Github | SourceType::Git => {
            let url = project.repo_url.as_deref().context("projeto sem repo_url")?;
            let token = if project.source_type == SourceType::Github { github_token } else { None };
            fetch_git(url, git_ref.unwrap_or(&project.branch), project_dir, &release_dir, token, log).await
        }
        SourceType::Local => {
            let src = PathBuf::from(project.local_path.as_deref().context("projeto sem local_path")?);
            log.info(format!("copiando {} → {}", src.display(), release_dir.display())).await;
            let dst = release_dir.clone();
            tokio::task::spawn_blocking(move || copy_tree(&src, &dst)).await??;
            Ok(FetchedSource { release_dir, commit_sha: None, commit_message: None, commit_author: None })
        }
    }
}

/// Configuração do git com o token, por variável de ambiente: não vai para o .git/config nem
/// aparece na lista de processos.
pub fn auth_env(token: &str) -> [(&'static str, String); 3] {
    let basic = B64.encode(format!("x-access-token:{token}"));
    [
        ("GIT_CONFIG_COUNT", "1".into()),
        ("GIT_CONFIG_KEY_0", "http.extraHeader".into()),
        ("GIT_CONFIG_VALUE_0", format!("Authorization: Basic {basic}")),
    ]
}

fn git(token: Option<&str>) -> Command {
    let mut c = Command::new("git");
    if let Some(t) = token {
        c.envs(auth_env(t));
    }
    c.env("GIT_TERMINAL_PROMPT", "0");
    c
}

async fn fetch_git(
    url: &str,
    git_ref: &str,
    project_dir: &Path,
    release_dir: &Path,
    token: Option<&str>,
    log: &LogSink,
) -> Result<FetchedSource> {
    let cache = project_dir.join("repo");
    if !cache.join(".git").exists() && !cache.join("HEAD").exists() {
        log.info(format!("clonando {url}")).await;
        tokio::fs::create_dir_all(project_dir).await?;
        let mut c = git(token);
        c.args(["clone", "--bare", "--filter=blob:none", url]).arg(&cache);
        run_logged(c, project_dir, &[], log).await.context("git clone falhou")?;
    }

    // o endereço do projeto pode ter mudado depois do primeiro clone
    git_output(&cache, &["remote", "set-url", "origin", url]).await?;
    log.info(format!("buscando {git_ref}")).await;
    let mut c = git(token);
    c.args(["fetch", "--prune", "origin", "+refs/heads/*:refs/heads/*", "+refs/tags/*:refs/tags/*"]);
    run_logged(c, &cache, &[], log).await.context("git fetch falhou")?;

    let sha = git_output(&cache, &["rev-parse", "--verify", "--end-of-options", &format!("{git_ref}^{{commit}}")]).await?;
    let message = git_output(&cache, &["log", "-1", "--format=%s", &sha]).await.ok();
    let author = git_output(&cache, &["log", "-1", "--format=%an", &sha]).await.ok();
    log.info(format!("commit {} — {}", &sha[..sha.len().min(7)], message.as_deref().unwrap_or(""))).await;

    let mut c = git(None);
    c.args(["worktree", "add", "--detach", "--force"]).arg(release_dir).arg(&sha);
    run_logged(c, &cache, &[], log).await.context("git worktree falhou")?;

    Ok(FetchedSource {
        release_dir: release_dir.to_path_buf(),
        commit_sha: Some(sha),
        commit_message: message,
        commit_author: author,
    })
}

async fn git_output(cwd: &Path, args: &[&str]) -> Result<String> {
    let out = git(None).args(args).current_dir(cwd).output().await?;
    if !out.status.success() {
        bail!("git {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Remove uma release (worktree git ou pasta copiada).
pub async fn remove_release(project_dir: &Path, release_dir: &Path) {
    let cache = project_dir.join("repo");
    if cache.exists() {
        let _ = git(None)
            .args(["worktree", "remove", "--force"])
            .arg(release_dir)
            .current_dir(&cache)
            .output()
            .await;
    }
    let _ = tokio::fs::remove_dir_all(release_dir).await;
}

/// Explica a falta de permissão com o comando exato para liberar a leitura.
pub fn permission_hint(src: &Path) -> String {
    let user = std::env::var("USER").unwrap_or_else(|_| "rustberth".into());
    if cfg!(windows) {
        return format!(
            "sem permissão para ler {} (o RustBerth roda como `{user}`). Dê acesso de leitura a esse usuário nas propriedades da pasta.",
            src.display()
        );
    }
    // pastas acima do projeto só precisam de "x" (atravessar), não de leitura
    let parents: Vec<String> = src
        .ancestors()
        .skip(1)
        .filter(|p| p.components().count() > 1)
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let mut hint = format!(
        "sem permissão para ler {} — o RustBerth roda como o usuário `{user}`. Libere a leitura com:\n",
        src.display()
    );
    if !parents.is_empty() {
        hint.push_str(&format!("  sudo setfacl -m u:{user}:x {}\n", parents.join(" ")));
    }
    hint.push_str(&format!("  sudo setfacl -R -m u:{user}:rX,d:u:{user}:rX {}", src.display()));
    hint
}

fn copy_tree(src: &Path, dst: &Path) -> Result<()> {
    match std::fs::metadata(src) {
        Ok(m) if m.is_dir() => {}
        Ok(_) => bail!("o caminho não é uma pasta: {}", src.display()),
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => bail!("{}", permission_hint(src)),
        Err(_) => {
            // pode existir, mas estar dentro de uma pasta que não conseguimos atravessar
            let blocked = src
                .ancestors()
                .skip(1)
                .any(|p| matches!(std::fs::read_dir(p), Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied));
            if blocked {
                bail!("{}", permission_hint(src));
            }
            bail!("pasta local não existe: {} (use o caminho completo, ex.: /home/usuario/...)", src.display());
        }
    }
    if let Err(e) = std::fs::read_dir(src) {
        if e.kind() == std::io::ErrorKind::PermissionDenied {
            bail!("{}", permission_hint(src));
        }
    }
    let walker = WalkDir::new(src).into_iter().filter_entry(|e| {
        e.depth() == 0 || !LOCAL_IGNORE.iter().any(|i| e.file_name().to_string_lossy() == *i)
    });
    for entry in walker {
        let entry = match entry {
            Ok(e) => e,
            Err(e) if e.io_error().map(|io| io.kind()) == Some(std::io::ErrorKind::PermissionDenied) => {
                let at = e.path().map(Path::to_path_buf).unwrap_or_else(|| src.to_path_buf());
                bail!("{}", permission_hint(&at));
            }
            Err(e) => return Err(e.into()),
        };
        let rel = entry.path().strip_prefix(src)?;
        let target = dst.join(rel);
        if entry.file_type().is_dir() {
            std::fs::create_dir_all(&target)?;
        } else if entry.file_type().is_file() {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}
