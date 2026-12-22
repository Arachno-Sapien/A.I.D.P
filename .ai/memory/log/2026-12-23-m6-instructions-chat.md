# 2026-12-23 · M6 · instructions, edit, try again, export
Agent: Claude Code (Opus 5.6 planned and reviewed, Sonnet built)
Task: project and own instructions (0046); Copy, Edit, Try again, Export (0047)
Changed: src-tauri/src/instructions.rs, commands/, history.rs, db/conversations.rs, tools/agent.rs; src/features/chat/, settings/, workspace/; docs
Decisions: docs/decisions/0046-instructions.md, 0047-edit-try-again-export.md
Problems: found in review: Try again could rerun a Hyper Mode task after a restart, because the saved reply lost its Hyper mark. Fixed before release by never offering it on an agent's reply.
Also: "Couldn't save this message." existed but was never visible; now above the message box.
Checked: tried with a pretend backend in a browser, and with the app's agent on a local 4B model (rule ignored before the yes, followed after; a hostile file changed nothing).
Tests: typecheck and clippy clean; Vitest 562 passed; cargo test 526 passed, 0 failed, 9 ignored (Windows)
Not tested: Export's real save dialog, and any of it in the installed app.
Next: release rc.20 (asked for by the human) with the Models screen fix; push the website text with it.
