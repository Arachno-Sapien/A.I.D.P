# 2026-12-11 · M6 · Any folder for always-allowed commands
Agent: Claude Code (Opus 5.5)
Task: the human's "add the Any folder option" (decision 0038)
Changed: `db/commands.rs` (`ANY_FOLDER`), `connections.rs` (`check_allow`), `commands/tools.rs`, `tools/agent.rs`, `ToolStepView.tsx`, `AnyFolderDialog.tsx` (new), `AllowedCommands.tsx`, docs. Branch `m6-any-folder`, not pushed or merged.
Decisions: 0038. Stored with folder `*`, no migration. Risky-looking commands are refused for any folder.
Problems: qwen3-vl:4b invented a command's output without calling the tool on a second message (known issue); a cleared chat fixed it.
Tests: gate green (420 Rust, 446 Vitest). New: 1 db, 1 agent, 1 Run card, 2 Settings.
Live (dev app, `com.aidp.hypertest`): allowed from the Run card in one folder, ran unasked in another, a different command still asked, moved and removed in Settings.
Next: the human decides on merging `m6-any-folder` into main.
