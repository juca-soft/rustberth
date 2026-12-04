//! Logs centralizados: cada linha vai para um arquivo e para um broadcast em memória
//! (assinado pelas rotas SSE).

use anyhow::Result;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex},
};
use tokio::{
    fs::OpenOptions,
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::Command,
    sync::{broadcast, Mutex as AsyncMutex},
};

/// Registro de canais de log ativos (chave = id do deploy ou "runtime:<projeto>").
#[derive(Clone, Default)]
pub struct LogHub {
    channels: Arc<Mutex<HashMap<String, broadcast::Sender<LogLine>>>>,
}

impl LogHub {
    pub fn sender(&self, key: &str) -> broadcast::Sender<LogLine> {
        let mut map = self.channels.lock().unwrap();
        map.entry(key.to_string())
            .or_insert_with(|| broadcast::channel(1024).0)
            .clone()
    }

    pub fn subscribe(&self, key: &str) -> broadcast::Receiver<LogLine> {
        self.sender(key).subscribe()
    }

    pub fn close(&self, key: &str) {
        self.channels.lock().unwrap().remove(key);
    }
}

/// Linha transmitida ao vivo: `seq` é o número da linha no arquivo (0-based),
/// o que permite ao SSE juntar histórico + ao vivo sem duplicar.
#[derive(Clone, Debug)]
pub struct LogLine {
    pub seq: u64,
    pub text: String,
}

/// Destino das linhas de log de um deploy.
#[derive(Clone)]
pub struct LogSink {
    file: Arc<AsyncMutex<(tokio::fs::File, u64)>>,
    tx: broadcast::Sender<LogLine>,
}

impl LogSink {
    pub async fn open(hub: &LogHub, key: &str, path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            tokio::fs::create_dir_all(dir).await?;
        }
        let existing = tokio::fs::read(path).await.map(|b| b.iter().filter(|c| **c == b'\n').count() as u64).unwrap_or(0);
        let file = OpenOptions::new().create(true).append(true).open(path).await?;
        Ok(Self { file: Arc::new(AsyncMutex::new((file, existing))), tx: hub.sender(key) })
    }

    pub async fn line(&self, msg: impl AsRef<str>) {
        let ts = chrono::Local::now().format("%H:%M:%S");
        // uma mensagem = uma linha (quebras internas viram espaço)
        let text = format!("[{ts}] {}", msg.as_ref().replace(['\r', '\n'], " "));
        let mut guard = self.file.lock().await;
        let (f, seq) = &mut *guard;
        let _ = f.write_all(text.as_bytes()).await;
        let _ = f.write_all(b"\n").await;
        let _ = self.tx.send(LogLine { seq: *seq, text });
        *seq += 1;
    }

    pub async fn info(&self, msg: impl AsRef<str>) {
        self.line(format!("▸ {}", msg.as_ref())).await
    }
}

/// Monta um `Command` de shell multiplataforma para um comando digitado pelo usuário
/// (`install_cmd`, `build_cmd`...).
pub fn shell(cmdline: &str) -> Command {
    #[cfg(windows)]
    {
        let mut c = Command::new("cmd.exe");
        c.args(["/D", "/S", "/C", cmdline]);
        c
    }
    #[cfg(not(windows))]
    {
        let mut c = Command::new("sh");
        c.args(["-c", cmdline]);
        c
    }
}

/// Executa um comando, enviando stdout/stderr linha a linha para o `LogSink`.
/// Falha se o código de saída for diferente de zero.
pub async fn run_logged(mut cmd: Command, cwd: &Path, env: &[(String, String)], log: &LogSink) -> Result<()> {
    cmd.current_dir(cwd)
        .envs(env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    #[cfg(windows)]
    {
        // Não abrir janela de console para cada comando de build.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd.spawn()?;
    let out = child.stdout.take().unwrap();
    let err = child.stderr.take().unwrap();

    let l1 = log.clone();
    let t1 = tokio::spawn(async move {
        let mut r = BufReader::new(out).lines();
        while let Ok(Some(l)) = r.next_line().await {
            l1.line(l).await;
        }
    });
    let l2 = log.clone();
    let t2 = tokio::spawn(async move {
        let mut r = BufReader::new(err).lines();
        while let Ok(Some(l)) = r.next_line().await {
            l2.line(l).await;
        }
    });

    let status = child.wait().await?;
    let _ = tokio::join!(t1, t2);
    if !status.success() {
        anyhow::bail!("comando terminou com {status}");
    }
    Ok(())
}

pub fn runtime_log_path(project_dir: &Path) -> PathBuf {
    project_dir.join("logs").join("runtime.log")
}

/// Rotaciona o runtime.log quando passa de 10 MB (mantém .1, .2, .3).
pub fn rotate_if_needed(path: &Path) {
    const MAX: u64 = 10 * 1024 * 1024;
    let Ok(meta) = std::fs::metadata(path) else { return };
    if meta.len() < MAX {
        return;
    }
    for i in (1..3).rev() {
        let _ = std::fs::rename(path.with_extension(format!("log.{i}")), path.with_extension(format!("log.{}", i + 1)));
    }
    let _ = std::fs::rename(path, path.with_extension("log.1"));
}
