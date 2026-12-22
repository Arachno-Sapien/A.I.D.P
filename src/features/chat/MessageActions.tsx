import { useEffect, useRef, useState, type KeyboardEvent, type MouseEvent } from "react";
import { AttachmentChip } from "./AttachmentChip";
import type { UiMessage } from "./store";

const ACTION =
  "h-6 min-w-6 px-1.5 rounded text-[11px] text-neutral-400 hover:text-neutral-100 hover:bg-neutral-800 cursor-pointer focus-visible:ring-1 focus-visible:ring-neutral-400 focus-visible:outline-none";

/** What the user sees as the message's words: tool steps are not part of them. */
function shownText(msg: UiMessage): string {
  if (!msg.parts || msg.parts.length === 0) return msg.text;
  return msg.parts.flatMap((p) => (p.kind === "text" ? [p.text] : [])).join("\n\n");
}

/**
 * Copy, Edit and Try again under a message (decision 0047). The row keeps its
 * height whether they show or not, because the list measures it.
 */
export function MessageActions({
  msg,
  always,
  onEdit,
  onTryAgain,
}: {
  msg: UiMessage;
  /** The last message's stay visible; the others show on hover and focus. */
  always: boolean;
  onEdit?: (id: string, text: string) => void;
  onTryAgain?: (msg: UiMessage) => void;
}) {
  const [copied, setCopied] = useState(false);
  const text = shownText(msg);

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      return; // the clipboard was refused: don't claim "Copied"
    }
    setCopied(true);
    setTimeout(() => setCopied(false), 2000);
  };

  return (
    <div
      className={`flex h-7 items-center gap-1 pt-1 ${
        always ? "" : "opacity-0 group-hover/message:opacity-100 group-focus-within/message:opacity-100"
      }`}
    >
      {text && (
        <button
          type="button"
          className={ACTION}
          aria-label={copied ? "Copied" : "Copy message"}
          onClick={() => void copy()}
        >
          {copied ? "Copied" : "Copy"}
        </button>
      )}
      {onEdit && (
        <button
          type="button"
          data-edit
          className={ACTION}
          aria-label="Edit message"
          onClick={() => onEdit(msg.id, msg.text)}
        >
          Edit
        </button>
      )}
      {onTryAgain && (
        <button type="button" className={ACTION} aria-label="Try again" onClick={() => onTryAgain(msg)}>
          Try again
        </button>
      )}
    </div>
  );
}

/** A user's message open for editing, in the bubble's place. */
export function MessageEditor({
  msg,
  draft,
  removesMore,
  busy,
  onDraft,
  onSend,
  onCancel,
}: {
  msg: UiMessage;
  draft: string;
  /** More than its own reply would go. */
  removesMore: boolean;
  busy: boolean;
  onDraft: (text: string) => void;
  onSend: () => void;
  onCancel: () => void;
}) {
  const box = useRef<HTMLTextAreaElement>(null);
  // Without scrolling: a row coming back into view must not pull the list to it.
  useEffect(() => box.current?.focus({ preventScroll: true }), []);
  const canSend = !busy && (draft.trim() !== "" || (msg.attachments?.length ?? 0) > 0);

  const cancel = (from: HTMLElement) => {
    from.closest("[data-index]")?.querySelector<HTMLButtonElement>("[data-edit]")?.focus();
    onCancel();
  };
  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === "Escape") {
      e.preventDefault();
      cancel(e.currentTarget);
    } else if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
      e.preventDefault();
      if (canSend) onSend();
    }
  };

  return (
    <div className="w-[85%] rounded-xl border border-accent/30 bg-accent/15 p-2 space-y-2 text-sm">
      {msg.attachments && msg.attachments.length > 0 && (
        <div className="flex flex-wrap gap-1.5">
          {msg.attachments.map((a) => (
            <AttachmentChip key={a.id} attachment={a} />
          ))}
        </div>
      )}
      <textarea
        ref={box}
        aria-label="Edit message"
        rows={3}
        value={draft}
        onChange={(e) => onDraft(e.target.value)}
        onKeyDown={onKeyDown}
        className="app-inset w-full rounded-lg bg-neutral-950 border border-neutral-700 px-3 py-2 text-neutral-100 focus:outline-none focus:border-neutral-500"
      />
      {removesMore && (
        <p className="text-xs text-neutral-300">The messages after this one will be removed.</p>
      )}
      <div className="flex flex-wrap justify-end gap-2 text-xs">
        <button
          type="button"
          className="px-2.5 py-1 rounded bg-neutral-800 hover:bg-neutral-700 text-neutral-200 cursor-pointer"
          onClick={(e: MouseEvent<HTMLButtonElement>) => cancel(e.currentTarget)}
        >
          Cancel
        </button>
        <button
          type="button"
          disabled={!canSend}
          className="app-accent px-2.5 py-1 rounded bg-accent text-accent-fg font-semibold hover:brightness-110 cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed"
          onClick={onSend}
        >
          Send
        </button>
      </div>
    </div>
  );
}
