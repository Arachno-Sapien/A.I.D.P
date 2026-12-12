# 2026-12-12 · M6 · Retry with another model
Agent: Claude Code (Opus 5.5)
Task: the human's shared claude.ai note: "Retry with: [drop-down menu of models]" near a failed reply, passing history, partial output and steps, trimmed for a smaller context
Changed: `features/chat/store.ts` (`retry`, `historyOf`, `run`), `retry.ts` and `RetryWith.tsx` (new), `MessageList.tsx`, `persist.ts`, `ChatScreen.tsx`, `AiPanel.tsx`, docs. Branch `m6-retry-with`, on `m6-online-tools`; not pushed.
Decisions: 0040. Frontend only, no Rust change.
Problems: the menu's first choice was fixed before the model list loaded, so it defaulted to the failed model; it now follows the list until the user picks.
Tests: gate green (vitest 465). New: 5 retry.ts, 5 store, 2 MessageList.
Live (dev app, `com.aidp.hypertest`, a fake provider on 127.0.0.1:8765 answering 429 for one model): the error showed Retry with; Retry with the working model got the original question and the picker followed. No keychain entry was written (keyless provider).
Not checked: a real provider limit, a Workspace task handed over mid-way with real steps.
Next: release with online servers as rc.16 when the human says so.
