//! Criação de processos com controle da árvore inteira.
//! - Linux: novo grupo de processos (`setsid`/pgid) → SIGTERM no grupo, depois SIGKILL.
//! - Windows: Job Object com KILL_ON_JOB_CLOSE → TerminateJobObject mata tudo
//!   (inclusive brave.exe/chrome.exe abertos pelo Playwright).

use super::process::ProcessSpec;
use anyhow::{Context, Result};
use std::process::Stdio;
use tokio::process::{Child, Command};

pub struct Running {
    pub child: Child,
    pub guard: TreeGuard,
}

fn log_stdio(spec: &ProcessSpec) -> Result<(Stdio, Stdio)> {
    if let Some(dir) = spec.log_path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&spec.log_path)
        .with_context(|| format!("abrindo {}", spec.log_path.display()))?;
    Ok((Stdio::from(f.try_clone()?), Stdio::from(f)))
}

// ------------------------------------------------------------------ unix
#[cfg(unix)]
pub use unix_impl::*;

#[cfg(unix)]
mod unix_impl {
    use super::*;
    use std::time::Duration;

    pub struct TreeGuard {
        pgid: Option<i32>,
    }

    impl TreeGuard {
        pub async fn kill_tree(&mut self) {
            let Some(pgid) = self.pgid.take() else { return };
            unsafe { libc::kill(-pgid, libc::SIGTERM) };
            for _ in 0..100 {
                // grupo vazio → ESRCH
                if unsafe { libc::kill(-pgid, 0) } != 0 {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            unsafe { libc::kill(-pgid, libc::SIGKILL) };
        }
    }

    pub fn spawn_tree(spec: &ProcessSpec) -> Result<Running> {
        let (out, err) = log_stdio(spec)?;
        let mut cmd = Command::new("sh");
        cmd.args(["-c", &spec.cmdline])
            .current_dir(&spec.cwd)
            .envs(spec.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .stdin(Stdio::null())
            .stdout(out)
            .stderr(err)
            .process_group(0); // novo grupo: pgid == pid
        let child = cmd.spawn().with_context(|| format!("iniciando `{}`", spec.cmdline))?;
        let pgid = child.id().map(|p| p as i32);
        Ok(Running { child, guard: TreeGuard { pgid } })
    }
}

// --------------------------------------------------------------- windows
#[cfg(windows)]
pub use windows_impl::*;

#[cfg(windows)]
mod windows_impl {
    use super::*;
    use std::{ffi::c_void, mem, ptr};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HANDLE},
        System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
            SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        },
    };

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    pub struct TreeGuard {
        job: HANDLE,
    }

    // HANDLE de Job Object pode ser usado de qualquer thread.
    unsafe impl Send for TreeGuard {}
    unsafe impl Sync for TreeGuard {}

    impl TreeGuard {
        pub async fn kill_tree(&mut self) {
            if !self.job.is_null() {
                unsafe { TerminateJobObject(self.job, 1) };
            }
        }
    }

    impl Drop for TreeGuard {
        fn drop(&mut self) {
            if !self.job.is_null() {
                // KILL_ON_JOB_CLOSE: fechar o handle também encerra a árvore.
                unsafe { CloseHandle(self.job) };
                self.job = ptr::null_mut();
            }
        }
    }

    fn create_job() -> Result<HANDLE> {
        unsafe {
            let job = CreateJobObjectW(ptr::null(), ptr::null());
            if job.is_null() {
                anyhow::bail!("CreateJobObjectW falhou: {}", std::io::Error::last_os_error());
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const c_void,
                mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            if ok == 0 {
                CloseHandle(job);
                anyhow::bail!("SetInformationJobObject falhou: {}", std::io::Error::last_os_error());
            }
            Ok(job)
        }
    }

    pub fn spawn_tree(spec: &ProcessSpec) -> Result<Running> {
        let (out, err) = log_stdio(spec)?;
        let job = create_job()?;
        let guard = TreeGuard { job };

        let mut cmd = Command::new("cmd.exe");
        // CREATE_NO_WINDOW esconde só o console do cmd; janelas GUI (Brave, Office) aparecem normalmente
        // — desde que o processo esteja numa sessão interativa (por isso o agente desktop).
        cmd.args(["/D", "/S", "/C", &spec.cmdline])
            .current_dir(&spec.cwd)
            .envs(spec.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .stdin(Stdio::null())
            .stdout(out)
            .stderr(err)
            .creation_flags(CREATE_NO_WINDOW);
        let child = cmd.spawn().with_context(|| format!("iniciando `{}`", spec.cmdline))?;

        // TODO: há uma janela minúscula entre o spawn e a atribuição ao Job em que um neto
        // poderia escapar. Para fechar: CREATE_SUSPENDED + ResumeThread após o Assign.
        if let Some(h) = child.raw_handle() {
            let ok = unsafe { AssignProcessToJobObject(guard.job, h as HANDLE) };
            if ok == 0 {
                tracing::warn!("AssignProcessToJobObject falhou: {}", std::io::Error::last_os_error());
            }
        }
        Ok(Running { child, guard })
    }
}
