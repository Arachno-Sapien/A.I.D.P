use crate::workspace::WorkspaceError;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tauri::ipc::Channel;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "event", content = "data", rename_all = "camelCase")]
pub enum TerminalEvent {
    Output(String),
    Exit,
    /// What a coding agent on a cloud model has used so far (decision 0045).
    Usage(HarnessUse),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HarnessUse {
    /// All input, the cached part included.
    pub tokens_in: u32,
    pub tokens_cached: u32,
    pub tokens_out: u32,
    pub paused: bool,
}

impl From<crate::relay::Use> for HarnessUse {
    fn from(used: crate::relay::Use) -> Self {
        let fit = |n: u64| u32::try_from(n).unwrap_or(u32::MAX);
        Self {
            tokens_in: fit(used.tokens_in),
            tokens_cached: fit(used.tokens_cached),
            tokens_out: fit(used.tokens_out),
            paused: used.paused,
        }
    }
}

pub fn take_utf8(buf: &mut Vec<u8>) -> String {
    let mut out = String::new();
    let mut cursor = 0;
    loop {
        match std::str::from_utf8(&buf[cursor..]) {
            Ok(valid) => {
                out.push_str(valid);
                buf.clear();
                break;
            }
            Err(e) => {
                let valid = &buf[cursor..cursor + e.valid_up_to()];
                if let Ok(s) = std::str::from_utf8(valid) {
                    out.push_str(s);
                }
                cursor += e.valid_up_to();
                match e.error_len() {
                    Some(len) => {
                        out.push('\u{FFFD}');
                        cursor += len;
                    }
                    None => {
                        buf.drain(..cursor);
                        return out;
                    }
                }
            }
        }
    }
    out
}

pub fn default_shell() -> CommandBuilder {
    if cfg!(windows) {
        let mut cmd = CommandBuilder::new("powershell.exe");
        cmd.arg("-NoLogo");
        cmd
    } else {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
        let mut cmd = CommandBuilder::new(shell);
        // Terminal.app starts login shells, which is where macOS users set PATH.
        if cfg!(target_os = "macos") {
            cmd.arg("-l");
        }
        cmd.env("TERM", "xterm-256color");
        cmd
    }
}

pub struct Terminal {
    master: Arc<Mutex<Option<Box<dyn MasterPty + Send>>>>,
    /// To the writer thread: a program that doesn't read would block a write here.
    input: mpsc::Sender<Vec<u8>>,
    killed: Arc<AtomicBool>,
    /// The program's id, and a handle that keeps the id from going to another program.
    #[cfg(windows)]
    process: (Option<u32>, Box<dyn portable_pty::ChildKiller + Send + Sync>),
    /// Set by `ending_children`.
    #[cfg(windows)]
    ends_children: bool,
    /// Set by `holding`: dropped with the terminal.
    held: Option<Box<dyn std::any::Any + Send + Sync>>,
}

impl Terminal {
    pub fn start(
        root: &Path,
        mut shell: CommandBuilder,
        cols: u16,
        rows: u16,
        out: Channel<TerminalEvent>,
    ) -> Result<Self, WorkspaceError> {
        let clean_path = crate::workspace::display_path(root);
        shell.cwd(clean_path);
        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| WorkspaceError::Io {
                message: e.to_string(),
            })?;

        let mut child = pair.slave.spawn_command(shell).map_err(|e| {
            WorkspaceError::Io {
                message: e.to_string(),
            }
        })?;
        drop(pair.slave);

        let mut writer = pair.master.take_writer().map_err(|e| {
            WorkspaceError::Io {
                message: e.to_string(),
            }
        })?;

        let mut reader = pair.master.try_clone_reader().map_err(|e| {
            WorkspaceError::Io {
                message: e.to_string(),
            }
        })?;

        let master = Arc::new(Mutex::new(Some(pair.master)));
        let master_for_waiter = Arc::clone(&master);
        let killed = Arc::new(AtomicBool::new(false));
        let killed_for_waiter = Arc::clone(&killed);
        #[cfg(windows)]
        let process = (child.process_id(), child.clone_killer());

        // Reader thread: streams output to the Channel until EOF, then sends Exit
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let mut tmp = [0u8; 4096];
            loop {
                match reader.read(&mut tmp) {
                    Ok(0) => break,
                    Ok(n) => {
                        buf.extend_from_slice(&tmp[..n]);
                        let text = take_utf8(&mut buf);
                        if !text.is_empty() && out.send(TerminalEvent::Output(text)).is_err() {
                            return;
                        }
                    }
                    Err(_) => break,
                }
            }
            if !buf.is_empty() {
                let text = String::from_utf8_lossy(&buf).into_owned();
                let _ = out.send(TerminalEvent::Output(text));
            }
            let _ = out.send(TerminalEvent::Exit);
        });

        // Writer thread. Dropping portable-pty's Unix writer types a newline and Ctrl+D,
        // which would run a half-typed command, so it is kept until the program is gone.
        let (input, queued) = mpsc::channel::<Vec<u8>>();
        let (running, gone) = mpsc::channel::<()>();
        std::thread::spawn(move || {
            for data in queued {
                if writer.write_all(&data).and_then(|()| writer.flush()).is_err() {
                    break;
                }
            }
            // Fails once the waiter drops `running`: nothing is ever sent.
            let _ = gone.recv();
            drop(writer);
        });

        // Waiter thread: monitors child process. When it exits (or is killed),
        // drops master so ConPTY closes and reader thread gets EOF.
        std::thread::spawn(move || {
            loop {
                if killed_for_waiter.load(Ordering::SeqCst) {
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
                match child.try_wait() {
                    Ok(Some(_status)) => break,
                    Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                    Err(_) => break,
                }
            }
            // Drop master PTY so the reader thread's pipe unblocks on ConPTY
            if let Ok(mut lock) = master_for_waiter.lock() {
                let _ = lock.take();
            }
            drop(running);
        });

        Ok(Self {
            master,
            input,
            killed,
            #[cfg(windows)]
            process,
            #[cfg(windows)]
            ends_children: false,
            held: None,
        })
    }

    /// For a coding agent: closing it ends the programs it started too. Windows tells
    /// the programs in a closed terminal to end, but one still starting misses that and
    /// hangs, unseen. Not for the user's shell: a window opened from it may stay.
    #[cfg_attr(not(windows), allow(unused_mut))]
    pub fn ending_children(mut self) -> Self {
        #[cfg(windows)]
        {
            self.ends_children = true;
        }
        self
    }

    /// Keeps `value` until the terminal is dropped: a cloud model's lease.
    pub fn holding(mut self, value: Box<dyn std::any::Any + Send + Sync>) -> Self {
        self.held = Some(value);
        self
    }

    /// Queues `data`; fails once the program takes no more input.
    pub fn write(&mut self, data: &str) -> Result<(), WorkspaceError> {
        self.input
            .send(data.as_bytes().to_vec())
            .map_err(|_| WorkspaceError::Io {
                message: "the terminal takes no more input".into(),
            })
    }

    pub fn resize(&self, cols: u16, rows: u16) -> Result<(), WorkspaceError> {
        let lock = self
            .master
            .lock()
            .map_err(|_| WorkspaceError::Storage {
                message: "poisoned terminal master lock".into(),
            })?;
        if let Some(master) = lock.as_ref() {
            master
                .resize(PtySize {
                    rows,
                    cols,
                    pixel_width: 0,
                    pixel_height: 0,
                })
                .map_err(|e| WorkspaceError::Io {
                    message: e.to_string(),
                })?;
        }
        Ok(())
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        // First: they are found through the program, and closing the terminal ends it.
        #[cfg(windows)]
        if let (true, Some(pid)) = (self.ends_children, self.process.0) {
            // taskkill lists the tree and then ends it. What the program starts in
            // between is in this job, which ends it when dropped. Only now, so that
            // what it opened earlier (a browser) isn't in it.
            let job = crate::tools::command::Job::holding_id(pid);
            crate::tools::command::end_tree(pid);
            drop(job);
        }
        self.killed.store(true, Ordering::SeqCst);
        if let Ok(mut lock) = self.master.lock() {
            let _ = lock.take();
        }
        // After the program: a cloud model's session ends with its agent.
        drop(self.held.take());
    }
}

/// The open terminals by id: the shell is 0, each harness tab has its own.
#[derive(Default)]
pub struct TerminalState {
    terms: Mutex<HashMap<u32, Terminal>>,
    /// For the tabs on a cloud model (decision 0045). Here, not managed on its own,
    /// because a command takes ten arguments at most and `harness_open` uses them.
    pub relay: crate::relay::Relay,
}

impl TerminalState {
    fn terms(&self) -> Result<MutexGuard<'_, HashMap<u32, Terminal>>, WorkspaceError> {
        self.terms.lock().map_err(|_| WorkspaceError::Storage {
            message: "poisoned terminal lock".into(),
        })
    }

    /// Stores `term` under `id`, ending the one that had it.
    pub fn insert(&self, id: u32, term: Terminal) -> Result<(), WorkspaceError> {
        // The guard is gone before the old terminal is dropped.
        let _old = self.terms()?.insert(id, term);
        Ok(())
    }

    pub fn write(&self, id: u32, data: &str) -> Result<(), WorkspaceError> {
        if let Some(term) = self.terms()?.get_mut(&id) {
            let _ = term.write(data);
        }
        Ok(())
    }

    pub fn resize(&self, id: u32, cols: u16, rows: u16) -> Result<(), WorkspaceError> {
        if let Some(term) = self.terms()?.get(&id) {
            let _ = term.resize(cols, rows);
        }
        Ok(())
    }

    pub fn close(&self, id: u32) -> Result<(), WorkspaceError> {
        let _old = self.terms()?.remove(&id);
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_shell_is_login() {
        let shell = default_shell();
        assert!(shell.get_argv().iter().any(|a| a == "-l"), "{:?}", shell.get_argv());
    }

    #[test]
    fn take_utf8_table() {
        // é is [0xC3, 0xA9]
        let mut buf = vec![0xC3];
        assert_eq!(take_utf8(&mut buf), "");
        assert_eq!(buf, vec![0xC3]);
        buf.push(0xA9);
        assert_eq!(take_utf8(&mut buf), "é");
        assert!(buf.is_empty());

        // € is [0xE2, 0x82, 0xAC]
        let mut buf = vec![0xE2];
        assert_eq!(take_utf8(&mut buf), "");
        assert_eq!(buf, vec![0xE2]);
        buf.extend_from_slice(&[0x82, 0xAC]);
        assert_eq!(take_utf8(&mut buf), "€");
        assert!(buf.is_empty());

        // invalid byte 0xFF in the middle
        let mut buf = vec![0x61, 0xFF, 0x62];
        assert_eq!(take_utf8(&mut buf), "a\u{FFFD}b");
        assert!(buf.is_empty());
    }
}

