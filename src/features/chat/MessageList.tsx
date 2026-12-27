import { useVirtualizer } from "@tanstack/react-virtual";
import {
  memo,
  useCallback,
  useEffect,
  useRef,
  useState,
  type ReactNode,
  type UIEvent,
} from "react";
import { observeRectOrInitial } from "../../lib/virtual";
import { appErrorText } from "./appErrorText";
import { AttachmentChip } from "./AttachmentChip";
import { errorText } from "./errorText";
import { Markdown } from "./Markdown";
import { MessageActions, MessageEditor } from "./MessageActions";
import { RetryWith, type RetryHandler } from "./RetryWith";
import { canTryAgain, type ToolStep, type UiMessage } from "./store";

export interface MessageListProps {
  messages: UiMessage[];
  onApply?: (code: string, language: string, message: UiMessage) => void;
  renderStep?: (step: ToolStep) => ReactNode;
  /** Offered under the last reply when it failed. */
  onRetry?: RetryHandler;
  /** A reply is running or a send is starting: no Edit or Try again. */
  streaming?: boolean;
  /** Offered on the user's messages. */
  onEdit?: (message: UiMessage, text: string) => void;
  /** Offered on the last reply. */
  onTryAgain?: (message: UiMessage) => void;
}

export function MessageList({
  messages,
  onApply,
  renderStep,
  onRetry,
  streaming = false,
  onEdit,
  onTryAgain,
}: MessageListProps) {
  // Kept here, above the rows: a row scrolled away is unmounted.
  const [editing, setEditing] = useState<{ id: string; draft: string } | null>(null);
  // Another chat is open, or the message was replaced.
  if (editing && !messages.some((m) => m.id === editing.id)) setEditing(null);
  // Edit again on the open message keeps what was typed.
  const startEdit = useCallback(
    (id: string, text: string) => setEditing((e) => (e?.id === id ? e : { id, draft: text })),
    [],
  );
  const setDraft = useCallback((draft: string) => setEditing((e) => e && { ...e, draft }), []);
  const cancelEdit = useCallback(() => setEditing(null), []);
  const scrollRef = useRef<HTMLDivElement>(null);
  // Only the messages near the view are on the page: a rendered reply
  // (Markdown, highlighted code) holds its memory for as long as it is there.
  const virtualizer = useVirtualizer({
    count: messages.length,
    getScrollElement: () => scrollRef.current,
    getItemKey: (index) => messages[index]?.id ?? index,
    estimateSize: () => ESTIMATED_HEIGHT,
    // Rows are measured once rendered; jsdom reports 0, which would put
    // every row on screen.
    measureElement: (el) => el.getBoundingClientRect().height || ESTIMATED_HEIGHT,
    overscan: 4,
    // The space between messages is the actions under each.
    gap: 0,
    paddingStart: 24,
    paddingEnd: 24,
    initialRect: { width: 600, height: 800 },
    observeElementRect: observeRectOrInitial,
  });

  // Follow the end of the conversation as messages arrive and replies grow,
  // unless the reader scrolled up: then a growing reply leaves the view alone
  // until they come back to the end. A new message or another chat follows again.
  const following = useRef(true);
  const lastTop = useRef(0);
  const shown = useRef<{ count: number; first?: string; last?: string }>({ count: 0 });
  useEffect(() => {
    const first = messages[0]?.id;
    // An edit can swap the end for as many messages as it removed.
    const last = messages[messages.length - 1]?.id;
    const { current } = shown;
    if (messages.length !== current.count || first !== current.first || last !== current.last) {
      following.current = true;
    }
    shown.current = { count: messages.length, first, last };
    if (messages.length > 0 && following.current) {
      virtualizer.scrollToIndex(messages.length - 1, { align: "end" });
    }
  }, [messages, virtualizer]);
  const onScroll = (e: UIEvent<HTMLDivElement>) => {
    const box = e.currentTarget;
    // Following only ever moves down, so a move up is the reader's.
    if (box.scrollTop < lastTop.current) following.current = false;
    if (box.scrollHeight - box.scrollTop - box.clientHeight < END_SLACK) {
      following.current = true;
    }
    lastTop.current = box.scrollTop;
  };

  if (messages.length === 0) {
    return (
      <div className="flex-1 overflow-y-auto p-6 flex items-center justify-center text-neutral-500 text-sm select-none">
        Start a conversation
      </div>
    );
  }

  return (
    <div ref={scrollRef} onScroll={onScroll} className="flex-1 overflow-y-auto">
      <div
        className="relative w-full"
        style={{ height: `${virtualizer.getTotalSize()}px` }}
      >
        {virtualizer.getVirtualItems().map((item) => {
          const msg = messages[item.index];
          const last = item.index === messages.length - 1;
          const draft = editing?.id === msg.id ? editing.draft : undefined;
          const later = draft === undefined ? [] : messages.slice(item.index + 1);
          const again = last && !streaming && canTryAgain(msg);
          return (
          <div
            key={item.key}
            data-index={item.index}
            ref={virtualizer.measureElement}
            className="absolute left-0 top-0 w-full px-6"
            style={{ transform: `translateY(${item.start}px)` }}
          >
            <MessageItem
              msg={msg}
              onApply={onApply}
              renderStep={renderStep}
              // Only the last: a retry adds its reply at the end.
              onRetry={last ? onRetry : undefined}
              last={last}
              // No handler: no model is selected to send it to.
              busy={draft !== undefined && (streaming || !onEdit)}
              onStartEdit={onEdit && msg.role === "user" && !streaming ? startEdit : undefined}
              onTryAgain={again ? onTryAgain : undefined}
              draft={draft}
              removesMore={later.length > 1 || later[0]?.role === "user"}
              onDraft={setDraft}
              onSendEdit={onEdit}
              onCancelEdit={cancelEdit}
            />
          </div>
          );
        })}
      </div>
    </div>
  );
}

/** A first guess at a message's height; each row is measured once it renders. */
const ESTIMATED_HEIGHT = 120;
/** This close to the bottom still counts as reading the end. */
const END_SLACK = 80;

// An agent's reply can hold hundreds of these, and every streamed chunk renders the
// whole reply again: the parts that didn't change skip parsing their Markdown.
const TextPart = memo(Markdown);

interface MessageItemProps {
  msg: UiMessage;
  onApply?: MessageListProps["onApply"];
  renderStep?: MessageListProps["renderStep"];
  onRetry?: RetryHandler;
  last: boolean;
  busy: boolean;
  onStartEdit?: (id: string, text: string) => void;
  onTryAgain?: MessageListProps["onTryAgain"];
  /** Set while this message is being edited. */
  draft?: string;
  removesMore: boolean;
  onDraft: (text: string) => void;
  onSendEdit?: MessageListProps["onEdit"];
  onCancelEdit: () => void;
}

/**
 * One message. Memoized because a streamed chunk replaces only its own
 * message object: the others then skip parsing Markdown and highlighting
 * code again on every chunk, which made the page's memory jump during long
 * replies. Callers must pass stable `onApply` and `renderStep`.
 */
const MessageItem = memo(function MessageItem({
  msg,
  onApply,
  renderStep,
  onRetry,
  last,
  busy,
  onStartEdit,
  onTryAgain,
  draft,
  removesMore,
  onDraft,
  onSendEdit,
  onCancelEdit,
}: MessageItemProps) {
  return (
        <div
          className={`group/message flex flex-col ${
            msg.role === "user" ? "items-end" : "items-start"
          }`}
        >
          {draft !== undefined ? (
          <MessageEditor
            msg={msg}
            draft={draft}
            removesMore={removesMore}
            busy={busy}
            onDraft={onDraft}
            onSend={() => onSendEdit?.(msg, draft)}
            onCancel={onCancelEdit}
          />
          ) : (
          <div
            className={`min-w-0 max-w-[85%] break-words rounded-xl px-4 py-3 text-sm ${
              msg.role === "user"
                ? "app-raised bg-accent/15 border border-accent/30 text-neutral-100 whitespace-pre-wrap"
                : "app-raised bg-neutral-900 border border-neutral-800 text-neutral-100"
            }`}
          >
            {msg.role === "user" ? (
              <div>
                {msg.chips && msg.chips.length > 0 && (
                  <div className="flex flex-wrap gap-1.5 mb-2">
                    {msg.chips.map((chip) => (
                      <span
                        key={chip}
                        className="inline-flex items-center px-2 py-0.5 rounded text-xs bg-neutral-700/80 text-neutral-300 font-mono"
                      >
                        {chip}
                      </span>
                    ))}
                  </div>
                )}
                {msg.attachments && msg.attachments.length > 0 && (
                  <div className="flex flex-wrap gap-1.5 mb-2 whitespace-normal">
                    {msg.attachments.map((a) => (
                      <AttachmentChip key={a.id} attachment={a} />
                    ))}
                  </div>
                )}
                {msg.text && <div>{msg.text}</div>}
              </div>
            ) : (
              <>
                {msg.modelName && (
                  <div className="text-[10px] text-neutral-400 font-mono mb-1 select-none">
                    {msg.modelName}
                  </div>
                )}
                {msg.parts && msg.parts.length > 0 ? (
                  msg.parts.map((part, idx) =>
                    part.kind === "text" ? (
                      <TextPart
                        key={idx}
                        text={part.text}
                        applyDisabled={msg.status === "streaming"}
                        onApply={
                          onApply
                            ? (code, language) => onApply(code, language, msg)
                            : undefined
                        }
                      />
                    ) : (
                      <div key={idx}>{renderStep?.(part.step)}</div>
                    ),
                  )
                ) : (
                  <Markdown
                    text={msg.text}
                    applyDisabled={msg.status === "streaming"}
                    onApply={
                      onApply
                        ? (code, language) => onApply(code, language, msg)
                        : undefined
                    }
                  />
                )}
                {msg.status === "streaming" && (
                  <span className="inline-block w-2 h-4 bg-neutral-400 animate-pulse ml-1 align-middle" />
                )}
                {msg.effortIgnored && (
                  <div className="text-xs text-neutral-400 mt-2">
                    This model ignored the effort level, so it's now off for this model.
                  </div>
                )}
                {msg.cutOff && (
                  <div className="text-xs text-neutral-400 mt-2">
                    This reply reached its length limit and was cut off. Send a message to let it continue.
                  </div>
                )}
                {msg.status === "stopped" && (
                  <div className="text-xs text-neutral-400 mt-2">Stopped</div>
                )}
                {msg.status === "error" && msg.commandError && (
                  <div className="text-xs text-red-400 mt-2">
                    {appErrorText(msg.commandError)}
                  </div>
                )}
                {msg.status === "error" &&
                  !msg.commandError &&
                  msg.error && (
                    <div className="text-xs text-red-400 mt-2">
                      {errorText(msg.error)}
                    </div>
                  )}
                {msg.status === "error" && onRetry && <RetryWith message={msg} onRetry={onRetry} />}
              </>
            )}
          </div>
          )}
          <MessageActions msg={msg} always={last} onEdit={onStartEdit} onTryAgain={onTryAgain} />
        </div>
  );
});
