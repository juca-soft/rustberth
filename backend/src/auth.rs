//! Usuários do painel: senha com argon2id e sessão em cookie HttpOnly.

use crate::repo;
use anyhow::{anyhow, Result};
use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use axum::http::{header, HeaderMap};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    sync::Mutex,
    time::{Duration, Instant},
};

pub const COOKIE: &str = "rustberth_session";
pub const SESSION_DAYS: i64 = 14;
const MAX_FAILURES: u32 = 5;
const WINDOW: Duration = Duration::from_secs(5 * 60);

pub fn check_new(username: &str, password: &str) -> Result<(), String> {
    let ok = (2..=40).contains(&username.len()) && username.chars().all(|c| c.is_ascii_alphanumeric() || "._-@".contains(c));
    if !ok {
        return Err("o usuário deve ter de 2 a 40 caracteres: letras, números, ponto, hífen, _ ou @".into());
    }
    if password.chars().count() < 10 {
        return Err("a senha deve ter pelo menos 10 caracteres".into());
    }
    if password.len() > 512 {
        return Err("senha longa demais".into());
    }
    Ok(())
}

/// Código do primeiro acesso, como `K7QM-2XWD`. Sai do admin_token, então quem lê o rustberth.toml
/// (ou o log do serviço) o conhece; só vale enquanto não existe nenhum usuário.
pub fn setup_code(admin_token: &str) -> String {
    use hmac::{Hmac, Mac};
    // sem 0/O e 1/I, que se confundem
    const ABC: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut mac = Hmac::<Sha256>::new_from_slice(admin_token.as_bytes()).expect("HMAC aceita qualquer chave");
    mac.update(b"rustberth: primeiro acesso");
    let c: String = mac.finalize().into_bytes()[..8].iter().map(|b| ABC[usize::from(b % 32)] as char).collect();
    format!("{}-{}", &c[..4], &c[4..])
}

/// O que a pessoa digitou é o código (com ou sem hífen) ou o próprio admin_token?
pub fn is_setup_proof(typed: &str, admin_token: &str) -> bool {
    let clean = |s: &str| s.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_uppercase();
    let same = |a: &str, b: &str| Sha256::digest(a) == Sha256::digest(b);
    same(typed.trim(), admin_token) || same(&clean(typed), &clean(&setup_code(admin_token)))
}

/// Link do assistente. O código vai depois do `#`, que o navegador não envia a ninguém.
pub fn setup_link(cfg: &crate::config::Config) -> String {
    format!("{}/setup#{}", cfg.local_url(), setup_code(&cfg.auth.admin_token))
}

pub async fn hash(password: String) -> Result<String> {
    tokio::task::spawn_blocking(move || {
        Argon2::default()
            .hash_password(password.as_bytes(), &SaltString::generate(&mut OsRng))
            .map(|h| h.to_string())
            .map_err(|e| anyhow!("hash da senha: {e}"))
    })
    .await?
}

/// Confere a senha e devolve o id do usuário. Usuário inexistente gasta o mesmo tempo.
pub async fn verify(db: &SqlitePool, username: &str, password: String) -> Result<Option<String>> {
    // argon2id de um valor qualquer, com os parâmetros padrão
    const DUMMY: &str = "$argon2id$v=19$m=19456,t=2,p=1$c2FsdHNhbHRzYWx0$VCzT6mLVSwcHKTBYlqYAu3aNzOZQp2ZNV3tuF0rSRf8";
    let user = repo::find_user(db, username).await?;
    let (id, stored) = user.map_or((None, DUMMY.to_string()), |(id, h)| (Some(id), h));
    let ok = tokio::task::spawn_blocking(move || {
        PasswordHash::new(&stored).is_ok_and(|h| Argon2::default().verify_password(password.as_bytes(), &h).is_ok())
    })
    .await?;
    Ok(id.filter(|_| ok))
}

fn token_hash(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

/// Cria a sessão e devolve o `Set-Cookie`.
pub async fn open_session(db: &SqlitePool, user_id: &str, secure: bool) -> Result<String> {
    let token = crate::config::random_token();
    repo::create_session(db, &token_hash(&token), user_id, SESSION_DAYS).await?;
    Ok(cookie(&token, SESSION_DAYS * 86_400, secure))
}

pub fn cookie(value: &str, max_age: i64, secure: bool) -> String {
    format!("{COOKIE}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{}", if secure { "; Secure" } else { "" })
}

fn session_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|c| c.trim().strip_prefix(COOKIE)?.strip_prefix('='))
}

pub async fn current_user(db: &SqlitePool, headers: &HeaderMap) -> Result<Option<String>> {
    match session_token(headers) {
        Some(t) => Ok(repo::session_user(db, &token_hash(t)).await?),
        None => Ok(None),
    }
}

pub async fn close_session(db: &SqlitePool, headers: &HeaderMap) -> Result<()> {
    if let Some(t) = session_token(headers) {
        repo::delete_session(db, &token_hash(t)).await?;
    }
    Ok(())
}

/// Pedido feito por https (direto ou atrás do túnel).
pub fn is_https(headers: &HeaderMap) -> bool {
    headers.get("x-forwarded-proto").and_then(|v| v.to_str().ok()).is_some_and(|p| p.split(',').next() == Some("https"))
}

/// Escrita com cookie só vale vinda do próprio painel: o `Origin` precisa ser o host do pedido.
pub fn same_origin(headers: &HeaderMap) -> bool {
    let get = |n: &str| headers.get(n).and_then(|v| v.to_str().ok());
    let Some(origin) = get("origin").and_then(|o| o.split_once("://")).map(|(_, h)| h) else { return false };
    get("host") == Some(origin)
}

/// Links de entrada de uso único, criados pelo app e pela CLI.
#[derive(Default)]
pub struct Tickets(Mutex<HashMap<String, (String, String, Instant)>>);

const TICKET_LIFE: Duration = Duration::from_secs(60);

impl Tickets {
    /// Guarda só o hash do código, como nas sessões.
    pub fn create(&self, user_id: String, next: String) -> String {
        let code = crate::config::random_token();
        let mut t = self.0.lock().unwrap();
        t.retain(|_, (_, _, at)| at.elapsed() < TICKET_LIFE);
        t.insert(token_hash(&code), (user_id, next, Instant::now()));
        code
    }

    /// (usuário, página). Cada código sai da lista na primeira tentativa.
    pub fn take(&self, code: &str) -> Option<(String, String)> {
        let (user, next, at) = self.0.lock().unwrap().remove(&token_hash(code))?;
        (at.elapsed() < TICKET_LIFE).then_some((user, next))
    }
}

/// Limite de senhas erradas por endereço.
#[derive(Default)]
pub struct Limiter {
    failures: Mutex<HashMap<IpAddr, (u32, Instant)>>,
}

impl Limiter {
    /// Endereço de quem pede. Atrás do túnel a conexão é local e vale o cabeçalho da Cloudflare;
    /// de fora, o cabeçalho poderia ser inventado.
    pub fn client(peer: SocketAddr, headers: &HeaderMap) -> IpAddr {
        let ip = peer.ip();
        if !ip.is_loopback() {
            return ip;
        }
        headers.get("cf-connecting-ip").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()).unwrap_or(ip)
    }

    pub fn blocked(&self, ip: IpAddr) -> bool {
        let mut f = self.failures.lock().unwrap();
        f.retain(|_, (_, at)| at.elapsed() < WINDOW);
        f.get(&ip).is_some_and(|(n, _)| *n >= MAX_FAILURES)
    }

    pub fn failed(&self, ip: IpAddr) {
        let mut f = self.failures.lock().unwrap();
        let e = f.entry(ip).or_insert((0, Instant::now()));
        *e = (e.0 + 1, Instant::now());
    }

    pub fn passed(&self, ip: IpAddr) {
        self.failures.lock().unwrap().remove(&ip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codigo_do_primeiro_acesso() {
        let code = setup_code("token");
        assert_eq!(code.len(), 9);
        assert!(is_setup_proof(&code, "token") && is_setup_proof(&code.to_lowercase().replace('-', " "), "token"));
        assert!(is_setup_proof("token", "token"));
        assert!(!is_setup_proof("", "token") && !is_setup_proof(&setup_code("outro"), "token"));
    }


    fn headers(list: &[(&'static str, &str)]) -> HeaderMap {
        list.iter().map(|(k, v)| (k.parse::<header::HeaderName>().unwrap(), v.parse().unwrap())).collect()
    }

    #[test]
    fn link_de_entrada_vale_uma_vez() {
        let t = Tickets::default();
        let code = t.create("u1".into(), "/x".into());
        assert_eq!(t.take("outro"), None);
        assert_eq!(t.take(&code), Some(("u1".into(), "/x".into())));
        assert_eq!(t.take(&code), None);
        let old = t.create("u1".into(), "/".into());
        t.0.lock().unwrap().get_mut(&token_hash(&old)).unwrap().2 = Instant::now().checked_sub(TICKET_LIFE).unwrap();
        assert_eq!(t.take(&old), None);
    }

    #[test]
    fn origem() {
        assert!(same_origin(&headers(&[("host", "a.com"), ("origin", "https://a.com")])));
        assert!(same_origin(&headers(&[("host", "127.0.0.1:29100"), ("origin", "http://127.0.0.1:29100")])));
        for ruim in [&[("host", "a.com")][..], &[("host", "a.com"), ("origin", "https://b.com")], &[("host", "a.com"), ("origin", "null")]] {
            assert!(!same_origin(&headers(ruim)));
        }
    }

    #[test]
    fn limite_e_endereco() {
        let l = Limiter::default();
        let h = headers(&[("cf-connecting-ip", "9.9.9.9")]);
        let fora = Limiter::client("5.5.5.5:1".parse().unwrap(), &h);
        assert_eq!(fora.to_string(), "5.5.5.5");
        assert_eq!(Limiter::client("127.0.0.1:1".parse().unwrap(), &h).to_string(), "9.9.9.9");
        for _ in 0..MAX_FAILURES {
            assert!(!l.blocked(fora));
            l.failed(fora);
        }
        assert!(l.blocked(fora));
        l.passed(fora);
        assert!(!l.blocked(fora));
    }

    #[tokio::test]
    async fn senha_e_sessao() {
        let dir = std::env::temp_dir().join(format!("rb-auth-{}", uuid::Uuid::new_v4()));
        let db = crate::db::connect(&dir.join("t.db")).await.unwrap();
        let id = repo::save_user(&db, "ana", &hash("senha bem longa".into()).await.unwrap()).await.unwrap();
        assert_eq!(verify(&db, "ana", "senha bem longa".into()).await.unwrap(), Some(id.clone()));
        assert_eq!(verify(&db, "ana", "errada".into()).await.unwrap(), None);
        assert_eq!(verify(&db, "bia", "senha bem longa".into()).await.unwrap(), None);

        let set = open_session(&db, &id, true).await.unwrap();
        assert!(set.contains("HttpOnly") && set.contains("Secure"));
        let h = headers(&[("cookie", &format!("x=1; {}", set.split(';').next().unwrap()))]);
        assert_eq!(current_user(&db, &h).await.unwrap().as_deref(), Some("ana"));
        // trocar a senha derruba as sessões
        repo::save_user(&db, "ana", "x").await.unwrap();
        assert_eq!(current_user(&db, &h).await.unwrap(), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
