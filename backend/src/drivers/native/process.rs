//! Supervisão de processos nativos.

use super::platform;
use crate::{config::AgentConfig, logs::rotate_if_needed, models::RuntimeStatus};
use anyhow::{bail, Result};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{sync::watch, task::JoinHandle};

/// Descrição completa de um processo a ser mantido no ar.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessSpec {
    /// Identificador estável (slug do projeto).
    pub key: String,
    pub cmdline: String,
    pub cwd: PathBuf,
    pub env: Vec<(String, String)>,
    /// stdout/stderr são acrescentados aqui (runtime.log).
    pub log_path: PathBuf,
}

#[async_trait]
pub trait ProcessHost: Send + Sync {
    async fn spawn(&self, spec: ProcessSpec) -> Result<()>;
    async fn stop(&self, key: &str) -> Result<()>;
    async fn status(&self, key: &str) -> Result<RuntimeStatus>;
}

// ---------------------------------------------------------------------------
// Host local: cria o processo neste mesmo executável e o reinicia se cair.
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Shared {
    pid: Option<u32>,
    restarts: u32,
    crashloop: bool,
}

struct Supervised {
    stop_tx: watch::Sender<bool>,
    task: JoinHandle<()>,
    shared: Arc<Mutex<Shared>>,
}

#[derive(Default)]
pub struct LocalProcessHost {
    procs: Mutex<HashMap<String, Supervised>>,
}

/// Política: backoff exponencial até 60 s; 5 quedas em 5 min → crashloop (desiste).
const MAX_RESTARTS_IN_WINDOW: usize = 5;
const WINDOW: Duration = Duration::from_secs(300);

async fn supervise(spec: ProcessSpec, mut stop_rx: watch::Receiver<bool>, shared: Arc<Mutex<Shared>>) {
    let mut crashes: Vec<Instant> = Vec::new();
    let mut backoff = Duration::from_secs(1);

    loop {
        rotate_if_needed(&spec.log_path);
        let mut running = match platform::spawn_tree(&spec) {
            Ok(r) => r,
            Err(e) => {
                append(&spec.log_path, &format!("[rustberth] falha ao iniciar: {e:#}"));
                shared.lock().unwrap().crashloop = true;
                return;
            }
        };
        shared.lock().unwrap().pid = running.child.id();
        let started = Instant::now();

        tokio::select! {
            status = running.child.wait() => {
                shared.lock().unwrap().pid = None;
                append(&spec.log_path, &format!("[rustberth] processo saiu: {status:?}"));
                running.guard.kill_tree().await; // garante que filhos (ex.: brave.exe) também saiam
            }
            _ = stop_rx.changed() => {
                running.guard.kill_tree().await;
                let _ = running.child.wait().await;
                shared.lock().unwrap().pid = None;
                append(&spec.log_path, "[rustberth] processo parado");
                return;
            }
        }

        // Rodou bastante tempo antes de cair? zera o backoff.
        if started.elapsed() > Duration::from_secs(60) {
            backoff = Duration::from_secs(1);
        }
        let now = Instant::now();
        crashes.retain(|t| now.duration_since(*t) < WINDOW);
        crashes.push(now);
        {
            let mut s = shared.lock().unwrap();
            s.restarts += 1;
            if crashes.len() >= MAX_RESTARTS_IN_WINDOW {
                s.crashloop = true;
                append(&spec.log_path, "[rustberth] crashloop: muitas quedas seguidas, supervisão suspensa");
                return;
            }
        }
        append(&spec.log_path, &format!("[rustberth] reiniciando em {}s", backoff.as_secs()));
        tokio::select! {
            _ = tokio::time::sleep(backoff) => {}
            _ = stop_rx.changed() => return,
        }
        backoff = (backoff * 2).min(Duration::from_secs(60));
    }
}

fn append(path: &std::path::Path, msg: &str) {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        let _ = writeln!(f, "{ts} {msg}");
    }
}

impl LocalProcessHost {
    /// (instância, pid do líder do grupo)
    pub fn groups(&self) -> Vec<(String, u32)> {
        let procs = self.procs.lock().unwrap();
        procs.iter().filter_map(|(k, s)| Some((k.clone(), s.shared.lock().unwrap().pid?))).collect()
    }
}

/// Memória residente somada do grupo de processos (Linux; no Windows não há medição).
#[cfg(target_os = "linux")]
pub fn usage_of(groups: &[(String, u32)]) -> Vec<(String, crate::drivers::Usage)> {
    let mut rss: HashMap<u32, u64> = HashMap::new();
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(0) as u64;
    for e in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Ok(stat) = std::fs::read_to_string(e.path().join("stat")) else { continue };
        // depois do nome entre parênteses: estado, ppid, pgrp ... rss é o 22º
        let Some((_, rest)) = stat.rsplit_once(") ") else { continue };
        let f: Vec<&str> = rest.split_whitespace().collect();
        if let (Some(Ok(pgrp)), Some(Ok(pages))) = (f.get(2).map(|v| v.parse::<u32>()), f.get(21).map(|v| v.parse::<u64>())) {
            *rss.entry(pgrp).or_default() += pages * page;
        }
    }
    groups
        .iter()
        .filter_map(|(k, pid)| {
            let bytes = *rss.get(pid)?;
            Some((k.clone(), crate::drivers::Usage { cpu_percent: None, memory_mb: bytes as f64 / 1048576.0 }))
        })
        .collect()
}

#[cfg(not(target_os = "linux"))]
pub fn usage_of(_groups: &[(String, u32)]) -> Vec<(String, crate::drivers::Usage)> {
    vec![]
}

#[async_trait]
impl ProcessHost for LocalProcessHost {
    async fn spawn(&self, spec: ProcessSpec) -> Result<()> {
        self.stop(&spec.key).await?;
        let (stop_tx, stop_rx) = watch::channel(false);
        let shared = Arc::new(Mutex::new(Shared::default()));
        let key = spec.key.clone();
        let task = tokio::spawn(supervise(spec, stop_rx, shared.clone()));
        self.procs.lock().unwrap().insert(key, Supervised { stop_tx, task, shared });
        Ok(())
    }

    async fn stop(&self, key: &str) -> Result<()> {
        let entry = self.procs.lock().unwrap().remove(key);
        if let Some(sup) = entry {
            let _ = sup.stop_tx.send(true);
            // dá tempo de o encerramento limpo acontecer
            let _ = tokio::time::timeout(Duration::from_secs(15), sup.task).await;
        }
        Ok(())
    }

    async fn status(&self, key: &str) -> Result<RuntimeStatus> {
        let procs = self.procs.lock().unwrap();
        Ok(match procs.get(key) {
            None => RuntimeStatus::Stopped,
            Some(sup) => {
                let s = sup.shared.lock().unwrap();
                if s.crashloop {
                    RuntimeStatus::Crashloop { restarts: s.restarts }
                } else if s.pid.is_some() {
                    RuntimeStatus::Running { pid: s.pid }
                } else {
                    RuntimeStatus::Unknown { detail: "reiniciando".into() }
                }
            }
        })
    }
}

// ---------------------------------------------------------------------------
// Host via agente: encaminha para o `rustberth agent` (sessão interativa do Windows).
// ---------------------------------------------------------------------------

pub struct AgentProcessHost {
    base: String,
    token: String,
    http: reqwest::Client,
}

impl AgentProcessHost {
    pub fn new(cfg: &AgentConfig) -> Self {
        Self {
            base: format!("http://{}", cfg.listen),
            token: cfg.token.clone(),
            http: reqwest::Client::builder().timeout(Duration::from_secs(30)).build().unwrap(),
        }
    }

    async fn check(resp: reqwest::Response) -> Result<reqwest::Response> {
        if !resp.status().is_success() {
            bail!("agente respondeu {}: {}", resp.status(), resp.text().await.unwrap_or_default());
        }
        Ok(resp)
    }

    fn unreachable(e: reqwest::Error) -> anyhow::Error {
        anyhow::anyhow!(
            "agente desktop inacessível ({e}). O `rustberth agent` está rodando na sessão do usuário?"
        )
    }
}

#[async_trait]
impl ProcessHost for AgentProcessHost {
    async fn spawn(&self, spec: ProcessSpec) -> Result<()> {
        let r = self
            .http
            .post(format!("{}/spawn", self.base))
            .bearer_auth(&self.token)
            .json(&spec)
            .send()
            .await
            .map_err(Self::unreachable)?;
        Self::check(r).await?;
        Ok(())
    }

    async fn stop(&self, key: &str) -> Result<()> {
        let r = self
            .http
            .post(format!("{}/stop/{key}", self.base))
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(Self::unreachable)?;
        Self::check(r).await?;
        Ok(())
    }

    async fn status(&self, key: &str) -> Result<RuntimeStatus> {
        let r = match self.http.get(format!("{}/status/{key}", self.base)).bearer_auth(&self.token).send().await {
            Ok(r) => r,
            Err(e) => return Ok(RuntimeStatus::Unknown { detail: format!("agente offline: {e}") }),
        };
        let v: serde_json::Value = Self::check(r).await?.json().await?;
        Ok(match v.get("state").and_then(|s| s.as_str()) {
            Some("running") => RuntimeStatus::Running {
                pid: v.get("pid").and_then(|p| p.as_u64()).map(|p| p as u32),
            },
            Some("stopped") => RuntimeStatus::Stopped,
            Some("crashloop") => RuntimeStatus::Crashloop {
                restarts: v.get("restarts").and_then(|r| r.as_u64()).unwrap_or(0) as u32,
            },
            _ => RuntimeStatus::Unknown { detail: v.to_string() },
        })
    }
}
