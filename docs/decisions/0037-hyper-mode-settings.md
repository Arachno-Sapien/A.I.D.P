# 0037 · The model can ask to change settings in Hyper Mode

Date: 2026-12-11 · Status: accepted (the human chose "Yes, build it", with one click per addition)

## Context

The human wanted to say "add a helpful MCP tool" or "let this command run without asking" and have the model do it. The outside tool rules said a model can't add a server. Both settings outlast Hyper Mode: an added server is a program that starts again in later tasks, and an allowed command runs unasked in its folder for good. A page or file the model reads could ask for either.

A.I.D.P's settings are also an ordinary file (`aidp.db`) that a Hyper Mode command could edit without being asked.

## Options

1. **The model asks, the user clicks once each time.**
2. No click, like other Hyper Mode steps. A planted server could go unnoticed and stay.
3. Keep it in Settings only.

## Choice

Option 1. Two tools, offered only in Hyper Mode, whose card always waits:

- **`add_mcp_server`** (name, command). On **Add** it is saved and started, and its tools are offered from the model's next step. One that doesn't start is removed again. Its own calls still ask: only the user turns on Run without asking (decision 0029). A name that is taken, even by a server that is off, is refused without asking, so the model can't change or turn on an existing one.
- **`allow_command`** (command, folder; the folder commands start in if left out). Saved as if the user had pressed Always allow there (decision 0030).

The card shows exactly what is saved; hidden characters are refused, as for commands. A command that names A.I.D.P's data folder or database now asks (`tools/risky.rs`).

## Why

One click is little for something done rarely, and it is the only point where the user sees what will stay after Hyper Mode is off.

## Limits

- The check for the settings file goes by name, like every risky command check: a script the model writes is not read. A server planted that way would still show as "Start outside tools" in the next task.
- No tool removes or changes a server: that stays in Settings.
