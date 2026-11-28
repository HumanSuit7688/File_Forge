use crate::domain::Problem;
use std::ffi::OsString;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub fn run(
    exe: &Path,
    args: &[OsString],
    cancelled: &dyn Fn() -> bool,
) -> Result<(i32, String), Problem> {
    let execution_error = || {
        Problem::new(
            "qpdf_start",
            "Не удалось запустить qpdf. Проверьте компоненты FileForge.",
        )
    };
    if cancelled() {
        return Err(super::cancelled());
    }
    let mut output = tempfile::tempfile().map_err(|_| execution_error())?;
    let mut command = Command::new(exe);
    command
        .args(args)
        .current_dir(exe.parent().ok_or_else(execution_error)?)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(output.try_clone().map_err(|_| execution_error())?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(windows)]
    let job = windows::job().map_err(|_| execution_error())?;
    let mut child = command.spawn().map_err(|_| execution_error())?;
    #[cfg(windows)]
    if windows::attach(&job, &child).is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return Err(execution_error());
    }
    let deadline = Instant::now() + Duration::from_secs(30);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if !cancelled() && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(25))
            }
            result => {
                let _ = child.kill();
                let _ = child.wait();
                if result.is_err() {
                    return Err(execution_error());
                }
                return Err(if cancelled() {
                    super::cancelled()
                } else {
                    Problem::new("qpdf_timeout", "PDF не удалось обработать за 30 секунд.")
                });
            }
        }
    };
    output
        .seek(SeekFrom::Start(0))
        .map_err(|_| execution_error())?;
    let mut bytes = Vec::new();
    output
        .take(65_537)
        .read_to_end(&mut bytes)
        .map_err(|_| execution_error())?;
    if bytes.len() > 65_536 {
        return Err(execution_error());
    }
    Ok((
        status.code().unwrap_or(-1),
        String::from_utf8_lossy(&bytes).into_owned(),
    ))
}

#[cfg(windows)]
mod windows {
    use std::io;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::process::Child;
    use windows_sys::Win32::System::JobObjects::*;

    pub fn job() -> io::Result<OwnedHandle> {
        // A qpdf invocation is a single process. Its job closes on cancellation and app exit.
        unsafe {
            let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            let handle = OwnedHandle::from_raw_handle(handle);
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
                | JOB_OBJECT_LIMIT_PROCESS_MEMORY
                | JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
            limits.BasicLimitInformation.ActiveProcessLimit = 1;
            limits.ProcessMemoryLimit = 768 * 1024 * 1024;
            if SetInformationJobObject(
                handle.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&limits).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(handle)
        }
    }

    pub fn attach(job: &OwnedHandle, child: &Child) -> io::Result<()> {
        if unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) } == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
}
