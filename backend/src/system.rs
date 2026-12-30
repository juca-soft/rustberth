//! `rustberth doctor` (diagnóstico) e a face de terminal do `rustberth setup` (o motor está em
//! `installer`).

use crate::{
    config::{self, Config},
    installer,
};
use anyhow::{bail, Context, Result};
use serde::Serialize;
use std::{
    io::{BufRead, Write},
    path::Path,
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
pub fn probe(program: &str, args: &[&str]) -> Option<String> {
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

    if let Some(free) = free_space(&cfg.map_or_else(config::system_data_dir, |c| c.data_dir.clone())) {
        let detail = format!("{:.1} GB livres", free as f64 / 1e9);
        checks.push(Check::new("disco", free >= 2_000_000_000, detail, "builds e versões guardadas", "apague projetos parados ou aumente o disco. `docker system prune` libera imagens antigas"));
    }
    checks.extend(permission_check(cfg));

    checks
}

/// A porta está livre ou é o próprio RustBerth?
pub fn port_check(name: &'static str, addr: &str, key: &str, needed_for: &'static str, panel: bool) -> Check {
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
    let s = crate::svc::state();
    let fix = "rode `rustberth service start` como administrador; se ele parar de novo, `rustberth logs --server` mostra o motivo";
    s.installed.then(|| Check::new("serviço", s.active, if s.active { "ativo" } else { "parado" }.into(), "iniciar com o sistema", fix).required())
}

/// O rustberth.toml guarda o token de administrador: outros usuários não podem lê-lo.
fn permission_check(cfg: Option<&Config>) -> Option<Check> {
    cfg?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let path = config::system_config_path();
        let open = std::fs::metadata(&path).ok()?.permissions().mode() & 0o007 != 0;
        let detail = if open { format!("qualquer usuário lê {}", path.display()) } else { "configuração fechada para outros usuários".into() };
        Some(Check::new("permissões", !open, detail, "proteger o token de administrador", "rode `sudo rustberth setup --only permissoes`"))
    }
    #[cfg(windows)]
    None
}

/// Espaço livre no disco que guarda `path`, que pode ainda não existir.
pub fn free_space(path: &Path) -> Option<u64> {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let disk = disks.iter().flat_map(|d| d.iter()).filter(|d| path.starts_with(d.mount_point())).max_by_key(|d| d.mount_point().as_os_str().len())?;
    Some(disk.available_space())
}

/// GET simples na própria máquina, sem depender do tokio.
fn local_get(url: &str, path: &str) -> Option<serde_json::Value> {
    use std::io::Read;
    let addr = url.strip_prefix("http://")?;
    let addr = std::net::ToSocketAddrs::to_socket_addrs(addr).ok()?.next()?;
    let mut s = std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_secs(2)).ok()?;
    s.set_read_timeout(Some(std::time::Duration::from_secs(3))).ok()?;
    s.write_all(format!("GET {path} HTTP/1.0\r\nHost: {addr}\r\n\r\n").as_bytes()).ok()?;
    let mut buf = String::new();
    let _ = s.read_to_string(&mut buf);
    serde_json::from_str(buf.split_once("\r\n\r\n")?.1).ok()
}

/// Versão do RustBerth que responde em `url`.
pub fn panel_version(url: &str) -> Option<String> {
    Some(local_get(url, "/api/health")?["version"].as_str()?.to_string())
}

/// Falta criar o administrador? `None`: o painel não respondeu.
pub fn first_access(url: &str) -> Option<bool> {
    local_get(url, "/api/auth/state")?["setup_required"].as_bool()
}

/// HTTPS dos endereços publicados: responde e o certificado é válido?
pub async fn certificate_checks(hosts: Vec<String>) -> Vec<Check> {
    let Ok(http) = reqwest::Client::builder().timeout(std::time::Duration::from_secs(8)).redirect(reqwest::redirect::Policy::none()).build() else {
        return vec![];
    };
    let jobs = hosts.into_iter().take(20).map(|h| {
        let http = http.clone();
        async move {
            let r = http.head(format!("https://{h}")).send().await;
            let (ok, detail) = match r {
                Ok(_) => (true, format!("{h} — certificado válido")),
                Err(e) => {
                    let text = format!("{:#}", anyhow::Error::from(e));
                    let why = if text.contains("certificate") { "certificado inválido" } else { "não respondeu por HTTPS" };
                    (false, format!("{h} — {why}"))
                }
            };
            Check::new("certificado", ok, detail, "acesso por HTTPS", "confira o DNS e a rota do túnel na Cloudflare e, no painel, tente publicar o domínio de novo")
        }
    });
    futures::future::join_all(jobs).await
}

/// O proxy dos domínios está atendendo?
pub fn proxy_running(addr: &str) -> bool {
    let c = port_check("proxy", addr, "proxy_listen", "", false);
    c.ok && c.detail.ends_with("rodando")
}

pub fn doctor_text(checks: &[Check]) -> String {
    let mut o = String::from("\n");
    for c in checks {
        let mark = if c.ok { "✓" } else if c.required { "✗" } else { "–" };
        o += &format!("  {mark} {:<12} {:<55} ({})\n", c.name, c.detail, c.needed_for);
        if let Some(fix) = &c.fix {
            o += &format!("      ↳ {fix}\n");
        }
    }
    o
}

// ---------------------------------------------------------------- setup no terminal

fn ask(question: &str, default_yes: bool) -> bool {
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

fn ask_text(question: &str) -> Option<String> {
    print!("{question} ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line).ok()?;
    let t = line.trim().to_string();
    (!t.is_empty()).then_some(t)
}

/// Espera o painel subir e diz se falta criar o administrador.
pub fn wait_first_access(url: &str) -> Option<bool> {
    for _ in 0..30 {
        if let Some(first) = first_access(url) {
            return Some(first);
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    None
}

/// Endereço do painel e, enquanto não há administrador, o link com o código do primeiro acesso.
pub fn link_text(cfg: &Config) -> String {
    let base = cfg.local_url();
    let Some(first) = first_access(&base) else {
        return format!("O RustBerth não respondeu em {base}. Veja `rustberth status`.");
    };
    let port = cfg.listen.rsplit(':').next().unwrap_or("29100");
    let link = if first { crate::auth::setup_link(cfg) } else { base };
    let mut o = format!("\n  {}\n\n    {link}\n", if first { "Abra no navegador para criar o administrador e configurar o servidor:" } else { "Painel:" });
    if first {
        o += &format!("\n  Código do primeiro acesso: {}", crate::auth::setup_code(&cfg.auth.admin_token));
    }
    if cfg.listen.starts_with("127.") && !cfg!(windows) {
        o += &format!("\n  De outro computador, abra antes um túnel SSH e use o mesmo link:\n    ssh -L {port}:127.0.0.1:{port} usuario@este-servidor");
    }
    o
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

/// Mostra o andamento no terminal.
struct Terminal;

impl installer::Sink for Terminal {
    fn emit(&self, event: &installer::Event) {
        use installer::{Event, State};
        match event {
            Event::Log { line } => println!("{line}"),
            Event::Item(i) if i.state == State::Ok => {}
            Event::Item(i) => println!("  – {}: {}", i.name, i.detail),
            _ => {}
        }
    }
}

pub fn plan_text(plan: &installer::Plan) -> String {
    use installer::State;
    let mut o = format!("\n{}\n\n", plan.os);
    for i in &plan.items {
        let mark = match i.state {
            State::Ok => "✓",
            State::Reboot => "⟳",
            _ if i.required => "✗",
            _ => "–",
        };
        let found = i.installed.as_deref().unwrap_or(&i.detail);
        o += &format!("  {mark} {:<30} {found}\n", i.name);
        if i.installed.is_some() && i.todo() {
            o += &format!("      {} (esperado: {})\n", i.detail, i.expected);
        }
    }
    o
}

/// `rustberth setup`: pergunta o que instalar e segue o motor. Roda fora das threads do tokio.
pub fn setup(config_path: &Path, mut options: installer::Options, yes: bool) -> Result<installer::Summary> {
    println!("RustBerth setup — verificando o sistema…");
    let plan = installer::Engine::new(config_path, installer::Options::default(), &Terminal).check();
    println!("{}", plan_text(&plan));
    if !yes {
        for i in plan.items.iter().filter(|i| i.todo() && (options.only.is_empty() || options.only.iter().any(|o| o == i.id))) {
            if i.needs == Some("tunnel_token") {
                if options.tunnel_token.is_none() {
                    options.tunnel_token = ask_text("Token do túnel da Cloudflare (Zero Trust › Networks › Tunnels), Enter para pular:");
                }
            } else if !i.required && !ask(&format!("Instalar {}? ({})", i.name, i.expected), true) {
                options.skip.push(i.id.into());
            }
        }
        if options.password.is_none() && plan.items.iter().any(|i| i.needs == Some("password") && i.todo()) {
            println!("O serviço roda com o seu usuário do Windows, mesmo sem ninguém logado.");
            options.password = rpassword::prompt_password("Senha dele: ").ok().filter(|p| !p.is_empty());
        }
    }
    let done = installer::Engine::new(config_path, options, &Terminal).apply();
    println!();
    if done.failed.is_empty() {
        println!("✓ Todos os passos terminaram sem erro.");
    } else {
        println!("✗ {} item(ns) com pendência:", done.failed.len());
        for f in &done.failed {
            println!("  • {}\n      motivo: {}\n      como corrigir: {}\n      tentar só este: rustberth setup --only {}", f.name, f.error, f.fix, f.id);
        }
    }
    if done.reboot {
        println!("⟳ Reinicie o Windows. O setup continua sozinho no próximo logon.");
    }
    println!("  Log: {}", done.log);
    Ok(done)
}

pub fn ensure_config(path: &Path, data_dir: &Path) -> Result<()> {
    if path.exists() {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::create_dir_all(data_dir)?;
    std::fs::write(path, config::template(data_dir))?;
    crate::crypto::SecretBox::load_or_create(&data_dir.join("master.key"))?;
    Ok(())
}


/// Abre o setup do terminal como administrador, numa janela nova.
#[cfg(windows)]
pub fn elevate_setup(config_path: &Path) -> Result<()> {
    println!("Pedindo permissão de administrador…");
    let q = |p: &Path| p.display().to_string().replace('\'', "''");
    let script = format!(
        "Start-Process -FilePath '{}' -ArgumentList 'setup','--config','\"{}\"' -Verb RunAs",
        q(&std::env::current_exe()?),
        q(config_path)
    );
    let st = Command::new("powershell.exe").args(["-NoProfile", "-Command", &script]).status()?;
    if !st.success() {
        bail!("a permissão de administrador foi negada");
    }
    Ok(())
}
