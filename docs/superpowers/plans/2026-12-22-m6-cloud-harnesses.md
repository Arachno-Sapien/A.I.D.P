# Cloud models in coding agents: plan

Decision: `docs/decisions/0045-cloud-models-in-coding-agents.md` (read it first, then 0042, 0043, 0044). Branch `m6-cloud-harnesses`.
Researched, planned and reviewed by Opus 5.6; built by Sonnet; docs and site by Sonnet; commit, push and release by Haiku. The builder doesn't commit.

Rules for the builder: AGENTS.md sections 4 to 9. No `unwrap()`/`expect()` outside tests. Tests first. `bindings.ts` only through the cargo tests. Don't touch `docs/`, `.ai/`, `README.md`, `AGENTS.md`, `CHANGELOG.md`, `../site`. Don't start the app, Ollama, or a real coding agent, and never call a real provider: tests use wiremock. Smallest code that meets this plan.

## Part A · the relay (`src-tauri/src/relay/`)

Direct dependencies `hyper = { version = "1", features = ["http1", "server"] }`, `hyper-util = { version = "0.1", features = ["tokio"] }`, `http-body-util = "0.1"`, with a comment that reqwest already brings them. `Cargo.lock` must gain no package.

### `mod.rs`: sessions, server, routing

```rust
pub struct Upstream { pub kind: ConnectionKind, pub base_url: String, pub key: SecretString, pub host: Host }
pub enum Host { Anthropic, OpenAi, OpenRouter, DeepSeek, Gemini, Other } // by parsed host, like url::reasoning_echo
pub struct Relay { .. }            // managed Tauri state, cheap to clone
pub struct Lease { .. }            // root(): "http://127.0.0.1:PORT", key(): &str; Drop ends the session
impl Relay {
    pub async fn open(&self, id: u32, upstream: Upstream, model: String, on_use: impl Fn(Use) + Send + Sync + 'static) -> Result<Lease, String>;
    pub fn resume(&self, id: u32); // Continue: another PAUSE_AFTER tokens
}
pub struct Use { pub tokens_in: u64, pub tokens_cached: u64, pub tokens_out: u64, pub paused: bool } // totals, sent after each request and on pause/resume
```

- The listener starts with the first lease and stops with the last. `Lease::drop` removes the session and cancels its token, which ends its running requests.
- Sessions are keyed by SHA-256 of the session key. The key arrives as `Authorization: Bearer` or `x-api-key`. No or wrong key → 401. `Host` other than `127.0.0.1:PORT` or `localhost:PORT` → 403. Checked before the body is read. Bodies up to 64 MB.
- Paths (query ignored): `POST /v1/messages`, `/v1/responses`, `/v1/chat/completions`; `GET /v1/models` lists only the session's model, with `id`, `object: "model"`, `type: "model"`, `display_name`; `POST /v1/messages/count_tokens` passes through for Anthropic, else 404; `HEAD` anything → 200; the rest 404.
- `body.model` must be the session's model, else 404 in the caller's error shape: "This tab only runs <model>."
- Paused → 400 in the caller's error shape: "A.I.D.P paused this after 1,000,000 new tokens. Click Continue above the terminal, then try again." (400, because the agents retry 429 and 5xx.) `const PAUSE_AFTER: u64 = 1_000_000`, counting input minus cached input, plus output.
- Route, by format and host:

| | Anthropic | OpenRouter | DeepSeek | OpenAI | others |
| --- | --- | --- | --- | --- | --- |
| Messages | pass `{base}/messages` | pass `{base}/messages` | pass `https://api.deepseek.com/anthropic/v1/messages` | translate | translate |
| Responses | refuse (400) | pass `{base}/responses` | translate | pass `{base}/responses` | translate |
| Chat | pass `{base}/chat/completions` everywhere | | | | |

- Upstream request: the shared `gateway::http::client()`; `x-api-key` for Messages to Anthropic, `Authorization: Bearer` otherwise, neither when the key is empty; from the caller only `anthropic-version`, `anthropic-beta`, `accept`. Never the caller's own auth or `user-agent`.
- Pass-through body: to Anthropic and OpenAI the caller's bytes unchanged. To others `metadata` (Messages) and `client_metadata` (Responses) are removed. Chat with `stream: true` and no `stream_options.include_usage` gets it, as `openai_compat.rs` does, with the same one retry without it when a 400 or 422 names it.
- Response: status, `content-type`, `retry-after`, `x-should-retry`, `request-id`, `anthropic-ratelimit-*`, and the body as it arrives. Errors keep the provider's body (agents match on its words).
- **Usage** is read off the passing bytes with `gateway::sse::SseLines` (or the JSON body, up to 32 MB, when it isn't a stream): Messages `message_start` and the last `message_delta` (`input_tokens` excludes `cache_read_input_tokens` and `cache_creation_input_tokens`; cache writes count as new); Responses `response.completed`; Chat the last chunk with `usage` (`prompt_tokens_details.cached_tokens`, or DeepSeek's `prompt_cache_hit_tokens`). When a reply ends without it (cut off, or never reported), count request bytes / 4 as new input. A guard with `Drop` does the counting, so a cancelled request counts too.

### `chat.rs`: reading a Chat Completions stream

Turns each chunk into pieces both translators use: `Text`, `Reasoning`, `CallStart { index, id, name }`, `CallArgs { index, text }`, `Finish(reason)`, `Usage`. Tolerates what `openai_compat.rs` tolerates (missing index, empty ids and names, `reasoning_content` or `reasoning`, an `error` chunk). An id that never comes gets a random one.

Kept per session, by tool call id: the call's extra fields (Gemini's `extra_content` thought signature) and, for DeepSeek, `reasoning_content`. Both are put back on that assistant message when the agent sends it again. `ponytail:` in memory only; an agent resumed in a new tab starts without them.

### `messages.rs`: Messages ⇄ Chat

Request: `system` blocks → one system message. User text and images → user message. `tool_result` → `tool` messages first (errors prefixed `Error: `; its images follow in a user message, as `openai_compat.rs` does), then the rest of that user turn. Assistant text and `tool_use` → one assistant message with `tool_calls`; `thinking` dropped. `role: "system"` inside `messages` → a user message. Tools with an `input_schema` → functions; server tools dropped. `tool_choice` auto, any→required, tool→that function, none. `stream`, `stream_options`, `stop_sequences`→`stop`, `temperature` if sent. Not sent: `max_tokens`, `thinking`, `output_config`, `metadata`, `cache_control`. OpenAI only: `prompt_cache_key` = a random id made with the session. Gemini only: tool schemas lose what it refuses (`$schema`, `propertyNames`, `exclusiveMinimum`, `exclusiveMaximum`, `format` other than `enum` and `date-time`), without touching a *property* that has such a name.

Reply: a correct event sequence (`message_start`, blocks with start/delta/stop and increasing indexes, `message_delta` with `stop_reason` and full usage, `message_stop`); reasoning as a `thinking` block with an empty signature; `stop_reason` end_turn, tool_use, max_tokens. `"stream": false` → one message object built from the same pieces. No upstream bytes for 15 s → a `ping` event, also before the first byte arrives. Errors → `{"type":"error","error":{"type","message"}}` with the same status and `retry-after`; a too-long prompt says `prompt is too long: …`, which makes Claude Code compact.

### `responses.rs`: Responses ⇄ Chat

Request: `instructions` and `developer`/`system` messages → system messages; user and assistant messages; `function_call`, `custom_tool_call` → `tool_calls` (consecutive calls share one assistant message); their outputs → `tool` messages (text, or parts with images handled as above); `reasoning` and unknown items dropped. Tools: `function` as is; `namespace` members flattened to `<namespace>__<name>` (64 characters at most, and mapped back exactly by a table made from the request); `custom` → a function with one string `input`; others dropped. `tool_choice`, `parallel_tool_calls` passed. Same per-host rules as above.

Reply (what Codex 0.179 reads): `response.created`; for text `response.output_item.added`, `response.output_text.delta`, `response.output_item.done` with the whole message; reasoning as `response.reasoning_summary_text.delta` inside a `reasoning` item; each call as `response.output_item.done` with a `function_call` (`name`, `namespace` when it had one, `arguments` as a string, `call_id`) or `custom_tool_call` (`input`); `response.completed` with `id` and usage (`input_tokens`, `input_tokens_details.cached_tokens`, `output_tokens`, `output_tokens_details.reasoning_tokens`, `total_tokens`). Cut off by length → `response.incomplete` with `reason: "max_output_tokens"`. Error during the stream → `response.failed`. Before the stream → the provider's status with `{"error":{"message","type","code"}}`, `code: "context_length_exceeded"` for a too-long prompt. Keep-alive comment every 15 s.

### Tests

Tables for the pure parts (route, host, both request translations including tool round trips, namespaces, images, Gemini schemas; both reply streams from recorded-style Chat chunks, cut at every byte boundary for one of them). `tests/relay.rs` against wiremock: no key, wrong key, wrong host, wrong model; Anthropic gets identical bytes and headers and the real key; the session key never goes upstream and the real key never comes back; metadata removed for OpenRouter and kept for Anthropic; a stream arrives in pieces, not at the end; usage counted for each format, for a reply without usage and for a dropped one; pause and resume; dropping the lease ends a running request and, when it was the last, the port closes; two leases don't see each other's model.

**Stop here and report.**

## Part B · starting an agent on a cloud model, and the UI

### Rust (`harness.rs`, `commands/terminal.rs`, `tools/pty.rs`, `connections.rs`, `lib.rs`)

- `find(harness) -> Option<PathBuf>`: `installed_in`'s search, giving the path; `installed` uses it.
- `shell(line) -> CommandBuilder`: the part of `custom_command` that runs a line in the system's shell, shared. Built-in agents run as `"%AIDP_PROGRAM%" …` / `"$AIDP_PROGRAM" …` with the found path in that variable, so nothing needs quoting.
- `cloud_command(harness, …)`:
  - Model ids: letters, digits and `. _ : / - @ ~ +` only, else a plain refusal.
  - **Claude Code** `--model <m>`; `ANTHROPIC_BASE_URL`=root, `ANTHROPIC_AUTH_TOKEN`=key, `ANTHROPIC_API_KEY` empty, `CLAUDE_CODE_PROVIDER_MANAGED_BY_HOST=1`, `CLAUDE_CODE_USE_{BEDROCK,VERTEX,FOUNDRY,ANTHROPIC_AWS,ANTHROPIC_GOOGLE_CLOUD,MANTLE,GATEWAY}` empty, `ANTHROPIC_DEFAULT_{OPUS,SONNET,HAIKU,FABLE}_MODEL` and `CLAUDE_CODE_SUBAGENT_MODEL` = the model. Not Anthropic: `CLAUDE_CODE_ATTRIBUTION_HEADER=0`, `CLAUDE_CODE_AUTO_MODE_SERVER=0`, `CLAUDE_CODE_MAX_CONTEXT_TOKENS` = the model's context window, or 128000 when unknown (it assumes 1M otherwise). Translated: `CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS=1`.
  - **Codex** `-c model_provider=aidp -c model_providers.aidp.name=AIDP -c model_providers.aidp.base_url=<root>/v1 -c model_providers.aidp.env_key=AIDP_SESSION_KEY -c model_context_window=<n, or 128000> -m <m>`, `AIDP_SESSION_KEY`=key. Values without quotes: Codex takes what isn't TOML as text. Refused for Anthropic.
  - **OpenCode** `OPENCODE_CONFIG_CONTENT`. `opencode --version` (5 s limit) decides. 1.x: `provider.aidp` with `npm: "@ai-sdk/openai-compatible"` (`"@ai-sdk/anthropic"` for Anthropic), `options.baseURL`=<root>/v1, `options.apiKey`, `models.<m>` with `name` and `limit.context`; `model` and `small_model` `aidp/<m>`; argument `--model aidp/<m>`. 2.x: `providers.aidp` with `package: "@opencode/ai/providers/openai-compatible"`, `env: ["AIDP_SESSION_KEY"]`, `settings.baseURL`, `models`; argument `--standalone`; Anthropic refused with "OpenCode 2 can't use this connection yet. Use Claude Code."
  - **The user's own**: `custom_command`'s shell with the OpenAI and Anthropic variables (`ANTHROPIC_API_BASE` too) at the relay and the session key as every key; no `OLLAMA_*`.
- `Terminal` can hold a value until it is dropped (`holding(Box<dyn Send + Sync>)`): the lease.
- `TerminalEvent::Usage(HarnessUse)`, sent on the tab's own channel by `on_use`.
- `harness_open` gets `connection_id: Option<u32>`. With one: the folder, the connection and its key (`Services::upstream_for(connection_id, model) -> (Upstream, Option<u32> window)`), the lease, the command, the terminal. No Ollama steps. `harness_continue(id)` calls `resume`.
- `Relay` is managed state.

### UI

- `features/models/OpenIn.tsx`: the button and menu now in `LocalPanel`, used by both. `ModelsScreen` loads the agents once and passes them down.
- Each chosen cloud model's row gets it unless `supportsTools === false`. Codex is left out for an Anthropic connection.
- `HarnessRequest` gets `connectionId: number | null` and `billedTo: string | null` (the connection's label when it has a key).
- The line above the terminal adds, for a cloud model, "Billed to your <label> key: 48.2k tokens in, 31.0k cached, 1.9k out." (without "Billed to…" when there is no key), live. Paused: a row like "Process exited", "Paused after 1,000,000 new tokens." with **Continue**.
- Settings → Coding agents: the placeholder becomes `aider --model openai/{model}`, which works for local and cloud models.

Tests: exact arguments and variables per agent and host, and that no variable or argument holds the real key; the UI pieces above; every mock that needs the new shapes.

## Reviewer

Both parts: the diff, the four checks, then the dev app with a throwaway profile and Ollama's own `/v1` added as a custom endpoint (free, local): Claude Code and Codex each finish a tool-using task through the translation, usage counts, pause and Continue, close mid-reply, nothing left running, port closed.

## Not in this change

Prices in money, a setting for the pause, remembering usage between runs, Messages → Responses for OpenAI, more pass-through hosts, Codex on Anthropic.
