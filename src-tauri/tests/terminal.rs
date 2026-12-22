#![allow(clippy::unwrap_used)]

mod common;

use aidp_lib::harness::{Harness, command, custom_command, installed_in};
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

#[test]
fn a_users_agent_runs_in_the_shell_with_ollamas_variables() {
    let cmd = custom_command("aider --model ollama_chat/{model} --again {model}", "aidp-harness:m");
    let argv: Vec<&str> = cmd.get_argv().iter().map(|a| a.to_str().unwrap()).collect();
    let line = "aider --model ollama_chat/aidp-harness:m --again aidp-harness:m";
    let var = |name: &str| cmd.get_env(name).and_then(|v| v.to_str()).map(str::to_string);
    if cfg!(windows) {
        assert_eq!(argv, ["cmd.exe", "/D", "/C", "call", "%AIDP_COMMAND%"]);
        assert_eq!(var("AIDP_COMMAND").unwrap(), line);
        assert_eq!(var("NoDefaultCurrentDirectoryInExePath").unwrap(), "1");
    } else {
        assert_eq!(argv, ["sh", "-c", line]);
        assert_eq!(var("TERM").unwrap(), "xterm-256color");
    }
    // Set over whatever the user's environment holds, so a real key isn't used.
    for (name, value) in [
        ("OPENAI_BASE_URL", "http://127.0.0.1:11434/v1"),
        ("OPENAI_API_BASE", "http://127.0.0.1:11434/v1"),
        ("ANTHROPIC_BASE_URL", "http://127.0.0.1:11434"),
        ("OLLAMA_HOST", "127.0.0.1:11434"),
        ("OLLAMA_API_BASE", "http://127.0.0.1:11434"),
        ("OPENAI_API_KEY", "ollama"),
        ("ANTHROPIC_AUTH_TOKEN", "ollama"),
        ("ANTHROPIC_API_KEY", ""),
    ] {
        assert_eq!(var(name).as_deref(), Some(value), "{name}");
    }
}

/// Runs `cmd` in `folder` until it exits, and returns what it printed.
fn output_of(folder: &Path, cmd: CommandBuilder) -> String {
    let (channel, events) = capture_terminal();
    let mut term = Terminal::start(folder, cmd, 200, 24, channel).unwrap();
    let start = Instant::now();
    let mut answered_cursor = false;
    loop {
        let (printed, exited) = {
            let events = events.lock().unwrap();
            let printed: String = events
                .iter()
                .filter_map(|e| match e {
                    TerminalEvent::Output(s) => Some(s.as_str()),
                    _ => None,
                })
                .collect();
            (printed, events.contains(&TerminalEvent::Exit))
        };
        if exited {
            return printed;
        }
        if !answered_cursor && printed.contains("\u{1b}[6n") {
            term.write("\u{1b}[1;1R").unwrap();
            answered_cursor = true;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "still running: {printed}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_users_command_really_runs_with_quotes_and_and() {
    let temp = TempDir::new();
    let dir = temp.path().join("my tools");
    std::fs::create_dir(&dir).unwrap();
    let command = if cfg!(windows) {
        std::fs::write(dir.join("say.cmd"), "@echo ran-%~1 at=%~2\r\n").unwrap();
        // %VARIABLES% are expanded in the first command only.
        r#"".\my tools\say.cmd" "{model}" %OPENAI_BASE_URL% && echo done-too"#
    } else {
        std::fs::write(dir.join("say.sh"), "echo \"ran-$1 at=$2\"\n").unwrap();
        r#"sh "my tools/say.sh" "{model}" "$OPENAI_BASE_URL" && echo done-too"#
    };
    let printed = output_of(temp.path(), custom_command(command, "aidp-harness:m"));
    assert!(printed.contains("ran-aidp-harness:m"), "{printed}");
    assert!(printed.contains("at=http://127.0.0.1:11434/v1"), "{printed}");
    // The last line printed before the program exits, which closing too soon loses.
    assert!(printed.contains("done-too"), "{printed}");
}

#[cfg(windows)]
#[test]
fn a_users_agent_does_not_run_a_program_planted_in_the_folder() {
    let temp = TempDir::new();
    std::fs::write(temp.path().join("aidp-planted.cmd"), "@echo planted-ran\r\n").unwrap();
    let cmd = custom_command("aidp-planted {model}", "m");
    let mut unguarded = cmd.clone();
    unguarded.env_remove("NoDefaultCurrentDirectoryInExePath");
    assert!(
        output_of(temp.path(), unguarded).contains("planted-ran"),
        "without the guard it runs, or this test proves nothing"
    );
    assert!(!output_of(temp.path(), cmd).contains("planted-ran"));
}

/// A program the agent has only just started misses Windows' "terminal closed" message
/// and hangs, unseen. Node does it readily, and many agents run on it.
#[cfg(windows)]
#[test]
fn closing_an_agent_that_is_still_starting_leaves_nothing_running() {
    let marker = format!("aidp-leak-{}", std::process::id());
    let runs: Vec<_> = (0..12)
        .map(|i| {
            let command = format!("node -e \"setInterval(() => {{}}, 1000)\" {marker} {{model}}");
            std::thread::spawn(move || {
                let temp = TempDir::new();
                let (channel, _events) = capture_terminal();
                let cmd = custom_command(&command, "m");
                let mut term = Terminal::start(temp.path(), cmd, 80, 24, channel)
                    .unwrap()
                    .ending_children();
                // ConPTY asks where the cursor is, and starts nothing until it is told.
                term.write("\u{1b}[1;1R").unwrap();
                std::thread::sleep(Duration::from_millis(i * 12));
                drop(term);
            })
        })
        .collect();
    for run in runs {
        run.join().unwrap();
    }
    std::thread::sleep(Duration::from_secs(1));
    // Ends what it finds, so a failing run leaves nothing behind either.
    let script = format!(
        "$l = @(Get-CimInstance Win32_Process -Filter \"Name='node.exe'\" | Where-Object {{ $_.CommandLine -like '*{marker}*' }}); $l | ForEach-Object {{ Stop-Process -Id $_.ProcessId -Force }}; $l.Count"
    );
    let out = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-Command", &script])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "0", "programs still running");
}
