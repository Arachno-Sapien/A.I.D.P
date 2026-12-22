# 0044 · The user's own coding agent in Open in…

Date: 2026-12-22 · Status: accepted (the human: "users can bring their own harnesses right?", then "Add it next")

## Context

**Open in…** (decision 0042) starts Claude Code, Codex or OpenCode on a local model. People use others (Aider, Goose, Qwen Code, their own scripts), and `ollama launch` either doesn't know them or edits their main config file.

## Options

1. **The user saves a name and a command in Settings (chosen).** It works with any program that takes the server's address from a variable or the command line, and A.I.D.P touches none of its files.
2. **More of `ollama launch`'s list.** Rejected: it rewrites the user's config for most of them, and it would still be a closed list.
3. **A setup form per program (address, API kind, model field).** Rejected: a command line already says all of it.

## Choice

- Settings → **Coding agents**: a name and a command with `{model}` where the model's name goes, for example `aider --model ollama_chat/{model}`. `{model}` is required: without it the program would run on its own default model, perhaps a cloud one, while the tab names the local one.
- It appears in **Open in…** after the built-in ones and works the same way: the long-context copy of the model, a tab of its own in the open folder, and a line above it. That line says it has its own rules and may not ask before it acts, because some agents (Aider) edit files without asking.
- A.I.D.P sets the usual variables to this computer's Ollama: `OPENAI_BASE_URL`, `OPENAI_API_BASE`, `ANTHROPIC_BASE_URL`, `OLLAMA_HOST`, `OLLAMA_API_BASE`, and a placeholder in place of `OPENAI_API_KEY`, `ANTHROPIC_AUTH_TOKEN` and `ANTHROPIC_API_KEY`, so a real key in the user's environment isn't used.
- The command runs through the system's shell (`cmd.exe` on Windows, `sh` elsewhere). On Windows it goes in a variable (`cmd /D /C call %AIDP_COMMAND%`), because the terminal library would escape its quotes in a way `cmd.exe` doesn't read. `call` makes `%VARIABLES%` work in the first command of the line (not after `&&`); it also doubles a `^` inside quotes, which such commands hardly use.
- Closing an agent's tab first ends everything it started (`taskkill /T` on Windows). Closing the terminal alone isn't enough there: a program still starting up misses the message and hangs, unseen (seen 2026-12-22 with Node). The user's own shell keeps the old way, so a window opened from it stays.
- Saved as JSON in the `settings` table: a short list only the user edits needs no table of its own.

## Security

The command is the user's own, typed in Settings and shown there. The UI starts one by its saved name and never sends a command to run. The model has no tool to add, change or start one. The model's name is checked before it goes in the command (letters, digits and `. _ : / -` only), so it can't add to it. Programs planted in the open folder aren't picked up by a plain name (decision 0043). It is saved as plain text, and Settings says not to put keys in it.
