// A chat as one Markdown file (decision 0047): the words, model and file names, and
// one line per tool step, never tool output or files.

import { commands, type Conversation } from "../../lib/bindings";
import { appErrorText } from "./appErrorText";
import { fromStored } from "./persist";
import { stepLine } from "./retry";
import type { UiMessage } from "./store";

/** A message's words and tool steps as Markdown blocks. */
function blocks(m: UiMessage): string[] {
  const out: string[] = [];
  if (m.role === "assistant" && m.parts && m.parts.length > 0) {
    // Steps in a row make one list.
    let steps: string[] = [];
    for (const part of m.parts) {
      if (part.kind === "step") {
        const line = stepLine(part.step);
        if (line) steps.push(line);
        continue;
      }
      if (steps.length > 0) out.push(steps.join("\n"));
      steps = [];
      out.push(part.text.trim());
    }
    out.push(steps.join("\n"));
  } else {
    out.push(m.text.trim());
  }
  if (m.attachments?.length) {
    out.push(`Attached: ${m.attachments.map((a) => a.name).join(", ")}`);
  }
  return out.filter((block) => block !== "");
}

export function toMarkdown(title: string, messages: UiMessage[]): string {
  const out = [`# ${title}`];
  for (const m of messages) {
    const body = blocks(m);
    if (body.length > 0) {
      out.push(`## ${m.role === "user" ? "You" : (m.modelName ?? "Assistant")}`, ...body);
    }
  }
  return `${out.join("\n\n")}\n`;
}

/** Saves a chat where the user says; why it couldn't, or `null` (also when cancelled). */
export async function exportChat(chat: Conversation): Promise<string | null> {
  const loaded = await commands.loadMessages(chat.id);
  if (loaded.status === "error") return appErrorText(loaded.error);
  const markdown = toMarkdown(chat.title, loaded.data.map(fromStored));
  const saved = await commands.exportChat(chat.title, markdown);
  return saved.status === "error" ? appErrorText(saved.error) : null;
}
