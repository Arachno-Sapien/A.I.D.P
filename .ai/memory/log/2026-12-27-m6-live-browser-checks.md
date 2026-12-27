# 2026-12-27 · M6 · live Browser checks with RAM, Tab in the editor
Agent: Claude Code (Opus 5.6)
Task: the human's "Do the live Browser check, run with a memory reading", then "i cant use tab button to add tab space"
Live check: all 11 rows pass on rc.21; results and memory in docs/phases/M6.md and docs/dev/measure-ram.md. The Outside tools box is ticked
Changed: src/features/workspace/cm.ts (Tab, Shift+Tab, indentation read from the file; `@codemirror/commands` is now a direct dependency, it came with `codemirror` before), tests, user guide, CHANGELOG
Problems: 2 of 39 quits left the app running (known-issues.md); not reproduced in 30 scripted quits
Tests: gate green on Windows: 535 Rust, 577 Vitest, clippy and typecheck clean; Tab also pressed for real in Chromium, not yet in the app
Next: rc.22 with zoom and font size (log/2026-12-27-m6-zoom-and-font-size.md)
