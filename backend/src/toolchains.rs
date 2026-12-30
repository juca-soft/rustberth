//! Node.js, pnpm, Go e Rust em versões fixas, baixados para `<dados>/toolchains`.
//!
//! Não mexem no que já existe no sistema: valem só para os builds e processos do RustBerth, que
//! os encontra primeiro no PATH. `current/<ferramenta>` aponta para a pasta de executáveis da
//! versão em uso, então trocar de versão não muda o PATH. Python vem do sistema.

use anyhow::{bail, Context, Result};
use serde::Serialize;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::process::Command;

pub struct Tool {
    pub id: &'static str,
    pub name: &'static str,
    /// Versão instalada quando ninguém escolhe outra.
    pub pinned: &'static str,
    pub note: Option<&'static str>,
}

pub const TOOLS: &[Tool] = &[
    Tool { id: "node", name: "Node.js", pinned: "26.15.1", note: None },
    Tool { id: "pnpm", name: "pnpm", pinned: "12.31.0", note: Some("Precisa do Node.js") },
    Tool { id: "go", name: "Go", pinned: "1.27.5", note: None },
    Tool {
        id: "rust",
        name: "Rust",
        pinned: "1.101.0",
        note: Some(if cfg!(windows) {
            "Para compilar também é preciso o Visual Studio Build Tools (C++)"
        } else {
            "Para compilar também é preciso um compilador C (pacote build-essential)"
        }),
    },
];

pub fn tool(id: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.id == id)
}

/// Coloca as ferramentas no começo do PATH deste processo. Chamar antes de criar threads.
pub fn prepend_path(root: &Path) {
    let mut dirs: Vec<PathBuf> = TOOLS.iter().map(|t| root.join("current").join(t.id)).collect();
    dirs.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
    if let Ok(p) = std::env::join_paths(dirs) {
        std::env::set_var("PATH", p);
    }
}

#[derive(Default, Clone)]
struct Job {
    running: bool,
    error: Option<String>,
}

pub struct Toolchains {
    root: PathBuf,
    http: reqwest::Client,
    jobs: Mutex<HashMap<&'static str, Job>>,
    latest: Mutex<Option<(HashMap<&'static str, String>, Instant)>>,
    /// Uma instalação por vez (o pnpm usa o Node).
    one: tokio::sync::Mutex<()>,
}

#[derive(Serialize)]
pub struct Status {
    pub id: &'static str,
    pub name: &'static str,
    pub pinned: &'static str,
    pub note: Option<&'static str>,
    /// Versão instalada pelo RustBerth.
    pub installed: Option<String>,
    /// Versão que os builds usam agora (a do RustBerth ou a do sistema).
    pub in_use: Option<String>,
    /// Última estável publicada (`None` sem internet).
    pub latest: Option<String>,
    pub installing: bool,
    pub error: Option<String>,
}

impl Toolchains {
    pub fn new(root: PathBuf, http: reqwest::Client) -> Arc<Self> {
        Arc::new(Self { root, http, jobs: Mutex::default(), latest: Mutex::default(), one: tokio::sync::Mutex::new(()) })
    }

    pub fn installed(&self, id: &str) -> Option<String> {
        let v = std::fs::read_to_string(self.root.join(id).join("current.txt")).ok()?;
        self.root.join("current").join(id).exists().then(|| v.trim().to_string())
    }

    pub async fn status(&self) -> Vec<Status> {
        let latest = self.latest().await;
        let mut out = vec![];
        for t in TOOLS {
            let job = self.jobs.lock().unwrap().get(t.id).cloned().unwrap_or_default();
            out.push(Status {
                id: t.id,
                name: t.name,
                pinned: t.pinned,
                note: t.note,
                installed: self.installed(t.id),
                in_use: version_in_use(t.id).await,
                latest: latest.get(t.id).cloned(),
                installing: job.running,
                error: job.error,
            });
        }
        out
    }

    /// Instala em segundo plano. `false` = já está instalando.
    pub fn spawn_install(self: &Arc<Self>, tool: &'static Tool, version: String) -> bool {
        {
            let mut jobs = self.jobs.lock().unwrap();
            let job = jobs.entry(tool.id).or_default();
            if job.running {
                return false;
            }
            *job = Job { running: true, error: None };
        }
        let me = self.clone();
        tokio::spawn(async move {
            let r = me.install(tool, &version).await;
            if let Err(e) = &r {
                tracing::warn!(ferramenta = tool.id, error = %format!("{e:#}"), "instalação falhou");
            }
            let error = r.err().map(|e| format!("{e:#}"));
            me.jobs.lock().unwrap().insert(tool.id, Job { running: false, error });
        });
        true
    }

    /// Baixa, confere a soma SHA-256 e passa a usar a versão. Repetir não faz nada.
    pub async fn install(&self, tool: &Tool, version: &str) -> Result<()> {
        if !valid_version(version) {
            bail!("versão inválida: {version}");
        }
        let _one = self.one.lock().await;
        if self.installed(tool.id).as_deref() == Some(version) {
            return Ok(());
        }
        let base = self.root.join(tool.id);
        tokio::fs::create_dir_all(&base).await?;
        // pasta provisória: uma instalação interrompida não parece completa
        let tmp = self.root.join(format!(".tmp-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir_all(&tmp).await?;
        let r = self.install_into(tool, version, &base, &tmp).await;
        let _ = tokio::fs::remove_dir_all(&tmp).await;
        let bin = r?;
        if !bin.exists() {
            bail!("a instalação terminou, mas {} não existe", bin.display());
        }
        let link = self.root.join("current").join(tool.id);
        tokio::task::spawn_blocking(move || point_to(&link, &bin)).await??;
        let previous = std::fs::read_to_string(base.join("current.txt")).unwrap_or_default();
        tokio::fs::write(base.join("current.txt"), version).await?;
        self.drop_old(tool, version, previous.trim()).await;
        Ok(())
    }

    /// Devolve a pasta com os executáveis.
    async fn install_into(&self, tool: &Tool, v: &str, base: &Path, tmp: &Path) -> Result<PathBuf> {
        let dest = base.join(v);
        let (os, arch) = platform()?;
        match tool.id {
            "node" => {
                let ext = if cfg!(windows) { "zip" } else { "tar.gz" };
                let file = format!("node-v{v}-{}-{}.{ext}", if os == "windows" { "win" } else { os }, if arch == "amd64" { "x64" } else { arch });
                let url = format!("https://nodejs.org/dist/v{v}");
                let sums = self.text(&format!("{url}/SHASUMS256.txt")).await?;
                let sum = sums.lines().find_map(|l| l.split_once("  ").filter(|(_, f)| *f == file).map(|(s, _)| s.to_string()));
                self.unpack(&format!("{url}/{file}"), &sum.with_context(|| format!("não há Node {v} para este sistema"))?, tmp, &dest).await?;
                Ok(if cfg!(windows) { dest } else { dest.join("bin") })
            }
            "go" => {
                let ext = if cfg!(windows) { "zip" } else { "tar.gz" };
                let url = format!("https://dl.google.com/go/go{v}.{os}-{arch}.{ext}");
                let sum = self.text(&format!("{url}.sha256")).await?;
                self.unpack(&url, sum.trim(), tmp, &dest).await?;
                Ok(dest.join("bin"))
            }
            "pnpm" => {
                // o npm confere a integridade do pacote
                let npm = if cfg!(windows) { "npm.cmd" } else { "npm" };
                let mut c = Command::new(npm);
                c.args(["install", "--no-audit", "--no-fund", "--prefix"]).arg(tmp).arg(format!("pnpm@{v}"));
                exec(c).await.context("npm install pnpm (instale o Node.js antes)")?;
                let _ = tokio::fs::remove_dir_all(&dest).await;
                tokio::fs::rename(tmp, &dest).await?;
                Ok(dest.join("node_modules").join(".bin"))
            }
            "rust" => {
                let triple = match (os, arch) {
                    ("windows", "amd64") => "x86_64-pc-windows-msvc",
                    ("windows", _) => "aarch64-pc-windows-msvc",
                    (_, "amd64") => "x86_64-unknown-linux-gnu",
                    _ => "aarch64-unknown-linux-gnu",
                };
                let exe = if cfg!(windows) { "rustup-init.exe" } else { "rustup-init" };
                let url = format!("https://static.rust-lang.org/rustup/dist/{triple}/{exe}");
                let sum = self.text(&format!("{url}.sha256")).await?;
                let init = tmp.join(exe);
                download(&self.http, &url, sum.split_whitespace().next().unwrap_or(""), &init).await?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::set_permissions(&init, std::fs::Permissions::from_mode(0o755))?;
                }
                let mut c = Command::new(&init);
                c.args(["-y", "--no-modify-path", "--profile", "minimal", "--default-toolchain", v])
                    .env("RUSTUP_HOME", base.join("rustup"))
                    .env("CARGO_HOME", base.join("cargo"))
                    .env("RUSTUP_INIT_SKIP_PATH_CHECK", "yes");
                exec(c).await.context("rustup")?;
                // direto na toolchain: dispensa RUSTUP_HOME na hora de compilar
                Ok(base.join("rustup").join("toolchains").join(format!("{v}-{triple}")).join("bin"))
            }
            other => bail!("ferramenta desconhecida: {other}"),
        }
    }

    async fn text(&self, url: &str) -> Result<String> {
        let r = self.http.get(url).timeout(Duration::from_secs(20)).send().await?;
        Ok(r.error_for_status()?.text().await?)
    }

    /// Baixa, extrai e move a única pasta do pacote para `dest`.
    async fn unpack(&self, url: &str, sha256: &str, tmp: &Path, dest: &Path) -> Result<()> {
        let file = tmp.join("pacote");
        download(&self.http, url, sha256, &file).await?;
        let out = tmp.join("x");
        tokio::fs::create_dir_all(&out).await?;
        // o tar do Windows também abre .zip
        let mut c = Command::new("tar");
        c.arg("-xf").arg(&file).arg("-C").arg(&out);
        exec(c).await.context("extraindo")?;
        let dir = std::fs::read_dir(&out)?.flatten().next().context("pacote vazio")?.path();
        let _ = tokio::fs::remove_dir_all(dest).await;
        tokio::fs::rename(dir, dest).await?;
        Ok(())
    }

    /// Apaga versões antigas, menos a anterior: processos no ar ainda podem usá-la.
    async fn drop_old(&self, tool: &Tool, current: &str, previous: &str) {
        if tool.id == "rust" {
            return; // o rustup cuida das dele
        }
        for e in std::fs::read_dir(self.root.join(tool.id)).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if e.path().is_dir() && name != current && name != previous {
                let _ = tokio::fs::remove_dir_all(e.path()).await;
            }
        }
    }

    async fn latest(&self) -> HashMap<&'static str, String> {
        if let Some((m, at)) = self.latest.lock().unwrap().as_ref() {
            if at.elapsed() < Duration::from_secs(if m.len() == TOOLS.len() { 6 * 3600 } else { 300 }) {
                return m.clone();
            }
        }
        let json = |url: &'static str| async move {
            let r = self.http.get(url).timeout(Duration::from_secs(5)).send().await.ok()?;
            r.error_for_status().ok()?.json::<serde_json::Value>().await.ok()
        };
        let (node, pnpm, go, rust) = tokio::join!(
            json("https://nodejs.org/dist/index.json"),
            json("https://registry.npmjs.org/pnpm/latest"),
            json("https://go.dev/dl/?mode=json"),
            json("https://api.github.com/repos/rust-lang/rust/releases/latest"),
        );
        let lts = node.and_then(|n| n.as_array()?.iter().find(|r| r["lts"].is_string())?["version"].as_str().map(|v| v.trim_start_matches('v').to_string()));
        let found = [
            ("node", lts),
            ("pnpm", pnpm.and_then(|p| p["version"].as_str().map(str::to_owned))),
            ("go", go.and_then(|g| g[0]["version"].as_str().map(|v| v.trim_start_matches("go").to_string()))),
            ("rust", rust.and_then(|r| r["tag_name"].as_str().map(str::to_owned))),
        ];
        let map: HashMap<_, _> = found.into_iter().filter_map(|(k, v)| Some((k, v.filter(|v| valid_version(v))?))).collect();
        *self.latest.lock().unwrap() = Some((map.clone(), Instant::now()));
        map
    }
}

/// Baixa para `dest`. Se a soma não conferir, o arquivo é apagado e dá erro.
pub async fn download(http: &reqwest::Client, url: &str, sha256: &str, dest: &Path) -> Result<()> {
    use futures::StreamExt;
    use sha2::{Digest, Sha256};
    use tokio::io::AsyncWriteExt;
    let r = http.get(url).send().await?.error_for_status()?;
    let mut hash = Sha256::new();
    let mut f = tokio::fs::File::create(dest).await?;
    let mut stream = r.bytes_stream();
    while let Some(chunk) = tokio::time::timeout(Duration::from_secs(60), stream.next()).await.context("download parado")? {
        let chunk = chunk?;
        hash.update(&chunk);
        f.write_all(&chunk).await?;
    }
    f.flush().await?;
    let got = hex::encode(hash.finalize());
    if !got.eq_ignore_ascii_case(sha256) {
        drop(f);
        let _ = tokio::fs::remove_file(dest).await;
        bail!("a soma de verificação de {url} não confere. Nada foi instalado");
    }
    Ok(())
}

/// De onde sai cada ferramenta, para o log do setup.
pub fn origin(id: &str) -> &'static str {
    match id {
        "node" => "https://nodejs.org/dist",
        "pnpm" => "https://registry.npmjs.org",
        "go" => "https://dl.google.com/go",
        _ => "https://static.rust-lang.org",
    }
}

pub fn valid_version(v: &str) -> bool {
    let parts: Vec<&str> = v.split('.').collect();
    (2..=3).contains(&parts.len()) && parts.iter().all(|p| !p.is_empty() && p.len() <= 5 && p.chars().all(|c| c.is_ascii_digit()))
}

fn platform() -> Result<(&'static str, &'static str)> {
    let os = if cfg!(windows) { "windows" } else if cfg!(target_os = "linux") { "linux" } else { bail!("sistema não suportado") };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        a => bail!("processador não suportado: {a}"),
    };
    Ok((os, arch))
}

async fn exec(mut c: Command) -> Result<()> {
    #[cfg(windows)]
    c.creation_flags(0x0800_0000);
    let out = c.stdin(Stdio::null()).kill_on_drop(true).output().await?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let tail: Vec<&str> = err.lines().rev().take(5).collect();
        bail!("{}", tail.into_iter().rev().collect::<Vec<_>>().join(" "));
    }
    Ok(())
}

pub async fn version_in_use(id: &str) -> Option<String> {
    let (program, arg) = match id {
        "node" => ("node", "--version"),
        "pnpm" => (if cfg!(windows) { "pnpm.cmd" } else { "pnpm" }, "--version"),
        "go" => ("go", "version"),
        "rust" => ("rustc", "--version"),
        _ => return None,
    };
    let mut c = Command::new(program);
    #[cfg(windows)]
    c.creation_flags(0x0800_0000);
    c.arg(arg).stdin(Stdio::null()).kill_on_drop(true);
    let out = tokio::time::timeout(Duration::from_secs(5), c.output()).await.ok()?.ok()?;
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    // "v26.1.0", "go version go1.27.5 linux/amd64", "rustc 1.101.0 (...)"
    text.split_whitespace()
        .map(|w| w.trim_start_matches("go").trim_start_matches('v'))
        .find(|w| w.starts_with(|c: char| c.is_ascii_digit()))
        .map(str::to_owned)
        .filter(|_| out.status.success())
}

/// Troca o atalho `link` para `target`.
fn point_to(link: &Path, target: &Path) -> Result<()> {
    std::fs::create_dir_all(link.parent().context("sem pasta")?)?;
    #[cfg(unix)]
    {
        let tmp = link.with_extension("novo");
        let _ = std::fs::remove_file(&tmp);
        std::os::unix::fs::symlink(target, &tmp)?;
        std::fs::rename(&tmp, link)?;
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // junção: não exige privilégio, ao contrário do link simbólico. remove_dir só tira o atalho.
        if link.symlink_metadata().is_ok() {
            std::fs::remove_dir(link)?;
        }
        let st = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .creation_flags(0x0800_0000)
            .output()?;
        if !st.status.success() {
            bail!("não consegui criar o atalho {}", link.display());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versoes() {
        assert!(TOOLS.iter().all(|t| valid_version(t.pinned)));
        for ruim in ["", "1", "latest", "1.2.3-rc1", "../1.2", "1..2"] {
            assert!(!valid_version(ruim), "{ruim}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn troca_o_atalho() {
        let d = std::env::temp_dir().join(format!("rb-tc-{}", uuid::Uuid::new_v4()));
        for v in ["1", "2"] {
            std::fs::create_dir_all(d.join(v)).unwrap();
            point_to(&d.join("current").join("x"), &d.join(v)).unwrap();
            assert_eq!(std::fs::read_link(d.join("current/x")).unwrap(), d.join(v));
        }
        std::fs::remove_dir_all(d).unwrap();
    }
}
