# 0043 · Windows doesn't pick up programs from the open folder

Date: 2026-12-22 · Status: accepted (the human: "Fix the hole")

## Context

On Windows, `cmd.exe` looks for a program in the current folder before PATH. The agent's commands run in the opened folder, so a folder with its own `git.cmd` ran it when the user approved, or had always allowed, a plain `git status`. The approval card showed the right command and something else ran. Reproduced 2026-12-22, for approved commands and for Codex started from an npm script (decision 0042). It was there since M4.

macOS and Linux don't do this: `sh` runs a program of the folder only as `./name`.

## Options

1. **Set `NoDefaultCurrentDirectoryInExePath=1` for what the app starts (chosen).** Windows' own switch for this; `cmd.exe` then uses PATH only, as `sh` and PowerShell do.
2. **Look the program up and warn when the folder holds one of that name.** Rejected: it means parsing `cmd.exe` command lines, which can't be done reliably (`&&`, `for`, variables).
3. **Say the full path on the card.** Rejected for the same reason.

## Choice

- `shell_command` (`tools/command.rs`) sets it, so it covers approved commands, servers the agent starts and outside tool servers. Coding agents opened with **Open in…** get it in `harness.rs`.
- A program or script of the folder itself runs by its path: `.\gradlew build`. The tool description and Hyper Mode's instructions tell the model.
- An always-allowed bare `gradlew build` now fails with cmd's "is not recognized" message, and `.\gradlew build` asks once more. That is right: it is a different command.

## Limits

- Programs started by the command inherit it. A `package.json` script such as `cd android && gradlew build` needs `.\gradlew` there too.
- It covers how a program is found, not what a trusted program does with the folder: `npm test` still runs the folder's own scripts, and other tools read their settings from the folder.
