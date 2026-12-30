//! `rustberth status` e `rustberth doctor`.

use super::{local, table, when, Cx, Reply, EXIT_DOWN};
use crate::{config::Config, svc, system, toolchains, updates};
use anyhow::Result;
use serde_json::{json, Value};

/// Estado geral: `ok`, `attention` (algo pede cuidado) ou `down` (algo essencial parou).
pub async fn collect(cx: &Cx) -> Value {
    let service = tokio::task::spawn_blocking(svc::state).await.unwrap_or_default();
    let (cfg, config_error) = match cx.cfg() {
        Ok(c) => (Some(c), None),
        Err(e) => (None, Some(format!("{e:#}"))),
    };
    let url = cfg.as_ref().map_or_else(|| "http://127.0.0.1:29100".to_string(), Config::local_url);
    let version = tokio::task::spawn_blocking({
        let url = url.clone();
        move || system::panel_version(&url)
    })
    .await
    .unwrap_or_default();
    let panel_ok = version.is_some();
    let mut down: Vec<String> = vec![];
    let mut attention: Vec<String> = vec![];

    let reason = if panel_ok {
        None
    } else {
        let c = cfg.clone();
        // um rustberth.toml inválido também derruba o serviço
        let broken = config_error.clone().filter(|_| !cx.denied() && cx.config_path.exists());
        match broken {
            Some(b) => Some(b),
            None => tokio::task::spawn_blocking(move || svc::failure_reason(c.as_ref())).await.ok().flatten(),
        }
    };
    if service.installed && !service.active {
        down.push("o serviço está parado".into());
    }
    if !panel_ok {
        down.push(match &reason {
            Some(r) => format!("o painel não responde em {url}: {r}"),
            None => format!("o painel não responde em {url}"),
        });
    }

    let mut out = json!({
        "version": version.as_deref().unwrap_or(updates::CURRENT),
        "service": service,
        "panel": { "ok": panel_ok, "url": url, "reason": reason },
        "limited": cx.denied(),
    });

    if let Some(cfg) = cfg {
        let live = match (panel_ok, super::Api::new(&cfg)) {
            (true, Ok(api)) => api.get("/system/overview").await.map_err(|e| attention.push(format!("{e:#}"))).ok(),
            _ => None,
        };
        let data = match live {
            Some(v) => v,
            None => local::call(&cx.config_path, &["state"], local::Input::Nothing).await.unwrap_or_else(|e| {
                attention.push(format!("não consegui ler o banco: {e:#}"));
                Value::Null
            }),
        };
        let proxy = cfg.proxy_listen.clone();
        let engine = cfg.container.command.clone();
        let (proxy_ok, docker) = tokio::task::spawn_blocking(move || (system::proxy_running(&proxy), system::engine_version(&engine))).await.unwrap_or_default();
        if !proxy_ok {
            down.push(format!("o proxy dos domínios não responde em {}", cfg.proxy_listen));
        }
        // quem não está no grupo docker não o enxerga; o serviço, sim
        let docker = data["docker"].as_str().map(str::to_owned).or(docker);
        let projects = data["projects"].as_array().cloned().unwrap_or_default();
        let running = |p: &&Value| p["desired"] == "running";
        if docker.is_none() {
            let blocked = projects.iter().filter(running).filter(|p| p["driver"] == "container").count();
            if blocked > 0 {
                down.push(format!("o Docker não respondeu, e {blocked} projeto(s) no ar dependem dele"));
            } else {
                attention.push("o Docker não respondeu".into());
            }
        }
        for p in projects.iter().filter(running) {
            if matches!(p["state"].as_str(), Some("stopped" | "crashloop")) {
                attention.push(format!("{} deveria estar no ar e está parado", p["slug"].as_str().unwrap_or("?")));
            }
            if p["last_deploy"]["status"] == "failed" {
                attention.push(format!("o último deploy de {} falhou", p["slug"].as_str().unwrap_or("?")));
            }
        }
        let mut tools = vec![];
        for (t, v) in toolchains::TOOLS.iter().zip(futures::future::join_all(toolchains::TOOLS.iter().map(|t| toolchains::version_in_use(t.id))).await) {
            tools.push(json!({ "id": t.id, "name": t.name, "version": v }));
        }
        let machine = if data["machine"].is_object() { data["machine"].clone() } else { crate::metrics::once(cfg.data_dir.clone()).await };
        out["proxy"] = json!({ "ok": proxy_ok, "listen": cfg.proxy_listen });
        out["docker"] = json!({ "ok": docker.is_some(), "version": docker });
        out["toolchains"] = json!(tools);
        out["machine"] = machine;
        for k in ["projects", "deployments", "settings", "first_access", "github", "cloudflare", "update"] {
            out[k] = data[k].clone();
        }
        if out["update"]["available"] == true {
            attention.push(format!("há uma versão nova: {}", out["update"]["latest"]["version"].as_str().unwrap_or("?")));
        }
    }
    let level = if !down.is_empty() { "down" } else if !attention.is_empty() { "attention" } else { "ok" };
    out["level"] = level.into();
    out["problems"] = json!(down.into_iter().chain(attention).collect::<Vec<_>>());
    out
}

pub async fn status(cx: &Cx) -> Result<Reply> {
    let v = collect(cx).await;
    let code = if v["level"] == "down" { EXIT_DOWN } else { 0 };
    Ok(Reply { text: render(&v), data: v, code })
}

pub fn project_state(p: &Value) -> &'static str {
    match (p["state"].as_str(), p["desired"].as_str(), p["deployed"].as_bool()) {
        (_, _, Some(false)) => "sem deploy",
        (Some("running"), ..) => "no ar",
        (Some("crashloop"), ..) => "caindo",
        (_, Some("stopped"), _) => "parado",
        (Some("stopped"), ..) => "parado",
        _ => "não verificado",
    }
}

pub fn deploy_state(s: &str) -> &str {
    match s {
        "queued" => "na fila",
        "fetching" => "baixando",
        "building" => "em build",
        "starting" => "subindo",
        "ready" => "publicado",
        "failed" => "falhou",
        "cancelled" => "cancelado",
        "superseded" => "substituído",
        other => other,
    }
}

fn render(v: &Value) -> String {
    let s = |x: &Value| x.as_str().unwrap_or("").to_string();
    let mark = |ok: bool| if ok { "✓" } else { "✗" };
    let mut o = format!(
        "\nRustBerth {}: {}\n\n",
        s(&v["version"]),
        match v["level"].as_str() {
            Some("ok") => "tudo no ar",
            Some("attention") => "no ar, com avisos",
            _ => "parado",
        }
    );
    let svc = &v["service"];
    let state = if svc["active"] == true { "ativo" } else if svc["installed"] == true { "parado" } else { "não instalado" };
    let mut rows = vec![
        vec![if svc["installed"] == false { "·" } else { mark(svc["active"] == true) }.to_string(), "Serviço".into(), state.into()],
        vec![mark(v["panel"]["ok"] == true).into(), "Painel".into(), s(&v["panel"]["url"])],
    ];
    if v["limited"] == true {
        o += &table(&rows);
        o += &format!("\n\nPara ver projetos, Docker e uso da máquina: {}\n", crate::helper::admin_hint());
        return o;
    }
    rows.push(vec![mark(v["proxy"]["ok"] == true).into(), "Proxy".into(), s(&v["proxy"]["listen"])]);
    rows.push(vec![mark(v["docker"]["ok"] == true).into(), "Docker".into(), v["docker"]["version"].as_str().unwrap_or("não respondeu").into()]);
    let tools: Vec<String> =
        v["toolchains"].as_array().into_iter().flatten().filter_map(|t| Some(format!("{} {}", t["name"].as_str()?, t["version"].as_str()?))).collect();
    rows.push(vec!["·".into(), "Ferramentas".into(), if tools.is_empty() { "nenhuma".into() } else { tools.join(", ") }]);
    let m = &v["machine"];
    let gb = |x: &Value| x.as_f64().unwrap_or(0.0) / 1e9;
    rows.push(vec![
        "·".into(),
        "Máquina".into(),
        format!(
            "CPU {:.0}%, memória {:.1} de {:.1} GB, disco {:.0} de {:.0} GB",
            m["cpu"].as_f64().unwrap_or(0.0), gb(&m["mem_used"]), gb(&m["mem_total"]), gb(&m["disk_used"]), gb(&m["disk_total"])
        ),
    ]);
    o += &table(&rows);
    o += "\n\nProjetos\n";
    o += &projects_table(v["projects"].as_array().map_or(&[], Vec::as_slice));
    let problems: Vec<String> = v["problems"].as_array().into_iter().flatten().map(|p| format!("  • {}", s(p))).collect();
    if !problems.is_empty() {
        o += &format!("\n\nPrecisa de atenção\n{}", problems.join("\n"));
    }
    o + "\n"
}

pub fn projects_table(list: &[Value]) -> String {
    if list.is_empty() {
        return "  nenhum ainda".into();
    }
    let rows: Vec<Vec<String>> = list
        .iter()
        .map(|p| {
            let d = &p["last_deploy"];
            let last = d["status"].as_str().map_or_else(|| "—".to_string(), |st| format!("{} em {}", deploy_state(st), when(d["at"].as_str().unwrap_or(""))));
            vec![p["slug"].as_str().unwrap_or("").into(), project_state(p).into(), last, p["url"].as_str().unwrap_or("").into()]
        })
        .collect();
    table(&rows)
}

pub async fn doctor(cx: &Cx) -> Result<Reply> {
    let cfg = cx.cfg().ok();
    let c = cfg.clone();
    let mut checks = tokio::task::spawn_blocking(move || system::doctor(c.as_ref())).await?;
    if cfg.is_some() {
        if let Ok(v) = local::call(&cx.config_path, &["state"], local::Input::Nothing).await {
            let mut hosts: Vec<String> = v["domains"].as_array().into_iter().flatten().filter_map(|h| h.as_str().map(str::to_owned)).collect();
            hosts.extend(v["settings"]["public_url"].as_str().and_then(|u| u.strip_prefix("https://")).map(str::to_owned));
            checks.extend(system::certificate_checks(hosts).await);
        }
    }
    let code = if checks.iter().any(|c| c.required && !c.ok) { EXIT_DOWN } else { 0 };
    Ok(Reply { data: serde_json::to_value(&checks)?, text: system::doctor_text(&checks), code })
}
