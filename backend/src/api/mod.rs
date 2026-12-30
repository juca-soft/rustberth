mod auth;
mod catalog;
mod cloudflare;
mod deployments;
mod domains;
mod github;
mod projects;
mod sse;
mod system;
mod webhooks;

use crate::{error::ApiError, state::AppState};
use axum::{
    extract::{Request, State},
    http::HeaderMap,
    middleware::{self, Next},
    response::Response,
    routing::{delete, get, post},
    Json, Router,
};
use serde_json::json;

pub fn router(state: AppState) -> Router {
    let protected = Router::new()
        .route("/projects", get(projects::list).post(projects::create))
        .route(
            "/projects/{id}",
            get(projects::get_one).put(projects::update).delete(projects::remove),
        )
        .route("/projects/{id}/env", get(projects::get_env).put(projects::put_env))
        .route("/projects/{id}/deploy", post(projects::deploy))
        .route("/projects/{id}/start", post(projects::start))
        .route("/projects/{id}/stop", post(projects::stop))
        .route("/projects/{id}/restart", post(projects::restart))
        .route("/projects/{id}/status", get(projects::status))
        .route("/projects/{id}/deployments", get(deployments::list))
        .route("/projects/{id}/runtime-logs", get(sse::runtime_logs))
        .route("/projects/{id}/logs/search", get(sse::search))
        .route("/projects/{id}/previews", get(deployments::previews).post(deployments::create_preview))
        .route("/previews/{id}", delete(deployments::close_preview))
        .route("/projects/{id}/domains", get(domains::list).post(domains::add))
        .route("/projects/{id}/domains/{host}", delete(domains::remove))
        .route("/projects/{id}/domains/{host}/retry", post(domains::retry))
        .route("/usage", get(projects::usage))
        .route("/deployments", get(catalog::all_deployments))
        .route("/deployments/{id}", get(deployments::get_one))
        .route("/frameworks", get(catalog::list_frameworks))
        .route("/inspect", post(catalog::inspect_repo))
        .route("/system/info", get(catalog::system_info))
        .route("/deployments/{id}/logs", get(sse::deploy_logs))
        .route("/deployments/{id}/rollback", post(deployments::rollback))
        .route("/deployments/{id}/redeploy", post(deployments::redeploy))
        .route("/deployments/{id}/promote", post(deployments::promote))
        .route("/deployments/{id}/cancel", post(deployments::cancel))
        .route("/github", get(github::status).delete(github::disconnect))
        .route("/github/connect", post(github::connect))
        .route("/github/repos", get(github::repos))
        .route("/system/doctor", get(system::doctor))
        .route("/system/overview", get(system::overview))
        .route("/settings", get(system::get_settings).put(system::put_settings))
        .route("/metrics", get(system::metrics))
        .route("/onboarding/finish", post(system::finish_onboarding))
        .route("/update", get(system::update_status).post(system::install_update))
        .route("/update/check", post(system::check_update))
        .route("/system/uninstall", post(system::uninstall))
        .route("/cloudflare", get(cloudflare::status).put(cloudflare::connect).delete(cloudflare::disconnect))
        .route("/cloudflare/discover", post(cloudflare::discover))
        .route("/toolchains", get(system::toolchains))
        .route("/toolchains/{id}", post(system::install_toolchain))
        .route("/auth/password", post(auth::change_password))
        .route("/auth/users", post(auth::save_user))
        .route("/auth/ticket", post(auth::create_ticket))
        .route_layer(middleware::from_fn_with_state(state.clone(), require_admin));

    let api = Router::new()
        .route("/health", get(|| async { Json(json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") })) }))
        .route("/auth/state", get(auth::state))
        .route("/auth/setup", post(auth::setup))
        .route("/auth/login", post(auth::login))
        .route("/auth/logout", post(auth::logout))
        .route("/auth/ticket/{code}", get(auth::use_ticket))
        .route("/github/callback", get(github::callback))
        .route("/github/installed", get(github::installed))
        .merge(protected)
        .fallback(|| async { ApiError::NotFound });

    Router::new()
        .nest("/api", api)
        .route("/webhooks/github", post(webhooks::github))
        .with_state(state)
}

/// `Authorization: Bearer <admin_token>` (CLI e automações) ou a sessão do painel.
async fn require_admin(State(st): State<AppState>, req: Request, next: Next) -> Result<Response, ApiError> {
    if has_admin_token(&st, req.headers()) {
        return Ok(next.run(req).await);
    }
    if crate::auth::current_user(&st.db, req.headers()).await?.is_none() {
        return Err(ApiError::Unauthorized);
    }
    if !req.method().is_safe() && !crate::auth::same_origin(req.headers()) {
        return Err(ApiError::Forbidden("pedido vindo de outro site".into()));
    }
    Ok(next.run(req).await)
}

fn has_admin_token(st: &AppState, headers: &HeaderMap) -> bool {
    headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|t| constant_eq(t.as_bytes(), st.cfg.auth.admin_token.as_bytes()))
}

fn constant_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}
