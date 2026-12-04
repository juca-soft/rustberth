//! RustBerth — PaaS self-hosted leve para Linux e Windows Server.

mod agent;
mod api;
mod cloudflare;
mod config;
mod crypto;
mod db;
mod deploy;
mod drivers;
mod frameworks;
mod inspect;
mod error;
mod github;
mod logs;
mod models;
mod ports;
mod repo;
mod source;
mod state;
mod system;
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
    Serve,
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
    /// Dispara o deploy de um projeto pela linha de comando.
    Deploy {
        /// Slug ou id do projeto.
        project: String,
        /// Branch/tag/commit (projetos github/git).
        #[arg(long = "ref")]
        git_ref: Option<String>,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "rustberth=info,tower_http=warn".into()))
        .init();

    let cli = Cli::parse();
    let explicit = cli.config.is_some();
    let config_path = config::resolve_path(cli.config);
    match cli.cmd {
        Cmd::Init { data_dir } => init(&config_path, &data_dir),
        Cmd::Serve => serve(config::Config::load(&config_path)?).await,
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

async fn serve(cfg: config::Config) -> Result<()> {
    let cfg = Arc::new(cfg);
    let db = db::connect(&cfg.db_path()).await.context("abrindo banco")?;
    let secrets = crypto::SecretBox::load_or_create(&cfg.master_key_path())?;
    let logs = logs::LogHub::default();
    let drivers = Arc::new(drivers::Drivers::new(cfg.clone()));
    let deployer = deploy::Deployer::new(cfg.clone(), db.clone(), secrets.clone(), logs.clone(), drivers.clone());
    let http = reqwest::Client::builder().user_agent("rustberth").build()?;
    let cloudflare = cfg.cloudflare.clone().map(|c| cloudflare::Cloudflare::new(c, http.clone()));

    let state = state::AppState {
        cfg: cfg.clone(),
        db,
        secrets,
        logs,
        drivers,
        deployer: deployer.clone(),
        cloudflare,
        http,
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

    // Sobe de novo o que estava rodando antes do restart.
    tokio::spawn(async move { deployer.reconcile().await });

    axum::serve(listener, app).with_graceful_shutdown(shutdown_signal()).await?;
    Ok(())
}

async fn shutdown_signal() {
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
