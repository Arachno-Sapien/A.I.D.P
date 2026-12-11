# 2026-12-11 · M6 · Hyper Mode: ask for MCP tools and allowed commands
Agent: Claude Code (Opus 5.5)
Task: the human's "Yes, build it": the model can add an MCP tool or a run-without-asking command when asked, one click each (decision 0037)
Changed: `tools/agent.rs`, `tools/mod.rs`, `tools/run.rs`, `tools/risky.rs`, `mcp/mod.rs` (`check_new_mcp_server`), `commands/chat.rs`, `ToolStepView.tsx`, docs. Branch `m6-hyper-mode`, not pushed or merged.
Decisions: 0037. Outside tool rule 1 amended in AGENTS.md, design.md and security.md.
Problems:
- Hyper Mode seemed to turn itself off in the live test: the human was using the same test window (model picker). Say so before driving a visible window.
- A command could edit `aidp.db` unasked; commands naming it or the data folder now ask. By name only.
Tests: gate green. New: 5 agent tests, 1 card test, 3 risky-command cases.
Live (dev app, `com.aidp.hypertest`, qwen3-vl:4b): the Add card waited with nothing saved; Add started the fake server and the model called its tool in the same task (asked, as it should); `allow_command` saved `npm test` for a folder; both listed in Settings. Deny is covered by tests, not live.
Not checked: a real MCP package from npm, a cloud model.
Next: the human tries it and decides on merging `m6-hyper-mode` into main.
