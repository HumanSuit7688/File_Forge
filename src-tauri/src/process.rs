use crate::domain::Problem;
use std::ffi::OsString;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub struct Limits {
    pub name: &'static str,
    pub seconds: u64,
    pub processes: u32,
    pub memory_mib: usize,
}

pub fn run(
    exe: &Path,
    args: &[OsString],
    limits: &Limits,
    cancelled: &dyn Fn() -> bool,
) -> Result<(i32, String), Problem> {
    execute(exe, args, limits, cancelled, None)
}

pub fn run_progress(
    exe: &Path,
    args: &[OsString],
    limits: &Limits,
    cancelled: &dyn Fn() -> bool,
    lines: &mut dyn FnMut(&str),
) -> Result<i32, Problem> {
    execute(exe, args, limits, cancelled, Some(lines)).map(|(code, _)| code)
}

fn execute(
    exe: &Path,
    args: &[OsString],
    limits: &Limits,
    cancelled: &dyn Fn() -> bool,
    mut lines: Option<&mut dyn FnMut(&str)>,
) -> Result<(i32, String), Problem> {
    const MAX_DIAGNOSTICS: u64 = 128 * 1024;
    const MAX_PROGRESS: u64 = 4 * 1024 * 1024;
    let execution_error = || {
        Problem::new(
            "engine_start",
            &format!("Не удалось запустить {}.", limits.name),
        )
    };
    let cancelled_error = || Problem::new("cancelled", "Операция отменена.");
    if cancelled() {
        return Err(cancelled_error());
    }
    let mut output = tempfile::NamedTempFile::new().map_err(|_| execution_error())?;
    // Reopen creates a separate file cursor. Cloning the Windows handle would share the writer's cursor.
    let writer = output.reopen().map_err(|_| execution_error())?;
    let stderr = if lines.is_some() {
        Stdio::null()
    } else {
        Stdio::from(writer.try_clone().map_err(|_| execution_error())?)
    };
    let max_output = if lines.is_some() {
        MAX_PROGRESS
    } else {
        MAX_DIAGNOSTICS
    };
    let mut command = Command::new(exe);
    command
        .args(args)
        .current_dir(exe.parent().ok_or_else(execution_error)?)
        .stdin(Stdio::null())
        .stderr(stderr)
        .stdout(writer);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(windows)]
    let mut job = Some(windows::job(limits).map_err(|_| execution_error())?);
    let mut child = command.spawn().map_err(|_| execution_error())?;
    #[cfg(windows)]
    if windows::attach(job.as_ref().expect("job exists"), &child).is_err() {
        // A tiny executable can finish before assignment. There is nothing left to supervise.
        if !matches!(child.try_wait(), Ok(Some(_))) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(execution_error());
        }
    }
    let deadline = Instant::now() + Duration::from_secs(limits.seconds);
    let mut pending = Vec::new();
    let status = loop {
        let stop = if cancelled() {
            Some(cancelled_error())
        } else if Instant::now() >= deadline {
            Some(Problem::new(
                "engine_timeout",
                &format!(
                    "{} не завершил операцию за {} с.",
                    limits.name, limits.seconds
                ),
            ))
        } else if output
            .as_file()
            .metadata()
            .map_or(true, |meta| meta.len() > max_output)
        {
            Some(execution_error())
        } else if let Some(callback) = lines.as_deref_mut() {
            read_lines(output.as_file_mut(), &mut pending, callback)
                .err()
                .map(|_| execution_error())
        } else {
            None
        };
        match (child.try_wait(), stop) {
            (Ok(Some(status)), None) => break status,
            (Ok(None), None) => std::thread::sleep(Duration::from_millis(25)),
            (_, problem) => {
                #[cfg(windows)]
                drop(job.take());
                let _ = child.kill();
                let _ = child.wait();
                return Err(problem.unwrap_or_else(execution_error));
            }
        }
    };
    #[cfg(windows)]
    drop(job.take());
    if let Some(callback) = lines {
        read_lines(output.as_file_mut(), &mut pending, callback).map_err(|_| execution_error())?;
        return Ok((status.code().unwrap_or(-1), String::new()));
    }
    output
        .seek(SeekFrom::Start(0))
        .map_err(|_| execution_error())?;
    let mut bytes = Vec::new();
    output
        .take(MAX_DIAGNOSTICS + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| execution_error())?;
    if bytes.len() as u64 > MAX_DIAGNOSTICS {
        return Err(execution_error());
    }
    Ok((
        status.code().unwrap_or(-1),
        String::from_utf8_lossy(&bytes).into_owned(),
    ))
}

fn read_lines(
    file: &mut File,
    pending: &mut Vec<u8>,
    visit: &mut dyn FnMut(&str),
) -> std::io::Result<()> {
    file.take(64 * 1024).read_to_end(pending)?;
    let consumed = pending
        .iter()
        .rposition(|byte| *byte == b'\n')
        .map_or(0, |i| i + 1);
    for line in pending[..consumed].split(|byte| *byte == b'\n') {
        if let Ok(line) = std::str::from_utf8(line) {
            visit(line.trim_end_matches('\r'));
        }
    }
    pending.drain(..consumed);
    if pending.len() > 8192 {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    Ok(())
}

#[cfg(windows)]
mod windows {
    use std::io;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::process::Child;
    use windows_sys::Win32::System::JobObjects::*;

    pub fn job(limits: &super::Limits) -> io::Result<OwnedHandle> {
        // Closing the job terminates its entire process tree.
        unsafe {
            let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            let handle = OwnedHandle::from_raw_handle(handle);
            let mut settings = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            settings.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
                | JOB_OBJECT_LIMIT_JOB_MEMORY
                | JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
            settings.BasicLimitInformation.ActiveProcessLimit = limits.processes;
            settings.JobMemoryLimit = limits.memory_mib * 1024 * 1024;
            if SetInformationJobObject(
                handle.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&settings).cast(),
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
