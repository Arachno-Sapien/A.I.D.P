# 2026-12-04 · M6 · local server presets and auto-detect
Agent: Claude Code (Opus 5.5)
Task: the human's "test and then add the presets + auto detect" for LM Studio, LM Studio Bionic and Jan
Tested: Bionic and Jan are installed; neither server was running. `lms server start` brought up Bionic's server on 127.0.0.1:1235: /v1/models answers 200 with no key and with a made-up Bearer key, and lists the one model present (an embedding model). Jan: no chat model, so its server can't start; defaults from docs.jan.ai. No chat model was on the machine; on the human's "Yes, download one", `lms get qwen/qwen3-0.6b@q4_k_m` (484 MB). Live test `live_local_chat_streams_without_a_key` (ignored; AIDP_LIVE_MODEL=qwen/qwen3-0.6b): auto-detect found Bionic, added with no key and no keychain entry, model listed, streamed reply "maple", usage 25 in / 7 out (stream_options accepted), model loaded just in time. Jan not chat-tested: it needs its own model download and its server started from its window.
Changed:
- src-tauri/src/connections.rs: `keyless` rule, `key_for` shared by provider_for and test_connection, add_connection without a key for local OpenAI-compatible servers; LocalCandidate, LOCAL_SERVERS, LocalServer, probe_local_server, server_address, Services::detect_local_servers.
- src-tauri/src/gateway/openai_compat.rs: `auth_header` returns none for an empty key.
- src-tauri/src/commands/connections.rs + lib.rs: detect_local_servers command; bindings regenerated.
- src/features/models/providers.ts (3 local presets), AddConnectionDialog.tsx (Base URL for local presets, key optional, `initial` prop), ModelsScreen.tsx ("Running on this computer" card, "No key", "Add a key").
Decisions: 0034 (local servers without a key).
Tests: tests/connections.rs keyless add/use/delete, key still required for cloud and Anthropic, detect finds/needs-key/skips closed and non-model, skips already added; ignored live test found Bionic. Vitest: dialog presets, optional key, initial server, cloud key required; Models screen offer, needs-key text, No key.
Problems: GateGuard batch trap twice (first edit refused, the rest applied); `ollama list` started Ollama.
Next: push; Jan chat test when the human starts its server.
