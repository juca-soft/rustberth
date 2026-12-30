//! Domínios de um projeto.

use crate::{
    error::{ApiError, ApiResult},
    models::{normalize_hostname, Domain, Project},
    repo, settings,
    state::AppState,
};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;

pub async fn list(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Vec<Domain>>> {
    let p = repo::get_project(&st.db, &id).await?;
    Ok(Json(repo::list_domains(&st.db, &p.id).await?))
}

#[derive(Deserialize)]
pub struct AddBody {
    pub hostname: String,
}

pub async fn add(State(st): State<AppState>, Path(id): Path<String>, Json(b): Json<AddBody>) -> ApiResult<(StatusCode, Json<Domain>)> {
    let p = repo::get_project(&st.db, &id).await?;
    let host = check_free(&st, &b.hostname).await?;
    Ok((StatusCode::CREATED, Json(attach(&st, &p, &host).await?)))
}

/// Domínio válido que ninguém usa neste servidor.
pub async fn check_free(st: &AppState, raw: &str) -> ApiResult<String> {
    let host = normalize_hostname(raw).map_err(ApiError::BadRequest)?;
    if repo::all_domains(&st.db).await?.iter().any(|(h, _)| *h == host) {
        return Err(ApiError::Conflict(format!("{host} já é usado por um projeto")));
    }
    if repo::open_previews(&st.db).await?.iter().any(|p| p.hostname.as_deref() == Some(&host)) {
        return Err(ApiError::Conflict(format!("{host} é o endereço de um preview aberto")));
    }
    let panel = settings::load(&st.db, &st.cfg).await?.public_url;
    if panel.as_deref().and_then(|u| u.split_once("://")).is_some_and(|(_, h)| h.split(':').next() == Some(&host)) {
        return Err(ApiError::Conflict(format!("{host} é o endereço do painel")));
    }
    Ok(host)
}

/// Grava o domínio e publica na Cloudflare, se ela estiver configurada.
pub async fn attach(st: &AppState, p: &Project, host: &str) -> ApiResult<Domain> {
    repo::add_domain(&st.db, &p.id, host).await?;
    st.proxy.sync().await?;
    publish(st, host).await?;
    Ok(repo::get_domain(&st.db, &p.id, host).await?)
}

async fn publish(st: &AppState, host: &str) -> ApiResult<()> {
    let (status, error) = match st.cloudflare.current() {
        // sem Cloudflare, quem aponta o domínio para o proxy é a pessoa
        None => ("manual", None),
        Some(cf) => match cf.publish(host, st.cfg.proxy_port()).await {
            Ok(()) => ("active", None),
            Err(e) => {
                tracing::warn!(host, error = %format!("{e:#}"), "não consegui publicar o domínio");
                ("error", Some(format!("{e:#}")))
            }
        },
    };
    repo::set_domain_status(&st.db, host, status, error.as_deref()).await?;
    Ok(())
}

pub async fn retry(State(st): State<AppState>, Path((id, host)): Path<(String, String)>) -> ApiResult<Json<Domain>> {
    let p = repo::get_project(&st.db, &id).await?;
    let d = repo::get_domain(&st.db, &p.id, &host).await?;
    publish(&st, &d.hostname).await?;
    Ok(Json(repo::get_domain(&st.db, &p.id, &host).await?))
}

pub async fn remove(State(st): State<AppState>, Path((id, host)): Path<(String, String)>) -> ApiResult<StatusCode> {
    let p = repo::get_project(&st.db, &id).await?;
    let d = repo::get_domain(&st.db, &p.id, &host).await?;
    detach(&st, &d).await?;
    st.proxy.sync().await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn detach(st: &AppState, d: &Domain) -> ApiResult<()> {
    if let Some(cf) = st.cloudflare.current() {
        if let Err(e) = cf.unpublish(&d.hostname).await {
            tracing::warn!(host = %d.hostname, error = %format!("{e:#}"), "não consegui remover o domínio da Cloudflare");
        }
    }
    Ok(repo::remove_domain(&st.db, &d.project_id, &d.hostname).await?)
}
