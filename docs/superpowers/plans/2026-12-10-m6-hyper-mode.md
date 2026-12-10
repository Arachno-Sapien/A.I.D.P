# Hyper Mode Implementation Plan

**Goal:** one switch, in Chat and in Workspace, that lets the agent run commands, install software and finish a task without asking.

**Architecture:** the existing agent loop with `options.hyper`. Chat calls the same `run_agent`, from the home folder. A name-based check (`tools/risky.rs`) keeps the riskiest steps asking.

**Spec:** `docs/decisions/0036-hyper-mode.md`

## Global constraints

- No new dependency, plugin or capability. No `unwrap()`/`expect()` outside tests. `bindings.ts` is regenerated, not edited.
- Hyper Mode is off at every start and asks before it turns on. Stop always ends a run.
- Normal agent runs keep every limit and approval they have.

## Review focus

- A risky command spelled to dodge the list (`r^m`, `DEL/q`, a full path to `shutdown.exe`): asks.
- `run_agent` from Chat without Hyper Mode: refused.
- An edit under a dot folder or `AppData` in the home folder: asks, in Chat too (no editor there).
- A run long enough to fill the context: oldest steps dropped, whole rounds only.
- A Stop button on a card from an earlier app start: never stops another server that has the same number.

## Tasks

- [x] **1. Risk check.** `tools/risky.rs`: `command(&str) -> bool`, `path(root, rel, home) -> bool`. Table tests of what asks and what doesn't.
- [x] **2. Agent core.** `AgentOptions.hyper`, `AgentRun.hyper: Option<Hyper { home, history_limit }>`, 200 steps, 30 minutes a command, `hyper_system`, `trim_rounds`, rate-limit wait. Tests in `tests/agent.rs`: a command and an edit run without asking; a risky command asks and Deny stops it; step 26 still runs.
- [x] **3. Command.** `run_agent` takes `surface`; Chat starts in the home folder and needs Hyper Mode. Regenerate bindings.
- [x] **4. Chat store and cards.** `hyper` in the chat store, sent with `runAgent`; `ToolStepView` works in Chat (edits answered on the card, server Stop, no Always allow).
- [x] **5. Switch.** `HyperToggle` in both screens, with its confirmation. In Workspace it replaces the Agent, Review at end and Run commands switches while it is on.
- [x] **6. Gate, security review, live check, docs.**
