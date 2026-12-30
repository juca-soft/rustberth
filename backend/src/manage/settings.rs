//! `rustberth config`: configuração do servidor sem abrir o painel.
//!
//! São três lugares, com uma lista só de chaves: o banco (as mesmas opções do painel, valem na
//! hora), o rustberth.toml (valem ao reiniciar o serviço) e os limites de cada projeto. As chaves
//! com segredo não estão na lista, então não há como mostrá-las.

use super::{local, slug, table, Api, Cx, Offline, Reply};
use crate::{config::Config, helper, svc};
use anyhow::{bail, Context, Result};
use serde_json::{json, Map, Value};
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Database,
    File,
}

struct Key {
    name: &'static str,
    place: Place,
    help: &'static str,
}

const fn db(name: &'static str, help: &'static str) -> Key {
    Key { name, place: Place::Database, help }
}
const fn file(name: &'static str, help: &'static str) -> Key {
    Key { name, place: Place::File, help }
}

const KEYS: &[Key] = &[
    db("server_name", "nome do servidor no painel"),
    db("public_url", "endereço do painel na internet, como https://painel.cliente.com"),
    db("preview_domain", "domínio base dos previews"),
    db("log_retention_days", "dias de logs guardados"),
    db("update_check", "avisar quando houver versão nova"),
    db("auto_update", "instalar versões novas sozinho"),
    db("auto_update_hour", "hora da atualização automática, de 0 a 23"),
    db("auto_backup", "fazer um backup por dia"),
    db("backup_keep", "quantos backups guardar"),
    file("listen", "endereço e porta do painel"),
    file("proxy_listen", "endereço e porta do proxy dos domínios"),
    file("port_range", "faixa de portas dos projetos, como 29110-29199"),
    file("keep_releases", "versões guardadas por projeto"),
    file("container.command", "comando do Docker ou do Podman"),
    file("update.repo", "repositório de onde vêm as versões novas"),
];

fn unknown(key: &str) -> anyhow::Error {
    let names: Vec<&str> = KEYS.iter().map(|k| k.name).collect();
    anyhow::anyhow!("não conheço a chave \"{key}\". As chaves são: {}, limits.<projeto>.cpu e limits.<projeto>.memory_mb", names.join(", "))
}

fn file_value(cfg: &Config, key: &str) -> Value {
    match key {
        "listen" => json!(cfg.listen),
        "proxy_listen" => json!(cfg.proxy_listen),
        "port_range" => json!(format!("{}-{}", cfg.port_range.0, cfg.port_range.1)),
        "keep_releases" => json!(cfg.keep_releases),
        "container.command" => json!(cfg.container.command.join(" ")),
        "update.repo" => json!(cfg.update.repo),
        _ => Value::Null,
    }
}

async fn stored(cx: &Cx) -> Result<Value> {
    match cx.api()?.get("/settings").await {
        Err(e) if e.is::<Offline>() => Ok(local::call(&cx.config_path, &["state"], local::Input::Nothing).await?["settings"].clone()),
        r => r,
    }
}

/// `limits.meu-app.cpu` → (projeto, campo da API).
fn limit_key(key: &str) -> Option<Result<(&str, &'static str)>> {
    let (project, field) = key.strip_prefix("limits.")?.rsplit_once('.')?;
    let field = match field {
        "cpu" => "cpu_limit",
        "memory_mb" => "memory_limit_mb",
        _ => return Some(Err(unknown(key))),
    };
    Some(slug(project).map(|p| (p, field)))
}

fn shown(v: &Value) -> String {
    match v {
        Value::Null => "(vazio)".into(),
        Value::Bool(b) => if *b { "sim" } else { "não" }.into(),
        Value::String(s) if s.is_empty() => "(vazio)".into(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

pub async fn list(cx: &Cx) -> Result<Reply> {
    let cfg = cx.cfg()?;
    let stored = stored(cx).await?;
    let all: Vec<Value> = KEYS
        .iter()
        .map(|k| {
            let value = if k.place == Place::File { file_value(&cfg, k.name) } else { stored[k.name].clone() };
            json!({ "key": k.name, "value": value, "help": k.help, "restart": k.place == Place::File })
        })
        .collect();
    let rows: Vec<Vec<String>> = all.iter().map(|k| vec![k["key"].as_str().unwrap().into(), shown(&k["value"]), k["help"].as_str().unwrap().into()]).collect();
    let text = format!("{}\n\nLimites de cada projeto: limits.<projeto>.cpu e limits.<projeto>.memory_mb", table(&rows));
    Ok(Reply::new(Value::Array(all), text))
}

pub async fn get(cx: &Cx, key: &str) -> Result<Reply> {
    let value = current(cx, key).await?;
    Ok(Reply::new(json!({ "key": key, "value": value }), shown(&value)))
}

async fn current(cx: &Cx, key: &str) -> Result<Value> {
    if let Some(l) = limit_key(key) {
        let (project, field) = l?;
        return Ok(cx.api()?.get(&format!("/projects/{project}")).await?[field].clone());
    }
    let k = KEYS.iter().find(|k| k.name == key).ok_or_else(|| unknown(key))?;
    Ok(match k.place {
        Place::File => file_value(&cx.cfg()?, key),
        Place::Database => stored(cx).await?[key].clone(),
    })
}

/// O texto digitado no tipo que a chave espera. Vazio limpa o valor.
fn parse(key: &str, text: &str) -> Result<Value> {
    let t = text.trim();
    let number = || t.parse::<u64>().map(|n| json!(n)).with_context(|| format!("{key} é um número inteiro"));
    Ok(match key {
        "update_check" | "auto_update" | "auto_backup" => match t.to_lowercase().as_str() {
            "sim" | "s" | "true" | "on" | "1" => json!(true),
            "não" | "nao" | "n" | "false" | "off" | "0" => json!(false),
            _ => bail!("{key} aceita sim ou não"),
        },
        "log_retention_days" | "auto_update_hour" | "backup_keep" | "keep_releases" => number()?,
        "public_url" | "preview_domain" if t.is_empty() => Value::Null,
        _ => json!(t),
    })
}

pub async fn set(cx: &Cx, key: &str, text: &str, restart: bool) -> Result<Reply> {
    helper::need_admin("config set")?;
    let before = current(cx, key).await?;
    if let Some(l) = limit_key(key) {
        let (project, field) = l?;
        return set_limit(cx, &cx.api()?, key, project, field, text, &before).await;
    }
    let place = KEYS.iter().find(|k| k.name == key).ok_or_else(|| unknown(key))?.place;
    let value = parse(key, text)?;
    // valida antes de perguntar: ninguém confirma algo que não vai dar certo
    let new_file = if place == Place::File {
        let raw = std::fs::read_to_string(&cx.config_path)?;
        Some(edit(&raw, key, &value)?)
    } else {
        None
    };
    if shown(&before) == shown(&value) {
        return Ok(Reply::new(json!({ "key": key, "before": before, "value": before, "restart": false }), format!("{key} já é {}", shown(&before))));
    }
    let mut effect = format!("{key}: {} → {}.", shown(&before), shown(&value));
    if place == Place::File {
        effect += if restart { " O serviço reinicia agora: painel, domínios e processos nativos param por alguns segundos." } else { " Vale depois de reiniciar o serviço." };
    }
    if key == "listen" && !crate::config::is_loopback(value.as_str().unwrap_or("")) {
        effect += " ATENÇÃO: o painel passa a ser alcançado por outras máquinas, sem HTTPS.";
    }
    cx.confirm(&effect)?;

    if let Some(new) = new_file {
        write_config(&cx.config_path, &new)?;
        if restart && svc::state().installed {
            tokio::task::spawn_blocking(|| svc::control(svc::Action::Restart)).await??;
        }
    } else {
        let changes = Value::Object(Map::from_iter([(key.to_string(), value.clone())]));
        match cx.api()?.put("/settings", changes.clone()).await {
            Err(e) if e.is::<Offline>() => local::call(&cx.config_path, &["set"], local::Input::Json(changes)).await?,
            r => r?,
        };
    }
    let after = current(cx, key).await?;
    let pending = place == Place::File && !restart;
    let mut said = format!("✓ {key}: {} → {}", shown(&before), shown(&after));
    if pending {
        said += "\n  Para valer agora: rustberth service restart";
    }
    Ok(Reply::new(json!({ "key": key, "before": before, "value": after, "restart": pending }), said))
}

async fn set_limit(cx: &Cx, api: &Api, key: &str, project: &str, field: &str, text: &str, before: &Value) -> Result<Reply> {
    let t = text.trim().replace(',', ".");
    let value = match (t.as_str(), field) {
        ("" | "0", _) => Value::Null,
        (t, "cpu_limit") => json!(t.parse::<f64>().context("o limite de CPU é um número de núcleos, como 0.5")?),
        (t, _) => json!(t.parse::<i64>().context("o limite de memória é um número inteiro de MB")?),
    };
    cx.confirm(&format!("{key}: {} → {}. Vale no próximo deploy ou reinício de {project}.", shown(before), shown(&value)))?;
    let mut p = api.get(&format!("/projects/{project}")).await?;
    p[field] = value;
    let after = api.put(&format!("/projects/{project}"), p).await?[field].clone();
    Ok(Reply::new(json!({ "key": key, "before": before, "value": after, "restart": false }), format!("✓ {key}: {} → {}", shown(before), shown(&after))))
}

/// Troca uma chave do rustberth.toml, mantendo comentários e ordem, e confere o resultado.
fn edit(raw: &str, key: &str, value: &Value) -> Result<String> {
    use toml_edit::{value as item, Array, DocumentMut};
    let mut doc: DocumentMut = raw.parse().context("rustberth.toml inválido")?;
    let text = value.as_str().unwrap_or("");
    match key {
        "listen" | "proxy_listen" => {
            text.parse::<std::net::SocketAddr>().with_context(|| format!("{key} deve ser um endereço com porta, como 127.0.0.1:29100"))?;
            doc[key] = item(text);
        }
        "port_range" => {
            let ports = text.split_once('-').and_then(|(a, b)| Some((a.trim().parse::<u16>().ok()?, b.trim().parse::<u16>().ok()?)));
            let (a, b) = ports.context("port_range deve ser como 29110-29199")?;
            doc[key] = item(Array::from_iter([i64::from(a), i64::from(b)]));
        }
        "keep_releases" => doc[key] = item(value.as_i64().context("keep_releases é um número inteiro")?),
        "container.command" => {
            if text.is_empty() {
                bail!("container.command não pode ficar vazio");
            }
            doc["container"]["command"] = item(Array::from_iter(text.split_whitespace()));
        }
        "update.repo" => {
            let ok = text.split('/').count() == 2 && text.split('/').all(|p| !p.trim_matches('.').is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)));
            if !ok {
                bail!("update.repo deve ser como dono/repositorio");
            }
            doc["update"]["repo"] = item(text);
        }
        _ => return Err(unknown(key)),
    }
    let new = doc.to_string();
    check(&toml::from_str(&new).context("o resultado não é um rustberth.toml válido")?)?;
    Ok(new)
}

/// Regras entre as chaves.
pub fn check(c: &Config) -> Result<()> {
    let port = |a: &str| a.rsplit(':').next().and_then(|p| p.parse::<u16>().ok()).unwrap_or(0);
    let (panel, proxy, agent) = (port(&c.listen), port(&c.proxy_listen), port(&c.agent.listen));
    let (a, b) = c.port_range;
    if panel == 0 || proxy == 0 {
        bail!("a porta deve ficar entre 1 e 65535");
    }
    if panel == proxy || panel == agent || proxy == agent {
        bail!("o painel, o proxy e o agente ({agent}) precisam de portas diferentes");
    }
    if a < 1024 || a >= b {
        bail!("port_range deve começar em 1024 ou mais e terminar depois do começo");
    }
    if [panel, proxy, agent].iter().any(|p| (a..=b).contains(p)) {
        bail!("port_range não pode incluir as portas do painel, do proxy ou do agente");
    }
    if !(1..=100).contains(&c.keep_releases) {
        bail!("keep_releases deve ficar entre 1 e 100");
    }
    Ok(())
}

/// Troca o arquivo de uma vez, com o mesmo dono e as mesmas permissões: ele guarda o token.
pub fn write_config(path: &Path, text: &str) -> Result<()> {
    use std::io::Write;
    let tmp = path.with_extension("toml.novo");
    let _ = std::fs::remove_file(&tmp);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(&tmp).with_context(|| format!("gravando {}", tmp.display()))?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    #[cfg(unix)]
    if let Ok(m) = std::fs::metadata(path) {
        use std::os::unix::fs::MetadataExt;
        std::os::unix::fs::chown(&tmp, Some(m.uid()), Some(m.gid()))?;
        std::fs::set_permissions(&tmp, m.permissions())?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> String {
        crate::config::template(Path::new("/tmp/x"))
    }

    #[test]
    fn edita_sem_perder_comentarios() {
        let raw = sample();
        let new = edit(&raw, "listen", &json!("0.0.0.0:8080")).unwrap();
        assert!(new.contains("listen = \"0.0.0.0:8080\"") && new.contains("# O GitHub é conectado pelo painel"));
        let new = edit(&new, "update.repo", &json!("eu/fork")).unwrap();
        let new = edit(&new, "port_range", &json!("30000-30100")).unwrap();
        let c: Config = toml::from_str(&edit(&new, "container.command", &json!("podman")).unwrap()).unwrap();
        assert_eq!((c.listen.as_str(), c.update.repo.as_str(), c.port_range), ("0.0.0.0:8080", "eu/fork", (30000, 30100)));
        assert_eq!(c.container.command, ["podman"]);
    }

    #[test]
    fn recusa_valor_ruim() {
        let raw = sample();
        for (k, v) in [
            ("listen", "29100"),
            ("listen", "127.0.0.1:0"),
            ("listen", "127.0.0.1:29102"),
            ("listen", "127.0.0.1:29150"),
            ("port_range", "200-100"),
            ("port_range", "29000-29199"),
            ("container.command", ""),
            ("update.repo", "../x"),
            ("auth.admin_token", "x"),
        ] {
            assert!(edit(&raw, k, &json!(v)).is_err(), "{k}={v}");
        }
        assert!(edit(&raw, "keep_releases", &json!(0)).is_err());
        assert!(parse("auto_update", "talvez").is_err() && parse("backup_keep", "-1").is_err());
        assert_eq!(parse("auto_update", "Sim").unwrap(), json!(true));
    }

    #[test]
    fn segredo_nao_esta_na_lista() {
        for ruim in ["token", "secret", "password", "admin"] {
            assert!(!KEYS.iter().any(|k| k.name.contains(ruim)));
        }
        assert!(matches!(limit_key("limits.meu-app.cpu"), Some(Ok(("meu-app", "cpu_limit")))));
        assert!(limit_key("limits.../x.cpu").unwrap().is_err() && limit_key("limits.app.token").unwrap().is_err());
    }
}
