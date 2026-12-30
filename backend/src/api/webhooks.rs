use crate::{
    error::{ApiError, ApiResult},
    github::{verify_signature, PullRequestEvent, PushEvent},
    repo,
    state::AppState,
};
use axum::{body::Bytes, extract::State, http::HeaderMap, Json};
use serde_json::{json, Value};

/// POST /webhooks/github — pública; exige HMAC válido.
pub async fn github(State(st): State<AppState>, headers: HeaderMap, body: Bytes) -> ApiResult<Json<Value>> {
    let get = |n: &str| headers.get(n).and_then(|v| v.to_str().ok());
    let secrets = st.github.webhook_secrets().await?;
    if secrets.is_empty() {
        return Err(ApiError::NotFound);
    }
    if !secrets.iter().any(|s| verify_signature(s, &body, get("x-hub-signature-256"))) {
        return Err(ApiError::Unauthorized);
    }

    // O GitHub reenvia a mesma entrega quando não recebe resposta a tempo.
    let delivery = get("x-github-delivery").map(str::to_owned);
    if let Some(id) = &delivery {
        if !repo::claim_delivery(&st.db, id).await? {
            return Ok(Json(json!({ "ok": true, "ignored": "entrega repetida" })));
        }
    }
    let result = handle(&st, get("x-github-event").unwrap_or(""), &body).await;
    if let (Err(_), Some(id)) = (&result, &delivery) {
        let _ = repo::release_delivery(&st.db, id).await;
    }
    result.map(Json)
}

fn ignored(why: &str) -> ApiResult<Value> {
    Ok(json!({ "ok": true, "ignored": why }))
}

fn parse<T: serde::de::DeserializeOwned>(body: &[u8]) -> ApiResult<T> {
    serde_json::from_slice(body).map_err(|e| ApiError::BadRequest(e.to_string()))
}

async fn handle(st: &AppState, event: &str, body: &[u8]) -> ApiResult<Value> {
    let mut started = vec![];
    let mut closed = vec![];
    match event {
        "ping" => return Ok(json!({ "ok": true, "pong": true })),
        "push" => {
            let ev: PushEvent = parse(body)?;
            let Some(branch) = ev.branch() else { return ignored("não é branch") };
            for p in repo::projects_for_repo(&st.db, &ev.repository.full_name).await? {
                if ev.deleted == Some(true) {
                    close(st, &p, branch, "a branch foi apagada", &mut closed).await?;
                } else if let Some(d) = st.deployer.on_push(&p, branch, &ev.after).await? {
                    started.push(json!({ "project": p.slug, "deployment": d.id }));
                }
            }
        }
        "pull_request" => {
            let ev: PullRequestEvent = parse(body)?;
            if ev.from_fork() {
                // publicar um fork rodaria código de terceiros no servidor, com as variáveis do projeto
                return ignored("PR de outro repositório");
            }
            let head = &ev.pull_request.head;
            for p in repo::projects_for_repo(&st.db, &ev.repository.full_name).await? {
                match ev.action.as_str() {
                    "opened" | "reopened" | "synchronize" => {
                        if let Some(d) = st.deployer.on_pull_request(&p, &head.branch, &head.sha, ev.number).await? {
                            started.push(json!({ "project": p.slug, "deployment": d.id }));
                        }
                    }
                    "closed" => close(st, &p, &head.branch, "o PR foi fechado", &mut closed).await?,
                    _ => {}
                }
            }
        }
        "installation" | "installation_repositories" => st.github.forget(),
        other => return ignored(&format!("evento {other}")),
    }
    Ok(json!({ "ok": true, "deployments": started, "closed": closed }))
}

/// Encerra em segundo plano: parar um container pode passar dos 10 s que o GitHub espera.
async fn close(st: &AppState, p: &crate::models::Project, branch: &str, reason: &'static str, closed: &mut Vec<Value>) -> ApiResult<()> {
    let Some(pv) = repo::find_preview(&st.db, &p.id, branch).await?.filter(|v| v.closed_at.is_none()) else { return Ok(()) };
    closed.push(json!({ "project": p.slug, "branch": branch }));
    let (deployer, project) = (st.deployer.clone(), p.clone());
    tokio::spawn(async move {
        if let Err(e) = deployer.close_preview(&project, &pv, reason).await {
            tracing::warn!(preview = %pv.branch, error = %format!("{e:#}"), "não consegui encerrar o preview");
        }
    });
    Ok(())
}
