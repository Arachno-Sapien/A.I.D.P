import { describe, expect, it, vi } from "vitest";

vi.mock("../../lib/bindings", () => ({ commands: {} }));
vi.mock("@tauri-apps/api/core", () => ({ Channel: class {} }));

import { toMarkdown } from "./exportChat";
import type { UiMessage } from "./store";

const file = (name: string) => ({
  id: name, name, mime: "text/plain", size: 1, kind: "text" as const, warning: null,
});

describe("toMarkdown", () => {
  it("writes the words, model names, file names and one line per tool step", () => {
    const messages: UiMessage[] = [
      {
        id: "1", role: "user", text: "Fix it", content: "File secret.ts:\nnot exported", status: "complete",
        attachments: [file("a.png"), file("b.pdf")],
      },
      {
        id: "2", role: "assistant", text: "Looking.Done.", status: "stopped", modelName: "Model 1",
        parts: [
          { kind: "text", text: "Looking." },
          {
            kind: "step",
            step: {
              id: 1, needsAnswer: true,
              action: { tool: "runCommand", command: "npm test", folder: "/p" },
              outcome: { status: "command", exitCode: 0, output: "OUTPUT", timedOut: false },
            },
          },
          {
            kind: "step",
            step: {
              id: 2, needsAnswer: false,
              action: { tool: "readFile", path: "a.ts" },
              outcome: { status: "ok", summary: "OUTPUT" },
            },
          },
          { kind: "text", text: "Done." },
        ],
      },
      { id: "3", role: "user", text: "", status: "complete", attachments: [file("c.txt")] },
      // Nothing was written: left out.
      { id: "4", role: "assistant", text: "", status: "error", modelName: "Model 2" },
      { id: "5", role: "assistant", text: "Plain.", status: "complete" },
    ];

    expect(toMarkdown("My chat", messages)).toBe(
      [
        "# My chat",
        "## You",
        "Fix it",
        "Attached: a.png, b.pdf",
        "## Model 1",
        "Looking.",
        "- Ran `npm test` (exit code 0)\n- Read a.ts (done)",
        "Done.",
        "## You",
        "Attached: c.txt",
        "## Assistant",
        "Plain.",
      ].join("\n\n") + "\n",
    );
  });
});
