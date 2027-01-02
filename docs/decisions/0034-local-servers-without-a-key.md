# Decision Record 0034: Local model servers without a key

**Date:** 2026-12-04
**Status:** Accepted. The human asked to "test and then add the presets + auto detect" for LM Studio, LM Studio Bionic and Jan, which normally run with no key.

---

## Context

LM Studio, LM Studio Bionic and Jan run models on the user's computer and serve them through an OpenAI-compatible API on a local port. They need no key unless the user sets one (Jan has an optional key). A.I.D.P required a key for every connection, in the dialog and in `add_connection`, and always stored one in the keychain, so a user had to type a made-up key.

Testing on the dev machine (2026-12-04): Bionic's server, started with `lms server start`, answered `GET /v1/models` on `127.0.0.1:1235` with no Authorization header, and also with a made-up `Bearer` key. Jan's docs say to omit the header when no key is configured.

## Options

1. **Keep requiring a key; the UI fills a placeholder.** Keeps a keychain entry per connection, but stores a fake secret and sends a fake `Bearer` header to a server that may treat it as wrong.
2. **Allow no key only for local OpenAI-compatible servers (chosen).** No keychain entry and no Authorization header.
3. **Allow no key anywhere.** Rejected: a cloud provider always needs one, and an empty key there only produces a confusing 401.

## Choice

A connection may be added without a key only when it is OpenAI-compatible **and** its base URL is plain `http` to this computer or the local network (`Transport::LocalHttp`, the same rule that allows `http` at all). Then:

- `add_connection` stores no keychain entry and records an empty key hint.
- Requests to it carry no `Authorization` header.
- `provider_for` and `test_connection` recognise it by the empty hint plus the local address (`connections::keyless`). A connection added *with* a key whose keychain entry later vanishes still reports `KeyMissing`.
- Deleting it deletes the (absent) keychain entry as before: the keychain already treats a missing entry as deleted.
- The user can add a key later with Replace key, which stores it in the keychain as usual.

Cloud (`https`) connections and Anthropic connections still require a key, unchanged.

## Why

No key is stored anywhere, so nothing about how keys are kept or sent changes. AGENTS.md section 6 still holds for every key that exists: keychain only, one way in, never logged, HTTPS for cloud, clean delete. Option 1 would put a fake secret in the keychain and send it over the network for no benefit.

## Consequences

- 2027-01-02: a key under 12 characters now has the hint `••`, not an empty one, so it is no longer taken for "no key" and not sent. Removing a server with no key works without a keychain. Requests to local addresses skip the system proxy.
