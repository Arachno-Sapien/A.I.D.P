# 0036 · Hyper Mode

Date: 2026-12-10 · Status: accepted (the human chose "Whole PC")

## Context

The human asked for what Antigravity does: the AI runs commands, installs things and finishes a task by itself, in Chat too, as "Hyper Mode". The Workspace agent had most of it, but a command was stopped after 2 minutes (too short for an install), a task ended after 25 steps, "Run commands without asking" turned itself off after every task, and Chat had no tools.

Nothing has ever kept a command inside the folder: the folder is only where it starts. Without approvals, a page or file the model reads could therefore steer it into harming anything the user's account can reach. Antigravity's automatic mode runs commands in a sandbox; this app has none.

## Options

1. **Whole PC.** Commands run as the user, anywhere. Can install software. Risky commands still ask, by a list of names that can't be complete.
2. **One folder.** Needs a sandbox built first (different on each OS), and could not install Windows programs.

## Choice

Option 1. One **Hyper Mode** switch, in Chat and in the Workspace AI panel. Off at every start, asks before it turns on, stays on until it is turned off, the app closes or (in Workspace) the folder changes.

- **Same agent, same loop** (`tools/agent.rs`), with `options.hyper`. Commands, servers, edits and new files run without asking and show on cards. Stop ends the run.
- **Chat works from the home folder.** File tools stay inside it (in Workspace: inside the opened folder); commands can reach the rest. Chat's `run_agent` is refused without Hyper Mode.
- **Longer limits:** 30 minutes a command, 200 steps. The oldest tool steps are left out of what the model gets once they pass half its context, and a rate limit is waited out (up to 5 times in a row).
- **What still asks** (`tools/risky.rs`), always, with no Always allow:
  - commands that name something that deletes, ends programs, changes disks, accounts, the registry, services or scheduled tasks, asks for administrator rights, runs hidden or downloaded code, sends data out, publishes, or touches a secret-looking file;
  - edits and new files in a dot folder, `AppData` or `Library` in the home folder, where startup programs, shell profiles and keys live.
- **Outside tools are unchanged:** each server keeps its own Run without asking setting (decision 0029). The model can ask to add one since decision 0037.
- Characters that would make a card read differently from what runs are still refused, as are secret files and `.git` in the file tools.

## Why

Installing software and managing files is what was asked for, and no folder-only mode can do it. The list of risky commands is a seat belt for mistakes and simple attacks, not a sandbox: a script the model writes and then runs is not read. The switch says so before it turns on.

## Limits

- Chat has no review of changed files, so no undo.
- A server started in Chat is stopped from its card; changing the Workspace folder stops it too, like every server.
- A Windows administrator prompt (UAC) still needs the user's click.
- A program started by `run_command` ends with it. On Windows the model is told to open files and apps through `explorer`.

## Consequences

- 2027-01-02: more commands ask: `git checkout`, `git stash drop` and `clear`, `git branch -D`, `diskutil`, downloads piped into zsh or Python, and uninstalls.
