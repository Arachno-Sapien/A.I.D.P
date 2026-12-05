# Start LM Studio and open Jan from the Models screen: Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** When LM Studio (or LM Studio Bionic) or Jan is installed but its local server isn't answering, the Models screen shows a Stopped card like Ollama's: **Start** runs `lms server start`; Jan gets **Open Jan** plus how to start its server, because Jan has no outside command for that.

**Architecture:** A new `src-tauri/src/local_apps.rs` finds each app's program on disk and starts it. `Services::stopped_local_apps` probes the app's default addresses with the existing `probe_local_server`. Two thin commands in `commands/connections.rs`. A `StoppedApps` component on the Models screen, refreshed with the existing `detect()`.

**Tech Stack:** Rust (tokio::process, wiremock tests), React + Vitest.

**Spec:** the human's "Yes, build both" (2026-12-05) to the design given in chat: LM Studio/Bionic get a real Start through `~/.lmstudio/bin/lms server start`; Jan gets Open Jan, and A.I.D.P never edits Jan's settings file.

## Global Constraints

- No new dependency, plugin or capability permission. Processes start from Rust only (AGENTS.md section 4).
- Nothing from the UI reaches the command line: the UI sends only the `LocalApp` enum; program paths are fixed per OS, arguments fixed (`server start`).
- No `unwrap()`/`expect()` outside tests. Windows child processes use `CREATE_NO_WINDOW` (0x08000000) as `ollama/process.rs` does.
- Docs in the same commit: decision 0035, `docs/security.md`, `docs/user-guide.md`, `docs/design.md`, AGENTS.md section 5 tree, CHANGELOG `[Unreleased]`.

## Review Focus

1. `lms server start` exits non-zero (port in use, daemon error): its last output line shows under the card; the card stays. (Task 1 maps it; Task 3 shows the error.)
2. `lms` hangs: stopped after 60 s with "didn't finish in 60 s". (Task 1 timeout via `kill_on_drop`.)
3. A connection for LM Studio is already added but its server is off: the card is still offered, because `stopped_local_apps` does not skip added servers. (Task 2 test.)
4. A server that answers 401 (key set in Jan) is running, not stopped. (Task 2 test.)
5. Start pressed twice: the button is disabled while starting. (Task 3 test.)

---

### Task 1: Find the apps and start them (Rust)

**Files:**
- Create: `src-tauri/src/local_apps.rs` (unit tests inside)
- Modify: `src-tauri/src/lib.rs` (`pub mod local_apps;`), `src-tauri/src/ollama/process.rs` (`spawn_reaped` → `pub(crate)`)

**Interfaces:**
- Produces: `#[derive(Serialize, Deserialize, Type, Clone, Copy, Debug, PartialEq)] #[serde(rename_all = "camelCase")] pub enum LocalApp { LmStudio, Jan }` with `pub const ALL: [LocalApp; 2]`, `pub fn label(self) -> &'static str` ("LM Studio", "Jan"), `pub fn presets(self) -> &'static [&'static str]` (`["lmstudio", "bionic"]`, `["jan"]`, matching `LOCAL_SERVERS`).
- Produces: `pub fn find(app: LocalApp) -> Option<PathBuf>` (from env), `fn find_in(app, home: &Path, local_appdata: Option<&Path>) -> Option<PathBuf>` (testable).
  Paths: LM Studio `home/.lmstudio/bin/lms` (`lms.exe` on Windows). Jan: Windows `local_appdata/Programs/Jan/Jan-Desktop.exe`; macOS `/Applications/Jan.app`; Linux `/usr/bin/Jan-Desktop`. Home is `USERPROFILE` on Windows, `HOME` elsewhere.
- Produces: `pub async fn start(app: LocalApp, program: &Path) -> Result<(), String>`. LM Studio: run `program server start`, stdin null, output captured, 60 s timeout, non-zero exit → last non-empty line of stderr, else stdout, else "lms exited with code N". Jan: `spawn_reaped` (macOS: `open <Jan.app>`), no wait.

- [ ] Tests first: `lms_is_found_under_home` (temp home with `.lmstudio/bin/lms[.exe]` → `Some(path)`), `nothing_is_found_in_an_empty_home` (both apps → None, Windows passes an empty local_appdata), `#[cfg(windows)] jan_is_found_under_local_app_data`.
- [ ] Run `cargo test --manifest-path src-tauri/Cargo.toml --lib local_apps`: fails (module missing). Implement. Rerun: passes.

### Task 2: Which installed apps are stopped (Rust service + commands)

**Files:**
- Modify: `src-tauri/src/connections.rs` (method + `AppError::LocalApp { message: String }`), `src-tauri/src/commands/connections.rs`, `src-tauri/src/lib.rs` (register), `src/lib/bindings.ts` (regenerated), `src/features/chat/appErrorText.ts` (`case "localApp": return e.message;`)
- Test: `src-tauri/tests/connections.rs`

**Interfaces:**
- Consumes: `LocalApp`, `local_apps::{find, start}` (Task 1); `LocalCandidate`, `LOCAL_SERVERS`, `probe_local_server` (existing).
- Produces: `pub async fn stopped_local_apps(&self, installed: &[LocalApp], candidates: &[LocalCandidate<'_>]) -> Vec<LocalApp>`: an app is stopped when no candidate whose preset is in `app.presets()` answers. Added connections are not skipped.
- Produces commands: `stopped_local_apps() -> Result<Vec<LocalApp>, AppError>` (installed = `LocalApp::ALL` filtered by `find`), `start_local_app(app: LocalApp) -> Result<(), AppError>` (not installed → `LocalApp { message: "<label> isn't installed." }`; start error → `LocalApp { message }`). TS: `commands.stoppedLocalApps()`, `commands.startLocalApp(app)`, `type LocalApp = "lmStudio" | "jan"`.

- [ ] Test first: `stopped_lists_installed_apps_whose_server_is_down`: candidates `lmstudio` → wiremock answering 401 (running, key set), `jan` → a closed port; installed `[LmStudio, Jan]` → `[Jan]`. Same test: after adding a connection for the jan address, still `[Jan]`.
- [ ] Run it: fails. Implement. Run `cargo test` (regenerates bindings): passes.

### Task 3: Stopped cards on the Models screen

**Files:**
- Create: `src/features/models/StoppedApps.tsx`, `src/features/models/StoppedApps.test.tsx`
- Modify: `src/features/models/ModelsScreen.tsx` (`stopped` state filled in `detect()`, `<StoppedApps apps={stopped} onChanged={() => void detect()} />` between "Running on this computer" and `<LocalPanel />`), `ModelsScreen.test.tsx` and `src/App.test.tsx` (mock `stoppedLocalApps` → `{status:"ok", data: []}` by default)

**Interfaces:**
- Consumes: `commands.stoppedLocalApps`, `commands.startLocalApp`, `LocalApp` (Task 2).
- Produces: `export function StoppedApps({ apps, onChanged }: { apps: LocalApp[]; onChanged: () => void })`.

Copy (exact): card title "LM Studio" / "Jan", badge "Stopped", text "{label} is installed but its local server isn't running.". LM Studio button "Start" ("Starting…" while busy, disabled). Jan button "Open Jan"; after it: "In Jan, open Settings → Local API Server and click Start Server. Turn on Enable on startup there to have it start with Jan." and a "Check again" button calling `onChanged`. Errors: `appErrorText(error)` in `role="alert"`.

- [ ] Tests first (`StoppedApps.test.tsx`): Start calls `startLocalApp("lmStudio")` then `onChanged`, button disabled while pending; a start error shows its message and `onChanged` is not called; Open Jan calls `startLocalApp("jan")`, shows the Jan hint, Check again calls `onChanged`; `apps=[]` renders nothing. `ModelsScreen.test.tsx`: `stoppedLocalApps` → `["lmStudio"]` shows the LM Studio Stopped card.
- [ ] Run `npx vitest run src/features/models`: fails. Implement. Rerun: passes.

### Task 4: Docs, gate, live check, commit

- [ ] `docs/decisions/0035-start-local-apps.md` (options: instructions only / run `lms`, open Jan / edit Jan's settings; choice and why), `docs/security.md`, `docs/user-guide.md` (LM Studio/Jan section + troubleshooting row), `docs/design.md`, AGENTS.md section 5 (`local_apps.rs`), CHANGELOG `[Unreleased]` → Added.
- [ ] Gate (section 8), every exit code 0.
- [ ] Live: `lms server stop`, then the ignored test `live_start_lm_studio_server` (stopped → start → not stopped).
- [ ] Commit "M6: start LM Studio's server and open Jan from the Models screen", progress note and session log.
