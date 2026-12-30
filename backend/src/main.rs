//! RustBerth — PaaS self-hosted leve para Linux e Windows Server.

mod agent;
mod api;
mod auth;
mod cloudflare;
mod config;
mod crypto;
mod db;
mod deploy;
mod drivers;
mod frameworks;
mod imagegen;
mod inspect;
mod error;
mod github;
mod logs;
mod models;
mod ports;
mod proxy;
mod repo;
#[cfg(windows)]
mod service;
mod settings;
mod source;
mod state;
mod system;
mod toolchains;
mod web;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use std::{path::PathBuf, sync::Arc};
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(name = "rustberth", version, about = "Deploy estilo Vercel para os teus servidores")]
struct Cli {
    /// Arquivo de configuração. Padrão: ./rustberth.toml, senão o da instalação
    /// (/etc/rustberth/rustberth.toml ou %ProgramData%\RustBerth\rustberth.toml).
    #[arg(short, long, env = "RUSTBERTH_CONFIG", global = true)]
    config: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Cria rustberth.toml, pasta de dados e chave mestra.
    Init {
        /// Pasta de dados (padrão: ./data).
        #[arg(long, default_value = "data")]
        data_dir: PathBuf,
    },
    /// Servidor principal: API, painel, builds e drivers.
    Serve {
        /// Iniciado pelo gerenciador de serviços do Windows.
        #[arg(long, hide = true)]
        service: bool,
    },
    /// Agente desktop (Windows): executa processos na sessão interativa do usuário.
    Agent,
    /// Mostra o que está instalado (git, Node, Python, Docker, cloudflared...).
    Doctor {
        /// Saída em JSON.
        #[arg(long)]
        json: bool,
    },
    /// Instala o que falta e registra o RustBerth para iniciar com o sistema.
    Setup {
        /// Responde "sim" para tudo (instalação sem perguntas).
        #[arg(short, long)]
        yes: bool,
        /// Token do Cloudflare Tunnel (instala o cloudflared como serviço).
        #[arg(long)]
        tunnel_token: Option<String>,
    },
    /// Cria um usuário do painel ou redefine a senha dele (com o servidor rodando).
    User {
        /// Nome do usuário.
        name: String,
    },
    /// Instala ou remove o serviço do Windows (usado pelo setup).
    #[cfg(windows)]
    #[command(subcommand, hide = true)]
    Service(ServiceCmd),
    /// Dispara o deploy de um projeto pela linha de comando.
    Deploy {
        /// Slug ou id do projeto.
        project: String,
        /// Branch/tag/commit (projetos github/git).
        #[arg(long = "ref")]
        git_ref: Option<String>,
    },
}

#[cfg(windows)]
#[derive(Subcommand)]
enum ServiceCmd {
    /// Cria e inicia o serviço. A senha do usuário vem pela entrada padrão.
    Install {
        #[arg(long)]
        user: String,
    },
    Uninstall,
}

/// Log na saída padrão ou, no serviço do Windows (que não tem console), num arquivo.
fn init_log(file: Option<std::path::PathBuf>) -> Result<()> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| "rustberth=info,tower_http=warn".into());
    let builder = tracing_subscriber::fmt().with_env_filter(filter);
    match file {
        None => builder.init(),
        Some(path) => {
            std::fs::create_dir_all(path.parent().context("sem pasta")?)?;
            logs::rotate_if_needed(&path);
            let f = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
            builder.with_ansi(false).with_writer(std::sync::Mutex::new(f)).init();
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let explicit = cli.config.is_some();
    let config_path = config::resolve_path(cli.config);
    // antes de existir qualquer thread: mudar o ambiente depois não é seguro
    let cfg = config::Config::load(&config_path);
    if let Ok(cfg) = &cfg {
        toolchains::prepend_path(&cfg.toolchains_dir());
    }
    #[cfg(windows)]
    match &cli.cmd {
        Cmd::Serve { service: true } => {
            let cfg = cfg?;
            init_log(Some(cfg.data_dir.join("logs").join("rustberth.log")))?;
            return service::dispatch(cfg);
        }
        Cmd::Service(ServiceCmd::Install { user }) => {
            let mut password = String::new();
            std::io::stdin().read_line(&mut password)?;
            return service::install(user, password.trim_end_matches(['\r', '\n']), &std::env::current_exe()?, &config_path);
        }
        Cmd::Service(ServiceCmd::Uninstall) => return service::uninstall(),
        _ => {}
    }
    init_log(None)?;
    tokio::runtime::Builder::new_multi_thread().enable_all().build()?.block_on(run(cli.cmd, config_path, explicit))
}

async fn run(cmd: Cmd, config_path: PathBuf, explicit: bool) -> Result<()> {
    match cmd {
        Cmd::Init { data_dir } => init(&config_path, &data_dir),
        Cmd::Serve { service } => {
            if service {
                bail!("`--service` é só para o serviço do Windows");
            }
            serve(config::Config::load(&config_path)?, shutdown_signal()).await
        }
        #[cfg(windows)]
        Cmd::Service(_) => unreachable!("tratado no main"),
        Cmd::User { name } => {
            let cfg = config::Config::load(&config_path)?;
            let password = tokio::task::spawn_blocking(system::ask_password).await??;
            system::save_user(&cfg, &name, &password).await?;
            println!("✓ {name} pode entrar no painel com a senha nova");
            Ok(())
        }
        Cmd::Agent => agent::run(config::Config::load(&config_path)?).await,
        Cmd::Deploy { project, git_ref } => deploy_cli(config::Config::load(&config_path)?, &project, git_ref).await,
        Cmd::Doctor { json } => {
            let cfg = config::Config::load(&config_path).ok();
            let checks = system::doctor(cfg.as_ref());
            if json {
                println!("{}", serde_json::to_string_pretty(&checks)?);
            } else {
                system::print_doctor(&checks);
            }
            Ok(())
        }
        Cmd::Setup { yes, tunnel_token } => {
            // setup sem --config mira sempre a instalação de sistema
            let path = if explicit { config_path } else { config::system_config_path() };
            tokio::task::spawn_blocking(move || {
                system::setup(system::SetupOpts { yes, tunnel_token, config_path: path })
            })
            .await?
        }
    }
}

fn init(config_path: &std::path::Path, data_dir: &std::path::Path) -> Result<()> {
    if config_path.exists() {
        bail!("{} já existe", config_path.display());
    }
    std::fs::create_dir_all(data_dir)?;
    let data_dir = std::fs::canonicalize(data_dir)?;
    // remove o prefixo \\?\ que o canonicalize adiciona no Windows
    let data_dir = PathBuf::from(data_dir.display().to_string().trim_start_matches(r"\\?\"));
    std::fs::write(config_path, config::template(&data_dir))?;
    crypto::SecretBox::load_or_create(&data_dir.join("master.key"))?;
    println!("✓ criado {}", config_path.display());
    println!("  dados em {}", data_dir.display());
    println!("  edite [github] e [cloudflare] e rode `rustberth serve`");
    Ok(())
}

async fn serve(cfg: config::Config, stop: impl std::future::Future<Output = ()> + Send + 'static) -> Result<()> {
    let cfg = Arc::new(cfg);
    let db = db::connect(&cfg.db_path()).await.context("abrindo banco")?;
    let secrets = crypto::SecretBox::load_or_create(&cfg.master_key_path())?;
    let logs = logs::LogHub::default();
    let drivers = Arc::new(drivers::Drivers::new(cfg.clone()));
    let http = reqwest::Client::builder().user_agent("rustberth").build()?;
    let cloudflare = cfg.cloudflare.clone().map(|c| cloudflare::Cloudflare::new(c, http.clone()));
    let github = Arc::new(github::GitHub::new(http.clone(), db.clone(), secrets.clone(), cfg.github.clone()));
    let ports = ports::PortPool::default();
    let proxy = proxy::Proxy::new(db.clone());
    let deployer = deploy::Deployer::new(deploy::Deps {
        cfg: cfg.clone(),
        db: db.clone(),
        secrets: secrets.clone(),
        logs: logs.clone(),
        drivers: drivers.clone(),
        ports: ports.clone(),
        proxy: proxy.clone(),
        github: github.clone(),
        cloudflare: cloudflare.clone(),
    });

    let state = state::AppState {
        cfg: cfg.clone(),
        db: db.clone(),
        secrets,
        logs,
        drivers: drivers.clone(),
        deployer: deployer.clone(),
        ports,
        proxy: proxy.clone(),
        github,
        cloudflare,
        toolchains: toolchains::Toolchains::new(cfg.toolchains_dir(), http),
        limiter: Default::default(),
    };

    let app = api::router(state)
        .fallback(web::serve)
        .layer(tower_http::trace::TraceLayer::new_for_http());

    let listener = match tokio::net::TcpListener::bind(&cfg.listen).await {
        Ok(l) => l,
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => bail!(
            "a porta de {} já está em uso por outro programa (ex.: o AnyDesk usa a 7070).\n\
             Veja quem é com `sudo ss -ltnp | grep <porta>` (Linux) ou `netstat -ano | findstr <porta>` (Windows)\n\
             e troque `listen` no rustberth.toml.",
            cfg.listen
        ),
        Err(e) => return Err(e).with_context(|| format!("não consegui escutar em {}", cfg.listen)),
    };
    tracing::info!("RustBerth em http://{}", cfg.listen);

    // Proxy dos domínios. Sem ele o painel e as portas locais continuam funcionando.
    match tokio::net::TcpListener::bind(&cfg.proxy_listen).await {
        Ok(l) => {
            tracing::info!("domínios em http://{}", cfg.proxy_listen);
            tokio::spawn(proxy.serve(l));
        }
        Err(e) => tracing::error!("os domínios não vão abrir: não consegui escutar em {} ({e}). Troque `proxy_listen` no rustberth.toml", cfg.proxy_listen),
    }

    // Sobe de novo o que estava rodando antes do restart.
    tokio::spawn(async move { deployer.reconcile().await });

    // Rotação e retenção dos logs.
    let projects_dir = cfg.data_dir.join("projects");
    let cfg2 = cfg.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(600));
        loop {
            tick.tick().await;
            let days = settings::load(&db, &cfg2).await.map_or(settings::DEFAULT_RETENTION_DAYS, |s| s.log_retention_days);
            let dir = projects_dir.clone();
            let _ = tokio::task::spawn_blocking(move || logs::maintain(&dir, days)).await;
        }
    });

    let app = app.into_make_service_with_connect_info::<std::net::SocketAddr>();
    let (tx, mut stopping) = tokio::sync::watch::channel(false);
    let mut stopping2 = stopping.clone();
    tokio::spawn(async move {
        stop.await;
        let _ = tx.send(true);
    });
    let server = axum::serve(listener, app).with_graceful_shutdown(async move {
        let _ = stopping2.wait_for(|s| *s).await;
    });
    tokio::select! {
        r = server => r?,
        // uma aba com logs ao vivo seguraria o encerramento para sempre
        _ = async {
            let _ = stopping.wait_for(|s| *s).await;
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        } => {}
    }
    drivers.native.shutdown().await;
    Ok(())
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let term = async {
            match signal(SignalKind::terminate()) {
                Ok(mut s) => {
                    s.recv().await;
                }
                Err(_) => std::future::pending().await,
            }
        };
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term => {}
        }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
    tracing::info!("encerrando");
}

/// `rustberth deploy <projeto>`: chama a API local com o token de admin.
async fn deploy_cli(cfg: config::Config, project: &str, git_ref: Option<String>) -> Result<()> {
    let base = format!("http://{}", cfg.listen);
    let http = reqwest::Client::new();
    let resp = http
        .post(format!("{base}/api/projects/{project}/deploy"))
        .bearer_auth(&cfg.auth.admin_token)
        .json(&serde_json::json!({ "ref": git_ref, "trigger": "cli" }))
        .send()
        .await
        .context("RustBerth não está rodando?")?;
    if !resp.status().is_success() {
        bail!("{}: {}", resp.status(), resp.text().await.unwrap_or_default());
    }
    let dep: serde_json::Value = resp.json().await?;
    let id = dep["id"].as_str().unwrap_or_default().to_string();
    println!("deploy {id} na fila — acompanhando logs:\n");

    // acompanha o SSE até o fim
    let mut stream = http
        .get(format!("{base}/api/deployments/{id}/logs"))
        .bearer_auth(&cfg.auth.admin_token)
        .send()
        .await?
        .bytes_stream();
    use futures::StreamExt;
    let mut buf = String::new();
    while let Some(chunk) = stream.next().await {
        buf.push_str(&String::from_utf8_lossy(&chunk?));
        while let Some(i) = buf.find('\n') {
            let line: String = buf.drain(..=i).collect();
            if let Some(data) = line.trim_end().strip_prefix("data: ") {
                println!("{data}");
            }
        }
    }
    let final_dep: serde_json::Value = http
        .get(format!("{base}/api/deployments/{id}"))
        .bearer_auth(&cfg.auth.admin_token)
        .send()
        .await?
        .json()
        .await?;
    match final_dep["status"].as_str() {
        Some("ready") => {
            println!("\n✓ no ar");
            Ok(())
        }
        other => bail!("deploy terminou como {:?}: {}", other, final_dep["error"]),
    }
}
