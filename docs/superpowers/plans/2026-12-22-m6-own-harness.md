# The user's own coding agent: plan

Decision: `docs/decisions/0044-your-own-coding-agent.md` (read it first). Branch `m6-own-harness`. Planned and reviewed by Opus 5.6; built by Sonnet. Builder's rules are those of `2026-12-22-m6-harness-launch.md`.

## Rust (`harness.rs`, `connections.rs`, `commands/terminal.rs`, `lib.rs`)

- `Harness` gets `Custom(String)`, the saved name (TypeScript: `"claudeCode" | "codex" | "openCode" | { custom: string }`). `Copy` goes; `ALL`, `installed_in` and `command` stay about the three built-in ones.
- `CustomHarness { name, command }`, saved as a JSON list under the setting `custom_harnesses` (`Services::setting` / `set_setting`, as recent folders are).
- `check_custom(name, command, saved) -> Result<CustomHarness, String>`: both trimmed. Name: 1 to 40 characters, none hidden (`tools::run::is_hidden`), not the label of a built-in one or a saved name, ignoring case. Command: 1 to 500 characters, no control or hidden character, contains `{model}`. One plain sentence per refusal.
- `Services::{custom_harnesses, add_custom_harness, remove_custom_harness}`; commands `list_custom_harnesses`, `add_custom_harness(name, command)`, `remove_custom_harness(name)`.
- `installed_harnesses` returns the built-in ones found, then the saved ones. It needs `Services`, so it returns a `Result`.
- `custom_command(command, model) -> CommandBuilder`: every `{model}` replaced; Windows `cmd.exe /D /C call %AIDP_COMMAND%` with the command in `AIDP_COMMAND` and `NoDefaultCurrentDirectoryInExePath=1`; elsewhere `sh -c <command>` with `TERM`. The variables listed in the decision, built from `OLLAMA_URL` (`/v1` for the OpenAI ones; keys and token `ollama`, `ANTHROPIC_API_KEY` empty).
- `harness_open` with `Custom(name)`: the same steps (folder, Ollama running, `prepare_harness_model`), then the saved command. Not saved anymore → `InvalidInput` "<name> isn't in Settings anymore."

Tests: a table for `check_custom`; the services round trip (add, duplicate refused, list order, remove, unknown name removed without error); `custom_command`'s argv and variables, with a real key in the environment overridden; one that really runs it through `Terminal::start` in a temp folder, with a quoted argument, `&&` and an environment variable, and sees the model's name in the output; on Windows, a planted `.cmd` is not run by its bare name.

## UI (`workspace/store.ts`, `TerminalPanel.tsx`, `WorkspaceScreen.tsx`, `LocalPanel.tsx`, `settings/CodingAgents.tsx`, `SettingsScreen.tsx`)

- `harnessLabel(harness)` replaces direct uses of `HARNESS_LABEL`.
- Settings section **Coding agents** right after Outside tools, in its style: what it is, the list (name, command, Remove), a form (Name, Command, Add) with the placeholder `aider --model ollama_chat/{model}`, errors through `appErrorText`. It says that the command runs with the user's access, that `{model}` stands for the model's name, that A.I.D.P points the usual variables at Ollama, and not to put keys in it because it is saved as plain text.
- `LocalPanel` follows the new result shape. With only a saved agent and no built-in one installed, **Open in…** still shows.

Tests: the section (add, refusal shown, remove, empty state), the menu with a saved agent, its tab label, `bindings.test.ts`. Every mock that renders these screens gets the new commands.

## Reviewer

Docs, log, the full gate, and a live run with a harmless program of our own that calls Ollama through the variables.

## Not in this change

Editing an entry in place (remove and add), icons, per-agent context sizes, agents on cloud connections.
