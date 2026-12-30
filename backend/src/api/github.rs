//! Conexão com o GitHub e lista de repositórios.

use crate::{
    error::{ApiError, ApiResult},
    github::RepoSummary,
    repo, settings,
    state::AppState,
};
use axum::{
    extract::{Query, State},
    http::HeaderMap,
    response::Redirect,
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};

pub async fn repos(State(st): State<AppState>) -> ApiResult<Json<Vec<RepoSummary>>> {
    let mut list = st.github.list_repos().await?;
    let projects = repo::list_projects(&st.db).await?;
    for r in &mut list {
        r.projects = projects
            .iter()
            .filter(|p| {
                p.repo_url.as_deref().and_then(crate::github::repo_full_name).is_some_and(|n| n.eq_ignore_ascii_case(&r.full_name))
            })
            .map(|p| p.slug.clone())
            .collect();
    }
    Ok(Json(list))
}

pub async fn status(State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let public = settings::load(&st.db, &st.cfg).await?.public_url;
    let app = st.github.app().await?;
    // conexão revogada no GitHub: mostra o erro em vez de esconder o App
    let (installations, error) = match &app {
        Some(_) => match st.github.installations().await {
            Ok(l) => (l, None),
            Err(e) => (vec![], Some(format!("{e:#}"))),
        },
        None => (vec![], None),
    };
    Ok(Json(json!({
        "connected": app.is_some(),
        "app": app.as_ref().map(|a| json!({
            "slug": a.slug,
            "html_url": a.html_url,
            "install_url": format!("{}/installations/new", a.html_url),
            "webhook": a.webhook_secret.as_deref().is_some_and(|s| !s.is_empty()),
        })),
        "installations": installations.iter().map(|i| json!({
            "account": i.account.login,
            "html_url": i.html_url,
            "all_repos": i.repository_selection == "all",
            "suspended": i.suspended_at.is_some(),
        })).collect::<Vec<_>>(),
        "fixed_token": st.github.has_fixed_token(),
        "public_url": public,
        "error": error,
    })))
}

#[derive(Deserialize)]
pub struct ConnectBody {
    /// Criar o App numa organização (vazio = conta pessoal).
    #[serde(default)]
    pub org: Option<String>,
}

/// Devolve o formulário que o navegador envia ao GitHub.
pub async fn connect(State(st): State<AppState>, headers: HeaderMap, Json(b): Json<ConnectBody>) -> ApiResult<Json<Value>> {
    let origin = headers
        .get("origin")
        .and_then(|v| v.to_str().ok())
        .filter(|o| o.starts_with("http"))
        .ok_or_else(|| ApiError::BadRequest("abra o painel no navegador para conectar".into()))?;
    let org = b.org.map(|o| o.trim().to_string()).filter(|o| !o.is_empty());
    if org.as_ref().is_some_and(|o| !o.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')) {
        return Err(ApiError::BadRequest("nome de organização inválido".into()));
    }
    let public = settings::load(&st.db, &st.cfg).await?.public_url;
    Ok(Json(st.github.start_connect(origin, public.as_deref(), org.as_deref())))
}

#[derive(Deserialize)]
pub struct CallbackQuery {
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub state: String,
}

/// O GitHub devolve a pessoa aqui depois de criar o App. O `state` de uso único prova que o
/// pedido saiu deste painel.
pub async fn callback(State(st): State<AppState>, Query(q): Query<CallbackQuery>) -> Redirect {
    match st.github.finish_connect(&q.code, &q.state).await {
        Ok(install) => Redirect::to(&install),
        Err(e) => {
            tracing::warn!(error = %format!("{e:#}"), "conexão com o GitHub falhou");
            Redirect::to(&format!("{}?erro={}", back(&st).await, encode(&format!("{e:#}"))))
        }
    }
}

/// Quem conectou durante o primeiro acesso volta para o assistente.
async fn back(st: &AppState) -> &'static str {
    if settings::onboarded(&st.db).await.unwrap_or(true) { "/settings/github" } else { "/setup" }
}

#[derive(Deserialize)]
pub struct InstalledQuery {
    pub setup_action: Option<String>,
}

/// Volta da tela em que a pessoa escolhe os repositórios.
pub async fn installed(State(st): State<AppState>, Query(q): Query<InstalledQuery>) -> Redirect {
    st.github.forget();
    // quem não é dono da organização só pode pedir a instalação
    let notice = if q.setup_action.as_deref() == Some("request") { "aprovacao" } else { "conectado" };
    Redirect::to(&format!("{}?aviso={notice}", back(&st).await))
}

pub async fn disconnect(State(st): State<AppState>) -> ApiResult<Json<Value>> {
    Ok(Json(json!({ "warnings": st.github.disconnect().await? })))
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}
