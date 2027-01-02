# 0039 · Online MCP servers

Date: 2026-12-12 · Status: accepted (the human's "Yes, build it")

## Context

Decision 0026 supported only servers that run as a local program, and left online ones for "when a wanted server has no stdio mode". The human now wants TinyFish, GitHub, Figma and others, which are online only or need a sign-in. A bridge program (`mcp-remote`) works for some, but keeps tokens in a plain file and needs Node.

## Options

1. **In the app: HTTPS, browser sign-in, tokens in the keychain.**
2. Recommend the bridge. No code, but tokens in plain files, against the key rules.
3. An MCP SDK crate. Less code of ours, many new dependencies (the reason 0026 wrote the client by hand).

## Choice

Option 1.

- **Same field.** A server whose "command" is a web address is online. No migration.
- **Same client.** A task (`mcp/online.rs`) posts the client's lines to the address and hands back the answers ("Streamable HTTP"), so Stop, time and size limits, approvals and cards are unchanged. A forgotten conversation (HTTP 404) starts again at the next use.
- **Sign in** (`mcp/oauth.rs`): OAuth 2.1 with PKCE, as the MCP specification says: find the sign-in service from the server's refusal, register A.I.D.P with it, show its page in the user's browser, and take the answer on a random port of 127.0.0.1 that closes afterwards. Only an answer with the state this sign-in made counts. Renewed when it ends.
- **Use a token** for services that don't let new apps register, such as GitHub.
- **Kept in the keychain**, one per server, deleted on Sign out or Remove. Split over several entries: Windows takes 1,280 characters in one.
- **Addresses:** https; plain http only for this computer. No user name or password in one. Redirects only within the same server, so a token can't be sent on.
- **Protocol 2025-11-25 accepted** too: TinyFish answers only with it, and nothing A.I.D.P uses (tools) changed in it.
- **Hyper Mode:** the model can propose an online server like any other (decision 0037). If it needs a sign-in it is kept, and the user is asked to sign in in Settings: never during the task.

## Checked against real services (2026-12-12)

| Service | Result |
| --- | --- |
| Context7 | Works, no sign-in |
| TinyFish, Notion, Linear, Sentry, Supabase | Sign-in reaches their page; not finished, as that needs the human's accounts |
| GitHub | No registration: needs a token |
| Figma | Refuses to register A.I.D.P (HTTP 403). Its desktop app's local server is offered instead, untested |

## Limits

- An online server gets whatever the agent sends it. One that lies about its sign-in service could ask for a token of another service; the browser's address bar shows where the user is signing in.
- Only tools: no messages the server sends by itself, no older "SSE" servers.
- `getrandom` became a direct dependency (it was in the tree): the sign-in's secrets need a secure random source.

## Consequences

- 2027-01-02: a sign-in still waiting when its server is removed is not saved, a token renewal is not saved over a Sign out or a newer sign-in, Cancel ends every Test and sign-in of that server. Removing a program server no longer needs a keychain.
