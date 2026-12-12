# 0041 · Outside tools start when the model asks

Date: 2026-12-12 · Status: accepted (the human: "Models are starting tools even when its not required, prolly should add the option to call tools whenever required")

## Context

Every agent run started every enabled outside tool server before the model saw the message, and sent all their tools with every request. "Reply with yes" started three servers and sent about 100 tool descriptions to a 4B local model: slow, and too much for small models.

## Choice

No server starts when a run begins. If any are enabled, the model gets one tool, **`use_outside_tools`**, listing them by name with a few words each: an online server's host, or "a program on this computer". Never a program's command line, which the model's provider would see and which could hold a token (from an automated security review). When a task needs one, the model calls it: the server starts (the same "Start outside tools" card), and its tools are offered from the next step. Asking again in the same run says it is started already. Calling a tool of a server that isn't started yet tells the model to start it first.

Starting a server needs no approval, as before; each tool call still asks unless the server runs without asking (decision 0029). The model is told about outside tools whenever one is enabled.

## Why not a setting per server

The model knows when a task needs a tool; the user would have to guess ahead for every server. One more step for the model is cheaper than ~100 tools in every request.
