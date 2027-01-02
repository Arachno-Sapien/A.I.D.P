#![allow(clippy::unwrap_used)]

mod common;

use aidp_lib::connections::{AppError, Services};
use aidp_lib::db;
use aidp_lib::db::connections::{insert_connection, set_models};
use aidp_lib::gateway::{ConnectionKind, ModelInfo};
use aidp_lib::harness::{
    Agent, Cloud, Harness, check_cloud, cloud, cloud_command, command, custom_command,
    installed_in,
};
use aidp_lib::relay::{Host, Relay};
use aidp_lib::secrets::{MemoryStore, SecretStore};
use secrecy::SecretString;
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
        skips_no_proxy(&cmd);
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
    skips_no_proxy(&cmd);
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

const REAL_KEY: &str = "sk-real-0123456789abcdef";

fn on_cloud(speaks: Host, window: Option<u32>) -> Cloud<'static> {
    Cloud { root: "http://127.0.0.1:5000", key: "session-key", model: "vendor/m-1", window, speaks }
}

fn var(cmd: &CommandBuilder, name: &str) -> Option<String> {
    cmd.get_env(name).and_then(|v| v.to_str()).map(str::to_string)
}

/// The line a built-in agent is run with, after the program.
fn line(cmd: &CommandBuilder) -> String {
    let argv: Vec<&str> = cmd.get_argv().iter().map(|a| a.to_str().unwrap()).collect();
    let (line, program) = if cfg!(windows) {
        assert_eq!(argv, ["cmd.exe", "/D", "/C", "call", "%AIDP_COMMAND%"]);
        assert_eq!(var(cmd, "NoDefaultCurrentDirectoryInExePath").as_deref(), Some("1"));
        (var(cmd, "AIDP_COMMAND").unwrap(), "\"%AIDP_PROGRAM%\" ")
    } else {
        assert_eq!(&argv[..2], ["sh", "-c"]);
        (argv[2].to_string(), "\"$AIDP_PROGRAM\" ")
    };
    assert_eq!(var(cmd, "AIDP_PROGRAM").as_deref(), Some("/opt/agent"));
    line.strip_prefix(program).unwrap().to_string()
}

fn skips_no_proxy(cmd: &CommandBuilder) {
    for name in ["NO_PROXY", "no_proxy"] {
        assert!(var(cmd, name).unwrap().ends_with("127.0.0.1,localhost"), "{name}");
    }
}

#[test]
fn claude_code_is_pointed_at_the_relay() {
    let path = Path::new("/opt/agent");
    let cmd = cloud_command(Agent::ClaudeCode(path), &on_cloud(Host::Anthropic, Some(9000)));
    assert_eq!(line(&cmd), "--model \"vendor/m-1\"");
    for (name, value) in [
        ("ANTHROPIC_BASE_URL", "http://127.0.0.1:5000"),
        ("ANTHROPIC_AUTH_TOKEN", "session-key"),
        ("ANTHROPIC_API_KEY", ""),
        ("CLAUDE_CODE_PROVIDER_MANAGED_BY_HOST", "1"),
        ("CLAUDE_CODE_USE_BEDROCK", ""),
        ("CLAUDE_CODE_USE_VERTEX", ""),
        ("CLAUDE_CODE_USE_GATEWAY", ""),
        ("ANTHROPIC_DEFAULT_OPUS_MODEL", "vendor/m-1"),
        ("ANTHROPIC_DEFAULT_HAIKU_MODEL", "vendor/m-1"),
        ("CLAUDE_CODE_SUBAGENT_MODEL", "vendor/m-1"),
    ] {
        assert_eq!(var(&cmd, name).as_deref(), Some(value), "{name}");
    }
    skips_no_proxy(&cmd);

    let only_for_others = [
        "CLAUDE_CODE_ATTRIBUTION_HEADER",
        "CLAUDE_CODE_AUTO_MODE_SERVER",
        "CLAUDE_CODE_MAX_CONTEXT_TOKENS",
        "CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS",
    ];
    // What the user's own environment holds stays; nothing of these is added for Anthropic.
    for name in only_for_others {
        assert_eq!(var(&cmd, name), std::env::var(name).ok(), "{name}");
    }
    let router = cloud_command(Agent::ClaudeCode(path), &on_cloud(Host::OpenRouter, Some(9000)));
    assert_eq!(var(&router, "CLAUDE_CODE_MAX_CONTEXT_TOKENS").as_deref(), Some("9000"));
    assert_eq!(var(&router, "CLAUDE_CODE_ATTRIBUTION_HEADER").as_deref(), Some("0"));
    assert_eq!(var(&router, only_for_others[3]), std::env::var(only_for_others[3]).ok());
    let translated = cloud_command(Agent::ClaudeCode(path), &on_cloud(Host::OpenAi, None));
    assert_eq!(var(&translated, "CLAUDE_CODE_MAX_CONTEXT_TOKENS").as_deref(), Some("128000"));
    assert_eq!(var(&translated, "CLAUDE_CODE_AUTO_MODE_SERVER").as_deref(), Some("0"));
    assert_eq!(var(&translated, "CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS").as_deref(), Some("1"));
}

#[test]
fn codex_gets_a_provider_of_its_own() {
    let cmd = cloud_command(Agent::Codex(Path::new("/opt/agent")), &on_cloud(Host::Other, None));
    assert_eq!(
        line(&cmd),
        "-c model_provider=aidp -c model_providers.aidp.name=AIDP \
         -c model_providers.aidp.base_url=http://127.0.0.1:5000/v1 \
         -c model_providers.aidp.env_key=AIDP_SESSION_KEY -c model_context_window=128000 \
         -m \"vendor/m-1\""
    );
    assert_eq!(var(&cmd, "AIDP_SESSION_KEY").as_deref(), Some("session-key"));
    skips_no_proxy(&cmd);
}

#[test]
fn opencode_is_set_up_for_its_version() {
    let path = Path::new("/opt/agent");
    let config = |cmd: &CommandBuilder| -> serde_json::Value {
        serde_json::from_str(&var(cmd, "OPENCODE_CONFIG_CONTENT").unwrap()).unwrap()
    };
    let one = cloud_command(Agent::OpenCode(path, 1), &on_cloud(Host::Other, Some(40_000)));
    assert_eq!(line(&one), "--model \"aidp/vendor/m-1\"");
    assert_eq!(
        config(&one),
        serde_json::json!({
            "model": "aidp/vendor/m-1", "small_model": "aidp/vendor/m-1",
            "provider": { "aidp": {
                "npm": "@ai-sdk/openai-compatible", "name": "A.I.D.P",
                "options": { "baseURL": "http://127.0.0.1:5000/v1", "apiKey": "session-key" },
                "models": { "vendor/m-1": { "name": "vendor/m-1", "limit": { "context": 40000, "output": 8192 } } },
            } },
        })
    );
    let claude = cloud_command(Agent::OpenCode(path, 1), &on_cloud(Host::Anthropic, None));
    assert_eq!(config(&claude)["provider"]["aidp"]["npm"], "@ai-sdk/anthropic");
    let two = cloud_command(Agent::OpenCode(path, 2), &on_cloud(Host::Other, None));
    assert_eq!(line(&two), "--standalone");
    let provider = &config(&two)["providers"]["aidp"];
    assert_eq!(provider["package"], "@opencode/ai/providers/openai-compatible");
    assert_eq!(provider["env"], serde_json::json!(["AIDP_SESSION_KEY"]));
    assert_eq!(provider["settings"]["baseURL"], "http://127.0.0.1:5000/v1");
    assert_eq!(var(&two, "AIDP_SESSION_KEY").as_deref(), Some("session-key"));
}

#[test]
fn a_users_agent_on_a_cloud_model_gets_the_relay_and_no_ollama() {
    let cmd = cloud_command(Agent::Custom("aider --model openai/{model}"), &on_cloud(Host::Other, None));
    let ran = if cfg!(windows) {
        var(&cmd, "AIDP_COMMAND").unwrap()
    } else {
        cmd.get_argv()[2].to_str().unwrap().to_string()
    };
    assert_eq!(ran, "aider --model openai/vendor/m-1");
    for (name, value) in [
        ("OPENAI_BASE_URL", "http://127.0.0.1:5000/v1"),
        ("OPENAI_API_BASE", "http://127.0.0.1:5000/v1"),
        ("ANTHROPIC_BASE_URL", "http://127.0.0.1:5000"),
        ("ANTHROPIC_API_BASE", "http://127.0.0.1:5000"),
        ("OPENAI_API_KEY", "session-key"),
        ("ANTHROPIC_AUTH_TOKEN", "session-key"),
        ("ANTHROPIC_API_KEY", "session-key"),
    ] {
        assert_eq!(var(&cmd, name).as_deref(), Some(value), "{name}");
    }
    assert_eq!(var(&cmd, "OLLAMA_API_BASE"), std::env::var("OLLAMA_API_BASE").ok());
    skips_no_proxy(&cmd);
}

#[test]
fn what_cannot_work_is_refused() {
    assert!(check_cloud(&Harness::Codex, Host::Anthropic, 1).is_err());
    assert!(check_cloud(&Harness::Codex, Host::OpenAi, 1).is_ok());
    assert!(check_cloud(&Harness::ClaudeCode, Host::Anthropic, 1).is_ok());
    assert!(check_cloud(&Harness::OpenCode, Host::Anthropic, 1).is_ok());
    assert_eq!(
        check_cloud(&Harness::OpenCode, Host::Anthropic, 2).unwrap_err(),
        "OpenCode 2 can't use this connection yet. Use Claude Code."
    );
}

fn with_connection(kind: ConnectionKind, base_url: &str) -> (Services, u32) {
    let mut conn = db::open_in_memory().unwrap();
    let id = insert_connection(&conn, kind, "Cloud", base_url, "cdef", 1).unwrap();
    let model = ModelInfo {
        id: "m".into(),
        display_name: "M".into(),
        context_window: Some(64_000),
        supports_tools: Some(true),
        effort_support: None,
    };
    set_models(&mut conn, id, &[model]).unwrap();
    let store = std::sync::Arc::new(MemoryStore::default());
    store.set(id, &SecretString::from(REAL_KEY.to_string())).unwrap();
    (Services::new(conn, store, reqwest::Client::new()), id)
}

#[tokio::test]
async fn a_cloud_launch_holds_no_real_key_and_ends_with_its_terminal() {
    let (services, id) = with_connection(ConnectionKind::OpenaiCompat, "https://api.openai.com/v1");
    let (upstream, window) = services.upstream_for(id, "m").unwrap();
    assert_eq!((upstream.host, window), (Host::OpenAi, Some(64_000)));

    let relay = Relay::default();
    let own = Harness::Custom("Aider".to_string());
    let (cmd, lease) = cloud(&services, &relay, 3, &own, Some("x {model}"), id, "m", |_| {})
        .await
        .unwrap();
    assert!(!format!("{cmd:?}").contains(REAL_KEY));
    assert_eq!(var(&cmd, "OPENAI_API_KEY").as_deref(), Some(lease.key()));
    let address = lease.root().trim_start_matches("http://").to_string();
    assert!(std::net::TcpStream::connect(&address).is_ok());

    // The terminal keeps the session; closing it ends it.
    let temp = TempDir::new();
    let (channel, _) = capture_terminal();
    let term = Terminal::start(temp.path(), shell(), 80, 24, channel)
        .unwrap()
        .ending_children()
        .holding(Box::new(lease));
    assert!(std::net::TcpStream::connect(&address).is_ok());
    drop(term);
    let start = Instant::now();
    while std::net::TcpStream::connect(&address).is_ok() {
        assert!(start.elapsed() < Duration::from_secs(5), "the port stayed open");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn a_launch_that_cannot_work_is_refused_before_the_relay_opens() {
    let relay = Relay::default();
    let own = Harness::Custom("Aider".to_string());
    for (kind, url, harness, model) in [
        (ConnectionKind::Ollama, "http://127.0.0.1:11434", &own, "m"),
        (ConnectionKind::OpenaiCompat, "https://api.openai.com/v1", &own, "m & calc"),
    ] {
        let (services, id) = with_connection(kind, url);
        let refused = cloud(&services, &relay, 3, harness, Some("x {model}"), id, model, |_| {}).await;
        assert!(matches!(refused, Err(AppError::InvalidInput { .. })));
    }
    let (services, _) = with_connection(ConnectionKind::OpenaiCompat, "https://api.openai.com/v1");
    let gone = cloud(&services, &relay, 3, &own, Some("x {model}"), 99, "m", |_| {}).await;
    assert!(matches!(gone, Err(AppError::NotFound)));
}

/// The built-in agents run through the shell, from a folder with a space in its name.
#[test]
fn a_program_in_a_folder_with_a_space_really_runs() {
    let temp = TempDir::new();
    // Not the `\\?\` form the test folder has, which cmd.exe can't run from.
    let dir = PathBuf::from(aidp_lib::workspace::display_path(temp.path())).join("my agents & co");
    std::fs::create_dir(&dir).unwrap();
    let program = dir.join(program_file("codex"));
    if cfg!(windows) {
        std::fs::write(&program, "@echo got %*\r\n@echo key=%AIDP_SESSION_KEY%\r\n").unwrap();
    } else {
        std::fs::write(&program, "#!/bin/sh\necho \"got $*\"\necho \"key=$AIDP_SESSION_KEY\"\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    let printed = output_of(temp.path(), cloud_command(Agent::Codex(&program), &on_cloud(Host::Other, None)));
    assert!(printed.contains("got -c model_provider=aidp"), "{printed}");
    assert!(printed.contains("vendor/m-1"), "{printed}");
    assert!(printed.contains("key=session-key"), "{printed}");
}

/// A half-typed line must not run when its terminal closes: portable-pty's Unix writer
/// sends a newline and Ctrl+D when it is dropped.
#[cfg(unix)]
#[test]
fn closing_a_terminal_does_not_run_a_half_typed_command() {
    let temp = TempDir::new();
    let (channel, _events) = capture_terminal();
    let mut term = Terminal::start(temp.path(), shell(), 80, 24, channel).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    term.write("touch marker").unwrap();
    std::thread::sleep(Duration::from_millis(500));
    drop(term);
    std::thread::sleep(Duration::from_secs(1));
    assert!(!temp.path().join("marker").exists(), "the command ran");
}

#[test]
fn a_program_that_does_not_read_blocks_no_other_terminal() {
    let temp = TempDir::new();
    let state = std::sync::Arc::new(TerminalState::default());
    let deaf = if cfg!(windows) {
        let mut c = CommandBuilder::new("cmd.exe");
        c.args(["/D", "/C", "ping -n 30 127.0.0.1 >nul"]);
        c
    } else {
        // Raw, or the system throws away what it can't hold instead of blocking.
        let mut c = CommandBuilder::new("sh");
        c.args(["-c", "stty raw; sleep 30"]);
        c
    };
    let (first, _first_events) = capture_terminal();
    let (second, _second_events) = capture_terminal();
    state.insert(0, Terminal::start(temp.path(), deaf, 80, 24, first).unwrap()).unwrap();
    state.insert(1, Terminal::start(temp.path(), shell(), 80, 24, second).unwrap()).unwrap();
    state.write(0, "\u{1b}[1;1R").unwrap();
    std::thread::sleep(Duration::from_millis(500));

    let flood = std::sync::Arc::clone(&state);
    std::thread::spawn(move || flood.write(0, &"x".repeat(4 * 1024 * 1024)));
    std::thread::sleep(Duration::from_millis(200));
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        state.write(1, "echo hi\r\n").unwrap();
        state.close(0).unwrap();
        done.send(()).unwrap();
    });
    finished
        .recv_timeout(Duration::from_secs(5))
        .expect("the other terminal or the close was blocked");
}
