# 2026-12-04 · M6 · website deploy and docs
Agent: Claude Code (Haiku 5.5)
Task: Deploy the landing page and update docs that mention it
Changed: README.md (website link under the tagline), .ai/memory/known-issues.md (site location entry)
Decisions: Website lives in its own repo, deployed on Cloudflare Pages (static, no build step). Not in app/.
Problems: .claude/skills/unlazy was a Windows junction to the old path, so git showed 37 deleted files. Replaced with a real copy of .agents/skills/unlazy.
Tests: none; docs only. Gate not run.
Next: Stale top-level `A.I.D.P/site/` copy can be deleted once the separate repo is the source of truth (not done; needs the user's OK).
