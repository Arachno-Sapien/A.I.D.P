# 2026-12-22 · M6 · cloud models in coding agents
Agent: Claude Code (Opus 5.6 researched, planned and reviewed; Sonnet built it and wrote the docs)
Task: the human's "How would the cloud models that are added to A.I.D.P also be used via these harnesses?", then plan, build, review, docs, release
Changed: new `src-tauri/src/relay/`, `tests/relay.rs`, `harness.rs` (`cloud`, `cloud_command`), `commands/terminal.rs`, `tools/pty.rs`, `connections.rs`, `OpenIn.tsx`, Models screen, `TerminalPanel.tsx` (usage line, pause), Settings text, docs and website. Branch `m6-cloud-harnesses`.
Decisions: 0045 (relay on 127.0.0.1; pass through where the provider speaks the agent's format, else translate to Chat Completions). Outside tool rule 6 widened for the relay's port.
Tests: gate green on Windows (rust 507, vitest 506).
Tried: Claude Code 2.1.355 and Codex 0.179.0 through the translation with a local model.
Problems: Codex 0.122 and later speak only the Responses API. Ollama's small models sometimes print stray tool markup themselves (checked against raw replies: the relay passes it on unchanged). One early test sent a made-up key to api.deepseek.com, now fixed.
Not checked: real paid providers, OpenCode, Aider, macOS and Linux (CI runs on push). The UI was checked only against a pretend backend, because auto mode didn't allow adding connections to a test profile.
Released as rc.19 (CI 51115240713, Release 51118032201). Next: the human tries a real provider.
