//! Configuração lida de `rustberth.toml`.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// Endereço do painel/API. Mantenha em 127.0.0.1 e exponha via túnel + Cloudflare Access.
    #[serde(default = "default_listen")]
    pub listen: String,
    /// Proxy dos domínios dos projetos. O Cloudflare Tunnel aponta para cá.
    #[serde(default = "default_proxy_listen")]
    pub proxy_listen: String,
    /// Endereço público do painel (ex.: https://painel.cliente.com). Usado no webhook e nos links do GitHub.
    #[serde(default)]
    pub public_url: Option<String>,
    /// Pasta de dados (banco, releases, logs, chave mestra).
    pub data_dir: PathBuf,
    /// Faixa de portas internas alocadas aos projetos.
    #[serde(default = "default_port_range")]
    pub port_range: (u16, u16),
    /// Quantas releases manter por projeto.
    #[serde(default = "default_keep_releases")]
    pub keep_releases: usize,

    pub auth: AuthConfig,
    #[serde(default)]
    pub github: Option<GithubConfig>,
    #[serde(default)]
    pub cloudflare: Option<CloudflareConfig>,
    #[serde(default)]
    pub container: ContainerConfig,
    #[serde(default)]
    pub agent: AgentConfig,
    /// De onde vêm as versões novas do RustBerth.
    #[serde(default)]
    pub update: crate::updates::UpdateConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthConfig {
    /// Token de administrador (Authorization: Bearer <token>).
    pub admin_token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GithubConfig {
    /// Token fine-grained, alternativa ao GitHub App conectado pelo painel.
    pub token: Option<String>,
    /// Segredo usado para validar X-Hub-Signature-256.
    pub webhook_secret: String,
    /// GitHub Enterprise: endereço da API e do site. Vazio = github.com.
    #[serde(default)]
    pub api_url: Option<String>,
    #[serde(default)]
    pub web_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloudflareConfig {
    pub api_token: String,
    pub account_id: String,
    /// Túnel gerenciado remotamente (criado no painel Zero Trust).
    pub tunnel_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContainerConfig {
    /// Comando base do engine.
    /// Linux: ["docker"] ou ["podman"]. Windows: ["wsl", "-d", "Ubuntu", "--", "docker"].
    pub command: Vec<String>,
}

impl Default for ContainerConfig {
    fn default() -> Self {
        Self { command: vec!["docker".into()] }
    }
}

impl ContainerConfig {
    /// O engine roda dentro do WSL? (então caminhos do Windows precisam ser convertidos)
    pub fn via_wsl(&self) -> bool {
        self.command
            .first()
            .map(|c| c.eq_ignore_ascii_case("wsl") || c.to_ascii_lowercase().ends_with("wsl.exe"))
            .unwrap_or(false)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentConfig {
    /// Onde o `rustberth agent` escuta (sempre loopback).
    #[serde(default = "default_agent_listen")]
    pub listen: String,
    /// Token compartilhado entre `serve` e `agent`.
    #[serde(default)]
    pub token: String,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self { listen: default_agent_listen(), token: String::new() }
    }
}

fn default_listen() -> String {
    "127.0.0.1:29100".into()
}
fn default_proxy_listen() -> String {
    "127.0.0.1:29102".into()
}
fn default_agent_listen() -> String {
    "127.0.0.1:29101".into()
}
fn default_port_range() -> (u16, u16) {
    (29110, 29199)
}
fn default_keep_releases() -> usize {
    5
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let raw = std::fs::read_to_string(path)
            .with_context(|| format!("lendo {} (rode `rustberth init` primeiro)", path.display()))?;
        let cfg: Config = toml::from_str(&raw).context("rustberth.toml inválido")?;
        Ok(cfg)
    }

    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join("rustberth.db")
    }
    pub fn master_key_path(&self) -> PathBuf {
        self.data_dir.join("master.key")
    }
    /// Endereço do painel visto da própria máquina.
    pub fn local_url(&self) -> String {
        format!("http://{}", self.listen.replace("0.0.0.0", "127.0.0.1").replace("[::]", "[::1]"))
    }

    pub fn proxy_port(&self) -> u16 {
        self.proxy_listen.rsplit(':').next().and_then(|p| p.parse().ok()).unwrap_or(29102)
    }
    pub fn toolchains_dir(&self) -> PathBuf {
        self.data_dir.join("toolchains")
    }
    pub fn project_dir(&self, slug: &str) -> PathBuf {
        self.data_dir.join("projects").join(slug)
    }
}

/// `127.0.0.1:29100`, `[::1]:29100` e `localhost:29100` só atendem a própria máquina.
pub fn is_loopback(listen: &str) -> bool {
    let host = listen.rsplit_once(':').map_or(listen, |(h, _)| h).trim_matches(['[', ']']);
    host == "localhost" || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// Caminho padrão do rustberth.toml instalado pelo .deb / .msi.
pub fn system_config_path() -> PathBuf {
    if cfg!(windows) {
        let base = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into());
        PathBuf::from(base).join("RustBerth").join("rustberth.toml")
    } else {
        PathBuf::from("/etc/rustberth/rustberth.toml")
    }
}

/// Pasta de dados padrão da instalação de sistema.
pub fn system_data_dir() -> PathBuf {
    if cfg!(windows) {
        system_config_path().parent().unwrap().join("data")
    } else {
        PathBuf::from("/var/lib/rustberth")
    }
}

/// Ordem: --config/RUSTBERTH_CONFIG → ./rustberth.toml → instalação de sistema → ./rustberth.toml.
pub fn resolve_path(explicit: Option<PathBuf>) -> PathBuf {
    if let Some(p) = explicit {
        return p;
    }
    let local = PathBuf::from("rustberth.toml");
    if local.exists() {
        return local;
    }
    let sys = system_config_path();
    if sys.exists() {
        return sys;
    }
    local
}

/// Gera um token aleatório hex de 32 bytes.
pub fn random_token() -> String {
    use rand::RngCore;
    let mut b = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut b);
    hex::encode(b)
}

/// Conteúdo inicial do rustberth.toml gerado pelo `rustberth init`.
pub fn template(data_dir: &Path) -> String {
    let container_cmd = if cfg!(windows) {
        r#"["wsl", "-d", "Ubuntu", "--", "docker"]"#
    } else {
        r#"["docker"]"#
    };
    format!(
        r#"listen = "127.0.0.1:29100"
proxy_listen = "127.0.0.1:29102"
# public_url = "https://painel.cliente.com"   # endereço do painel na internet (webhook do GitHub)
data_dir = {data_dir:?}
port_range = [29110, 29199]
keep_releases = 5

[auth]
admin_token = "{admin}"

[container]
command = {container_cmd}

[agent]
listen = "127.0.0.1:29101"
token = "{agent}"

# O GitHub é conectado pelo painel. Use isto só se preferir um token fixo:
# [github]
# token = "github_pat_..."
# webhook_secret = "{webhook}"

# A Cloudflare também é conectada pelo painel. Use isto só se preferir pelo arquivo:
# [cloudflare]
# api_token = "..."      # Account/Cloudflare Tunnel:Edit + Zone/DNS:Edit
# account_id = "..."
# tunnel_id = "..."      # túnel gerenciado remotamente
"#,
        data_dir = data_dir.display().to_string(),
        admin = random_token(),
        agent = random_token(),
        webhook = random_token(),
    )
}
