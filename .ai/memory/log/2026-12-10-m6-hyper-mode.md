# 2026-12-10 · M6 · Hyper Mode
Agent: Claude Code (Opus 5.5)
Task: the human's "functionality like how Antigravity has ... Hyper Mode", then "Whole PC" (decision 0036)
Changed: `tools/risky.rs` (new), `tools/agent.rs`, `tools/mod.rs`, `commands/chat.rs` (`run_agent` takes `surface`), `features/chat/HyperToggle.tsx` (new), chat store, `ChatScreen`, `MessageList`, `AiPanel`, `ToolStepView`, docs. Branch `m6-hyper-mode`, not pushed or merged.
Decisions: 0036. Outside tools keep their own Run without asking setting. Chat works from the home folder and has no undo.
Problems:
- qwen3-vl:4b said it deleted a file without calling a tool on a second message (history holds only the reply's text). The prompt now says only tool calls change anything; it then called the tool.
- An edit in a workspace under `AppData` asks every time (risky path rule). As designed.
Tests: gate green. New: 3 risk-check, 5 agent, 1 prompt/limits (Rust); 5 Chat, 1 AI panel, 1 server card (Vitest).
Live (dev app, separate identifier `com.aidp.hypertest`, qwen3-vl:4b on Ollama, driven over WebView2's debugging port): Chat wrote a file and ran a command without asking; `del` asked and Deny kept the file; Stop ended `ping -n 90` at once; a server started from Chat answered, and Stop server ended it; Workspace edited, ran and showed the review card; the switch was off after a restart.
Not checked: a cloud model, a real program install (winget, administrator prompt), a very long task, macOS and Linux, light themes.
Next: the human tries it and decides on merging `m6-hyper-mode` into main.
