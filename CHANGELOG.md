# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [Unreleased]

## [0.1.0] - 2027-01-02

The first version that isn't a release candidate. What changed since 0.1.0-rc.22:

### Changed
- **Hyper Mode asks before more commands that destroy things:** `git checkout`, `git stash drop`, `git branch -D`, `diskutil`, downloads piped into zsh or Python, and uninstalls.
- **Commands on Windows:** one with several lines, or in a network folder, is now refused. Before, only the first line ran, or it ran in the Windows folder.

### Fixed
- **No more accidental reload:** F5, Ctrl+R and the right-click **Refresh** reloaded the app and lost unsaved files.
- **Review at end:** **Undo** no longer overwrites edits you made between the agent's writes, and a file is listed once however the model spells its path. **Retry with** now needs Review at end still on.
- **Nothing lost on the way:** a half-written chat message stays when you switch screens, hiding the terminal no longer ends what runs in it, and a file waiting to be sent survives opening the app a second time.
- **Saving:** "changed on disk" now also shows when that file's tab isn't in front, and the discard question names the file.
- **Quitting:** on macOS, Cmd+Q now asks about unsaved files. On macOS and Linux, quitting ends running commands. Tool servers still starting are ended too.
- **Terminal (macOS and Linux):** closing it no longer runs a half-typed command, and a program that stops reading input no longer freezes the other terminals.
- **Coding agents (Windows):** closing a tab right after opening it no longer leaves programs running.
- **Add a model** and **Choose models** work at big zooms and with the keyboard.
- **Outside tools:** a server that stopped during a task can be started again in it, turning one off no longer ends the task, programs can be removed without a system keychain, and a sign-in is no longer saved back after **Remove** or **Sign out**.
- **Local servers:** **Choose models** works without a key, requests no longer go through a system proxy, and a key under 12 characters is now sent (if you saved one before, use **Add a key** once).
- **Tool calls:** several at once from a provider that doesn't number them are no longer merged into one.

## [0.1.0-rc.22] - 2026-12-27

### Added
- **Zoom:** make everything bigger or smaller, from 50% to 200%. Use Ctrl (Cmd on a Mac) and **+** or **−**, Ctrl and the scroll wheel, or a two-finger pinch on a touchpad; Ctrl and **0** goes back to 100%. **Settings → Size** has the same buttons. The app opens at the zoom you left.
- **Font size:** **Settings → Size** has **Small**, **Default**, **Large** and **Extra large**. It changes the text only, in chat, the editor, the terminal and everywhere else.

### Fixed
- **Small window or big zoom:** when the panels don't fit side by side, **Workspace** and **Chat** now scroll sideways instead of cutting off the right edge.
- **Message box stays in the window:** the cards shown before there is a model no longer push it out.
- **Tab works in the editor:** in Workspace, **Tab** now indents (at the cursor, or every selected line) and **Shift+Tab** takes it back. Before, it jumped to the next button. It follows the file's own indentation, and so does a new line after **Enter**, which always used two spaces.

## [0.1.0-rc.21] - 2026-12-27

### Changed
- **Cheaper agent runs on Claude:** with an Anthropic connection, the repeated part of an agent run is now read from Anthropic's prompt cache instead of being paid in full at every step.

### Fixed
- **Agent runs on the newest Claude models:** a run could stop with an error after an outside tool server started, or after a long Hyper Mode task dropped its oldest steps.
- **A cut-off reply says so:** with every kind of model, a reply that reached its length limit looked finished. A line under it now says it was cut off, and the text stays in the conversation so the model can go on from it.
- **"Send a message to let it continue" now works:** when a task used up its steps (25, or 200 in Hyper Mode), the next message reached a model that knew nothing of them. It now gets a list of what was done and what was written. The message no longer blames the provider.
- **Tools described as they work:** the model was told that you approve every edit, also with Review at end and in Hyper Mode, and Hyper Mode named a tool that wasn't there when no outside tool server was connected.

## [0.1.0-rc.20] - 2026-12-23

### Added
- **Project instructions:** the Workspace can follow the open folder's `AGENTS.md`, or `CLAUDE.md` when there is none. It asks first (**Read it**, **Follow**, **Don't follow**), and asks again when a file you said yes to changes. A file with hidden characters is never followed.
- **Your instructions:** write once in **Settings** how you want models to answer and work. It is added to every chat and task.
- **Copy, Edit and Try again:** **Copy** on every message. In Chat, **Edit** a message of yours (it and everything after it are removed, then the new text is sent), or **Try again** on the last reply. Try again isn't offered on Hyper Mode replies.
- **Export a chat:** the download button on a chat in the list saves it as a Markdown file.

### Fixed
- **A failed save now shows:** "Couldn't save this message." appears above the message box. Before, it was never visible.
- **No more wait for LM Studio and Jan:** their cards on the Models screen appeared about 1.5 seconds late when their servers were off. They are now looked for when the app starts, and the check itself takes about 0.3 seconds.

## [0.1.0-rc.19] - 2026-12-22

### Added
- **Cloud models in coding agents:** **Open in…** is now on cloud models too (and on LM Studio, Bionic, Jan and custom endpoints), for Claude Code, Codex, OpenCode and your own agents. The agent never gets your API key: it gets a temporary one for a relay on your computer. Codex isn't offered for Anthropic models.
- **Token count and pause:** a line above the agent says whose key is billed and counts tokens. After 1,000,000 new tokens it pauses until you click **Continue**.

## [0.1.0-rc.18] - 2026-12-22

### Added
- **Your own coding agents:** add any coding agent in **Settings → Coding agents** with the command that starts it, for example `aider --model ollama_chat/{model}`, and it shows in **Open in…** next to Claude Code, Codex and OpenCode. A.I.D.P points it at your local model.

### Fixed
- **Nothing left running (Windows):** closing a coding agent's tab while it was still starting could leave a program of its running in the background.

## [0.1.0-rc.17] - 2026-12-22

### Security
- **Approved commands can't be swapped by a folder (Windows):** a project folder with its own `git.cmd`, for example, could have it run in place of the `git` in a command you approved. A plain name now only finds installed programs. To run a script in the folder itself, the command needs `.\` in front, such as `.\gradlew build`; a command like that you had always allowed asks once more.

### Added
- **Open a local model in Claude Code, Codex or OpenCode:** **Open in…** on a downloaded Ollama model starts the coding agent on it, in a terminal tab of its own in your project folder. A.I.D.P gives the model the long context these agents need, which Ollama doesn't do by itself on most graphics cards. The agent asks for permission in its own way; A.I.D.P's approval cards don't cover it.

### Fixed
- **Models screen up to date:** opening it now checks Ollama again, so **Loaded** and **Free memory** show for a model loaded since the app started.

## [0.1.0-rc.16] - 2026-12-12

### Changed
- **Outside tools start only when needed:** the agent no longer starts every connected tool server, and sends all their tools, at the start of every reply. It sees a list of them and starts one when the task needs it, so simple questions are faster and small local models aren't swamped.

### Added
- **Retry with another model:** when a reply fails, for example because a provider's limit is reached, **Retry with: [model]** under it carries the request on with the model you pick. A task keeps its progress: the new model is told which steps were done and what was written. The model picker switches to it.
- **Online MCP services:** Outside tools now takes a web address as well as a command. **Sign in** through your browser, or paste a token for services such as GitHub; both are kept in your system's keychain. One-click buttons for Context7, Figma's desktop app, GitHub, Linear, Notion, Sentry, Supabase and TinyFish.

## [0.1.0-rc.15] - 2026-12-11

### Added
- **Any folder for allowed commands:** an **Any folder** button beside **Always allow**, and on each command in Settings, lets a command run without asking in every folder you open. It asks first, and commands that look risky can't use it.

## [0.1.0-rc.14] - 2026-12-11

### Added
- **Hyper Mode:** a switch in Chat and in the workspace's AI panel that lets the AI finish a task by itself. It runs commands, installs programs, starts servers and changes files without asking, for up to 200 steps, with 30 minutes for each command. It's off at every start and asks before it turns on. Every step shows on a card, **Stop** ends it, and steps that look risky (deleting, system settings, sending data out) still ask.
- **Ask for a tool in Hyper Mode:** the AI can add an outside (MCP) tool, or let a command run without asking in a folder, when you ask. A card shows exactly what will be saved and waits for your click; a new tool works in the same task.

## [0.1.0-rc.13] - 2026-12-05

### Added
- **Start LM Studio and Jan from the Models screen:** when LM Studio, LM Studio Bionic or Jan is installed but its local server is off, a **Stopped** card appears. **Start** turns on LM Studio's server (through its `lms` tool); **Open Jan** opens Jan and shows where to start its server, with **Check again**.

## [0.1.0-rc.12] - 2026-12-05

### Changed
- **Ollama embedding models stay out of the model picker:** models Ollama marks as embedding-only (such as `nomic-embed-text`), which can't chat, are no longer offered in Chat or the workspace. They still show on the Ollama panel so you can delete them.

## [0.1.0-rc.11] - 2026-12-05

### Changed
- **Model lists leave out embedding models:** embedding and reranking models (such as `text-embedding-...`, `sentence-transformer`, `...-reranker`), which can't chat, no longer appear when adding or choosing models from LM Studio, LM Studio Bionic, Jan, OpenAI or any OpenAI-compatible server.

## [0.1.0-rc.10] - 2026-12-04

### Added
- **LM Studio, LM Studio Bionic and Jan:** presets in Add a model with their usual local addresses, and the Models screen offers any of them it finds running ("Running on this computer" → Add).
- **Local servers without a key:** an OpenAI-compatible server on this computer or the local network can be added with the key left empty; its card shows **No key** (decision 0034). Cloud and Anthropic connections still need a key.

## [0.1.0-rc.9] - 2026-11-21

### Changed
- **Faster:** checking whether an attachment is still used (when you remove a file from the message box, delete a chat, or start the app) is now an index lookup instead of reading every saved message, so it no longer holds up the app as your history grows. Existing chats are indexed once on the first start.

### Added
- **Effort:** choose Default, Low, Medium or High for each model on the Models screen or beside the model picker. It is sent in each provider's own form, and a model that doesn't take it is turned off for effort automatically (decision 0033).

### Fixed
- DeepSeek agent runs no longer fail after the first tool call: its thinking is sent back as DeepSeek requires. OpenRouter's reasoning is kept with tool calls too.

## [0.1.0-rc.8] - 2026-11-19

### Changed
- **Settings:** Updates is now the last section, after Outside tools and Commands that run without asking. Each outside tool shows its command on its own full-width line, and long allowed commands wrap at spaces.
- **Faster:** cloud models appear in the picker without waiting for Ollama; the AI panel no longer copies the open file on every streamed chunk; Chat, the model picker, the AI panel, Settings and Models no longer re-render on every Ollama download progress line; workspace search lowercases each file once; deleting a chat and the start-up attachment clean-up are much faster with a long history; a chat with PDFs no longer reads each whole PDF again on every send.
- **Editor tabs** can be reached and switched with the keyboard and are announced by screen readers.
- **Under the hood:** the agent loop sends each tool result through one helper instead of about twenty copies, agent steps share the conversation and its images instead of copying them each step, and Ollama start-up moved out of the commands into the Ollama module.

### Fixed
- **Security:** an Anthropic key could follow a provider's redirect to another host or to plain http. Provider requests now follow redirects only within the same origin.
- **Security:** the Windows short name `GIT~1` could rename or delete the `.git` folder from the file tree. Names Windows reserves for devices (`aux`, `nul`, `con`, `com1`…) are refused in the workspace and as outside tool names.
- **Outside tools:** a server turned off or removed while a task was starting its servers could still start; Test on a turned-off server left it running; Test during a task could start a second copy; a server removed and added again under the same name could answer an older task's calls and inherit its Run without asking. Calls now go only to the server the task started.
- **Always allow** now runs the command only once it is saved; if saving fails, the card says so and keeps Run and Deny.
- **The agent** is no longer told that every command asks you first (not true with Run commands without asking or Always allow) or that you accepted an edit under Review at end. A timed-out command reports its real time limit.
- **Stop** pressed while a reply's attachments were still loading now stops the reply.
- **Chat:** a message sent while switching chats could land in, or take context from, the wrong chat; the end of an older workspace reply could hide Stop for a newer run.
- **Workspace:** accepting an edit could hide the agent's next proposed edit (leaving the run waiting); a double-click on Accept showed a false "changed on disk" bar; text typed while the agent's edit reloaded the file was lost.
- **Models:** a connection added and then cancelled on the Choose models step now shows at once; a successful key replace clears the old test error; if connections fail to load, the Ollama panel stays usable; Cancel on a download now also stops one still waiting for Ollama, and a download started right after a cancel can always be cancelled.
- **Settings:** a setting (theme, keep-alive, update check, default model) that can't be saved now says so and puts the old value back; Outside tools no longer says "No outside tools yet." when the list failed to load; a long update install error no longer pushes Install and Later off screen.
- **Provider errors:** a tool-schema error shows the provider's own message instead of "This model can't use tools"; OpenRouter's "No endpoints found that support…" no longer reads as an unknown model.
- **Updates:** checking for and downloading an update gives up on a stalled connection instead of staying on "checking" or "downloading".
- **macOS and Linux:** a command the agent runs stops what it left in the background when it finishes; an ended agent server is no longer killed by its old process group id; `ollama serve` started by the app no longer stays behind as a defunct process.
- **CI** runs with a read-only token and pins every action to a commit hash.
- **Model picker:** a failed save of your model choice now shows an error and goes back to the previous model.
- **Model downloads:** after Cancel, Download stays off and Cancel reads "Cancelling…" until the download has really stopped.
- **Deleting a chat** no longer briefly freezes the app while unused attachment files are cleared.
- **Security:** a booby-trapped PDF (a small file that unpacks to gigabytes) could fill the computer's memory while its text was read. The PDF reader now stops at 1 GB and the chat says the PDF couldn't be read.

### Added
- **Token counts for OpenAI-compatible connections:** replies now record tokens in and out. A server that refuses the usage option gets one retry without it.
- **Cancel a Test:** while an outside tool server is being tested in Settings, Test becomes Cancel; cancelling (or turning the server off) stops it at once and shows "Test cancelled."

## [0.1.0-rc.7] - 2026-11-12

### Changed
- **Look:** Chat and Workspace sit in the middle of the top bar, Models and Settings on the right. Open drop-down lists have rounded corners, a thin border and a thin scrollbar (Windows; macOS and Linux keep the system list). The message box lines up its text, Attach and Send.

## [0.1.0-rc.6] - 2026-11-12

### Added
- **Reads images:** each chosen cloud model on the Models screen has a Yes / No / Not sure setting. Set it to Yes for a vision model (Claude, GPT-4o) and it gets Browser checks screenshots; No refuses image attachments before sending (decision 0031).
- **Screenshots on browser cards:** a Browser checks screenshot shows on its card, and a model that reads images (a local vision model) gets it too; other models get its text only. Saved chats keep the text, not the image. Re-add the Browser checks server from the preset to get screenshots (decision 0031).
- **Servers the agent starts:** the agent can start a dev server that keeps running (`start_server`, asked like any command), read its output and stop it, so Browser checks no longer need you to start the server (decision 0030).
- **Always allow:** a Run card can remember that exact command for the folder, so it runs without asking next time. Settings lists them with Remove (decision 0030).
- **Run commands without asking:** a switch beside Review at end lets the agent's commands run for one task without the Run button (it asks you first, shows every command on a card, and turns itself off when the task ends; decision 0030).
- **Review at end:** A switch next to **Agent** in the Workspace. With it on, the agent writes its edits and new files as it works instead of stopping at each one, so it can test what it built; when it finishes, a card lists every changed file with its diff and **Undo**, **Undo all** or **Keep all**. Commands and outside tools still ask every time. Off by default; asks first in a folder without git (decision 0028).
- **Outside tools (MCP):** Add, test, turn on/off, and remove stdio MCP servers under **Settings → Outside tools (MCP)** (`mcp_servers`, migration 7; decisions 0025–0026). Enabled servers expose tools (`mcp__<server>__<tool>`) to the Workspace agent with every call shown on a step card for explicit **Run** / **Deny** approval before running.
- **Browser checks (Playwright):** One-click preset in Settings (`@playwright/mcp@0.0.85`, isolated, `localhost`/`127.0.0.1` origins; decision 0027) so the Workspace agent can inspect locally running web apps with your approval.

- **Run without asking:** a switch on each outside tool server in Settings, off by default. With it on, the agent calls that server's tools (for example every browser click) without Run or Deny; each call still shows on a card. Turning it on asks first. Commands still ask every time (decision 0029).

### Fixed
- A chat that holds an image can go on with a model that can't read images: earlier images are left out with a note, instead of every new message failing.
- An update stops, and asks you to save, if you edited a file while it downloaded, instead of closing the app and losing the edit.
- A file you take back out of a message, or drop on the Models or Settings screen, is deleted from the app's data folder; so is anything left over, at the next start. Before, copies (secret-looking files included) could stay indefinitely.
- An older Ollama that doesn't report what a model can do no longer has its vision models refused images.
- Attached text shares one budget per request, newest message first, so files across a long chat no longer overflow a small local model's context.
- Pasting a folder, or a file over 20 MB, is refused with a message instead of failing silently or freezing the window.
- The app no longer crashes at start when it gets an argument that isn't valid Unicode, and reads PDFs whatever the data folder's path.
- Images over 3.75 MB are refused when attached (5 MB before). Claude counts its 5 MB limit after base64 encoding, so a larger image made every later message in that chat fail.
- Adding the same PDF twice at once no longer loses it.
- Image thumbnails no longer hold up the window, and are kept small, so scrolling back past them reads nothing again.
- **AI panel options:** in a narrow panel, Agent, Review at end, Run commands without asking and the no-git note wrap onto their own row instead of covering the model picker, and the "Run commands without asking?" dialog opens over the whole window instead of clipped inside the panel.
- **Browser checks:** the agent no longer loops trying to start a web server, which every command's end stops. With outside tools on, it now asks you to start your server in the workspace terminal and give it the address.
- **Outside tools:** the agent is told its outside tools are already running, so asked to "install the Playwright MCP" it uses the browser tools instead of setting one up in your folder.
- **Outside tools:** a server is no longer stopped as idle in the middle of an agent run (a long run of commands could take it away, and later calls failed with "no such tool").
- **Stop** now works while Ollama is still loading a local model into memory. Before, it did nothing until the first word arrived.
- A chat no longer pulls you back to the bottom while a reply is being written. Scroll up to read and it stays there; scroll back to the end (or send a message) and it follows again.
- Double-clicking a file in the workspace tree no longer opens it in two tabs.
- Saving twice in quick succession (holding `Ctrl+S`) no longer reports "This file changed on disk".
- A chat that couldn't be deleted stays in the list instead of vanishing until the next start.
- Sending a message that has only attachments can no longer post it twice.
- A wide table in a reply scrolls inside its message, and a long unbroken word or link wraps, instead of running past the edge.
- **Copy** on a code block no longer says "Copied" when the clipboard refused.

### Changed
- **Browser checks:** the preset opens a Chromium window you can watch instead of a hidden browser. Remove and re-add an existing `browser` server to get it.
- The message box grows as you type, up to a few lines.
- Scrollbars are thin and in the theme's colours.
- The open editor tab and its unsaved dot use the theme's accent colour; the middle mouse button closes a tab, and hovering one shows its path.
- Faster while a reply streams and while you edit: finished code blocks in a reply are no longer highlighted again on every word, and moving the editor's cursor no longer redraws the whole window.

## [0.1.0-rc.5] - 2026-11-09

### Added
- Rename, move and delete in the workspace file tree: a right-click menu (or `Shift+F10`), `F2` to rename in place, `Delete` to delete, and drag-and-drop onto a folder to move. Delete asks first and moves the item to the Recycle Bin or Trash. Open tabs follow renamed and moved files.
- **New file** and **New folder** buttons above the workspace file tree. Type a name or a path (missing folders are made too); the new item shows in the tree and a new file opens in a tab.
- The Workspace screen with no folder open offers **Continue in &lt;folder&gt;**, which reopens the folder you used last in one click.
- The code editor underlines syntax errors with a red squiggly line, shows the message on hover, and counts the problems below the file (`F8` next, `Ctrl+Shift+M` list). JavaScript and TypeScript are checked by TypeScript's own parser, loaded in the background only while you edit those files; Rust, JSON, YAML and XML by the grammar the editor already has.

### Fixed
- On Windows, installing or updating now tells Explorer to refresh its icons, so the taskbar shows the app's own icon instead of the Tauri icon it cached from an earlier version.
- The editor's own bars (the search bar, and now the problem count) no longer draw on top of dialogs and menus.

## [0.1.0-rc.4] - 2026-11-01

### Added
- A.I.D.P has its own icon (a star in a purple-to-gold hexagon), in place of Tauri's default: on the window, the taskbar or dock, and the Windows, macOS and Linux installers. The icon also replaces the "A.I.D.P" text at the left of the top bar.

### Fixed
- The "Unsaved changes" question before quitting or leaving a folder is now a real dialog: screen readers announce it with its message, focus starts on Cancel, Tab stays inside it, Escape cancels, and focus returns where it was afterwards.

## [0.1.0-rc.3] - 2026-11-01

### Added
- Themes: Glass, Soft, Cyber and Elegant join System, Dark and Light in Settings, each shown with its colours. Dark and Light gain an indigo accent on Send, the screen shown in the nav and your own messages. Code blocks in replies now follow a light theme too (decision 0020).
- Attachments in Chat and the workspace side chat: images, text or code files and PDFs, up to 5 per message, from the paperclip, a drop on the window, or a paste. Images go to models that can read them; text and a PDF's text are added to the message. Local models that Ollama reports can't see refuse images before anything is sent (decision 0019).

## [0.1.0-rc.2] - 2026-10-31

### Added
- Lucide icons for top navigation (Chat, Workspace, Models, Settings), workspace toolbar actions (Files, AI, Terminal, Refresh, Close folder), and the conversation list.
- Hideable and resizable chat list: toggle via the top bar button or `Ctrl+B`, and resize by dragging the splitter between the list and chat column.
- Pin and archive chats (SQLite migration 5): pin active chats to the top of the sidebar, archive older chats into a collapsible group, and automatically unarchive when a new message is sent.

### Fixed
- Streaming a reply no longer renders every earlier message again on each chunk. In a 20-message chat each chunk took about a tenth of the time and made about a fifth of the short-lived memory, which had pushed the app over its 200 MB workspace budget after a long local-model reply.
- Long chats keep only the messages near the view on the page (the message list is virtualized), so a chat's memory no longer grows with every reply: a 200-message chat went from about 50,000 page elements to about 1,600.
- Code files in the workspace editor and in proposed-change diffs are coloured by their language. Each language's grammar loads on first use, and the editor used to open before it arrived, so every file showed as plain text.

## [0.1.0-rc.1] - 2026-10-31

### Added
- Installers for Windows (NSIS `.exe`), macOS (universal `.dmg`) and Linux (`.AppImage`, `.deb`), built by a Release workflow started by hand (decisions 0016 and 0017). They aren't code-signed yet; the user guide shows how to open them.
- Signed updates: the app checks GitHub Releases 10 seconds after start (can be turned off in Settings) or on **Check for updates**, shows a bar when a new version exists, and installs it only on **Install and restart**, never with unsaved files. Settings shows the app version.
- Workspace layout: the file tree and the AI panel can be shown or hidden (**Files** and **AI** buttons, `Ctrl+B` and `Ctrl+Alt+B`) and resized by dragging the line beside them. The AI panel reopens when a command waits for approval.
- The window opens at 1024×640 (minimum 720×480), and the workspace panels shrink to fit a smaller window instead of overflowing.
- Local model runtime powered by Ollama: status detection, in-app start, model pull with live progress and cancel, deletion with confirmation, and memory unloading ("Free memory").
- `ollama_chat` provider adapter supporting streaming replies, tool calling, per-model `num_ctx`, and `keep_alive` options.
- Model picker grouping: cloud models grouped by provider and local models grouped under `Local · Ollama`, with disabled state and clear status when Ollama is stopped.
- Text budgeting for small context windows: caps attached file context chips and agent `read_file` limits to match the model's context window.
- Persistent chat history (SQLite migration 4): conversations and messages persisted locally in `aidp.db`; separate conversation history per workspace folder; Chat sidebar with filterable search and chat deletion.
- Settings screen: configurable default model, interface theme (Dark, Light, System), and Ollama keep-alive duration.
- Light and System theme support: dynamic Tailwind v4 neutral palette inversion, CodeMirror 6 theme compartment reconfiguration, and xterm terminal palette switching.
- Autonomous agent tools in workspace AI panel: `list_files`, `read_file`, `search`, `edit_file`, `create_file`, and `run_command` with boundary confinement and secret file shielding.
- User approval gate for model edits and commands: interactive diff review for file modifications and creation, and approval cards showing exact commands and working directory before execution; no auto-approve bypass.
- Built-in terminal panel running native shell (`powershell.exe -NoLogo` on Windows, `$SHELL` on Unix; decision 0011) via `@xterm/xterm`, `@xterm/addon-fit`, and `portable-pty`, toggled via top bar or `Ctrl+\`.
- Extended secret file shielding: automatically excludes package manager credentials, SSH/TLS keys, certificates, keystores, and detected private key blocks across all tools (decision 0010).
- Tool calling support in `openai_compat` and `anthropic` model provider adapters, preserving Claude thinking blocks in multi-turn tool loops.
- SQLite migration 3 adding `supports_tools` capability flag to `models` table.
- Workspace screen: open folders, virtualized file tree respecting `.gitignore` via `ignore` and `@tanstack/react-virtual`, recent folders history stored in SQLite `settings` table.
- CodeMirror 6 editor tabs: syntax highlighting via `@codemirror/language-data` with one-dark theme, dirty edit tracking, line ending and BOM preservation, conflict bar for files changed or deleted on disk.
- Workspace AI panel: multi-turn chat on `"workspace"` surface with context chips for open files and line selections, secret file auto-exclusion, and custom system contract.
- Interactive code diffs: `@codemirror/merge` unified diff review with Accept and Reject actions; non-git warning banner and confirmation dialog before first AI modification.
- Unsaved changes close guard: native window close interception via `CloseGuard` and Tauri Channel, preventing accidental loss of unsaved edits on folder switch or window close.
- First-run "Add a model" flow: configure provider presets (OpenAI, OpenRouter, Groq, DeepSeek, Gemini, Anthropic) or custom endpoints directly in the app.
- Models management page: test connections, view masked keys, replace keys, pick active models, and delete connections.
- Secure key storage in native operating system keychain (Windows Credential Manager, macOS Keychain, Linux Secret Service) via `keyring` v4 and `secrecy` with zero plain-text storage on disk.
- Anthropic adapter supporting Claude models streaming with token usage reporting.
- Grouped model picker in Chat interface with automatic default model selection.
- GitHub-flavoured Markdown (GFM) tables, strikethrough, and task lists in chat replies (`remark-gfm`).
- Security architecture specification (`docs/security.md`) and Decision Record 0007 (`docs/decisions/0007-connections-storage.md`).
- Streaming chat with one OpenAI-compatible provider, with Stop, Markdown, and code blocks you can copy.
- Initial project scaffolding with Tauri 2, React 19, TypeScript, and Vite.
- Typed IPC integration with `tauri-specta`, exporting TypeScript bindings via `cargo test`.
- Frontend unit testing setup using Vitest scoped to `src/**/*.test.{ts,tsx}`.
- Tailwind CSS v4 styling with `@tailwindcss/vite`.
- Clippy lints denying `unwrap_used` and `expect_used` outside tests.
- Common-Controls v6 linker directive in `src-tauri/build.rs` for Windows compatibility.
- Project documentation suite: Setup Guide (`docs/setup.md`), Phase Plan (`docs/phases/M0.md`), and Architecture Decision Records (`0001-use-tauri.md`, `0002-bindings-exported-by-test.md`).
- Moved master design document to `docs/design.md`.
- Dual license: MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`, decision 0004).

### Changed
- On macOS and Linux, an app opened from Finder or a desktop menu takes `PATH` from your login shell, so model commands, the terminal and Ollama find the same programs as your own terminal. The macOS terminal starts a login shell.
- App display name is now **A.I.D.P** (window title, page title, heading). Internal names stay `aidp`.
- Replies show headings, lists, quotes and inline code with proper spacing.

### Removed
- The `config.local.json` key file, loader, and configuration panel (replaced by in-app Models management and OS keychain).

### Fixed
- Stop and the command timeout on Windows now also end a process the command started and left running after its shell exited (job object).
- A reply still streaming when you switch workspace folders is saved, as stopped, to the conversation it started in.
- The Agent label in the workspace AI panel is no longer cut off by a long model name.
- Workspace shortcuts work only on the Workspace screen; `Ctrl+\` no longer opens a terminal while another screen is showing.
- `config.local.json` still loads when an editor saves it with a byte-order mark.

### Security
- A model command containing a full-width character (such as `＂`) is refused, and on Windows so is any character the system's ANSI code page doesn't hold exactly, since some programs would receive it as a different ASCII character ("WorstFit").
- Updates are verified against the app's public key before they install; the release workflow pins every action to a commit hash because it holds the signing key.
- Agent tools cannot use the `.git` folder, also through links or names Windows trims such as `.git.` (decision 0012).
- PGP and PuTTY private keys and `*.ppk` files are treated as secret, like PEM keys (decision 0012).
- A model command containing hidden or control characters is refused before its approval card appears, so the card always shows what runs.
- Strict Content Security Policy (`default-src 'self' ipc: http://ipc.localhost`) in production with development-only CSP for Vite HMR.
- Removed unused Tauri plugins (opener plugin disabled).
