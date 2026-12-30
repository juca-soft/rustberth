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
mod helper;
mod installer;
mod logs;
mod manage;
mod metrics;
mod models;
mod ports;
mod proxy;
mod repo;
#[cfg(windows)]
mod service;
mod settings;
mod source;
mod state;
mod svc;
mod system;
mod toolchains;
mod updates;
mod web;

use anyhow::{bail, Context, Result};
use clap::Parser;
use manage::{
    cli::{Cli, Cmd},
    Cx,
};
use std::{path::PathBuf, sync::Arc};
use tracing_subscriber::EnvFilter;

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

fn main() -> std::process::ExitCode {
    match start() {
        Ok(code) => code.into(),
        Err(e) => {
            eprintln!("erro: {e:#}");
            1.into()
        }
    }
}

fn start() -> Result<u8> {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(e) => return manage::cli::usage(&e),
    };
    let explicit = cli.config.is_some();
    let config_path = config::resolve_path(cli.config.clone());
    // antes de existir qualquer thread: mudar o ambiente depois não é seguro
    #[cfg(windows)]
    installer::windows::refresh_path();
    let cfg = config::Config::load(&config_path);
    if let Ok(cfg) = &cfg {
        toolchains::prepend_path(&cfg.toolchains_dir());
    }
    #[cfg(windows)]
    {
        use manage::cli::ServiceCmd;
        match &cli.cmd {
            Cmd::Serve { service: true } => {
                let cfg = cfg?;
                init_log(Some(cfg.data_dir.join("logs").join("rustberth.log")))?;
                return service::dispatch(cfg).map(|()| 0);
            }
            Cmd::Service(ServiceCmd::Install { user }) => {
                // o PowerShell 5.1 pode pôr um BOM antes do texto
                let mut password = String::new();
                std::io::stdin().read_line(&mut password)?;
                service::install(user, password.trim_start_matches('\u{feff}').trim_end_matches(['\r', '\n']), &std::env::current_exe()?, &config_path)?;
                return Ok(0);
            }
            Cmd::Service(ServiceCmd::Uninstall) => return service::uninstall().map(|()| 0),
            _ => {}
        }
    }
    if matches!(cli.cmd, Cmd::Serve { .. } | Cmd::Agent | Cmd::Helper) {
        init_log(None)?;
    }
    tokio::runtime::Builder::new_multi_thread().enable_all().build()?.block_on(run(cli, config_path, explicit))
}

async fn run(cli: Cli, config_path: PathBuf, explicit: bool) -> Result<u8> {
    match cli.cmd {
        Cmd::Serve { service } => {
            if service {
                bail!("`--service` é só para o serviço do Windows");
            }
            serve(config::Config::load(&config_path)?, config_path, shutdown_signal()).await?;
        }
        Cmd::Agent => agent::run(config::Config::load(&config_path)?).await?,
        Cmd::Helper => helper::run(&config_path).await?,
        Cmd::DbBackup => println!("{}", helper::backup(&config::Config::load(&config_path)?).await?.display()),
        Cmd::DbRestore { file } => helper::restore(&config::Config::load(&config_path)?, &file)?,
        Cmd::Cleanup { keep } => helper::cleanup(&config::Config::load(&config_path)?, helper::Keep::parse(&keep)?).await?,
        Cmd::Local(cmd) => println!("{}", manage::local::run(&config::Config::load(&config_path)?, &config_path, cmd).await?),
        Cmd::Bridge => manage::bridge::run(config_path, explicit).await,
        cmd => {
            let out: Arc<dyn manage::Out> = if cli.json { Arc::new(manage::JsonOut) } else { Arc::new(manage::TextOut) };
            let cx = Cx { config_path, json: cli.json, yes: cli.yes, input: serde_json::Value::Null, out };
            let r = manage::cli::exec(cmd, &cx, explicit).await;
            if let Some(id) = &cli.save_result {
                helper::save_result(id, &r)?;
            }
            return match r {
                Ok(r) => {
                    if cli.json {
                        // uma linha só: nos comandos que transmitem o andamento, a última linha é o resultado
                        println!("{}", r.data);
                    } else if !r.text.is_empty() {
                        println!("{}", r.text);
                    }
                    Ok(r.code)
                }
                Err(e) if cli.json => {
                    println!("{}", serde_json::json!({ "error": format!("{e:#}") }));
                    Ok(1)
                }
                Err(e) => {
                    eprintln!("✗ {e:#}");
                    Ok(1)
                }
            };
        }
    }
    Ok(0)
}

async fn serve(cfg: config::Config, config_path: PathBuf, stop: impl std::future::Future<Output = ()> + Send + 'static) -> Result<()> {
    let cfg = Arc::new(cfg);
    let db = db::connect(&cfg.db_path()).await.context("abrindo banco")?;
    let secrets = crypto::SecretBox::load_or_create(&cfg.master_key_path())?;
    let logs = logs::LogHub::default();
    let drivers = Arc::new(drivers::Drivers::new(cfg.clone()));
    let http = reqwest::Client::builder().user_agent("rustberth").build()?;
    let cloudflare = cloudflare::Slot::load(&db, &secrets, &cfg, http.clone()).await?;
    let updater = updates::Updater::new(cfg.clone(), http.clone());
    let metrics = Arc::new(metrics::Sampler::default());
    let first_access = repo::count_users(&db).await? == 0;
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
        metrics: metrics.clone(),
        updater: updater.clone(),
        tickets: Default::default(),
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
    if first_access {
        tracing::info!("primeiro acesso: abra {}", auth::setup_link(&cfg));
    }
    tokio::spawn(updater.run(db.clone()));
    tokio::spawn(metrics.run(cfg.data_dir.clone()));
    tokio::spawn(manage::backup::daily(db.clone(), cfg.clone(), config_path));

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
