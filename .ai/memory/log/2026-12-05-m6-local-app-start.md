# 2026-12-05 · M6 · Ollama embedding filter, rc.11 and rc.12, local app start
Agent: Claude Code (Opus 5.5)
Task: Published rc.11; "filter ollama embedding models too"; rc.12; "Yes, build both" (Start for LM Studio, Open Jan)
Changed:
- Ollama: `ModelDetails.embedding_only` (`/api/show` lists "embedding" but not "completion"); `sync_local_models` skips it, so it stays off the picker but on the Ollama panel (`a01e3d4`, live test `cecea6b`)
- New `src-tauri/src/local_apps.rs`: `LocalApp { LmStudio, Jan }`, `find` (fixed paths: `~/.lmstudio/bin/lms[.exe]`; Jan `%LOCALAPPDATA%\Programs\Jan\Jan-Desktop.exe`, `/Applications/Jan.app`, `/usr/bin/Jan-Desktop`), `start` (lms: wait for exit, 60 s, last stderr line on failure; Jan: `spawn_reaped`)
- `Services::stopped_local_apps` (probes LOCAL_SERVERS by preset, added servers included); commands `stopped_local_apps`, `start_local_app`; `AppError::LocalApp`
- UI: `src/features/models/StoppedApps.tsx`, wired into `ModelsScreen` `detect()`; mocks in `ModelsScreen.test.tsx` and `App.test.tsx`
Decisions: 0035 (run `lms server start`; open Jan, never edit Jan's settings file, which holds its API key)
Problems: `cargo test` once hit "Access is denied" on `target/debug/aidp.exe` with nothing running; a rerun passed (known-issues). sed ate a backslash path in that note; fixed with Python.
Findings: Ollama 0.40.19 reports all-minilm as ["embedding"], every chat model has "completion". `lms server start` returns in 0.5 s, message on stderr. Bionic runs LM Studio's daemon, so `lms daemon down` refuses while Bionic is open. Jan keeps `enableOnStartup` in `%APPDATA%\Jan\data\settings.json` (off here); its `jan` CLI isn't installed and serves on 6767, not 1337.
Tests: gate green (404 Rust + 6 ignored, 435 Vitest). Live: Bionic server stopped, `live_start_lm_studio_server` started it (3.5 s). Open Jan not pressed live.
Releases: rc.11 (`8e737ba`, release run 47512928449) and rc.12 (`a556c14`, release run 47516672041), both verified (key EE9A69E11D7D346C) and published; `latest.json` serves 0.1.0-rc.12.
Next: the human tries Start and Open Jan in the app; not pushed.
