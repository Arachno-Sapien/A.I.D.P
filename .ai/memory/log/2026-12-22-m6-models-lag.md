# 2026-12-22 · M6 · LM Studio and Jan cards appeared late
Agent: Claude Code (Opus 5.6)
Task: the human's "there's a slight delay/lag before LMStudio & Jan's sections appear", then "Fix it"
Cause: with their servers off, each look waited for its full 1.5 s limit (Windows needs 2 s to refuse a closed local port), and the result was forgotten on leaving the screen.
Changed: `connections.rs` (`LOCAL_CONNECT`, 300 ms), models `store.ts` (`detectLocal`, `foundServers`, `stoppedApps`), `ModelsScreen.tsx`, `App.tsx` (looks at start), tests. Branch `m6-models-lag`.
Measured with the app's own code: 1,513 ms before, about 310 ms after.
Tests: gate green on Windows (rust 508, vitest 509).
Not checked: by eye in the running app.
Next: goes out with the next release.
