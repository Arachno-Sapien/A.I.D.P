# 2026-12-27 · M6 · all three systems checked, CI lint fixed
Agent: Claude Code (Opus 5.6)
Task: record the human's report that the app works on every system; fix CI for 06cf91a
Changed: README, user guide, phases/M6.md and progress.md no longer say macOS or Linux is untested; src-tauri/src/ollama/mod.rs (test module moved to the end, nothing else)
Checked by the human: 0.1.0-rc.20 on Windows, macOS and Linux, "it works"; the app worked on a Lenovo ThinkPad with 8 GB of RAM and a real project open (that box is ticked); on a friend's MacBook it found the installed Ollama and showed models that machine can run. Not said: whether command-line tools were found on the Mac
Problems: CI run 52085757230 failed at clippy, before the Rust tests: Rust 1.101.0 there, 1.99.1 here (known-issues.md)
Tests: gate green here (535 Rust, 573 Vitest); CI run 52086894867 green on Windows, macOS and Linux for `9c93743`
Also: user guide (search, cost), security.md (prompt cache), website (simfoni) no longer says macOS and Linux are untried
Next: the live Browser checks run (progress.md, Next 3)
