//! Serviço do Windows: `rustberth serve --service` e `rustberth service install|uninstall`.
//!
//! Roda com o usuário da pessoa (não como SYSTEM), porque as distribuições do WSL são por usuário.

#![cfg(windows)]

use crate::config::Config;
use anyhow::{bail, Context, Result};
use std::{
    ffi::{OsStr, OsString},
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::OnceLock,
    time::Duration,
};
use windows_service::{
    define_windows_service,
    service::{
        ServiceAccess, ServiceAction, ServiceActionType, ServiceControl, ServiceControlAccept, ServiceErrorControl, ServiceExitCode,
        ServiceFailureActions, ServiceFailureResetPeriod, ServiceInfo, ServiceStartType, ServiceState, ServiceStatus, ServiceType,
    },
    service_control_handler::{self, ServiceControlHandlerResult},
    service_dispatcher,
    service_manager::{ServiceManager, ServiceManagerAccess},
};

pub const NAME: &str = "RustBerth";

static CONFIG: OnceLock<Config> = OnceLock::new();

define_windows_service!(ffi_main, service_main);

/// Entrega a thread principal ao gerenciador de serviços. Volta quando o serviço para.
pub fn dispatch(cfg: Config) -> Result<()> {
    let _ = CONFIG.set(cfg);
    service_dispatcher::start(NAME, ffi_main).context("`--service` só funciona quando o Windows inicia o serviço")
}

fn service_main(_args: Vec<OsString>) {
    if let Err(e) = run_service() {
        tracing::error!(error = %format!("{e:#}"), "o serviço parou com erro");
    }
}

fn run_service() -> Result<()> {
    let (tx, rx) = tokio::sync::watch::channel(false);
    let handle = service_control_handler::register(NAME, move |control| match control {
        ServiceControl::Stop | ServiceControl::Shutdown => {
            let _ = tx.send(true);
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    })?;
    let report = |state: ServiceState, exit: u32| {
        handle.set_service_status(ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state: state,
            controls_accepted: match state {
                ServiceState::Running => ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN,
                _ => ServiceControlAccept::empty(),
            },
            exit_code: ServiceExitCode::Win32(exit),
            checkpoint: 0,
            wait_hint: Duration::from_secs(30),
            process_id: None,
        })
    };
    report(ServiceState::Running, 0)?;
    let cfg = CONFIG.get().cloned().context("sem configuração")?;
    let mut stop = rx;
    let result = tokio::runtime::Builder::new_multi_thread().enable_all().build()?.block_on(crate::serve(cfg, crate::config::system_config_path(), async move {
        let _ = stop.wait_for(|s| *s).await;
    }));
    // código diferente de zero aciona o reinício automático
    report(ServiceState::Stopped, if result.is_ok() { 0 } else { 1 })?;
    result
}

/// Cria (ou recria) o serviço com reinício automático e o inicia.
pub fn install(account: &str, password: &str, exe: &Path, config: &Path) -> Result<()> {
    grant_logon_right(account)?;
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE)?;
    remove(&manager)?;
    let info = ServiceInfo {
        name: NAME.into(),
        display_name: "RustBerth".into(),
        service_type: ServiceType::OWN_PROCESS,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: PathBuf::from(exe),
        launch_arguments: vec!["--config".into(), config.into(), "serve".into(), "--service".into()],
        dependencies: vec![],
        account_name: Some(account.into()),
        account_password: Some(password.into()),
    };
    let service = manager
        .create_service(&info, ServiceAccess::CHANGE_CONFIG | ServiceAccess::START | ServiceAccess::QUERY_STATUS)
        .context("criando o serviço")?;
    service.set_description("Deploy self-hosted: painel, builds e aplicações")?;
    let restart = |secs| ServiceAction { action_type: ServiceActionType::Restart, delay: Duration::from_secs(secs) };
    service.update_failure_actions(ServiceFailureActions {
        reset_period: ServiceFailureResetPeriod::After(Duration::from_secs(3600)),
        reboot_msg: None,
        command: None,
        actions: Some(vec![restart(5), restart(30), restart(60)]),
    })?;
    service.set_failure_actions_on_non_crash_failures(true)?;
    service.start::<&OsStr>(&[]).context("iniciando o serviço (confira a senha do usuário)")?;
    for _ in 0..30 {
        if service.query_status()?.current_state == ServiceState::Running {
            return Ok(());
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    bail!("o serviço foi criado, mas não ficou ativo em 30 s")
}

/// `None`: o serviço não existe.
pub fn running() -> Option<bool> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT).ok()?;
    let status = manager.open_service(NAME, ServiceAccess::QUERY_STATUS).ok()?.query_status().ok()?;
    Some(status.current_state == ServiceState::Running)
}

fn wait_for(service: &windows_service::service::Service, state: ServiceState, what: &str) -> Result<()> {
    for _ in 0..60 {
        if service.query_status()?.current_state == state {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    bail!("o serviço não {what} em 30 segundos")
}

pub fn start() -> Result<()> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    let service = manager.open_service(NAME, ServiceAccess::START | ServiceAccess::QUERY_STATUS)?;
    if service.query_status()?.current_state != ServiceState::Running {
        service.start::<&OsStr>(&[]).context("iniciando o serviço")?;
    }
    wait_for(&service, ServiceState::Running, "iniciou")
}

pub fn stop() -> Result<()> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    let service = manager.open_service(NAME, ServiceAccess::STOP | ServiceAccess::QUERY_STATUS)?;
    if service.query_status()?.current_state != ServiceState::Stopped {
        service.stop().context("parando o serviço")?;
    }
    wait_for(&service, ServiceState::Stopped, "parou")
}

pub fn uninstall() -> Result<()> {
    remove(&ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?)
}

/// Para e apaga o serviço, se existir. A configuração e os dados ficam.
fn remove(manager: &ServiceManager) -> Result<()> {
    let access = ServiceAccess::STOP | ServiceAccess::DELETE | ServiceAccess::QUERY_STATUS;
    let Ok(service) = manager.open_service(NAME, access) else { return Ok(()) };
    let _ = service.stop();
    for _ in 0..30 {
        if service.query_status()?.current_state == ServiceState::Stopped {
            break;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    service.delete().context("apagando o serviço antigo")?;
    drop(service);
    // o Windows só libera o nome quando ninguém mais tem o serviço aberto
    for _ in 0..10 {
        if manager.open_service(NAME, ServiceAccess::QUERY_STATUS).is_err() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    bail!("o serviço antigo ainda está em uso. Feche a janela de Serviços e tente de novo")
}

/// Dá ao usuário o direito "Fazer logon como serviço", sem o qual o serviço não inicia.
fn grant_logon_right(account: &str) -> Result<()> {
    use windows_sys::Win32::{
        Security::{
            Authentication::Identity::{
                LsaAddAccountRights, LsaClose, LsaNtStatusToWinError, LsaOpenPolicy, LSA_HANDLE, LSA_OBJECT_ATTRIBUTES, LSA_UNICODE_STRING,
                POLICY_CREATE_ACCOUNT, POLICY_LOOKUP_NAMES,
            },
            LookupAccountNameW,
        },
    };
    let wide = |s: &str| -> Vec<u16> { OsStr::new(s).encode_wide().chain([0]).collect() };
    let name = wide(account);
    let mut sid = vec![0u8; 256];
    let mut sid_len = sid.len() as u32;
    let mut domain = vec![0u16; 256];
    let mut domain_len = domain.len() as u32;
    let mut kind = 0;
    // SAFETY: os buffers têm o tamanho informado e vivem até o fim da função.
    unsafe {
        if LookupAccountNameW(
            std::ptr::null(),
            name.as_ptr(),
            sid.as_mut_ptr().cast(),
            &mut sid_len,
            domain.as_mut_ptr(),
            &mut domain_len,
            &mut kind,
        ) == 0
        {
            return Err(std::io::Error::last_os_error()).with_context(|| format!("usuário {account} não encontrado"));
        }
        let attrs: LSA_OBJECT_ATTRIBUTES = std::mem::zeroed();
        let mut policy: LSA_HANDLE = std::mem::zeroed();
        let access = (POLICY_CREATE_ACCOUNT | POLICY_LOOKUP_NAMES) as u32;
        let st = LsaOpenPolicy(std::ptr::null(), &attrs, access, &mut policy);
        if st != 0 {
            return Err(std::io::Error::from_raw_os_error(LsaNtStatusToWinError(st) as i32)).context("abrindo a política local");
        }
        let mut right = wide("SeServiceLogonRight");
        let bytes = ((right.len() - 1) * 2) as u16;
        let text = LSA_UNICODE_STRING { Length: bytes, MaximumLength: bytes + 2, Buffer: right.as_mut_ptr() };
        let st = LsaAddAccountRights(policy, sid.as_mut_ptr().cast(), &text, 1);
        LsaClose(policy);
        if st != 0 {
            return Err(std::io::Error::from_raw_os_error(LsaNtStatusToWinError(st) as i32)).context("liberando o logon como serviço");
        }
    }
    Ok(())
}
