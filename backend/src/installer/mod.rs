//! Motor do setup: confere cada item, instala só o que falta e confere de novo.
//!
//! O terminal (`rustberth setup`) e a janela (`rustberth-app --setup`) usam este mesmo código. A
//! diferença é o [`Sink`]: um escreve texto, o outro uma linha de JSON por evento.
//!
//! - Uma falha não derruba o resto: vira [`Event::Failed`], com o motivo e o próximo passo, e o
//!   item pode ser tentado de novo sozinho (`--only`).
//! - Nada depende de winget, Microsoft Store ou conta Microsoft (ver `windows`).
//! - Cada download, com versão, origem e resultado, vai para o arquivo de [`log_path`].

mod pins;
#[cfg(unix)]
mod linux;
#[cfg(windows)]
pub mod windows;
#[cfg(unix)]
use linux as platform;
#[cfg(windows)]
use windows as platform;

use crate::{
    config::{self, Config},
    system::{self, probe},
    toolchains,
};
use anyhow::{bail, Context, Result};
use serde::Serialize;
use std::{
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::Duration,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Ok,
    Missing,
    /// Existe, mas numa versão que o RustBerth não suporta.
    Outdated,
    /// Existe e não funciona.
    Broken,
    /// Este sistema não tem como rodar o item.
    Unsupported,
    /// Instalado, e só funciona depois de reiniciar o Windows.
    Reboot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Sistema,
    Dependencias,
    Servico,
    Painel,
}

#[derive(Debug, Clone, Serialize)]
pub struct Item {
    pub id: &'static str,
    pub name: &'static str,
    pub stage: Stage,
    pub state: State,
    pub installed: Option<String>,
    pub expected: String,
    pub detail: String,
    /// Sem ele o RustBerth não funciona. Os outros só limitam alguns tipos de projeto.
    pub required: bool,
    /// O próximo passo, quando não está pronto.
    pub fix: Option<String>,
    /// O que a pessoa precisa informar para instalar (`password` ou `tunnel_token`).
    pub needs: Option<&'static str>,
}

impl Item {
    pub fn todo(&self) -> bool {
        !matches!(self.state, State::Ok | State::Unsupported)
    }
}

struct Spec {
    id: &'static str,
    name: &'static str,
    stage: Stage,
    required: bool,
}

const fn spec(id: &'static str, name: &'static str, stage: Stage, required: bool) -> Spec {
    Spec { id, name, stage, required }
}

/// A ordem é a de instalação: cada item só depende dos anteriores.
const SPECS: &[Spec] = &[
    spec("sistema", "Sistema", Stage::Sistema, true),
    spec("config", "Configuração e pasta de dados", Stage::Sistema, true),
    spec("permissoes", "Permissões das pastas", Stage::Sistema, true),
    spec("git", "Git", Stage::Dependencias, true),
    spec("node", "Node.js", Stage::Dependencias, false),
    spec("pnpm", "pnpm", Stage::Dependencias, false),
    spec("python", "Python", Stage::Dependencias, false),
    spec("go", "Go", Stage::Dependencias, false),
    spec("rust", "Rust", Stage::Dependencias, false),
    #[cfg(windows)]
    spec("wsl", "WSL2 com Ubuntu", Stage::Dependencias, false),
    spec("docker", "Docker Engine", Stage::Dependencias, false),
    spec("compose", "Docker Compose", Stage::Dependencias, false),
    spec("cloudflared", "cloudflared", Stage::Dependencias, false),
    spec("proxy", "Portas e proxy reverso", Stage::Servico, true),
    spec("firewall", "Firewall", Stage::Servico, false),
    spec("servico", "Serviço do RustBerth", Stage::Servico, true),
    spec("tunel", "Túnel da Cloudflare", Stage::Servico, false),
    spec("painel", "Painel", Stage::Painel, true),
];

/// A menor versão suportada de cada programa.
fn minimum(id: &str) -> &'static str {
    match id {
        "git" => "2.30",
        "node" => "20",
        "pnpm" => "9",
        "python" => "3.9",
        "go" => "1.21",
        "rust" => "1.75",
        "docker" => "20.10",
        "compose" => "2",
        _ => "",
    }
}

/// `git version 2.56.1.windows.2` → [2, 56, 1].
pub fn version_numbers(text: &str) -> Option<Vec<u64>> {
    text.split_whitespace()
        .map(|w| w.trim_start_matches("go").trim_start_matches('v'))
        .find(|w| w.starts_with(|c: char| c.is_ascii_digit()) && (w.contains('.') || w.chars().all(|c| c.is_ascii_digit())))
        .map(|w| {
            w.split('.')
                .map_while(|p| {
                    let digits: String = p.chars().take_while(char::is_ascii_digit).collect();
                    digits.parse().ok()
                })
                .collect()
        })
}

pub fn at_least(text: &str, min: &str) -> bool {
    let Some(found) = version_numbers(text) else { return false };
    let min: Vec<u64> = min.split('.').filter_map(|p| p.parse().ok()).collect();
    for (i, m) in min.iter().enumerate() {
        match found.get(i).copied().unwrap_or(0).cmp(m) {
            std::cmp::Ordering::Less => return false,
            std::cmp::Ordering::Greater => return true,
            std::cmp::Ordering::Equal => {}
        }
    }
    true
}

fn show_version(text: &str) -> String {
    version_numbers(text).map_or_else(|| text.to_string(), |v| v.iter().map(u64::to_string).collect::<Vec<_>>().join("."))
}

#[derive(Debug, Clone, Serialize)]
pub struct Failure {
    pub id: &'static str,
    pub name: &'static str,
    pub error: String,
    pub fix: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub ok: bool,
    pub reboot: bool,
    pub failed: Vec<Failure>,
    /// Endereço do painel, se ele respondeu.
    pub url: Option<String>,
    /// Link do assistente, enquanto não há administrador.
    pub setup_link: Option<String>,
    pub log: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Plan {
    pub version: &'static str,
    pub os: String,
    pub admin: bool,
    pub log: String,
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Plan(Plan),
    Start { id: &'static str, name: &'static str },
    Item(Item),
    Failed(Failure),
    Log { line: String },
    Done(Summary),
}

pub trait Sink: Send + Sync {
    fn emit(&self, event: &Event);
}

#[derive(Default, Clone)]
pub struct Options {
    /// Só estes itens (tentar de novo um que falhou).
    pub only: Vec<String>,
    pub skip: Vec<String>,
    pub tunnel_token: Option<String>,
    /// Senha do usuário do Windows que vai rodar o serviço.
    pub password: Option<String>,
}

pub fn log_path() -> PathBuf {
    if cfg!(windows) {
        config::system_config_path().with_file_name("setup.log")
    } else {
        PathBuf::from("/var/log/rustberth-setup.log")
    }
}

/// Confere o próprio nome dos itens que vieram de fora.
pub fn check_ids(ids: &[String]) -> Result<()> {
    for id in ids {
        if !SPECS.iter().any(|s| s.id == id) {
            bail!("não conheço o item \"{id}\". Os itens são: {}", SPECS.iter().map(|s| s.id).collect::<Vec<_>>().join(", "));
        }
    }
    Ok(())
}

pub struct Engine<'a> {
    pub config_path: PathBuf,
    pub options: Options,
    sink: &'a dyn Sink,
    log: Mutex<Option<std::fs::File>>,
    /// Algo mudou para o serviço (acesso ao Docker): precisa reiniciar.
    restart: AtomicBool,
    #[cfg_attr(windows, allow(dead_code))]
    apt_updated: AtomicBool,
}

impl<'a> Engine<'a> {
    pub fn new(config_path: &Path, options: Options, sink: &'a dyn Sink) -> Self {
        Self {
            config_path: config_path.into(),
            options,
            sink,
            log: Mutex::new(None),
            restart: AtomicBool::new(false),
            apt_updated: AtomicBool::new(false),
        }
    }

    fn cfg(&self) -> Option<Config> {
        Config::load(&self.config_path).ok()
    }

    /// Mostra e grava. Nunca passe segredo aqui.
    pub fn say(&self, line: impl Into<String>) {
        let line = line.into();
        if let Some(f) = self.log.lock().unwrap().as_mut() {
            let _ = writeln!(f, "{} {line}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
        }
        self.sink.emit(&Event::Log { line });
    }

    fn open_log(&self) {
        let path = log_path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        *self.log.lock().unwrap() = std::fs::OpenOptions::new().create(true).append(true).open(path).ok();
    }

    /// Roda um comando, com a saída no log. Devolve o código de saída.
    fn run_code(&self, c: &mut Command, shown: &str, stdin: Option<&str>) -> Result<i32> {
        self.say(format!("$ {shown}"));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000);
        }
        let mut child = c
            .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("executando {}", shown.split(' ').next().unwrap_or(shown)))?;
        if let (Some(text), Some(mut pipe)) = (stdin, child.stdin.take()) {
            pipe.write_all(text.as_bytes())?;
        }
        let (out, err) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
        std::thread::scope(|s| {
            s.spawn(|| self.relay(out));
            s.spawn(|| self.relay(err));
        });
        Ok(child.wait()?.code().unwrap_or(-1))
    }

    fn relay(&self, r: impl std::io::Read) {
        for raw in BufReader::new(r).split(b'\n').map_while(Result::ok) {
            // o wsl.exe escreve em UTF-16 e as barras de progresso usam \r
            let line = String::from_utf8_lossy(&raw).replace('\0', "");
            let line = line.trim_end().rsplit('\r').next().unwrap_or("").trim_end().to_string();
            if !line.trim().is_empty() {
                self.say(format!("  {line}"));
            }
        }
    }

    pub fn run(&self, program: &str, args: &[&str]) -> Result<()> {
        let shown = format!("{program} {}", args.join(" "));
        match self.run_code(Command::new(program).args(args), &shown, None)? {
            0 => Ok(()),
            code => bail!("{program} terminou com o código {code}. O motivo está nos detalhes"),
        }
    }

    /// Baixa um programa fixado para `dir`. Só devolve o arquivo se a soma conferir.
    fn fetch(&self, pin: &pins::Pin, dir: &Path) -> Result<PathBuf> {
        self.say(format!("baixando {} {} de {}", pin.name, pin.version, pin.url));
        let file = dir.join(pin.url.rsplit('/').next().unwrap_or("pacote"));
        let http = reqwest::Client::builder().user_agent("rustberth").build()?;
        tokio::runtime::Handle::current().block_on(toolchains::download(&http, pin.url, pin.sha256, &file)).with_context(|| format!("baixando {}", pin.name))?;
        self.say(format!("  soma SHA-256 conferida: {}", pin.sha256));
        Ok(file)
    }

    /// Confere tudo. Os itens não dependem uns dos outros para serem conferidos, então vai em
    /// paralelo.
    pub fn check(&self) -> Plan {
        let items = std::thread::scope(|s| {
            let jobs: Vec<_> = SPECS.iter().map(|sp| s.spawn(move || self.check_one(sp))).collect();
            jobs.into_iter().zip(SPECS).map(|(j, sp)| j.join().unwrap_or_else(|_| broken(sp, "a verificação falhou"))).collect()
        });
        Plan {
            version: crate::updates::CURRENT,
            os: platform::describe(),
            admin: crate::helper::is_admin(),
            log: log_path().display().to_string(),
            items,
        }
    }

    fn check_one(&self, sp: &Spec) -> Item {
        let mut i = Item {
            id: sp.id,
            name: sp.name,
            stage: sp.stage,
            state: State::Ok,
            installed: None,
            expected: String::new(),
            detail: String::new(),
            required: sp.required,
            fix: None,
            needs: None,
        };
        match sp.id {
            "node" | "pnpm" | "go" | "rust" => check_tool(&mut i),
            "config" => self.check_config(&mut i),
            "proxy" => self.check_ports(&mut i),
            "painel" => self.check_panel(&mut i),
            _ => platform::check(self, &mut i),
        }
        if i.state != State::Ok && i.fix.is_none() {
            i.fix = Some(platform::fix(sp.id));
        }
        i
    }

    fn check_config(&self, i: &mut Item) {
        i.expected = self.config_path.display().to_string();
        match Config::load(&self.config_path) {
            Ok(c) => {
                i.detail = format!("dados em {}", c.data_dir.display());
                i.installed = Some("pronta".into());
                if !c.data_dir.is_dir() {
                    i.state = State::Broken;
                    i.detail = format!("a pasta de dados {} não existe", c.data_dir.display());
                }
            }
            Err(_) if !self.config_path.exists() => {
                i.state = State::Missing;
                i.detail = "ainda não criada".into();
            }
            Err(e) => {
                i.state = State::Broken;
                i.detail = format!("{e:#}");
                i.fix = Some(format!("corrija {} e tente de novo", self.config_path.display()));
            }
        }
    }

    fn check_ports(&self, i: &mut Item) {
        let c = self.cfg();
        let (panel, proxy) = c.as_ref().map_or(("127.0.0.1:29100", "127.0.0.1:29102"), |c| (&c.listen, &c.proxy_listen));
        i.expected = format!("painel em {panel}, domínios em {proxy}");
        let checks = [system::port_check("porta", panel, "listen", "", true), system::port_check("proxy", proxy, "proxy_listen", "", false)];
        i.detail = "o proxy já vem no RustBerth e o certificado HTTPS é da Cloudflare".into();
        if let Some(bad) = checks.into_iter().find(|c| !c.ok) {
            i.state = State::Broken;
            i.detail = bad.detail;
            i.fix = bad.fix;
        } else {
            i.installed = Some("livres ou em uso pelo RustBerth".into());
        }
    }

    fn check_panel(&self, i: &mut Item) {
        i.expected = format!("versão {}", crate::updates::CURRENT);
        let url = self.cfg().map_or_else(|| "http://127.0.0.1:29100".to_string(), |c| c.local_url());
        match system::panel_version(&url) {
            Some(v) => {
                i.detail = format!("respondendo em {url}");
                if v != crate::updates::CURRENT {
                    i.state = State::Outdated;
                    i.detail = format!("{url} ainda responde com a versão {v}");
                }
                i.installed = Some(v);
            }
            None => {
                i.state = State::Missing;
                i.detail = format!("não respondeu em {url}");
            }
        }
    }

    /// Instala o que falta. Quem chama já perguntou o que precisava.
    pub fn apply(&self) -> Summary {
        self.open_log();
        self.say(format!("RustBerth {} — setup", crate::updates::CURRENT));
        let plan = self.check();
        self.sink.emit(&Event::Plan(plan.clone()));
        let (only, skip) = (&self.options.only, &self.options.skip);
        let mut failed: Vec<Failure> = vec![];
        let mut reboot = false;
        let mut touched = false;
        for (sp, before) in SPECS.iter().zip(plan.items) {
            if (!only.is_empty() && !only.iter().any(|o| o == sp.id)) || skip.iter().any(|s| s == sp.id) {
                continue;
            }
            // uma instalação anterior pode ter resolvido ou destravado este
            let item = if touched && before.todo() { self.check_one(sp) } else { before };
            let stale_service = sp.id == "servico" && item.state == State::Ok && self.restart.load(Ordering::Relaxed);
            if !item.todo() && !stale_service {
                self.sink.emit(&Event::Item(item));
                continue;
            }
            if sp.id == "tunel" && self.options.tunnel_token.is_none() {
                continue; // opcional: dá para conectar depois, pelo painel
            }
            if reboot && matches!(sp.id, "docker" | "compose") {
                self.sink.emit(&Event::Item(Item { state: State::Reboot, detail: "continua depois de reiniciar o Windows".into(), ..item }));
                continue;
            }
            touched = true;
            self.sink.emit(&Event::Start { id: sp.id, name: sp.name });
            self.say(format!("▸ {}", sp.name));
            let result = self.install(sp.id);
            let after = self.check_one(sp);
            match (result, after.state) {
                (Ok(()), State::Reboot) => {
                    reboot = true;
                    self.say("  ⚠ falta reiniciar o Windows");
                    self.sink.emit(&Event::Item(after));
                }
                (Ok(()), State::Ok) => {
                    self.say(format!("  ✓ {} {}", sp.name, after.installed.as_deref().unwrap_or("pronto")));
                    self.sink.emit(&Event::Item(after));
                }
                (result, _) => {
                    let error = result.err().map_or_else(|| after.detail.clone(), |e| format!("{e:#}"));
                    self.say(format!("  ✗ {error}"));
                    let f = Failure { id: sp.id, name: sp.name, error, fix: after.fix.unwrap_or_else(|| platform::fix(sp.id)) };
                    self.sink.emit(&Event::Failed(f.clone()));
                    failed.push(f);
                }
            }
        }
        if reboot {
            platform::resume_after_reboot();
        }
        let (url, setup_link) = self.links();
        let s = Summary { ok: failed.is_empty() && !reboot, reboot, failed, url, setup_link, log: log_path().display().to_string() };
        self.sink.emit(&Event::Done(s.clone()));
        s
    }

    fn links(&self) -> (Option<String>, Option<String>) {
        let Some(cfg) = self.cfg() else { return (None, None) };
        let Some(first) = system::first_access(&cfg.local_url()) else { return (None, None) };
        (Some(cfg.local_url()), first.then(|| crate::auth::setup_link(&cfg)))
    }

    fn install(&self, id: &'static str) -> Result<()> {
        match id {
            "config" => {
                system::ensure_config(&self.config_path, &config::system_data_dir())?;
                let cfg = Config::load(&self.config_path)?;
                std::fs::create_dir_all(&cfg.data_dir)?;
                Ok(())
            }
            "node" | "pnpm" | "go" | "rust" => self.install_tool(id),
            "proxy" => bail!("a porta está ocupada por outro programa"),
            "painel" => {
                let cfg = self.cfg().context("falta a configuração")?;
                self.say(format!("esperando {} responder", cfg.local_url()));
                for _ in 0..120 {
                    if system::panel_version(&cfg.local_url()).as_deref() == Some(crate::updates::CURRENT) {
                        return Ok(());
                    }
                    std::thread::sleep(Duration::from_millis(500));
                }
                bail!("{}", crate::svc::failure_reason(Some(&cfg)).unwrap_or_else(|| "o painel não respondeu em 60 segundos".into()))
            }
            _ => platform::install(self, id),
        }
    }

    fn install_tool(&self, id: &'static str) -> Result<()> {
        let cfg = self.cfg().context("falta a configuração")?;
        let tool = toolchains::tool(id).context("ferramenta desconhecida")?;
        let root = cfg.toolchains_dir();
        toolchains::prepend_path(&root);
        self.say(format!("baixando {} {} de {} (com a soma conferida)", tool.name, tool.pinned, toolchains::origin(id)));
        let tc = toolchains::Toolchains::new(root.clone(), reqwest::Client::new());
        let r = tokio::runtime::Handle::current().block_on(tc.install(tool, tool.pinned));
        platform::own_by_service(self, &root)?;
        r
    }
}

fn broken(sp: &Spec, why: &str) -> Item {
    Item {
        id: sp.id,
        name: sp.name,
        stage: sp.stage,
        state: State::Broken,
        installed: None,
        expected: String::new(),
        detail: why.into(),
        required: sp.required,
        fix: Some(platform::fix(sp.id)),
        needs: None,
    }
}

/// Compara a versão encontrada com a mínima.
fn judge(i: &mut Item, found: Option<String>) {
    let min = minimum(i.id);
    if i.expected.is_empty() {
        i.expected = if min.is_empty() { "qualquer versão".into() } else { format!("{min} ou mais nova") };
    }
    match found {
        None => {
            i.state = State::Missing;
            i.detail = "não encontrado".into();
        }
        Some(v) => {
            let short = show_version(&v);
            if !min.is_empty() && !at_least(&v, min) {
                i.state = State::Outdated;
                i.detail = format!("a versão {short} não é suportada");
            }
            i.installed = Some(short);
        }
    }
}

fn check_tool(i: &mut Item) {
    let cmd = |unix: &'static str, win: &'static str| if cfg!(windows) { win } else { unix };
    let found = match i.id {
        "node" => probe("node", &["--version"]).filter(|_| probe(cmd("npm", "npm.cmd"), &["--version"]).is_some()),
        "pnpm" => probe(cmd("pnpm", "pnpm.cmd"), &["--version"]),
        "go" => probe("go", &["version"]),
        _ => probe("cargo", &["--version"]),
    };
    if let Some(t) = toolchains::tool(i.id) {
        i.expected = format!("{} ou mais nova (instala a {})", minimum(i.id), t.pinned);
    }
    judge(i, found);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versao_minima() {
        assert_eq!(version_numbers("git version 2.56.1.windows.2").unwrap(), [2, 56, 1]);
        assert_eq!(version_numbers("Docker version 29.1.3, build f52814d").unwrap(), [29, 1, 3]);
        assert!(at_least("go version go1.27.5 linux/amd64", "1.21"));
        assert!(at_least("v20.0.0", "20") && at_least("cargo 1.101.0 (abc 2026-01-01)", "1.75"));
        assert!(!at_least("v18.20.1", "20") && !at_least("git version 2.9.0", "2.30"));
        assert!(!at_least("", "1") && !at_least("sem versão", "1"));
    }

    #[test]
    fn itens_sem_repeticao_e_em_ordem() {
        let ids: Vec<_> = SPECS.iter().map(|s| s.id).collect();
        let pos = |id| ids.iter().position(|i| *i == id).unwrap();
        assert!(pos("config") < pos("node") && pos("node") < pos("pnpm") && pos("docker") < pos("compose") && pos("servico") < pos("painel"));
        let mut unique = ids.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), ids.len());
        assert!(check_ids(&["git".into()]).is_ok() && check_ids(&["gti".into()]).is_err());
    }

    struct Nothing;
    impl Sink for Nothing {
        fn emit(&self, _: &Event) {}
    }

    #[tokio::test]
    async fn verificar_nao_muda_nada() {
        let dir = std::env::temp_dir().join(format!("rb-inst-{}", uuid::Uuid::new_v4()));
        let path = dir.join("rustberth.toml");
        let plan = tokio::task::spawn_blocking(move || Engine::new(&path, Options::default(), &Nothing).check()).await.unwrap();
        assert_eq!(plan.items.len(), SPECS.len());
        let config = plan.items.iter().find(|i| i.id == "config").unwrap();
        assert_eq!(config.state, State::Missing);
        // tudo o que não está pronto diz o próximo passo
        assert!(plan.items.iter().filter(|i| i.todo()).all(|i| i.fix.as_ref().is_some_and(|f| !f.is_empty())));
        assert!(!dir.exists());
    }
}
