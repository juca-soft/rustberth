//! `rustberth bridge`: a CLI por entrada e saída padrão, para o aplicativo.
//!
//! Uma linha de JSON por pedido, `{"id":1,"args":["status"]}`, e uma ou mais por resposta:
//! `{"id":1,"event":{...}}` enquanto roda e `{"id":1,"code":0,"data":{...}}` ou
//! `{"id":1,"error":"..."}` no fim. `{"id":1,"cancel":true}` interrompe.
//!
//! O canal é o par de pipes entre os dois processos: não há porta nem arquivo que outro programa
//! alcance. No Linux o app a abre pelo `pkexec`, que pede a senha de administrador uma vez.

use super::{cli, Cx, Out};
use clap::Parser;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::HashMap, io::Write, path::PathBuf, sync::Arc};
use tokio::io::{AsyncBufReadExt, BufReader};

#[derive(Deserialize)]
struct Request {
    id: u64,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    input: Value,
    #[serde(default)]
    cancel: bool,
}

struct Reply(u64);

impl Out for Reply {
    fn event(&self, _: &str, data: Value) {
        write(json!({ "id": self.0, "event": data }));
    }
}

fn write(v: Value) {
    // uma escrita por linha: respostas de pedidos diferentes não se misturam
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(format!("{v}\n").as_bytes());
    let _ = out.flush();
}

pub async fn run(config_path: PathBuf, explicit: bool) {
    write(json!({ "ready": true, "version": crate::updates::CURRENT, "admin": crate::helper::is_admin() }));
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut jobs: HashMap<u64, (bool, tokio::task::JoinHandle<()>)> = HashMap::new();
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(r) = serde_json::from_str::<Request>(&line) else { continue };
        jobs.retain(|_, (_, j)| !j.is_finished());
        if r.cancel {
            if let Some((_, j)) = jobs.remove(&r.id) {
                j.abort();
            }
            continue;
        }
        let endless = r.args.first().is_some_and(|a| a == "logs");
        jobs.insert(r.id, (endless, tokio::spawn(answer(r, config_path.clone(), explicit))));
    }
    // o app fechou: uma instalação no meio termina, um log ao vivo não
    for (endless, j) in jobs.into_values() {
        if endless {
            j.abort();
        } else {
            let _ = j.await;
        }
    }
}

async fn answer(r: Request, config_path: PathBuf, explicit: bool) {
    let id = r.id;
    let parsed = match cli::Cli::try_parse_from(std::iter::once("rustberth".to_string()).chain(r.args)) {
        Ok(c) => c,
        Err(e) => return write(json!({ "id": id, "error": e.to_string() })),
    };
    let cx = Cx { config_path, json: true, yes: parsed.yes, input: r.input, out: Arc::new(Reply(id)) };
    match cli::exec(parsed.cmd, &cx, explicit).await {
        Ok(reply) => write(json!({ "id": id, "code": reply.code, "data": reply.data })),
        Err(e) => write(json!({ "id": id, "error": format!("{e:#}") })),
    }
}
