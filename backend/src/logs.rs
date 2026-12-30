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

    #[cfg(unix)]
    cmd.process_group(0);

    let mut child = cmd.spawn()?;
    // Cancelar o deploy descarta este future: o grupo inteiro (npm, node, docker...) sai junto.
    let mut tree = KillOnDrop(child.id());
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
    tree.0 = None;
    let _ = tokio::join!(t1, t2);
    if !status.success() {
        anyhow::bail!("comando terminou com {status}");
    }
    Ok(())
}

struct KillOnDrop(Option<u32>);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        let Some(pid) = self.0 else { return };
        #[cfg(unix)]
        unsafe {
            libc::kill(-(pid as i32), libc::SIGKILL);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let _ = std::process::Command::new("taskkill")
                .args(["/F", "/T", "/PID", &pid.to_string()])
                .creation_flags(0x0800_0000)
                .output();
        }
    }
}

/// `runtime.log` em produção; `runtime-<preview>.log` num preview.
pub fn runtime_log_path(project_dir: &Path, preview: Option<&str>) -> PathBuf {
    let name = preview.map_or("runtime.log".to_string(), |p| format!("runtime-{p}.log"));
    project_dir.join("logs").join(name)
}

const MAX_RUNTIME_LOG: u64 = 10 * 1024 * 1024;

/// Rotaciona o runtime.log quando passa de 10 MB (mantém .1, .2, .3).
/// Só com o processo parado: quem está escrevendo continuaria no arquivo renomeado.
pub fn rotate_if_needed(path: &Path) {
    let Ok(meta) = std::fs::metadata(path) else { return };
    if meta.len() < MAX_RUNTIME_LOG {
        return;
    }
    shift_rotated(path);
    let _ = std::fs::rename(path, path.with_extension("log.1"));
}

/// Mesma rotação com o processo escrevendo: copia e esvazia. Quem escreve abriu em modo append,
/// então continua do começo do arquivo vazio.
fn rotate_live(path: &Path) {
    let Ok(meta) = std::fs::metadata(path) else { return };
    if meta.len() < MAX_RUNTIME_LOG {
        return;
    }
    shift_rotated(path);
    if std::fs::copy(path, path.with_extension("log.1")).is_ok() {
        let _ = std::fs::OpenOptions::new().write(true).open(path).and_then(|f| f.set_len(0));
    }
}

fn shift_rotated(path: &Path) {
    for i in (1..3).rev() {
        let _ = std::fs::rename(path.with_extension(format!("log.{i}")), path.with_extension(format!("log.{}", i + 1)));
    }
}

/// Rotaciona os logs de execução e apaga os que passaram da retenção.
pub fn maintain(projects_dir: &Path, retention_days: u64) {
    let limit = std::time::Duration::from_secs(retention_days * 86_400);
    for project in std::fs::read_dir(projects_dir).into_iter().flatten().flatten() {
        for f in std::fs::read_dir(project.path().join("logs")).into_iter().flatten().flatten() {
            let (path, name) = (f.path(), f.file_name().to_string_lossy().to_string());
            let old = f.metadata().and_then(|m| m.modified()).ok().and_then(|m| m.elapsed().ok()).is_some_and(|a| a > limit);
            if old {
                let _ = std::fs::remove_file(&path);
            } else if name.starts_with("runtime") && name.ends_with(".log") {
                rotate_live(&path);
            }
        }
    }
}

#[derive(Debug, serde::Serialize)]
pub struct Match {
    /// Arquivo de origem (`runtime.log`, `<deploy>.log`).
    pub file: String,
    pub line: usize,
    pub text: String,
}

/// Linhas que contêm `query` (sem diferenciar maiúsculas), das mais novas para as mais antigas.
pub fn search(files: &[PathBuf], query: &str, limit: usize) -> Vec<Match> {
    use std::io::BufRead;
    let needle = query.to_lowercase();
    let mut out: Vec<Match> = vec![];
    for path in files {
        let Ok(f) = std::fs::File::open(path) else { continue };
        let file = path.file_name().unwrap_or_default().to_string_lossy().to_string();
        // guarda só as últimas `limit` do arquivo
        let mut hits = std::collections::VecDeque::new();
        for (i, raw) in std::io::BufReader::new(f).split(b'\n').enumerate() {
            let Ok(raw) = raw else { break };
            let text = String::from_utf8_lossy(&raw);
            if text.to_lowercase().contains(&needle) {
                if hits.len() == limit {
                    hits.pop_front();
                }
                hits.push_back(Match { file: file.clone(), line: i + 1, text: text.trim_end().chars().take(2000).collect() });
            }
        }
        out.extend(hits.into_iter().rev().take(limit - out.len()));
        if out.len() >= limit {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busca_e_retencao() {
        let root = std::env::temp_dir().join(format!("rb-logs-{}", uuid::Uuid::new_v4()));
        let logs = root.join("site").join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        let rt = logs.join("runtime.log");
        std::fs::write(&rt, "ok\nERRO um\nerro dois\n").unwrap();
        let hits = search(&[logs.join("nao-existe.log"), rt.clone()], "Erro", 10);
        assert_eq!(hits.iter().map(|h| h.line).collect::<Vec<_>>(), vec![3, 2]);
        assert_eq!(search(&[rt.clone()], "erro", 1)[0].line, 3);

        // passou de 10 MB: esvazia o arquivo aberto e guarda a cópia
        std::fs::write(&rt, vec![b'x'; MAX_RUNTIME_LOG as usize + 1]).unwrap();
        maintain(&root, 30);
        assert_eq!(std::fs::metadata(&rt).unwrap().len(), 0);
        assert!(logs.join("runtime.log.1").exists());
        // retenção vencida: apaga
        let f = std::fs::File::options().write(true).open(logs.join("runtime.log.1")).unwrap();
        f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(40 * 86_400)).unwrap();
        maintain(&root, 30);
        assert!(!logs.join("runtime.log.1").exists() && rt.exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn cancelar_mata_o_grupo() {
        let dir = std::env::temp_dir().join(format!("rb-kill-{}", uuid::Uuid::new_v4()));
        let log = LogSink::open(&LogHub::default(), "x", &dir.join("a.log")).await.unwrap();
        // o neto grava o pid e dorme
        let run = run_logged(shell("sh -c 'echo $$ > pid; sleep 60' & wait"), &dir, &[], &log);
        let _ = tokio::time::timeout(std::time::Duration::from_millis(700), run).await;
        let pid: i32 = std::fs::read_to_string(dir.join("pid")).unwrap().trim().parse().unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        let state = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        assert!(state.is_empty() || state.contains(") Z"), "ainda vivo: {state}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
