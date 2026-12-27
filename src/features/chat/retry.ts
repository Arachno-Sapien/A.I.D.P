// Retry with: a failed reply carried on by another model, with what the first one did.

import type { ChatInput_Deserialize } from "../../lib/bindings";
import type { MessagePart, ToolStep, UiMessage } from "./store";

/** The message that asks the next model to carry on. */
export const CARRY_ON =
  "Carry on from where that stopped and finish the task. Don't redo steps that are done; if you're unsure whether one worked, check first.";

const MAX_TEXT = 4_000;
const MAX_STEPS = 60;

function cut(text: string, max: number): string {
  return text.length > max ? `${text.slice(0, max)}…` : text;
}

/** One line for a step, with how it ended. */
export function stepLine(step: ToolStep): string | null {
  const a = step.action;
  const what = (() => {
    switch (a.tool) {
      case "listFiles":
        return `Listed the files in ${a.path || "the project folder"}`;
      case "readFile":
        return `Read ${a.path}`;
      case "search":
        return `Searched for "${a.query}"`;
      case "editFile":
        return `Edited ${a.path}`;
      case "createFile":
        return `Created ${a.path}`;
      case "runCommand":
        return `Ran \`${a.command}\``;
      case "startServer":
        return `Started \`${a.command}\``;
      case "serverOutput":
        return `Read the output of server ${a.server}`;
      case "stopServer":
        return `Stopped server ${a.server}`;
      case "mcpTool":
        return `Called ${a.server}: ${a.name}`;
      case "addServer":
        return `Asked to add the outside tool ${a.name}`;
      case "allowCommand":
        return `Asked to always allow \`${a.command}\``;
      // Not the model's own steps.
      case "mcpStart":
      case "invalid":
        return null;
    }
  })();
  if (!what) return null;
  const o = step.outcome;
  const how = !o
    ? "didn't finish"
    : o.status === "command"
      ? o.timedOut
        ? "timed out"
        : `exit code ${o.exitCode ?? "unknown"}`
      : o.status === "server"
        ? `running as server ${o.server}`
        : o.status === "declined"
          ? "the user declined it"
          : o.status === "error"
            ? `failed: ${cut(o.message, 200)}`
            : o.status === "stopped"
              ? "didn't finish"
              : "done";
  return `- ${what} (${how})`;
}

/**
 * What the failed attempt did and wrote, for the next model; `null` when it did
 * nothing, so the request is simply asked again.
 */
export function attemptSummary(failed: UiMessage, why: string): string | null {
  const steps = (failed.parts ?? [])
    .filter((p): p is Extract<MessagePart, { kind: "step" }> => p.kind === "step")
    .map((p) => stepLine(p.step))
    .filter((line): line is string => line !== null);
  const text = failed.text.trim();
  if (steps.length === 0 && text === "") return null;

  const who = failed.modelName ?? "another model";
  const ended =
    failed.error?.kind === "stepLimit"
      ? `used up its ${failed.error.steps} steps for one message.`
      : `stopped with an error: ${why}`;
  let summary = `${who} started on this and ${ended}`;
  if (steps.length > 0) {
    const shown = steps.slice(-MAX_STEPS);
    const left = steps.length - shown.length;
    summary += `\n\nWhat it did${left > 0 ? ` (the last ${shown.length} of ${steps.length} steps)` : ""}:\n${shown.join("\n")}`;
  }
  if (text !== "") {
    summary += `\n\nWhat it wrote:\n${cut(text, MAX_TEXT)}`;
  }
  return summary;
}

function size(m: ChatInput_Deserialize): number {
  return m.content.length;
}

/**
 * Leaves out the oldest messages until the rest fit about half of `contextTokens`
 * (four characters a token), so the model has room to work. The system message and
 * the last `keep` messages always stay. Unknown context: unchanged.
 */
export function fitHistory(
  history: ChatInput_Deserialize[],
  contextTokens?: number | null,
  keep = 3,
): ChatInput_Deserialize[] {
  if (!contextTokens) return history;
  const budget = contextTokens * 2;
  const system = history[0]?.role === "system" ? [history[0]] : [];
  let rest = history.slice(system.length);
  let total = history.reduce((sum, m) => sum + size(m), 0);
  while (total > budget && rest.length > keep) {
    total -= size(rest[0]);
    rest = rest.slice(1);
  }
  // A conversation starts with the user.
  while (rest.length > keep && rest[0].role !== "user") {
    rest = rest.slice(1);
  }
  return [...system, ...rest];
}
