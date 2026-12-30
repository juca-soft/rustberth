//! Inspeção de um repositório antes de criar o projeto: lista as pastas e detecta o
//! framework de cada uma (alimenta o seletor "Root Directory" e o "Application Preset").

use crate::frameworks::{self, Detection, RepoView, IGNORED_DIRS};
use anyhow::{bail, Context, Result};
use serde::Serialize;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    process::Command,
};
use walkdir::WalkDir;

#[derive(Debug, Serialize)]
pub struct DirInfo {
    /// Caminho relativo à raiz ("" = raiz).
    pub path: String,
    pub detection: Option<Detection>,
    /// Compose nesta pasta, se houver.
    pub compose: Option<&'static str>,
    pub dockerfile: bool,
}

#[derive(Debug, Serialize)]
pub struct InspectResult {
    pub branch: Option<String>,
    pub commit: Option<String>,
    /// Pasta sugerida como root (a raiz, se tiver framework; senão a primeira pasta com um).
    pub suggested_root: String,
    pub suggested_name: String,
    pub dirs: Vec<DirInfo>,
    /// O Docker (ou Podman) responde neste servidor.
    pub container_engine: bool,
}

const MAX_DEPTH: usize = 3;
const MAX_FILE: u64 = 512 * 1024;

fn build(files: BTreeSet<String>, read: &dyn Fn(&str) -> Option<String>, name: String) -> InspectResult {
    let view = RepoView { files: &files, read };
    let has = |dir: &str, f: &str| files.contains(&if dir.is_empty() { f.to_string() } else { format!("{dir}/{f}") });
    let dirs: Vec<DirInfo> = frameworks::directory_tree(&view, MAX_DEPTH)
        .into_iter()
        .map(|(path, detection)| DirInfo {
            compose: crate::drivers::container::COMPOSE_FILES.iter().copied().find(|f| has(&path, f)),
            dockerfile: has(&path, "Dockerfile"),
            path,
            detection,
        })
        .collect();
    let suggested_root = if dirs.first().map(|d| d.detection.is_some()).unwrap_or(false) {
        String::new()
    } else {
        dirs.iter().find(|d| d.detection.is_some()).map(|d| d.path.clone()).unwrap_or_default()
    };
    InspectResult { branch: None, commit: None, suggested_root, suggested_name: name, dirs, container_engine: false }
}

fn name_from(s: &str) -> String {
    s.trim_end_matches('/')
        .trim_end_matches(".git")
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("projeto")
        .to_string()
}

// ---------------------------------------------------------------- pasta local

pub fn local(path: &Path) -> Result<InspectResult> {
    if let Err(e) = std::fs::read_dir(path) {
        if e.kind() == std::io::ErrorKind::PermissionDenied {
            bail!("{}", crate::source::permission_hint(path));
        }
        bail!("pasta não encontrada: {} ({e})", path.display());
    }
    let mut files = BTreeSet::new();
    let walker = WalkDir::new(path).max_depth(MAX_DEPTH + 1).into_iter().filter_entry(|e| {
        e.depth() == 0 || !IGNORED_DIRS.iter().any(|i| e.file_name().to_string_lossy() == *i)
    });
    for entry in walker.flatten() {
        if entry.file_type().is_file() {
            if let Ok(rel) = entry.path().strip_prefix(path) {
                files.insert(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    let root = path.to_path_buf();
    let read = move |rel: &str| -> Option<String> {
        let p = root.join(rel);
        if std::fs::metadata(&p).ok()?.len() > MAX_FILE {
            return None;
        }
        std::fs::read_to_string(p).ok()
    };
    Ok(build(files, &read, name_from(&path.display().to_string())))
}

// ---------------------------------------------------------------- repositório git

fn git(token: Option<&str>, cwd: &Path) -> Command {
    let mut c = Command::new("git");
    if let Some(t) = token {
        c.envs(crate::source::auth_env(t));
    }
    c.env("GIT_TERMINAL_PROMPT", "0").current_dir(cwd);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

fn output(mut c: Command) -> Result<String> {
    let out = c.output().context("git não encontrado")?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let hint = if err.contains("Authentication failed") || err.contains("could not read Username") || err.contains("not found") {
            " (repositório privado? conecte o GitHub em Configurações e libere o acesso a ele)"
        } else {
            ""
        };
        bail!("{}{hint}", err.trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

/// Busca só o último commit da branch num cache bare e lê os arquivos dele.
pub fn git_repo(url: &str, branch: Option<&str>, cache_root: &Path, token: Option<&str>) -> Result<InspectResult> {
    use sha2::{Digest, Sha256};
    let key = hex::encode(&Sha256::digest(url.as_bytes())[..8]);
    let dir: PathBuf = cache_root.join(key);
    if !dir.join("HEAD").exists() {
        std::fs::create_dir_all(&dir)?;
        output({
            let mut c = git(None, &dir);
            c.args(["init", "--bare", "-q"]);
            c
        })?;
        output({
            let mut c = git(None, &dir);
            c.args(["remote", "add", "origin", url]);
            c
        })?;
    }

    let branch = match branch.filter(|b| !b.is_empty()) {
        Some(b) => b.to_string(),
        None => {
            // branch padrão do remoto
            let out = output({
                let mut c = git(token, &dir);
                c.args(["ls-remote", "--symref", "origin", "HEAD"]);
                c
            })?;
            out.lines()
                .find_map(|l| l.strip_prefix("ref: refs/heads/").map(|r| r.split_whitespace().next().unwrap_or("main").to_string()))
                .unwrap_or_else(|| "main".into())
        }
    };

    output({
        let mut c = git(token, &dir);
        c.args(["fetch", "-q", "--depth", "1", "origin", &format!("+refs/heads/{branch}:refs/heads/{branch}")]);
        c
    })
    .with_context(|| format!("não consegui buscar a branch {branch}"))?;

    let commit = output({
        let mut c = git(None, &dir);
        c.args(["rev-parse", &branch]);
        c
    })?
    .trim()
    .to_string();

    let list = output({
        let mut c = git(None, &dir);
        c.args(["ls-tree", "-r", "--name-only", &commit]);
        c
    })?;
    let files: BTreeSet<String> = list
        .lines()
        .filter(|f| {
            let parts: Vec<&str> = f.split('/').collect();
            parts.len() <= MAX_DEPTH + 1 && !parts.iter().any(|p| IGNORED_DIRS.contains(p))
        })
        .map(str::to_string)
        .collect();

    let (dir2, commit2) = (dir.clone(), commit.clone());
    let read = move |rel: &str| -> Option<String> {
        let mut c = git(None, &dir2);
        c.args(["show", &format!("{commit2}:{rel}")]);
        let out = c.output().ok()?;
        (out.status.success() && out.stdout.len() as u64 <= MAX_FILE).then(|| String::from_utf8_lossy(&out.stdout).to_string())
    };
    let mut result = build(files, &read, name_from(url));
    result.branch = Some(branch);
    result.commit = Some(commit);
    Ok(result)
}
