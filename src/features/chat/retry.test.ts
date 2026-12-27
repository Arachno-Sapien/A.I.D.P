import { describe, expect, it } from "vitest";
import { attemptSummary, fitHistory } from "./retry";
import type { UiMessage } from "./store";

const failed = (over: Partial<UiMessage>): UiMessage => ({
  id: "a",
  role: "assistant",
  text: "",
  status: "error",
  modelName: "Model A",
  ...over,
});

describe("attemptSummary", () => {
  it("says what the failed model did, how each step ended, and what it wrote", () => {
    const s = attemptSummary(
      failed({
        text: "Setting up the site.",
        parts: [
          { kind: "step", step: { id: 1, action: { tool: "mcpStart", server: "browser" }, needsAnswer: false, outcome: { status: "ok", summary: "3 tools" } } },
          { kind: "step", step: { id: 2, action: { tool: "createFile", path: "site/index.html", text: "x" }, needsAnswer: false, outcome: { status: "ok", summary: "created" } } },
          { kind: "step", step: { id: 3, action: { tool: "runCommand", command: "npm test", folder: "C:/p" }, needsAnswer: false, outcome: { status: "command", exitCode: 1, output: "", timedOut: false } } },
          { kind: "step", step: { id: 4, action: { tool: "runCommand", command: "del x", folder: "C:/p" }, needsAnswer: true, outcome: { status: "declined" } } },
          { kind: "step", step: { id: 5, action: { tool: "readFile", path: "a.ts" }, needsAnswer: false } },
        ],
      }),
      "The provider is rate limiting you.",
    )!;
    expect(s).toContain("Model A started on this and stopped with an error: The provider is rate limiting you.");
    expect(s).toContain("- Created site/index.html (done)");
    expect(s).toContain("- Ran `npm test` (exit code 1)");
    expect(s).toContain("- Ran `del x` (the user declined it)");
    expect(s).toContain("- Read a.ts (didn't finish)");
    expect(s).not.toContain("browser");
    expect(s).toContain("What it wrote:\nSetting up the site.");
  });

  it("says so when the model ran out of steps, which is no error", () => {
    const s = attemptSummary(failed({ text: "Half way.", error: { kind: "stepLimit", steps: 200 } }), "x")!;
    expect(s).toContain("Model A started on this and used up its 200 steps for one message.");
    expect(s).not.toContain("error");
  });

  it("is nothing when the failed model did nothing", () => {
    expect(attemptSummary(failed({}), "x")).toBeNull();
    expect(attemptSummary(failed({ text: "  ", parts: [] }), "x")).toBeNull();
  });

  it("keeps the last steps of a long task", () => {
    const parts = Array.from({ length: 70 }, (_, i) => ({
      kind: "step" as const,
      step: { id: i, action: { tool: "readFile" as const, path: `f${i}` }, needsAnswer: false, outcome: { status: "ok" as const, summary: "" } },
    }));
    const s = attemptSummary(failed({ parts }), "x")!;
    expect(s).toContain("(the last 60 of 70 steps)");
    expect(s).toContain("Read f69");
    expect(s).not.toContain("Read f9 ");
  });
});

describe("fitHistory", () => {
  const m = (role: "user" | "assistant" | "system", n: number) => ({ role, content: "x".repeat(n) });

  it("leaves out the oldest messages until the rest fit, keeping the system message and the last ones", () => {
    const history = [m("system", 10), m("user", 400), m("assistant", 400), m("user", 400), m("assistant", 100), m("user", 100)];
    // 100 tokens: about 200 characters.
    const fitted = fitHistory(history, 100);
    expect(fitted.map((x) => x.role)).toEqual(["system", "user", "assistant", "user"]);
    expect(fitted[1]).toBe(history[3]);
  });

  it("starts what it keeps with the user", () => {
    const history = [m("user", 400), m("assistant", 400), m("user", 10), m("assistant", 10), m("user", 10), m("assistant", 10), m("user", 10)];
    expect(fitHistory(history, 50)[0].role).toBe("user");
  });

  it("is unchanged for an unknown context, or one that fits", () => {
    const history = [m("user", 400), m("assistant", 400), m("user", 400)];
    expect(fitHistory(history, null)).toBe(history);
    expect(fitHistory(history, 100_000)).toEqual(history);
  });
});
