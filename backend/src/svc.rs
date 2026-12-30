//! O serviço do RustBerth: estado, controle e, quando ele para, o motivo.

use crate::{config::Config, system};
use anyhow::{bail, Result};
use serde::Serialize;

#[cfg(unix)]
pub const UNIT: &str = "rustberth.service";

#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct ServiceState {
    pub installed: bool,
    pub active: bool,
    /// Inicia com o sistema.
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Start,
    Stop,
    Restart,
}

#[cfg(unix)]
pub fn state() -> ServiceState {
    let out = std::process::Command::new("systemctl").args(["show", UNIT, "-p", "LoadState,ActiveState,UnitFileState"]).output();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    parse_show(&text)
}

#[cfg_attr(windows, allow(dead_code))]
fn parse_show(text: &str) -> ServiceState {
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=')).unwrap_or("");
    ServiceState { installed: get("LoadState") == "loaded", active: get("ActiveState") == "active", enabled: get("UnitFileState") == "enabled" }
}

#[cfg(windows)]
pub fn state() -> ServiceState {
    match crate::service::running() {
        // criado sempre com início automático
        Some(active) => ServiceState { installed: true, active, enabled: true },
        None => ServiceState::default(),
    }
}

pub fn control(action: Action) -> Result<()> {
    if !state().installed {
        bail!("o serviço do RustBerth não está instalado. Rode o setup");
    }
    #[cfg(unix)]
    {
        let verb = match action {
            Action::Start => "start",
            Action::Stop => "stop",
            Action::Restart => "restart",
        };
        let out = std::process::Command::new("systemctl").args([verb, UNIT]).output()?;
        if !out.status.success() {
            bail!("o systemd recusou: {}", String::from_utf8_lossy(&out.stderr).trim());
        }
        Ok(())
    }
    #[cfg(windows)]
    {
        if matches!(action, Action::Stop | Action::Restart) {
            crate::service::stop()?;
        }
        if matches!(action, Action::Start | Action::Restart) {
            crate::service::start()?;
        }
        Ok(())
    }
}

/// Últimas linhas do log do próprio RustBerth.
pub fn own_log(cfg: Option<&Config>, lines: usize) -> Vec<String> {
    #[cfg(unix)]
    {
        let _ = cfg;
        let n = lines.to_string();
        let out = std::process::Command::new("journalctl").args(["-u", UNIT, "-n", &n, "-o", "short-iso", "--no-pager", "-q"]).output();
        out.map(|o| String::from_utf8_lossy(&o.stdout).lines().map(str::to_owned).collect()).unwrap_or_default()
    }
    #[cfg(windows)]
    {
        let Some(path) = cfg.map(|c| c.data_dir.join("logs").join("rustberth.log")) else { return vec![] };
        let text = std::fs::read(path).map(|b| String::from_utf8_lossy(&b).to_string()).unwrap_or_default();
        let all: Vec<&str> = text.lines().collect();
        all[all.len().saturating_sub(lines)..].iter().map(|l| l.to_string()).collect()
    }
}

/// Por que o painel está fora do ar, em uma frase.
pub fn failure_reason(cfg: Option<&Config>) -> Option<String> {
    if let Some(c) = cfg {
        // a causa mais comum, e a única que dá para ver sem log
        let port = system::port_check("porta", &c.listen, "listen", "", true);
        if !port.ok {
            return Some(port.detail);
        }
    }
    pick_error(&own_log(cfg, 40))
}

/// A última linha de erro. `erro: ...` é o que encerrou o processo; até a 0.3.1 era `Error: ...`.
fn pick_error(lines: &[String]) -> Option<String> {
    let line = lines.iter().rev().find(|l| [" erro: ", "Error: ", " ERROR "].iter().any(|m| l.contains(m)))?;
    let text = line.split_once(" erro: ").or_else(|| line.split_once("Error: ")).or_else(|| line.split_once(" ERROR ")).map_or(line.as_str(), |(_, m)| m);
    Some(text.trim().trim_start_matches("rustberth: ").chars().take(300).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estado_do_systemd() {
        let s = parse_show("LoadState=loaded\nActiveState=failed\nUnitFileState=enabled\n");
        assert!(s.installed && !s.active && s.enabled);
        assert!(!parse_show("LoadState=not-found\nActiveState=inactive\nUnitFileState=\n").installed);
        assert!(!parse_show("").installed);
    }

    #[test]
    fn motivo_da_parada() {
        let log = ["2026-12-30T10:00:00 srv rustberth[1]: Error: a porta de 127.0.0.1:29100 já está em uso", "2026-12-30T10:00:00 srv systemd[1]: rustberth.service: Failed"];
        let log: Vec<String> = log.iter().map(|l| l.to_string()).collect();
        assert_eq!(pick_error(&log).unwrap(), "a porta de 127.0.0.1:29100 já está em uso");
        assert_eq!(pick_error(&["tudo bem".into()]), None);
    }
}
