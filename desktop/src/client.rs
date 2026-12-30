//! Conversa com o motor: um `rustberth bridge` por permissão, pela entrada e saída padrão.
//!
//! O app não abre porta, não lê o token e não repete regra nenhuma: tudo é um comando da CLI.

use crate::os;
use futures::Stream;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    sync::mpsc,
};

#[derive(Debug, Clone)]
pub enum Msg {
    Event(Value),
    /// (código de saída, dados) ou o erro em português.
    Done(Result<(u8, Value), String>),
}

enum Cmd {
    Call { id: u64, args: Vec<String>, input: Value, reply: mpsc::UnboundedSender<Msg> },
    Cancel(u64),
    Line(Value),
    Closed,
}

#[derive(Debug, Clone)]
pub struct Client {
    tx: mpsc::UnboundedSender<Cmd>,
    next: Arc<AtomicU64>,
    dead: Arc<AtomicBool>,
}

impl std::fmt::Debug for Cmd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Cmd") // os pedidos podem levar senha: nunca aparecem num log
    }
}

/// Cancela o pedido quando ninguém mais espera a resposta.
struct Guard(mpsc::UnboundedSender<Cmd>, u64);
impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.0.send(Cmd::Cancel(self.1));
    }
}

impl Client {
    /// Abre a ponte. Com `admin`, o sistema pede a senha uma vez e a ponte vale até o app fechar.
    pub async fn connect(admin: bool) -> Result<Self, String> {
        let mut c = os::bridge_command(admin);
        let mut child = c.spawn().map_err(|e| format!("não consegui iniciar o RustBerth: {e}"))?;
        let mut stdin = child.stdin.take().ok_or("sem entrada")?;
        let mut lines = BufReader::new(child.stdout.take().ok_or("sem saída")?).lines();
        let ready = lines.next_line().await.ok().flatten().and_then(|l| serde_json::from_str::<Value>(&l).ok());
        if ready.is_none_or(|r| r["ready"] != true) {
            let code = child.wait().await.ok().and_then(|s| s.code());
            return Err(match code {
                Some(126 | 127) if admin => "a permissão de administrador não foi dada".into(),
                _ => "o RustBerth instalado não respondeu. Ele pode ser de uma versão anterior à 0.4.0".into(),
            });
        }
        let (tx, mut rx) = mpsc::unbounded_channel::<Cmd>();
        // fraco: quando o app larga o cliente, a ponte fecha e o motor termina
        let from_child = tx.downgrade();
        let dead = Arc::new(AtomicBool::new(false));
        let died = dead.clone();
        tokio::spawn(async move {
            while let Ok(Some(l)) = lines.next_line().await {
                let Some(tx) = from_child.upgrade() else { return };
                if let Ok(v) = serde_json::from_str(&l) {
                    let _ = tx.send(Cmd::Line(v));
                }
            }
            died.store(true, Ordering::Relaxed);
            if let Some(tx) = from_child.upgrade() {
                let _ = tx.send(Cmd::Closed);
            }
        });
        tokio::spawn(async move {
            let _child = child;
            let mut waiting: HashMap<u64, mpsc::UnboundedSender<Msg>> = HashMap::new();
            let gone = || Msg::Done(Err("a conexão com o RustBerth foi encerrada".into()));
            let mut open = true;
            while let Some(cmd) = rx.recv().await {
                let line = match cmd {
                    Cmd::Call { reply, .. } if !open => {
                        let _ = reply.send(gone());
                        continue;
                    }
                    Cmd::Call { id, args, input, reply } => {
                        waiting.insert(id, reply);
                        json!({ "id": id, "args": args, "input": input })
                    }
                    Cmd::Cancel(id) => {
                        if waiting.remove(&id).is_none() {
                            continue;
                        }
                        json!({ "id": id, "cancel": true })
                    }
                    Cmd::Line(v) => {
                        let Some(id) = v["id"].as_u64() else { continue };
                        if !v["event"].is_null() {
                            if let Some(r) = waiting.get(&id) {
                                let _ = r.send(Msg::Event(v["event"].clone()));
                            }
                        } else if let Some(r) = waiting.remove(&id) {
                            let done = match v["error"].as_str() {
                                Some(e) => Err(e.to_string()),
                                None => Ok((v["code"].as_u64().unwrap_or(0) as u8, v["data"].clone())),
                            };
                            let _ = r.send(Msg::Done(done));
                        }
                        continue;
                    }
                    Cmd::Closed => {
                        open = false;
                        for (_, r) in waiting.drain() {
                            let _ = r.send(gone());
                        }
                        continue;
                    }
                };
                if stdin.write_all(format!("{line}\n").as_bytes()).await.is_err() || stdin.flush().await.is_err() {
                    open = false;
                    for (_, r) in waiting.drain() {
                        let _ = r.send(gone());
                    }
                }
            }
        });
        Ok(Self { tx, next: Arc::new(AtomicU64::new(1)), dead })
    }

    pub fn alive(&self) -> bool {
        !self.dead.load(Ordering::Relaxed)
    }

    pub fn stream(&self, args: &[&str], input: Value) -> impl Stream<Item = Msg> + Send + 'static {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (reply, rx) = mpsc::unbounded_channel();
        let _ = self.tx.send(Cmd::Call { id, args: args.iter().map(ToString::to_string).collect(), input, reply });
        let guard = Guard(self.tx.clone(), id);
        futures::stream::unfold((rx, guard, false), |(mut rx, guard, end)| async move {
            if end {
                return None;
            }
            let m = rx.recv().await.unwrap_or_else(|| Msg::Done(Err("a conexão com o RustBerth foi encerrada".into())));
            let end = matches!(m, Msg::Done(_));
            Some((m, (rx, guard, end)))
        })
    }

    /// Só o resultado, para os comandos curtos.
    pub async fn call(self, args: Vec<String>, input: Value) -> Result<(u8, Value), String> {
        use futures::StreamExt;
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let mut s = Box::pin(self.stream(&refs, input));
        while let Some(m) = s.next().await {
            if let Msg::Done(r) = m {
                return r;
            }
        }
        Err("sem resposta".into())
    }
}
