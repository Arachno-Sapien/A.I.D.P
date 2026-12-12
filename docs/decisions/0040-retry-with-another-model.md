# 0040 · Retry with another model

Date: 2026-12-12 · Status: accepted (the human's note: "Retry with: [drop-down menu of models]", with the history, partial output and steps passed on, trimmed for a smaller context)

## Context

When a reply fails (a provider's limit, a key, an outage), the work so far was lost: the user had to switch models and ask again, and a Workspace or Hyper Mode task started over.

## Choice

**Retry with: [model] · Retry** under the last reply when it failed, in Chat and the workspace (`RetryWith.tsx`, `retry` in the chat store, `retry.ts`).

- **Asks again** with the chosen model: the conversation before it, the request (with the file and selection context it had), and, if the failed reply did anything, a summary (`attemptSummary`): who stopped and why, each step and how it ended, what it wrote, then "carry on from where that stopped". A model can't take over another provider's tool calls, so the hand-over is in words.
- **Fits a smaller model:** the oldest messages are left out until the rest fit about half its context (`fitHistory`); the request and the hand-over always stay.
- **The failed reply stays** on screen and in the chat; the new one comes after it. Only the last reply offers it.
- **The picker switches** to the chosen model, since the first one is likely still out of reach.
- **Same kind of request:** an agent task stays one (it remembers how it was asked: `request` on the message, saved with the chat). But Hyper Mode is never turned back on by a retry, Run commands without asking (one task) is not carried over, and a model that can't use tools can't take over a task.

## Not done

- No automatic retry or fallback order: the user picks each time.
- An earlier failed reply, followed by other messages, can't be retried.
