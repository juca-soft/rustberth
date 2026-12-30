//! `rustberth doctor` (diagnóstico) e `rustberth setup` (instala o que falta).
//!
//! - Linux: o .deb já puxa git/python3-venv pelo apt; o setup instala Node 22 (NodeSource),
//!   Docker e cloudflared, e liga o túnel.
//! - Windows: o setup usa o winget (instalando o próprio winget no Server 2022 se faltar)
//!   para Git, Node LTS, Python e cloudflared; instala WSL + Docker Engine; cria as
//!   tarefas agendadas do servidor e do agente.

use crate::config::{self, Config};
use anyhow::{bail, Context, Result};
use serde::Serialize;
use std::{
    io::{BufRead, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub name: &'static str,
    pub ok: bool,
    /// Obrigatório para o RustBerth funcionar (vs. só para alguns tipos de projeto).
    pub required: bool,
    pub detail: String,
    pub needed_for: &'static str,
}

/// Executa e devolve a primeira linha da saída, se o comando existir e der certo.
fn probe(program: &str, args: &[&str]) -> Option<String> {
    let mut c = Command::new(program);
    c.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let out = c.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout);
    let s = if s.trim().is_empty() { String::from_utf8_lossy(&out.stderr).to_string() } else { s.to_string() };
    // wsl.exe escreve em UTF-16
    let s = s.replace('\0', "");
    Some(s.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string())
}

fn node_major(v: &str) -> Option<u32> {
    v.trim_start_matches('v').split('.').next()?.parse().ok()
}

fn python_cmd() -> &'static str {
    if cfg!(windows) {
        "py"
    } else {
        "python3"
    }
}

pub fn doctor(cfg: Option<&Config>) -> Vec<Check> {
    let mut checks = vec![];

    let git = probe("git", &["--version"]);
    checks.push(Check {
        name: "git",
        ok: git.is_some(),
        required: true,
        detail: git.unwrap_or_else(|| "não encontrado".into()),
        needed_for: "clonar repositórios",
    });

    let node = probe("node", &["--version"]);
    let npm = probe(if cfg!(windows) { "npm.cmd" } else { "npm" }, &["--version"]);
    let node_ok = node.as_deref().and_then(node_major).map(|m| m >= 20).unwrap_or(false) && npm.is_some();
    checks.push(Check {
        name: "node",
        ok: node_ok,
        required: false,
        detail: match (&node, &npm) {
            (Some(n), Some(p)) if node_ok => format!("{n} (npm {p})"),
            (Some(n), _) => format!("{n} — precisa de Node 20+ com npm"),
            _ => "não encontrado".into(),
        },
        needed_for: "sites estáticos e projetos Node",
    });

    let py_args: &[&str] = if cfg!(windows) { &["-3", "--version"] } else { &["--version"] };
    let py = probe(python_cmd(), py_args);
    let venv_args: &[&str] = if cfg!(windows) { &["-3", "-m", "venv", "-h"] } else { &["-m", "venv", "-h"] };
    let venv = probe(python_cmd(), venv_args).is_some();
    checks.push(Check {
        name: "python",
        ok: py.is_some() && venv,
        required: false,
        detail: match (&py, venv) {
            (Some(v), true) => v.clone(),
            (Some(v), false) => format!("{v} — falta o módulo venv (python3-venv)"),
            _ => "não encontrado".into(),
        },
        needed_for: "bots e automações Python",
    });

    // Engine de container: usa o comando configurado.
    let engine_cmd: Vec<String> = cfg
        .map(|c| c.container.command.clone())
        .unwrap_or_else(|| config::ContainerConfig::default().command);
    let mut args: Vec<&str> = engine_cmd[1..].iter().map(String::as_str).collect();
    args.extend(["version", "--format", "{{.Server.Version}}"]);
    let engine = probe(&engine_cmd[0], &args);
    checks.push(Check {
        name: "containers",
        ok: engine.is_some(),
        required: false,
        detail: match engine {
            Some(v) => format!("{} — servidor {v}", engine_cmd.join(" ")),
            None => format!("`{}` não respondeu (engine parado ou sem permissão)", engine_cmd.join(" ")),
        },
        needed_for: "projetos do tipo container",
    });

    let cf = probe("cloudflared", &["--version"]);
    checks.push(Check {
        name: "cloudflared",
        ok: cf.is_some(),
        required: false,
        detail: cf.unwrap_or_else(|| "não encontrado".into()),
        needed_for: "publicar subdomínios pelo túnel",
    });

    if let Some(c) = cfg {
        let free = std::net::TcpListener::bind(&c.listen).is_ok();
        // ocupada pode ser o próprio RustBerth rodando: confere pelo /api/health
        let ours = !free
            && std::net::TcpStream::connect(&c.listen)
                .ok()
                .and_then(|mut s| {
                    use std::io::Read;
                    let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(2)));
                    s.write_all(b"GET /api/health HTTP/1.0\r\n\r\n").ok()?;
                    let mut buf = String::new();
                    let _ = s.read_to_string(&mut buf);
                    Some(buf.contains("\"version\""))
                })
                .unwrap_or(false);
        checks.push(Check {
            name: "porta",
            ok: free || ours,
            required: true,
            detail: if ours {
                format!("{} — RustBerth rodando", c.listen)
            } else if free {
                format!("{} — livre", c.listen)
            } else {
                format!("{} — ocupada por OUTRO programa; troque `listen`", c.listen)
            },
            needed_for: "painel e API",
        });
    }

    #[cfg(windows)]
    {
        let wg = probe("winget", &["--version"]);
        checks.push(Check {
            name: "winget",
            ok: wg.is_some(),
            required: false,
            detail: wg.unwrap_or_else(|| "não encontrado (o setup instala)".into()),
            needed_for: "instalar dependências pelo setup",
        });
    }

    checks
}

pub fn print_doctor(checks: &[Check]) {
    println!();
    for c in checks {
        let mark = if c.ok { "✓" } else if c.required { "✗" } else { "–" };
        println!("  {mark} {:<12} {:<55} ({})", c.name, c.detail, c.needed_for);
    }
    println!();
    if checks.iter().any(|c| !c.ok) {
        println!("  Rode `rustberth setup` para instalar o que falta.");
    }
}

// ---------------------------------------------------------------- setup

pub struct SetupOpts {
    pub yes: bool,
    pub tunnel_token: Option<String>,
    pub config_path: PathBuf,
}

fn ask(question: &str, default_yes: bool, opts: &SetupOpts) -> bool {
    if opts.yes {
        println!("{question} [auto: sim]");
        return true;
    }
    let hint = if default_yes { "[S/n]" } else { "[s/N]" };
    print!("{question} {hint} ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    if std::io::stdin().lock().read_line(&mut line).is_err() {
        return default_yes;
    }
    match line.trim().to_lowercase().as_str() {
        "" => default_yes,
        "s" | "sim" | "y" | "yes" => true,
        _ => false,
    }
}

fn ask_text(question: &str, opts: &SetupOpts) -> Option<String> {
    if opts.yes {
        return None;
    }
    print!("{question} ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line).ok()?;
    let t = line.trim().to_string();
    (!t.is_empty()).then_some(t)
}

/// Roda um comando mostrando a saída; falha se o código de saída não for 0.
fn run(program: &str, args: &[&str]) -> Result<()> {
    println!("  $ {program} {}", args.join(" "));
    let st = Command::new(program).args(args).status().with_context(|| format!("executando {program}"))?;
    if !st.success() {
        bail!("{program} terminou com {st}");
    }
    Ok(())
}

fn find<'a>(checks: &'a [Check], name: &str) -> &'a Check {
    checks.iter().find(|c| c.name == name).expect("check existe")
}

pub fn setup(opts: SetupOpts) -> Result<()> {
    #[cfg(unix)]
    if unsafe { libc::geteuid() } != 0 {
        bail!("rode com sudo: sudo rustberth setup");
    }
    println!("RustBerth setup — verificando o sistema…");
    let cfg = Config::load(&opts.config_path).ok();
    let checks = doctor(cfg.as_ref());
    print_doctor(&checks);

    #[cfg(unix)]
    linux::setup(&opts, &checks)?;
    #[cfg(windows)]
    windows::setup(&opts, &checks)?;

    println!("\nResultado final (programas recém-instalados podem só aparecer num terminal novo):");
    let cfg = Config::load(&opts.config_path).ok();
    print_doctor(&doctor(cfg.as_ref()));
    Ok(())
}

fn ensure_config(path: &Path, data_dir: &Path) -> Result<()> {
    if path.exists() {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::create_dir_all(data_dir)?;
    std::fs::write(path, config::template(data_dir))?;
    crate::crypto::SecretBox::load_or_create(&data_dir.join("master.key"))?;
    println!("  ✓ configuração criada em {}", path.display());
    Ok(())
}

// ---------------------------------------------------------------- Linux

#[cfg(unix)]
mod linux {
    use super::*;

    fn arch() -> &'static str {
        if cfg!(target_arch = "aarch64") {
            "arm64"
        } else {
            "amd64"
        }
    }

    pub fn setup(opts: &SetupOpts, checks: &[Check]) -> Result<()> {
        if unsafe { libc::geteuid() } != 0 {
            bail!("rode com sudo: sudo rustberth setup");
        }
        let has_apt = probe("apt-get", &["--version"]).is_some();
        if !has_apt {
            bail!("este setup automático cobre Debian/Ubuntu (apt). Instale manualmente: git, python3-venv, Node 20+, docker, cloudflared");
        }

        if !find(checks, "git").ok || !find(checks, "python").ok {
            run("apt-get", &["update"])?;
            run("apt-get", &["install", "-y", "git", "python3", "python3-venv", "ca-certificates", "curl"])?;
        }

        if !find(checks, "node").ok
            && ask("Instalar Node.js 22 (NodeSource)? Necessário para sites React/Vite e apps Node.", true, opts)
        {
            run("sh", &["-c", "curl -fsSL https://deb.nodesource.com/setup_22.x | bash -"])?;
            run("apt-get", &["install", "-y", "nodejs"])?;
        }

        if !find(checks, "containers").ok
            && ask("Instalar Docker Engine (docker.io)? Necessário para projetos do tipo container.", true, opts)
        {
            run("apt-get", &["install", "-y", "docker.io"])?;
            let _ = run("systemctl", &["enable", "--now", "docker"]);
        }
        // o serviço roda como `rustberth`: precisa do grupo docker
        if probe("getent", &["group", "docker"]).is_some() && probe("id", &["rustberth"]).is_some() {
            let _ = run("usermod", &["-aG", "docker", "rustberth"]);
        }

        if !find(checks, "cloudflared").ok && ask("Instalar cloudflared (Cloudflare Tunnel)?", true, opts) {
            let url = format!(
                "https://github.com/cloudflare/cloudflared/releases/latest/download/cloudflared-linux-{}.deb",
                arch()
            );
            run("curl", &["-fL", "-o", "/tmp/cloudflared.deb", &url])?;
            run("apt-get", &["install", "-y", "/tmp/cloudflared.deb"])?;
        }

        let token = opts.tunnel_token.clone().or_else(|| {
            ask_text("Token do túnel da Cloudflare (Zero Trust › Networks › Tunnels), Enter para pular:", opts)
        });
        if let Some(t) = token {
            run("cloudflared", &["service", "install", &t])?;
        }

        ensure_config(&opts.config_path, &config::system_data_dir())?;
        if probe("systemctl", &["is-enabled", "rustberth"]).is_some() {
            let _ = run("systemctl", &["restart", "rustberth"]);
        }
        Ok(())
    }
}

// ---------------------------------------------------------------- Windows

#[cfg(windows)]
mod windows {
    use super::*;

    const INSTALL_PS1: &str = include_str!("../../scripts/windows/install.ps1");

    fn is_admin() -> bool {
        probe("net", &["session"]).is_some()
    }

    fn powershell(script: &str) -> Result<()> {
        run("powershell.exe", &["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", script])
    }

    fn winget_install(id: &str) -> Result<()> {
        let base = ["install", "--id", id, "-e", "--silent", "--accept-package-agreements", "--accept-source-agreements"];
        // nem todo pacote tem instalador "machine"; se falhar, tenta o padrão do pacote
        let mut machine = base.to_vec();
        machine.extend(["--scope", "machine"]);
        run("winget", &machine).or_else(|_| run("winget", &base))
    }

    fn ensure_winget() -> Result<()> {
        if probe("winget", &["--version"]).is_some() {
            return Ok(());
        }
        println!("  winget não encontrado — instalando (Windows Server 2022 não traz por padrão)…");
        powershell(
            "Install-PackageProvider -Name NuGet -Force | Out-Null; \
             Install-Module -Name Microsoft.WinGet.Client -Force -Repository PSGallery | Out-Null; \
             Repair-WinGetPackageManager -AllUsers",
        )?;
        if probe("winget", &["--version"]).is_none() {
            bail!("não consegui instalar o winget. Instale o 'App Installer' manualmente e rode o setup de novo.");
        }
        Ok(())
    }

    fn wsl_has_distro(name: &str) -> bool {
        probe("wsl", &["-l", "-q"]).is_some()
            && Command::new("wsl")
                .args(["-l", "-q"])
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).replace('\0', "").lines().any(|l| l.trim() == name))
                .unwrap_or(false)
    }

    pub fn setup(opts: &SetupOpts, checks: &[Check]) -> Result<()> {
        if !is_admin() {
            println!("Pedindo permissão de administrador…");
            let exe = std::env::current_exe()?;
            powershell(&format!(
                "Start-Process -FilePath '{}' -ArgumentList 'setup','--config','\"{}\"' -Verb RunAs",
                exe.display(),
                opts.config_path.display()
            ))?;
            std::process::exit(0);
        }
        let user = std::env::var("USERNAME").unwrap_or_default();
        println!("Instalando para o usuário {user}. Ele será o dono dos processos, do WSL e das tarefas.");
        println!("(Para RPA, faça login com o usuário dedicado — ex.: rpa — antes de rodar o setup.)\n");

        ensure_winget()?;
        if !find(checks, "git").ok {
            winget_install("Git.Git")?;
        }
        if !find(checks, "node").ok && ask("Instalar Node.js LTS?", true, opts) {
            winget_install("OpenJS.NodeJS.LTS")?;
        }
        if !find(checks, "python").ok && ask("Instalar Python 3.12?", true, opts) {
            winget_install("Python.Python.3.12")?;
        }
        if !find(checks, "cloudflared").ok && ask("Instalar cloudflared?", true, opts) {
            winget_install("Cloudflare.cloudflared")?;
        }

        if !find(checks, "containers").ok
            && ask("Preparar containers (WSL2 + Ubuntu + Docker Engine)? Exige Windows Server 2022+.", true, opts)
        {
            if !wsl_has_distro("Ubuntu") {
                run("wsl", &["--install", "-d", "Ubuntu", "--no-launch"])?;
                println!("\n  ⚠ Reinicie o Windows e rode `rustberth setup` de novo para terminar o Docker.");
            } else {
                run(
                    "wsl",
                    &[
                        "-d", "Ubuntu", "-u", "root", "--", "sh", "-c",
                        "apt-get update && apt-get install -y docker.io && (systemctl enable --now docker || service docker start)",
                    ],
                )?;
            }
        }

        let token = opts.tunnel_token.clone().or_else(|| {
            ask_text("Token do túnel da Cloudflare (Zero Trust › Networks › Tunnels), Enter para pular:", opts)
        });
        if let Some(t) = token {
            run("cloudflared", &["service", "install", &t])?;
        }

        ensure_config(&opts.config_path, &config::system_data_dir())?;

        if ask("Registrar o RustBerth para iniciar com o Windows (servidor + agente desktop)?", true, opts) {
            let ps1 = std::env::temp_dir().join("rustberth-install.ps1");
            // BOM: o Windows PowerShell 5.1 só lê UTF-8 (acentos) com BOM
            std::fs::write(&ps1, format!("\u{FEFF}{}", INSTALL_PS1.trim_start_matches('\u{feff}')))?;
            let exe = std::env::current_exe()?;
            run(
                "powershell.exe",
                &[
                    "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", &ps1.display().to_string(),
                    "-User", &user,
                    "-Exe", &exe.display().to_string(),
                    "-Config", &opts.config_path.display().to_string(),
                ],
            )?;
        }
        Ok(())
    }
}

/// Versão do servidor Docker/Podman, se ele responder.
pub fn engine_version(command: &[String]) -> Option<String> {
    let mut args: Vec<&str> = command[1..].iter().map(String::as_str).collect();
    args.extend(["version", "--format", "{{.Server.Version}}"]);
    probe(&command[0], &args)
}
