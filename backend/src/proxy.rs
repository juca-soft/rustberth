//! Proxy reverso dos projetos.
//!
//! - Um listener (`proxy_listen`) escolhe a porta de destino pelo `Host`. O túnel aponta para ele.
//! - Projetos e previews em container também ganham um listener na porta fixa deles, que encaminha
//!   para a porta da versão no ar. Assim `127.0.0.1:<porta fixa>` não muda a cada deploy.
//!
//! A tabela de rotas sai sempre do banco (`sync`), depois de cada mudança.

use crate::{models::*, repo};
use anyhow::Result;
use axum::{
    body::Body,
    extract::{ConnectInfo, Request},
    http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode, Uri},
    response::{Html, IntoResponse, Response},
    Router,
};
use hyper_util::{
    client::legacy::{connect::HttpConnector, Client},
    rt::{TokioExecutor, TokioIo},
};
use sqlx::SqlitePool;
use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{
        atomic::{AtomicU16, Ordering},
        Arc, Mutex, RwLock,
    },
    time::Duration,
};
use tokio::task::JoinHandle;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Route {
    To(u16),
    Stopped,
}

struct Front {
    port: u16,
    target: Arc<AtomicU16>,
    task: JoinHandle<()>,
}

pub struct Proxy {
    db: SqlitePool,
    client: Client<HttpConnector, Body>,
    routes: RwLock<HashMap<String, Route>>,
    fronts: Mutex<HashMap<String, Front>>,
    /// Um `sync` por vez: o último a rodar sempre vê o banco mais novo.
    syncing: tokio::sync::Mutex<()>,
}

/// Porta em que a versão no ar atende: a dela ou a fixa.
fn live_port(fixed: Option<u16>, active: &Deployment) -> Option<u16> {
    active.port.and_then(|p| u16::try_from(p).ok()).or(fixed)
}

impl Proxy {
    pub fn new(db: SqlitePool) -> Arc<Self> {
        let mut http = HttpConnector::new();
        http.set_connect_timeout(Some(Duration::from_secs(5)));
        http.set_nodelay(true);
        Arc::new(Self {
            db,
            // Sem reaproveitar conexões: o app pode fechar uma parada no instante em que ela seria
            // usada, e o visitante receberia 502. Em loopback, abrir outra custa quase nada.
            client: Client::builder(TokioExecutor::new()).pool_max_idle_per_host(0).build(http),
            routes: RwLock::default(),
            fronts: Mutex::default(),
            syncing: tokio::sync::Mutex::new(()),
        })
    }

    /// Recalcula rotas e portas fixas a partir do banco.
    pub async fn sync(self: &Arc<Self>) -> Result<()> {
        let _one = self.syncing.lock().await;
        let mut routes = HashMap::new();
        let mut fronts: HashMap<String, (u16, u16)> = HashMap::new();
        let mut live: HashMap<String, Route> = HashMap::new();
        // Só container troca de porta a cada versão.
        let mut front = |id: &str, driver: DriverKind, fixed: Option<u16>, port: Option<u16>| {
            if let (DriverKind::Container, Some(fixed), Some(port)) = (driver, fixed, port) {
                if fixed != port {
                    fronts.insert(id.to_string(), (fixed, port));
                }
            }
        };
        let mut drivers: HashMap<String, DriverKind> = HashMap::new();

        for p in repo::list_projects(&self.db).await? {
            let active = match &p.active_deployment_id {
                Some(id) => repo::get_deployment(&self.db, id).await.ok(),
                None => None,
            };
            let port = active
                .and_then(|a| live_port(p.port(), &a))
                .filter(|_| p.desired_state == DesiredState::Running);
            front(&p.id, p.driver, p.port(), port);
            drivers.insert(p.id.clone(), p.driver);
            live.insert(p.id, port.map_or(Route::Stopped, Route::To));
        }
        for (host, project) in repo::all_domains(&self.db).await? {
            routes.insert(host, live.get(&project).copied().unwrap_or(Route::Stopped));
        }
        for pv in repo::open_previews(&self.db).await? {
            let active = match &pv.active_deployment_id {
                Some(id) => repo::get_deployment(&self.db, id).await.ok(),
                None => None,
            };
            let fixed = pv.port.and_then(|p| u16::try_from(p).ok());
            let port = active.and_then(|a| live_port(fixed, &a));
            front(&pv.id, drivers.get(&pv.project_id).copied().unwrap_or(DriverKind::Static), fixed, port);
            if let Some(host) = pv.hostname {
                routes.entry(host).or_insert(port.map_or(Route::Stopped, Route::To));
            }
        }
        *self.routes.write().unwrap() = routes;
        self.sync_fronts(fronts).await;
        Ok(())
    }

    async fn sync_fronts(self: &Arc<Self>, wanted: HashMap<String, (u16, u16)>) {
        // fecha o que não serve mais, antes de abrir (a porta pode trocar de dono)
        let gone: Vec<Front> = {
            let mut fronts = self.fronts.lock().unwrap();
            let ids: Vec<String> = fronts
                .iter()
                .filter(|(id, f)| wanted.get(*id).map(|w| w.0) != Some(f.port) || f.task.is_finished())
                .map(|(id, _)| id.clone())
                .collect();
            ids.iter().filter_map(|id| fronts.remove(id)).collect()
        };
        for f in gone {
            f.task.abort();
            let _ = f.task.await;
        }
        for (id, (fixed, live)) in wanted {
            if let Some(f) = self.fronts.lock().unwrap().get(&id) {
                f.target.store(live, Ordering::Release);
                continue;
            }
            let listener = match tokio::net::TcpListener::bind(("127.0.0.1", fixed)).await {
                Ok(l) => l,
                Err(e) => {
                    // ex.: container de uma versão antiga do RustBerth ainda publicado nesta porta
                    tracing::warn!(porta = fixed, error = %e, "porta fixa do projeto ocupada");
                    continue;
                }
            };
            let target = Arc::new(AtomicU16::new(live));
            let (me, t) = (self.clone(), target.clone());
            let app = Router::new().fallback(move |ConnectInfo(peer): ConnectInfo<SocketAddr>, req: Request| {
                let (me, port) = (me.clone(), t.load(Ordering::Acquire));
                async move { me.forward(req, port, peer).await }
            });
            let task = tokio::spawn(async move {
                let _ = axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>()).await;
            });
            self.fronts.lock().unwrap().insert(id, Front { port: fixed, target, task });
        }
    }

    /// Listener dos domínios.
    pub async fn serve(self: Arc<Self>, listener: tokio::net::TcpListener) {
        let app = Router::new().fallback(move |ConnectInfo(peer): ConnectInfo<SocketAddr>, req: Request| {
            let me = self.clone();
            async move {
                let host = host_of(&req);
                let route = host.as_ref().and_then(|h| me.routes.read().unwrap().get(h).copied());
                match route {
                    Some(Route::To(port)) => me.forward(req, port, peer).await,
                    Some(Route::Stopped) => {
                        page(StatusCode::SERVICE_UNAVAILABLE, "Aplicação parada", "Este projeto existe, mas não está no ar agora.")
                    }
                    None => page(StatusCode::NOT_FOUND, "Domínio não encontrado", "Nenhum projeto deste servidor usa este endereço."),
                }
            }
        });
        if let Err(e) = axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>()).await {
            tracing::error!(error = %e, "proxy dos domínios caiu");
        }
    }

    async fn forward(&self, mut req: Request, port: u16, peer: SocketAddr) -> Response {
        let path = req.uri().path_and_query().map_or("/", |p| p.as_str());
        let Ok(uri) = format!("http://127.0.0.1:{port}{path}").parse::<Uri>() else {
            return StatusCode::BAD_REQUEST.into_response();
        };
        let host = req.headers().get(header::HOST).cloned();
        let upgrade = upgrade_of(req.headers());
        let client_upgrade = upgrade.is_some().then(|| hyper::upgrade::on(&mut req));

        *req.uri_mut() = uri;
        *req.version_mut() = axum::http::Version::HTTP_11;
        let h = req.headers_mut();
        strip_hop_by_hop(h);
        if let Some(u) = &upgrade {
            h.insert(header::CONNECTION, HeaderValue::from_static("upgrade"));
            h.insert(header::UPGRADE, u.clone());
        }
        // Quem chega é o cloudflared, em loopback: o que ele informa é preservado.
        let chain = match h.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
            Some(prev) => format!("{prev}, {}", peer.ip()),
            None => peer.ip().to_string(),
        };
        if let Ok(v) = HeaderValue::from_str(&chain) {
            h.insert("x-forwarded-for", v);
        }
        if !h.contains_key("x-forwarded-proto") {
            h.insert("x-forwarded-proto", HeaderValue::from_static("http"));
        }
        if let Some(host) = host {
            h.insert("x-forwarded-host", host);
        }

        let mut resp = match self.client.request(req).await {
            Ok(r) => r,
            Err(e) => {
                tracing::debug!(porta = port, error = %e, "aplicação não respondeu");
                return page(StatusCode::BAD_GATEWAY, "Aplicação sem resposta", "O projeto está no ar, mas não respondeu. Veja os logs no painel.");
            }
        };

        if resp.status() == StatusCode::SWITCHING_PROTOCOLS {
            if let Some(client) = client_upgrade {
                let server = hyper::upgrade::on(&mut resp);
                tokio::spawn(async move {
                    if let (Ok(c), Ok(s)) = tokio::join!(client, server) {
                        let _ = tokio::io::copy_bidirectional(&mut TokioIo::new(c), &mut TokioIo::new(s)).await;
                    }
                });
            }
        } else {
            strip_hop_by_hop(resp.headers_mut());
        }
        resp.map(Body::new)
    }
}

fn host_of(req: &Request) -> Option<String> {
    let raw = req.headers().get(header::HOST)?.to_str().ok()?;
    let name = raw.rsplit_once(':').filter(|(_, p)| p.chars().all(|c| c.is_ascii_digit())).map_or(raw, |(h, _)| h);
    Some(name.trim_end_matches('.').to_ascii_lowercase())
}

fn upgrade_of(h: &HeaderMap) -> Option<HeaderValue> {
    let wants = h
        .get_all(header::CONNECTION)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .any(|v| v.split(',').any(|t| t.trim().eq_ignore_ascii_case("upgrade")));
    if wants { h.get(header::UPGRADE).cloned() } else { None }
}

/// Cabeçalhos que valem só para um trecho da conexão, incluindo os citados em `Connection`.
fn strip_hop_by_hop(h: &mut HeaderMap) {
    let named: Vec<HeaderName> = h
        .get_all(header::CONNECTION)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .filter_map(|t| t.trim().parse().ok())
        .collect();
    for n in named {
        h.remove(n);
    }
    for n in ["connection", "keep-alive", "proxy-connection", "te", "trailer", "transfer-encoding", "upgrade"] {
        h.remove(n);
    }
}

fn page(status: StatusCode, title: &str, text: &str) -> Response {
    let html = format!(
        "<!doctype html><html lang=pt-BR><meta charset=utf-8><meta name=viewport content='width=device-width'>\
         <title>{title}</title><style>:root{{color-scheme:light dark}}body{{font:16px/1.5 system-ui,sans-serif;\
         display:grid;place-content:center;min-height:90vh;padding:24px}}h1{{font-size:22px;margin:0 0 8px}}p{{margin:0;opacity:.75}}</style>\
         <h1>{title}</h1><p>{text}</p>"
    );
    (status, [(header::CACHE_CONTROL, "no-store")], Html(html)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::routing::{any, get};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn spawn(app: Router) -> u16 {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        port
    }

    async fn proxy_with(host: &str, route: Route) -> u16 {
        let dir = std::env::temp_dir().join(format!("rb-proxy-{}", uuid::Uuid::new_v4()));
        let p = Proxy::new(crate::db::connect(&dir.join("t.db")).await.unwrap());
        p.routes.write().unwrap().insert(host.into(), route);
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(p.serve(l));
        port
    }

    #[tokio::test]
    async fn encaminha_pelo_host() {
        let app = spawn(Router::new().route(
            "/oi",
            get(|h: HeaderMap| async move {
                format!("{}|{}|{}", h["host"].to_str().unwrap(), h["x-forwarded-for"].to_str().unwrap(), h["x-forwarded-proto"].to_str().unwrap())
            }),
        ))
        .await;
        let px = proxy_with("app.exemplo.com", Route::To(app)).await;
        let http = reqwest::Client::new();
        let url = format!("http://127.0.0.1:{px}/oi?x=1");
        let r = http.get(&url).header("host", "App.Exemplo.com:443").header("x-forwarded-proto", "https").send().await.unwrap();
        assert_eq!(r.text().await.unwrap(), "App.Exemplo.com:443|127.0.0.1|https");
        assert_eq!(http.get(&url).header("host", "outro.com").send().await.unwrap().status(), 404);
    }

    #[tokio::test]
    async fn parado_e_sem_resposta() {
        let http = reqwest::Client::new();
        let px = proxy_with("a.com", Route::Stopped).await;
        assert_eq!(http.get(format!("http://127.0.0.1:{px}/")).header("host", "a.com").send().await.unwrap().status(), 503);
        let px = proxy_with("a.com", Route::To(1)).await;
        assert_eq!(http.get(format!("http://127.0.0.1:{px}/")).header("host", "a.com").send().await.unwrap().status(), 502);
    }

    #[tokio::test]
    async fn repassa_upgrade() {
        // eco cru depois do 101, como um WebSocket
        let app = spawn(Router::new().route(
            "/ws",
            any(|mut req: Request| async move {
                let up = hyper::upgrade::on(&mut req);
                tokio::spawn(async move {
                    let mut io = TokioIo::new(up.await.unwrap());
                    let mut b = [0u8; 4];
                    io.read_exact(&mut b).await.unwrap();
                    io.write_all(&b).await.unwrap();
                });
                (StatusCode::SWITCHING_PROTOCOLS, [("connection", "upgrade"), ("upgrade", "websocket")])
            }),
        ))
        .await;
        let px = proxy_with("a.com", Route::To(app)).await;
        let mut s = tokio::net::TcpStream::connect(("127.0.0.1", px)).await.unwrap();
        s.write_all(b"GET /ws HTTP/1.1\r\nHost: a.com\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\r\n").await.unwrap();
        let mut head = vec![];
        while !head.ends_with(b"\r\n\r\n") {
            head.push(s.read_u8().await.unwrap());
        }
        assert!(String::from_utf8_lossy(&head).starts_with("HTTP/1.1 101"));
        s.write_all(b"ping").await.unwrap();
        let mut b = [0u8; 4];
        s.read_exact(&mut b).await.unwrap();
        assert_eq!(&b, b"ping");
    }
}
