use crate::workspace::WorkspaceError;
use std::path::Path;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, PartialEq)]
pub struct CommandResult {
    pub exit_code: Option<i32>,
    pub output: String,
    pub timed_out: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CommandEnd {
    Finished(CommandResult),
    Stopped,
}

pub fn tail(text: &str, max_chars: usize) -> String {
    let total = text.chars().count();
    if total <= max_chars {
        return text.to_string();
    }
    let skip = total - max_chars;
    let byte_idx = text
        .char_indices()
        .nth(skip)
        .map(|(idx, _)| idx)
        .unwrap_or(0);
    format!("[earlier output cut]\n{}", &text[byte_idx..])
}

async fn read_capped<R: tokio::io::AsyncRead + Unpin>(mut reader: R) -> Vec<u8> {
    let mut buf = [0u8; 8192];
    let mut out = Vec::new();
    const MAX_CAPTURE: usize = 64 * 1024;
    while let Ok(n) = reader.read(&mut buf).await {
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n]);
        if out.len() > MAX_CAPTURE {
            let excess = out.len() - MAX_CAPTURE;
            out.drain(..excess);
        }
    }
    out
}

/// Every process a command starts, on Windows. Dropping the job ends them all,
/// including a process whose parent already exited, which `taskkill /T` misses.
/// Elsewhere the command's process group does the same.
#[cfg(windows)]
pub(crate) struct Job(windows_sys::Win32::Foundation::HANDLE);

// SAFETY: a job handle may be used and closed from any thread.
#[cfg(windows)]
unsafe impl Send for Job {}

#[cfg(windows)]
impl Job {
    /// A job holding `child` that ends its processes when dropped, or `None` if
    /// Windows refuses; the command then relies on `taskkill /T` alone.
    pub(crate) fn holding(child: &tokio::process::Child) -> Option<Job> {
        // ponytail: a process the shell starts before the assignment below
        // escapes the job; creating the child suspended would close that gap.
        Job::assign(child.raw_handle()?)
    }

    /// As `holding`, for a process known by its id. The caller keeps a handle to it,
    /// so the id can't have gone to another program.
    pub(crate) fn holding_id(pid: u32) -> Option<Job> {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{
            OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE,
        };
        // SAFETY: plain values; the handle is closed below, once the job has the process.
        unsafe {
            let process = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid);
            if process.is_null() {
                return None;
            }
            let job = Job::assign(process);
            CloseHandle(process);
            job
        }
    }

    fn assign(process: windows_sys::Win32::Foundation::HANDLE) -> Option<Job> {
        use windows_sys::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        };
        // SAFETY: null attributes and name are allowed; `info` outlives the call;
        // `process` is a live process's handle; the job handle is owned by `Job`.
        unsafe {
            let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if handle.is_null() {
                return None;
            }
            let job = Job(handle);
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let limited = SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&info).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            ) != 0;
            (limited && AssignProcessToJobObject(job.0, process) != 0).then_some(job)
        }
    }
}

#[cfg(windows)]
impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateJobObjectW and is closed only here.
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

/// `kill_tree` for a `drop`, where nothing can be awaited. `pid` must still be running:
/// the programs it started are found through it.
#[cfg(windows)]
pub(crate) fn end_tree(pid: u32) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("taskkill")
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .creation_flags(0x0800_0000)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

/// How long the output readers get after a kill to reach the end of the output.
const KILL_GRACE: Duration = Duration::from_secs(2);

pub(crate) async fn kill_tree(pid: Option<u32>) {
    let Some(pid) = pid else { return };
    #[cfg(windows)]
    let mut killer = {
        let mut c = tokio::process::Command::new("taskkill");
        c.args(["/T", "/F", "/PID", &pid.to_string()]);
        c.creation_flags(0x0800_0000);
        c
    };
    #[cfg(not(windows))]
    let mut killer = {
        let mut c = tokio::process::Command::new("kill");
        c.args(["-KILL", "--", &format!("-{pid}")]);
        c
    };
    killer
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let _ = killer.status().await;
}

/// The output a reader has once it ends. A reader still blocked after the grace
/// period (a process outside the killed tree holds the output) is dropped.
async fn collect(mut task: tokio::task::JoinHandle<Vec<u8>>) -> Vec<u8> {
    match tokio::time::timeout(KILL_GRACE, &mut task).await {
        Ok(Ok(bytes)) => bytes,
        _ => {
            task.abort();
            Vec::new()
        }
    }
}

fn finished(
    exit_code: Option<i32>,
    stdout: &[u8],
    stderr: &[u8],
    timed_out: bool,
    output_limit: usize,
) -> CommandEnd {
    let mut combined = String::from_utf8_lossy(stdout).into_owned();
    let stderr = String::from_utf8_lossy(stderr);
    if !stderr.is_empty() {
        combined.push_str("\n--- stderr ---\n");
        combined.push_str(&stderr);
    }
    CommandEnd::Finished(CommandResult {
        exit_code,
        output: tail(&combined, output_limit),
        timed_out,
    })
}

/// The shell that runs `command`: `cmd.exe /D /S /C "<command>"` with no window on
/// Windows, `sh -c <command>` in its own process group elsewhere. No cwd or stdio set.
pub(crate) fn shell_command(command: &str) -> std::process::Command {
    if cfg!(windows) {
        let mut c = std::process::Command::new("cmd.exe");
        c.args(["/D", "/S", "/C"]);
        // cmd.exe looks in the current folder before PATH, so a `git.cmd` in the open
        // folder would run in place of the `git` the user approved (decision 0043).
        c.env("NoDefaultCurrentDirectoryInExePath", "1");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.raw_arg(format!("\"{command}\""));
            c.creation_flags(0x0800_0000);
        }
        c
    } else {
        let mut c = std::process::Command::new("sh");
        c.args(["-c", command]);
        #[cfg(not(windows))]
        {
            use std::os::unix::process::CommandExt;
            c.process_group(0);
        }
        c
    }
}

/// cmd.exe can't start in a network folder; it runs in C:\Windows instead.
pub(crate) fn check_folder(root: &Path) -> Result<(), WorkspaceError> {
    if cfg!(windows) && crate::workspace::display_path(root).starts_with(r"\\") {
        return Err(WorkspaceError::Io {
            message: "Commands can't run in a network folder on Windows. Open a folder on a drive of this computer.".to_string(),
        });
    }
    Ok(())
}

/// The process groups of the commands running now. Quitting runs no destructor, so
/// the app ends them itself; on Windows their jobs close with the process.
#[cfg(not(windows))]
static RUNNING: std::sync::Mutex<std::collections::BTreeSet<u32>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

#[cfg(not(windows))]
fn running() -> std::sync::MutexGuard<'static, std::collections::BTreeSet<u32>> {
    RUNNING.lock().unwrap_or_else(|e| e.into_inner())
}

/// A command's place in `RUNNING`, given up when dropped.
#[cfg(not(windows))]
struct Running(Option<u32>);

#[cfg(not(windows))]
impl Running {
    fn new(pid: Option<u32>) -> Self {
        running().extend(pid);
        Self(pid)
    }
}

#[cfg(not(windows))]
impl Drop for Running {
    fn drop(&mut self) {
        if let Some(pid) = self.0 {
            running().remove(&pid);
        }
    }
}

/// Ends every running command, for quitting.
#[cfg(not(windows))]
pub fn end_running() {
    for pid in running().iter() {
        let _ = std::process::Command::new("kill")
            .args(["-KILL", "--", &format!("-{pid}")])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

pub async fn run_command(
    root: &Path,
    command: &str,
    timeout: Duration,
    cancel: &CancellationToken,
    output_limit: usize,
) -> Result<CommandEnd, WorkspaceError> {
    check_folder(root)?;
    if !root.exists() || !root.is_dir() {
        return Err(WorkspaceError::NotFound);
    }

    let mut std_cmd = shell_command(command);

    std_cmd.current_dir(root);
    std_cmd.stdin(std::process::Stdio::null());
    std_cmd.stdout(std::process::Stdio::piped());
    std_cmd.stderr(std::process::Stdio::piped());

    let mut child = tokio::process::Command::from(std_cmd);
    child.kill_on_drop(true);

    let mut spawned = child.spawn().map_err(|e| WorkspaceError::Io {
        message: e.to_string(),
    })?;

    let pid = spawned.id();
    #[cfg(not(windows))]
    let _running = Running::new(pid);
    #[cfg(windows)]
    let job = Job::holding(&spawned);
    let stdout = spawned.stdout.take();
    let stderr = spawned.stderr.take();

    let mut stdout_task = tokio::spawn(async move {
        if let Some(reader) = stdout {
            read_capped(reader).await
        } else {
            Vec::new()
        }
    });

    let mut stderr_task = tokio::spawn(async move {
        if let Some(reader) = stderr {
            read_capped(reader).await
        } else {
            Vec::new()
        }
    });

    // The shell can exit while a process it started still holds the output
    // open (`start /b`, `&`), so reading to the end is part of the race too.
    let mut done = Box::pin(async {
        let status = spawned.wait().await;
        let out = (&mut stdout_task).await.unwrap_or_default();
        let err = (&mut stderr_task).await.unwrap_or_default();
        (status, out, err)
    });

    let timed_out = tokio::select! {
        (status, out, err) = &mut done => {
            let status = status.map_err(|e| WorkspaceError::Io {
                message: e.to_string(),
            })?;
            // End what the shell left running in its group (`cmd > /dev/null &`), as
            // dropping the job does on Windows. Its id stays reserved while a member lives.
            #[cfg(not(windows))]
            kill_tree(pid).await;
            return Ok(finished(status.code(), &out, &err, false, output_limit));
        }
        _ = tokio::time::sleep(timeout) => true,
        _ = cancel.cancelled() => false,
    };
    drop(done);

    kill_tree(pid).await;
    #[cfg(windows)]
    drop(job);
    let _ = spawned.start_kill();
    let _ = spawned.wait().await;

    if !timed_out {
        stdout_task.abort();
        stderr_task.abort();
        return Ok(CommandEnd::Stopped);
    }
    let (out, err) = tokio::join!(collect(stdout_task), collect(stderr_task));
    Ok(finished(None, &out, &err, true, output_limit))
}


#[cfg(all(test, windows))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_program_planted_in_the_folder_does_not_run_by_its_bare_name() {
        const GUARD: &str = "NoDefaultCurrentDirectoryInExePath";
        let dir = std::env::temp_dir().join(format!("aidp-planted-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("aidp-planted.cmd"), "@echo planted-ran\r\n").unwrap();
        let ran = |command: &str| {
            let mut c = shell_command(command);
            // A shell that sets it for its children (Claude Code's does) must not hide a miss.
            if !c.get_envs().any(|(name, _)| name == GUARD) {
                c.env_remove(GUARD);
            }
            let out = c.current_dir(&dir).output().unwrap().stdout;
            String::from_utf8_lossy(&out).contains("planted-ran")
        };
        let (bare, chained, by_path) =
            (ran("aidp-planted"), ran("echo x && aidp-planted"), ran(".\\aidp-planted"));
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(by_path, "a program of the folder still runs by its path");
        assert!(!bare && !chained, "bare {bare}, chained {chained}");
    }
}
