# Security Architecture & Key Handling

This document explains how A.I.D.P protects API keys, controls network communications, and isolates model interactions.

---

## 1. Where API Keys Live

API keys are stored exclusively in the operating system's native secure credential store via the `keyring` crate (version 4):

- **Windows:** Windows Credential Manager (Generic Credentials, target `com.aidp.desktop/connection-{id}`)
- **macOS:** Apple Keychain Services
- **Linux:** Secret Service API (GNOME Keyring or KWallet)

**Local servers without a key (decision 0034):** an OpenAI-compatible server on this computer or the local network (plain `http` to localhost or a private address, such as LM Studio, LM Studio Bionic or Jan) may be added without a key. It then has no keychain entry, an empty key hint (a saved key never has an empty one), and its requests carry no `Authorization` header. Cloud (`https`) and Anthropic connections always need a key.

Keys **never** reside in plain text files, environment files, or application configuration files. If the operating system keychain is unavailable (for example, on a headless or unconfigured Linux desktop without a Secret Service daemon), the app returns an explicit error and refuses to save the connection. There is no plain-text fallback.

---

## 2. The Path of an API Key

```
User Input (UI Dialog)
       │
       ▼ (Tauri IPC `add_connection`)
  Rust Core (`NewConnection` with `SecretString`)
       │
       ├─► Test connection with provider (HTTPS `list_models`)
       │
       ├─► Write credentials to OS Keychain (`keyring`)
       │
       └─► Save metadata to SQLite (`aidp.db` with 4-char `key_hint` only)
```

1. **One-way ingress:** The user enters their API key in the UI password field (`type="password"`, `spellCheck={false}`, `autoComplete="off"`).
2. **Immediate redaction:** Upon reaching the Rust backend via Tauri IPC, the key is converted into a `SecretString` from the `secrecy` crate. The plain-text key cannot be serialized or derived in standard `Debug` prints (it displays as `[REDACTED]`).
3. **Verified before saving:** The key is tested against the provider's models endpoint over HTTPS. Only if the provider validates the key does the app save it.
4. **No egress:** No Tauri command or IPC call ever returns an API key to the frontend. The UI only ever receives a `ConnectionView` containing `key_hint` (the last 4 characters; `••` for a key under 12 characters, which shows none of it; empty only when there is no key).

---

## 3. What the Local Database Holds

The local SQLite database (`aidp.db`) stores configuration and metadata across two tables (`connections` and `models`):

- Connection label, provider kind (`openaiCompat` or `anthropic`), base URL, timestamps, and test status.
- `key_hint`: The last 4 characters of the key, or `••` for a short one (used solely to help the user identify which key is connected in the UI).
- Model identifiers, display names, and context window limits.

The database file contains **no secret keys**. Even if the database file is extracted or inspected, the API keys cannot be recovered from it.

---

## 4. Logging & Diagnostics

- API keys and authorization headers are never logged.
- The `reqwest` HTTP client explicitly marks the authorization header (`Authorization: Bearer ...` or `x-api-key: ...`) as sensitive (`set_sensitive(true)`), preventing it from leaking into HTTP debug traces.
- Error messages returned from providers are sanitized and mapped into normalized error categories (`InvalidKey`, `RateLimited`, `ModelNotFound`, `ContextTooLong`, `Offline`, `Provider`, `Cancelled`).
- **Prompt cache (Anthropic only):** requests of an agent run ask Anthropic to keep the run's content for reuse (`cache_control`; 5 minutes, renewed each time it is used), so the repeated part costs less. The app sends nothing it wouldn't send anyway, and plain chat messages don't ask for it.

---

## 5. Network & Transport Rules

- **HTTPS required for cloud endpoints:** All cloud providers must use `https://`.
- **Local HTTP exception:** Plain `http://` is allowed only for `localhost`, loopback addresses (`127.0.0.1`, `::1`), and private LAN IP ranges (e.g., `192.168.x.x`, `10.x.x.x`, `172.16-31.x.x`) to support local inference engines like Ollama or LM Studio. Any public unencrypted URL is rejected upfront with `AppError::InsecureUrl` before any network request is initiated.
- **Local requests skip the proxy:** a request over plain `http` to this computer or the local network doesn't use the system's proxy, which would otherwise be handed the prompts. `https` requests use it as before.
- **Redirects stay on one origin:** the shared HTTP client follows a redirect only to the same scheme, host and port, so a key header (`Authorization`, `x-api-key`) never reaches another host or travels over plain http.
- **One retry for usage counts:** OpenAI-compatible streaming requests ask for token usage (`stream_options.include_usage`). A server that answers 400/422 naming `stream_options` gets the same request once more without it, to the same provider only.
- **Local server detection:** the Models screen checks whether LM Studio, LM Studio Bionic or Jan is running by sending one `GET /v1/models` each to `127.0.0.1:1234`, `127.0.0.1:1235` and `127.0.0.1:1337`, with no key and a 1.5-second limit. Nothing leaves the computer, and a server that answers is only offered, never added, until the user clicks Add.
- **Starting LM Studio and opening Jan (decision 0035):** when LM Studio or Jan is installed and its server doesn't answer, the Models screen offers Start. Rust runs a fixed program with fixed arguments: `~/.lmstudio/bin/lms server start` (no window, stopped after 60 s), or Jan's own program at its install path. The UI sends only which app; nothing typed or received reaches the command line, and A.I.D.P never writes to either app's settings.
- **Update check:** the only call that isn't to a provider or Ollama goes to `github.com` over HTTPS, for the release's `latest.json` and, after you click Install, the installer (see section 11).
- **One retry for effort:** when a provider refuses `reasoning_effort` (or Anthropic's `output_config`) by name, the request is sent once more without it, to the same provider only.

---

## 6. App Lockdown: CSP, Capabilities, and Navigation Guard

- **Strict Content Security Policy (CSP):** The app shell strictly defines allowable sources. Inline scripts outside the bundled frontend are forbidden. Inline styles are allowed (decision 0009) because the code editor creates its styles at runtime.
- **Minimal Tauri Capabilities:** Tauri core capabilities are locked down. File system (`fs`) and OS process execution (`shell`) plugins are turned off in the frontend. The UI cannot initiate arbitrary network requests (`fetch`/XHR) or read local files directly.
- **Navigation Guard:** Tauri's `on_navigation` hook intercepts every navigation event. Any attempt to navigate the main WebView window away from the local app origin (`http://localhost` or `tauri://localhost`) is cancelled immediately.
- **Safe Markdown Rendering:** AI responses are rendered using `react-markdown` with `skipHtml={true}`. Raw HTML tags in model replies (such as `<script>` or `<img onerror=...>`) are stripped out, preventing cross-site scripting (XSS) attacks from untrusted model outputs.

---

## 7. Workspace & File Security

Milestone 3 introduces the coding workspace, allowing the desktop application to open local project directories, navigate files, and preview AI proposals. The security architecture enforces strict boundaries:

### Path Confinement & `resolve`
Every file read, file write, and directory listing operation is governed by `workspace::paths::resolve`:
- **Relative paths only:** Absolute paths (e.g. `/etc/passwd`, `C:\Windows`), drive-prefixed paths and `..` are rejected upfront with `WorkspaceError::OutsideFolder`.
- **Colon rejection:** Colons (`:`) in any path component are strictly forbidden to prevent Windows alternate data stream exploits or drive specifiers.
- **Component-by-component construction:** Paths are broken into normalized components (`Normal`) and pushed onto the canonical root directory.
- **Canonicalization & Boundary Check:** The resolved path is canonicalized following symlinks and junctions, then verified with `resolved.starts_with(&canonical_root)`. If a symlink or junction leads outside the opened workspace folder, the request is rejected with `WorkspaceError::OutsideFolder`.
- **Tested boundary conditions:** 21 automated integration tests in `tests/workspace.rs` prove that `..`, absolute paths, Windows drive letters, directory junctions pointing outside the workspace, and symlinks escaping the folder are rejected.
- **The `.git` folder is off limits** (decision 0012): a path with a `.git` component is refused, compared as Windows names it (any case, trailing dots and spaces dropped, so `.git.` counts), and so is a path whose canonical form lands in `.git` through a link or an 8.3 short name (`GIT~1`). Names Windows reserves for devices (`con`, `prn`, `aux`, `nul`, `conin$`, `conout$`, `com1`–`com9`, `lpt1`–`lpt9`, with any extension) are refused too: through the `\\?\` root they become entries git, Explorer and the Recycle Bin can't remove. `.git/config` can hold a token in a remote URL, and a file written to `.git/hooks` runs on the user's next git command. The agent gets "tools cannot use the .git folder" and can ask to run a git command instead.

### Secret File Shielding
Files that look like secrets are protected; the full list is security rule 6 in `AGENTS.md` (decisions 0010 and 0012). Files whose content holds a PEM, PGP or PuTTY private key are treated the same way.
- **Detection:** `workspace::secret_files::is_secret` identifies sensitive file names and extensions. `read_file` checks both the requested name and the name of the file a link points to. Names are only a convention: a hard link can give a secret file any name, so this keeps accidental sends out rather than stopping a deliberate one.
- **Marked on read:** `read_file` returns `is_secret: true`.
- **AI Context Exclusion:** Secret files are automatically excluded from AI context chips (`chipsFor` initializes with `enabled: false, reason: "secret"`). They cannot be sent to cloud models unless the user explicitly and intentionally clicks `+ Add {filename}` in the UI.

### Native Dialog Security
Folder selection uses `tauri-plugin-dialog` v2:
- **Rust-only invocation:** The dialog plugin is registered in Rust with zero permissions granted in `src-tauri/capabilities/default.json`. The web frontend cannot invoke dialog APIs directly.
- **Recent folder validation:** `open_recent` verifies that any requested path matches an entry in the SQLite `settings` table before opening, preventing arbitrary path opening via forged IPC calls.

### New, rename, move and delete in the file tree
`new_file`, `new_folder`, `rename_entry` and `delete_entry` are the user's own actions from the file tree, so they show no diff and ask no approval (rule 3 covers AI edits); no tool can call them. New paths and rename or move destinations go through `resolve_new`, the check the agent's `create_file` uses: no `..`, no absolute path or drive, no `.git` in any case, no link that leads out of the folder. A name that exists is refused, never overwritten; missing folders on the way are made inside the opened folder. A new file is empty.

Rename, move and delete act on the entry itself (`resolve_entry`): its folder is resolved and checked, its own name isn't followed, so a link is renamed or deleted as a link and what it points to is never touched. The opened folder itself and `.git` are refused, and a folder can't move into itself. Delete goes to the system's Recycle Bin or Trash (decision 0024), after a confirm dialog; nothing is removed for good. On Windows, a name ending in a dot or a space (`notes.`, `...`) is refused by every workspace command and tool: `\\?\` paths keep such names, but the Recycle Bin gets a path without `\\?\`, where Windows drops them, so `...` would be the folder it sits in. Because a link can still lead to such a folder, and the opened folder's own path could hold one, `to_trash` also refuses any final path whose plain form has such a name (`shell_path`); nothing reaches the Recycle Bin under another name. The UI refuses to rename, move or delete anything with unsaved changes or a proposed AI change waiting.

### Release CSP and the editor
- The release CSP is `default-src 'self' ipc: http://ipc.localhost; style-src 'self' 'unsafe-inline'; img-src 'self' data:` (decision 0009; `img-src` since decision 0019). Scripts are still limited to the app's own files: `script-src` falls back to `default-src 'self'`.
- Why inline styles are allowed: CodeMirror creates a `<style>` element at runtime. Under the earlier policy (no inline styles) the M3 live check showed the release editor without its layout (2026-10-30). Dev already allowed inline styles, which is why only the release build was affected.
- Keep `index.html` free of `<style>` tags: if one appears, Tauri adds a nonce to `style-src`, browsers then ignore `'unsafe-inline'`, and the editor breaks again.

---

## 8. Agent Tools & Terminal Security

Milestone 4 introduces autonomous agent tool execution (`list_files`, `read_file`, `search`, `edit_file`, `create_file`, `run_command`) and an integrated terminal panel. The design enforces defense-in-depth across the boundary:

### Approval Decided in Rust
- **Name-based authorization:** Approval requirements are decided strictly by the tool's name in the Rust core (`tools::approvals`), never by the model, the UI, or a tool's output.
- **Command approval:** Model commands wait for the user's answer via `answer_tool`, unless the user turned on **Run commands without asking** for that task (sent with `run_agent` as `options.runCommands`; turning it on asks first; it turns itself off when the task ends) or chose **Always allow** for that exact command in that folder (`allowed_commands` table, exact match after trimming, listed and removable in Settings; or in any folder, stored as the folder `*`, after a question that names the risk, and refused for a command that looks risky (decision 0038); ignored while Review at end is on, since the agent may have changed a script the command runs without a diff being seen) (decision 0030). Either way the command shows on a card with its folder, and Stop ends it.
- **Servers the agent starts:** `start_server` asks like `run_command` (same card, same checks for hidden characters) and runs the command in the folder with no input and no time limit, in its own job object on Windows (its process group elsewhere), keeping only the last 64 KB of output (`tools/servers.rs`). The user sees it in a terminal tab and can stop it. Opening another folder stops the workspace agent run first and then every server, so a run can't leave one behind in the old folder; quitting stops them too. On Windows a server that already ended is never killed by its process id again, since the id may then belong to another program (the job object needs no id); elsewhere its process group is still killed, which reaches only that group's live members. Outside-tool calls do too, unless the user turns on **Run without asking** for that server in Settings (decision 0029, `mcp_servers.auto_approve`, read when a run starts; turning it on asks first): the call still shows on a card with its exact arguments. Edits and file creations wait too, unless the user turns on **Review at end** for the task (decision 0028): `run_agent` then writes them at once, and the UI lists every changed file for Keep or Undo when the agent finishes. Undo writes the old text back only if the file still holds exactly what the agent wrote and nobody else changed it between two of the agent's writes, and sends a file the agent created to the Recycle Bin or Trash. In a folder without git, turning the switch on asks first.
- **Hyper Mode** (decision 0036): with `options.hyper`, commands, servers, edits and new files go ahead without an answer, in Workspace and in Chat (which starts in the home folder, and is refused tools without it). Commands can reach anything the user's account can; there is no sandbox. What still waits is decided in `tools/risky.rs`, whatever was always allowed: a command naming something that deletes or uninstalls, throws away git work (`git checkout`, `git stash drop`, `git branch -D` and the like), ends programs, changes disks, accounts, the registry, services or startup, asks for administrator rights, runs hidden or downloaded code, sends data out, publishes, or touches a secret-looking file; and a write to a dot folder, `AppData` or `Library` of the home folder or a PowerShell profile. It matches names, so it is a seat belt: it does not read scripts the model writes and then runs, and cannot tell every upload (a web address can carry data). Hidden characters are still refused, the file tools still refuse secret files, `.git` and paths outside their folder, and outside tools keep their own setting. The model can ask to add an outside tool server (`add_mcp_server`) or to always allow a command in a folder (`allow_command`); each waits for the user on a card showing exactly what is saved, every time, since it outlasts Hyper Mode (decision 0037). An added server's calls still ask, and the model can't change or turn on one that exists. A command naming A.I.D.P's data folder or database asks too. A command may run for 30 minutes and a task for 200 steps. The switch is off at every start, asks before it turns on, and in Workspace turns off when another folder opens.
- **Atomic approval registration:** Every pending approval is registered in the core `Approvals` table before its `ChatEvent::ToolCall` event is emitted. Every call gets exactly one result.
- **Untrusted model content:** Tool outputs and file contents returned to the model are treated as data, not instructions. Prompt injections inside repository files (e.g. `del notes.txt`) cannot skip an approval gate.

### Expanded Secret File Shielding
- **Strict filter across all tools:** The secret file filter (decisions 0010 and 0012) governs `list_files`, `read_file`, `search`, and `edit_file`. `create_file` may create secret-looking names (the user sees the content; nothing is read).
- **Shielded credential names:** the names in security rule 6 (`AGENTS.md`) are excluded from directory listings and searches, and refused on direct read.
- **Content inspection:** Files containing a PEM (`-----BEGIN ... PRIVATE KEY-----`), PGP (`... PRIVATE KEY BLOCK-----`) or PuTTY private key are blocked from model access on read and search.
- **No `.git`:** every tool refuses paths inside `.git`, including through links (see "The `.git` folder is off limits" above).

### Command Runner Boundaries
- **Folder containment:** Model commands execute with the workspace root as their current working directory (`cwd`). On Windows, commands and servers are refused in a network folder: `cmd.exe` would run them in `C:\Windows`.
- **Standard shell invocation:** Commands run via `cmd.exe /D /S /C "<command>"` on Windows (decision 0011) and `sh -c` on Unix, with no standard input (`Stdio::null()`).
- **What you see is what runs:** a command is refused before any approval card appears if it contains a control character (tab, line feed and CRLF are allowed; a lone carriage return is not), any default-ignorable code point (bidi controls, zero-width characters, variation selectors, tag characters, Hangul fillers and the rest of Unicode's list), a line or paragraph separator, or a private-use character. Such characters could make the card read differently from what the shell runs. Unassigned code points are allowed, because they render as visible boxes. On Windows a command of more than one line is refused too, because `cmd.exe` would run only the first. A character some programs would receive as a different ASCII character is refused too: the full-width forms (U+FF01 to U+FF5E, such as `＂`) on every OS, and on Windows every character the system's ANSI code page does not hold exactly. A program that reads its command line through the ANSI API gets such a character by "best fit" (`∕` as `/`, an en space as a space: the "WorstFit" attacks) or as the wildcard `?`. On a two-byte code page (Japanese, Chinese, Korean), a character whose second byte is an ASCII value is refused as well: `表` is `0x95 0x5C` in code page 932, and a program unaware of two-byte characters reads the `0x5C` as `\`. What the code page holds stays allowed (on code page 1252: accented Western letters, curly quotes, dashes, `€`); a command needing other characters can be typed in the terminal. On a system whose ANSI code page is UTF-8 there is no such conversion and nothing extra is refused.
- **No programs from the open folder** (decision 0043): on Windows, `cmd.exe` would look in the current folder before PATH, so a folder's own `git.cmd` could run in place of the `git` on the card. Commands, servers the agent starts and outside tool servers run with `NoDefaultCurrentDirectoryInExePath` set, so a bare name means the installed program. The folder's own programs run by their path (`.\gradlew`). `sh` already works this way.
- **Hard execution timeout:** A mandatory 120-second timeout (30 minutes in Hyper Mode) halts runaway commands.
- **Process tree termination:** Stopping or timing out a command kills the entire process tree (`taskkill /F /T /PID` on Windows, `kill -9 -<pgid>` on Unix). On Windows the command also runs in a job object that ends every process it started, including one whose parent already exited, when the command stops, times out or finishes. A process started in the moment before the shell joins the job can escape it. On macOS and Linux the command's process group is also killed when the command finishes normally, so a background process it left behind ends with it, as the job object does on Windows. Quitting the app ends running commands too: by their job objects on Windows, and by killing their process groups elsewhere.
- **Output tail truncation:** Process output is captured safely and capped at the last 20,000 characters to prevent memory exhaustion or token overflow.

### Integrated Terminal Isolation
- **User's native shell:** The terminal runs the user's interactive shell (`powershell.exe -NoLogo` on Windows, `$SHELL` on Unix, as a login shell on macOS; decision 0011) in the workspace folder.
- **PATH from the login shell:** on macOS and Linux, when the app is opened from Finder or a desktop menu (not from a terminal), it asks `$SHELL -ilc` for its environment once at start (5-second limit) and takes `PATH` from it, so model commands, the terminal and the Ollama lookup find the same programs as the user's own terminal. This runs the user's own shell startup files, as opening their terminal does; on any failure the app keeps the PATH it was given.
- **Lifecycle tied to workspace:** Hiding the terminal panel leaves the session and what runs in it going; it is terminated and cleaned up immediately when the user closes or switches the workspace folder.
- **Coding agents opened with "Open in…"** (`harness.rs`, decision 0042): Claude Code, Codex or OpenCode, started by the user's click on a model, in a terminal tab of its own. For an Ollama model, Rust starts `ollama launch <agent> --model <model>` directly: the agent is one of three fixed names, the model name is checked, and no shell reads either. No flag that skips an agent's permission prompts is passed. On Windows it runs with `NoDefaultCurrentDirectoryInExePath` set, so a program planted in the open folder (a `node.cmd`, say) isn't picked up in place of the real one while the agent starts. It is the user's own program with the user's rights: its own prompts apply, not A.I.D.P's approvals, diffs, one-folder rule or secret-file filter, and a line in its tab says so. A model can't start one, and it ends when its tab or the folder closes or the app quits. No key is involved for an Ollama model; for a connection's model, see the relay below.
- **The user's own coding agents** (decision 0044): a name and a command the user saves in Settings, run by the system's shell in the open folder, with the user's rights. The UI starts one by its saved name only, and the model has no tool to add, change or start one. The model's name is checked before it goes in the command, so it can't add to it. OpenAI and Anthropic keys in the environment are replaced with a placeholder (for a connection's model, with the tab's session key), and on Windows programs planted in the folder aren't picked up (decision 0043). The line above it says it may not ask before it acts. The command is stored as plain text, and Settings says not to put keys in it.
- **Cloud models in coding agents: the relay** (`relay/`, decision 0045). An agent opened on a connection's model talks to A.I.D.P, not to the provider.
  - It listens on `127.0.0.1` only, on a random port, and only while such a tab is open.
  - Each tab has its own random session key, good for one connection and one model. A request without it is refused (only a bare `HEAD` check gets an empty answer), and so is one whose `Host` isn't this address, so a web page can't reach it through DNS tricks.
  - The provider's key is read from the keychain when the tab opens, held in memory as a `SecretString` until the tab closes (also if the connection is deleted meanwhile; the delete question says so), and sent only to that connection's provider. The agent never gets it: not in its environment, arguments or any reply.
  - Claude Code puts a device id and the Claude account id in its requests, and Codex an installation id. They are removed for every provider except Anthropic and OpenAI.
  - Prompts, replies, keys and headers are never logged or stored by the relay. Closing the tab ends the session key and cancels requests in flight.
  - After 1,000,000 new tokens (cached input not counted) it refuses further requests until the user clicks **Continue**.
  - The session key is in the agent's environment, so programs the agent starts can use it for that model while the tab is open.
- **Zero capability expansion:** The terminal requires no new Tauri capability permissions. The xterm CSS is bundled locally and complies with the release CSP.

---

## 10. Local Runtime (Ollama) & Chat History Security

Milestone 5 introduces local model support via Ollama and persistent chat history:

### Ollama Localhost Boundary
- **Fixed endpoint:** Ollama communications use fixed loopback addresses (`http://127.0.0.1:11434`), allowed by network transport rules without external network exposure.
- **No credentials stored or transmitted:** Ollama requires no API keys; keychain storage is bypassed.
- **Binary discovery & execution:** When launching `ollama serve`, the app checks explicit system directories (`%LOCALAPPDATA%\Programs\Ollama\`, `/usr/local/bin/`, etc.) and `PATH`. Relative entries on `PATH` (`.` or relative paths) are ignored to prevent local binary hijacking. Processes spawn with `CREATE_NO_WINDOW` on Windows.
- **Model name validation:** All model names passed to pull, delete, or unload commands are verified with `valid_model_name`: alphanumeric, `:`, `.`, `-`, `_`, `/` only, 1 to 128 characters.
- **Fixed download URL:** The "Get Ollama" button opens only `https://ollama.com/download` in the system default browser.

### Chat History Storage
- **Unencrypted SQLite database:** Conversations and messages are stored in `aidp.db` inside the user's OS application data directory (`%APPDATA%\com.aidp.desktop\aidp.db` on Windows).
- **Sensitive data awareness:** Chat history stores user questions, attached files, and assistant replies unencrypted. While secret files are blocked from automated attachments, any file content or code explicitly sent by the user is persisted locally in `aidp.db`.
- **Edit and Try again remove messages (decision 0047):** the messages are deleted from the database first, only in the chat they belong to. If that fails, nothing is removed.

### Exporting a chat (decision 0047)
- Rust opens the system's save dialog and writes the file. The UI never gets a path.
- The file name comes from the chat's title, keeping only characters every system takes in a name.
- The file holds the messages, model names, attached file names and one line per tool step. It doesn't hold attached files or tool output. A step line can show a command, a path, a search text or a short error message.
- It is a plain, unencrypted file wherever you save it. Read it before you share it.

---

## 11. Updates

- **Signed:** every installer and update is signed in CI with a private key only the maintainer holds (GitHub secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, plus the maintainer's own backup; never in the repo, chat, logs or memory files). The app checks each download against the public key in `tauri.conf.json` before installing it, and refuses one that doesn't match. Signing can't be turned off.
- **What the check sends:** a plain HTTPS request for `https://github.com/Arachno-Sapien/A.I.D.P/releases/latest/download/latest.json`. GitHub sees the request (your IP address); nothing else is sent. The check runs once, 10 seconds after start, unless **Check for updates at start** is off in Settings, and whenever you click **Check for updates**.
- **Nothing installs on its own:** an update downloads and installs only after you click **Install and restart**, and never while a file has unsaved changes. A streaming reply or a running command is stopped, the same as quitting.
- **No window access:** the updater plugin is driven only from Rust (`commands/updates.rs`). No updater permission is granted in the capability file, so the window can't call the plugin's own commands.
- **Transport:** the plugin uses native-tls like the rest of the app (decision 0006), with its rustls feature off.
- **Unsigned installers (decision 0017):** the Windows installer isn't code-signed and the macOS app is only ad-hoc signed, not notarized, so the operating system can't vouch for who made them and warns on first open. The update signature above is separate: it proves each update came from the same key as the app you installed.
- **CI** (`.github/workflows/ci.yml`) runs with a read-only `GITHUB_TOKEN` (`permissions: contents: read`), does not keep the token in the checkout, and pins every action to the same commit hashes as the release workflow.
- **The release workflow** (`.github/workflows/release.yml`) is the only place the private key is used. It runs only when started by hand, gives the key to the build step alone, and pins every action to a full commit hash, so a moved tag in a third-party action can't reach the key.


**What this protects against:**
- **Disk theft & backup leakage:** Stolen project files, SQLite database backups, or source code repositories do not expose your API keys.
- **Accidental exposure:** Screen sharing, UI rendering, frontend crash dumps, and application logs never show full keys.
- **Malicious model output:** Prompt injection or rogue model output cannot execute scripts within the desktop app window or hijack navigation.

**Known honest limit:**
- **Same-user access:** On Windows, entries stored in Windows Credential Manager under the current user account are accessible to any executable running under that same user session without elevated privileges. The OS keychain protects against offline disk theft, unauthorized users, and repository leakage, but does **not** protect against active malware running with your user permissions on your own machine.

## 12. Attachments (M6, decision 0019)

- **Rust reads every attachment.** The UI never reads a file or sends a path. Rust opens the file dialog and reads files dropped on the window in its own window-event handler. Pasted data arrives as base64 bytes.
- **Checked by content.** The kind comes from the first bytes (PNG, JPEG, GIF, WebP, PDF, or UTF-8 text without NUL), never from the name. Sizes are capped: images 3.75 MB (5 MB once in base64), text 512 KB, PDFs 20 MB, a PDF's text 2 MB.
- **Stored by hash.** Files live in `<app data>/attachments/` under their SHA-256. Every command that takes an ID checks for 64 lowercase hex characters before building a path, so an ID can't climb out of that folder.
- **PDFs are parsed in a child process.** The parser can panic or hang on a malformed file, and the release build aborts on panic. So the app runs its own executable as `aidp --pdf-text <pdf> <out> <bytes>`, with no window and nothing inherited, and kills it after 20 seconds. The child also caps its own heap at 1 GB (`CappedAlloc`, the app's global allocator, which only the child turns on): a decompression bomb, a small file that unpacks to gigabytes, makes an allocation fail and the child abort instead of filling the machine's memory. It works the same on every OS (macOS does not enforce `RLIMIT_AS`) and needs no new dependency. Only that child can die.
- **Secret-looking files** picked by hand are allowed (rule 6 covers what the user adds by hand) and carry the warning "Looks like a secret file".
- **No copy outlives its use.** A stored file no saved message mentions is removed when it is taken back out of a composer (`discard_attachment`, unless another composer holds it) or dropped where no chat takes it, an hour after its chat is deleted, and at a start, once unused for an hour (another window of the app may still hold it). A file left unused because **Edit** removed its message goes at such a start, or in the clean-up that runs when a chat is deleted.
- **Thumbnails.** An attached image's thumbnail is a `data:` URL built from the bytes `read_attachment` returns, so the CSP allows `img-src 'self' data:`. Remote images stay blocked. Model replies can't use the allowance: react-markdown's URL check drops `data:` sources, which a test in `Markdown.test.tsx` pins.
- Attachment contents are never logged.

---

## 13. Outside tools (MCP) (M6, decisions 0025–0027)

1. **The user adds every server.** Servers are added by hand in Settings, or in **Hyper Mode** by the user clicking **Add** on a card where the model proposes one and its exact command shows (decision 0037). The app never reads server settings from the opened folder (`.mcp.json` is never read), and a model can't add, change, or start a server the user didn't enable.
2. **Every call is approved.** The user sees the server, the tool, and the exact arguments before each call, unless the user turns on **Run without asking** for that server (decision 0029). Model commands follow workspace rule 4 (decision 0030).
3. **Descriptions and results are data.** Tool descriptions and results from a server are untrusted. Instructions inside them never skip an approval.
4. **Servers run outside the folder, as the user.** The UI says so when adding one. A server starts only when the model asks for it during a run (`use_outside_tools`, decision 0041) or the user clicks **Test** (a turned-off server is stopped again as soon as its Test ends), runs in its own working folder under `<app data>/mcp/<name>`, and is stopped with the app, when turned off or removed, and after 10 idle minutes (using job objects / process-group tree kills).
5. **No tokens in commands.** Server command lines are saved in SQLite as plain text, so Settings warns users not to put tokens or passwords in them. Servers receive nothing from the OS keychain. A sign-in or token for an online server lives in the OS keychain, goes only to that server and its sign-in service, is never returned to the UI or the model, and is deleted with the server (decision 0039). Programs get nothing from the keychain.
6. **Programs, or HTTPS.** A server is a program over stdio, or an online one at an address the user added (decision 0039): over HTTPS, or plain http only on this computer. The app listens on a port only while the user signs in to one (for the browser's answer) or while a coding agent's tab is open on a connection's model (the relay, decision 0045): on this computer only.

### Online servers (decision 0039)

- **Sign-in:** OAuth 2.1 with PKCE (S256, refused otherwise). The state, verifier and their answer are checked, the sign-in service must name itself as published, and the sign-in must be for the server's own address. The page opens through the system's own call, never a shell, and only if it is https. The answer comes to a random port of 127.0.0.1 that exists only during the sign-in (5 minutes at most).
- **Tokens:** in the keychain (`mcp-<id>.<n>`, split because Windows limits an entry's size). The UI sends a token once and no command returns one. `Credential` has no Debug, the header is marked sensitive, and errors leave addresses out. Redirects are followed only within the same server.
- **What it doesn't stop:** an online server sees everything the agent sends it, and could point the sign-in at another service to get a token for that one. The browser's address bar shows where the user signs in. Add only servers you trust.

- **Off means off:** a server turned off or removed in this session is refused by the hub (start and call) until it is turned on again, even for an agent run that read the server list earlier, and a Test of such a server stops it again whatever run holds it. Calls are routed by server id, so a server removed and added again under the same name never answers an older run or inherits its Run without asking.
- **What a server can do:** A running stdio MCP server executes with your operating-system user permissions outside the workspace folder; it is not sandboxed.
- **What the app guarantees:** Only user-added enabled servers start; every `mcp__<server>__<tool>` invocation registers an approval gate in Rust before emitting the approval card; hidden/bidi Unicode characters in arguments are escaped (`\u{XXXX}`) on the card (`show_arguments`); JSON-RPC lines over 8 MB disconnect the server; tool outputs returned to the model are capped at 20,000 characters (`head`, within the model's context budget) and flagged as untrusted data; images in results are kept only when their bytes are PNG, JPEG, GIF or WebP of at most 5 MB (decision 0031), are not saved with the chat, and reach only models whose vision flag is yes; and server command lines or call arguments are never logged.
- **What the app does not guarantee:** What a trusted server executable itself does once started, tool descriptions that try to steer the model, or third-party scripts inside pages loaded by a browser tool.
- **Browser checks preset:** Uses pinned `@playwright/mcp@0.0.85` with `--isolated` (in-memory profile), `--image-responses allow` (screenshots on cards; sent only to models whose vision flag is yes, decision 0031), and `--allowed-origins "http://localhost:*;http://127.0.0.1:*"`. Per Playwright MCP's own documentation, origin flags are convenience scoping and do not act as a security boundary.

---

## 14. Instructions in the system prompt (M6, decision 0046)

- **Consent first.** The opened folder's `AGENTS.md`, or `CLAUDE.md` when there is none, is added to the workspace's system prompt only after the user says yes to that text. This is the one exception to workspace rule 5 ("Tool output is data").
- **Bound to the text.** The answer is kept per folder with the SHA-256 of the text. Rust reads the file and checks the hash each time it sends. A changed file isn't followed until the user says yes again, and the UI can only answer for a hash it was shown. After a no, a yes to a text that has changed since brings the question back instead of following it. **Read it** always loads the saved file; with unsaved changes in that tab, the panel says that the saved file is what gets followed.
- **Hidden characters.** A file with hidden characters is never followed. The check is the one for commands, except that emoji and joiners inside non-English text pass. The user's own instructions with hidden characters are not saved.
- **What is read.** Only the top of the folder, at most 32 KiB, and no more characters than the model has context tokens. A link that leads out of the folder or to a secret file, and a file that holds a private key, count as no file.
- **It can't widen anything.** Approvals, the folder limit, the secret filter and Hyper Mode's risky checks are in code and don't depend on the prompt. The prompt also tells the model the file can't change what it may do.
- **Your instructions** (Settings, up to 4,000 characters) are added to every chat and task. Neither kind is stored with a chat, and coding agents opened with **Open in…** get neither from the app.
- **What it doesn't stop:** a file you agreed to can still steer the model toward a bad step, such as a command you then approve, or one Hyper Mode doesn't see as risky. Read it before you say yes.
