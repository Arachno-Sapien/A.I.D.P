# A.I.D.P User Guide

A guide to using **A.I.D.P** on your computer: connecting AI models, chatting with them, and working on code with an AI that asks before it changes anything, unless you turn on [Hyper Mode](#hyper-mode).

## Start here (5 steps)

1. **Install** the app for your system ([Install](#install)).
2. **Add a model.** Open **Models** → **Add a model**. Pick a cloud provider and paste its API key, or pick a local app (Ollama, LM Studio, LM Studio Bionic or Jan) that runs models on your computer for free ([Connecting Models](#2-connecting-models)).
3. **Chat.** Open **Chat**, choose the model at the top, type, and press Enter. **Stop** ends a reply early.
4. **Work on code.** Open **Workspace** → open a folder. Ask the AI panel on the right about the open file. Every change it suggests appears as a diff you **Accept** or **Reject**.
5. **Let it do more (optional).** Turn on **Agent** in the AI panel. It can read files, propose edits and run commands such as your tests, and each command waits for your **Run**. To let it finish a whole task without asking, turn on [Hyper Mode](#hyper-mode).

## How do I…?

| I want to… | Go to |
| --- | --- |
| Use a free model on my own computer | [Local Models (Ollama)](#local-models-ollama), or [LM Studio, LM Studio Bionic and Jan](#lm-studio-lm-studio-bionic-and-jan) |
| Use ChatGPT, Claude, Gemini and similar models | [Cloud Models](#cloud-models) |
| Use my own model in Claude Code, Codex or another coding agent | [Open a model in Claude Code, Codex or OpenCode](#open-a-model-in-claude-code-codex-or-opencode) |
| Make a model think harder or faster | [Effort](#effort) |
| Attach a picture, file or PDF | [Chat Screen](#chat-screen) |
| Fix or redo a message, or save a chat as a file | [Chat Screen](#chat-screen) |
| Make models follow my own or my project's rules | [Instructions](#instructions) |
| Let the AI run my tests or check my web page | [Autonomous Agent Tools](#5-autonomous-agent-tools) |
| Let the AI do a whole task by itself, installs included | [Hyper Mode](#hyper-mode) |
| Ask the AI to add an MCP tool for me | [Hyper Mode](#hyper-mode) |
| Change the theme or default model | [Settings](#6-settings) |
| Make the text, or everything, bigger or smaller | [Settings](#6-settings) |
| Fix an error message | [Troubleshooting](#7-troubleshooting) |

---

## 1. Quick Start

### Install

Download the installer for your system from the [latest release](https://github.com/Arachno-Sapien/A.I.D.P/releases/latest). The installers aren't code-signed yet, so Windows and macOS warn the first time you open the app; the steps below get past that once.

**Windows 10 or 11**
1. Download `A.I.D.P_<version>_x64-setup.exe` and open it.
2. If **Windows protected your PC** appears, click **More info**, then **Run anyway**.
3. The installer puts A.I.D.P in your own user account, with no admin prompt, and adds it to the Start menu. If WebView2 is missing (rare, and only on Windows 10), the installer downloads it.

**macOS (Apple silicon or Intel)**
1. Download `A.I.D.P_<version>_universal.dmg`, open it, and drag **A.I.D.P** into **Applications**.
2. Open A.I.D.P. macOS says it can't check the app for malicious software; close that message.
3. Open **System Settings → Privacy & Security**, scroll down to the message about A.I.D.P, click **Open Anyway**, and confirm with your password. You only do this once.
4. If macOS says instead that the app "is damaged", run `xattr -dr com.apple.quarantine /Applications/A.I.D.P.app` in Terminal and open it again.

If something doesn't work, please open an issue on GitHub.

**Linux (x86-64)**
- **Debian or Ubuntu:** download the `.deb` and run `sudo apt install ./A.I.D.P_<version>_amd64.deb`.
- **Any distribution:** download the `.AppImage`, make it runnable with `chmod +x A.I.D.P_<version>_amd64.AppImage`, and open it. AppImages need FUSE 2: on Ubuntu 22.04 run `sudo apt install libfuse2`, on Ubuntu 24.04 or newer `sudo apt install libfuse2t64`.
- **Keys:** saving an API key needs a Secret Service, either GNOME Keyring (Ubuntu and most GNOME desktops have it) or KWallet (KDE), unlocked. Without one the app shows an error and doesn't store the key anywhere else.

The first time the app opens, it shows the **Chat** screen with one button: **Add a model**.

### Updates

The app checks for a new version 10 seconds after it starts (turn that off under **Settings → Updates**). When one exists, a bar under the header offers **Install and restart** and **Later**. Nothing installs until you click Install, and the app asks you to save open files first.
- **Windows:** a small installer window shows progress, then the app restarts.
- **macOS:** the app is replaced and restarts.
- **Linux:** an AppImage replaces itself and restarts. With the `.deb`, your system asks for your password to install the new package.

### Uninstall

- **Windows:** Settings → Apps → Installed apps → A.I.D.P → Uninstall. The uninstaller offers to delete the app's data too (chats, settings and attachments in `%APPDATA%\com.aidp.desktop`).
- **macOS:** drag A.I.D.P from Applications to the Trash. Its data stays in `~/Library/Application Support/com.aidp.desktop` until you delete that folder.
- **Linux:** delete the `.AppImage`, or remove the A.I.D.P package installed from the `.deb` with your package manager. Its data stays in `~/.local/share/com.aidp.desktop`.

API keys stay in your system's keychain until you delete their connections on the Models screen first, or remove them from the keychain yourself.

### Build from source

To run the app from source instead, follow the [setup guide](setup.md).

---

## 2. Connecting Models

Two kinds of models work, and you can mix them in one model picker:
- **Cloud models** (OpenAI, Anthropic, OpenRouter, Groq, DeepSeek, Gemini, or any OpenAI-compatible service) need an account and an API key from that provider, and usually cost money per use.
- **Local models** run on your own computer for free, with no key: through **Ollama** (managed inside A.I.D.P), or through **LM Studio**, **LM Studio Bionic** or **Jan**. They need enough memory: small models (about 1 GB) run almost anywhere, bigger ones need 8 GB of RAM or more.

### Cloud Models
1. Navigate to the **Models** tab in the top navigation.
2. Click **"Add a model"**.
3. Choose a provider preset or **Custom endpoint**.
4. Enter your API key and click **"Test and add"**.
   - Your key is tested immediately over HTTPS.
   - Keys are stored securely in your operating system's native keychain (Windows Credential Manager, macOS Keychain, or Linux Secret Service).
   - The app never saves keys in plain-text files and never displays full keys in the UI.
5. In the **"Choose models"** step, select which models to show in your picker and click **Save**.

### LM Studio, LM Studio Bionic and Jan
These apps run models on your computer and can share them with A.I.D.P through a local server. The app needs at least one **chat** model downloaded first.
1. Turn on the app's local server. **The quick way:** if the app is installed but its server is off, **Models** shows a **Stopped** card for it. For LM Studio (or Bionic) click **Start**. For Jan click **Open Jan**, then click **Start Server** in Jan's Settings → Local API Server (turn on **Enable on startup** there so it starts with Jan next time) and click **Check again**. **By hand:** in **LM Studio**, Developer → Server Settings → Status: Running; in **LM Studio Bionic**, Settings → Local Model API → Local API Server; in **Jan**, Settings → Local API Server → Start Server (Jan needs a downloaded chat model first).
2. Open **Models** in A.I.D.P. A server that is running shows under **Running on this computer**: click **Add**. Or click **Add a model** and choose **LM Studio**, **LM Studio Bionic** or **Jan**.
3. Leave **API key (optional)** empty unless you set a key in that app (Jan has one under Configuration → API Key). The usual addresses are `http://127.0.0.1:1234/v1` (LM Studio), `http://127.0.0.1:1235/v1` (Bionic) and `http://127.0.0.1:1337/v1` (Jan); change the port if you changed it in the app.
4. In **Choose models**, tick the models you want. Embedding and reranking models (names like `text-embedding-...` or `sentence-transformer`), which can't chat, are left out automatically.
A connection added without a key shows **No key** on its card; use **Add a key** if you set one later.

**Already have a model file?** Jan can use a model you downloaded with LM Studio instead of downloading it again: Jan → Settings → Model Providers → llama.cpp → **Import**, then pick the `.gguf` file (LM Studio keeps them under `~/.lmstudio/models`).

### Effort

Effort tells a model that can "think" how hard to think before it answers.
- **Where:** the **Effort** list on each model's card on the **Models** screen, or beside the model picker in Chat and the workspace.
- **Levels:** **Default** (the provider decides), **Low** (faster, cheaper), **Medium**, **High** (slower, more thorough, more tokens).
- **Good to know:** DeepSeek treats Medium and High the same. On Ollama models that can only turn thinking on or off, Low, Medium and High all just turn it on, and an Ollama model that can think still thinks on Default.
- **If a model doesn't take it:** the reply says "This model ignored the effort level, so it's now off for this model." and that model's Effort list turns off ("This model doesn't take an effort level."). To try again, untick the model under **Choose models**, save, then tick it again and save.

### Local Models (Ollama)
1. Go to the **Models** tab. The top section manages **Ollama (local models)**.
2. **If Ollama is not installed:** Click **"Get Ollama"** to open [ollama.com/download](https://ollama.com/download) in your browser.
3. **If Ollama is stopped:** Click **"Start"** to launch `ollama serve` in the background.
4. **Download a model:**
   - Click **"Download"** next to any recommended model (e.g. `qwen2.5-coder:1.5b`, `0.5b`, `3b`, `7b`), or enter any tag from the Ollama library.
   - Progress is displayed live with a **Cancel** button.
5. **Manage memory:**
   - Models loaded in RAM show their active memory footprint. Click **"Free memory"** to unload them immediately.
   - Adjust the context length dropdown per model (`2048`, `4096`, `8192`, `16384`, `32768`).
   - Click **"Delete"** to delete a model from disk with inline confirmation.
   - Embedding models (such as `nomic-embed-text`) are listed here so you can delete them, but they can't chat, so they stay out of the model picker.

### Open a model in Claude Code, Codex or OpenCode
If one of these coding agents is installed on your computer, you can run it on a model from A.I.D.P instead of its usual one: a downloaded Ollama model, or a model from a connection you added (a cloud provider, LM Studio, LM Studio Bionic, Jan or a custom endpoint). Its requests then go to that model. If you have never used that agent before, start it once by itself first: its own first-time setup may ask you to sign in.

1. On the **Models** tab, click **Open in…** beside a model. A downloaded Ollama model needs the **Tools** label. A model from a connection has the button unless it is known not to use tools. The button lists the coding agents found on your computer. Without any, it isn't there.
2. Pick one. A.I.D.P opens the Workspace and starts it in a terminal tab of its own, in the open folder. The AI panel closes to make room; **AI** brings it back. With no folder open, it waits until you open one (or click **Cancel**).
3. Work with it in that tab. Hiding the terminal (the terminal icon at the top, or × at the far right of the tabs) keeps it running; × beside its own tab, opening another folder or quitting A.I.D.P ends it.

- **Use another coding agent:** in **Settings → Coding agents**, give it a name and the command that starts it, with `{model}` where the model's name goes. For Aider that is `aider --model openai/{model}`, which works for Ollama and cloud models. (A command with `ollama_chat/` works with Ollama models only.) It then shows in **Open in…** too. For an Ollama model, A.I.D.P sets the usual variables (`OPENAI_BASE_URL`, `OPENAI_API_BASE`, `ANTHROPIC_BASE_URL`, `OLLAMA_HOST`, `OLLAMA_API_BASE`) to Ollama on your computer. For a model from a connection, it points the OpenAI and Anthropic ones at its own relay (below). So it works with any agent that reads one of them or takes the address in its command. Don't put keys in the command: it is saved as plain text. To change an entry, remove it and add it again.
- **It has its own rules.** The coding agent asks for permission in its own way, and some, such as Aider, change files without asking. A.I.D.P's approval cards, diffs and secret-file protection don't cover what it does.
- **Memory (Ollama):** coding agents need a long context, so A.I.D.P runs the model with 65,536 tokens, which takes more memory and is slower than chatting. To use less, set the model's **Context length** to `32768`. A model that can't hold 32,768 tokens is refused.
- **The copy (Ollama):** for this, A.I.D.P adds a copy of the model to Ollama named `aidp-harness:…`. It shares the model's files, so it takes no extra disk space, and deleting the model in A.I.D.P deletes it too. You'll only see it in `ollama list`.
- **Pick a capable model.** Very small models often lose track in a coding agent. On your own computer, use the largest one that runs well.

**With a cloud model** (or any model from a connection):
- **Your key stays in A.I.D.P.** The agent gets a temporary key that works for that one tab and model, and stops working when you close the tab. A small relay inside A.I.D.P on your computer adds your real key and sends it only to your provider.
- **It costs money.** Coding agents send long requests. Claude Code with many plugins or MCP servers can send tens of thousands of tokens with every step.
- **What you've used:** a line above the terminal counts it, for example "Billed to your OpenAI key: 48.2k tokens in, 31.0k cached, 1.9k out." Hover over it for the exact numbers. A server without a key shows no "Billed to". This is a count, not a price: your provider's own dashboard is the bill.
- **It pauses.** After 1,000,000 new tokens (cached input isn't counted) you see "Paused after 1,000,000 new tokens." Click **Continue** to allow another million.
- **Codex and Anthropic:** Codex isn't offered for Anthropic models, because every step would be billed in full. Use Claude Code.
- **Claude Code with other models:** Anthropic doesn't support Claude Code with models other than Claude. It works, but how well depends on the model.
- **Some extras may be missing.** When a provider doesn't speak the agent's own format, A.I.D.P translates, and things such as the agent's own web search don't come through.

---

## 3. Chatting & History

### Chat Screen
- **Model picker:** Select any cloud or local model from the top dropdown. Local models are grouped under `Local · Ollama`. If Ollama is stopped, local models appear greyed out with `(Ollama stopped)`.
- **Sidebar history:** Click **New chat** to start a fresh thread. Use the filter box to search chats by title. Delete chats with the inline confirmation trash icon. Toggle the chat list using the sidebar icon or `Ctrl+B`, and resize it by dragging the border. Pin important chats to keep them at the top, or archive finished ones into a collapsible Archived section.
- **Model tag:** Assistant replies display the specific model name used above the reply block.
- **Markdown & Code:** Replies render formatted tables, lists, blockquotes, and syntax-highlighted code blocks with one-click **Copy**.
- **Copy:** each message has **Copy** under it, in Chat and in the workspace. It copies the message's words, not its tool steps. On the last message the buttons stay visible; on the others they show when you point at the message or move to it with Tab.
- **Edit:** **Edit** under a message of yours opens it in place. **Send** (or `Enter`) sends the new text with the same files to the model picked now, in Hyper Mode if it is on. `Shift+Enter` makes a new line; **Cancel** or `Esc` closes the box. **Sending removes that message and everything after it, for good.** Edit is in Chat only, and isn't offered while a reply is running or when no model is picked.
- **Try again:** **Try again** under the last reply removes that reply and asks for it again, from the model picked now. It is in Chat only, on a reply that finished or that you stopped. It isn't there on Hyper Mode replies, because running a whole task again could repeat what it did. For a reply that failed, use **Retry with**.
- **Export a chat:** point at a chat in the list and click the download button (**Save this chat as a Markdown file**). Your system's save dialog asks where to put it. The file has the messages, model names, the names of attached files and one line per tool step. It doesn't hold the files themselves or what the tools returned.
- **Retry with another model:** when a reply fails (a limit reached, a key refused, a provider down), **Retry with:** appears under it. Pick a model and click **Retry**: it gets the same request, the chat so far and, for a task, a list of the steps already done and what was written, so it carries on instead of starting over. The failed reply stays above it, and the model picker switches to the new model. A task in Hyper Mode needs Hyper Mode on to carry on, one with **Review at end** needs it ticked, and only models that can use tools can take over a task.
- **Attachments:** Click the paperclip, drop files on the window, or paste a screenshot to attach up to 5 files to a message: images (PNG, JPEG, WebP, GIF, up to 3.75 MB), text or code files (up to 512 KB), and PDFs (up to 20 MB). A PDF is read as text, so a scanned PDF without text can't be attached. Models that can't see images (some local models, or a cloud model you set to **Reads images: No** on the Models screen) refuse images before anything is sent. Attachments also work in the workspace's side chat.

---

## 4. Coding Workspace

Open any folder on your computer to edit files alongside an AI assistant that can inspect your code and propose changes safely.

With no folder open, **Continue in &lt;folder&gt;** reopens the folder you used last; older folders are listed under **Recent folders**.

### The Workspace Interface
- **File tree (Left):** Explore files and folders. Automatically respects `.gitignore`. Secret files (such as `.env`, private keys, and credential stores) are highlighted with a shield icon and excluded from model context.
- **Right-click menu:** right-click a file or folder (or press `Shift+F10` or the menu key on it) for **New file**, **New folder**, **Rename** and **Delete**; right-click the space below the files for New file and New folder at the top. Rows take focus with Tab: `Enter` opens, `F2` renames, `Delete` deletes.
- **Rename:** the name turns into a box with the part before the extension selected; `Enter` (or clicking away) keeps it, `Esc` cancels. A name that only changes case (`readme.md` → `README.md`) works too.
- **Move:** drag a file or folder onto a folder; drop it on a file to put it in that file's folder, or below the rows to put it at the top. Open tabs follow the files.
- **Delete:** asks first, then moves it to the Recycle Bin (Windows) or Trash (macOS, Linux), where you can restore it.
- Rename, move and delete wait while a file has unsaved changes or an AI change is waiting for Accept or Reject: save or close it first.
- **New file and New folder:** the two buttons above the tree. The name box starts in the folder you last clicked (or the folder of the file you last opened); type a name, or a path like `utils/date.ts` to make missing folders too, and press Enter (Esc cancels). A new file opens in a tab. Names that already exist are refused, and nothing can be made outside the opened folder or inside `.git`.
- **Editor tabs (Centre):** CodeMirror 6 editor with syntax highlighting, dirty tab indicators, conflict detection for files modified on disk, and preservation of line endings (LF/CRLF) and UTF-8 BOM. **Tab** adds one level of indentation, the way the file is already indented (tabs, or 2, 4 or 8 spaces); with lines selected it indents them, and **Shift+Tab** takes a level back. To leave the editor with the keyboard, press **Escape**, then **Tab**.
- **Error underlines:** JavaScript, TypeScript (including JSX and `.d.ts`), Rust, JSON, YAML and XML files get a red squiggly line under syntax mistakes (a stray brace, a missing comma, an unclosed tag). Hover for the message; JavaScript and TypeScript messages come from TypeScript itself, such as `',' expected.`. The line below the file shows the count; click it or press `Ctrl+Shift+M` for the list, and `F8` jumps to the next problem. Only syntax is checked, not types or names. Other languages aren't checked yet, and JSON files that allow comments, like `tsconfig.json`, are skipped. The first JS/TS check after starting (or after 5 minutes without one) takes a moment longer while the checker loads.
- **AI Panel (Right):** Context-aware conversation with access to open file tabs and active selections.
- **Terminal (Bottom):** Built-in native terminal (`powershell.exe` on Windows, `$SHELL` on Unix). Toggle open/closed using the terminal icon or `Ctrl+\`. Hiding it keeps what runs in it; opening another folder or quitting ends it. A server the agent starts (for example `npm run dev`) gets its own read-only tab beside **Terminal**, with a green dot while it runs; × stops it. Servers also stop when you open another folder or quit A.I.D.P.
- **Layout:** Show or hide the file tree with **Files** or `Ctrl+B`, and the AI panel with **AI** or `Ctrl+Alt+B`. Drag the thin line beside either panel to resize it (or focus the line with Tab and use the arrow keys); double-click the line to reset its width. When the window gets narrow, the panels shrink before the editor does. The AI panel opens by itself when a command waits for your approval. Panel sizes go back to their defaults when the app restarts.

### Instructions

You can tell models once how you want them to work, instead of repeating it in every message.

**Your instructions (every chat and task).** In **Settings → Your instructions**, write how you want models to answer and work, for example *"Answer in simple English"*, and click **Save**. Up to 4,000 characters. Empty the box and save to remove them. Text with hidden characters is not saved.

**Project instructions (the opened folder).** Many projects have an `AGENTS.md` file that tells AI tools how the project works. A.I.D.P looks for `AGENTS.md` at the top of the folder, or `CLAUDE.md` when there is none. Nothing in it is followed until you say yes.
1. The AI panel asks above the message box. **Read it** opens the file. **Follow** or **Don't follow** is your answer, kept for that folder.
2. After that, the **Follow AGENTS.md** (or **Follow CLAUDE.md**) tick box in the AI panel changes your answer. If you had said no and the file has changed since, ticking it asks you again first.
3. If a file you said yes to changes (a pull, another program or the agent itself), it isn't followed until you say yes to the new text.
4. A file with hidden characters is never followed, and the panel says so.

It counts for the workspace's chat and agent, never for the Chat screen. It can't skip an approval or widen what the AI may do.

**Limits**
- Only the file at the top of the folder counts. Files in subfolders and files it refers to are not read for you.
- At most its first 32 KB is used. For a model with a small context it is cut shorter.
- Coding agents opened with **Open in…** don't get either kind of instructions from A.I.D.P. They read their own files.
- Small models don't always follow every rule.

### Context Chips & Token Budgeting
- When a file or selection is active, context chips appear above the composer.
- File attachment size is automatically budgeted according to the model's context window. If a file exceeds the budget, it is safely cut to fit and labelled `(cut to fit the model's context)`.

### Safety & Approval Gates
- **Edits are proposals:** The model cannot write directly to your files. Changes appear as an interactive unified diff over the editor. Review the exact before-and-after diff and click **Accept** to write to disk or **Reject** to discard.
- **Review at end:** For a task that changes many files, tick **Review at end** next to **Agent**. The agent then writes its edits as it goes (so it can run your tests or a browser check on them) and, when it finishes, a card lists every file it changed. Click a file to see its diff, then **Undo** it, **Undo all**, or **Keep all**. Commands and outside tools still ask every time. Undo leaves a file alone if someone else changed it after the agent wrote it, or between two of its writes. The review is gone once you close the folder or the app, so in a folder without git (the app asks before turning it on there) decide before you leave.
- **Non-git warning:** If you open a directory that is not a git repository, A.I.D.P warns you before applying AI edits, since changes cannot be undone with `git checkout`.

---

## 5. Autonomous Agent Tools

When you select a model that supports tool calling, an **Agent** switch appears in the workspace AI panel.

### Capabilities
With Agent turned on, the model can iteratively explore your project:
1. `list_files`: Discover files in subfolders.
2. `read_file`: Read specific line ranges of source code.
3. `search`: Find plain text in the project's files, one line at a time.
4. `edit_file`: Propose edits to existing files.
5. `create_file`: Propose creating new files.
6. `run_command`: Request running commands in the project folder (e.g. tests or builds). On Windows they can't run in a network folder.
7. `start_server`: Start a dev server that keeps running in its own terminal tab, read its output, and stop it.
8. Outside tools you added in Settings, such as Browser checks (see below).

### Strict Security Rules

These apply whenever [Hyper Mode](#hyper-mode) is off.

- **Approvals:** Commands pause for **Run** or **Deny**, with two shortcuts. Tick **Run commands without asking** before you send, and the commands of that one task run straight away (it asks you first and turns itself off when the task ends). Or press **Always allow** on a Run card: that exact command then runs without asking in this folder from now on. **Any folder** beside it does the same in every folder you open, after asking; use it for commands that don't depend on the project, like `git status`, because a command such as `npm test` runs whatever each project says. Commands that look risky can't be allowed in any folder. (Neither applies while **Review at end** is on, because the agent may have changed what a command runs.) **Settings → Commands that run without asking** lists these, with Remove and Any folder. Every command still shows on a card. Outside tools do too, unless you turn on **Run without asking** for that server in Settings (it applies from the next task). File edits do too, unless you turn on **Review at end**.
- **Command inspection:** Command cards display the exact command string and working directory. Commands with hidden characters, control characters, or unprintable unicode are refused before presentation.
- **The `.git` folder is off limits:** Tools cannot read, modify, or create files inside `.git`.
- **Hard timeouts & process cleanup:** Model commands run with a 120-second timeout. Clicking **Stop** kills the entire spawned process tree cleanly.

### Hyper Mode

Hyper Mode lets the AI carry out a whole task by itself: it runs commands, installs programs, starts servers and changes files without stopping to ask. It works in **Chat** and in **Workspace**, with any model that can use tools.

1. Click **Hyper Mode** at the top of Chat or of the AI panel, read the question, and click **Turn on**. The switch turns yellow.
2. Say what you want done, for example *"Install Node.js and check that it works"* or *"Sort the PDFs in my Downloads folder into folders by year"*.
3. Watch the steps as they run. **Stop** ends the task at any time.

It stays on until you click it again or close the app (in Workspace, also until you open another folder).

- **Where it works:** in Chat it starts in your home folder; in Workspace, in the folder you opened. Its commands can reach the rest of your computer. Windows may still show its own administrator prompt for an install: that click is yours.
- **What still asks:** steps that look risky, such as deleting or uninstalling, throwing away git work (`git checkout`, `git stash drop`, `git branch -D`), ending programs, changing system settings, sending or publishing something, or reading a secret file. Outside tools keep their own **Run without asking** setting.
- **Adding tools and commands for you:** ask for one, such as *"Add an MCP tool that can search the web"* or *"Always allow `npm test` in my project folder"*. A card shows exactly what will be saved; click **Add** or **Always allow**, or **Deny**. A new tool works right away. Both stay after Hyper Mode is off, so read the card first; you can remove them in **Settings**.
- **The risk:** the check for risky steps goes by names and can't catch everything, and nothing walls the AI in. A web page or file it reads could trick it into doing harm. Keep a backup of what matters, use a model you trust, and don't leave it on when you don't need it.
- **Undo:** in Workspace you get the list of changed files to **Keep** or **Undo** when it finishes. In Chat there is no undo.
- **Cost:** a long task sends many messages to the model, so it uses many more tokens than chatting. With an Anthropic key, the part that repeats at every step is read from Anthropic's prompt cache, which costs much less.

### Outside tools & Browser checks

- **Outside tools (MCP):** Connect tool servers in **Settings → Outside tools (MCP)**: a program on your computer, or an online service (below). Programs run as your user outside the project folder and are saved in SQLite as plain text, so never put passwords or tokens in a command. When **Agent** or **Hyper Mode** is on, the model sees a list of your enabled servers and starts one only when the task needs it (`Start outside tools: <name>`), so a simple question starts none and stop when idle for 10 minutes, turned off, removed, or when A.I.D.P closes. Every tool call pauses at an approval card showing the server, tool, and exact JSON arguments before anything runs.
- **Online services:** Click one under **Or an online service** (or paste its `https://` address), then **Add**.
  1. Click **Sign in**. Your browser opens the service's own page; approve A.I.D.P there and come back. A.I.D.P then tests it and lists its tools.
  2. If it says it doesn't let new apps sign in, as **GitHub** does, make an access token on the service's site, click **Use a token** and paste it. Give the token only the access you want the agent to have. For GitHub: **Settings → Developer settings → Personal access tokens**.
  3. Sign-ins and tokens are kept in your system's keychain. **Sign out** or **Remove** deletes them.

  **Context7** needs no sign-in. **Figma** accepts only apps it has approved, so its button uses the server in Figma's desktop app, which you turn on there first. An online service gets what the agent sends it, and some charge for what their tools do, so think before turning on **Run without asking**. Some add dozens of tools, which small local models handle badly.
- **Browser checks:** Click **Fill in Browser checks (Playwright)** in Settings, then click **Add** (and optionally **Test**; while it runs the button reads **Cancel**, which stops the server). Needs **Node.js 18 or newer** (`npx`). A Chromium window opens so you can watch the agent work; add `--headless` to the command to hide it. A server added before 2026-11-11 is hidden and sends no screenshots: remove it and add it again from the preset. A screenshot shows on its card; it reaches the model only if the model reads images (local models Ollama marks as vision, or a cloud model you set to **Reads images: Yes** on the Models screen), and isn't kept when the chat is saved. The agent can start your dev server itself (`Start server`, asked like any command) and watch its output in a terminal tab. Then ask the agent things like:
  - *"Open http://localhost:5173 and tell me the page title and any console errors."*
  - *"Open http://localhost:3000/login, try submitting an empty form, and check what errors appear."*
  Cards labelled `browser: browser_*` show each browser action waiting for your **Run** or **Deny** decision.

---

## 6. Settings

Open the **Settings** tab in the top navigation:
- **Default model:** Select the model that automatically loads when starting new chats or opening workspaces.
- **Your instructions:** text added to every chat and task (see [Instructions](#instructions)).
- **Theme:** Pick **System** (follows your OS light or dark mode), **Dark**, **Light**, **Glass** (frosted panels over a soft colour backdrop), **Soft** (raised and pressed shapes), **Cyber** (dark navy with cyan edges and monospace labels) or **Elegant** (ivory with serif headings). Each button shows the theme's colours. The code editor, code blocks in replies and the terminal match the theme's dark or light base.
- **Size:** two settings, both remembered when you close the app.
  - **Font size** (Small, Default, Large, Extra large) changes the text only: chat, editor, terminal and the rest.
  - **Zoom** (50% to 200%) makes everything bigger or smaller. Use **−**, **+** and **Reset** here, or from anywhere in the app: `Ctrl` (`Cmd` on a Mac) and `+` or `−`, `Ctrl` and the scroll wheel, a two-finger pinch on a touchpad, and `Ctrl+0` for 100%. In the terminal, `Ctrl+Shift+−` still means undo and doesn't zoom. At a big zoom or in a small window, **Chat** and **Workspace** scroll sideways when their panels don't fit.
- **Keep local models loaded:** Configure how long Ollama models stay in memory after a reply (Ollama default 5 min, 5 min, 30 min, 1 hour, until Free memory, or unload after each reply).
- **Updates:** Shows the version you run. The app checks GitHub for a new version once, 10 seconds after it starts; turn **Check for updates at start** off to stop that, and use **Check for updates** to check by hand. A new version shows a bar at the top with **Install and restart** and **Later**. Nothing installs until you click Install, and the app asks you to save your files first. Updates are signed, and the app refuses one whose signature doesn't match.
- **Outside tools (MCP):** Add, test, turn on or off, and remove MCP tool servers (programs or online services, with sign-in), or fill in the **Browser checks** preset. In [Hyper Mode](#hyper-mode) you can also ask the AI to add one. Never put passwords or tokens into commands (they are saved in SQLite as plain text).
- **Coding agents:** your own coding agents for [Open in…](#open-a-model-in-claude-code-codex-or-opencode): add one with a name and its command, or remove it.
- **Commands that run without asking:** the commands you chose **Always allow** for, grouped by folder, each with **Remove** and **Any folder**. In [Hyper Mode](#hyper-mode) you can also ask the AI to add one.

---

## 7. Troubleshooting

| Symptom | Cause | Solution |
| --- | --- | --- |
| **A reply fails because of a limit or an error.** | The provider is rate limiting you, your quota ran out, or the provider is down. | Use **Retry with** under the error to carry on with another model. |
| **"This reply reached its length limit and was cut off."** | The model ran out of room for one reply. | What it wrote is kept. Send a message such as "go on" and it carries on from there. |
| **"The model used 25 tool steps without finishing."** | A task may take 25 steps for one message, or 200 in **Hyper Mode**. | Send a message such as "go on": the model gets a list of what was done and what it wrote, and carries on. Or use **Retry with** to hand it to another model. |
| **The AI says it can't run commands or add tools.** | It answered as ordinary chat, because **Hyper Mode** (or **Agent** in Workspace) was off when you sent the message. | Turn it on, check the button is yellow, and send the message again. |
| **Hyper Mode is greyed out.** | The model you picked can't use tools, or a reply is still running. | Pick a model that can use tools, or wait for the reply to finish. |
| **"Can't reach the provider. Check your internet connection, or start Ollama on the Models page."** | Network disconnected or Ollama server is stopped. | Check your internet connection for cloud models. For local models, go to **Models** and click **Start** under Ollama. |
| **"The provider rejected the API key."** | Invalid or expired API key. | Go to **Models**, click **Replace key** on the connection, and enter a valid key. |
| **"The provider doesn't know this model."** | The model was renamed, removed, or requires special access. | Go to **Models**, click **Choose models** on the connection, and choose an available model. |
| **"This conversation is too long for the model."** | Conversation exceeded model's context window. | Click **+ New chat** in Chat, or click **Clear** in the workspace AI panel to start fresh. |
| **"… is not recognized as an internal or external command"** for a script in your folder (Windows). | For safety, a command's plain name only finds installed programs, never files in the open folder. | Put `.\` in front, for example `.\gradlew build`. In a `package.json` script, change it there. |
| **Agent switch is disabled.** | The selected model does not support tool calling. | Switch to a model that supports tools (e.g. `qwen2.5-coder:1.5b` or newer cloud models), or use standard workspace chat. |
| **"Windows protected your PC" when installing.** | The installer isn't code-signed yet. | Click **More info**, then **Run anyway**. |
| **macOS won't open the app, or says it "is damaged".** | The app isn't notarized yet. | Use **Open Anyway** in **System Settings → Privacy & Security**, or run `xattr -dr com.apple.quarantine /Applications/A.I.D.P.app` (see Install). |
| **The AppImage doesn't start (`libfuse.so.2` missing).** | FUSE 2 isn't installed. | Ubuntu 22.04: `sudo apt install libfuse2`; 24.04 or newer: `sudo apt install libfuse2t64`. Or install the `.deb`. |
| **"Couldn't use the system keychain … GNOME Keyring or KWallet."** | On Linux, no Secret Service is running or it's locked. | Install GNOME Keyring or KWallet, log in to a desktop session that starts it, and unlock it. The app never falls back to storing keys in a file. |
| **"Couldn't check for updates: …"** | No internet, GitHub unreachable, or no release published yet. | The app works without it; try **Check for updates** again later. |
| **"Save or close your unsaved files first."** when installing an update | A workspace file has unsaved changes. | Save or close the file, then click **Install and restart** again. |
| **Browser checks fails because `npx` is missing.** | Node.js 18 or newer isn't installed (or not on PATH). | Install Node.js 18+ from nodejs.org, restart A.I.D.P, and click **Test** again. |
| **First Browser checks Test takes a while.** | `npx` is downloading `@playwright/mcp@0.0.85`. | Wait for the first download to finish (120 s start timeout); later starts are quick. |
| **Browser checks reports a missing browser.** | Playwright's browser isn't installed yet. | Follow the browser install command shown in the error (for example `npx playwright install chromium`), then click **Test** again. |
| **Browser checks gets `ERR_CONNECTION_REFUSED`.** | The page's server isn't running. A server started with an ordinary command stops when that command ends. | Ask the agent to start it with **Start server** (it keeps running in a terminal tab), or start it yourself in the terminal and give the agent its address. |
| **"codex version … is too old"** in a Codex tab. | Ollama needs a newer Codex to run it on a local model. | Update it with `npm update -g @openai/codex`, then click **Restart** in the tab. |
| **Claude Code asks how to sign in** in its tab. | It hasn't been set up on this computer yet. | Run `claude` once in a terminal and finish its setup, then use **Open in…** again. |
| **"A.I.D.P paused this after 1,000,000 new tokens."** in a coding agent's tab. | The tab reached its limit for cloud use. | Check what it has cost on your provider's dashboard. To carry on, click **Continue** above the terminal, then try again in the agent. |
| **"This tab only runs …"** in a coding agent's tab. | The agent asked for a different model, for example after you changed it inside the agent. | Switch the agent back to the model named in the message. For another model, close the tab and use **Open in…** on that one. |
| **A coding agent's tab says the provider rejected the key or doesn't know the model.** | The key is invalid or expired, or the model was renamed or removed. | On **Models**, use **Replace key** or **Choose models** on the connection. Then close the tab and use **Open in…** again. |
| **LM Studio, Bionic or Jan isn't under "Running on this computer".** | The app's local server is off, or it has no chat model yet. | Click **Start** (LM Studio) or **Open Jan** on its **Stopped** card. If there's no card, download a chat model in that app, turn on its local server (see [LM Studio, LM Studio Bionic and Jan](#lm-studio-lm-studio-bionic-and-jan)), then open **Models** again. If you changed its port, add it with **Add a model** and type the address. |
| **A found server "needs the key set in its server settings".** | You set an API key in that app (for example Jan → Configuration → API Key). | Click **Add** and paste that same key, or clear the key in the app. |
| **A local model answers with an error at once.** | It's an embedding model, which can't chat. These are left out of the picker automatically, but an older Ollama doesn't say which models embed, so one (such as `nomic-embed-text`) can still show. | Pick a chat model instead, or delete the embedding model on the Ollama panel if you don't need it. |
| **"It needs you to sign in"** on an outside tool. | It's an online service, and you haven't signed in or the sign-in ended. | **Settings → Outside tools** → **Sign in** or **Use a token**. |
| **"The server did not answer in time."** | An outside tool server hung past its timeout. | Check the server command with **Test** in Settings, or press **Stop** in the agent panel and try again. |
