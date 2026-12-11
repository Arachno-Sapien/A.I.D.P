# 2026-12-12 · M6 · online MCP servers
Agent: Claude Code (Opus 5.5)
Task: the human's "Yes, build it": connect online MCP services (TinyFish, GitHub, Figma and others)
Changed: `mcp/online.rs` and `mcp/oauth.rs` (new), `mcp/hub.rs`, `mcp/mod.rs`, `secrets.rs`, `commands/mcp.rs`, `tools/agent.rs`, `OnlineSignIn.tsx` (new), `OutsideTools.tsx`, docs. Branch `m6-online-tools`, not pushed or merged. Also published rc.15.
Decisions: 0039. Outside tool rules 5 and 6 amended. getrandom is now a direct dependency.
Problems: Figma's online server refuses to register A.I.D.P (403), so its button uses Figma's desktop app (untested). The test app shares the real keychain (known-issues).
Tests: gate green. New: 13 in `tests/online.rs` (plus 2 live, ignored), 1 agent, 1 + 1 keychain, 5 oauth, 6 Settings.
Live: Context7 connected and answered, through the hub and through Hyper Mode in the dev app; TinyFish, Notion, Linear, Sentry and Supabase reach their sign-in page (no browser opened); GitHub refused a made-up token, which Sign out wiped; a 4,500-character secret survived the Windows keychain.
Not checked: finishing a browser sign-in with a real account, a real GitHub token, macOS and Linux keychains.
Next: the human signs in to a real service and decides on merging.
