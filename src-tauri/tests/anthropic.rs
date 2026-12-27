#![allow(clippy::unwrap_used)]

mod common;

use aidp_lib::gateway::{
    anthropic::Anthropic, provider, ChatEvent, ChatMessage, ChatRequest, ConnectionKind,
    Effort, EffortSupport, ImageInput, LocalOptions, ModelInfo, ModelProvider, ProviderError, Role, ToolCall, ToolOutput, ToolRound,
    ToolSpec, Usage, THINKING_USED_THE_REPLY,
};
use common::{capture, deltas, events, req};
use secrecy::SecretString;
use serde_json::json;
use std::time::{Duration, Instant};
use tauri::ipc::Channel;
use tokio_util::sync::CancellationToken;
use wiremock::matchers::{body_partial_json, header, method, path};
use wiremock::{Match, Mock, MockServer, Request, ResponseTemplate};

fn test_provider(server: &MockServer) -> Anthropic {
    Anthropic::new(
        reqwest::Client::new(),
        format!("{}/v1", server.uri()),
        SecretString::from("sk-ant-test".to_string()),
    )
}

struct SystemKeyOmittedMatcher;

impl Match for SystemKeyOmittedMatcher {
    fn matches(&self, request: &Request) -> bool {
        if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&request.body) {
            val.get("system").is_none()
        } else {
            false
        }
    }
}

#[tokio::test]
async fn sends_an_image_block_before_the_text() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    let p = test_provider(&server);
    let mut request = req();
    request.images = vec![vec![ImageInput {
        mime: "image/jpeg".to_string(),
        data_base64: "/9j/4AAQ".to_string(),
    }]].into();
    let (channel, _) = capture();
    let _ = p.stream_chat(request, channel, CancellationToken::new()).await;

    let requests = server.received_requests().await.unwrap();
    let body: serde_json::Value = serde_json::from_slice(&requests[0].body).unwrap();
    assert_eq!(
        body["messages"][0]["content"],
        json!([
            {"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": "/9j/4AAQ"}},
            {"type": "text", "text": "hi"}
        ])
    );
}

#[tokio::test]
async fn streams_text_deltas_and_usage() {
    let server = MockServer::start().await;
    let body = events(&[
        (
            "message_start",
            r#"{"type":"message_start","message":{"usage":{"input_tokens":25}}}"#,
        ),
        (
            "content_block_start",
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#,
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hel"}}"#,
        ),
        ("ping", r#"{"type":"ping"}"#),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"lo"}}"#,
        ),
        ("content_block_stop", r#"{"type":"content_block_stop","index":0}"#),
        (
            "message_delta",
            r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":12}}"#,
        ),
        ("message_stop", r#"{"type":"message_stop"}"#),
    ]);

    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .and(header("x-api-key", "sk-ant-test"))
        .and(header("anthropic-version", "2026-10-21"))
        .and(body_partial_json(json!({
            "model": "test-model",
            "stream": true,
            "max_tokens": 8192,
            "system": "Be brief.",
            "messages": [{"role": "user", "content": "hi"}]
        })))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "text/event-stream")
                .set_body_string(body),
        )
        .mount(&server)
        .await;

    let p = test_provider(&server);
    let (channel, events_log) = capture();
    let cancel = CancellationToken::new();

    let request = ChatRequest {
        model: "test-model".to_string(),
        messages: vec![
            ChatMessage {
                role: Role::System,
                content: "Be brief.".to_string(),
            },
            ChatMessage {
                role: Role::User,
                content: "hi".to_string(),
            },
        ].into(),
        tools: vec![],
        rounds: vec![],
        images: Default::default(),
        local: Default::default(),
    };

    let reply = p.stream_chat(request, channel, cancel).await.unwrap();

    assert_eq!(deltas(&events_log), vec!["Hel", "lo"]);
    assert_eq!(
        reply.usage,
        Usage {
            tokens_in: Some(25),
            tokens_out: Some(12),
            ..Default::default()
        }
    );
}

#[tokio::test]
async fn system_is_omitted_when_there_is_none() {
    let server = MockServer::start().await;
    let body = events(&[
        (
            "message_start",
            r#"{"type":"message_start","message":{"usage":{"input_tokens":5}}}"#,
        ),
        (
            "message_delta",
            r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":3}}"#,
        ),
        ("message_stop", r#"{"type":"message_stop"}"#),
    ]);

    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .and(header("x-api-key", "sk-ant-test"))
        .and(header("anthropic-version", "2026-10-21"))
        .and(SystemKeyOmittedMatcher)
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "text/event-stream")
                .set_body_string(body),
        )
        .mount(&server)
        .await;

    let p = test_provider(&server);
    let (channel, _) = capture();
    let cancel = CancellationToken::new();

    let res = p.stream_chat(req(), channel, cancel).await;
    assert!(res.is_ok());
}

#[tokio::test]
async fn ignores_unknown_events_and_non_text_deltas() {
    let server = MockServer::start().await;
    let body = events(&[
        (
            "message_start",
            r#"{"type":"message_start","message":{"usage":{"input_tokens":10}}}"#,
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hmm"}}"#,
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{}"}}"#,
        ),
        ("future_event", r#"{"something":"new"}"#),
        (
            "message_delta",
            r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":5}}"#,
        ),
        ("message_stop", r#"{"type":"message_stop"}"#),
    ]);

    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "text/event-stream")
                .set_body_string(body),
        )
        .mount(&server)
        .await;

    let p = test_provider(&server);
    let (channel, events_log) = capture();
    let cancel = CancellationToken::new();

    let reply = p.stream_chat(req(), channel, cancel).await.unwrap();
    assert!(deltas(&events_log).is_empty());
    assert_eq!(
        reply.usage,
        Usage {
            tokens_in: Some(10),
            tokens_out: Some(5),
            ..Default::default()
        }
    );
}

#[tokio::test]
async fn refusal_is_an_error() {
    let server = MockServer::start().await;
    let body = events(&[
        (
            "message_start",
            r#"{"type":"message_start","message":{"usage":{"input_tokens":10}}}"#,
        ),
        (
            "message_delta",
            r#"{"type":"message_delta","delta":{"stop_reason":"refusal"},"usage":{"output_tokens":5}}"#,
        ),
        ("message_stop", r#"{"type":"message_stop"}"#),
    ]);

    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "text/event-stream")
                .set_body_string(body),
        )
        .mount(&server)
        .await;

    let p = test_provider(&server);
    let (channel, _) = capture();
    let cancel = CancellationToken::new();

    let err = p.stream_chat(req(), channel, cancel).await.unwrap_err();
    assert_eq!(
        err,
        ProviderError::Provider {
            message: "The model declined to answer this request.".to_string()
        }
    );
}

#[tokio::test]
async fn malformed_event_is_an_error() {
    let server = MockServer::start().await;
    let body = events(&[
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"x"}}"#,
        ),
        ("content_block_delta", "{not json"),
        ("message_stop", r#"{"type":"message_stop"}"#),
    ]);

    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "text/event-stream")
                .set_body_string(body),
        )
        .mount(&server)
        .await;

    let p = test_provider(&server);
    let (channel, captured) = capture();
    let err = p
        .stream_chat(req(), channel, CancellationToken::new())
        .await
        .unwrap_err();
    assert_eq!(deltas(&captured), vec!["x"]);
    assert_eq!(
        err,
        ProviderError::Provider {
            message: "the provider sent data the app could not read".to_string()
        }
    );
}

#[tokio::test]
async fn closed_channel_stops_the_stream() {
    let server = MockServer::start().await;
    let body = events(&[
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"x"}}"#,
        ),
        ("message_stop", r#"{"type":"message_stop"}"#),
    ]);

    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "text/event-stream")
                .set_body_string(body),
        )
        .mount(&server)
        .await;

    let p = test_provider(&server);
    let closed: Channel<ChatEvent> =
        Channel::new(|_| Err(std::io::Error::other("window closed").into()));
    let err = p
        .stream_chat(req(), closed, CancellationToken::new())
        .await
        .unwrap_err();
    assert_eq!(err, ProviderError::Cancelled);
}

#[tokio::test]
async fn error_event_keeps_deltas_and_maps_the_type() {
    let server = MockServer::start().await;
    let body = events(&[
        (
            "message_start",
            r#"{"type":"message_start","message":{"usage":{"input_tokens":10}}}"#,
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"x"}}"#,
        ),
        (
            "error",
            r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#,
        ),
    ]);

    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "text/event-stream")
                .set_body_string(body),
        )
        .mount(&server)
        .await;

    let p = test_provider(&server);
    let (channel, events_log) = capture();
    let cancel = CancellationToken::new();

    let err = p.stream_chat(req(), channel, cancel).await.unwrap_err();
    assert_eq!(deltas(&events_log), vec!["x"]);
    assert_eq!(
        err,
        ProviderError::Provider {
            message: "Overloaded".to_string()
        }
    );
}

#[test]
fn map_error_type_table() {
    use aidp_lib::gateway::anthropic::map_error_type;

    assert_eq!(
        map_error_type("authentication_error", "bad key"),
        ProviderError::InvalidKey
    );
    assert_eq!(
        map_error_type("permission_error", "no access"),
        ProviderError::InvalidKey
    );
    assert_eq!(
        map_error_type("rate_limit_error", "slow down"),
        ProviderError::RateLimited {
            retry_after_secs: None
        }
    );
    assert_eq!(
        map_error_type("not_found_error", "missing"),
        ProviderError::ModelNotFound
    );
    assert_eq!(
        map_error_type("overloaded_error", "Overloaded"),
        ProviderError::Provider {
            message: "Overloaded".to_string()
        }
    );
    assert_eq!(
        map_error_type("invalid_request_error", "bad request"),
        ProviderError::Provider {
            message: "bad request".to_string()
        }
    );
}

#[tokio::test]
async fn dropped_stream_keeps_deltas_and_errors() {
    let server = MockServer::start().await;
    let body = events(&[
        (
            "message_start",
            r#"{"type":"message_start","message":{"usage":{"input_tokens":10}}}"#,
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hel"}}"#,
        ),
    ]);

    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "text/event-stream")
                .set_body_string(body),
        )
        .mount(&server)
        .await;

    let p = test_provider(&server);
    let (channel, events_log) = capture();
    let cancel = CancellationToken::new();

    let err = p.stream_chat(req(), channel, cancel).await.unwrap_err();
    assert_eq!(deltas(&events_log), vec!["Hel"]);
    assert_eq!(
        err,
        ProviderError::Provider {
            message: "the connection closed before the reply finished".to_string()
        }
    );
}

#[tokio::test]
async fn http_errors_are_mapped() {
    let cases = vec![
        (401, None, "".to_string(), ProviderError::InvalidKey),
        (
            429,
            Some("7"),
            "".to_string(),
            ProviderError::RateLimited {
                retry_after_secs: Some(7),
            },
        ),
        (404, None, "".to_string(), ProviderError::ModelNotFound),
        (
            400,
            None,
            r#"{"type":"error","error":{"type":"invalid_request_error","message":"prompt is too long: 250000 tokens > 200000 maximum"}}"#.to_string(),
            ProviderError::ContextTooLong,
        ),
        (
            529,
            None,
            r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#.to_string(),
            ProviderError::Provider {
                message: "HTTP 529: Overloaded".to_string(),
            },
        ),
    ];

    for (status, retry_after, body, expected_err) in cases {
        let server = MockServer::start().await;
        let mut resp = ResponseTemplate::new(status).set_body_string(body);
        if let Some(ra) = retry_after {
            resp = resp.insert_header("retry-after", ra);
        }

        Mock::given(method("POST"))
            .and(path("/v1/messages"))
            .respond_with(resp)
            .mount(&server)
            .await;

        let p = test_provider(&server);
        let (channel, _) = capture();
        let cancel = CancellationToken::new();

        let err = p.stream_chat(req(), channel, cancel).await.unwrap_err();
        assert_eq!(err, expected_err);
    }
}

#[tokio::test]
async fn stop_cancels_a_waiting_request() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(5)))
        .mount(&server)
        .await;

    let p = test_provider(&server);
    let (channel, _) = capture();
    let cancel = CancellationToken::new();

    let cancel_clone = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        cancel_clone.cancel();
    });

    let start = Instant::now();
    let err = p.stream_chat(req(), channel, cancel).await.unwrap_err();
    let elapsed = start.elapsed();

    assert_eq!(err, ProviderError::Cancelled);
    assert!(
        elapsed < Duration::from_secs(2),
        "expected under 2s, took {elapsed:?}"
    );
}

/// The key rides in `x-api-key`, which reqwest's default redirect policy forwards to any
/// host. The app's client must follow a redirect only within the same origin.
#[tokio::test]
async fn the_key_never_follows_a_redirect_to_another_origin() {
    let a = MockServer::start().await;
    let b = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(
            ResponseTemplate::new(307).insert_header("location", format!("{}/v1/models", b.uri())),
        )
        .mount(&a)
        .await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": [], "has_more": false})))
        .expect(0)
        .mount(&b)
        .await;

    let p = Anthropic::new(
        aidp_lib::gateway::http::client().unwrap(),
        format!("{}/v1", a.uri()),
        SecretString::from("sk-ant-test".to_string()),
    );
    assert!(p.list_models().await.is_err());
    b.verify().await;
}

#[tokio::test]
async fn a_redirect_within_the_same_origin_is_still_followed() {
    let a = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(
            ResponseTemplate::new(307).insert_header("location", format!("{}/v2/models", a.uri())),
        )
        .mount(&a)
        .await;
    Mock::given(method("GET"))
        .and(path("/v2/models"))
        .and(header("x-api-key", "sk-ant-test"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": [], "has_more": false})))
        .mount(&a)
        .await;

    let p = Anthropic::new(
        aidp_lib::gateway::http::client().unwrap(),
        format!("{}/v1", a.uri()),
        SecretString::from("sk-ant-test".to_string()),
    );
    assert_eq!(p.list_models().await.unwrap(), vec![]);
}

#[tokio::test]
async fn list_models_parses_display_name_and_context() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .and(header("x-api-key", "sk-ant-test"))
        .and(header("anthropic-version", "2026-10-21"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [{
                "id": "claude-sonnet-5-5",
                "display_name": "Claude Sonnet 5.5",
                "max_input_tokens": 1000000,
                "type": "model"
            }],
            "has_more": false
        })))
        .mount(&server)
        .await;

    let p = test_provider(&server);
    let models = p.list_models().await.unwrap();

    assert_eq!(
        models,
        vec![ModelInfo {
            id: "claude-sonnet-5-5".to_string(),
            display_name: "Claude Sonnet 5.5".to_string(),
            context_window: Some(1000000),
            supports_tools: Some(true),
            effort_support: None,
        }]
    );
}

#[tokio::test]
async fn list_models_marks_tools_supported() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [
                {
                    "id": "claude-sonnet-5-5",
                    "display_name": "Claude Sonnet 5.5",
                    "type": "model"
                },
                {
                    "id": "claude-haiku-4-5",
                    "display_name": "Claude Haiku 4.5",
                    "type": "model"
                }
            ],
            "has_more": false
        })))
        .mount(&server)
        .await;

    let p = test_provider(&server);
    let models = p.list_models().await.unwrap();
    assert_eq!(models.len(), 2);
    for m in models {
        assert_eq!(m.supports_tools, Some(true));
    }
}

#[tokio::test]
async fn list_models_401_is_invalid_key() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;

    let p = test_provider(&server);
    let err = p.list_models().await.unwrap_err();
    assert_eq!(err, ProviderError::InvalidKey);
}

#[test]
fn factory_builds_the_right_adapter() {
    assert_eq!(
        ConnectionKind::from_db("openai_compat"),
        Some(ConnectionKind::OpenaiCompat)
    );
    assert_eq!(
        ConnectionKind::from_db("anthropic"),
        Some(ConnectionKind::Anthropic)
    );
    assert_eq!(
        ConnectionKind::from_db("ollama"),
        Some(ConnectionKind::Ollama)
    );
    assert_eq!(ConnectionKind::from_db("unknown"), None);

    assert_eq!(ConnectionKind::OpenaiCompat.as_db(), "openai_compat");
    assert_eq!(ConnectionKind::Anthropic.as_db(), "anthropic");
    assert_eq!(ConnectionKind::Ollama.as_db(), "ollama");

    let client = reqwest::Client::new();
    let key = SecretString::from("sk-test".to_string());
    let _openai = provider(
        ConnectionKind::OpenaiCompat,
        client.clone(),
        "https://api.openai.com/v1".to_string(),
        key.clone(),
    );
    let _anthropic = provider(
        ConnectionKind::Anthropic,
        client,
        "https://api.anthropic.com/v1".to_string(),
        key,
    );
}

#[tokio::test]
async fn sends_tools_and_more_tokens() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_string(events(&[
            ("message_stop", r#"{"type":"message_stop"}"#),
        ])))
        .mount(&server)
        .await;

    let p = test_provider(&server);
    let (channel, _) = capture();

    let mut request = req();
    request.tools = vec![ToolSpec {
        name: "read_file".to_string(),
        description: "Read a file".to_string(),
        schema: json!({"type": "object", "properties": {"path": {"type": "string"}}}),
    }];

    p.stream_chat(request, channel, CancellationToken::new())
        .await
        .unwrap();

    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 1);
    let body: serde_json::Value = serde_json::from_slice(&requests[0].body).unwrap();
    assert_eq!(body["max_tokens"], 32000);
    assert_eq!(
        body["tools"][0],
        json!({
            "name": "read_file",
            "description": "Read a file",
            "input_schema": {"type": "object", "properties": {"path": {"type": "string"}}}
        })
    );
}

#[tokio::test]
async fn parses_tool_use_and_keeps_thinking() {
    let server = MockServer::start().await;
    let body = events(&[
        (
            "content_block_start",
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}"#,
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"sig"}}"#,
        ),
        ("content_block_stop", r#"{"type":"content_block_stop","index":0}"#),
        (
            "content_block_start",
            r#"{"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}"#,
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Reading."}}"#,
        ),
        ("content_block_stop", r#"{"type":"content_block_stop","index":1}"#),
        (
            "content_block_start",
            r#"{"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"toolu_1","name":"read_file","input":{}}}"#,
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"{\"path\":"}}"#,
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"\"a.ts\"}"}}"#,
        ),
        ("content_block_stop", r#"{"type":"content_block_stop","index":2}"#),
        (
            "message_delta",
            r#"{"type":"message_delta","delta":{"stop_reason":"tool_use"}}"#,
        ),
        ("message_stop", r#"{"type":"message_stop"}"#),
    ]);
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_string(body))
        .mount(&server)
        .await;

    let p = test_provider(&server);
    let (channel, events_log) = capture();
    let reply = p
        .stream_chat(req(), channel, CancellationToken::new())
        .await
        .unwrap();

    assert_eq!(deltas(&events_log), vec!["Reading."]);
    assert_eq!(
        reply.tool_calls,
        vec![ToolCall {
            id: "toolu_1".to_string(),
            name: "read_file".to_string(),
            input: json!({"path": "a.ts"}),
        }]
    );
    assert_eq!(
        reply.assistant["content"],
        json!([
            {"type": "thinking", "thinking": "", "signature": "sig"},
            {"type": "text", "text": "Reading."},
            {"type": "tool_use", "id": "toolu_1", "name": "read_file", "input": {"path": "a.ts"}}
        ])
    );
}

#[tokio::test]
async fn renders_tool_rounds() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_string(events(&[
            ("message_stop", r#"{"type":"message_stop"}"#),
        ])))
        .mount(&server)
        .await;

    let p = test_provider(&server);
    let (channel, _) = capture();

    let assistant_msg = json!({
        "role": "assistant",
        "content": [
            {"type": "thinking", "thinking": "plan", "signature": "s"},
            {"type": "tool_use", "id": "t1", "name": "read_file", "input": {"path": "a.ts"}},
            {"type": "tool_use", "id": "t2", "name": "read_file", "input": {"path": "b.ts"}}
        ]
    });

    let mut request = req();
    request.rounds = vec![ToolRound {
        assistant: assistant_msg.clone(),
        results: vec![
            ToolOutput {
                call_id: "t1".to_string(),
                content: "a contents".to_string(),
                is_error: false,
            },
            ToolOutput {
                call_id: "t2".to_string(),
                content: "not found".to_string(),
                is_error: true,
            },
        ],
        images: Default::default(),
    }];

    p.stream_chat(request, channel, CancellationToken::new())
        .await
        .unwrap();

    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 1);
    let body: serde_json::Value = serde_json::from_slice(&requests[0].body).unwrap();
    let msgs = body["messages"].as_array().unwrap();

    let len = msgs.len();
    assert!(len >= 2);
    assert_eq!(msgs[len - 2], assistant_msg);
    assert_eq!(
        msgs[len - 1],
        json!({
            "role": "user",
            "content": [
                {
                    "type": "tool_result",
                    "tool_use_id": "t1",
                    "content": "a contents"
                },
                {
                    "type": "tool_result",
                    "tool_use_id": "t2",
                    "content": "not found",
                    "is_error": true
                }
            ]
        })
    );
}

#[tokio::test]
async fn max_tokens_with_tool_use_is_an_error() {
    let server = MockServer::start().await;
    let body = events(&[
        (
            "content_block_start",
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"toolu_1","name":"read_file","input":{}}}"#,
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"path\":"}}"#,
        ),
        (
            "message_delta",
            r#"{"type":"message_delta","delta":{"stop_reason":"max_tokens"}}"#,
        ),
        ("message_stop", r#"{"type":"message_stop"}"#),
    ]);
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_string(body))
        .mount(&server)
        .await;

    let p = test_provider(&server);
    let (channel, _) = capture();
    let err = p
        .stream_chat(req(), channel, CancellationToken::new())
        .await
        .unwrap_err();

    assert_eq!(
        err,
        ProviderError::Provider {
            message: "The reply was cut off before its tool call was complete.".to_string(),
        }
    );
}

#[tokio::test]
async fn redacted_thinking_is_kept() {
    let server = MockServer::start().await;
    let body = events(&[
        (
            "content_block_start",
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"redacted_thinking","data":"redacted-bytes"}}"#,
        ),
        ("content_block_stop", r#"{"type":"content_block_stop","index":0}"#),
        (
            "content_block_start",
            r#"{"type":"content_block_start","index":1,"content_block":{"type":"text","text":"Done."}}"#,
        ),
        ("content_block_stop", r#"{"type":"content_block_stop","index":1}"#),
        (
            "message_delta",
            r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"}}"#,
        ),
        ("message_stop", r#"{"type":"message_stop"}"#),
    ]);
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_string(body))
        .mount(&server)
        .await;

    let p = test_provider(&server);
    let (channel, _) = capture();
    let reply = p
        .stream_chat(req(), channel, CancellationToken::new())
        .await
        .unwrap();

    assert_eq!(
        reply.assistant["content"][0],
        json!({"type": "redacted_thinking", "data": "redacted-bytes"})
    );
}

#[tokio::test]
async fn malformed_content_block_does_not_panic() {
    // A broken proxy at a custom base URL; release builds abort on a panic.
    let server = MockServer::start().await;
    let body = events(&[
        (
            "content_block_start",
            r#"{"type":"content_block_start","index":0,"content_block":"oops"}"#,
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"hi"}}"#,
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hm"}}"#,
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"s"}}"#,
        ),
        ("content_block_stop", r#"{"type":"content_block_stop","index":0}"#),
        (
            "message_delta",
            r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"}}"#,
        ),
        ("message_stop", r#"{"type":"message_stop"}"#),
    ]);
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_string(body))
        .mount(&server)
        .await;

    let p = test_provider(&server);
    let (channel, _) = capture();
    let reply = p
        .stream_chat(req(), channel, CancellationToken::new())
        .await
        .unwrap();

    assert_eq!(reply.assistant["content"][0], json!("oops"));
}


/// A round's images follow its tool_result blocks in the same user message.
#[tokio::test]
async fn round_images_follow_the_tool_results() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_string(events(&[(
            "message_stop",
            r#"{"type":"message_stop"}"#,
        )])))
        .mount(&server)
        .await;

    let mut request = req();
    request.rounds = vec![ToolRound {
        assistant: json!({"role": "assistant", "content": [
            {"type": "tool_use", "id": "t1", "name": "mcp__browser__browser_take_screenshot", "input": {}}
        ]}),
        results: vec![ToolOutput {
            call_id: "t1".to_string(),
            content: "[image image/png]".to_string(),
            is_error: false,
        }],
        images: vec![ImageInput {
            mime: "image/png".to_string(),
            data_base64: "iVBORw0KGgo=".to_string(),
        }].into(),
    }];
    let (channel, _) = capture();
    test_provider(&server)
        .stream_chat(request, channel, CancellationToken::new())
        .await
        .unwrap();

    let requests = server.received_requests().await.unwrap();
    let body: serde_json::Value = serde_json::from_slice(&requests[0].body).unwrap();
    let msgs = body["messages"].as_array().unwrap();
    assert_eq!(
        msgs[msgs.len() - 1],
        json!({
            "role": "user",
            "content": [
                {"type": "tool_result", "tool_use_id": "t1", "content": "[image image/png]"},
                {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "iVBORw0KGgo="}}
            ]
        })
    );
}

#[tokio::test]
async fn list_models_reads_effort_support() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [
                { "id": "a", "capabilities": { "effort": { "supported": true } } },
                { "id": "b", "capabilities": { "effort": { "supported": false } } },
                { "id": "c" }
            ],
            "has_more": false
        })))
        .mount(&server)
        .await;

    let models = test_provider(&server).list_models().await.unwrap();
    let support: Vec<_> = models.iter().map(|m| m.effort_support.as_deref()).collect();
    assert_eq!(support, vec![Some("levels"), Some("none"), None]);
}

fn effort_req(effort: Option<Effort>, support: Option<EffortSupport>) -> ChatRequest {
    let mut r = req();
    r.local = LocalOptions {
        effort,
        effort_support: support,
        ..Default::default()
    };
    r
}

async fn sent_bodies(server: &MockServer) -> Vec<serde_json::Value> {
    server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .map(|r| serde_json::from_slice(&r.body).unwrap())
        .collect()
}

fn ok_stop() -> ResponseTemplate {
    ResponseTemplate::new(200)
        .set_body_string(events(&[("message_stop", r#"{"type":"message_stop"}"#)]))
}

#[tokio::test]
async fn sends_output_config_effort_only_when_set() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ok_stop())
        .mount(&server)
        .await;
    let p = test_provider(&server);
    for r in [
        effort_req(Some(Effort::Medium), Some(EffortSupport::Levels)),
        effort_req(Some(Effort::High), Some(EffortSupport::Levels)),
        effort_req(None, Some(EffortSupport::Levels)),
        effort_req(Some(Effort::High), Some(EffortSupport::None)),
    ] {
        let (channel, _) = capture();
        p.stream_chat(r, channel, CancellationToken::new()).await.unwrap();
    }
    let sent = sent_bodies(&server).await;
    assert_eq!(sent[0]["output_config"], json!({"effort": "medium"}));
    assert_eq!(sent[0]["max_tokens"], 8192);
    assert_eq!(sent[1]["output_config"], json!({"effort": "high"}));
    assert_eq!(sent[1]["max_tokens"], 32000);
    assert!(sent[2].get("output_config").is_none());
    assert_eq!(sent[2]["max_tokens"], 8192);
    assert!(sent[3].get("output_config").is_none());
    assert_eq!(sent[3]["max_tokens"], 8192);
}

#[tokio::test]
async fn anthropic_effort_refused_by_name_is_dropped_once() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .and(body_partial_json(json!({ "output_config": { "effort": "low" } })))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "type": "error",
            "error": {"type": "invalid_request_error", "message": "output_config.effort: not supported for this model"}
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ok_stop())
        .mount(&server)
        .await;
    let p = test_provider(&server);
    let (channel, _) = capture();
    let reply = p
        .stream_chat(effort_req(Some(Effort::Low), None), channel, CancellationToken::new())
        .await
        .unwrap();
    assert!(reply.usage.effort_ignored);
    let sent = sent_bodies(&server).await;
    assert_eq!(sent.len(), 2);
    assert!(sent[1].get("output_config").is_none());
}

#[tokio::test]
async fn anthropic_thinking_used_the_whole_reply() {
    let server = MockServer::start().await;
    let body = events(&[
        (
            "content_block_start",
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}"#,
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"sig"}}"#,
        ),
        ("content_block_stop", r#"{"type":"content_block_stop","index":0}"#),
        (
            "message_delta",
            r#"{"type":"message_delta","delta":{"stop_reason":"max_tokens"}}"#,
        ),
        ("message_stop", r#"{"type":"message_stop"}"#),
    ]);
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_string(body))
        .mount(&server)
        .await;
    let p = test_provider(&server);
    let (channel, _) = capture();
    let err = p
        .stream_chat(req(), channel, CancellationToken::new())
        .await
        .unwrap_err();
    match err {
        ProviderError::Provider { message } => assert_eq!(message, THINKING_USED_THE_REPLY),
        other => panic!("unexpected {other:?}"),
    }
}

fn tool_req() -> ChatRequest {
    let mut r = req();
    r.tools = vec![ToolSpec {
        name: "read_file".to_string(),
        description: "Read a file".to_string(),
        schema: json!({"type": "object", "properties": {}}),
    }];
    r
}

#[tokio::test]
async fn agent_requests_are_cached_and_cached_tokens_count() {
    let server = MockServer::start().await;
    let body = events(&[
        (
            "message_start",
            r#"{"type":"message_start","message":{"usage":{"input_tokens":10,"cache_read_input_tokens":90,"cache_creation_input_tokens":5}}}"#,
        ),
        ("message_stop", r#"{"type":"message_stop"}"#),
    ]);
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_string(body))
        .mount(&server)
        .await;
    let p = test_provider(&server);
    let (channel, _) = capture();
    let reply = p.stream_chat(tool_req(), channel, CancellationToken::new()).await.unwrap();
    assert_eq!(reply.usage.tokens_in, Some(105));
    let (channel, _) = capture();
    p.stream_chat(req(), channel, CancellationToken::new()).await.unwrap();

    let sent = sent_bodies(&server).await;
    assert_eq!(sent[0]["cache_control"], json!({"type": "ephemeral"}));
    // A plain chat message may never be followed up: storing it would only cost more.
    assert!(sent[1].get("cache_control").is_none());
}

#[tokio::test]
async fn cache_control_refused_by_name_is_dropped_once() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .and(body_partial_json(json!({ "cache_control": { "type": "ephemeral" } })))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "type": "error",
            "error": {"type": "invalid_request_error", "message": "cache_control: Extra inputs are not permitted"}
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ok_stop())
        .mount(&server)
        .await;
    let p = test_provider(&server);
    let mut request = tool_req();
    request.local.effort = Some(Effort::Low);
    let (channel, _) = capture();
    let reply = p.stream_chat(request, channel, CancellationToken::new()).await.unwrap();

    assert!(!reply.usage.effort_ignored);
    let sent = sent_bodies(&server).await;
    assert_eq!(sent.len(), 2);
    assert!(sent[1].get("cache_control").is_none());
    assert_eq!(sent[1]["output_config"], json!({"effort": "low"}));
}

/// Not an error: an error would leave the text out of what the model gets next.
#[tokio::test]
async fn a_text_reply_cut_by_the_limit_is_kept_and_says_so() {
    let server = MockServer::start().await;
    let body = events(&[
        (
            "content_block_start",
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#,
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Half an ans"}}"#,
        ),
        (
            "message_delta",
            r#"{"type":"message_delta","delta":{"stop_reason":"max_tokens"}}"#,
        ),
        ("message_stop", r#"{"type":"message_stop"}"#),
    ]);
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_string(body))
        .mount(&server)
        .await;
    let p = test_provider(&server);
    let (channel, log) = capture();
    let reply = p.stream_chat(req(), channel, CancellationToken::new()).await.unwrap();

    assert_eq!(deltas(&log), ["Half an ans"]);
    assert!(reply.usage.cut_off);
}
