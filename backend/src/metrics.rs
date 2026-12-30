//! Uso da máquina: valores de agora e a última hora, em memória.

use serde::Serialize;
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
use sysinfo::{Disks, System};

const EVERY: Duration = Duration::from_secs(10);
const KEEP: usize = 360;

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Sample {
    /// Segundos desde 1970.
    pub t: i64,
    pub cpu: f32,
    /// Memória em uso, em %.
    pub mem: f32,
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct Metrics {
    pub hostname: String,
    pub cores: usize,
    pub cpu: f32,
    pub mem_used: u64,
    pub mem_total: u64,
    pub disk_used: u64,
    pub disk_total: u64,
    /// Segundos desde que a máquina ligou.
    pub uptime: u64,
    pub history: VecDeque<Sample>,
}

#[derive(Default)]
pub struct Sampler(Mutex<Metrics>);

/// Uma leitura avulsa, para quando o serviço está parado.
pub async fn once(dir: PathBuf) -> serde_json::Value {
    let read = tokio::task::spawn_blocking(move || {
        let mut sys = System::new().ok()?;
        sys.refresh_cpu_usage();
        std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
        let s = Sampler::default();
        s.sample(&mut sys, &dir);
        let mut v = serde_json::to_value(s.snapshot()).ok()?;
        v["history"] = serde_json::Value::Null;
        Some(v)
    });
    read.await.ok().flatten().unwrap_or_default()
}

impl Sampler {
    pub fn snapshot(&self) -> Metrics {
        self.0.lock().unwrap().clone()
    }

    pub async fn run(self: Arc<Self>, data_dir: PathBuf) {
        let mut sys = match System::new() {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!("sem métricas do servidor: {e}");
                return;
            }
        };
        sys.refresh_cpu_usage();
        // a CPU é a diferença entre duas leituras
        tokio::time::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL).await;
        loop {
            let (dir, me) = (data_dir.clone(), self.clone());
            sys = match tokio::task::spawn_blocking(move || {
                me.sample(&mut sys, &dir);
                sys
            })
            .await
            {
                Ok(s) => s,
                Err(_) => return,
            };
            tokio::time::sleep(EVERY).await;
        }
    }

    fn sample(&self, sys: &mut System, dir: &std::path::Path) {
        sys.refresh_cpu_usage();
        sys.refresh_memory();
        let disks = Disks::new_with_refreshed_list();
        // o disco dos dados é o do ponto de montagem mais específico
        let disk = disks.iter().flat_map(|d| d.iter()).filter(|d| dir.starts_with(d.mount_point())).max_by_key(|d| d.mount_point().as_os_str().len());
        let (cpu, used, total) = (sys.global_cpu_usage(), sys.used_memory(), sys.total_memory());
        let mut m = self.0.lock().unwrap();
        if m.hostname.is_empty() {
            m.hostname = System::host_name().unwrap_or_default();
        }
        m.cores = sys.cpus().len();
        (m.cpu, m.mem_used, m.mem_total, m.uptime) = (cpu, used, total, System::uptime().unwrap_or_default());
        if let Some(d) = disk {
            (m.disk_total, m.disk_used) = (d.total_space(), d.total_space().saturating_sub(d.available_space()));
        }
        let mem = if total == 0 { 0.0 } else { used as f32 / total as f32 * 100.0 };
        m.history.push_back(Sample { t: chrono::Utc::now().timestamp(), cpu, mem });
        while m.history.len() > KEEP {
            m.history.pop_front();
        }
    }
}
