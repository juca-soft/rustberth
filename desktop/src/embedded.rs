//! O instalador do Windows leva o .msi dentro dele (variável `RUSTBERTH_MSI` na compilação).

#[cfg(embedded)]
pub const MSI: Option<&[u8]> = Some(include_bytes!(env!("RUSTBERTH_MSI")));
#[cfg(not(embedded))]
pub const MSI: Option<&[u8]> = None;

/// Instala o programa, sem janelas. Quem chama já é administrador.
#[cfg(windows)]
pub fn install() -> Result<(), String> {
    use std::{io::Write, os::windows::process::CommandExt, process::Command};
    let Some(msi) = MSI else { return Ok(()) };
    let engine = crate::os::engine();
    let have = Command::new(&engine).arg("--version").creation_flags(0x0800_0000).output().ok();
    if have.is_some_and(|o| String::from_utf8_lossy(&o.stdout).trim() == format!("rustberth {}", env!("CARGO_PKG_VERSION"))) {
        return Ok(());
    }
    // na pasta temporária do sistema, onde outro usuário não troca o arquivo depois de gravado
    let dir = std::path::PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())).join("Temp");
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let (file, log) = (dir.join(format!("rustberth-{nonce}.msi")), dir.join("rustberth-msi.log"));
    let err = |e: std::io::Error| format!("não consegui gravar o instalador: {e}");
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&file).map_err(err)?;
    f.write_all(msi).and_then(|()| f.sync_all()).map_err(err)?;
    drop(f);
    let st = Command::new("msiexec").arg("/i").arg(&file).args(["/qn", "/norestart", "/l*v"]).arg(&log).status();
    let _ = std::fs::remove_file(&file);
    match st.map_err(|e| format!("não consegui iniciar o instalador do Windows: {e}"))?.code() {
        Some(0 | 3010 | 1641) => Ok(()),
        Some(1618) => Err("outra instalação está em andamento no Windows. Espere ela terminar e tente de novo".into()),
        c => Err(format!("o instalador do Windows terminou com o código {}. O motivo está em {}", c.unwrap_or(-1), log.display())),
    }
}

#[cfg(not(windows))]
pub fn install() -> Result<(), String> {
    Ok(())
}
