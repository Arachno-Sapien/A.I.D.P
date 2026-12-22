# 2026-12-22 · M6 · the user's own coding agent in Open in…
Agent: Claude Code (Opus 5.6 planned, reviewed and fixed; a Sonnet subagent built it)
Task: the human's "users can bring their own harnesses right?", then "Add it next"
Changed: `harness.rs` (`Harness::Custom`, `check_custom`, `custom_command`), `connections.rs`, `commands/terminal.rs` (list, add, remove), `CodingAgents.tsx` in Settings, `harnessLabel`, `tools/pty.rs` (`ending_children`), `tools/command.rs` (`end_tree`, shared with `servers.rs`), tests, docs. Branch `m6-own-harness`.
Decisions: 0044. Rule 8 now says "under its own rules": not every agent asks.
Problems: found in the live run, closing an agent's tab while it started left a hung `node.exe` (Windows). Reproduced in a test (failed 5 of 5), fixed, passed 10 of 10. It could happen in rc.17 with the built-in agents too.
Tests: gate green on Windows (rust 466, vitest 498).
Seen in the dev app (throwaway profile, a small script as the agent): refusals in Settings, the menu, a reply from `qwen3.5:2b` through the variables, typing, close, close while starting, quit, Restart after removing the entry.
Not checked: a real third-party agent (Aider, Goose), macOS and Linux (not pushed).
Next: the human says when to release it (rc.18).
