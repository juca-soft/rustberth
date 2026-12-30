//! Projetos, deploy, promoção e rollback.

use super::{slug, status, table, when, Api, Cx, Reply};
use anyhow::{bail, Context, Result};
use futures::StreamExt;
use serde_json::{json, Value};

pub async fn projects(cx: &Cx, project: Option<&str>) -> Result<Reply> {
    let Some(project) = project else {
        let v = status::collect(cx).await;
        if v["limited"] == true {
            cx.cfg()?;
        }
        let list = v["projects"].clone();
        let text = status::projects_table(list.as_array().map_or(&[], Vec::as_slice));
        return Ok(Reply::new(list, text));
    };
    let api = cx.api()?;
    let p = api.get(&format!("/projects/{}", slug(project)?)).await?;
    let deps = api.get(&format!("/projects/{project}/deployments")).await?;
    let rows: Vec<Vec<String>> = deps
        .as_array()
        .into_iter()
        .flatten()
        .take(20)
        .map(|d| {
            let s = |k: &str| d[k].as_str().unwrap_or("").to_string();
            let active = if d["id"] == p["active_deployment_id"] { "← no ar" } else { "" };
            let env = if d["environment"] == "preview" { format!("preview {}", s("branch")) } else { "produção".into() };
            let msg: String = s("commit_message").lines().next().unwrap_or("").chars().take(50).collect();
            vec![s("id"), status::deploy_state(&s("status")).into(), env, when(&s("created_at")), msg, active.into()]
        })
        .collect();
    let text = format!("{}\n\n{}", p["name"].as_str().unwrap_or(project), if rows.is_empty() { "  nenhum deploy ainda".into() } else { table(&rows) });
    Ok(Reply::new(json!({ "project": p, "deployments": deps }), text))
}

pub async fn deploy(cx: &Cx, project: &str, git_ref: Option<&str>, wait: bool) -> Result<Reply> {
    let api = cx.api()?;
    let d = api.post(&format!("/projects/{}/deploy", slug(project)?), json!({ "ref": git_ref, "trigger": "cli" })).await?;
    follow(cx, &api, d, wait).await
}

async fn list(api: &Api, project: &str) -> Result<Vec<Value>> {
    Ok(api.get(&format!("/projects/{}/deployments", slug(project)?)).await?.as_array().cloned().unwrap_or_default())
}

/// O deploy pedido precisa ser deste projeto. Aceita o começo do id.
fn pick(list: &[Value], id: &str) -> Result<Value> {
    let found: Vec<&Value> = list.iter().filter(|d| d["id"].as_str().is_some_and(|x| x.starts_with(id))).collect();
    match found.as_slice() {
        [one] => Ok((*one).clone()),
        [] => bail!("este projeto não tem o deploy {id}. Veja os ids com `rustberth projects <projeto>`"),
        _ => bail!("mais de um deploy começa com {id}: escreva mais letras"),
    }
}

/// Leva um preview para a produção: o informado ou o último que ficou pronto.
pub async fn promote(cx: &Cx, project: &str, deploy: Option<&str>, wait: bool) -> Result<Reply> {
    let api = cx.api()?;
    let all = list(&api, project).await?;
    let target = match deploy {
        Some(id) => pick(&all, id)?,
        None => all.iter().find(|d| d["environment"] == "preview" && d["status"] == "ready").cloned().context("este projeto não tem nenhum preview pronto")?,
    };
    let branch = target["branch"].as_str().unwrap_or("?").to_string();
    cx.confirm(&format!("O commit do preview {branch} vai para a produção de {project}. O build é refeito com as variáveis de produção."))?;
    let d = api.post(&format!("/deployments/{}/promote", target["id"].as_str().unwrap_or("")), json!({})).await?;
    follow(cx, &api, d, wait).await
}

/// Volta a produção para uma versão anterior: a informada ou a que estava no ar antes da atual.
pub async fn rollback(cx: &Cx, project: &str, deploy: Option<&str>) -> Result<Reply> {
    let api = cx.api()?;
    let p = api.get(&format!("/projects/{}", slug(project)?)).await?;
    let all = list(&api, project).await?;
    let target = match deploy {
        Some(id) => pick(&all, id)?,
        None => previous(&all, &p["active_deployment_id"]).context("não há versão anterior guardada para voltar")?,
    };
    let at = when(target["created_at"].as_str().unwrap_or(""));
    cx.confirm(&format!("A produção de {project} volta para a versão de {at}. A versão atual sai do ar."))?;
    let d = api.post(&format!("/deployments/{}/rollback", target["id"].as_str().unwrap_or("")), json!({})).await?;
    Ok(Reply::new(d, format!("✓ {project} voltou para a versão de {at}")))
}

/// A versão de produção mais recente, antes da atual, que chegou a ficar no ar.
fn previous(all: &[Value], active: &Value) -> Option<Value> {
    let production = all.iter().filter(|d| d["environment"] == "production");
    let older = production.skip_while(|d| d["id"] != *active).skip(1);
    older.into_iter().find(|d| matches!(d["status"].as_str(), Some("ready" | "superseded"))).cloned()
}

/// Mostra o log até o fim. O código de saída diz se o deploy ficou no ar.
async fn follow(cx: &Cx, api: &Api, dep: Value, wait: bool) -> Result<Reply> {
    let id = dep["id"].as_str().context("resposta sem id")?.to_string();
    if !wait {
        return Ok(Reply::new(dep, format!("deploy {id} na fila")));
    }
    cx.out.event(&format!("deploy {id} na fila — acompanhando os logs:\n"), json!({ "deployment": id }));
    let mut stream = api.send(reqwest::Method::GET, &format!("/deployments/{id}/logs"), None).await?.bytes_stream();
    let mut buf = vec![];
    while let Some(chunk) = stream.next().await {
        buf.extend_from_slice(&chunk?);
        // por linha inteira: um pedaço pode cortar um acento no meio
        while let Some(i) = buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = buf.drain(..=i).collect();
            if let Some(data) = String::from_utf8_lossy(&line).trim_end().strip_prefix("data: ") {
                if data != "[fim]" {
                    cx.out.event(data, json!({ "line": data }));
                }
            }
        }
    }
    let end = api.get(&format!("/deployments/{id}")).await?;
    match end["status"].as_str() {
        Some("ready") => Ok(Reply::new(end, "\n✓ no ar")),
        other => {
            let why = end["error"].as_str().map_or_else(String::new, |e| format!(": {e}"));
            let text = format!("\n✗ o deploy terminou como \"{}\"{why}", status::deploy_state(other.unwrap_or("?")));
            Ok(Reply { data: end, text, code: 1 })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versao_anterior_e_id_curto() {
        let d = |id: &str, env: &str, st: &str| json!({ "id": id, "environment": env, "status": st });
        let all = [d("e5", "production", "failed"), d("d4", "production", "ready"), d("c3", "preview", "ready"), d("b2", "production", "failed"), d("a1", "production", "superseded")];
        assert_eq!(previous(&all, &json!("d4")).unwrap()["id"], "a1");
        assert!(previous(&all, &json!("a1")).is_none());
        assert_eq!(pick(&all, "c").unwrap()["id"], "c3");
        assert!(pick(&all, "z").is_err() && pick(&all, "").is_err());
    }
}
