//! Entrada no painel.

use crate::{
    auth::{self, Limiter},
    error::{ApiError, ApiResult},
    repo, settings,
    state::AppState,
};
use axum::{
    extract::{ConnectInfo, State},
    http::{header::SET_COOKIE, HeaderMap, StatusCode},
    response::{AppendHeaders, IntoResponse},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::net::SocketAddr;

/// O painel decide entre "criar administrador", "entrar" e abrir.
pub async fn state(State(st): State<AppState>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let user = auth::current_user(&st.db, &headers).await?;
    let setup = user.is_none() && repo::count_users(&st.db).await? == 0;
    // o nome do servidor só aparece para quem já entrou
    let name = match &user {
        Some(_) => Some(settings::load(&st.db, &st.cfg).await?.server_name),
        None => None,
    };
    let onboarded = settings::onboarded(&st.db).await?;
    Ok(Json(json!({ "user": user, "setup_required": setup, "onboarded": onboarded, "server_name": name })))
}

#[derive(Deserialize)]
pub struct Credentials {
    pub username: String,
    pub password: String,
    /// Só no primeiro acesso: o código mostrado na instalação.
    #[serde(default)]
    pub token: String,
}

fn guard(st: &AppState, peer: SocketAddr, headers: &HeaderMap) -> ApiResult<std::net::IpAddr> {
    let ip = Limiter::client(peer, headers);
    if st.limiter.blocked(ip) {
        return Err(ApiError::TooMany("muitas tentativas erradas. Espere 5 minutos e tente de novo".into()));
    }
    Ok(ip)
}

/// Primeiro acesso: cria o administrador. Exige o código da instalação, que só quem tem acesso
/// ao servidor conhece.
pub async fn setup(
    State(st): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(c): Json<Credentials>,
) -> ApiResult<impl IntoResponse> {
    let ip = guard(&st, peer, &headers)?;
    if repo::count_users(&st.db).await? > 0 {
        return Err(ApiError::Conflict("o administrador já foi criado. Entre com o usuário e a senha".into()));
    }
    if !auth::is_setup_proof(&c.token, &st.cfg.auth.admin_token) {
        st.limiter.failed(ip);
        return Err(ApiError::BadRequest("código incorreto. No servidor, rode `sudo rustberth link` para ver o certo".into()));
    }
    auth::check_new(&c.username, &c.password).map_err(ApiError::BadRequest)?;
    let id = repo::save_user(&st.db, &c.username, &auth::hash(c.password).await?).await?;
    let cookie = auth::open_session(&st.db, &id, auth::is_https(&headers)).await?;
    Ok((StatusCode::CREATED, AppendHeaders([(SET_COOKIE, cookie)]), Json(json!({ "user": c.username }))))
}

pub async fn login(
    State(st): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(c): Json<Credentials>,
) -> ApiResult<impl IntoResponse> {
    let ip = guard(&st, peer, &headers)?;
    let Some(id) = auth::verify(&st.db, &c.username, c.password).await? else {
        st.limiter.failed(ip);
        return Err(ApiError::BadRequest("usuário ou senha incorretos".into()));
    };
    st.limiter.passed(ip);
    let cookie = auth::open_session(&st.db, &id, auth::is_https(&headers)).await?;
    Ok((AppendHeaders([(SET_COOKIE, cookie)]), Json(json!({ "user": c.username }))))
}

pub async fn logout(State(st): State<AppState>, headers: HeaderMap) -> ApiResult<impl IntoResponse> {
    auth::close_session(&st.db, &headers).await?;
    Ok((AppendHeaders([(SET_COOKIE, auth::cookie("", 0, auth::is_https(&headers)))]), StatusCode::NO_CONTENT))
}

#[derive(Deserialize)]
pub struct ChangePassword {
    pub current: String,
    pub new: String,
}

/// Ação sem volta: pede a senha de quem está conectado, com o mesmo limite de tentativas do login.
pub async fn confirm_password(st: &AppState, peer: SocketAddr, headers: &HeaderMap, password: String) -> ApiResult<()> {
    let ip = guard(st, peer, headers)?;
    let user = auth::current_user(&st.db, headers).await?.ok_or(ApiError::Unauthorized)?;
    if auth::verify(&st.db, &user, password).await?.is_none() {
        st.limiter.failed(ip);
        return Err(ApiError::BadRequest("a senha está incorreta".into()));
    }
    Ok(())
}

/// Troca a própria senha. As outras sessões caem; a atual é refeita.
pub async fn change_password(
    State(st): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(b): Json<ChangePassword>,
) -> ApiResult<impl IntoResponse> {
    let ip = guard(&st, peer, &headers)?;
    let user = auth::current_user(&st.db, &headers)
        .await?
        .ok_or_else(|| ApiError::BadRequest("entre com usuário e senha para trocar a senha".into()))?;
    if auth::verify(&st.db, &user, b.current).await?.is_none() {
        st.limiter.failed(ip);
        return Err(ApiError::BadRequest("a senha atual está incorreta".into()));
    }
    auth::check_new(&user, &b.new).map_err(ApiError::BadRequest)?;
    let id = repo::save_user(&st.db, &user, &auth::hash(b.new).await?).await?;
    let cookie = auth::open_session(&st.db, &id, auth::is_https(&headers)).await?;
    Ok((AppendHeaders([(SET_COOKIE, cookie)]), StatusCode::NO_CONTENT))
}

/// `rustberth user`: cria um usuário ou redefine a senha. Só com o token da instalação.
pub async fn save_user(State(st): State<AppState>, headers: HeaderMap, Json(c): Json<Credentials>) -> ApiResult<StatusCode> {
    if !super::has_admin_token(&st, &headers) {
        return Err(ApiError::Unauthorized);
    }
    auth::check_new(&c.username, &c.password).map_err(ApiError::BadRequest)?;
    repo::save_user(&st.db, &c.username, &auth::hash(c.password).await?).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct TicketBody {
    /// Página do painel que abre depois de entrar.
    #[serde(default)]
    pub next: Option<String>,
}

/// Link que entra sem senha, uma vez, por um minuto. Só com o token da instalação: quem o tem já
/// controla o servidor.
pub async fn create_ticket(State(st): State<AppState>, headers: HeaderMap, Json(b): Json<TicketBody>) -> ApiResult<Json<Value>> {
    if !super::has_admin_token(&st, &headers) {
        return Err(ApiError::Unauthorized);
    }
    let user = repo::first_user(&st.db).await?.ok_or_else(|| ApiError::Conflict("crie o administrador antes, com `rustberth link`".into()))?;
    // só caminho do próprio painel
    let next = b.next.filter(|n| n.starts_with('/') && !n.starts_with("//") && !n.contains('\\')).unwrap_or_else(|| "/".into());
    Ok(Json(json!({ "path": format!("/api/auth/ticket/{}", st.tickets.create(user, next)) })))
}

pub async fn use_ticket(State(st): State<AppState>, headers: HeaderMap, axum::extract::Path(code): axum::extract::Path<String>) -> ApiResult<impl IntoResponse> {
    use axum::http::header::{CACHE_CONTROL, REFERRER_POLICY};
    let safe = [(CACHE_CONTROL, "no-store"), (REFERRER_POLICY, "no-referrer")];
    // vencido ou já usado: cai na tela de entrada
    let Some((user, next)) = st.tickets.take(&code) else {
        return Ok((safe, axum::response::Redirect::to("/")).into_response());
    };
    let cookie = auth::open_session(&st.db, &user, auth::is_https(&headers)).await?;
    Ok((safe, AppendHeaders([(SET_COOKIE, cookie)]), axum::response::Redirect::to(&next)).into_response())
}
