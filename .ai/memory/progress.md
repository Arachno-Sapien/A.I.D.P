# Progress

Updated: 2027-01-02 by Claude Code (Opus 5.6 reviewed, Sonnet fixed and wrote the docs)

## Current milestone: M6 v0.1 release

Plan approved by the human on 2026-10-31 with the defaults for D1 to D6: phase doc `docs/phases/M6.md`, plan `docs/superpowers/plans/2026-10-30-m6-release.md`. Stop for review after Task 4. Before Task 5 the human creates the update signing key and hands over only the public key (D4). On 2026-11-10, the human amended D1 of `docs/superpowers/plans/2026-11-10-m7-mcp-and-browser-checks.md` to **"Now, inside M6"** (tasks 0–7 with `M6:` commits, no `M7.md` phase doc).

- [x] Idle RAM (no folder open) under 150 MB; workspace RAM within the budget set in M3 and M4 (installed rc.2, 2026-10-31: idle 128–129 MB; workspace 151–169 MB, 183 MB at rest with the terminal after a local reply; the 557 MB peak while streaming accepted for 0.1.0 by the human)
- [ ] Installers for Windows, macOS and Linux built by CI and published as a GitHub release
- [x] Auto-update tested from one version to the next (rc.1 → rc.2 on Windows, 2026-10-31: the human's report plus the installed version)
- [x] Tested on an 8 GB RAM machine with a real project open (rc.20 on a Lenovo ThinkPad, the human, 2026-12-27)
- [x] Outside tools (MCP): add/turn off/remove/test MCP servers in Settings, Workspace agent tools with approval, Browser checks preset, refusal tests, RAM with a server running recorded (live check on rc.21, 2026-12-27, `docs/phases/M6.md`)

Carry-overs: `docs/phases/M4.md` and `docs/phases/M5.md`, "What's left → To M6" (release RAM with the terminal and a local model, a job object for orphan processes, full-width lookalikes in commands, the cut-off Agent label). The human answered the OS question: v0.1 ships on Windows, macOS and Linux (decision 0016).

## Repo and dev machine (checked 2026-10-30)

| | |
| --- | --- |
| Repo | https://github.com/Arachno-Sapien/A.I.D.P (public), branch `main`. CI runs the gate on Windows, macOS and Linux since `52185e8` (run 41112982172 green) |
| Node / npm | v22.22.2 / 12.0.1 |
| git / gh | 2.51.2 / 2.98.0 (gh logged in as Arachno-Sapien) |
| Rust | rustc 1.99.1, cargo 1.99.1, stable-msvc |
| VS Build Tools | 2022 and 2026, C++ workload |
| Ollama | installed, server not running |
| Provider for live checks | OpenRouter free model; in-app connection stored in Windows Credential Manager and SQLite `aidp.db` |
| Test folders | `%USERPROFILE%\aidp-big` (10,000 files in `flat`, 100 folders of 100, `.env`, `notes.txt`, `crlf-bom.txt`; no git), made for the M3 live check |
| Memory | release build: 127 MB idle, 155 MB in the workspace (Task Manager memory); budget 200 MB. How: `docs/dev/measure-ram.md`. M4 and M5 release not measured (dev build 265 MB with the terminal open; carried to M6) |

## Done

- M0 Setup, closed 2026-10-29: app shell, typed IPC, gate, CI, docs, license, README, and the re-plan around the coding workspace. Details in `docs/phases/M0.md`; decisions 0001 to 0005 in `docs/decisions/`.
- M1 Chat with one cloud model, closed 2026-10-29: gateway types and SSE parser, the OpenAI-compatible adapter (9 fake-server tests), the M1 config loader, chat commands with Stop, the navigation guard, the Zustand store, Markdown with a Copy button, and the chat screen. Live-checked with a real OpenRouter model in the dev app and the release build; pushed, CI green. Details in `docs/phases/M1.md`; decision 0006 (`native-tls`) in `docs/decisions/`.
- M2 Keys and providers, closed 2026-10-30: OS keychain integration via `keyring` v4 and `SecretStore` trait, local SQLite persistence (`aidp.db`), Anthropic adapter with usage tracking, connection management service, first-run flow, Models screen, model picker grouped by provider, GFM tables with `remark-gfm`, and security documentation. Live-checked with dev app; decision 0007 in `docs/decisions/`. Details in `docs/phases/M2.md`.
- M3 Coding workspace, closed 2026-10-30: workspace path checks and secret filter in Rust, `.gitignore`-aware lazy tree, CodeMirror 6 tabs with line endings and BOM preserved, AI panel with file and selection context on its own chat surface, Apply → diff → Accept, no-git warning, unsaved-change prompts including quit, recent folders. Live-checked in dev and release; RAM measured and budget set. Decisions 0008 (folder picker) and 0009 (release CSP allows inline styles). Details in `docs/phases/M3.md`.
- M4 Agent tools and terminal, closed 2026-10-30 at the human's request: tool calling in both adapters with thinking blocks kept, six tools inside the folder, approvals decided in Rust, the command runner with timeout and Stop, the Agent switch and step cards, the terminal panel. Two reviews and three automated security reviews fixed; rule 6 widened twice (decisions 0010 and 0012); hidden characters in commands refused. Live check partly observed, the rest confirmed by the human; release RAM carried to M6. Decision 0011 (shells). Details in `docs/phases/M4.md`.
- M5 Ollama, history and settings, closed 2026-10-30 at the human's request: Ollama as a built-in connection with start, download, delete and Free memory; the Ollama adapter with tools; chat history with a sidebar and one conversation per folder; Settings (default model, theme, keep loaded); light and system themes. Two reviews fixed (lost replies when switching chats, Ollama error handling). Live check partly observed, the rest confirmed by the human; release RAM carried to M6. Decisions 0013 to 0015. Details in `docs/phases/M5.md`.

## In progress

The final review of M6 is done and what it turned up is fixed (`log/2027-01-02-m6-final-review.md`), under `[Unreleased]`. Next: release `0.1.0`. Latest release: `0.1.0-rc.22` (2026-12-27, `log/2026-12-27-m6-rc22-release.md`). How each release was built and checked is in `log/archive/M6/2026-12-27-progress-history.md`; open it only when you need that history.

Checked on Windows, macOS and Linux: on 2026-12-27 the human reported that `0.1.0-rc.20` was tested on Macs too and works, and that the app has now been checked on every system. The same day: it worked on a Lenovo ThinkPad with 8 GB of RAM with a real project open, and on a friend's MacBook it found the installed Ollama and showed models that machine can run.

Prompt and harness audit 2026-12-27 (Claude Code, Opus 5.6), on `m6-instructions`, gate green, committed and pushed on the human's "commit & push these changes", released in rc.21: agent runs on the newest Claude models no longer send back thinking after a change, Claude agent runs use the prompt cache, a reply cut off by its length limit says so with every provider, a message after the step limit carries the run on, and tool descriptions match the code. Report: `docs/superpowers/plans/2026-12-27-m6-prompt-and-harness-audit.md`. Next step: try an agent run on Opus 5.6 that starts an outside tool (needs an Anthropic key).

## Waiting on the human

- An agent task on Opus 5.6 that starts an outside tool, with their Anthropic key.
- Zoom and font size on a Mac and on Linux.
- Cmd+Q with an unsaved file on a Mac.
- Not reported on by itself in rc.20: Export, project instructions (`AGENTS.md`), and **Open in…** with an agent of their own and with a cloud model on their own key.
- Never reported back: whether the taskbar shows the A.I.D.P icon after an update with no manual refresh (`installer-hooks.nsh`), Hyper Mode with a cloud model, a sign-in to a real online tool service, and Retry with another model.
- SignPath Foundation: applied 2026-11-12, no reply yet. Once accepted, sign in the Windows release job as decision 0032 says.
- Cloud models in coding agents (decision 0045) are unchecked with real paid providers, OpenCode and Aider.

Settled 2027-01-02: rc.22 is installed (the update from rc.21 worked on Windows), and "go on" after 25 steps was checked in a real build with a pretend model on this computer: the next request carries the list of finished steps.

After 0.1.0: find the cause of the RAM peak while a long local reply streams (`known-issues.md`, 2026-10-31).

## Next 3 tasks

1. Release `0.1.0`.
2. Get the human's checks above, then close M6 with the human (Task 8).
3. Effort live check with the human's keys (checklist in `.ai/memory/log/2026-11-21-m6-effort-levels.md`).
