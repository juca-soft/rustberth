//! Driver `container`: usa o CLI do docker/podman.
//! No Windows, o engine roda dentro do WSL2 (`wsl -d Ubuntu -- docker`), e os caminhos
//! são convertidos de `C:\...` para `/mnt/c/...`.

use super::{BerthDriver, BuildOutput, DeployCtx, Usage};
use crate::{
    config::Config,
    imagegen,
    logs::{run_logged, LogSink},
    models::{slugify, DriverKind, Project, RuntimeStatus},
};
use anyhow::{bail, Context, Result};
use async_trait::async_trait;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{process::Command, task::JoinHandle};

pub struct ContainerDriver {
    cfg: Arc<Config>,
    /// Tarefas `docker logs -f` que alimentam o runtime.log, por nome de container.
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

    /// Um container por versão: `rb-<instância>-<deploy>`.
    fn container_name(ctx: &DeployCtx) -> String {
        format!("rb-{}-{}", ctx.key, &ctx.deployment_id[..8])
    }

    /// Containers de uma instância. Os criados antes dos previews não têm o rótulo `rustberth.key`.
    async fn containers_of(&self, project: &Project, key: &str) -> Result<Vec<String>> {
        let filter = format!("label=rustberth.project={}", project.slug);
        let out = self
            .engine_out(&["ps", "-a", "--filter", &filter, "--format", PS_FORMAT])
            .await?;
        Ok(out
            .lines()
            .filter_map(|l| {
                let (name, k) = parse_ps(l)?;
                (k.unwrap_or(&project.slug) == key).then(|| name.to_string())
            })
            .collect())
    }

    async fn remove(&self, name: &str, grace: Duration) -> Result<()> {
        if !grace.is_zero() {
            let _ = self.engine_out(&["stop", "-t", &grace.as_secs().to_string(), name]).await;
        }
        let r = self.engine_out(&["rm", "-f", name]).await;
        if let Some(h) = self.followers.lock().unwrap().remove(name) {
            h.abort();
        }
        r.map(|_| ())
    }

    fn follow(&self, name: &str, log_path: std::path::PathBuf) {
        let mut follow = self.engine();
        follow.args(["logs", "-f", "--since", "1s", name]);
        let handle = tokio::spawn(follow_into_file(follow, log_path));
        if let Some(old) = self.followers.lock().unwrap().insert(name.to_string(), handle) {
            old.abort();
        }
    }

    // ------------------------------------------------------------ Compose

    fn compose_cmd(&self, ctx: &DeployCtx, file: &Path) -> Command {
        let mut c = self.engine();
        c.args(["compose", "-p", &format!("rb-{}", ctx.key), "-f"]).arg(self.engine_path(file));
        c
    }

    /// Compose do repositório resolvido e adaptado (portas, nomes, rótulos, limites), num arquivo
    /// só do dono. Tem valores de variáveis: quem chama apaga depois de usar.
    async fn resolve_compose(&self, ctx: &DeployCtx, tag: &str) -> Result<(PathBuf, Resolved)> {
        let file = ctx.work_dir().join(&ctx.project.dockerfile_path);
        if !file.exists() {
            bail!("não encontrei {} no repositório", ctx.project.dockerfile_path);
        }
        let mut c = self.compose_cmd(ctx, &file);
        c.args(["config", "--format", "json"]).current_dir(ctx.work_dir()).envs(self.compose_env(ctx));
        let out = c.output().await.context("não consegui executar o docker compose")?;
        if !out.status.success() {
            bail!("docker compose config: {}", String::from_utf8_lossy(&out.stderr).trim());
        }
        let config = serde_json::from_slice(&out.stdout).context("resposta inesperada do docker compose config")?;
        let resolved = adapt_compose(config, ctx, tag)?;
        let dir = ctx.project_dir.join("env");
        tokio::fs::create_dir_all(&dir).await?;
        let path = dir.join(format!("{}.compose.json", ctx.deployment_id));
        write_private(&path, &resolved.json.to_string())?;
        Ok((path, resolved))
    }

    /// Variáveis para os `${VAR}` do arquivo. O WSLENV leva as do Windows para dentro do WSL.
    fn compose_env(&self, ctx: &DeployCtx) -> Vec<(String, String)> {
        let mut env = ctx.build_env.clone();
        env.extend(ctx.runtime_env.iter().cloned());
        if self.cfg.container.via_wsl() {
            env.push(("WSLENV".into(), env.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>().join(":")));
        }
        env
    }

    async fn compose(&self, ctx: &DeployCtx, tag: &str, args: &[&str], log: &LogSink) -> Result<Resolved> {
        let (file, resolved) = self.resolve_compose(ctx, tag).await?;
        let mut c = self.compose_cmd(ctx, &file);
        c.arg("--project-directory").arg(self.engine_path(&ctx.work_dir())).args(args);
        let r = run_logged(c, &ctx.work_dir(), &[], log).await;
        let _ = tokio::fs::remove_file(&file).await;
        r.with_context(|| format!("docker compose {} falhou", args[0]))?;
        Ok(resolved)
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
        let tag = format!("rustberth/{}:{}", ctx.project.slug, &ctx.deployment_id[..8]);
        if is_compose(&ctx.project) {
            log.info(format!("docker compose build ({})", ctx.project.dockerfile_path)).await;
            self.compose(ctx, &tag, &["build"], log).await?;
            return Ok(BuildOutput { image_tag: Some(tag) });
        }
        let own = wd.join(&ctx.project.dockerfile_path);
        let keys: Vec<String> = ctx.build_env.iter().map(|(k, _)| k.clone()).collect();

        let (dockerfile, context, args) = if own.exists() {
            // Só o que o Dockerfile declara com ARG: o resto não teria efeito.
            let declared = imagegen::declared_args(&tokio::fs::read_to_string(&own).await?);
            (own, wd.clone(), keys.into_iter().filter(|k| declared.contains(k)).collect::<Vec<_>>())
        } else {
            let gen = imagegen::generate(&ctx.project, &ctx.release_dir, &wd, &keys)?;
            let context = if gen.from_root { ctx.release_dir.clone() } else { wd.clone() };
            log.info("sem Dockerfile no repositório: usando um gerado").await;
            if let Some(f) = COMPOSE_FILES.iter().find(|f| wd.join(f).exists()) {
                log.info(format!("há um {f}. Para usá-lo, troque o arquivo do container para {f} nas configurações do projeto")).await;
            }
            for l in gen.dockerfile.lines().filter(|l| !l.is_empty()) {
                log.line(format!("  {l}")).await;
            }
            // dentro do contexto (a release é uma cópia): fora dele o engine do WSL poderia não enxergar
            let file = context.join(".rustberth.Dockerfile");
            tokio::fs::write(&file, gen.dockerfile).await?;
            let ignore = context.join(".dockerignore");
            if !ignore.exists() {
                tokio::fs::write(&ignore, format!("{}.rustberth.Dockerfile\n", imagegen::DOCKERIGNORE)).await?;
            }
            (file, context, keys)
        };

        log.info(format!("docker build → {tag}")).await;
        let mut c = self.engine();
        c.args(["build", "-t", &tag, "-f"])
            .arg(self.engine_path(&dockerfile))
            .args(["--label", &format!("rustberth.project={}", ctx.project.slug)]);
        // `--build-arg CHAVE` lê o valor do ambiente do CLI, então ele não aparece na lista de
        // processos. O ambiente do Windows não chega ao WSL: lá o valor vai no argumento.
        let env: Vec<(String, String)> = ctx.build_env.iter().filter(|(k, _)| args.contains(k)).cloned().collect();
        for (k, v) in &env {
            if self.cfg.container.via_wsl() {
                c.args(["--build-arg", &format!("{k}={v}")]);
            } else {
                c.args(["--build-arg", k]);
            }
        }
        c.arg(self.engine_path(&context));
        run_logged(c, &wd, &env, log).await.context("docker build falhou")?;
        Ok(BuildOutput { image_tag: Some(tag) })
    }

    /// Um Compose costuma ter banco com volume: duas cópias no mesmo volume corromperiam os dados.
    fn side_by_side(&self, project: &Project) -> bool {
        !is_compose(project)
    }

    async fn adopt(&self, ctx: &DeployCtx, log: &LogSink) -> bool {
        let names = self.containers_of(&ctx.project, &ctx.key).await.unwrap_or_default();
        // antes dos previews o container se chamava só rb-<slug>
        let legacy = format!("rb-{}", ctx.key);
        let mine: Vec<&String> = if is_compose(&ctx.project) {
            names.iter().filter(|n| !is_version_of(n, &ctx.key)).collect()
        } else {
            let own = Self::container_name(ctx);
            names.iter().filter(|n| **n == own || **n == legacy).collect()
        };
        let mut up = false;
        for name in &mine {
            if self.engine_out(&["inspect", "-f", "{{.State.Running}}", name]).await.is_ok_and(|s| s.trim() == "true") {
                up = true;
                self.follow(name, ctx.runtime_log.clone());
            }
        }
        // o serviço pode ter caído entre virar o tráfego e encerrar a versão anterior
        if up && !is_compose(&ctx.project) && !mine.iter().any(|n| **n == legacy) {
            self.retire(ctx, log).await;
        }
        up
    }

    async fn start(&self, ctx: &DeployCtx, log: &LogSink) -> Result<()> {
        let tag = ctx.image_tag.as_deref().context("deploy sem imagem")?;
        if is_compose(&ctx.project) {
            // o projeto usava Dockerfile: o container dele não faz parte deste Compose
            for name in self.containers_of(&ctx.project, &ctx.key).await? {
                if is_version_of(&name, &ctx.key) {
                    self.remove(&name, Duration::from_secs(10)).await?;
                }
            }
            let r = self.compose(ctx, tag, &["up", "-d", "--no-build", "--remove-orphans"], log).await?;
            log.info(format!("serviço {} em 127.0.0.1:{}", r.service, ctx.port())).await;
            for (name, key) in self.engine_out(&["ps", "--filter", "label=rustberth.key", "--format", PS_FORMAT]).await?.lines().filter_map(parse_ps) {
                if key == Some(ctx.key.as_str()) {
                    self.follow(name, ctx.runtime_log.clone());
                }
            }
            return Ok(());
        }
        let cport = ctx.project.container_port.context("container_port não definido")?;
        let name = Self::container_name(ctx);
        // sobra de uma tentativa anterior da mesma versão
        let _ = self.remove(&name, Duration::ZERO).await;

        let env_dir = ctx.project_dir.join("env");
        tokio::fs::create_dir_all(&env_dir).await?;
        let env_file = env_dir.join(format!("{}.env", ctx.deployment_id));
        // o --env-file não aceita valor com quebra de linha
        for (k, v) in &ctx.runtime_env {
            if v.contains(['\n', '\r']) {
                bail!("a variável {k} tem quebra de linha, o que o Docker não aceita. Guarde o valor em base64");
            }
        }
        let body: String = ctx.runtime_env.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
        write_private(&env_file, &body)?;

        let mut c = self.engine();
        c.args(["run", "-d", "--name", &name, "--restart", "unless-stopped"])
            .args(["-p", &format!("127.0.0.1:{}:{}", ctx.port(), cport)])
            .args(["--label", &format!("rustberth.project={}", ctx.project.slug)])
            .args(["--label", &format!("rustberth.key={}", ctx.key)]);
        if let Some(cpu) = ctx.project.cpu_limit {
            c.args(["--cpus", &format!("{cpu}")]);
        }
        if let Some(mb) = ctx.project.memory_limit_mb {
            c.args(["--memory", &format!("{mb}m")]);
        }
        c.arg("--env-file").arg(self.engine_path(&env_file)).arg(tag);
        let res = run_logged(c, &ctx.project_dir, &[], log).await;
        let _ = tokio::fs::remove_file(&env_file).await; // segredo não fica em disco
        res.context("docker run falhou")?;
        log.info(format!("container {name} em 127.0.0.1:{}", ctx.port())).await;
        self.follow(&name, ctx.runtime_log.clone());
        Ok(())
    }

    async fn alive(&self, ctx: &DeployCtx) -> bool {
        if is_compose(&ctx.project) {
            return true;
        }
        match self
            .engine_out(&["inspect", "-f", "{{.State.Running}} {{.RestartCount}}", &Self::container_name(ctx)])
            .await
        {
            // reiniciou logo depois de subir: caiu
            Ok(s) => s.trim() == "true 0",
            Err(_) => false,
        }
    }

    async fn retire(&self, ctx: &DeployCtx, log: &LogSink) {
        let keep = Self::container_name(ctx);
        for name in self.containers_of(&ctx.project, &ctx.key).await.unwrap_or_default() {
            if name != keep {
                log.info(format!("encerrando a versão anterior ({name})")).await;
                if let Err(e) = self.remove(&name, Duration::from_secs(10)).await {
                    log.line(format!("não consegui remover {name}: {e:#}")).await;
                }
            }
        }
    }

    async fn discard(&self, ctx: &DeployCtx) {
        let _ = self.remove(&Self::container_name(ctx), Duration::ZERO).await;
    }

    async fn stop(&self, project: &Project, key: &str) -> Result<()> {
        for name in self.containers_of(project, key).await? {
            self.remove(&name, Duration::from_secs(10)).await?;
        }
        Ok(())
    }

    async fn status(&self, project: &Project, key: &str) -> Result<RuntimeStatus> {
        let names = match self.containers_of(project, key).await {
            Ok(n) => n,
            Err(e) => return Ok(RuntimeStatus::Unknown { detail: format!("Docker não respondeu: {e}") }),
        };
        let Some(name) = names.first() else { return Ok(RuntimeStatus::Stopped) };
        let s = self
            .engine_out(&["inspect", "-f", "{{.State.Running}} {{.State.Pid}} {{.RestartCount}}", name])
            .await
            .unwrap_or_default();
        let mut it = s.split_whitespace();
        let running = it.next() == Some("true");
        let pid = it.next().and_then(|p| p.parse().ok());
        let restarts: u32 = it.next().and_then(|r| r.parse().ok()).unwrap_or(0);
        Ok(if restarts >= 5 {
            RuntimeStatus::Crashloop { restarts }
        } else if running {
            RuntimeStatus::Running { pid }
        } else {
            RuntimeStatus::Stopped
        })
    }

    async fn usage(&self) -> Vec<(String, Usage)> {
        let Ok(list) = self
            .engine_out(&["ps", "--filter", "label=rustberth.key", "--format", PS_FORMAT])
            .await
        else {
            return vec![];
        };
        let keys: HashMap<&str, &str> = list.lines().filter_map(parse_ps).filter_map(|(n, k)| Some((n, k?))).collect();
        if keys.is_empty() {
            return vec![];
        }
        let mut args = vec!["stats", "--no-stream", "--format", "{{.Name}} {{.CPUPerc}} {{.MemUsage}}"];
        args.extend(keys.keys());
        let out = self.engine_out(&args).await.unwrap_or_default();
        out.lines()
            .filter_map(|l| {
                let mut f = l.splitn(3, ' ');
                let key = keys.get(f.next()?)?.to_string();
                let cpu = f.next()?.trim().trim_end_matches('%').parse().ok();
                let memory_mb = parse_size_mb(f.next()?.split('/').next()?)?;
                Some((key, Usage { cpu_percent: cpu, memory_mb }))
            })
            .collect()
    }

    async fn cleanup(&self, _project: &Project, image_tag: Option<&str>) {
        let Some((repo, version)) = image_tag.and_then(|t| t.rsplit_once(':')) else { return };
        // num Compose, cada serviço com build tem a sua: rustberth/<slug>-<serviço>:<versão>
        for filter in [format!("reference={repo}:{version}"), format!("reference={repo}-*:{version}")] {
            let list = self.engine_out(&["images", "--filter", &filter, "--format", "{{.Repository}}:{{.Tag}}"]).await;
            for image in list.unwrap_or_default().lines().filter(|l| !l.trim().is_empty()) {
                let _ = self.engine_out(&["rmi", image.trim()]).await;
            }
        }
    }
}

async fn follow_into_file(mut cmd: Command, path: std::path::PathBuf) {
    use tokio::io::AsyncWriteExt;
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

pub const COMPOSE_FILES: &[&str] = &["compose.yaml", "compose.yml", "docker-compose.yaml", "docker-compose.yml"];

/// `rb-<instância>-<deploy>` ou o antigo `rb-<instância>`. Os do Compose são `rb-<instância>-<serviço>-1`.
fn is_version_of(name: &str, key: &str) -> bool {
    match name.strip_prefix("rb-").and_then(|n| n.strip_prefix(key)) {
        Some("") => true,
        Some(rest) => rest.strip_prefix('-').is_some_and(|id| id.len() == 8 && id.chars().all(|c| c.is_ascii_hexdigit())),
        None => false,
    }
}

/// O arquivo do container é um Compose?
pub fn is_compose(p: &Project) -> bool {
    p.dockerfile_path.ends_with(".yml") || p.dockerfile_path.ends_with(".yaml")
}

#[derive(Debug)]
struct Resolved {
    json: serde_json::Value,
    /// Serviço que recebe o tráfego.
    service: String,
}

/// Adapta o Compose: só o serviço web publica porta, e só em 127.0.0.1.
fn adapt_compose(mut config: serde_json::Value, ctx: &DeployCtx, tag: &str) -> Result<Resolved> {
    use serde_json::json;
    let cport = ctx.project.container_port.context("container_port não definido")?;
    let (repo, version) = tag.rsplit_once(':').context("tag inválida")?;
    let services = config["services"].as_object_mut().filter(|s| !s.is_empty()).context("o Compose não tem serviços")?;

    // Quem atende: o serviço que publica ou expõe a container_port; senão, o único com build.
    let targets = |s: &serde_json::Value| -> bool {
        let same = |v: &serde_json::Value| v.as_i64() == Some(cport) || v.as_str().and_then(|x| x.split('/').next()?.parse().ok()) == Some(cport);
        s["ports"].as_array().is_some_and(|p| p.iter().any(|p| same(&p["target"]))) || s["expose"].as_array().is_some_and(|e| e.iter().any(same))
    };
    let with_port: Vec<&String> = services.iter().filter(|(_, s)| targets(s)).map(|(n, _)| n).collect();
    let with_build: Vec<&String> = services.iter().filter(|(_, s)| s.get("build").is_some()).map(|(n, _)| n).collect();
    let service = match (with_port.as_slice(), with_build.as_slice()) {
        ([one], _) => one.to_string(),
        ([], [one]) => one.to_string(),
        ([], []) if services.len() == 1 => services.keys().next().unwrap().clone(),
        _ => bail!("não sei qual serviço do Compose recebe o tráfego. Deixe só um deles com a porta {cport} em `ports` ou `expose`"),
    };

    for (name, s) in services.iter_mut() {
        let s = s.as_object_mut().context("serviço inválido no Compose")?;
        s.remove("ports");
        s.remove("container_name"); // produção e preview rodam o mesmo arquivo
        if s.contains_key("build") {
            s.insert("image".into(), json!(format!("{repo}-{}:{version}", slugify(name))));
        }
        s.entry("restart").or_insert(json!("unless-stopped"));
        let labels = s.entry("labels").or_insert(json!({}));
        labels["rustberth.project"] = json!(ctx.project.slug);
        labels["rustberth.key"] = json!(ctx.key);
        if *name == service {
            s.insert("ports".into(), json!([{ "target": cport, "published": ctx.port().to_string(), "host_ip": "127.0.0.1", "protocol": "tcp", "mode": "host" }]));
            let env = s.entry("environment").or_insert(json!({}));
            for (k, v) in &ctx.runtime_env {
                // o `$` seria interpretado de novo pelo Compose
                env[k] = json!(v.replace('$', "$$"));
            }
            if let Some(cpu) = ctx.project.cpu_limit {
                s.insert("cpus".into(), json!(cpu));
            }
            if let Some(mb) = ctx.project.memory_limit_mb {
                s.insert("mem_limit".into(), json!(format!("{mb}m")));
            }
        }
    }
    if let Some(o) = config.as_object_mut() {
        o.remove("name"); // vale o -p
    }
    Ok(Resolved { json: config, service })
}

// Sem aspas no formato: no Windows ele ainda passa pelo wsl.exe.
const PS_FORMAT: &str = "{{.Names}} {{.Labels}}";

/// `nome a=b,rustberth.key=x` → (nome, instância)
fn parse_ps(line: &str) -> Option<(&str, Option<&str>)> {
    let (name, labels) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
    (!name.is_empty()).then(|| (name, labels.split(',').find_map(|l| l.trim().strip_prefix("rustberth.key="))))
}

/// `12.5MiB`, `1.2GiB`, `900kB` → MB.
fn parse_size_mb(s: &str) -> Option<f64> {
    let s = s.trim();
    let split = s.find(|c: char| c.is_ascii_alphabetic())?;
    let n: f64 = s[..split].trim().parse().ok()?;
    Some(match s[split..].to_ascii_lowercase().as_str() {
        "b" => n / 1048576.0,
        "kb" | "kib" => n / 1024.0,
        "mb" | "mib" => n,
        "gb" | "gib" => n * 1024.0,
        _ => return None,
    })
}

/// Arquivo com segredos: só o dono lê.
fn write_private(path: &Path, body: &str) -> Result<()> {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(path)?.write_all(body.as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{is_version_of, parse_ps, parse_size_mb, windows_to_wsl};

    #[test]
    fn nomes() {
        assert!(is_version_of("rb-app-0a1b2c3d", "app") && is_version_of("rb-app", "app"));
        for outro in ["rb-app-web-1", "rb-app--pr-0a1b2c3d", "rb-app2", "app"] {
            assert!(!is_version_of(outro, "app"), "{outro}");
        }
    }

    #[test]
    fn rotulos() {
        assert_eq!(parse_ps("rb-x-1 a=1,rustberth.key=x--pr,b=2"), Some(("rb-x-1", Some("x--pr"))));
        assert_eq!(parse_ps("rb-x rustberth.project=x"), Some(("rb-x", None)));
        assert_eq!(parse_ps(""), None);
    }

    #[test]
    fn tamanhos() {
        assert_eq!(parse_size_mb("12.5MiB "), Some(12.5));
        assert_eq!(parse_size_mb("2GiB"), Some(2048.0));
        assert_eq!(parse_size_mb("--"), None);
    }

    #[test]
    fn wsl_paths() {
        assert_eq!(windows_to_wsl(r"C:\rustberth\data"), "/mnt/c/rustberth/data");
        assert_eq!(windows_to_wsl(r"\\?\D:\x\y"), "/mnt/d/x/y");
        assert_eq!(windows_to_wsl("/srv/rb"), "/srv/rb");
    }
}
