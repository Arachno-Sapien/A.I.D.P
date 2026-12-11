# 0038 · Always allow a command in any folder

Date: 2026-12-11 · Status: accepted (the human's "add the Any folder option")

## Context

Always allow (decision 0030) remembers an exact command for one folder, because the same command does different things in different folders: `npm test` runs whatever that folder's `package.json` says. For a command that doesn't depend on the project (`git status`), that means approving it again in every folder.

## Choice

An **Any folder** choice beside Always allow on the Run card, and on each command listed in Settings. Both ask first, saying that it covers downloaded projects and that a command running a project's own scripts does whatever that project says.

- Stored in the same table with the folder `*`, which no path can be, so no migration. A command is allowed if its folder's entry or the `*` entry matches exactly.
- A command that looks risky (`tools/risky.rs`) is refused for any folder; it can still be allowed in one folder.
- In Settings, moving a command to any folder removes the entry it was made from.
- In Hyper Mode the model can ask for it too (`allow_command` with `*`), on a card that says "any folder" (decision 0037).
- Still ignored while Review at end is on.

## Why not refuse commands that run project scripts

There is no reliable way to tell them apart (`npm test`, `make`, `cargo test`, `./run`), and the user may want it for their own projects. The question before saving says what it means.
