# 2027-01-02 · M6 · final review and fixes
Agent: Claude Code (Opus 5.6 reviewed and checked, Sonnet fixed and wrote the docs)
Task: the human's "Do all": review all of M6 together, find the rare quit problem, fix what turns up, release 0.1.0
Review: four Opus 5.6 reviewers read all of M6's code (about 21,500 lines); Opus 5.6 checked every finding in the code; two Sonnet agents fixed them with tests; Opus 5.6 reviewed the fixes. No finding leaked a key, got around an approval or let an unsigned update in
Changed: src/ (reload block, Review at end, drafts, terminal mount, dialogs), src-tauri/ (commands, terminal, MCP, local requests, Hyper Mode list, macOS menu), docs, CHANGELOG
Quit problem: the test method (`taskkill` without `/F` closes tao's hidden window too); see known-issues.md
Checked live: "go on" after 25 steps, real build with a pretend model: the next request carries the list of finished steps. rc.22 installed as an update from rc.21 on Windows
Not checked: the macOS and Linux fixes are tested only by CI, not by hand
Left on purpose: known-issues.md, 2027-01-02
Checked live too, on the release build: F5 keeps unsaved text, the terminal keeps its session while hidden, a chat draft stays, Add a model at 200% and by keyboard, Choose models without a key and a chat through a broken proxy
Gate: green on Windows: 553 Rust, 623 Vitest, clippy and typecheck clean
Next: release 0.1.0
