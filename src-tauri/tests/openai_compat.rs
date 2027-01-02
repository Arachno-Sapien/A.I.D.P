#![allow(clippy::unwrap_used)]

mod common;

use aidp_lib::gateway::{
    openai_compat::OpenAiCompat, url::ReasoningEcho, Effort, EffortSupport, ImageInput, LocalOptions, ModelProvider, ProviderError, ToolCall, ToolOutput,
    ToolRound, ToolSpec, Usage, THINKING_USED_THE_REPLY,
};
use common::{capture, deltas, req, sse};
use secrecy::SecretString;
use serde_json::json;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;
use wiremock::matchers::{body_partial_json, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn provider(server: &MockServer) -> OpenAiCompat {
    OpenAiCompat::new(
        reqwest::Client::new(),
        format!("{}/v1", server.uri()),
        SecretString::from("sk-test".to_string()),
    )
}

#[tokio::test]
async fn streams_deltas_and_returns_usage() {
    let server = MockServer::start().await;
    let body = sse(&[
        r#"{"choices":[{"delta":{"content":"Hel"}}]}"#,
        r#"{"choices":[{"delta":{"content":"lo"}}]}"#,
        r#"{"choices":[],"usage":{"prompt_tokens":5,"completion_tokens":2}}"#,
        "[DONE]",
    ]);

    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(header("authorization", "Bearer sk-test"))
        .and(body_partial_json(json!({
            "model": "test-model",
            "stream": true
        })))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "text/event-stream")
                .set_body_string(body),
        )
        .mount(&server)
        .await;

    let p = provider(&server);
    let (channel, events) = capture();
    let cancel = CancellationToken::new();

    let reply = p.stream_chat(req(), channel, cancel).await.unwrap();

    assert_eq!(deltas(&events), vec!["Hel", "lo"]);
    assert_eq!(
        reply.usage,
        Usage {
            tokens_in: Some(5),
            tokens_out: Some(2),
            ..Default::default()
        }
    );
}

#[tokio::test]
async fn invalid_key_on_401() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;

    let p = provider(&server);
    let (channel, events) = capture();
    let cancel = CancellationToken::new();

    let err = p.stream_chat(req(), channel, cancel).await.unwrap_err();
    assert_eq!(err, ProviderError::InvalidKey);
    assert!(events.lock().unwrap().is_empty());
}

#[tokio::test]
async fn rate_limited_with_retry_after() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "7"))
        .mount(&server)
        .await;

    let p = provider(&server);
    let (channel, _) = capture();
    let cancel = CancellationToken::new();

    let err = p.stream_chat(req(), channel, cancel).await.unwrap_err();
    assert_eq!(
        err,
        ProviderError::RateLimited {
            retry_after_secs: Some(7)
        }
    );
}

#[tokio::test]
async fn model_not_found_on_404() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;

    let p = provider(&server);
    let (channel, _) = capture();
    let cancel = CancellationToken::new();

    let err = p.stream_chat(req(), channel, cancel).await.unwrap_err();
    assert_eq!(err, ProviderError::ModelNotFound);
}

#[tokio::test]
async fn context_too_long_on_400() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "error": {
                "code": "context_length_exceeded",
                "message": "too long"
            }
        })))
        .mount(&server)
        .await;

    let p = provider(&server);
    let (channel, _) = capture();
    let cancel = CancellationToken::new();

    let err = p.stream_chat(req(), channel, cancel).await.unwrap_err();
    assert_eq!(err, ProviderError::ContextTooLong);
}

#[tokio::test]
async fn dropped_stream_keeps_deltas_and_errors() {
    let server = MockServer::start().await;
    let body = sse(&[r#"{"choices":[{"delta":{"content":"Hel"}}]}"#]);

    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "text/event-stream")
                .set_body_string(body),
        )
        .mount(&server)
        .await;

    let p = provider(&server);
    let (channel, events) = capture();
    let cancel = CancellationToken::new();

    let err = p.stream_chat(req(), channel, cancel).await.unwrap_err();
    assert_eq!(deltas(&events), vec!["Hel"]);
    assert_eq!(
        err,
        ProviderError::Provider {
            message: "the connection closed before the reply finished".to_string()
        }
    );
}

#[tokio::test]
async fn offline_when_nothing_listens() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);

    let p = OpenAiCompat::new(
        reqwest::Client::new(),
        format!("http://127.0.0.1:{port}/v1"),
        SecretString::from("sk-test".to_string()),
    );
    let (channel, _) = capture();
    let cancel = CancellationToken::new();

    let err = p.stream_chat(req(), channel, cancel).await.unwrap_err();
    assert_eq!(err, ProviderError::Offline);
}

#[tokio::test]
async fn stop_cancels_a_waiting_request() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(5)))
        .mount(&server)
        .await;

    let p = provider(&server);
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


#[tokio::test]
async fn provider_error_inside_stream_is_reported() {
    let server = MockServer::start().await;
    let body = sse(&[
        r#"{"choices":[{"delta":{"content":"Hel"}}]}"#,
        r#"{"error":{"code":"server_error","message":"Provider disconnected"},"choices":[{"index":0,"delta":{"content":""},"finish_reason":"error"}]}"#,
        "[DONE]",
    ]);

    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "text/event-stream")
                .set_body_string(body),
        )
        .mount(&server)
        .await;

    let (channel, events) = capture();
    let result = provider(&server)
        .stream_chat(req(), channel, CancellationToken::new())
        .await;

    assert_eq!(deltas(&events), vec!["Hel"]);
    assert_eq!(
        result,
        Err(ProviderError::Provider {
            message: "Provider disconnected".to_string()
        })
    );
}

#[tokio::test]
async fn list_models_parses_ids_names_and_context() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .and(header("authorization", "Bearer sk-test"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [
                {"id": "b/model-b", "name": "Model B", "context_length": 128000},
                {"id": "a-model"}
            ]
        })))
        .mount(&server)
        .await;

    let p = provider(&server);
    let models = p.list_models().await.unwrap();
    assert_eq!(
        models,
        vec![
            aidp_lib::gateway::ModelInfo {
                id: "a-model".to_string(),
                display_name: "a-model".to_string(),
                context_window: None,
                supports_tools: None,
                effort_support: None,
            },
            aidp_lib::gateway::ModelInfo {
                id: "b/model-b".to_string(),
                display_name: "Model B".to_string(),
                context_window: Some(128000),
                supports_tools: None,
                effort_support: None,
            },
        ]
    );
}

#[tokio::test]
async fn list_models_reads_supported_parameters() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "data": [
                {
                    "id": "model-tools",
                    "name": "Model with Tools",
                    "supported_parameters": ["tools", "temperature"]
                },
                {
                    "id": "model-no-tools",
                    "name": "Model without Tools",
                    "supported_parameters": ["temperature"]
                },
                {
                    "id": "model-unknown",
                    "name": "Model Unknown"
                }
            ]
        })))
        .mount(&server)
        .await;

    let p = provider(&server);
    let models = p.list_models().await.unwrap();
    assert_eq!(models.len(), 3);
    let m1 = models.iter().find(|m| m.id == "model-tools").unwrap();
    let m2 = models.iter().find(|m| m.id == "model-no-tools").unwrap();
    let m3 = models.iter().find(|m| m.id == "model-unknown").unwrap();
    assert_eq!(m1.supports_tools, Some(true));
    assert_eq!(m2.supports_tools, Some(false));
    assert_eq!(m3.supports_tools, None);
}

#[tokio::test]
async fn list_models_401_is_invalid_key() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;

    let p = provider(&server);
    let err = p.list_models().await.unwrap_err();
    assert_eq!(err, ProviderError::InvalidKey);
}

#[tokio::test]
async fn list_models_404_points_at_base_url() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;

    let p = provider(&server);
    let err = p.list_models().await.unwrap_err();
    match err {
        ProviderError::Provider { message } => {
            assert!(message.contains("base URL"), "message was: {message}");
        }
        _ => panic!("unexpected error: {err:?}"),
    }
}

#[tokio::test]
async fn list_models_empty_is_ok() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": []})))
        .mount(&server)
        .await;

    let p = provider(&server);
    let models = p.list_models().await.unwrap();
    assert!(models.is_empty());
}

#[tokio::test]
async fn test_connection_follows_list_models() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": []})))
        .up_to_n_times(1)
        .mount(&server)
        .await;

    let p = provider(&server);
    assert!(p.test_connection().await.is_ok());

    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;

    assert_eq!(
        p.test_connection().await.unwrap_err(),
        ProviderError::InvalidKey
    );
}

#[tokio::test]
async fn sends_an_image_url_part_with_an_image() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string(sse(&[
            r#"{"choices":[{"delta":{"content":"ok"}}]}"#,
            "[DONE]",
        ])))
        .mount(&server)
        .await;
    let p = provider(&server);

    let mut with_image = req();
    with_image.images = vec![vec![ImageInput {
        mime: "image/png".to_string(),
        data_base64: "iVBORw0KGgo=".to_string(),
    }]].into();
    let (channel, _) = capture();
    p.stream_chat(with_image, channel, CancellationToken::new())
        .await
        .unwrap();
    let (channel, _) = capture();
    p.stream_chat(req(), channel, CancellationToken::new())
        .await
        .unwrap();

    let requests = server.received_requests().await.unwrap();
    let body: serde_json::Value = serde_json::from_slice(&requests[0].body).unwrap();
    assert_eq!(
        body["messages"][0]["content"],
        json!([
            {"type": "text", "text": "hi"},
            {"type": "image_url", "image_url": {"url": "data:image/png;base64,iVBORw0KGgo="}}
        ])
    );
    // Without images the content stays a plain string, as before.
    let plain: serde_json::Value = serde_json::from_slice(&requests[1].body).unwrap();
    assert_eq!(plain["messages"][0]["content"], "hi");
}

#[tokio::test]
async fn sends_tools_only_when_given() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string(sse(&[
            r#"{"choices":[{"delta":{"content":"ok"}}]}"#,
            "[DONE]",
        ])))
        .mount(&server)
        .await;

    let p = provider(&server);
    let (channel, _) = capture();
    // 1. Without tools: body has no "tools" key
    let mut request_no_tools = req();
    request_no_tools.tools = vec![];
    p.stream_chat(request_no_tools, channel, CancellationToken::new())
        .await
        .unwrap();

    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 1);
    let body_no_tools: serde_json::Value = serde_json::from_slice(&requests[0].body).unwrap();
    assert!(body_no_tools.get("tools").is_none());

    // 2. With two specs:
    let (channel2, _) = capture();
    let mut request_with_tools = req();
    request_with_tools.tools = vec![
        ToolSpec {
            name: "list_files".to_string(),
            description: "List files".to_string(),
            schema: json!({"type": "object", "properties": {"path": {"type": "string"}}}),
        },
        ToolSpec {
            name: "read_file".to_string(),
            description: "Read a file".to_string(),
            schema: json!({"type": "object", "properties": {"path": {"type": "string"}}, "required": ["path"]}),
        },
    ];
    p.stream_chat(request_with_tools, channel2, CancellationToken::new())
        .await
        .unwrap();

    let requests2 = server.received_requests().await.unwrap();
    assert_eq!(requests2.len(), 2);
    let body_with_tools: serde_json::Value = serde_json::from_slice(&requests2[1].body).unwrap();
    let tools = body_with_tools.get("tools").unwrap().as_array().unwrap();
    assert_eq!(tools.len(), 2);
    assert_eq!(tools[1]["function"]["name"], "read_file");
    assert_eq!(
        tools[1]["function"]["parameters"],
        json!({"type": "object", "properties": {"path": {"type": "string"}}, "required": ["path"]})
    );
}

#[tokio::test]
async fn parses_streamed_tool_calls() {
    let server = MockServer::start().await;
    let body = sse(&[
        r#"{"choices":[{"delta":{"content":"Let me check."}}]}"#,
        r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","type":"function","function":{"name":"read_file","arguments":"{\"pa"}}]}}]}"#,
        r#"{"choices":[{"delta":{"tool_calls":[{"index":1,"id":"call_2","type":"function","function":{"name":"list_files","arguments":"{\"path\":\"dir\"}"}}]}}]}"#,
        r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"th\":\"a.ts\"}"}}]}}]}"#,
        r#"{"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#,
        "[DONE]",
    ]);
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string(body))
        .mount(&server)
        .await;

    let p = provider(&server);
    let (channel, events) = capture();
    let reply = p
        .stream_chat(req(), channel, CancellationToken::new())
        .await
        .unwrap();

    assert_eq!(deltas(&events), vec!["Let me check."]);
    assert_eq!(
        reply.tool_calls,
        vec![
            ToolCall {
                id: "call_1".to_string(),
                name: "read_file".to_string(),
                input: json!({"path": "a.ts"}),
            },
            ToolCall {
                id: "call_2".to_string(),
                name: "list_files".to_string(),
                input: json!({"path": "dir"}),
            },
        ]
    );
    assert_eq!(
        reply.assistant,
        json!({
            "role": "assistant",
            "content": "Let me check.",
            "tool_calls": [
                {
                    "id": "call_1",
                    "type": "function",
                    "function": {
                        "name": "read_file",
                        "arguments": "{\"path\":\"a.ts\"}"
                    }
                },
                {
                    "id": "call_2",
                    "type": "function",
                    "function": {
                        "name": "list_files",
                        "arguments": "{\"path\":\"dir\"}"
                    }
                }
            ]
        })
    );
}

#[tokio::test]
async fn tool_calls_with_stop_and_no_ids() {
    let server = MockServer::start().await;
    let body = sse(&[
        r#"{"choices":[{"delta":{"tool_calls":[{"function":{"name":"list_files","arguments":"{}"}}]}}]}"#,
        r#"{"choices":[{"delta":{},"finish_reason":"stop"}]}"#,
        "[DONE]",
    ]);
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string(body))
        .mount(&server)
        .await;

    let p = provider(&server);
    let (channel, _) = capture();
    let reply = p
        .stream_chat(req(), channel, CancellationToken::new())
        .await
        .unwrap();

    assert_eq!(
        reply.tool_calls,
        vec![ToolCall {
            id: "call_0".to_string(),
            name: "list_files".to_string(),
            input: json!({}),
        }]
    );
}

#[tokio::test]
async fn keeps_extra_tool_call_fields() {
    let server = MockServer::start().await;
    let body = sse(&[
        r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","type":"function","function":{"name":"fn1","arguments":"{}"},"extra_content":{"google":{"thought_signature":"sig"}}}]}}]}"#,
        r#"{"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#,
        "[DONE]",
    ]);
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string(body))
        .mount(&server)
        .await;

    let p = provider(&server);
    let (channel, _) = capture();
    let reply = p
        .stream_chat(req(), channel, CancellationToken::new())
        .await
        .unwrap();

    assert_eq!(
        reply.assistant["tool_calls"][0]["extra_content"],
        json!({"google": {"thought_signature": "sig"}})
    );
}

#[tokio::test]
async fn invalid_arguments_stay_a_string() {
    let server = MockServer::start().await;
    let body = sse(&[
        r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","type":"function","function":{"name":"fn1","arguments":"{bad"}}]}}]}"#,
        r#"{"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#,
        "[DONE]",
    ]);
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string(body))
        .mount(&server)
        .await;

    let p = provider(&server);
    let (channel, _) = capture();
    let reply = p
        .stream_chat(req(), channel, CancellationToken::new())
        .await
        .unwrap();

    assert_eq!(
        reply.tool_calls[0].input,
        serde_json::Value::String("{bad".to_string())
    );
}

#[tokio::test]
async fn blank_arguments_mean_no_arguments() {
    // Some providers send "" for a call without arguments.
    let server = MockServer::start().await;
    let body = sse(&[
        r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","type":"function","function":{"name":"list_files","arguments":""}}]}}]}"#,
        r#"{"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#,
        "[DONE]",
    ]);
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string(body))
        .mount(&server)
        .await;

    let p = provider(&server);
    let (channel, _) = capture();
    let reply = p
        .stream_chat(req(), channel, CancellationToken::new())
        .await
        .unwrap();

    assert_eq!(reply.tool_calls[0].input, serde_json::json!({}));
    assert_eq!(reply.assistant["tool_calls"][0]["function"]["arguments"], "{}");
}

#[tokio::test]
async fn cut_off_tool_call_is_an_error() {
    let server = MockServer::start().await;
    let body = sse(&[
        r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","type":"function","function":{"name":"fn1","arguments":"{\"a\":1"}}]}}]}"#,
        r#"{"choices":[{"delta":{},"finish_reason":"length"}]}"#,
        "[DONE]",
    ]);
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string(body))
        .mount(&server)
        .await;

    let p = provider(&server);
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
async fn renders_tool_rounds() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string(sse(&[
            r#"{"choices":[{"delta":{"content":"done"}}]}"#,
            "[DONE]",
        ])))
        .mount(&server)
        .await;

    let p = provider(&server);
    let (channel, _) = capture();

    let mut request = req();
    request.rounds = vec![ToolRound {
        assistant: json!({
            "role": "assistant",
            "content": null,
            "tool_calls": [
                {
                    "id": "call_1",
                    "type": "function",
                    "function": {"name": "read_file", "arguments": "{\"path\":\"a.ts\"}"}
                },
                {
                    "id": "call_2",
                    "type": "function",
                    "function": {"name": "read_file", "arguments": "{\"path\":\"missing.ts\"}"}
                }
            ]
        }),
        results: vec![
            ToolOutput {
                call_id: "call_1".to_string(),
                content: "file contents".to_string(),
                is_error: false,
            },
            ToolOutput {
                call_id: "call_2".to_string(),
                content: "file not found".to_string(),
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
    let msgs = body.get("messages").unwrap().as_array().unwrap();

    let len = msgs.len();
    assert!(len >= 3);
    assert_eq!(msgs[len - 3]["role"], "assistant");
    assert_eq!(msgs[len - 2]["role"], "tool");
    assert_eq!(msgs[len - 2]["tool_call_id"], "call_1");
    assert_eq!(msgs[len - 2]["content"], "file contents");
    assert_eq!(msgs[len - 1]["role"], "tool");
    assert_eq!(msgs[len - 1]["tool_call_id"], "call_2");
    assert_eq!(msgs[len - 1]["content"], "Error: file not found");
}

fn png() -> ImageInput {
    ImageInput {
        mime: "image/png".to_string(),
        data_base64: "iVBORw0KGgo=".to_string(),
    }
}

/// Tool messages take text only, so a round's images follow its results as a user message.
#[tokio::test]
async fn round_images_follow_the_tool_results() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string(sse(&["[DONE]"])))
        .mount(&server)
        .await;

    let mut request = req();
    request.rounds = vec![ToolRound {
        assistant: json!({"role": "assistant", "content": null, "tool_calls": []}),
        results: vec![ToolOutput {
            call_id: "call_1".to_string(),
            content: "[image image/png]".to_string(),
            is_error: false,
        }],
        images: [png()].into(),
    }];
    let (channel, _) = capture();
    provider(&server)
        .stream_chat(request, channel, CancellationToken::new())
        .await
        .unwrap();

    let requests = server.received_requests().await.unwrap();
    let body: serde_json::Value = serde_json::from_slice(&requests[0].body).unwrap();
    let msgs = body["messages"].as_array().unwrap();
    let len = msgs.len();
    assert_eq!(msgs[len - 2]["role"], "tool");
    assert_eq!(
        msgs[len - 1],
        json!({
            "role": "user",
            "content": [
                {"type": "text", "text": "Images from the tool results above:"},
                {"type": "image_url", "image_url": {"url": "data:image/png;base64,iVBORw0KGgo="}}
            ]
        })
    );
}

#[tokio::test]
async fn asks_for_usage_in_the_stream() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(body_partial_json(json!({
            "stream_options": { "include_usage": true }
        })))
        .respond_with(ResponseTemplate::new(200).set_body_string(sse(&[
            r#"{"choices":[{"delta":{"content":"ok"}}],"usage":null}"#,
            r#"{"choices":[],"usage":{"prompt_tokens":11,"completion_tokens":3}}"#,
            "[DONE]",
        ])))
        .mount(&server)
        .await;

    let p = provider(&server);
    let (channel, _) = capture();
    let reply = p
        .stream_chat(req(), channel, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(
        reply.usage,
        Usage {
            tokens_in: Some(11),
            tokens_out: Some(3),
            ..Default::default()
        }
    );
}

#[tokio::test]
async fn no_usage_chunk_means_no_usage() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string(sse(&[
            r#"{"choices":[{"delta":{"content":"ok"}}]}"#,
            "[DONE]",
        ])))
        .mount(&server)
        .await;

    let p = provider(&server);
    let (channel, _) = capture();
    let reply = p
        .stream_chat(req(), channel, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(reply.usage, Usage::default());
}

#[tokio::test]
async fn retries_once_without_stream_options_when_refused() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(body_partial_json(json!({ "stream_options": { "include_usage": true } })))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "error": { "message": "Unrecognized key(s) in object: 'stream_options'" }
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string(sse(&[
            r#"{"choices":[{"delta":{"content":"ok"}}]}"#,
            "[DONE]",
        ])))
        .mount(&server)
        .await;

    let p = provider(&server);
    let (channel, events) = capture();
    p.stream_chat(req(), channel, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(deltas(&events), vec!["ok"]);

    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 2);
    let retry: serde_json::Value = serde_json::from_slice(&requests[1].body).unwrap();
    assert!(retry.get("stream_options").is_none());
    assert_eq!(retry["stream"], true);
}

#[tokio::test]
async fn other_400s_are_not_retried() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "error": { "message": "temperature must be at most 2" }
        })))
        .mount(&server)
        .await;

    let p = provider(&server);
    let (channel, _) = capture();
    let err = p
        .stream_chat(req(), channel, CancellationToken::new())
        .await
        .unwrap_err();
    assert_eq!(
        err,
        ProviderError::Provider {
            message: "HTTP 400: temperature must be at most 2".to_string()
        }
    );
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}

async fn reasoning_reply(echo: ReasoningEcho, chunks: &[&str]) -> (Vec<String>, serde_json::Value) {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string(sse(chunks)))
        .mount(&server)
        .await;
    let p = OpenAiCompat::with_echo(
        reqwest::Client::new(),
        format!("{}/v1", server.uri()),
        SecretString::from("sk-test".to_string()),
        echo,
    );
    let (channel, events) = capture();
    let reply = p
        .stream_chat(req(), channel, CancellationToken::new())
        .await
        .unwrap();
    (deltas(&events), reply.assistant)
}

const TOOL_CHUNK: &str = r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","type":"function","function":{"name":"fn1","arguments":"{}"}}]}}]}"#;

#[tokio::test]
async fn deepseek_reasoning_is_kept_for_replay_not_shown() {
    let (shown, assistant) = reasoning_reply(
        ReasoningEcho::DeepSeek,
        &[
            r#"{"choices":[{"delta":{"reasoning_content":"think 1"}}]}"#,
            r#"{"choices":[{"delta":{"reasoning_content":" think 2"}}]}"#,
            TOOL_CHUNK,
            "[DONE]",
        ],
    )
    .await;
    assert!(shown.is_empty());
    assert_eq!(assistant["reasoning_content"], "think 1 think 2");
}

#[tokio::test]
async fn openrouter_reasoning_details_are_kept_in_order() {
    let (_, assistant) = reasoning_reply(
        ReasoningEcho::OpenRouter,
        &[
            r#"{"choices":[{"delta":{"reasoning_details":[{"type":"reasoning.text","text":"a","index":0}]}}]}"#,
            r#"{"choices":[{"delta":{"reasoning_details":[{"type":"reasoning.text","text":"b","index":0}]}}]}"#,
            TOOL_CHUNK,
            "[DONE]",
        ],
    )
    .await;
    assert_eq!(
        assistant["reasoning_details"],
        json!([{"type":"reasoning.text","text":"ab","index":0}])
    );
}

#[tokio::test]
async fn other_hosts_send_no_reasoning_back() {
    let (_, assistant) = reasoning_reply(
        ReasoningEcho::None,
        &[
            r#"{"choices":[{"delta":{"reasoning_content":"think"}}]}"#,
            r#"{"choices":[{"delta":{"reasoning_details":[{"type":"reasoning.text","text":"a","index":0}]}}]}"#,
            TOOL_CHUNK,
            "[DONE]",
        ],
    )
    .await;
    assert!(assistant.get("reasoning_content").is_none());
    assert!(assistant.get("reasoning_details").is_none());
}

#[tokio::test]
async fn reasoning_never_reaches_content() {
    let (shown, assistant) = reasoning_reply(
        ReasoningEcho::None,
        &[
            r#"{"choices":[{"delta":{"reasoning":"x","content":"answer"}}]}"#,
            "[DONE]",
        ],
    )
    .await;
    assert_eq!(shown, vec!["answer"]);
    assert_eq!(assistant["content"], "answer");
}

#[tokio::test]
async fn openrouter_supported_parameters_give_effort_support() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "data": [
                { "id": "a", "supported_parameters": ["tools", "reasoning"] },
                { "id": "b", "supported_parameters": ["tools"] },
                { "id": "c" }
            ]
        })))
        .mount(&server)
        .await;

    let models = provider(&server).list_models().await.unwrap();
    let support: Vec<_> = models.iter().map(|m| m.effort_support.as_deref()).collect();
    assert_eq!(support, vec![Some("levels"), Some("none"), None]);
}

fn ok_stream() -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_string(sse(&[
        r#"{"choices":[{"delta":{"content":"ok"}}]}"#,
        "[DONE]",
    ]))
}

async fn bodies(server: &MockServer) -> Vec<serde_json::Value> {
    server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .map(|r| serde_json::from_slice(&r.body).unwrap())
        .collect()
}

fn req_with(effort: Option<Effort>, support: Option<EffortSupport>) -> aidp_lib::gateway::ChatRequest {
    let mut r = req();
    r.local = LocalOptions {
        effort,
        effort_support: support,
        ..Default::default()
    };
    r
}

#[tokio::test]
async fn sends_reasoning_effort_only_when_set() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ok_stream())
        .mount(&server)
        .await;
    let p = provider(&server);
    for r in [
        req_with(Some(Effort::High), None),
        req_with(None, None),
        req_with(Some(Effort::High), Some(EffortSupport::None)),
    ] {
        let (channel, _) = capture();
        p.stream_chat(r, channel, CancellationToken::new()).await.unwrap();
    }
    let sent = bodies(&server).await;
    assert_eq!(sent[0]["reasoning_effort"], "high");
    assert!(sent[1].get("reasoning_effort").is_none());
    assert!(sent[2].get("reasoning_effort").is_none());
}

#[tokio::test]
async fn effort_refused_by_name_is_dropped_once() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(body_partial_json(json!({ "reasoning_effort": "high" })))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "error": { "message": "Invalid 'reasoning_effort' for non-reasoning model" }
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ok_stream())
        .mount(&server)
        .await;
    let p = provider(&server);
    let (channel, _) = capture();
    let reply = p
        .stream_chat(req_with(Some(Effort::High), None), channel, CancellationToken::new())
        .await
        .unwrap();
    assert!(reply.usage.effort_ignored);
    let sent = bodies(&server).await;
    assert_eq!(sent.len(), 2);
    assert!(sent[1].get("reasoning_effort").is_none());
}

#[tokio::test]
async fn other_400s_keep_the_effort_error() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "error": { "message": "temperature must be at most 2" }
        })))
        .mount(&server)
        .await;
    let p = provider(&server);
    let (channel, _) = capture();
    let err = p
        .stream_chat(req_with(Some(Effort::High), None), channel, CancellationToken::new())
        .await
        .unwrap_err();
    assert!(matches!(err, ProviderError::Provider { .. }));
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}

#[tokio::test]
async fn both_refusals_in_one_reply() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(body_partial_json(json!({ "stream_options": { "include_usage": true } })))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "error": { "message": "Unrecognized key(s) in object: 'stream_options'" }
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(body_partial_json(json!({ "reasoning_effort": "low" })))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "error": { "message": "Unknown parameter: 'reasoning_effort'" }
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ok_stream())
        .mount(&server)
        .await;
    let p = provider(&server);
    let (channel, _) = capture();
    let reply = p
        .stream_chat(req_with(Some(Effort::Low), None), channel, CancellationToken::new())
        .await
        .unwrap();
    assert!(reply.usage.effort_ignored);
    let sent = bodies(&server).await;
    assert_eq!(sent.len(), 3);
    assert!(sent[2].get("stream_options").is_none());
    assert!(sent[2].get("reasoning_effort").is_none());
}

#[tokio::test]
async fn openai_thinking_used_the_whole_reply() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string(sse(&[
            r#"{"choices":[{"delta":{},"finish_reason":"length"}]}"#,
            "[DONE]",
        ])))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string(sse(&[
            r#"{"choices":[{"delta":{"content":"par"},"finish_reason":"length"}]}"#,
            "[DONE]",
        ])))
        .mount(&server)
        .await;
    let p = provider(&server);
    let (channel, _) = capture();
    let err = p
        .stream_chat(req(), channel, CancellationToken::new())
        .await
        .unwrap_err();
    assert_eq!(
        err,
        ProviderError::Provider {
            message: THINKING_USED_THE_REPLY.to_string()
        }
    );
    let (channel, events) = capture();
    let reply = p
        .stream_chat(req(), channel, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(deltas(&events), vec!["par"]);
    // Some text is a reply, cut off, not an error.
    assert!(reply.usage.cut_off);
}

/// Embedding and reranking models can't chat, so they never reach the model list:
/// LM Studio, Bionic and Jan list them beside chat models, and so does OpenAI.
#[tokio::test]
async fn list_models_leaves_out_embedding_models() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": [
            {"id": "qwen/qwen3-0.6b"},
            {"id": "text-embedding-nomic-embed-text-v1.5"},
            {"id": "sentence-transformer-mini"},
            {"id": "jina-reranker-v2"},
            {"id": "text-embedding-3-small"},
            {"id": "plain-name", "type": "embeddings"},
            {"id": "gpt-4o"}
        ]})))
        .mount(&server)
        .await;
    let ids: Vec<String> = provider(&server).list_models().await.unwrap().into_iter().map(|m| m.id).collect();
    assert_eq!(ids, vec!["gpt-4o".to_string(), "qwen/qwen3-0.6b".to_string()]);
}

#[tokio::test]
async fn tool_calls_without_an_index_stay_apart() {
    let server = MockServer::start().await;
    let body = sse(&[
        r#"{"choices":[{"delta":{"tool_calls":[{"id":"c1","function":{"name":"read_file","arguments":"{\"path\":"}}]}}]}"#,
        r#"{"choices":[{"delta":{"tool_calls":[{"function":{"arguments":"\"a\"}"}}]}}]}"#,
        r#"{"choices":[{"delta":{"tool_calls":[{"id":"c2","function":{"name":"list_files","arguments":"{}"}}]}}]}"#,
        r#"{"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#,
        "[DONE]",
    ]);
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_string(body))
        .mount(&server)
        .await;
    let (channel, _) = capture();
    let reply = provider(&server)
        .stream_chat(req(), channel, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(
        reply.tool_calls,
        vec![
            ToolCall { id: "c1".into(), name: "read_file".into(), input: json!({"path": "a"}) },
            ToolCall { id: "c2".into(), name: "list_files".into(), input: json!({}) },
        ]
    );
}
