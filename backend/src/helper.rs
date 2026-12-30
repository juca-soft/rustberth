//! Ajudante com permissão de administrador: atualiza e remove o RustBerth.
//!
//! O serviço roda sem privilégios e só grava um pedido. No Linux, a unit `rustberth-helper.path`
//! vê o pedido e inicia `rustberth helper` como root. No Windows, o serviço inicia uma cópia do
//! executável, que sobrevive à troca do original.
//!
//! O pedido vem de uma conta sem privilégios, então não é confiável: ele escolhe só entre
//! "atualizar para a última versão oficial" e "remover, mantendo isto". Versão, endereço e
//! caminhos vêm da release e do rustberth.toml, que só o administrador escreve.

use crate::{
    config::{self, Config},
    updates::{self, UpdateConfig},
};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Keep {
    /// Código, versões e volumes dos projetos.
    pub projects: bool,
    /// rustberth.toml, banco (usuários, variáveis, domínios) e chave.
    pub config: bool,
    pub logs: bool,
    /// Node.js, pnpm, Go e Rust instalados pelo RustBerth.
    pub tools: bool,
}

impl Default for Keep {
    fn default() -> Self {
        Self { projects: true, config: true, logs: true, tools: true }
    }
}

impl Keep {
    pub const NOTHING: Self = Self { projects: false, config: false, logs: false, tools: false };

    /// `projetos,config,logs,ferramentas`, `tudo` ou `nada`.
    pub fn parse(list: &str) -> Result<Self> {
        let mut k = Self::NOTHING;
        for item in list.split(',').map(str::trim).filter(|i| !i.is_empty()) {
            match item {
                "projetos" => k.projects = true,
                "config" => k.config = true,
                "logs" => k.logs = true,
                "ferramentas" => k.tools = true,
                "tudo" => k = Self::default(),
                "nada" => {}
                other => bail!("não conheço \"{other}\". Use projetos, config, logs, ferramentas, tudo ou nada"),
            }
        }
        Ok(k)
    }

    #[cfg(unix)]
    fn list(self) -> String {
        let all = [(self.projects, "projetos"), (self.config, "config"), (self.logs, "logs"), (self.tools, "ferramentas")];
        let on: Vec<&str> = all.iter().filter(|(k, _)| *k).map(|(_, n)| *n).collect();
        if on.is_empty() { "nada".into() } else { on.join(",") }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    Update,
    Uninstall { keep: Keep },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct State {
    /// `update` ou `uninstall`.
    pub op: String,
    /// `downloading`, `installing`, `checking`, `done`, `rolled_back` ou `failed`.
    pub step: String,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    pub at: String,
}

impl State {
    pub fn failed(&self) -> bool {
        matches!(self.step.as_str(), "failed" | "rolled_back")
    }
    /// Parada há mais de 15 min não conta: a máquina pode ter reiniciado no meio.
    pub fn running(&self) -> bool {
        let fresh = chrono::DateTime::parse_from_rfc3339(&self.at)
            .is_ok_and(|t| chrono::Utc::now().signed_duration_since(t).num_minutes() < 15);
        !self.failed() && self.step != "done" && fresh
    }
}

/// Pasta que faz o papel de `/` nos testes. Não existe no build de release.
fn test_root() -> Option<PathBuf> {
    if cfg!(debug_assertions) {
        std::env::var_os("RUSTBERTH_TEST_ROOT").map(PathBuf::from)
    } else {
        None
    }
}

fn root() -> PathBuf {
    test_root().unwrap_or_else(|| "/".into())
}

fn exe_path() -> PathBuf {
    if cfg!(windows) {
        let base = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
        PathBuf::from(base).join("RustBerth").join("rustberth.exe")
    } else {
        root().join("usr/bin/rustberth")
    }
}

/// Pasta do ajudante, onde só o administrador escreve.
fn state_dir() -> PathBuf {
    if cfg!(windows) {
        config::system_config_path().with_file_name("helper")
    } else {
        root().join("var/lib/rustberth-helper")
    }
}

/// Pedidos do serviço (Linux). O systemd cria a pasta e informa o caminho.
fn request_dir() -> PathBuf {
    root().join("run/rustberth")
}

pub fn state() -> Option<State> {
    serde_json::from_slice(&std::fs::read(state_dir().join("state.json")).ok()?).ok()
}

/// Este RustBerth foi instalado pelo pacote? `Err` explica o que fazer.
pub fn available() -> std::result::Result<(), String> {
    let manual = "este RustBerth não foi instalado pelo pacote, então a troca é manual";
    let ours = std::env::current_exe().and_then(std::fs::canonicalize).ok();
    let installed = std::fs::canonicalize(exe_path()).ok();
    if installed.is_none() || (ours != installed && test_root().is_none()) {
        return Err(manual.into());
    }
    if cfg!(windows) || (request_dir().is_dir() && root().join("usr/lib/systemd/system/rustberth-helper.path").exists()) {
        Ok(())
    } else {
        Err("o ajudante de atualização não está ativo. No servidor, rode `sudo rustberth update`".into())
    }
}

/// Atualizar e remover passam pelo gerenciador de pacotes: sem o pacote, nem começa.
fn check_packaged() -> Result<()> {
    #[cfg(unix)]
    if !quiet(Command::new("dpkg-query").args(["-W", "-f", "${db:Status-Status}", "rustberth"])).is_ok_and(|s| s == "installed") {
        bail!("este RustBerth não foi instalado pelo pacote .deb. Pare o serviço e troque ou apague os arquivos à mão");
    }
    Ok(())
}

/// Lado do serviço: deixa o pedido para o ajudante.
pub fn request(req: &Request) -> Result<()> {
    let body = serde_json::to_vec(req)?;
    #[cfg(not(windows))]
    {
        let dir = request_dir();
        // troca de uma vez: o ajudante nunca lê um pedido pela metade
        let tmp = dir.join(".request.tmp");
        std::fs::write(&tmp, body).context("gravando o pedido")?;
        std::fs::rename(&tmp, dir.join("request.json")).context("gravando o pedido")?;
        Ok(())
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let dir = state_dir();
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("request.json"), body)?;
        // nome diferente: o instalador encerra todo rustberth.exe
        let copy = dir.join("rustberth-helper.exe");
        std::fs::copy(std::env::current_exe()?, &copy)?;
        const DETACHED: u32 = 0x0000_0008 | 0x0000_0200 | 0x0800_0000;
        Command::new(copy)
            .args(["--config".as_ref(), config::system_config_path().as_os_str(), "helper".as_ref()])
            .creation_flags(DETACHED)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context("iniciando o ajudante")?;
        Ok(())
    }
}

/// Começa a atualização ou a remoção num processo próprio, que sobrevive a quem pediu. O
/// andamento sai em [`state`]. Quem chama já é administrador.
pub fn detach(config_path: &Path, req: &Request) -> Result<()> {
    #[cfg(windows)]
    {
        let _ = config_path;
        request(req)
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        check_packaged()?;
        let mut c = Command::new(std::env::current_exe()?);
        c.arg("--config").arg(config_path).arg("--yes");
        match req {
            Request::Update => c.arg("update"),
            Request::Uninstall { keep } => c.args(["uninstall", "--keep", &keep.list()]),
        };
        c.process_group(0).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().context("iniciando em segundo plano")?;
        Ok(())
    }
}

/// Resultado de um comando elevado, para o aplicativo que o pediu (Windows). `id` só confirma que
/// a resposta é deste pedido.
pub fn save_result(id: &str, r: &Result<crate::manage::Reply>) -> Result<()> {
    let dir = state_dir();
    std::fs::create_dir_all(&dir)?;
    let v = match r {
        Ok(r) => serde_json::json!({ "id": id, "code": r.code, "data": r.data }),
        Err(e) => serde_json::json!({ "id": id, "error": format!("{e:#}") }),
    };
    Ok(std::fs::write(dir.join("result.json"), v.to_string())?)
}

// ---------------------------------------------------------------- lado com privilégios

pub fn admin_hint() -> &'static str {
    if cfg!(windows) { "Abra o terminal como administrador" } else { "Rode com sudo" }
}

pub fn need_admin(cmd: &str) -> Result<()> {
    if !is_admin() {
        bail!("{cmd} exige permissão de administrador. {}", admin_hint());
    }
    Ok(())
}

/// O próprio RustBerth com a conta dona dos dados. Quem já não é root usa a conta que tem.
pub fn service_command(config_path: &Path, args: &[&str]) -> Result<Command> {
    let exe = std::env::current_exe()?;
    #[cfg(unix)]
    let mut c = {
        // SAFETY: geteuid não tem pré-condição.
        let root = unsafe { libc::geteuid() } == 0;
        if root && quiet(Command::new("id").args(["-u", "rustberth"])).is_ok() {
            let mut c = Command::new("runuser");
            c.args(["-u", "rustberth", "--"]).arg(exe);
            c
        } else {
            Command::new(exe)
        }
    };
    #[cfg(windows)]
    let mut c = {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new(exe);
        c.creation_flags(0x0800_0000);
        c
    };
    c.arg("--config").arg(config_path).args(args);
    Ok(c)
}

pub fn is_admin() -> bool {
    #[cfg(unix)]
    {
        // SAFETY: geteuid não tem pré-condição.
        test_root().is_some() || unsafe { libc::geteuid() } == 0
    }
    #[cfg(windows)]
    {
        quiet(Command::new("net").arg("session")).is_ok()
    }
}

fn quiet(c: &mut Command) -> Result<String> {
    let name = c.get_program().to_string_lossy().to_string();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let out = c.stdin(Stdio::null()).output().with_context(|| format!("executando {name}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let tail: Vec<&str> = err.trim().lines().rev().take(4).collect();
        bail!("{name} terminou com {}: {}", out.status, tail.into_iter().rev().collect::<Vec<_>>().join(" / "));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Grava o andamento, que o painel lê, e mostra no terminal.
struct Progress {
    op: &'static str,
    version: Option<String>,
}

impl Progress {
    fn step(&self, step: &str, text: &str, error: Option<&str>) {
        println!("▸ {text}");
        let s = State {
            op: self.op.into(),
            step: step.into(),
            version: self.version.clone(),
            error: error.map(str::to_owned),
            at: chrono::Utc::now().to_rfc3339(),
        };
        let dir = state_dir();
        let _ = std::fs::create_dir_all(&dir);
        let tmp = dir.join(".state.tmp");
        if std::fs::write(&tmp, serde_json::to_vec(&s).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(&tmp, dir.join("state.json"));
        }
    }
}

/// Lê o pedido sem seguir link: a pasta é da conta do serviço.
fn read_request() -> Result<Request> {
    use std::io::Read;
    let path = if cfg!(windows) { state_dir() } else { request_dir() }.join("request.json");
    let mut o = std::fs::OpenOptions::new();
    o.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let mut buf = Vec::new();
    let read = o.open(&path).and_then(|f| f.take(4096).read_to_end(&mut buf));
    // cada pedido vale uma vez, mesmo o que não deu para ler
    let _ = std::fs::remove_file(&path);
    read.with_context(|| format!("lendo {}", path.display()))?;
    serde_json::from_slice(&buf).context("pedido inválido")
}

/// `rustberth helper`: atende o pedido do serviço.
pub async fn run(config_path: &Path) -> Result<()> {
    match read_request()? {
        Request::Update => update(config_path).await,
        Request::Uninstall { keep } => uninstall(config_path, keep).await,
    }
}

// ---------------------------------------------------------------- atualização

pub async fn update(config_path: &Path) -> Result<()> {
    let cfg = Config::load(config_path)?;
    let mut p = Progress { op: "update", version: None };
    p.step("downloading", "Procurando a última versão", None);
    let result = do_update(config_path, &cfg, &mut p).await;
    if let Err(e) = &result {
        p.step("failed", "A atualização não terminou", Some(&format!("{e:#}")));
    }
    result
}

async fn do_update(config_path: &Path, cfg: &Config, p: &mut Progress) -> Result<()> {
    check_packaged()?;
    let http = reqwest::Client::builder().user_agent("rustberth").build()?;
    let release = updates::latest(&http, &cfg.update).await?.context("ainda não há nenhuma versão publicada")?;
    if !updates::is_newer(&release.version, updates::CURRENT) {
        println!("✓ {} já é a última versão", updates::CURRENT);
        p.step("done", "Nada a fazer", None);
        return Ok(());
    }
    p.version = Some(release.version.clone());
    let asset = release.asset.context("a release não tem instalador para este sistema")?;
    p.step("downloading", &format!("Baixando {} ({} MB)", asset.name, asset.size / 1_000_000), None);
    let dir = state_dir();
    std::fs::create_dir_all(&dir)?;
    let package = dir.join(&asset.name);
    download(&http, &cfg.update, &asset, &package).await?;

    let r = install(config_path, cfg, p, &package, &release.version).await;
    let _ = std::fs::remove_file(&package);
    r
}

async fn download(http: &reqwest::Client, cfg: &UpdateConfig, asset: &updates::Asset, to: &Path) -> Result<()> {
    use futures::StreamExt;
    use std::io::Write;
    if !asset.url.starts_with("https://") && !cfg.api_url.starts_with("http://127.0.0.1") {
        bail!("o endereço do instalador não é https");
    }
    let r = http.get(&asset.url).timeout(Duration::from_secs(600)).send().await?.error_for_status()?;
    let mut file = std::fs::File::create(to)?;
    let mut hash = Sha256::new();
    let mut total = 0u64;
    let mut body = r.bytes_stream();
    while let Some(chunk) = body.next().await {
        let chunk = chunk.context("a conexão caiu durante o download")?;
        total += chunk.len() as u64;
        if total > asset.size {
            break;
        }
        hash.update(&chunk);
        file.write_all(&chunk)?;
    }
    file.sync_all()?;
    if total != asset.size || hex::encode(hash.finalize()) != asset.sha256 {
        let _ = std::fs::remove_file(to);
        bail!("o arquivo baixado não confere com a soma SHA-256 da release");
    }
    Ok(())
}

/// O aplicativo de janela acompanha a versão do servidor, inclusive na volta. Sem ele (instalação
/// anterior à 0.4.0) não há o que guardar, e uma falha aqui não impede o servidor de voltar.
fn keep_app(back: bool) {
    let app = exe_path().with_file_name(if cfg!(windows) { "rustberth-app.exe" } else { "rustberth-app" });
    let copy = state_dir().join("rustberth-app.previous");
    if !back {
        let _ = std::fs::remove_file(&copy);
        let _ = std::fs::copy(&app, &copy);
    } else if copy.exists() {
        // troca pelo nome: o app aberto continua com o arquivo antigo
        let tmp = app.with_extension("voltando");
        let old = app.with_extension("trocado");
        let _ = std::fs::remove_file(&old);
        if std::fs::copy(&copy, &tmp).is_ok() {
            let _ = std::fs::rename(&app, &old);
            let _ = std::fs::rename(&tmp, &app);
            let _ = std::fs::remove_file(&old);
        }
        let _ = std::fs::remove_file(&copy);
    }
}

/// Espera o painel responder com a versão nova.
pub async fn healthy(cfg: &Config, version: &str, limit: Duration) -> bool {
    let url = format!("{}/api/health", cfg.local_url());
    let Ok(http) = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(3)).build() else { return false };
    let start = std::time::Instant::now();
    while start.elapsed() < limit {
        if let Ok(r) = http.get(&url).send().await {
            if r.json::<serde_json::Value>().await.is_ok_and(|v| v["version"] == version) {
                return true;
            }
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    false
}

const HEALTH_LIMIT: Duration = Duration::from_secs(if cfg!(debug_assertions) { 6 } else { 90 });

#[cfg(unix)]
fn systemctl(args: &[&str]) -> Result<()> {
    quiet(Command::new("systemctl").args(args)).map(drop)
}

/// Roda o próprio RustBerth com a conta do serviço. Os dados são dela: mexer neles como root
/// deixaria um link plantado ali levar a leitura ou a escrita para fora da pasta.
#[cfg(unix)]
fn as_service(config_path: &Path, args: &[&str]) -> Result<String> {
    quiet(Command::new("runuser").args(["-u", "rustberth", "--"]).arg(exe_path()).arg("--config").arg(config_path).args(args))
}

#[cfg(unix)]
async fn install(config_path: &Path, cfg: &Config, p: &Progress, package: &Path, version: &str) -> Result<()> {
    p.step("installing", "Guardando uma cópia do banco e da versão atual", None);
    let backup = as_service(config_path, &["db-backup"]).context("copiando o banco")?;
    let previous = state_dir().join("rustberth.previous");
    std::fs::copy(exe_path(), &previous).context("guardando a versão atual")?;
    keep_app(false);

    p.step("installing", &format!("Instalando a versão {version}"), None);
    let installed = quiet(
        Command::new("apt-get")
            .env("DEBIAN_FRONTEND", "noninteractive")
            .args(["-o", "DPkg::Lock::Timeout=300", "install", "-y", "--reinstall"])
            .arg(package),
    );
    p.step("checking", "Esperando o painel responder", None);
    let error = match installed {
        Ok(_) if healthy(cfg, version, HEALTH_LIMIT).await => {
            let _ = std::fs::remove_file(&previous);
            let _ = std::fs::remove_file(state_dir().join("rustberth-app.previous"));
            p.step("done", &format!("RustBerth atualizado para {version}"), None);
            return Ok(());
        }
        Ok(_) => format!("a versão {version} foi instalada, mas o painel não respondeu"),
        Err(e) => format!("{e:#}"),
    };

    p.step("installing", "Voltando para a versão anterior", None);
    keep_app(true);
    let back = (|| {
        systemctl(&["stop", "rustberth.service"])?;
        let tmp = exe_path().with_extension("voltando");
        std::fs::copy(&previous, &tmp)?;
        std::fs::rename(&tmp, exe_path())?;
        as_service(config_path, &["db-restore", &backup])?;
        systemctl(&["start", "rustberth.service"])
    })();
    match back {
        Ok(()) if healthy(cfg, updates::CURRENT, HEALTH_LIMIT).await => {
            p.step("rolled_back", "A versão anterior voltou ao ar", Some(&error));
            println!("  motivo: {error}");
            Ok(())
        }
        Ok(()) => bail!("{error}. Voltei para a versão {}, mas o painel ainda não respondeu", updates::CURRENT),
        Err(e) => bail!("{error}. Também não consegui voltar: {e:#}"),
    }
}

#[cfg(windows)]
async fn install(_config_path: &Path, cfg: &Config, p: &Progress, package: &Path, version: &str) -> Result<()> {
    use crate::svc::{control, Action};
    p.step("installing", "Guardando uma cópia do banco e da versão atual", None);
    let copy = backup(cfg).await.context("copiando o banco")?;
    let previous = state_dir().join("rustberth.previous.exe");
    std::fs::copy(exe_path(), &previous).context("guardando a versão atual")?;
    keep_app(false);

    p.step("installing", &format!("Instalando a versão {version}"), None);
    // o instalador para o serviço, troca o executável e sobe tudo de novo
    let installed = quiet(Command::new("msiexec").arg("/i").arg(package).args(["/qn", "/norestart"]));
    p.step("checking", "Esperando o painel responder", None);
    let error = match installed {
        Ok(_) if healthy(cfg, version, HEALTH_LIMIT).await => {
            let _ = std::fs::remove_file(&previous);
            let _ = std::fs::remove_file(state_dir().join("rustberth-app.previous"));
            p.step("done", &format!("RustBerth atualizado para {version}"), None);
            return Ok(());
        }
        Ok(_) => format!("a versão {version} foi instalada, mas o painel não respondeu"),
        // o Windows desfaz sozinho uma instalação que falhou
        Err(e) => format!("o instalador do Windows falhou, e a conta do serviço precisa ser administradora: {e:#}"),
    };

    p.step("installing", "Voltando para a versão anterior", None);
    keep_app(true);
    let back = (|| -> Result<()> {
        let _ = control(Action::Stop);
        // o agente também usa o executável
        let _ = quiet(Command::new("taskkill").args(["/F", "/T", "/IM", "rustberth.exe"]));
        patient(|| std::fs::copy(&previous, exe_path())).context("devolvendo o executável")?;
        restore(cfg, &copy)?;
        control(Action::Start)?;
        let _ = quiet(Command::new("schtasks").args(["/Run", "/TN", "RustBerth Agent"]));
        Ok(())
    })();
    match back {
        Ok(()) if healthy(cfg, updates::CURRENT, HEALTH_LIMIT).await => {
            p.step("rolled_back", "A versão anterior voltou ao ar", Some(&error));
            Ok(())
        }
        Ok(()) => bail!("{error}. Voltei para a versão {}, mas o painel ainda não respondeu", updates::CURRENT),
        Err(e) => bail!("{error}. Também não consegui voltar: {e:#}"),
    }
}

// ---------------------------------------------------------------- cópia do banco (conta do serviço)

const BACKUPS: usize = 3;

/// `rustberth db-backup`: cópia consistente do banco, mesmo com o serviço no ar.
pub async fn backup(cfg: &Config) -> Result<PathBuf> {
    use sqlx::Connection;
    let dir = cfg.data_dir.join("backups");
    std::fs::create_dir_all(&dir)?;
    let file = dir.join(format!("rustberth-{}-{}.db", updates::CURRENT, chrono::Utc::now().format("%Y%m%dT%H%M%S%3f")));
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(cfg.db_path());
    let mut db = sqlx::SqliteConnection::connect_with(&options).await?;
    sqlx::query("VACUUM INTO ?").bind(file.display().to_string()).execute(&mut db).await?;
    db.close().await?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600))?;
    }
    let mut old: Vec<PathBuf> = std::fs::read_dir(&dir)?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "db")).collect();
    old.sort_by_key(|p| p.metadata().and_then(|m| m.modified()).ok());
    for p in old.iter().take(old.len().saturating_sub(BACKUPS)) {
        let _ = std::fs::remove_file(p);
    }
    Ok(file)
}

/// `rustberth db-restore`: volta o banco para uma cópia. Só com o serviço parado.
pub fn restore(cfg: &Config, file: &Path) -> Result<()> {
    let db = cfg.db_path();
    let tmp = db.with_extension("restaurando");
    std::fs::copy(file, &tmp).with_context(|| format!("lendo {}", file.display()))?;
    // o diário do banco antigo sobre o novo o corromperia: sem apagar, não troca
    for extra in ["-wal", "-shm"] {
        let old = PathBuf::from(format!("{}{extra}", db.display()));
        patient(|| gone(&old)).with_context(|| format!("apagando {}", old.display()))?;
    }
    patient(|| std::fs::rename(&tmp, &db)).with_context(|| format!("trocando {}", db.display()))?;
    Ok(())
}

/// No Windows, um arquivo aberto por outro processo (o serviço que está encerrando, o antivírus)
/// não pode ser trocado nem apagado. Costuma ser liberado logo: espera até 10 segundos.
pub fn patient<T>(mut f: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    let start = std::time::Instant::now();
    loop {
        match f() {
            // 5: acesso negado, 32: em uso por outro processo
            Err(e) if cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32)) && start.elapsed() < Duration::from_secs(10) => {
                std::thread::sleep(Duration::from_millis(100));
            }
            r => return r,
        }
    }
}

// ---------------------------------------------------------------- remoção

pub async fn uninstall(config_path: &Path, keep: Keep) -> Result<()> {
    let p = Progress { op: "uninstall", version: None };
    p.step("installing", "Removendo o RustBerth", None);
    let r = do_uninstall(config_path, keep).await;
    if let Err(e) = &r {
        p.step("failed", "A remoção não terminou", Some(&format!("{e:#}")));
    }
    r
}

async fn do_uninstall(config_path: &Path, keep: Keep) -> Result<()> {
    check_packaged()?;
    let cfg = Config::load(config_path)?;
    let mut warnings = vec![];
    let mut note = |what: &str, r: Result<()>| {
        if let Err(e) = r {
            println!("  ⚠ {what}: {e:#}");
            warnings.push(format!("{what}: {e:#}"));
        }
    };

    println!("▸ Parando o serviço");
    note("parar o serviço", stop_service());
    println!("▸ Encerrando os containers dos projetos");
    note("remover containers", remove_containers(&cfg, keep));
    println!("▸ Limpando os dados que você não quis manter");
    // com a conta do serviço, dona dos dados
    #[cfg(unix)]
    note("limpar os dados", as_service(config_path, &["cleanup", "--keep", &keep.list()]).map(|out| println!("{out}")));
    #[cfg(windows)]
    note("limpar os dados", cleanup(&cfg, keep).await);
    println!("▸ Removendo o pacote");
    remove_package(keep)?;
    if !keep.config {
        note("apagar a configuração", gone(config_path).map_err(Into::into));
        if let Some(dir) = config_path.parent() {
            let _ = std::fs::remove_dir(dir); // só se ficou vazia
        }
    }
    let _ = std::fs::remove_dir(&cfg.data_dir);
    remove_state_dir();

    println!();
    if keep == Keep::NOTHING {
        println!("✓ RustBerth removido, sem deixar nada.");
    } else {
        println!("✓ RustBerth removido. Ficaram no servidor:");
        for (on, what, at) in [
            (keep.projects, "projetos", cfg.data_dir.join("projects")),
            (keep.config, "configuração", config_path.to_path_buf()),
            (keep.config, "banco e chave", cfg.db_path()),
            (keep.logs, "logs", cfg.data_dir.join("projects/<projeto>/logs")),
            (keep.tools, "ferramentas", cfg.toolchains_dir()),
        ] {
            if on {
                println!("  • {what}: {}", at.display());
            }
        }
        if keep.config {
            println!("  Instalar o RustBerth de novo continua de onde parou.");
        }
    }
    if !warnings.is_empty() {
        println!("\nPrecisa de atenção:\n  • {}", warnings.join("\n  • "));
    }
    Ok(())
}

fn remove_state_dir() {
    let dir = state_dir();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // este executável está aberto: a pasta só sai depois que ele terminar
        let _ = Command::new("cmd")
            .raw_arg(format!("/c \"ping -n 6 127.0.0.1 >nul & rmdir /s /q \"{}\"\"", dir.display()))
            .creation_flags(0x0800_0000)
            .stdin(Stdio::null())
            .spawn();
    }
    #[cfg(unix)]
    let _ = std::fs::remove_dir_all(&dir);
}

fn stop_service() -> Result<()> {
    #[cfg(unix)]
    return systemctl(&["disable", "--now", "rustberth.service"]);
    #[cfg(windows)]
    {
        let _ = quiet(Command::new("schtasks").args(["/End", "/TN", "RustBerth Agent"]));
        crate::service::uninstall()
    }
}

fn engine(cfg: &Config) -> Command {
    let mut c = Command::new(&cfg.container.command[0]);
    c.args(&cfg.container.command[1..]);
    c
}

/// Os containers dependem do RustBerth para receber tráfego: saem sempre. Imagens e volumes são
/// dados do projeto.
fn remove_containers(cfg: &Config, keep: Keep) -> Result<()> {
    if quiet(engine(cfg).arg("--version")).is_err() {
        return Ok(()); // sem engine instalado, sem containers
    }
    let words = |s: String| -> Vec<String> {
        let mut v: Vec<String> = s.split_whitespace().map(str::to_owned).collect();
        v.sort();
        v.dedup();
        v
    };
    let ids = words(quiet(engine(cfg).args(["ps", "-a", "-q", "--filter", "label=rustberth.project"])).context("o Docker não respondeu")?);
    let mut stacks = vec![];
    if !ids.is_empty() {
        let label = "{{index .Config.Labels \"com.docker.compose.project\"}}";
        stacks = words(quiet(engine(cfg).args(["inspect", "-f", label]).args(&ids)).unwrap_or_default());
        stacks.retain(|s| s.starts_with("rb-"));
        quiet(engine(cfg).args(["rm", "-f"]).args(&ids))?;
    }
    let mut kinds = vec!["network"];
    if !keep.projects {
        kinds.push("volume");
    }
    for stack in &stacks {
        for kind in &kinds {
            let found = words(quiet(engine(cfg).args([*kind, "ls", "-q", "--filter"]).arg(format!("label=com.docker.compose.project={stack}")))?);
            if !found.is_empty() {
                quiet(engine(cfg).args([*kind, "rm"]).args(&found))?;
            }
        }
    }
    if !keep.projects {
        let images = words(quiet(engine(cfg).args(["images", "-q", "--filter", "reference=rustberth/*"]))?);
        if !images.is_empty() {
            quiet(engine(cfg).args(["rmi", "-f"]).args(&images))?;
        }
    }
    Ok(())
}

/// `rustberth cleanup`: roda com a conta do serviço, já parado. Tira os domínios da Cloudflare,
/// se os projetos saem, e apaga da pasta de dados o que não é para manter.
pub async fn cleanup(cfg: &Config, keep: Keep) -> Result<()> {
    if !keep.projects {
        // sem os projetos, a rota e o DNS apontariam para o nada
        if let Err(e) = unpublish_domains(cfg).await {
            println!("  ⚠ Cloudflare: {e:#}");
        }
    }
    delete_data(&cfg.data_dir, keep)
}

async fn unpublish_domains(cfg: &Config) -> Result<()> {
    if !cfg.db_path().exists() {
        return Ok(());
    }
    let db = crate::db::connect(&cfg.db_path()).await?;
    let secrets = crate::crypto::SecretBox::load_or_create(&cfg.master_key_path())?;
    let slot = crate::cloudflare::Slot::load(&db, &secrets, cfg, reqwest::Client::new()).await?;
    let hosts = crate::repo::published_hostnames(&db).await?;
    db.close().await;
    let Some(cf) = slot.current() else { return Ok(()) };
    let mut failed = vec![];
    for h in hosts {
        if let Err(e) = cf.unpublish(&h).await {
            failed.push(format!("{h} ({e:#})"));
        }
    }
    if !failed.is_empty() {
        bail!("apague à mão a rota e o DNS de {}", failed.join(", "));
    }
    Ok(())
}

fn remove_package(keep: Keep) -> Result<()> {
    #[cfg(unix)]
    {
        // o purge do pacote apaga configuração, dados e o usuário do sistema
        let how = if keep == Keep::NOTHING { "purge" } else { "remove" };
        quiet(Command::new("apt-get").env("DEBIAN_FRONTEND", "noninteractive").args(["-o", "DPkg::Lock::Timeout=300", how, "-y", "rustberth"])).map(drop)
    }
    #[cfg(windows)]
    {
        let _ = keep;
        let script = "$p = Get-ItemProperty 'HKLM:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*' | \
                      Where-Object { $_.DisplayName -eq 'RustBerth' } | Select-Object -First 1; if ($p) { $p.PSChildName }";
        let code = quiet(Command::new("powershell.exe").args(["-NoProfile", "-Command", script]))?;
        if code.is_empty() {
            return Ok(());
        }
        quiet(Command::new("msiexec").args(["/x", &code, "/qn", "/norestart"])).map(drop)
    }
}

/// Apaga arquivo ou pasta. Um link é apagado, nunca seguido.
pub fn gone(p: &Path) -> std::io::Result<()> {
    let r = match std::fs::symlink_metadata(p) {
        Err(e) => Err(e),
        Ok(m) if m.is_dir() => std::fs::remove_dir_all(p),
        Ok(_) => std::fs::remove_file(p),
    };
    match r {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        r => r,
    }
}

/// Apaga da pasta de dados só o que a pessoa não quis manter.
fn delete_data(data: &Path, keep: Keep) -> Result<()> {
    let is_real_dir = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir());
    let projects = data.join("projects");
    if is_real_dir(&projects) {
        for project in std::fs::read_dir(&projects)?.flatten().map(|e| e.path()).filter(|p| is_real_dir(p)) {
            for item in std::fs::read_dir(&project)?.flatten() {
                if !(if item.file_name() == "logs" { keep.logs } else { keep.projects }) {
                    gone(&item.path())?;
                }
            }
            let _ = std::fs::remove_dir(&project); // só se ficou vazia
        }
        let _ = std::fs::remove_dir(&projects);
    }
    gone(&data.join("cache"))?;
    if !keep.logs {
        gone(&data.join("logs"))?;
    }
    if !keep.tools {
        gone(&data.join("toolchains"))?;
    }
    if !keep.config {
        for f in ["rustberth.db", "rustberth.db-wal", "rustberth.db-shm", "master.key", "backups"] {
            gone(&data.join(f))?;
        }
    }
    Ok(())
}

/// `rustberth uninstall` no terminal: pergunta o que manter e confirma.
pub fn ask_keep() -> Result<Option<Keep>> {
    use std::io::{BufRead, Write};
    let read = |q: &str| -> Result<String> {
        print!("{q} ");
        std::io::stdout().flush()?;
        let mut line = String::new();
        if std::io::stdin().lock().read_line(&mut line)? == 0 {
            bail!("sem resposta. Use --yes para remover sem perguntas");
        }
        Ok(line.trim().to_string())
    };
    println!("Isto remove o RustBerth deste servidor e tira do ar todos os projetos.\nO que você quer manter no disco?\n");
    let ask = |q: &str| -> Result<bool> { Ok(!matches!(read(&format!("  {q} [S/n]"))?.to_lowercase().as_str(), "n" | "nao" | "não" | "no")) };
    let keep = Keep {
        projects: ask("Projetos (código, versões e volumes)?")?,
        config: ask("Configuração (usuários, variáveis, domínios e conexões)?")?,
        logs: ask("Logs?")?,
        tools: ask("Ferramentas (Node.js, pnpm, Go e Rust do RustBerth)?")?,
    };
    if keep == Keep::NOTHING {
        println!("\nNada será mantido. Isto não pode ser desfeito.");
    }
    Ok((read("\nDigite REMOVER para confirmar:")? == "REMOVER").then_some(keep))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> PathBuf {
        let data = std::env::temp_dir().join(format!("rb-helper-{}", uuid::Uuid::new_v4())).join("data");
        for f in ["projects/app/releases/1/a", "projects/app/logs/runtime.log", "toolchains/node/n", "cache/i/c", "logs/rustberth.log", "backups/b.db", "rustberth.db", "master.key"] {
            let p = data.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "x").unwrap();
        }
        data
    }

    #[test]
    fn mantem_so_o_que_foi_pedido() {
        let d = tree();
        delete_data(&d, Keep { projects: false, config: true, logs: true, tools: false }).unwrap();
        assert!(d.join("projects/app/logs/runtime.log").exists() && d.join("rustberth.db").exists());
        assert!(!d.join("projects/app/releases").exists() && !d.join("toolchains").exists() && !d.join("cache").exists());
        delete_data(&d, Keep::NOTHING).unwrap();
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0);
        std::fs::remove_dir_all(d.parent().unwrap()).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn link_plantado_nao_leva_para_fora() {
        use std::os::unix::fs::symlink;
        let d = tree();
        let outside = d.parent().unwrap().join("fora");
        std::fs::create_dir_all(outside.join("sub")).unwrap();
        std::fs::write(outside.join("sub/importante"), "x").unwrap();
        std::fs::remove_dir_all(d.join("toolchains")).unwrap();
        symlink(&outside, d.join("toolchains")).unwrap();
        symlink(&outside, d.join("projects/plantado")).unwrap();
        delete_data(&d, Keep::NOTHING).unwrap();
        std::fs::remove_dir_all(d.join("projects")).unwrap();
        symlink(&outside, d.join("projects")).unwrap();
        delete_data(&d, Keep::NOTHING).unwrap();
        assert!(outside.join("sub/importante").exists());
        std::fs::remove_dir_all(d.parent().unwrap()).unwrap();
    }

    #[test]
    fn lista_do_que_manter() {
        assert_eq!(Keep::parse("projetos, config").unwrap(), Keep { logs: false, tools: false, ..Keep::default() });
        assert_eq!(Keep::parse("nada").unwrap(), Keep::NOTHING);
        assert!(Keep::parse("projeto").is_err());
    }

    #[test]
    fn pedido_so_escolhe_o_que_manter() {
        let r: Request = serde_json::from_str(r#"{"op":"uninstall","keep":{"projects":false}}"#).unwrap();
        // o que não foi dito é mantido
        assert!(matches!(r, Request::Uninstall { keep } if !keep.projects && keep.config && keep.logs && keep.tools));
        assert!(serde_json::from_str::<Request>(r#"{"op":"exec"}"#).is_err());
    }
}
