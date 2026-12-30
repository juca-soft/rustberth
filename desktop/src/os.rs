//! O que muda entre Linux e Windows: caminhos, permissão de administrador, abrir o navegador,
//! iniciar com o sistema, notificação e instância única.

use serde_json::Value;
use std::path::PathBuf;

/// O executável do RustBerth: o que está ao lado do app ou o da instalação.
pub fn engine() -> PathBuf {
    #[cfg(debug_assertions)]
    if let Some(p) = std::env::var_os("RUSTBERTH_ENGINE") {
        return p.into();
    }
    let name = if cfg!(windows) { "rustberth.exe" } else { "rustberth" };
    // no Windows quem remove e atualiza é uma cópia fora da pasta: o caminho fixo vem primeiro
    let fixed = install_dir().join(name);
    if fixed.exists() {
        return fixed;
    }
    std::env::current_exe().ok().map(|e| e.with_file_name(name)).filter(|p| p.exists()).unwrap_or(fixed)
}

pub fn install_dir() -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into())).join("RustBerth")
    } else {
        "/usr/bin".into()
    }
}

pub fn is_admin() -> bool {
    #[cfg(unix)]
    // SAFETY: geteuid não tem pré-condição.
    return unsafe { libc::geteuid() } == 0;
    #[cfg(windows)]
    // SAFETY: IsUserAnAdmin não tem pré-condição.
    return unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() } != 0;
}

/// O app consegue pedir a permissão sem reabrir? No Linux, pelo `pkexec`.
pub const ASKS_INLINE: bool = cfg!(unix);

pub fn bridge_command(admin: bool) -> tokio::process::Command {
    use std::process::Stdio;
    let elevate = admin && ASKS_INLINE && !is_admin() && !(cfg!(debug_assertions) && std::env::var_os("RUSTBERTH_ENGINE").is_some());
    let mut c = if elevate {
        let mut c = tokio::process::Command::new("pkexec");
        c.arg(engine());
        c
    } else {
        tokio::process::Command::new(engine())
    };
    // `bridge` primeiro: é por ele que o polkit reconhece o pedido e mostra o motivo
    c.arg("bridge");
    #[cfg(debug_assertions)]
    if let Some(cfg) = std::env::var_os("RUSTBERTH_CONFIG") {
        c.arg("--config").arg(cfg);
    }
    c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    c.creation_flags(0x0800_0000);
    c
}

/// Andamento da atualização e da remoção. O ajudante grava, o app só lê.
pub fn helper_state() -> Option<Value> {
    let dir = if cfg!(windows) { program_data().join("RustBerth").join("helper") } else { "/var/lib/rustberth-helper".into() };
    serde_json::from_slice(&std::fs::read(dir.join("state.json")).ok()?).ok()
}

fn program_data() -> PathBuf {
    PathBuf::from(std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into()))
}

/// Só endereço web: o texto vem do motor, mas vai para um programa do sistema.
pub fn open_url(url: &str) {
    if !(url.starts_with("http://") || url.starts_with("https://")) || url.contains(char::is_control) {
        return;
    }
    #[cfg(unix)]
    let _ = tokio::process::Command::new("xdg-open").arg(url).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
    #[cfg(windows)]
    win::shell("open", url, "", true);
}

pub fn notify(title: &str, body: &str) {
    let mut n = notify_rust::Notification::new();
    n.appname("RustBerth").summary(title).body(body);
    #[cfg(unix)]
    {
        n.icon("rustberth");
        tokio::spawn(async move {
            let _ = n.show_async().await;
        });
    }
    #[cfg(windows)]
    let _ = n.show();
}

// ---------------------------------------------------------------- iniciar com o sistema

#[cfg(unix)]
fn autostart_file() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?;
    Some(base.join("autostart").join("rustberth-app.desktop"))
}

#[cfg(unix)]
pub fn autostart() -> bool {
    autostart_file().is_some_and(|f| f.exists())
}

#[cfg(unix)]
pub fn set_autostart(on: bool) -> std::io::Result<()> {
    let Some(f) = autostart_file() else { return Ok(()) };
    if !on {
        return match std::fs::remove_file(f) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    std::fs::create_dir_all(f.parent().unwrap())?;
    std::fs::write(f, "[Desktop Entry]\nType=Application\nName=RustBerth\nIcon=rustberth\nExec=rustberth-app --tray\nX-GNOME-Autostart-enabled=true\n")
}

#[cfg(windows)]
const RUN: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

#[cfg(windows)]
pub fn autostart() -> bool {
    win::hidden("reg", &["query", RUN, "/v", "RustBerth"])
}

#[cfg(windows)]
pub fn set_autostart(on: bool) -> std::io::Result<()> {
    let value = format!("\"{}\" --tray", install_dir().join("rustberth-app.exe").display());
    let ok = if on { win::hidden("reg", &["add", RUN, "/v", "RustBerth", "/d", &value, "/f"]) } else { win::hidden("reg", &["delete", RUN, "/v", "RustBerth", "/f"]) };
    if ok { Ok(()) } else { Err(std::io::Error::other("o registro do Windows recusou a mudança")) }
}

// ---------------------------------------------------------------- instância única

/// Pasta deste usuário para o arquivo de trava e o pedido de mostrar a janela.
fn runtime_dir() -> PathBuf {
    let base = if cfg!(windows) { std::env::var_os("LOCALAPPDATA") } else { std::env::var_os("XDG_RUNTIME_DIR") };
    let dir = base.map_or_else(|| std::env::temp_dir().join(format!("rustberth-{}", std::env::var("USER").unwrap_or_default())), PathBuf::from).join("rustberth-app");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Trava enquanto o arquivo devolvido existir. `None`: já há um app aberto, e ele foi avisado.
pub fn single_instance() -> Option<std::fs::File> {
    let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(runtime_dir().join("lock"));
    match f {
        Ok(f) => match f.try_lock() {
            Err(std::fs::TryLockError::WouldBlock) => {
                let _ = std::fs::write(runtime_dir().join("show"), "");
                None
            }
            _ => Some(f),
        },
        // sem pasta para travar, melhor abrir duas vezes do que não abrir
        Err(_) => tempfile(),
    }
}

fn tempfile() -> Option<std::fs::File> {
    std::fs::File::open(std::env::current_exe().ok()?).ok()
}

/// Outra abertura do app pediu a janela?
pub fn asked_to_show() -> bool {
    std::fs::remove_file(runtime_dir().join("show")).is_ok()
}

// ---------------------------------------------------------------- Windows

/// Reabre o app como administrador. `false`: a pessoa negou.
pub fn relaunch_admin(args: &str) -> bool {
    #[cfg(windows)]
    return std::env::current_exe().is_ok_and(|e| win::shell("runas", &e.display().to_string(), args, true));
    #[cfg(unix)]
    {
        let _ = args;
        false
    }
}

/// Reabre uma cópia do app fora da pasta de instalação, para o Windows poder trocar ou apagar o
/// original com a janela aberta.
#[cfg(windows)]
pub fn relaunch_copy(args: &str) -> std::io::Result<bool> {
    let to = std::env::temp_dir().join(format!("rustberth-janela-{}.exe", std::process::id()));
    std::fs::copy(std::env::current_exe()?, &to)?;
    Ok(win::shell("runas", &to.display().to_string(), args, true))
}

/// Roda um comando do motor como administrador e espera o resultado (Windows).
#[cfg(windows)]
pub fn run_admin(args: &[String]) -> Result<(u8, Value), String> {
    use std::time::{SystemTime, UNIX_EPOCH};
    let id = format!("{}-{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    let mut all: Vec<String> = args.to_vec();
    all.extend(["--yes".into(), "--json".into(), "--save-result".into(), id.clone()]);
    let line = all.iter().map(|a| win::quote(a)).collect::<Vec<_>>().join(" ");
    if !win::run_elevated(&engine().display().to_string(), &line) {
        return Err("a permissão de administrador não foi dada".into());
    }
    let file = program_data().join("RustBerth").join("helper").join("result.json");
    let v: Value = std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    if v["id"] != id.as_str() {
        return Err("o comando terminou sem devolver resultado".into());
    }
    match v["error"].as_str() {
        Some(e) => Err(e.into()),
        None => Ok((v["code"].as_u64().unwrap_or(0) as u8, v["data"].clone())),
    }
}

#[cfg(windows)]
pub mod win {
    use std::os::windows::{ffi::OsStrExt, process::CommandExt};
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{WaitForSingleObject, INFINITE},
        UI::{
            Shell::{ShellExecuteExW, ShellExecuteW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW},
            WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL},
        },
    };

    fn wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s).encode_wide().chain([0]).collect()
    }

    pub fn shell(verb: &str, file: &str, args: &str, show: bool) -> bool {
        let (v, f, a) = (wide(verb), wide(file), wide(args));
        // SAFETY: os textos terminam em zero e vivem até o fim da chamada.
        let r = unsafe { ShellExecuteW(std::ptr::null_mut(), v.as_ptr(), f.as_ptr(), a.as_ptr(), std::ptr::null(), if show { SW_SHOWNORMAL } else { SW_HIDE }) };
        r as isize > 32
    }

    pub fn run_elevated(file: &str, args: &str) -> bool {
        let (v, f, a) = (wide("runas"), wide(file), wide(args));
        // SAFETY: a estrutura zerada é válida, os textos vivem até o fim e o processo é fechado.
        unsafe {
            let mut i: SHELLEXECUTEINFOW = std::mem::zeroed();
            i.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
            i.fMask = SEE_MASK_NOCLOSEPROCESS;
            i.lpVerb = v.as_ptr();
            i.lpFile = f.as_ptr();
            i.lpParameters = a.as_ptr();
            i.nShow = SW_HIDE;
            if ShellExecuteExW(&mut i) == 0 || i.hProcess.is_null() {
                return false;
            }
            WaitForSingleObject(i.hProcess, INFINITE);
            CloseHandle(i.hProcess);
        }
        true
    }

    pub fn hidden(program: &str, args: &[&str]) -> bool {
        std::process::Command::new(program).args(args).creation_flags(0x0800_0000).output().is_ok_and(|o| o.status.success())
    }

    /// Aspas como o Windows separa os argumentos de volta.
    pub fn quote(s: &str) -> String {
        if !s.is_empty() && !s.contains([' ', '\t', '"']) {
            return s.into();
        }
        let mut o = String::from("\"");
        let mut slashes = 0;
        for c in s.chars() {
            match c {
                '\\' => slashes += 1,
                '"' => {
                    o.push_str(&"\\".repeat(slashes * 2 + 1));
                    slashes = 0;
                    o.push('"');
                    continue;
                }
                _ => {
                    o.push_str(&"\\".repeat(slashes));
                    slashes = 0;
                }
            }
            if c != '\\' {
                o.push(c);
            }
        }
        o + &"\\".repeat(slashes * 2) + "\""
    }
}
