//! Streams SSE de logs.

use crate::{error::ApiResult, logs::runtime_log_path, repo, state::AppState};
use axum::{
    extract::{Path, State},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse,
    },
};
use futures::{stream, Stream, StreamExt};
use std::{convert::Infallible, time::Duration};
use tokio::io::{AsyncBufReadExt, AsyncSeekExt, BufReader};
use tokio_stream::wrappers::BroadcastStream;

type SseStream = axum::response::Response;

/// Logs de um deploy: reenvia o arquivo e depois segue ao vivo.
pub async fn deploy_logs(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<SseStream> {
    let dep = repo::get_deployment(&st.db, &id).await?;
    let project = repo::get_project(&st.db, &dep.project_id).await?;
    let path = st.cfg.project_dir(&project.slug).join("logs").join(format!("{id}.log"));

    // assina antes de ler o arquivo para não perder linhas no meio
    let rx = st.logs.subscribe(&id);
    let history = tokio::fs::read_to_string(&path).await.unwrap_or_default();
    let history_lines: Vec<String> = history.lines().map(str::to_owned).collect();
    let skip = history_lines.len() as u64;
    // linhas ao vivo que já estavam no arquivo lido são descartadas pelo seq
    let live = BroadcastStream::new(rx)
        .filter_map(move |r| async move { r.ok().filter(|l| l.seq >= skip).map(|l| l.text) });

    let finished = matches!(
        dep.status,
        crate::models::DeployStatus::Ready
            | crate::models::DeployStatus::Failed
            | crate::models::DeployStatus::Cancelled
            | crate::models::DeployStatus::Superseded
    );

    let hist = stream::iter(history_lines);
    let s: std::pin::Pin<Box<dyn Stream<Item = String> + Send>> = if finished {
        Box::pin(hist.chain(stream::once(async { "[fim]".to_string() })))
    } else {
        Box::pin(hist.chain(live))
    };
    let events = s.map(|l| Ok::<_, Infallible>(Event::default().data(l)));
    Ok(Sse::new(events).keep_alive(KeepAlive::default()).into_response())
}

/// Logs de execução: tail -f do runtime.log.
pub async fn runtime_logs(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<SseStream> {
    let project = repo::get_project(&st.db, &id).await?;
    let path = runtime_log_path(&st.cfg.project_dir(&project.slug));

    let s = async_stream_tail(path, 200);
    let events = s.map(|l| Ok::<_, Infallible>(Event::default().data(l)));
    Ok(Sse::new(events).keep_alive(KeepAlive::default()).into_response())
}

/// Envia as últimas `last` linhas e depois acompanha o crescimento do arquivo.
fn async_stream_tail(path: std::path::PathBuf, last: usize) -> impl Stream<Item = String> + Send {
    stream::unfold(
        (path, None::<(BufReader<tokio::fs::File>, u64)>, Some(last)),
        |(path, mut reader, mut initial)| async move {
            loop {
                if reader.is_none() {
                    match tokio::fs::File::open(&path).await {
                        Ok(mut f) => {
                            let len = f.metadata().await.map(|m| m.len()).unwrap_or(0);
                            // aproxima "últimas N linhas" pegando os últimos ~N*200 bytes
                            if let Some(n) = initial.take() {
                                let start = len.saturating_sub((n as u64) * 200);
                                let _ = f.seek(std::io::SeekFrom::Start(start)).await;
                                let mut r = BufReader::new(f);
                                if start > 0 {
                                    let mut discard = String::new();
                                    let _ = r.read_line(&mut discard).await; // linha cortada
                                }
                                reader = Some((r, len));
                            } else {
                                reader = Some((BufReader::new(f), 0));
                            }
                        }
                        Err(_) => {
                            tokio::time::sleep(Duration::from_secs(1)).await;
                            continue;
                        }
                    }
                }
                let (r, _) = reader.as_mut().unwrap();
                let mut line = String::new();
                match r.read_line(&mut line).await {
                    Ok(0) => {
                        // arquivo rotacionado/truncado? reabre
                        let pos = r.stream_position().await.unwrap_or(0);
                        let len = tokio::fs::metadata(&path).await.map(|m| m.len()).unwrap_or(0);
                        if len < pos {
                            reader = None;
                        }
                        tokio::time::sleep(Duration::from_millis(500)).await;
                    }
                    Ok(_) => {
                        let l = line.trim_end_matches(['\r', '\n']).to_string();
                        return Some((l, (path, reader, initial)));
                    }
                    Err(_) => {
                        reader = None;
                        tokio::time::sleep(Duration::from_secs(1)).await;
                    }
                }
            }
        },
    )
}
