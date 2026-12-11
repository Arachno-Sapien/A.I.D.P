import { memo, useState } from "react";
import { commands, type ToolAction } from "../../lib/bindings";
import { appErrorText } from "../chat/appErrorText";
import type { ToolStep } from "../chat/store";
import { ANY_FOLDER, ANY_FOLDER_RISK, AnyFolderDialog } from "./AnyFolderDialog";
import { useWorkspaceStore } from "./store";

export interface ToolStepViewProps {
  step: ToolStep;
  onAnswer?: (id: number, approve: boolean) => void;
  /** In Chat there is no editor and no terminal panel: the card does it all. */
  inChat?: boolean;
}

function stepLabel(action: ToolAction, inChat: boolean): string {
  switch (action.tool) {
    case "listFiles":
      return `List files in ${action.path || (inChat ? "your home folder" : "the project")}`;
    case "readFile":
      return `Read ${action.path}`;
    case "search":
      return `Search "${action.query}"`;
    case "editFile":
      return `Edit ${action.path}`;
    case "createFile":
      return `Create ${action.path}`;
    case "runCommand":
      return `Run command`;
    case "startServer":
      return `Start server`;
    case "serverOutput":
      return `Read server ${action.server} output`;
    case "stopServer":
      return `Stop server ${action.server}`;
    case "mcpStart":
      return `Start outside tools: ${action.server}`;
    case "mcpTool":
      return `${action.server}: ${action.name}`;
    case "addServer":
      return `Add outside tool: ${action.name}`;
    case "allowCommand":
      return "Always allow a command";
    case "invalid":
      return `Unknown tool call ${action.name}`;
  }
}

/** Whether the step waits for the user to approve or decline it. */
export function awaitsAnswer(step: ToolStep): boolean {
  return step.needsAnswer && !step.answered && !step.outcome;
}

// Memoized: a Hyper Mode reply can hold hundreds of steps, and every streamed chunk
// renders its message again.
export const ToolStepView = memo(function ToolStepView({
  step,
  onAnswer,
  inChat = false,
}: ToolStepViewProps) {
  // The actions never change, so a step doesn't render with every store change.
  const { acceptProposal, rejectProposal } = useWorkspaceStore.getState();
  const [allowError, setAllowError] = useState<string | null>(null);
  const [askAnyFolder, setAskAnyFolder] = useState(false);
  const label = stepLabel(step.action, inChat);
  const isPending = !step.outcome;
  const showApproval = awaitsAnswer(step);
  const command =
    step.action.tool === "runCommand" || step.action.tool === "startServer"
      ? step.action.command
      : null;
  const runCard =
    step.action.tool === "runCommand"
      ? { subtitle: `in ${step.action.folder}`, body: step.action.command }
      : step.action.tool === "startServer"
        ? {
            subtitle: `in ${step.action.folder}. Keeps running${inChat ? "" : " in a terminal tab"} until you stop it.`,
            body: step.action.command,
          }
      : step.action.tool === "mcpTool"
        ? {
            subtitle: `Outside tool. This is sent to ${step.action.server}:`,
            body: step.action.arguments,
          }
        : step.action.tool === "addServer"
          ? {
              subtitle: /^https?:/i.test(step.action.command)
                ? "An online service, which gets what the agent sends it. You can remove it in Settings → Outside tools."
                : "A program that runs as you, now and whenever the agent needs it. You can remove it in Settings → Outside tools.",
              body: step.action.command,
            }
          : step.action.tool === "allowCommand"
            ? {
                subtitle: `Runs without asking from now on, also with Hyper Mode off, ${step.action.folder === ANY_FOLDER ? ANY_FOLDER_RISK : `in ${step.action.folder}.`} You can remove it in Settings.`,
                body: step.action.command,
              }
            : null;
  // The model asks to change A.I.D.P's own settings (decision 0037).
  const settingLabel =
    step.action.tool === "addServer"
      ? "Add"
      : step.action.tool === "allowCommand"
        ? "Always allow"
        : null;

  // Runs only once it is saved; otherwise Run and Deny stay up.
  const alwaysAllow = (cmd: string, anyFolder: boolean) => {
    setAllowError(null);
    void commands
      .allowCommand(cmd, anyFolder)
      .then((res) =>
        res.status === "ok" ? onAnswer?.(step.id, true) : setAllowError(appErrorText(res.error)),
      )
      .catch((e: unknown) => setAllowError(String(e)));
  };

  return (
    <div className="my-2 p-2.5 rounded-lg border border-neutral-800 bg-neutral-900/80 text-xs text-neutral-200">
      <div className="flex items-center justify-between font-mono font-medium text-neutral-300">
        <span>{label}</span>
        {isPending && (
          <span
            aria-label="Running"
            className="inline-block w-3.5 h-3.5 border-2 border-neutral-400 border-t-transparent rounded-full animate-spin ml-2 align-middle"
          />
        )}
      </div>

      {showApproval && step.hyper && step.action.tool !== "mcpTool" && !settingLabel && (
        <p className="mt-2 text-xs text-amber-300">
          Hyper Mode asks before this one: it may delete, send or change something that is
          hard to undo.
        </p>
      )}

      {/* The command or arguments stay after the answer, so history shows what ran. */}
      {runCard && (
        <div className="mt-2 space-y-2">
          <div className="text-xs text-neutral-400">{runCard.subtitle}</div>
          <pre className="p-2 rounded bg-neutral-950 font-mono text-xs text-neutral-200 overflow-x-auto whitespace-pre-wrap">
            {runCard.body}
          </pre>
          {showApproval && (
            <div className="flex flex-wrap items-center gap-2">
              <button
                type="button"
                onClick={() => onAnswer?.(step.id, true)}
                className="px-2.5 py-1 bg-green-600 hover:bg-green-500 text-white text-xs font-semibold rounded transition-colors cursor-pointer focus-visible:ring-1 focus-visible:ring-neutral-400 focus-visible:outline-none"
              >
                {settingLabel ?? "Run"}
              </button>
              <button
                type="button"
                onClick={() => onAnswer?.(step.id, false)}
                className="px-2.5 py-1 bg-neutral-700 hover:bg-neutral-600 text-neutral-200 text-xs font-semibold rounded transition-colors cursor-pointer focus-visible:ring-1 focus-visible:ring-neutral-400 focus-visible:outline-none"
              >
                Deny
              </button>
              {command !== null && !step.hyper && (
                <>
                  <button
                    type="button"
                    title="Run it now and from now on in this folder without asking (Settings lists these)"
                    onClick={() => alwaysAllow(command, false)}
                    className="px-2.5 py-1 bg-neutral-800 hover:bg-neutral-700 text-neutral-300 text-xs font-semibold rounded transition-colors cursor-pointer focus-visible:ring-1 focus-visible:ring-neutral-400 focus-visible:outline-none"
                  >
                    Always allow
                  </button>
                  <button
                    type="button"
                    aria-label="Always allow in any folder"
                    title="Run it now and from now on in any folder without asking (Settings lists these)"
                    onClick={() => setAskAnyFolder(true)}
                    className="px-2.5 py-1 bg-neutral-800 hover:bg-neutral-700 text-neutral-300 text-xs font-semibold rounded transition-colors cursor-pointer focus-visible:ring-1 focus-visible:ring-neutral-400 focus-visible:outline-none"
                  >
                    Any folder
                  </button>
                </>
              )}
            </div>
          )}
          {showApproval && askAnyFolder && command !== null && (
            <AnyFolderDialog
              command={command}
              onConfirm={() => {
                setAskAnyFolder(false);
                alwaysAllow(command, true);
              }}
              onCancel={() => setAskAnyFolder(false)}
            />
          )}
          {showApproval && allowError && (
            <p role="alert" className="text-xs text-red-400">
              Couldn&apos;t remember this command: {allowError}
            </p>
          )}
        </div>
      )}

      {showApproval &&
        (step.action.tool === "editFile" ||
          step.action.tool === "createFile") && (
          <div className="mt-2 space-y-2">
            {inChat ? (
              <pre className="max-h-48 overflow-auto p-2 rounded bg-neutral-950 font-mono text-xs text-neutral-200 whitespace-pre-wrap">
                {step.action.tool === "editFile" ? step.action.after : step.action.text}
              </pre>
            ) : (
              <div className="text-xs text-neutral-300">
                Review the change in the editor
              </div>
            )}
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={() => (inChat ? onAnswer?.(step.id, true) : void acceptProposal())}
                className="px-2.5 py-1 bg-green-600 hover:bg-green-500 text-white text-xs font-semibold rounded transition-colors cursor-pointer"
              >
                Accept
              </button>
              <button
                type="button"
                onClick={() => (inChat ? onAnswer?.(step.id, false) : rejectProposal())}
                className="px-2.5 py-1 bg-neutral-700 hover:bg-neutral-600 text-neutral-200 text-xs font-semibold rounded transition-colors cursor-pointer"
              >
                Reject
              </button>
            </div>
          </div>
        )}

      {step.outcome && (
        <div className="mt-2 text-xs">
          {step.outcome.status === "ok" && (
            <div className="text-neutral-300">{step.outcome.summary}</div>
          )}
          {step.outcome.status === "declined" && (
            <div className="text-neutral-400">Declined</div>
          )}
          {step.outcome.status === "error" && (
            <div className="text-red-400">{step.outcome.message}</div>
          )}
          {step.outcome.status === "stopped" && (
            <div className="text-neutral-400">Stopped</div>
          )}
          {step.outcome.status === "text" && (
            <div className="space-y-1">
              <pre className="max-h-48 overflow-auto p-2 rounded bg-neutral-950 font-mono text-xs text-neutral-200 whitespace-pre-wrap">
                {step.outcome.output}
              </pre>
              {/* Rust checked each image's bytes (PNG, JPEG, GIF or WebP; decision 0031). */}
              {(step.outcome.images ?? []).map((img, i) => (
                <img
                  key={i}
                  src={`data:${img.mime};base64,${img.dataBase64}`}
                  alt={`Image from ${step.action.tool === "mcpTool" ? step.action.name : "the tool"}`}
                  className="max-w-full max-h-96 rounded border border-neutral-800"
                />
              ))}
            </div>
          )}
          {step.outcome.status === "server" && (
            <div className="space-y-1">
              {inChat && step.action.tool === "startServer" ? (
                <StopServer id={step.outcome.server} command={step.action.command} />
              ) : (
                <div className="text-neutral-400">
                  {`Server ${step.outcome.server}: its output is in a terminal tab`}
                </div>
              )}
              <pre className="max-h-48 overflow-auto p-2 rounded bg-neutral-950 font-mono text-xs text-neutral-200 whitespace-pre-wrap">
                {step.outcome.output}
              </pre>
            </div>
          )}
          {step.outcome.status === "command" && (
            <div className="space-y-1">
              <div className="text-neutral-400">
                {step.outcome.timedOut
                  ? "Timed out"
                  : `Exit code ${step.outcome.exitCode ?? "unknown"}`}
              </div>
              <pre className="max-h-48 overflow-auto p-2 rounded bg-neutral-950 font-mono text-xs text-neutral-200 whitespace-pre-wrap">
                {step.outcome.output}
              </pre>
            </div>
          )}
        </div>
      )}
    </div>
  );
});

/** Stops a server from its card in Chat, where no terminal tab shows it. */
function StopServer({ id, command }: { id: number; command: string }) {
  const [stopped, setStopped] = useState(false);
  const stop = async () => {
    // Numbers start again with the app, so an old card's number may be another server's.
    const running = await commands.serverList();
    if (running.some((s) => s.id === id && s.command === command)) {
      await commands.serverStop(id);
    }
    setStopped(true);
  };
  return (
    <div className="flex items-center gap-2 text-neutral-400">
      <span>{`Server ${id}${stopped ? " stopped" : ""}`}</span>
      {!stopped && (
        <button
          type="button"
          onClick={() => void stop()}
          className="px-2.5 py-1 bg-neutral-700 hover:bg-neutral-600 text-neutral-200 text-xs font-semibold rounded transition-colors cursor-pointer focus-visible:ring-1 focus-visible:ring-neutral-400 focus-visible:outline-none"
        >
          Stop server
        </button>
      )}
    </div>
  );
}
