//! Coding agents (harnesses) on a local model, each in a terminal tab: the ones
//! `ollama launch` starts (decision 0042) and the user's own (decision 0044).

use crate::ollama::OLLAMA_URL;
use crate::ollama::process::first_in;
use crate::tools::run::is_hidden;
use portable_pty::CommandBuilder;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Type, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Harness {
    ClaudeCode,
    Codex,
    OpenCode,
    /// One the user saved in Settings, by its name.
    Custom(String),
}

impl Harness {
    pub const ALL: [Harness; 3] = [Harness::ClaudeCode, Harness::Codex, Harness::OpenCode];

    /// A built-in one's program, which is also the name `ollama launch` takes.
    pub fn program(&self) -> &str {
        match self {
            Harness::ClaudeCode => "claude",
            Harness::Codex => "codex",
            Harness::OpenCode => "opencode",
            Harness::Custom(name) => name,
        }
    }

    pub fn label(&self) -> &str {
        match self {
            Harness::ClaudeCode => "Claude Code",
            Harness::Codex => "Codex",
            Harness::OpenCode => "OpenCode",
            Harness::Custom(name) => name,
        }
    }
}

/// Windows installers leave a program or a `.cmd` shim.
#[cfg(target_os = "windows")]
const EXTENSIONS: &[&str] = &[".exe", ".cmd"];
#[cfg(not(target_os = "windows"))]
const EXTENSIONS: &[&str] = &[""];

/// The harnesses on this computer.
pub fn installed() -> Vec<Harness> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    installed_in(std::env::split_paths(&path), home.as_deref().map(Path::new))
}

/// `installed`, with the folders to look in: PATH's, then the ones under `home`
/// that `ollama launch` also tries.
pub fn installed_in(path: impl IntoIterator<Item = PathBuf>, home: Option<&Path>) -> Vec<Harness> {
    let path: Vec<PathBuf> = path.into_iter().collect();
    Harness::ALL
        .into_iter()
        .filter(|harness| {
            let fallbacks: &[&str] = match harness {
                Harness::ClaudeCode => &[".local/bin", ".claude/local"],
                Harness::Codex => &[],
                Harness::OpenCode => &[".opencode/bin"],
                Harness::Custom(_) => &[],
            };
            let fallbacks = home
                .into_iter()
                .flat_map(|h| fallbacks.iter().map(|f| h.join(f)));
            let dirs: Vec<PathBuf> = path.iter().cloned().chain(fallbacks).collect();
            EXTENSIONS.iter().any(|ext| {
                first_in(dirs.iter().cloned(), &format!("{}{ext}", harness.program())).is_some()
            })
        })
        .collect()
}

/// `ollama launch` for `harness` on `model`. It is started directly, so no shell
/// reads the model's name, and nothing here skips the harness's own prompts.
pub fn command(ollama: &Path, harness: Harness, model: &str) -> CommandBuilder {
    let mut cmd = CommandBuilder::new(ollama);
    cmd.args(["launch", harness.program(), "--model", model]);
    // A.I.D.P's own Ollama, whatever the user's variable points at.
    cmd.env("OLLAMA_HOST", OLLAMA_URL.trim_start_matches("http://"));
    if cfg!(windows) {
        // cmd.exe looks for programs in the open folder first, and npm's `codex.cmd`
        // runs a bare `node`: a folder could plant one.
        cmd.env("NoDefaultCurrentDirectoryInExePath", "1");
    } else {
        cmd.env("TERM", "xterm-256color");
    }
    cmd
}

/// The settings key the user's own coding agents are saved under, as a JSON list.
pub const CUSTOM_KEY: &str = "custom_harnesses";

/// A coding agent the user saved: a command with `{model}` where the model's name goes.
#[derive(Serialize, Deserialize, Type, Clone, Debug, PartialEq)]
pub struct CustomHarness {
    pub name: String,
    pub command: String,
}

/// The entry to save, or why it can't be.
pub fn check_custom(
    name: &str,
    command: &str,
    saved: &[CustomHarness],
) -> Result<CustomHarness, String> {
    let (name, command) = (name.trim(), command.trim());
    let hidden = |text: &str| text.chars().any(|c| c.is_control() || is_hidden(c));
    let lower = name.to_lowercase();
    let taken = Harness::ALL
        .iter()
        .map(Harness::label)
        .chain(saved.iter().map(|h| h.name.as_str()))
        .any(|other| other.to_lowercase() == lower);
    let problem = if name.is_empty() || name.chars().count() > 40 {
        "Give it a name of up to 40 characters."
    } else if command.is_empty() || command.chars().count() > 500 {
        "Give it a command of up to 500 characters."
    } else if hidden(name) || hidden(command) {
        "The name and the command can't hold line breaks or hidden characters."
    } else if taken {
        "That name is already taken."
    } else if !command.contains("{model}") {
        // Without it the program would pick its own model, while the tab names the local one.
        "Put {model} in the command, where the model's name goes."
    } else {
        return Ok(CustomHarness {
            name: name.to_string(),
            command: command.to_string(),
        });
    };
    Err(problem.to_string())
}

/// The user's own command on `model`, run by the system's shell. `model` must have
/// passed the model name check, so it can't add to the command.
pub fn custom_command(command: &str, model: &str) -> CommandBuilder {
    let line = command.replace("{model}", model);
    let mut cmd = if cfg!(windows) {
        // In a variable: portable-pty would escape the command's quotes in a way
        // cmd.exe doesn't read.
        let mut cmd = CommandBuilder::new("cmd.exe");
        cmd.args(["/D", "/C", "call", "%AIDP_COMMAND%"]);
        cmd.env("AIDP_COMMAND", &line);
        // No programs from the open folder (decision 0043).
        cmd.env("NoDefaultCurrentDirectoryInExePath", "1");
        cmd
    } else {
        let mut cmd = CommandBuilder::new("sh");
        cmd.args(["-c", &line]);
        cmd.env("TERM", "xterm-256color");
        cmd
    };
    let openai = format!("{OLLAMA_URL}/v1");
    // The keys are placeholders, so a real one in the user's environment isn't used.
    for (name, value) in [
        ("OPENAI_BASE_URL", openai.as_str()),
        ("OPENAI_API_BASE", &openai),
        ("ANTHROPIC_BASE_URL", OLLAMA_URL),
        ("OLLAMA_HOST", OLLAMA_URL.trim_start_matches("http://")),
        ("OLLAMA_API_BASE", OLLAMA_URL),
        ("OPENAI_API_KEY", "ollama"),
        ("ANTHROPIC_AUTH_TOKEN", "ollama"),
        ("ANTHROPIC_API_KEY", ""),
    ] {
        cmd.env(name, value);
    }
    cmd
}

/// The name of `model`'s copy with a big context. It is one tag, so Ollama's tag
/// rules apply: no `/` or `:`, 80 characters at most, no leading `-` or `.`.
pub fn copy_name(model: &str) -> String {
    let tag = model
        .strip_suffix(":latest")
        .unwrap_or(model)
        .replace(['/', ':'], "-");
    // The end of a long name is the part that tells models apart.
    let skip = tag.chars().count().saturating_sub(80);
    let tag: String = tag.chars().skip(skip).collect();
    format!("aidp-harness:{}", tag.trim_start_matches(['-', '.']))
}

/// A harness's first request is about 14,000 tokens, and the conversation grows from there.
const MIN_CONTEXT: u32 = 32_768;
/// What a copy gets unless the user set enough: room to finish a task.
const CONTEXT: u32 = 65_536;

/// The context a copy is made with, from the model's saved setting and its
/// maximum. None when the model can't hold enough for a harness.
pub fn context(set: Option<u32>, max: Option<u32>) -> Option<u32> {
    let wanted = set.filter(|n| *n >= MIN_CONTEXT).unwrap_or(CONTEXT);
    Some(max.map_or(wanted, |m| wanted.min(m))).filter(|n| *n >= MIN_CONTEXT)
}

/// Ollama cloud models already run at their full context.
pub fn is_cloud(model: &str) -> bool {
    model.ends_with(":cloud") || model.ends_with("-cloud")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn copy_name_table() {
        for (model, copy) in [
            ("qwen3.5:2b", "aidp-harness:qwen3.5-2b"),
            ("glm-4.7-flash:latest", "aidp-harness:glm-4.7-flash"),
            ("glm-4.7-flash", "aidp-harness:glm-4.7-flash"),
            ("hf.co/user/Model:Q4", "aidp-harness:hf.co-user-Model-Q4"),
        ] {
            assert_eq!(copy_name(model), copy, "{model}");
        }
    }

    #[test]
    fn a_long_name_fits_ollamas_tag_limit() {
        let long = format!("{}end:7b", "a".repeat(194));
        let tag = copy_name(&long)
            .strip_prefix("aidp-harness:")
            .unwrap()
            .to_string();
        assert_eq!(tag.len(), 80);
        assert!(tag.ends_with("end-7b"), "{tag}");
        // The cut can land on a separator or a dot, which can't start a tag.
        let cut = format!("x/.{}", "b".repeat(78));
        assert_eq!(copy_name(&cut), format!("aidp-harness:{}", "b".repeat(78)));
    }

    #[test]
    fn context_table() {
        for (set, max, expected) in [
            (None, None, Some(65_536)),
            (None, Some(262_144), Some(65_536)),
            (Some(8_192), Some(262_144), Some(65_536)),
            (Some(32_768), Some(262_144), Some(32_768)),
            (Some(131_072), Some(262_144), Some(131_072)),
            (Some(131_072), Some(40_000), Some(40_000)),
            (None, Some(32_768), Some(32_768)),
            (None, Some(32_767), None),
            (None, Some(8_192), None),
        ] {
            assert_eq!(context(set, max), expected, "{set:?} {max:?}");
        }
    }

    #[test]
    fn check_custom_table() {
        let saved = [CustomHarness {
            name: "Aider".to_string(),
            command: "aider {model}".to_string(),
        }];
        let check = |name: &str, command: &str| check_custom(name, command, &saved);
        assert_eq!(
            check("  Goose  ", "  goose --model {model}  "),
            Ok(CustomHarness {
                name: "Goose".to_string(),
                command: "goose --model {model}".to_string(),
            })
        );
        let forty = "n".repeat(40);
        let longest = format!("{{model}}{}", "c".repeat(493));
        assert!(check(&forty, &longest).is_ok());

        let name_length = "Give it a name of up to 40 characters.";
        let command_length = "Give it a command of up to 500 characters.";
        let taken = "That name is already taken.";
        let hidden = "The name and the command can't hold line breaks or hidden characters.";
        let no_model = "Put {model} in the command, where the model's name goes.";
        for (name, command, why) in [
            ("  ", "x {model}", name_length),
            (&"n".repeat(41), "x {model}", name_length),
            ("aIdEr", "x {model}", taken),
            ("claude code", "x {model}", taken),
            ("CODEX", "x {model}", taken),
            ("OpenCode", "x {model}", taken),
            ("a\u{202e}b", "x {model}", hidden),
            ("a\tb", "x {model}", hidden),
            ("ok", "   ", command_length),
            ("ok", &format!("{longest}c"), command_length),
            ("ok", "x {model}\ny", hidden),
            ("ok", "x\u{200b} {model}", hidden),
            ("ok", "aider --model qwen", no_model),
        ] {
            assert_eq!(check(name, command), Err(why.to_string()), "{name:?} {command:?}");
        }
    }

    #[test]
    fn is_cloud_table() {
        assert!(is_cloud("glm-4.6:cloud"));
        assert!(is_cloud("gpt-oss:120b-cloud"));
        assert!(!is_cloud("qwen3.5:2b"));
        assert!(!is_cloud("cloud:7b"));
    }
}
