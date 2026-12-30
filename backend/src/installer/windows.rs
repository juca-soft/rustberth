//! Itens do setup no Windows e no Windows Server.
//!
//! O winget não vem no Windows Server, então nada aqui depende dele, da Microsoft Store nem de
//! conta Microsoft: cada programa sai do site oficial, na versão e com a soma de `pins`, e é
//! instalado em silêncio.

use super::*;
use std::os::windows::process::CommandExt;

const INSTALL_PS1: &str = include_str!("../../../scripts/windows/install.ps1");
const DISTRO: &str = "Ubuntu";
/// WSL2: Windows 10 2004 e Windows Server 2022.
const WSL_CLIENT_BUILD: u32 = 19041;
const WSL_SERVER_BUILD: u32 = 20348;
/// "Instalado, falta reiniciar", para o msiexec e o dism.
const REBOOT: i32 = 3010;
const RULE: &str = "RustBerth painel";

fn registry(name: &str) -> Option<String> {
    let key = r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let mut c = Command::new("reg");
    let out = c.args(["query", key, "/v", name]).creation_flags(0x0800_0000).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    text.lines().find_map(|l| l.trim().strip_prefix(name)?.trim().split_once("REG_SZ").map(|(_, v)| v.trim().to_string()))
}

fn build() -> u32 {
    registry("CurrentBuild").and_then(|b| b.parse().ok()).unwrap_or(0)
}

fn is_server() -> bool {
    registry("InstallationType").is_some_and(|t| t.starts_with("Server"))
}

fn has_winget() -> bool {
    probe("winget", &["--version"]).is_some()
}

pub fn describe() -> String {
    let name = registry("ProductName").unwrap_or_else(|| "Windows".into());
    // o registro do Windows 11 ainda diz "Windows 10"
    let name = if !is_server() && build() >= 22000 { name.replace("Windows 10", "Windows 11") } else { name };
    format!("{name}, build {} ({})", build(), std::env::consts::ARCH)
}

fn wsl_supported() -> bool {
    build() >= if is_server() { WSL_SERVER_BUILD } else { WSL_CLIENT_BUILD }
}

fn has_distro() -> bool {
    let out = Command::new("wsl").args(["-l", "-q"]).creation_flags(0x0800_0000).stdin(Stdio::null()).output();
    out.is_ok_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).replace('\0', "").lines().any(|l| l.trim() == DISTRO))
}

/// Alguém ligou os recursos do WSL e ainda não reiniciou?
fn pending_reboot() -> bool {
    reboot_marker().exists() && !rebooted_since(&reboot_marker())
}

fn reboot_marker() -> PathBuf {
    config::system_config_path().with_file_name("reiniciar")
}

fn rebooted_since(marker: &Path) -> bool {
    let age = std::fs::metadata(marker).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
    match (age, sysinfo::System::uptime()) {
        (Some(age), Ok(up)) => age.as_secs() > up,
        _ => true,
    }
}

fn engine_command(e: &Engine) -> Vec<String> {
    e.cfg().map_or_else(
        || ["wsl", "-d", DISTRO, "--", "docker"].map(String::from).to_vec(),
        |c| c.container.command,
    )
}

fn powershell(script: &str) -> Option<String> {
    probe("powershell.exe", &["-NoProfile", "-Command", script])
}

pub fn check(e: &Engine, i: &mut Item) {
    match i.id {
        "sistema" => {
            i.expected = "Windows 10, 11 ou Server 2022 em diante, 64 bits".into();
            i.installed = Some(describe());
            let free = system::free_space(&config::system_data_dir());
            let winget = if has_winget() { "winget presente, mas não é usado" } else { "sem winget, e ele não faz falta" };
            i.detail = format!("{} GB livres; {winget}", free.unwrap_or(0) / 1_000_000_000);
            if std::env::consts::ARCH != "x86_64" {
                i.state = State::Unsupported;
                i.detail = "só há pacotes para processadores de 64 bits Intel e AMD".into();
            } else if free.is_some_and(|f| f < 10_000_000_000) {
                i.state = State::Broken;
                i.detail += ". O setup precisa de 10 GB";
            }
        }
        "permissoes" => {
            i.expected = "configuração fechada para outros usuários".into();
            let dir = config_dir(e);
            if !dir.exists() {
                i.state = State::Missing;
                i.detail = "a configuração ainda não existe".into();
                return;
            }
            // Usuários, Todos e Usuários autenticados, pelo SID: o nome muda com o idioma
            let script = format!(
                "@((Get-Acl -LiteralPath '{}').Access | Where-Object {{ try {{ $_.IdentityReference.Translate([Security.Principal.SecurityIdentifier]).Value \
                 -in 'S-1-5-32-545','S-1-1-0','S-1-5-11' }} catch {{ $false }} }}).Count",
                quote(&dir)
            );
            if powershell(&script).as_deref() == Some("0") {
                i.installed = Some("certas".into());
            } else {
                i.state = State::Broken;
                i.detail = "outros usuários deste Windows leem o rustberth.toml".into();
            }
        }
        "git" => judge(i, probe("git", &["--version"])),
        "python" => judge(i, probe("py", &["-3", "--version"])),
        "wsl" => {
            i.expected = format!("WSL2 com a distribuição {DISTRO}");
            if !wsl_supported() {
                i.state = State::Unsupported;
                i.detail = "containers exigem Windows 10 2004 ou Windows Server 2022. Sites estáticos e processos funcionam".into();
            } else if pending_reboot() {
                i.state = State::Reboot;
                i.detail = "os recursos do WSL foram ligados. Reinicie o Windows para continuar".into();
                i.fix = Some("reinicie o Windows: o setup abre sozinho no próximo logon".into());
            } else if probe("wsl", &["--version"]).is_none() {
                i.state = State::Missing;
                i.detail = "não encontrado".into();
            } else if !has_distro() {
                i.state = State::Missing;
                i.detail = format!("falta a distribuição {DISTRO} deste usuário");
            } else {
                i.installed = probe("wsl", &["--version"]).map(|v| show_version(v.rsplit(' ').next().unwrap_or(&v)));
            }
        }
        "docker" => {
            let cmd = engine_command(e);
            i.expected = format!("{} ou mais nova, dentro do WSL2", minimum("docker"));
            if !wsl_supported() {
                i.state = State::Unsupported;
                i.detail = "precisa do WSL2".into();
                return;
            }
            match system::engine_version(&cmd) {
                Some(v) => {
                    judge(i, Some(v.clone()));
                    if i.state == State::Ok {
                        i.detail = format!("engine {v} no {DISTRO} do WSL2, sem Docker Desktop");
                    }
                }
                None => {
                    let mut args: Vec<&str> = cmd[1..].iter().map(String::as_str).collect();
                    args.push("--version");
                    let client = probe(&cmd[0], &args).is_some();
                    i.state = if client { State::Broken } else { State::Missing };
                    i.detail = if client { "o cliente existe, mas o engine não respondeu" } else { "não encontrado" }.into();
                }
            }
        }
        "compose" => {
            if !wsl_supported() {
                i.state = State::Unsupported;
                i.detail = "precisa do WSL2".into();
                return;
            }
            let cmd = engine_command(e);
            let mut args: Vec<&str> = cmd[1..].iter().map(String::as_str).collect();
            args.extend(["compose", "version", "--short"]);
            judge(i, probe(&cmd[0], &args));
        }
        "cloudflared" => judge(i, probe("cloudflared", &["--version"])),
        "firewall" => {
            i.expected = "só o que precisa ser alcançado de fora".into();
            let listen = e.cfg().map_or_else(|| "127.0.0.1:29100".into(), |c| c.listen);
            if config::is_loopback(&listen) {
                i.installed = Some("nada a abrir".into());
                i.detail = "o painel e o proxy só escutam nesta máquina".into();
            } else if probe("netsh", &["advfirewall", "firewall", "show", "rule", &format!("name={RULE}")]).is_some() {
                i.installed = Some("regra criada".into());
            } else {
                i.state = State::Missing;
                i.detail = format!("o painel escuta em {listen} e falta a regra de entrada");
            }
        }
        "servico" => {
            i.expected = "ativo, com reinício automático, e agente no logon".into();
            let s = crate::svc::state();
            if !s.installed {
                i.state = State::Missing;
                i.detail = format!("vai rodar com o usuário {}, dono do WSL e dos processos", account());
                i.needs = Some("password");
            } else if !s.active {
                i.state = State::Broken;
                i.detail = crate::svc::failure_reason(e.cfg().as_ref()).unwrap_or_else(|| "parado".into());
            } else if probe("schtasks", &["/Query", "/TN", "RustBerth Agent"]).is_none() {
                i.state = State::Broken;
                i.detail = "falta a tarefa do agente desktop".into();
                i.needs = Some("password");
            } else {
                i.installed = Some("ativo".into());
            }
        }
        "tunel" => {
            i.expected = "opcional: dá para conectar depois, pelo painel".into();
            if powershell("(Get-Service cloudflared -ErrorAction Stop).Name").is_some() {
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

pub fn fix(id: &str) -> String {
    match id {
        "sistema" => "libere espaço em disco ou use Windows 10, 11 ou Server 2022",
        "git" => "baixe em https://git-scm.com/download/win, instale e tente de novo",
        "python" => "baixe em https://www.python.org/downloads/windows, instale para todos os usuários e tente de novo",
        "node" | "pnpm" | "go" | "rust" => "confira a internet e tente de novo; também dá pelo painel, em Configurações › Ferramentas",
        "wsl" => "ligue a virtualização na BIOS ou, numa máquina virtual, a virtualização aninhada, e tente de novo",
        "docker" | "compose" => "abra o Ubuntu e rode `sudo apt install docker.io docker-compose-v2`",
        "cloudflared" => "baixe o .msi em https://github.com/cloudflare/cloudflared/releases",
        "config" | "permissoes" => r"confira a permissão de C:\ProgramData\RustBerth e tente de novo como administrador",
        "firewall" => "libere a porta do painel no Firewall do Windows",
        "servico" => "confira a senha do usuário do Windows e tente de novo",
        "painel" => r"veja o motivo em C:\ProgramData\RustBerth\data\logs\rustberth.log",
        "tunel" => "confira o token no painel Zero Trust da Cloudflare",
        _ => "tente de novo",
    }
    .into()
}

fn config_dir(e: &Engine) -> PathBuf {
    e.config_path.parent().map_or_else(|| config::system_config_path().with_file_name(""), Path::to_path_buf)
}

/// Para dentro de aspas simples do PowerShell.
fn quote(p: &Path) -> String {
    p.display().to_string().replace('\'', "''")
}

/// `MAQUINA\usuario` de quem roda o setup.
fn account() -> String {
    let var = |n: &str| std::env::var(n).unwrap_or_default();
    let domain = if var("USERDOMAIN").is_empty() { var("COMPUTERNAME") } else { var("USERDOMAIN") };
    format!("{domain}\\{}", var("USERNAME"))
}

pub fn own_by_service(_: &Engine, _: &Path) -> Result<()> {
    Ok(()) // o serviço roda com o mesmo usuário
}

/// Pasta dos instaladores: só o administrador escreve, então ninguém troca o arquivo entre a
/// conferência e a execução.
fn with_downloads<T>(e: &Engine, f: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
    let dir = config_dir(e).join("downloads");
    std::fs::create_dir_all(&dir)?;
    let r = f(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    r
}

/// Instala um .exe ou .msi. `true`: falta reiniciar.
fn silent(e: &Engine, pin: &pins::Pin, args: &[&str]) -> Result<bool> {
    let reboot = with_downloads(e, |dir| {
        let file = e.fetch(pin, dir)?;
        let shown = format!("{} {}", file.file_name().unwrap_or_default().to_string_lossy(), args.join(" "));
        let mut c = if file.extension().is_some_and(|x| x == "msi") {
            let mut c = Command::new("msiexec");
            c.arg("/i").arg(&file).args(["/qn", "/norestart"]);
            c
        } else {
            Command::new(&file)
        };
        match e.run_code(c.args(args), &shown, None)? {
            0 => Ok(false),
            REBOOT => Ok(true),
            code => bail!("o instalador do {} terminou com o código {code}", pin.name),
        }
    })?;
    refresh_path();
    Ok(reboot)
}

pub fn install(e: &Engine, id: &'static str) -> Result<()> {
    match id {
        "sistema" => bail!("este item não tem conserto automático"),
        "permissoes" => {
            let dir = config_dir(e).display().to_string();
            // SYSTEM e Administradores pelo SID, mais o usuário do serviço
            let user = format!("{}:(OI)(CI)F", account());
            e.run("icacls", &[&dir, "/inheritance:r", "/grant:r", "*S-1-5-18:(OI)(CI)F", "*S-1-5-32-544:(OI)(CI)F", &user, "/Q"])
        }
        "git" => silent(e, &pins::GIT, &["/VERYSILENT", "/NORESTART", "/NOCANCEL", "/SP-", "/SUPPRESSMSGBOXES"]).map(drop),
        "python" => silent(e, &pins::PYTHON, &["/quiet", "InstallAllUsers=1", "PrependPath=1", "Include_launcher=1", "InstallLauncherAllUsers=1", "Include_test=0"]).map(drop),
        "cloudflared" => silent(e, &pins::CLOUDFLARED, &[]).map(drop),
        "wsl" => install_wsl(e),
        "docker" | "compose" => {
            if !has_distro() {
                bail!("falta o {DISTRO} no WSL2");
            }
            let script = "export DEBIAN_FRONTEND=noninteractive; apt-get update && apt-get install -y docker.io docker-compose-v2 && \
                          (systemctl enable --now docker || service docker start)";
            e.run("wsl", &["-d", DISTRO, "-u", "root", "--", "sh", "-c", script])
        }
        "firewall" => {
            let listen = e.cfg().context("falta a configuração")?.listen;
            let port = listen.rsplit(':').next().unwrap_or("29100").to_string();
            e.run(
                "netsh",
                &["advfirewall", "firewall", "add", "rule", &format!("name={RULE}"), "dir=in", "action=allow", "protocol=TCP", &format!("localport={port}")],
            )
        }
        "servico" => install_service(e),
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

/// Recursos do Windows, WSL e Ubuntu. A primeira parte pode pedir para reiniciar; a segunda
/// continua no próximo logon.
fn install_wsl(e: &Engine) -> Result<()> {
    let mut reboot = false;
    for feature in ["Microsoft-Windows-Subsystem-Linux", "VirtualMachinePlatform"] {
        let name = format!("/featurename:{feature}");
        let mut c = Command::new("dism.exe");
        match e.run_code(c.args(["/online", "/enable-feature", &name, "/all", "/norestart"]), &format!("dism /online /enable-feature {name} /all"), None)? {
            0 => {}
            REBOOT => reboot = true,
            code => bail!("não consegui ligar o recurso {feature} (código {code})"),
        }
    }
    if probe("wsl", &["--version"]).is_none() {
        reboot |= silent(e, &pins::WSL, &[])?;
    }
    if reboot {
        std::fs::write(reboot_marker(), "")?;
        return Ok(());
    }
    let _ = std::fs::remove_file(reboot_marker());
    if !has_distro() {
        with_downloads(e, |dir| {
            let file = e.fetch(&pins::UBUNTU, dir)?;
            e.run("wsl", &["--install", "--from-file", &file.display().to_string(), "--name", DISTRO, "--no-launch"])
        })?;
    }
    Ok(())
}

fn install_service(e: &Engine) -> Result<()> {
    let s = crate::svc::state();
    let agent = probe("schtasks", &["/Query", "/TN", "RustBerth Agent"]).is_some();
    if s.installed && agent {
        // só parado: não precisa da senha
        if s.active {
            crate::svc::control(crate::svc::Action::Stop)?;
        }
        return crate::svc::control(crate::svc::Action::Start);
    }
    let password = e.options.password.as_deref().context("informe a senha do usuário do Windows: o serviço precisa dela para rodar sem ninguém logado")?;
    let ps1 = config_dir(e).join(format!("install-{}.ps1", uuid::Uuid::new_v4()));
    // BOM: o Windows PowerShell 5.1 só lê UTF-8 (acentos) com BOM
    std::fs::write(&ps1, format!("\u{FEFF}{}", INSTALL_PS1.trim_start_matches('\u{feff}')))?;
    let mut c = Command::new("powershell.exe");
    c.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(&ps1)
        .args(["-User", &account(), "-PasswordFromStdin", "-Exe"])
        .arg(std::env::current_exe()?)
        .arg("-Config")
        .arg(&e.config_path);
    // a senha vai pela entrada padrão: não aparece na lista de processos nem no log
    let r = e.run_code(&mut c, "install.ps1 (serviço e agente)", Some(&format!("{password}\n")));
    let _ = std::fs::remove_file(&ps1);
    match r? {
        0 => {
            let _ = Command::new("schtasks").args(["/Run", "/TN", "RustBerth Agent"]).creation_flags(0x0800_0000).output();
            Ok(())
        }
        _ => bail!("não consegui criar o serviço. Confira a senha; o motivo está nos detalhes"),
    }
}

/// Reabre o setup no próximo logon deste usuário, uma vez.
pub fn resume_after_reboot() {
    let Ok(exe) = std::env::current_exe() else { return };
    let app = exe.with_file_name("rustberth-app.exe");
    let value = if app.exists() { format!("\"{}\" --setup", app.display()) } else { format!("\"{}\" setup", exe.display()) };
    let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\RunOnce";
    let _ = Command::new("reg").args(["add", key, "/v", "RustBerthSetup", "/d", &value, "/f"]).creation_flags(0x0800_0000).output();
}

/// Lê um texto do registro, com as variáveis (`%SystemRoot%`) já trocadas pelo valor.
fn read_text(root: windows_sys::Win32::System::Registry::HKEY, key: &str, name: &str) -> Option<std::ffi::OsString> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows_sys::Win32::System::Registry::{RegGetValueW, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ};
    let wide = |s: &str| -> Vec<u16> { std::ffi::OsStr::new(s).encode_wide().chain([0]).collect() };
    let (key, name) = (wide(key), wide(name));
    let mut buf = vec![0u16; 32 * 1024];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: o buffer tem o tamanho informado e os textos terminam em zero.
    let r = unsafe {
        RegGetValueW(root, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut size)
    };
    // o texto acaba no primeiro zero: `size` conta o valor antes da troca das variáveis, e o que
    // sobra dele fica no buffer
    (r == 0).then(|| std::ffi::OsString::from_wide(buf.split(|c| *c == 0).next().unwrap_or_default()))
}

/// Relê o PATH do registro. Quem já estava aberto, como o gerenciador de serviços, só passaria a
/// ver um programa recém-instalado depois de reiniciar o Windows.
pub fn refresh_path() {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    let mut dirs: Vec<PathBuf> = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect();
    for found in [read_text(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment", "Path"), read_text(HKEY_CURRENT_USER, "Environment", "Path")].into_iter().flatten() {
        for d in std::env::split_paths(&found) {
            if !d.as_os_str().is_empty() && !dirs.contains(&d) {
                dirs.push(d);
            }
        }
    }
    if let Ok(p) = std::env::join_paths(dirs) {
        std::env::set_var("PATH", p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Na 0.4.0 o resto do valor original vinha junto, com um zero no meio, e o `set_var` derrubava
    /// o programa em todo Windows com `%SystemRoot%` no PATH.
    #[test]
    fn texto_do_registro_com_variaveis() {
        use windows_sys::Win32::System::Registry::HKEY_CURRENT_USER;
        let key = format!(r"Software\RustBerthTeste-{}", uuid::Uuid::new_v4());
        let full = format!(r"HKCU\{key}");
        let reg = |args: &[&str]| assert!(Command::new("reg").args(args).output().unwrap().status.success());
        let raw = r"%SystemRoot%\system32;%SystemRoot%;%SystemRoot%\System32\Wbem;C:\Program Files\RustBerth\";
        reg(&["add", &full, "/v", "Path", "/t", "REG_EXPAND_SZ", "/d", raw, "/f"]);
        let read = read_text(HKEY_CURRENT_USER, &key, "Path");
        reg(&["delete", &full, "/f"]);
        assert_eq!(read.unwrap().to_string_lossy(), raw.replace("%SystemRoot%", &std::env::var("SystemRoot").unwrap()));
        assert_eq!(read_text(HKEY_CURRENT_USER, &key, "Path"), None);
        refresh_path();
    }
}
