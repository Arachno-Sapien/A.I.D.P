#![allow(clippy::unwrap_used)]

mod common;

use aidp_lib::harness::{Harness, command, installed_in};
use aidp_lib::tools::pty::{Terminal, TerminalEvent, TerminalState};
use common::{capture_terminal, TempDir};
use portable_pty::CommandBuilder;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[test]
fn terminal_runs_in_the_folder() {
    let temp = TempDir::new();
    let (channel, events) = capture_terminal();

    let shell = if cfg!(windows) {
        CommandBuilder::new("cmd.exe")
    } else {
        CommandBuilder::new("sh")
    };

    let mut term = Terminal::start(temp.path(), shell, 80, 24, channel).unwrap();

    let cmd = if cfg!(windows) { "cd\r\n" } else { "pwd\n" };
    term.write(cmd).unwrap();

    let folder_name = temp.path().file_name().unwrap().to_str().unwrap();

    let start = Instant::now();
    let mut found = false;
    while start.elapsed() < Duration::from_secs(10) {
        let lock = events.lock().unwrap();
        let all_output: String = lock
            .iter()
            .filter_map(|e| match e {
                TerminalEvent::Output(s) => Some(s.as_str()),
                _ => None,
            })
            .collect();
        if all_output.contains("\u{1b}[6n") {
            let _ = term.write("\u{1b}[1;1R");
        }
        if all_output.contains(folder_name) {
            found = true;
            break;
        }
        drop(lock);
        let _ = term.write(cmd);
        std::thread::sleep(Duration::from_millis(100));
    }

    assert!(found, "terminal output did not contain folder name within 10s");
}

#[test]
fn terminal_exit_is_reported() {
    let temp = TempDir::new();
    let (channel, events) = capture_terminal();

    let shell = if cfg!(windows) {
        CommandBuilder::new("cmd.exe")
    } else {
        CommandBuilder::new("sh")
    };

    let mut term = Terminal::start(temp.path(), shell, 80, 24, channel).unwrap();

    let start = Instant::now();
    let mut exited = false;
    let mut answered_cursor = false;
    while start.elapsed() < Duration::from_secs(10) {
        let lock = events.lock().unwrap();
        eprintln!("Exit test events: {:?}", *lock);
        if lock.iter().any(|e| matches!(e, TerminalEvent::Exit)) {
            exited = true;
            break;
        }
        let all_output: String = lock
            .iter()
            .filter_map(|e| match e {
                TerminalEvent::Output(s) => Some(s.as_str()),
                _ => None,
            })
            .collect();
        if all_output.contains("\u{1b}[6n") && !answered_cursor {
            let _ = term.write("\u{1b}[1;1R");
            answered_cursor = true;
        }
        drop(lock);
        let _ = term.write("exit\r\n");
        std::thread::sleep(Duration::from_millis(100));
    }

    assert!(exited, "terminal exit was not reported within 10s");
}


/// A program's file name as a harness installer writes it on this system.
fn program_file(name: &str) -> String {
    if cfg!(windows) { format!("{name}.cmd") } else { name.to_string() }
}

fn put(dir: &Path, name: &str) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join(program_file(name)), b"").unwrap();
}

#[test]
fn harnesses_are_found_on_path_and_where_ollama_also_looks() {
    let temp = TempDir::new();
    let bin = temp.path().join("bin");
    let home = temp.path().join("home");
    assert_eq!(installed_in([bin.clone()], Some(&home)), []);

    put(&bin, "codex");
    assert_eq!(installed_in([bin.clone()], Some(&home)), [Harness::Codex]);

    put(&home.join(".claude").join("local"), "claude");
    put(&home.join(".opencode").join("bin"), "opencode");
    assert_eq!(installed_in([bin.clone()], Some(&home)), Harness::ALL);
    assert_eq!(installed_in([bin], None), [Harness::Codex]);

    let local = temp.path().join("other");
    put(&local.join(".local").join("bin"), "claude");
    // Ollama looks there for Claude Code only.
    put(&local.join(".local").join("bin"), "codex");
    assert_eq!(installed_in([], Some(&local)), [Harness::ClaudeCode]);
}

#[test]
fn a_relative_path_entry_finds_no_harness() {
    // Tests run in the package folder, so this entry really resolves.
    let rel = PathBuf::from("target").join(format!("harness-probe-{}", std::process::id()));
    put(&rel, "claude");
    let found = installed_in([rel.clone()], None);
    std::fs::remove_dir_all(&rel).unwrap();
    assert_eq!(found, []);
}

#[test]
fn a_harness_starts_through_ollama_with_fixed_arguments() {
    let ollama = Path::new("/opt/ollama");
    for (harness, program) in Harness::ALL.into_iter().zip(["claude", "codex", "opencode"]) {
        let cmd = command(ollama, harness, "aidp-harness:qwen3.5-2b");
        let argv: Vec<&str> = cmd.get_argv().iter().map(|a| a.to_str().unwrap()).collect();
        assert_eq!(
            argv,
            ["/opt/ollama", "launch", program, "--model", "aidp-harness:qwen3.5-2b"]
        );
        // Nothing that skips the harness's own permission prompts.
        for flag in ["skip", "yolo", "yes"] {
            assert!(argv.iter().all(|a| !a.contains(flag)), "{argv:?}");
        }
        assert_eq!(cmd.get_env("OLLAMA_HOST").unwrap(), "127.0.0.1:11434");
        if cfg!(windows) {
            assert_eq!(cmd.get_env("NoDefaultCurrentDirectoryInExePath").unwrap(), "1");
        } else {
            assert_eq!(cmd.get_env("TERM").unwrap(), "xterm-256color");
        }
    }
}

/// npm's `codex.cmd` runs a bare `node`, which cmd.exe looks for in the open folder first.
#[cfg(windows)]
#[test]
fn a_harness_does_not_run_programs_planted_in_the_folder() {
    let temp = TempDir::new();
    std::fs::write(temp.path().join("aidp-planted.cmd"), "@echo planted-ran\r\n").unwrap();
    let harness = command(Path::new("ollama"), Harness::Codex, "m");
    let guard = "NoDefaultCurrentDirectoryInExePath";
    let run = |value: Option<&std::ffi::OsStr>| {
        let mut cmd = std::process::Command::new("cmd.exe");
        cmd.args(["/D", "/C", "aidp-planted"]).current_dir(temp.path()).env_remove(guard);
        if let Some(value) = value {
            cmd.env(guard, value);
        }
        String::from_utf8_lossy(&cmd.output().unwrap().stdout).contains("planted-ran")
    };
    assert!(run(None), "without the guard it runs, or this test proves nothing");
    assert!(!run(harness.get_env(guard)));
}

fn shell() -> CommandBuilder {
    CommandBuilder::new(if cfg!(windows) { "cmd.exe" } else { "sh" })
}

/// Writes `line` to terminal `id` until `done` is true, answering ConPTY's cursor question.
fn type_until(
    state: &TerminalState,
    id: u32,
    line: &str,
    events: &Mutex<Vec<TerminalEvent>>,
    done: impl Fn(&[TerminalEvent]) -> bool,
) -> bool {
    let start = Instant::now();
    let mut answered_cursor = false;
    while start.elapsed() < Duration::from_secs(10) {
        {
            let events = events.lock().unwrap();
            if done(&events) {
                return true;
            }
            if !answered_cursor
                && events
                    .iter()
                    .any(|e| matches!(e, TerminalEvent::Output(s) if s.contains("\u{1b}[6n")))
            {
                state.write(id, "\u{1b}[1;1R").unwrap();
                answered_cursor = true;
            }
        }
        state.write(id, line).unwrap();
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

#[test]
fn closing_one_terminal_leaves_the_other_running() {
    let temp = TempDir::new();
    let state = TerminalState::default();
    let (first, first_events) = capture_terminal();
    let (second, second_events) = capture_terminal();
    state.insert(0, Terminal::start(temp.path(), shell(), 80, 24, first).unwrap()).unwrap();
    state.insert(1, Terminal::start(temp.path(), shell(), 80, 24, second).unwrap()).unwrap();

    let printed = |events: &[TerminalEvent]| {
        let all: String = events
            .iter()
            .filter_map(|e| match e {
                TerminalEvent::Output(s) => Some(s.as_str()),
                _ => None,
            })
            .collect();
        all.contains("still-here")
    };
    let exited = |events: &[TerminalEvent]| events.contains(&TerminalEvent::Exit);
    let echo = "echo still-here\r\n";
    assert!(type_until(&state, 0, echo, &first_events, printed), "first never ran");

    state.close(0).unwrap();
    let start = Instant::now();
    while !exited(&first_events.lock().unwrap()) {
        assert!(start.elapsed() < Duration::from_secs(10), "closed terminal kept running");
        std::thread::sleep(Duration::from_millis(50));
    }
    state.resize(1, 100, 30).unwrap();
    assert!(type_until(&state, 1, echo, &second_events, printed), "second stopped");
    assert!(!exited(&second_events.lock().unwrap()));
}
