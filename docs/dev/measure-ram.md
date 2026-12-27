# Measuring the app's memory (RAM)

How A.I.D.P's memory is measured on Windows. M3 set the workspace budget with it; M6 checks the release against the same numbers.

---

## 1. What counts

A Tauri app is several processes: `aidp.exe` (the Rust core, about 6 MB) and the WebView2 processes it starts (the page, GPU and utility processes), which hold most of the memory. The script adds up the whole process tree.

**The metric for targets and budgets is Task Manager's "Memory" column: private working set.** Private bytes and working set are recorded beside it but not budgeted. Private bytes include memory that is reserved but unused, and working set counts the pages the WebView2 processes share more than once.

A local model runs in Ollama's processes, not ours, so these numbers never include it.

## 2. Script

Run it in PowerShell while the app is open. It measures a **release** build, either `src-tauri\target\release\aidp.exe` or the installed app (`%LOCALAPPDATA%\A.I.D.P\aidp.exe`), so a dev build that is still running cannot be picked up by mistake. It skips `ollama.exe` and everything under it: when the app starts Ollama, Ollama becomes its child process, but its memory is not the app's.

```powershell
$app = Get-Process aidp -ErrorAction Stop | Where-Object { $_.Path -like '*\target\release\aidp.exe' -or $_.Path -like '*\AppData\Local\A.I.D.P\aidp.exe' } | Select-Object -First 1
$all = Get-CimInstance Win32_Process
$ids = @($app.Id); $i = 0
while ($i -lt $ids.Count) { $ids += @($all | Where-Object { $_.ParentProcessId -eq $ids[$i] -and $_.Name -ne 'ollama.exe' } | ForEach-Object ProcessId); $i++ }
$p = Get-Process -Id $ids -ErrorAction SilentlyContinue
$perf = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | Where-Object { $ids -contains [int]$_.IDProcess }
"{0:N0} MB Task Manager memory, {1:N0} MB private, {2:N0} MB working set, {3} processes" -f (($perf | Measure-Object WorkingSetPrivate -Sum).Sum / 1MB), (($p | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB), (($p | Measure-Object WorkingSet64 -Sum).Sum / 1MB), $p.Count
```
**With an outside tool server running,** the server's processes are children of `aidp.exe` too, and the script counts them. List them apart, as Ollama's are: take only `aidp.exe` and its `msedgewebview2.exe` children as the app. And when the installed app is open as well, pick the process by its path, or the script measures whichever comes first.


## 3. What to measure

1. **Idle:** start the release build, stay on the Chat screen, open no folder, wait about 15 seconds. Target: under 150 MB.
2. **Workspace:** open a git project, open three files in tabs, let one AI reply finish (with the file and selection chips attached), then measure. Record the project's file count (`git ls-files | Measure-Object`).
3. Record all three columns in the milestone's phase doc. A new budget is the measured Task Manager memory plus about 25%, set with the human's OK.

## 4. Results so far

| Date | Build | Idle | Workspace | Budget |
| --- | --- | --- | --- | --- |
| 2026-10-30 (M3) | release, Windows 11 | 127 MB | 155 MB (this repo, 510 files) | 200 MB |
| 2026-10-31 (M6) | installed 0.1.0-rc.1, Windows 11 | 127 MB (126–143 over 96 s) | 189 MB (a 126-file project); 192 MB with the terminal open, its PowerShell (25 MB) included; 223–225 MB after a local-model reply with the terminal open, 197–199 MB without the shell | 200 MB |
| 2026-10-31 (M6) | installed 0.1.0-rc.2, Windows 11, window maximized 1920×1080 | 128–129 MB (six readings over 80 s) | 151–169 MB (same project, three tabs, one AI reply); 246 MB with the terminal open (shell 26 MB, page 94, GPU process 85), 205 MB after closing it; after a local-model reply with the terminal open: **557 MB peak while streaming** (page 292, GPU process 197), 273 MB for the next 2 minutes, then 183 MB (160 without the shell; page 65, GPU process 54) from 5 minutes after the reply | 200 MB |
| 2026-12-27 (M6) | release 0.1.0-rc.21, Windows 11, Dark, window 1024×640, debugging port open | 128–136 MB; 132–136 MB with an outside tool server added, not started | three files open, one agent reply, the Browser checks server running: 174–203 MB for 2 minutes, 174 MB, then **159 MB** from 4 minutes on (TypeScript worker stopped); 178 MB in Glass with the terminal open. Apart: the server 263 MB (node 107, Chromium 150, cmd 6) | 200 MB |

The 223–225 MB reading came from streaming: every chunk rendered every earlier message again, so the page's memory jumped during a long reply, and every reply stayed on the page. Fixed after rc.1 (memoized message rows, then a virtualized message list).

rc.2's local-model reply was `qwen2.5-coder:1.5b`, 1,444 tokens, 6,911 characters with 2 code blocks, recorded every 8 seconds (`sample-ram` loop over the same process tree). Before it, with the terminal open: 230–243 MB, page 72 MB. The page rose with the reply (94, 109, 167, then 292 MB), stayed at 112 MB for about 2 minutes, then fell to 65 MB between 22:45:40 and 22:48:50 with no input from us (the GPU process fell from 94 to 54 MB at the same time). So a reading taken right after a reply overstates the memory at rest; take readings for 5 minutes. The rc.1 reading of 223–225 MB was taken right after its reply. The human accepted the peak for 0.1.0 (2026-10-31). It is not yet explained; the likely cause is that the reply being written is parsed as Markdown and its code highlighted again on every token, so the work grows with the reply's length. The terminal costs about 47 MB (its shell 26 MB, the page about 21 MB). The GPU process stayed near 90 MB after the terminal closed.

With a local model loaded (2026-10-31): Ollama's server 89 MB and its model runner 3,177 MB for `llama3.1-tuned` (5.6 GB in all, 3.1 GB of it on the GPU, context 8,192). These are Ollama's, listed apart, never the app's.
