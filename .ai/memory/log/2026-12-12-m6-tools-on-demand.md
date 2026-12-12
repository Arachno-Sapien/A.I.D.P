# 2026-12-12 · M6 · outside tools start on demand
Agent: Claude Code (Opus 5.5)
Task: the human's screenshot: "reply with yes" started browser, tinyfish and playwright (97 tools) before the model answered
Changed: `tools/agent.rs` (no start at run start; `use_outside_tools` starts one), `tools/mod.rs` (`outside_tools_spec`, note), `mcp/mod.rs` (`describe`), tests, docs. Branch `m6-retry-with`.
Decisions: 0041. Outside tool rule 4 wording.
Problems: none. Nine agent tests assumed servers start first; each now asks for its server.
Tests: gate green (rust 441, vitest 465). New: `outside_tools_start_only_when_the_model_asks`.
Seen in the human's screenshot: TinyFish started with 47 tools, so the protocol-version fix works.
Not checked: a small local model choosing to call `use_outside_tools` on its own.
Next: release as rc.16 when the human says so.
