# 2026-12-22 · M6 · open a local model in Claude Code, Codex or OpenCode
Agent: Claude Code (Opus 5.6 planned and reviewed, a Sonnet subagent built it, at the human's word)
Task: the human saw a reel of Claude Code running on an Ollama model and wanted that from A.I.D.P
Changed: `harness.rs` (new), `ollama/mod.rs` (`create_copy`, `tags` hides copies), `connections.rs` (`prepare_harness_model`, delete, unload and loaded state cover the copy), `tools/pty.rs` (terminals by id), `commands/terminal.rs` (`installed_harnesses`, `harness_open`), `TerminalPanel.tsx` (`PtyView`, harness tabs), `WorkspaceScreen.tsx`, `store.ts`, `LocalPanel.tsx` (**Open in…**, refresh on opening), tests, docs. Branch `m6-harness-launch`.
Decisions: 0042. New workspace rule 8 (a harness is the user's own program).
Problems: `ollama launch claude` alone fails under 24 GB of VRAM (4,096-token context), so it runs on a copy with 65,536. The permission line printed in the terminal was wiped by the harness, so it is a fixed line now. The Models screen never refreshed on opening, as design.md says it does.
Security review of the commit found that a `node.cmd` in the open folder ran when Codex started (Windows); reproduced, fixed with `NoDefaultCurrentDirectoryInExePath`, tested.
Tests: gate green on Windows (rust 459, vitest 490).
Seen in the dev app (throwaway profile): waiting for a folder, start, typing, hide and show, two harnesses at once, Codex's "too old" error, Free memory on the copy; no process left after closing the tab or quitting.
Seen outside the app: Claude Code on the copy of `qwen3.5:2b` read a file and answered; `qwen3.5:4b` ran but read the wrong file.
Not checked: a whole conversation inside the tab (stopped at Claude Code's first-run setup), Codex 0.134+ and OpenCode on a model, a model above 4B, macOS and Linux (CI not run, not pushed).
Next: the human tries it on their own folder; then merge and release when they say so. Cloud models in harnesses would need the gateway (decision 0042, option 2).
