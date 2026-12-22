# 0045 · Cloud models in coding agents, through a relay on this computer

Date: 2026-12-22 · Status: accepted (the human asked how added cloud models could be used in harnesses, saw the gateway proposal, and said to plan and build it)

## Context

**Open in…** (decisions 0042 and 0044) works with Ollama models only. A model added with an API key can't be used in a coding agent without giving the agent the key, which breaks key rule 3 (a key goes only to its own provider).

The agents speak different formats, checked 2026-12-22 against their docs, source and captured requests (Claude Code 2.1.355, Codex 0.179.0):

| Agent | Speaks |
| --- | --- |
| Claude Code | Anthropic Messages (`/v1/messages`) |
| Codex | OpenAI Responses (`/v1/responses`) only; Chat Completions support is gone |
| OpenCode, most others | Chat Completions, or Messages |

Providers differ too. Every OpenAI-compatible one has Chat Completions. OpenRouter and DeepSeek also take Messages; OpenAI and OpenRouter take Responses.

## Options

1. **A relay in A.I.D.P's Rust core: pass through where the provider speaks the agent's format, translate to Chat Completions where it doesn't (chosen).**
2. **Translate everything through our own chat types.** Rejected: it would drop prompt caching, thinking and every new field, which costs money and quality exactly where nothing needs translating.
3. **Bundle an existing proxy (LiteLLM and similar).** Rejected: a Python or Node runtime and another program that holds the key.
4. **Give the agent the key.** Rejected: key rule 3.

## Choice

- A cloud model that isn't known to lack tools gets **Open in…**. A.I.D.P starts the agent in a terminal tab, pointed at `http://127.0.0.1:<random port>` with a random session key. The relay adds the provider's real key and sends the request on. The agent never sees the real key.
- **Pass-through first.** Messages go untouched to Anthropic, OpenRouter and DeepSeek; Responses to OpenAI and OpenRouter; Chat Completions to every connection. Bytes are streamed as they arrive.
- **Translation otherwise**, to Chat Completions: Messages (Claude Code on OpenAI, Gemini, Groq, LM Studio, Jan, custom endpoints) and Responses (Codex on everything but OpenAI, OpenRouter and Anthropic).
- **Codex isn't offered for Anthropic models.** Anthropic has no Responses endpoint, and its Chat Completions layer has no prompt caching, so every step would be billed in full.
- **Cost is visible and bounded.** The line above the agent says whose key is billed and counts tokens as they are used. After 1,000,000 new tokens (cached input not counted) the relay refuses further requests until the user clicks **Continue**.
- **HTTP server:** `hyper` (http1 server), `hyper-util` and `http-body-util`, all already compiled in through `reqwest`. No new crate in the tree.

## Security

- The relay listens on 127.0.0.1 only, on a random port, and only while a tab with a cloud model is open. This widens outside tool rule 6 (a port only during sign-in).
- Every request needs that tab's session key (32 random bytes, looked up by its SHA-256). It works for one connection and one model, and dies with the tab: closing it also cancels what is in flight. A request whose `Host` isn't this address is refused, so a web page can't reach it by DNS tricks; without the key it couldn't use it anyway.
- The provider's key is read from the keychain when the tab opens, kept in memory as a `SecretString`, and sent only to that connection's own address. It is never in the agent's environment, arguments, or any response or log. Prompts and replies aren't logged or stored.
- Claude Code sends a device id and the Claude account's id in `metadata`, Codex an installation id in `client_metadata`. They are removed before a request goes to anyone but Anthropic and OpenAI.

## Limits

- Anthropic says it doesn't support Claude Code with models other than Claude. It works, but quality depends on the model. The user guide says so.
- Translation drops what Chat Completions can't carry: server-side web search, prompt-cache marks, thinking shown between turns.
- OpenCode's settings come from its docs and Ollama's launcher; it isn't installed here, so it is untested.
