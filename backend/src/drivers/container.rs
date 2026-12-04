//! Driver `container`: usa o CLI do docker/podman.
//! No Windows, o engine roda dentro do WSL2 (`wsl -d Ubuntu -- docker`), e os caminhos
//! são convertidos de `C:\...` para `/mnt/c/...`.

use super::{BerthDriver, BuildOutput, DeployCtx};
use crate::{
    config::Config,
    logs::{rotate_if_needed, run_logged, runtime_log_path, LogSink},
    models::{DriverKind, Project, RuntimeStatus},
};
use anyhow::{bail, Context, Result};
use async_trait::async_trait;
use std::{
    collections::HashMap,
    path::Path,
    process::Stdio,
    sync::{Arc, Mutex},
};
use tokio::{process::Command, task::JoinHandle};

pub struct ContainerDriver {
    cfg: Arc<Config>,
    /// Tarefas `docker logs -f` que alimentam o runtime.log.
    followers: Mutex<HashMap<String, JoinHandle<()>>>,
}

impl ContainerDriver {
    pub fn new(cfg: Arc<Config>) -> Self {
        Self { cfg, followers: Mutex::new(HashMap::new()) }
    }

    fn engine(&self) -> Command {
        let parts = &self.cfg.container.command;
        let mut c = Command::new(&parts[0]);
        c.args(&parts[1..]);
        c.stdin(Stdio::null());
        #[cfg(windows)]
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        c
    }

    /// Converte o caminho para o formato que o engine enxerga.
    fn engine_path(&self, p: &Path) -> String {
        if self.cfg.container.via_wsl() {
            windows_to_wsl(&p.display().to_string())
        } else {
            p.display().to_string()
        }
    }

    fn container_name(project: &Project) -> String {
        format!("rb-{}", project.slug)
    }

    async fn engine_out(&self, args: &[&str]) -> Result<String> {
        let out = self.engine().args(args).output().await?;
        if !out.status.success() {
            bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    }
}

/// `C:\rustberth\data` → `/mnt/c/rustberth/data`
pub fn windows_to_wsl(p: &str) -> String {
    let p = p.trim_start_matches(r"\\?\");
    let bytes = p.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' {
        let drive = (bytes[0] as char).to_ascii_lowercase();
        format!("/mnt/{drive}{}", p[2..].replace('\\', "/"))
    } else {
        p.replace('\\', "/")
    }
}

#[async_trait]
impl BerthDriver for ContainerDriver {
    fn kind(&self) -> DriverKind {
        DriverKind::Container
    }

    async fn build(&self, ctx: &DeployCtx, log: &LogSink) -> Result<BuildOutput> {
        let wd = ctx.work_dir();
        let dockerfile = wd.join(&ctx.project.dockerfile_path);
        if !dockerfile.exists() {
            // TODO(fase 3): gerar Dockerfile a partir de templates (Node/Hono, Python).
            bail!("Dockerfile não encontrado: {}", dockerfile.display());
        }
        let tag = format!("rustberth/{}:{}", ctx.project.slug, &ctx.deployment_id[..8]);
        log.info(format!("docker build → {tag}")).await;

        let mut c = self.engine();
        c.args(["build", "-t", &tag, "-f"])
            .arg(self.engine_path(&dockerfile))
            .args(["--label", &format!("rustberth.project={}", ctx.project.slug)]);
        // Env vars de build viram --build-arg (o Dockerfile precisa declarar ARG).
        for (k, v) in &ctx.build_env {
            c.args(["--build-arg", &format!("{k}={v}")]);
        }
        c.arg(self.engine_path(&wd));
        run_logged(c, &wd, &[], log).await.context("docker build falhou")?;
        Ok(BuildOutput { image_tag: Some(tag) })
    }

    async fn start(&self, ctx: &DeployCtx, log: &LogSink) -> Result<()> {
        let tag = ctx.image_tag.as_deref().context("deploy sem imagem")?;
        let cport = ctx.project.container_port.context("container_port não definido")?;
        let name = Self::container_name(&ctx.project);

        // Mesma porta no host → o antigo precisa sair antes (há alguns segundos fora do ar).
        // TODO(fase 2): blue/green com porta temporária + troca no ingress.
        self.stop(&ctx.project).await?;

        let env_dir = ctx.project_dir.join("env");
        tokio::fs::create_dir_all(&env_dir).await?;
        let env_file = env_dir.join(format!("{}.env", ctx.deployment_id));
        let body: String = ctx.runtime_env.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
        tokio::fs::write(&env_file, body).await?;

        let mut c = self.engine();
        c.args(["run", "-d", "--name", &name, "--restart", "unless-stopped"])
            .args(["-p", &format!("127.0.0.1:{}:{}", ctx.port(), cport)])
            .args(["--label", &format!("rustberth.project={}", ctx.project.slug)])
            .arg("--env-file")
            .arg(self.engine_path(&env_file))
            .arg(tag);
        let res = run_logged(c, &ctx.work_dir(), &[], log).await;
        let _ = tokio::fs::remove_file(&env_file).await; // segredo não fica em disco
        res.context("docker run falhou")?;
        log.info(format!("container {name} em 127.0.0.1:{}", ctx.port())).await;

        // Segue os logs do container para o runtime.log.
        let log_path = runtime_log_path(&ctx.project_dir);
        let mut follow = self.engine();
        follow.args(["logs", "-f", "--since", "1s", &name]);
        let handle = tokio::spawn(follow_into_file(follow, log_path));
        if let Some(old) = self.followers.lock().unwrap().insert(ctx.project.id.clone(), handle) {
            old.abort();
        }
        Ok(())
    }

    async fn stop(&self, project: &Project) -> Result<()> {
        if let Some(h) = self.followers.lock().unwrap().remove(&project.id) {
            h.abort();
        }
        let _ = self.engine_out(&["rm", "-f", &Self::container_name(project)]).await;
        Ok(())
    }

    async fn status(&self, project: &Project) -> Result<RuntimeStatus> {
        let name = Self::container_name(project);
        match self
            .engine_out(&["inspect", "-f", "{{.State.Running}} {{.State.Pid}} {{.RestartCount}}", &name])
            .await
        {
            Ok(s) => {
                let mut it = s.split_whitespace();
                let running = it.next() == Some("true");
                let pid = it.next().and_then(|p| p.parse().ok());
                let restarts: u32 = it.next().and_then(|r| r.parse().ok()).unwrap_or(0);
                Ok(if running && restarts < 5 {
                    RuntimeStatus::Running { pid }
                } else if running {
                    RuntimeStatus::Crashloop { restarts }
                } else {
                    RuntimeStatus::Stopped
                })
            }
            Err(_) => Ok(RuntimeStatus::Stopped),
        }
    }

    async fn cleanup(&self, _project: &Project, image_tag: Option<&str>) {
        if let Some(tag) = image_tag {
            let _ = self.engine_out(&["rmi", tag]).await;
        }
    }
}

async fn follow_into_file(mut cmd: Command, path: std::path::PathBuf) {
    use tokio::io::AsyncWriteExt;
    rotate_if_needed(&path);
    let Ok(file) = tokio::fs::OpenOptions::new().create(true).append(true).open(&path).await else {
        return;
    };
    let Ok(file2) = file.try_clone().await else { return };
    let (Ok(out), Ok(err)) = (file.into_std().await.try_clone(), file2.into_std().await.try_clone()) else {
        return;
    };
    // kill_on_drop: ao abortar a tarefa (stop), o `docker logs -f` também morre.
    cmd.stdout(Stdio::from(out)).stderr(Stdio::from(err)).kill_on_drop(true);
    if let Ok(mut child) = cmd.spawn() {
        let _ = child.wait().await;
    }
    if let Ok(mut f) = tokio::fs::OpenOptions::new().append(true).open(&path).await {
        let _ = f.write_all(b"[rustberth] fim do docker logs\n").await;
    }
}

#[cfg(test)]
mod tests {
    use super::windows_to_wsl;

    #[test]
    fn wsl_paths() {
        assert_eq!(windows_to_wsl(r"C:\rustberth\data"), "/mnt/c/rustberth/data");
        assert_eq!(windows_to_wsl(r"\\?\D:\x\y"), "/mnt/d/x/y");
        assert_eq!(windows_to_wsl("/srv/rb"), "/srv/rb");
    }
}
