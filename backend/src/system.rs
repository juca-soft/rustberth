//! `rustberth doctor` (diagnóstico) e `rustberth setup` (instala o que falta).
//!
//! - Linux (Debian/Ubuntu): git, Python, Docker e cloudflared pelo apt; o serviço é do systemd.
//! - Windows: Git, Python e cloudflared pelo winget (instalando o próprio winget no Server 2022
//!   se faltar); WSL2 + Docker Engine; serviço do Windows e agente no logon.
//! - Nos dois: Node.js, pnpm, Go e Rust em versões fixas (ver `toolchains`).
//!
//! Rodar o setup de novo é seguro: cada passo confere antes se já está feito. Um passo que falha
//! não impede os outros, e o relatório final diz o que faltou e como corrigir.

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
    /// Como resolver, quando `ok` é falso.
    pub fix: Option<String>,
}

impl Check {
    fn new(name: &'static str, ok: bool, detail: String, needed_for: &'static str, fix: &str) -> Self {
        Self { name, ok, required: false, detail, needed_for, fix: (!ok).then(|| fix.to_string()) }
    }
    fn required(mut self) -> Self {
        self.required = true;
        self
    }
}

/// Versão do servidor Docker/Podman, se ele responder.
pub fn engine_version(command: &[String]) -> Option<String> {
    let mut args: Vec<&str> = command[1..].iter().map(String::as_str).collect();
    args.extend(["version", "--format", "{{.Server.Version}}"]);
    probe(&command[0], &args)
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

/// `rustberth setup` com o que a pessoa precisa digitar antes.
const SETUP: &str = if cfg!(windows) { "rode `rustberth setup` como administrador" } else { "rode `sudo rustberth setup`" };

pub fn doctor(cfg: Option<&Config>) -> Vec<Check> {
    let missing = || "não encontrado".to_string();
    let mut checks = vec![];

    let git = probe("git", &["--version"]);
    checks.push(Check::new("git", git.is_some(), git.unwrap_or_else(missing), "clonar repositórios", SETUP).required());

    let node = probe("node", &["--version"]);
    let npm = probe(if cfg!(windows) { "npm.cmd" } else { "npm" }, &["--version"]);
    let node_ok = node.as_deref().and_then(node_major).is_some_and(|m| m >= 20) && npm.is_some();
    let detail = match (&node, &npm) {
        (Some(n), Some(p)) if node_ok => format!("{n} (npm {p})"),
        (Some(n), _) => format!("{n} — precisa de Node 20+ com npm"),
        _ => missing(),
    };
    let panel = "instale em Configurações › Ferramentas, no painel";
    checks.push(Check::new("node", node_ok, detail, "sites estáticos e projetos Node", panel));
    let pnpm = probe(if cfg!(windows) { "pnpm.cmd" } else { "pnpm" }, &["--version"]);
    checks.push(Check::new("pnpm", pnpm.is_some(), pnpm.unwrap_or_else(missing), "projetos com pnpm-lock.yaml", panel));

    let py_args: &[&str] = if cfg!(windows) { &["-3", "--version"] } else { &["--version"] };
    let py = probe(python_cmd(), py_args);
    let venv_args: &[&str] = if cfg!(windows) { &["-3", "-m", "venv", "-h"] } else { &["-m", "venv", "-h"] };
    let venv = probe(python_cmd(), venv_args).is_some();
    let detail = match (&py, venv) {
        (Some(v), true) => v.clone(),
        (Some(v), false) => format!("{v} — falta o módulo venv"),
        _ => missing(),
    };
    checks.push(Check::new("python", py.is_some() && venv, detail, "bots e automações Python", SETUP));

    let go = probe("go", &["version"]);
    checks.push(Check::new("go", go.is_some(), go.unwrap_or_else(missing), "projetos Go fora de container", panel));
    let rust = probe("cargo", &["--version"]);
    checks.push(Check::new("rust", rust.is_some(), rust.unwrap_or_else(missing), "projetos Rust fora de container", panel));

    // Engine de container: usa o comando configurado.
    let engine_cmd: Vec<String> = cfg
        .map(|c| c.container.command.clone())
        .unwrap_or_else(|| config::ContainerConfig::default().command);
    let engine = engine_version(&engine_cmd);
    let installed = probe(&engine_cmd[0], &["--version"]).is_some();
    let detail = match &engine {
        Some(v) => format!("{} — servidor {v}", engine_cmd.join(" ")),
        None if installed => format!("`{}` não respondeu", engine_cmd.join(" ")),
        None => missing(),
    };
    let fix = match (installed, cfg!(windows)) {
        (false, _) => SETUP.to_string(),
        (true, true) => "inicie o Docker dentro do WSL: `wsl -d Ubuntu -u root -- service docker start`".into(),
        (true, false) => "ligue o Docker (`sudo systemctl enable --now docker`) e dê acesso ao usuário do serviço \
                          (`sudo usermod -aG docker rustberth && sudo systemctl restart rustberth`)"
            .into(),
    };
    let engine_ok = engine.is_some();
    checks.push(Check::new("containers", engine_ok, detail, "projetos em container", &fix));
    if engine_ok {
        let mut args: Vec<&str> = engine_cmd[1..].iter().map(String::as_str).collect();
        args.extend(["compose", "version", "--short"]);
        let compose = probe(&engine_cmd[0], &args);
        checks.push(Check::new(
            "compose",
            compose.is_some(),
            compose.unwrap_or_else(missing),
            "repositórios com compose.yaml",
            if cfg!(windows) { SETUP } else { "`sudo apt install docker-compose-v2` (ou docker-compose-plugin)" },
        ));
    }

    let cf = probe("cloudflared", &["--version"]);
    checks.push(Check::new("cloudflared", cf.is_some(), cf.unwrap_or_else(missing), "publicar domínios pelo túnel", SETUP));

    if let Some(c) = cfg {
        checks.push(port_check("porta", &c.listen, "listen", "painel e API", true));
        checks.push(port_check("proxy", &c.proxy_listen, "proxy_listen", "domínios dos projetos", false));
    }
    checks.extend(service_check());

    #[cfg(windows)]
    {
        let wg = probe("winget", &["--version"]);
        checks.push(Check::new("winget", wg.is_some(), wg.unwrap_or_else(missing), "instalar dependências pelo setup", SETUP));
    }

    checks
}

/// A porta está livre ou é o próprio RustBerth?
fn port_check(name: &'static str, addr: &str, key: &str, needed_for: &'static str, panel: bool) -> Check {
    let free = std::net::TcpListener::bind(addr).is_ok();
    let ours = !free
        && std::net::TcpStream::connect(addr)
            .ok()
            .and_then(|mut s| {
                use std::io::Read;
                let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(2)));
                s.write_all(b"GET /api/health HTTP/1.0\r\n\r\n").ok()?;
                let mut buf = String::new();
                let _ = s.read_to_string(&mut buf);
                Some(if panel { buf.contains("\"version\"") } else { buf.contains("Nenhum projeto deste servidor") })
            })
            .unwrap_or(false);
    let detail = match (ours, free) {
        (true, _) => format!("{addr} — RustBerth rodando"),
        (_, true) => format!("{addr} — livre"),
        _ => format!("{addr} — ocupada por outro programa"),
    };
    let see = if cfg!(windows) { "netstat -ano | findstr <porta>" } else { "sudo ss -ltnp | grep <porta>" };
    Check::new(name, free || ours, detail, needed_for, &format!("troque `{key}` no rustberth.toml (veja quem usa: `{see}`)")).required()
}

/// Só aparece quando o serviço está instalado.
fn service_check() -> Option<Check> {
    let (exists, active, fix) = if cfg!(windows) {
        let out = probe("powershell.exe", &["-NoProfile", "-Command", "(Get-Service RustBerth -ErrorAction Stop).Status"]);
        (out.is_some(), out.as_deref() == Some("Running"), "`Start-Service RustBerth`; o motivo fica em %ProgramData%\\RustBerth\\data\\logs\\rustberth.log")
    } else {
        let exists = probe("systemctl", &["cat", "rustberth"]).is_some();
        (exists, probe("systemctl", &["is-active", "rustberth"]).is_some(), "`sudo systemctl start rustberth`; o motivo aparece em `journalctl -u rustberth -n 50`")
    };
    exists.then(|| Check::new("serviço", active, if active { "ativo" } else { "parado" }.into(), "iniciar com o sistema", fix).required())
}

pub fn print_doctor(checks: &[Check]) {
    println!();
    for c in checks {
        let mark = if c.ok { "✓" } else if c.required { "✗" } else { "–" };
        println!("  {mark} {:<12} {:<55} ({})", c.name, c.detail, c.needed_for);
        if let Some(fix) = &c.fix {
            println!("      ↳ {fix}");
        }
    }
    println!();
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

/// O que deu errado no setup, para o relatório do fim.
#[derive(Default)]
struct Report {
    failed: Vec<(String, String, String)>,
}

impl Report {
    /// Roda um passo. A falha entra no relatório com a forma de corrigir, e o setup continua.
    fn step(&mut self, name: &str, fix: &str, f: impl FnOnce() -> Result<()>) -> bool {
        println!("\n▸ {name}");
        match f() {
            Ok(()) => true,
            Err(e) => {
                println!("  ✗ {e:#}");
                self.failed.push((name.into(), format!("{e:#}"), fix.into()));
                false
            }
        }
    }

    fn print(&self) {
        if self.failed.is_empty() {
            println!("✓ Todos os passos terminaram sem erro.");
            return;
        }
        println!("✗ {} passo(s) falharam:", self.failed.len());
        for (name, why, fix) in &self.failed {
            println!("  • {name}\n      motivo: {why}\n      como corrigir: {fix}");
        }
        println!("  Depois de corrigir, rode o setup de novo: o que já está pronto é pulado.");
    }
}

/// Node, pnpm, Go e Rust em versões fixas, na pasta de dados.
fn install_toolchains(opts: &SetupOpts, checks: &[Check], report: &mut Report) {
    let Ok(cfg) = Config::load(&opts.config_path) else { return };
    let root = cfg.toolchains_dir();
    crate::toolchains::prepend_path(&root);
    let tc = crate::toolchains::Toolchains::new(root, reqwest::Client::new());
    let rt = tokio::runtime::Handle::current();
    for (id, default) in [("node", true), ("pnpm", true), ("go", false), ("rust", false)] {
        let tool = crate::toolchains::tool(id).expect("ferramenta existe");
        if find(checks, id).ok || tc.installed(id).is_some() {
            continue;
        }
        // Go e Rust só fazem falta fora de container: no --yes ficam para o painel
        let wanted = if opts.yes { default } else { ask(&format!("Instalar {} {}?", tool.name, tool.pinned), default, opts) };
        if wanted {
            report.step(&format!("{} {}", tool.name, tool.pinned), "tente de novo em Configurações › Ferramentas, no painel", || {
                rt.block_on(tc.install(tool, tool.pinned))
            });
        }
    }
}

/// Endereço do painel e, enquanto não há administrador, o link com o código do primeiro acesso.
/// Devolve o link quando falta o primeiro acesso.
pub async fn print_link(cfg: &Config) -> Option<String> {
    let base = cfg.local_url();
    let http = reqwest::Client::builder().no_proxy().build().unwrap_or_default();
    let mut state = None;
    for _ in 0..30 {
        if let Ok(r) = http.get(format!("{base}/api/auth/state")).send().await {
            state = r.json::<serde_json::Value>().await.ok();
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    let Some(state) = state else {
        println!("O RustBerth não respondeu em {base}. Veja `rustberth doctor`.");
        return None;
    };
    let port = cfg.listen.rsplit(':').next().unwrap_or("29100");
    let first = state["setup_required"] == true;
    let link = if first { crate::auth::setup_link(cfg) } else { base };
    println!("\n  {}\n\n    {link}\n", if first { "Abra no navegador para criar o administrador e configurar o servidor:" } else { "Painel:" });
    if first {
        println!("  Código do primeiro acesso: {}", crate::auth::setup_code(&cfg.auth.admin_token));
    }
    if cfg.listen.starts_with("127.") && !cfg!(windows) {
        println!("  De outro computador, abra antes um túnel SSH e use o mesmo link:\n    ssh -L {port}:127.0.0.1:{port} usuario@este-servidor");
    }
    println!();
    first.then_some(link)
}

/// Pede a senha duas vezes, sem mostrar.
pub fn ask_password() -> Result<String> {
    let a = rpassword::prompt_password("Senha (10 caracteres ou mais): ")?;
    let b = rpassword::prompt_password("Repita a senha: ")?;
    if a != b {
        bail!("as senhas não são iguais");
    }
    Ok(a)
}

/// Cria um usuário ou redefine a senha, pela API do serviço em execução.
pub async fn save_user(cfg: &Config, username: &str, password: &str) -> Result<()> {
    let r = reqwest::Client::builder()
        .no_proxy()
        .build()?
        .post(format!("{}/api/auth/users", cfg.local_url()))
        .bearer_auth(&cfg.auth.admin_token)
        .json(&serde_json::json!({ "username": username, "password": password }))
        .send()
        .await
        .context("o RustBerth não está rodando?")?;
    if !r.status().is_success() {
        let v: serde_json::Value = r.json().await.unwrap_or_default();
        bail!("{}", v["error"].as_str().unwrap_or("não consegui salvar o usuário"));
    }
    Ok(())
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

    let mut report = Report::default();
    #[cfg(unix)]
    linux::setup(&opts, &checks, &mut report)?;
    #[cfg(windows)]
    windows::setup(&opts, &checks, &mut report)?;
    println!("\nVerificação (programas recém-instalados podem só aparecer num terminal novo):");
    let cfg = Config::load(&opts.config_path).ok();
    print_doctor(&doctor(cfg.as_ref()));
    report.print();
    if let Some(cfg) = &cfg {
        let link = tokio::runtime::Handle::current().block_on(print_link(cfg));
        #[cfg(windows)]
        if let Some(link) = link.filter(|_| !opts.yes) {
            let _ = Command::new("rundll32").args(["url.dll,FileProtocolHandler", &link]).spawn();
        }
        #[cfg(not(windows))]
        let _ = link;
    }
    if !report.failed.is_empty() {
        bail!("o setup terminou com pendências (veja acima)");
    }
    Ok(())
}

fn tunnel(token: &str, report: &mut Report) {
    report.step("Túnel da Cloudflare", "confira o token no painel Zero Trust e rode o setup de novo", || {
        // sem o `run`: ele mostraria o token na tela
        let st = Command::new("cloudflared").args(["service", "install", token]).status().context("executando cloudflared")?;
        if !st.success() {
            bail!("cloudflared service install terminou com {st}");
        }
        Ok(())
    });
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

    fn apt(packages: &[&str]) -> Result<()> {
        let mut args = vec!["install", "-y"];
        args.extend(packages);
        run("apt-get", &args)
    }

    pub fn setup(opts: &SetupOpts, checks: &[Check], report: &mut Report) -> Result<()> {
        if probe("apt-get", &["--version"]).is_none() {
            bail!("este setup automático cobre Debian e Ubuntu (apt). Instale à mão: git, python3-venv, docker e cloudflared");
        }
        std::env::set_var("DEBIAN_FRONTEND", "noninteractive");
        let has_docker = probe("docker", &["--version"]).is_some() || probe("podman", &["--version"]).is_some();
        let needs_apt = !find(checks, "git").ok || !find(checks, "python").ok || !has_docker || !find(checks, "cloudflared").ok;
        if needs_apt {
            report.step("Atualizar a lista de pacotes", "confira a internet e rode `sudo apt-get update`", || run("apt-get", &["update"]));
        }

        if !find(checks, "git").ok || !find(checks, "python").ok {
            report.step("Git e Python", "`sudo apt install git python3 python3-venv`", || {
                apt(&["git", "python3", "python3-venv", "ca-certificates", "curl"])
            });
        }

        // Um engine que já existe não é trocado, mesmo que não tenha respondido.
        if !has_docker && ask("Instalar o Docker Engine? Necessário para projetos em container.", true, opts) {
            report.step("Docker Engine", "`sudo apt install docker.io` ou siga https://docs.docker.com/engine/install", || apt(&["docker.io"]));
        }
        if probe("docker", &["--version"]).is_some() {
            if probe("systemctl", &["is-active", "docker"]).is_none() {
                report.step("Ligar o Docker", "`sudo systemctl enable --now docker`", || run("systemctl", &["enable", "--now", "docker"]));
            }
            if probe("docker", &["compose", "version"]).is_none() {
                // o nome do pacote muda entre Ubuntu, repositório da Docker e Debian
                report.step("Docker Compose", "`sudo apt install docker-compose-v2` (ou docker-compose-plugin)", || {
                    apt(&["docker-compose-v2"]).or_else(|_| apt(&["docker-compose-plugin"])).or_else(|_| apt(&["docker-compose"]))
                });
            }
        }
        // o serviço roda como `rustberth`: precisa do grupo docker
        if probe("getent", &["group", "docker"]).is_some() && probe("id", &["rustberth"]).is_some() {
            report.step("Acesso do serviço ao Docker", "`sudo usermod -aG docker rustberth`", || {
                run("usermod", &["-aG", "docker", "rustberth"])
            });
        }

        report.step("Configuração", "confira a permissão da pasta /etc/rustberth", || {
            ensure_config(&opts.config_path, &config::system_data_dir())
        });
        install_toolchains(opts, checks, report);
        // instalado como root; quem usa e atualiza é o serviço
        if let Ok(cfg) = Config::load(&opts.config_path) {
            let dir = cfg.toolchains_dir();
            if dir.exists() && probe("id", &["rustberth"]).is_some() {
                report.step("Permissões das ferramentas", "`sudo chown -R rustberth: <dados>/toolchains`", || {
                    run("chown", &["-R", "rustberth:rustberth", &dir.display().to_string()])
                });
            }
        }

        if !find(checks, "cloudflared").ok && ask("Instalar o cloudflared (Cloudflare Tunnel)?", true, opts) {
            report.step("cloudflared", "baixe o .deb em https://github.com/cloudflare/cloudflared/releases", || {
                let url = format!("https://github.com/cloudflare/cloudflared/releases/latest/download/cloudflared-linux-{}.deb", arch());
                // pasta criada na hora: um nome fixo em /tmp poderia ser trocado por outro usuário
                let dir = std::env::temp_dir().join(format!("rustberth-{}", uuid::Uuid::new_v4()));
                std::fs::create_dir(&dir)?;
                let file = dir.join("cloudflared.deb").display().to_string();
                let r = run("curl", &["-fsSL", "-o", &file, &url]).and_then(|_| apt(&[&file]));
                let _ = std::fs::remove_dir_all(&dir);
                r
            });
        }
        if probe("systemctl", &["is-enabled", "cloudflared"]).is_some() {
            if opts.tunnel_token.is_some() {
                println!("\n  o túnel já está instalado: para trocar o token, rode `sudo cloudflared service uninstall` e o setup de novo");
            }
        } else {
            let token = opts.tunnel_token.clone().or_else(|| {
                ask_text("Token do túnel da Cloudflare (Zero Trust › Networks › Tunnels), Enter para pular:", opts)
            });
            if let Some(t) = token {
                tunnel(&t, report);
            }
        }

        if probe("systemctl", &["cat", "rustberth"]).is_some() {
            report.step("Serviço do RustBerth", "`journalctl -u rustberth -n 50` mostra o motivo", || {
                run("systemctl", &["enable", "rustberth"])?;
                run("systemctl", &["restart", "rustberth"])
            });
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

    pub fn setup(opts: &SetupOpts, checks: &[Check], report: &mut Report) -> Result<()> {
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
        println!("Instalando para o usuário {user}. Ele será o dono dos processos, do WSL e do serviço.");
        println!("(Para RPA, faça login com o usuário dedicado — ex.: rpa — antes de rodar o setup.)\n");

        let store = "instale o 'App Installer' pela Microsoft Store e rode o setup de novo";
        report.step("winget", store, ensure_winget);
        for (check, id, name) in
            [("git", "Git.Git", "Git"), ("python", "Python.Python.3.13", "Python 3.13"), ("cloudflared", "Cloudflare.cloudflared", "cloudflared")]
        {
            if !find(checks, check).ok && (check == "git" || ask(&format!("Instalar {name}?"), true, opts)) {
                report.step(name, &format!("instale à mão: `winget install --id {id} -e`"), || winget_install(id));
            }
        }

        if !find(checks, "containers").ok
            && ask("Preparar containers (WSL2 + Ubuntu + Docker Engine)? Exige Windows Server 2022+.", true, opts)
        {
            if !wsl_has_distro("Ubuntu") {
                if report.step("WSL2 com Ubuntu", "ligue a virtualização na BIOS ou na VM e rode `wsl --install -d Ubuntu`", || {
                    run("wsl", &["--install", "-d", "Ubuntu", "--no-launch"])
                }) {
                    println!("\n  ⚠ Reinicie o Windows e rode `rustberth setup` de novo para terminar o Docker.");
                }
            } else {
                report.step("Docker Engine no WSL", "abra o Ubuntu e rode `sudo apt install docker.io docker-compose-v2`", || {
                    run(
                        "wsl",
                        &[
                            "-d", "Ubuntu", "-u", "root", "--", "sh", "-c",
                            "apt-get update && apt-get install -y docker.io docker-compose-v2 && (systemctl enable --now docker || service docker start)",
                        ],
                    )
                });
            }
        }

        report.step("Configuração", "confira a permissão da pasta %ProgramData%\\RustBerth", || {
            ensure_config(&opts.config_path, &config::system_data_dir())
        });
        install_toolchains(opts, checks, report);

        if probe("powershell.exe", &["-NoProfile", "-Command", "(Get-Service cloudflared -ErrorAction Stop).Name"]).is_none() {
            let token = opts.tunnel_token.clone().or_else(|| {
                ask_text("Token do túnel da Cloudflare (Zero Trust › Networks › Tunnels), Enter para pular:", opts)
            });
            if let Some(t) = token {
                tunnel(&t, report);
            }
        }

        if ask("Registrar o RustBerth para iniciar com o Windows (serviço + agente desktop)?", true, opts) {
            report.step("Serviço do Windows", "rode scripts\\windows\\install.ps1 como administrador e veja a mensagem", || {
                let ps1 = std::env::temp_dir().join(format!("rustberth-install-{}.ps1", uuid::Uuid::new_v4()));
                // BOM: o Windows PowerShell 5.1 só lê UTF-8 (acentos) com BOM
                std::fs::write(&ps1, format!("\u{FEFF}{}", INSTALL_PS1.trim_start_matches('\u{feff}')))?;
                let exe = std::env::current_exe()?;
                let r = run(
                    "powershell.exe",
                    &[
                        "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", &ps1.display().to_string(),
                        "-User", &user,
                        "-Exe", &exe.display().to_string(),
                        "-Config", &opts.config_path.display().to_string(),
                    ],
                );
                let _ = std::fs::remove_file(&ps1);
                r
            });
        }
        Ok(())
    }
}
