# 0047 · Editing a message, trying again, and exporting a chat

Date: 2026-12-22 · Status: accepted (the same request as 0046)

## Context

Chat could only go forward. A typo or a poor answer meant writing the message again below it, with the old one still in the model's context. There was no way to copy a whole reply or to keep a chat outside the app. design.md left the export format open.

## Choice

- **Copy** on every message, in Chat and in the Workspace.
- **Edit** on the user's messages in Chat: the text opens in place, and sending it removes that message and everything after it, then sends the new one with the same files. The box says so when later messages would go.
- **Try again** on Chat's last reply: the reply is removed and the same message goes to the model now picked. Not on a Hyper Mode reply, also after a restart: running a whole task again could repeat what it did.
- No branches. A tree of versions needs its own storage and interface; most people want the corrected chat.
- **Export** on a chat in the list: one Markdown file, through the system's save dialog. Markdown because people can read it and every tool can open it. It holds the messages, model names, file names and one line per tool step, not tool output or files. The line of a failed step has its error message, cut to 200 characters.

## Security

Rust opens the save dialog and writes the file; the UI never gets a path (workspace rule 2). The file name comes from the chat's title, so Rust keeps only what every system takes in a name. Removing messages is limited to the chat they are in, and happens in the database first; if that fails, nothing changes.
