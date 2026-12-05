# Decision Record 0035: Start LM Studio's server and open Jan from the Models screen

**Date:** 2026-12-05
**Status:** Accepted. The human asked for an option like Ollama's Start for LM Studio and Jan, and chose "Yes, build both" to the design below.

---

## Context

The Models screen offers LM Studio, LM Studio Bionic and Jan only when their local server is already running (decision 0034). When it isn't, the user has to switch apps to start it. Ollama's panel has a Start button that runs `ollama serve`.

On the dev machine (2026-12-05): LM Studio and Bionic both install a command-line tool at `~/.lmstudio/bin/lms` (`lms.exe` on Windows). `lms server start` started Bionic's server in 0.5 s, exit code 0, printing "Success! Server is now running on port 1235" on stderr. Jan has no outside command for its desktop server (its `jan` CLI runs a separate model server on another port). Its server starts from Settings → Local API Server, or when Jan opens if **Enable on startup** is on, a setting kept in Jan's own `settings.json` next to its API key.

## Options

1. **Instructions only.** A card that says how to start each server. Safe, but no better than today's user guide.
2. **Run `lms server start` for LM Studio; open Jan and say how to start its server (chosen).**
3. **Also turn on Jan's Enable on startup by editing its settings file.** Rejected: A.I.D.P would write another app's settings, which hold its API key, in a format that can change with any Jan release.

## Choice

- `local_apps.rs` finds each program at a fixed place: `~/.lmstudio/bin/lms[.exe]`; Jan at `%LOCALAPPDATA%\Programs\Jan\Jan-Desktop.exe`, `/Applications/Jan.app` or `/usr/bin/Jan-Desktop`.
- An installed app whose default addresses (the `LOCAL_SERVERS` presets) don't answer gets a Stopped card. Servers already added as connections are checked too, so Start stays on offer for them.
- **Start** (LM Studio) runs `lms server start` with no window, waits up to 60 s for it to exit, and shows its last stderr line if it fails. It waits for the process, not for its output to close, in case a background service it starts keeps the pipe open.
- **Open Jan** starts Jan's program and tells the user to click Start Server there (or turn on Enable on startup), with a Check again button.

## Why

The UI sends only which app (`lmStudio` or `jan`); paths and arguments are fixed in Rust, so nothing typed or received reaches a command line. This is the same kind of action as Ollama's Start: a program the user installed, started as the user, from Rust (AGENTS.md section 4). No plugin, capability or dependency is added, and A.I.D.P writes nothing to another app's files.
