//! Itens do setup no Debian e no Ubuntu: pacotes pelo apt, que confere a assinatura de cada um.

use super::*;
use std::os::unix::fs::{MetadataExt, PermissionsExt};

pub fn describe() -> String {
    let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let name = release.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")).unwrap_or("Linux").trim_matches('"').to_string();
    format!("{name} ({})", std::env::consts::ARCH)
}

fn has(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(program).is_file()))
}

fn service_user() -> Option<(u32, u32)> {
    let ids = |flag| probe("id", &[flag, "rustberth"]).and_then(|v| v.parse().ok());
    Some((ids("-u")?, ids("-g")?))
}

/// O comando de containers configurado é o `docker` daqui? (Podman e outros ficam por conta de
/// quem os escolheu.)
fn engine_command(e: &Engine) -> Vec<String> {
    e.cfg().map_or_else(|| config::ContainerConfig::default().command, |c| c.container.command)
}

fn ufw_blocks(port: &str) -> bool {
    let active = Command::new("ufw").arg("status").output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    active.starts_with("Status: active") && !active.lines().any(|l| l.split_whitespace().next().is_some_and(|p| p.split('/').next() == Some(port)))
}

pub fn check(e: &Engine, i: &mut Item) {
    match i.id {
        "sistema" => {
            i.expected = "Debian 12 ou Ubuntu 22.04 em diante".into();
            i.installed = Some(describe());
            let free = system::free_space(&config::system_data_dir());
            i.detail = free.map_or_else(String::new, |f| format!("{} GB livres", f / 1_000_000_000));
            if !has("apt-get") {
                i.state = State::Unsupported;
                i.detail = "o setup automático cobre Debian e Ubuntu (apt)".into();
            } else if free.is_some_and(|f| f < 5_000_000_000) {
                i.state = State::Broken;
                i.detail += ", e o setup precisa de 5 GB";
            }
        }
        "permissoes" => {
            i.expected = "configuração fechada para outros usuários e dados do serviço".into();
            let Some(cfg) = e.cfg() else {
                i.state = State::Missing;
                i.detail = "a configuração ainda não existe".into();
                return;
            };
            let Some((uid, _)) = service_user() else {
                i.detail = "instalação manual, sem o usuário rustberth".into();
                return;
            };
            let open = std::fs::metadata(&e.config_path).is_ok_and(|m| m.permissions().mode() & 0o007 != 0);
            let foreign = std::fs::metadata(&cfg.data_dir).is_ok_and(|m| m.uid() != uid);
            if open || foreign {
                i.state = State::Broken;
                i.detail = if open { "qualquer usuário lê o rustberth.toml" } else { "a pasta de dados não é do serviço" }.into();
            } else {
                i.installed = Some("certas".into());
            }
        }
        "git" => judge(i, probe("git", &["--version"])),
        "python" => {
            judge(i, probe("python3", &["--version"]));
            if i.state == State::Ok && probe("python3", &["-m", "venv", "-h"]).is_none() {
                i.state = State::Broken;
                i.detail = "falta o módulo venv".into();
            }
        }
        "docker" => check_docker(e, i),
        "compose" => {
            let cmd = engine_command(e);
            let mut args: Vec<&str> = cmd[1..].iter().map(String::as_str).collect();
            args.extend(["compose", "version", "--short"]);
            judge(i, probe(&cmd[0], &args));
        }
        "cloudflared" => judge(i, probe("cloudflared", &["--version"])),
        "firewall" => {
            let listen = e.cfg().map_or_else(|| "127.0.0.1:29100".into(), |c| c.listen);
            i.expected = "só o que precisa ser alcançado de fora".into();
            let port = listen.rsplit(':').next().unwrap_or("29100");
            if config::is_loopback(&listen) {
                i.installed = Some("nada a abrir".into());
                i.detail = "o painel e o proxy só escutam nesta máquina".into();
            } else if has("ufw") && ufw_blocks(port) {
                i.state = State::Missing;
                i.detail = format!("o painel escuta em {listen} e o ufw bloqueia a porta {port}");
            } else {
                i.installed = Some(format!("porta {port} liberada"));
            }
        }
        "servico" => {
            i.expected = "ativo e iniciando com o sistema".into();
            let s = crate::svc::state();
            if !s.installed {
                i.state = State::Missing;
                i.detail = "a unit rustberth.service não existe".into();
                i.fix = Some("instale o RustBerth pelo pacote .deb".into());
            } else if !s.active {
                i.state = State::Broken;
                i.detail = crate::svc::failure_reason(e.cfg().as_ref()).unwrap_or_else(|| "parado".into());
            } else if !s.enabled {
                i.state = State::Broken;
                i.detail = "ativo, mas não inicia com o sistema".into();
            } else {
                i.installed = Some("ativo".into());
            }
        }
        "tunel" => {
            i.expected = "opcional: dá para conectar depois, pelo painel".into();
            if probe("systemctl", &["is-enabled", "cloudflared"]).is_some() {
                i.installed = Some("instalado".into());
            } else {
                i.state = State::Missing;
                i.needs = Some("tunnel_token");
                i.detail = "não configurado".into();
            }
        }
        other => unreachable!("item sem verificação: {other}"),
    }
}

fn check_docker(e: &Engine, i: &mut Item) {
    let cmd = engine_command(e);
    let client = probe(&cmd[0], &["--version"]);
    judge(i, client.clone());
    if i.state != State::Ok {
        return;
    }
    let client = client.as_deref().map(show_version).unwrap_or_default();
    let Some(engine) = system::engine_version(&cmd) else {
        i.state = State::Broken;
        i.detail = format!("o cliente {client} existe, mas o engine, que roda os containers, não respondeu");
        return;
    };
    i.installed = Some(show_version(&engine));
    i.detail = format!("cliente {client} e engine {engine}, que roda os containers");
    let groups = probe("id", &["-nG", "rustberth"]);
    if cmd[0] == "docker" && has_group("docker") && groups.is_some_and(|g| !g.split_whitespace().any(|x| x == "docker")) {
        i.state = State::Broken;
        i.detail = "funcionando, mas o serviço do RustBerth ainda não tem acesso".into();
    }
}

fn has_group(name: &str) -> bool {
    probe("getent", &["group", name]).is_some()
}

pub fn fix(id: &str) -> String {
    match id {
        "sistema" => "libere espaço em disco ou use Debian 12, Ubuntu 22.04 ou mais novo",
        "git" => "rode `sudo apt install git`",
        "python" => "rode `sudo apt install python3 python3-venv`",
        "node" | "pnpm" | "go" | "rust" => "confira a internet e tente de novo; também dá pelo painel, em Configurações › Ferramentas",
        "docker" => "rode `sudo apt install docker.io` e `sudo systemctl enable --now docker`",
        "compose" => "rode `sudo apt install docker-compose-v2` (ou docker-compose-plugin)",
        "cloudflared" => "baixe o .deb em https://github.com/cloudflare/cloudflared/releases",
        "config" | "permissoes" => "confira a permissão de /etc/rustberth e /var/lib/rustberth e tente de novo",
        "firewall" => "libere a porta do painel no firewall",
        "servico" | "painel" => "veja o motivo com `journalctl -u rustberth -n 50`",
        "tunel" => "confira o token no painel Zero Trust da Cloudflare",
        _ => "tente de novo",
    }
    .into()
}

fn apt(e: &Engine, packages: &[&str]) -> Result<()> {
    if !has("apt-get") {
        bail!("este setup cobre Debian e Ubuntu (apt). Instale à mão: {}", packages.join(", "));
    }
    let env = [("DEBIAN_FRONTEND", "noninteractive")];
    if !e.apt_updated.swap(true, Ordering::Relaxed) {
        // um repositório de terceiros fora do ar não impede os outros
        let _ = e.run_code(Command::new("apt-get").arg("update").envs(env), "apt-get update", None);
    }
    let mut args = vec!["-o", "DPkg::Lock::Timeout=300", "install", "-y"];
    args.extend(packages);
    match e.run_code(Command::new("apt-get").args(&args).envs(env), &format!("apt-get install -y {}", packages.join(" ")), None)? {
        0 => Ok(()),
        code => bail!("o apt terminou com o código {code}. O motivo está nos detalhes"),
    }
}

/// Instalado como root; quem usa e atualiza é o serviço.
pub fn own_by_service(e: &Engine, dir: &Path) -> Result<()> {
    if !dir.exists() || service_user().is_none() {
        return Ok(());
    }
    e.run("chown", &["-R", "rustberth:rustberth", &dir.display().to_string()])
}

pub fn install(e: &Engine, id: &'static str) -> Result<()> {
    match id {
        "sistema" => bail!("este item não tem conserto automático"),
        "permissoes" => {
            let cfg = e.cfg().context("falta a configuração")?;
            let path = e.config_path.display().to_string();
            let dir = e.config_path.parent().context("sem pasta")?.display().to_string();
            e.run("chown", &["root:rustberth", &dir, &path])?;
            e.run("chmod", &["750", &dir])?;
            e.run("chmod", &["640", &path])?;
            own_by_service(e, &cfg.data_dir)?;
            e.run("chmod", &["750", &cfg.data_dir.display().to_string()])
        }
        "git" => apt(e, &["git", "ca-certificates"]),
        "python" => apt(e, &["python3", "python3-venv"]),
        "docker" => {
            // um engine que já existe não é trocado, mesmo que não tenha respondido
            let cmd = engine_command(e);
            if probe(&cmd[0], &["--version"]).is_none() {
                if cmd[0] != "docker" {
                    bail!("o rustberth.toml usa `{}`, que não está instalado", cmd[0]);
                }
                apt(e, &["docker.io"])?;
            }
            if cmd[0] == "docker" {
                if system::engine_version(&cmd).is_none() {
                    e.run("systemctl", &["enable", "--now", "docker"])?;
                }
                if has_group("docker") && service_user().is_some() {
                    e.run("usermod", &["-aG", "docker", "rustberth"])?;
                    e.restart.store(true, Ordering::Relaxed);
                }
            }
            Ok(())
        }
        // o nome do pacote muda entre Ubuntu, repositório da Docker e Debian
        "compose" => apt(e, &["docker-compose-v2"]).or_else(|_| apt(e, &["docker-compose-plugin"])).or_else(|_| apt(e, &["docker-compose"])),
        "cloudflared" => install_cloudflared(e),
        "firewall" => {
            let listen = e.cfg().context("falta a configuração")?.listen;
            e.run("ufw", &["allow", &format!("{}/tcp", listen.rsplit(':').next().unwrap_or("29100"))])
        }
        "servico" => {
            if !crate::svc::state().installed {
                bail!("a unit rustberth.service não existe");
            }
            e.run("systemctl", &["enable", "rustberth.service"])?;
            e.run("systemctl", &["restart", "rustberth.service"])?;
            let _ = e.run("systemctl", &["enable", "--now", "rustberth-helper.path"]);
            e.restart.store(false, Ordering::Relaxed);
            // uma porta ocupada derruba o serviço logo depois de subir
            std::thread::sleep(Duration::from_secs(2));
            Ok(())
        }
        "tunel" => {
            let token = e.options.tunnel_token.as_deref().context("informe o token do túnel")?;
            match e.run_code(Command::new("cloudflared").args(["service", "install", token]), "cloudflared service install <token>", None)? {
                0 => Ok(()),
                code => bail!("o cloudflared terminou com o código {code}"),
            }
        }
        other => unreachable!("item sem instalação: {other}"),
    }
}

fn install_cloudflared(e: &Engine) -> Result<()> {
    // pasta criada na hora: um nome fixo em /tmp poderia ser trocado por outro usuário
    let dir = std::env::temp_dir().join(format!("rustberth-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&dir)?;
    // o apt lê o arquivo com o usuário _apt
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755))?;
    let r = e.fetch(&pins::CLOUDFLARED, &dir).and_then(|file| apt(e, &[&file.display().to_string()]));
    let _ = std::fs::remove_dir_all(&dir);
    r
}

pub fn resume_after_reboot() {}
