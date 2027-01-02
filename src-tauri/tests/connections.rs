#![allow(clippy::unwrap_used)]

mod common;

use aidp_lib::connections::{AppError, LocalCandidate, LocalServer, NewConnection, Services};
use aidp_lib::db;
use aidp_lib::local_apps::LocalApp;
use aidp_lib::gateway::{
    ChatMessage, ConnectionKind, Effort, EffortSupport, ModelInfo, ProviderError, Role, Usage,
};
use aidp_lib::secrets::{MemoryStore, SecretError, SecretStore};
use common::{capture, capture_pull, deltas, events, sse};
use secrecy::ExposeSecret;
use serde_json::json;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use wiremock::matchers::{body_json, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const CANARY: &str = "sk-canary-0123456789abcdef";

fn create_services(
    store: Arc<dyn SecretStore>,
) -> Services {
    let conn = db::open_in_memory().unwrap();
    Services::new(conn, store, reqwest::Client::new())
}

#[tokio::test]
async fn add_connection_tests_saves_and_returns_models() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [
                {"id": "model-1", "name": "Model One"},
                {"id": "model-2", "name": "Model Two"}
            ]
        })))
        .mount(&server)
        .await;

    let store = Arc::new(MemoryStore::default());
    let services = create_services(store.clone());

    let input = NewConnection {
        kind: ConnectionKind::OpenaiCompat,
        label: "OpenAI".to_string(),
        base_url: format!("{}/v1", server.uri()),
        api_key: CANARY.to_string(),
    };

    let result = services.add_connection(input).await.unwrap();
    assert_eq!(result.connection.label, "OpenAI");
    assert_eq!(result.connection.key_hint, "cdef");
    assert_eq!(result.connection.last_test_ok, Some(true));
    assert!(store.contains(result.connection.id));
    assert_eq!(result.available.len(), 2);
    assert_eq!(result.available[0].id, "model-1");
    assert_eq!(result.available[1].id, "model-2");
}

#[tokio::test]
async fn failed_test_saves_nothing() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;

    let store = Arc::new(MemoryStore::default());
    let services = create_services(store.clone());

    let input = NewConnection {
        kind: ConnectionKind::OpenaiCompat,
        label: "Failed Conn".to_string(),
        base_url: format!("{}/v1", server.uri()),
        api_key: "sk-bad-key".to_string(),
    };

    let err = services.add_connection(input).await.unwrap_err();
    assert_eq!(
        err,
        AppError::Provider {
            error: ProviderError::InvalidKey,
        }
    );
    assert!(services.list_connections().unwrap().is_empty());
    assert_eq!(store.len(), 0);
}

#[tokio::test]
async fn keychain_failure_rolls_back_the_row() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": []})))
        .mount(&server)
        .await;

    let store = Arc::new(MemoryStore::failing());
    let services = create_services(store);

    let input = NewConnection {
        kind: ConnectionKind::OpenaiCompat,
        label: "Test".to_string(),
        base_url: format!("{}/v1", server.uri()),
        api_key: "sk-any-key-1234".to_string(),
    };

    let err = services.add_connection(input).await.unwrap_err();
    assert!(matches!(err, AppError::Keychain { .. }));
    assert!(services.list_connections().unwrap().is_empty());
}

#[tokio::test]
async fn insecure_url_is_refused_before_any_request() {
    let store = Arc::new(MemoryStore::default());
    let services = create_services(store);

    let input = NewConnection {
        kind: ConnectionKind::OpenaiCompat,
        label: "Insecure".to_string(),
        base_url: "http://api.example.com/v1".to_string(),
        api_key: "sk-test-12345678".to_string(),
    };

    let err = services.add_connection(input).await.unwrap_err();
    assert_eq!(
        err,
        AppError::InsecureUrl {
            url: "http://api.example.com/v1".to_string(),
        }
    );
}

#[tokio::test]
async fn blank_label_or_key_is_invalid_input() {
    let store = Arc::new(MemoryStore::default());
    let services = create_services(store);

    let input1 = NewConnection {
        kind: ConnectionKind::OpenaiCompat,
        label: "   ".to_string(),
        base_url: "https://api.openai.com/v1".to_string(),
        api_key: "sk-test-12345678".to_string(),
    };
    let err1 = services.add_connection(input1).await.unwrap_err();
    assert!(matches!(err1, AppError::InvalidInput { .. }));

    let input2 = NewConnection {
        kind: ConnectionKind::OpenaiCompat,
        label: "Valid".to_string(),
        base_url: "https://api.openai.com/v1".to_string(),
        api_key: "".to_string(),
    };
    let err2 = services.add_connection(input2).await.unwrap_err();
    assert!(matches!(err2, AppError::InvalidInput { .. }));
}

#[tokio::test]
async fn views_never_contain_the_key() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": []})))
        .mount(&server)
        .await;

    let store = Arc::new(MemoryStore::default());
    let services = create_services(store);

    let input = NewConnection {
        kind: ConnectionKind::OpenaiCompat,
        label: "Canary Conn".to_string(),
        base_url: format!("{}/v1", server.uri()),
        api_key: CANARY.to_string(),
    };

    let debug_str = format!("{input:?}");
    assert!(debug_str.contains("[REDACTED]"));
    assert!(!debug_str.contains(CANARY));

    let added = services.add_connection(input).await.unwrap();
    let added_json = serde_json::to_string(&added).unwrap();
    assert!(!added_json.contains(CANARY));

    let view_json = serde_json::to_string(&added.connection).unwrap();
    assert!(!view_json.contains(CANARY));

    let list = services.list_connections().unwrap();
    let list_json = serde_json::to_string(&list).unwrap();
    assert!(!list_json.contains(CANARY));
}

#[tokio::test]
async fn key_is_not_in_the_database_file() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": []})))
        .mount(&server)
        .await;

    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let temp_dir =
        std::env::temp_dir().join(format!("aidp-test-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let db_path = temp_dir.join("test.db");

    let db_conn = db::open(&db_path).unwrap();
    let store = Arc::new(MemoryStore::default());
    let services = Services::new(db_conn, store, reqwest::Client::new());

    let input = NewConnection {
        kind: ConnectionKind::OpenaiCompat,
        label: "Canary Disk".to_string(),
        base_url: format!("{}/v1", server.uri()),
        api_key: CANARY.to_string(),
    };
    services.add_connection(input).await.unwrap();
    drop(services);

    // Read all files in temp_dir and assert canary bytes are not present
    for entry in std::fs::read_dir(&temp_dir).unwrap() {
        let entry = entry.unwrap();
        let bytes = std::fs::read(entry.path()).unwrap();
        let canary_bytes = CANARY.as_bytes();
        let found = bytes.windows(canary_bytes.len()).any(|w| w == canary_bytes);
        assert!(!found, "Canary was found in file: {:?}", entry.path());
    }

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn test_connection_records_the_result() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": []})))
        .mount(&server)
        .await;

    let store = Arc::new(MemoryStore::default());
    let services = create_services(store);

    let input = NewConnection {
        kind: ConnectionKind::OpenaiCompat,
        label: "Test Conn".to_string(),
        base_url: format!("{}/v1", server.uri()),
        api_key: "sk-test-key-1234".to_string(),
    };
    let added = services.add_connection(input).await.unwrap();
    let id = added.connection.id;

    // Reset mock server to return 401
    server.reset().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;

    let err = services.test_connection(id).await.unwrap_err();
    assert_eq!(
        err,
        AppError::Provider {
            error: ProviderError::InvalidKey,
        }
    );

    let view = services.list_connections().unwrap().into_iter().find(|c| c.id == id).unwrap();
    assert_eq!(view.last_test_ok, Some(false));
}

#[tokio::test]
async fn replace_key_swaps_after_a_good_test() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": []})))
        .mount(&server)
        .await;

    let store = Arc::new(MemoryStore::default());
    let services = create_services(store.clone());

    let input = NewConnection {
        kind: ConnectionKind::OpenaiCompat,
        label: "Swap Key".to_string(),
        base_url: format!("{}/v1", server.uri()),
        api_key: "sk-old-0123456789abcdef".to_string(),
    };
    let added = services.add_connection(input).await.unwrap();
    let id = added.connection.id;

    server.reset().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .and(header("authorization", "Bearer sk-new-0123456789abcdef"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": []})))
        .mount(&server)
        .await;

    let updated = services
        .replace_key(id, "sk-new-0123456789abcdef".to_string())
        .await
        .unwrap();

    assert_eq!(updated.key_hint, "cdef");
    assert_eq!(
        store.get(id).unwrap().expose_secret(),
        "sk-new-0123456789abcdef"
    );
}

#[tokio::test]
async fn keys_are_trimmed_before_saving() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .and(header("authorization", "Bearer sk-pad-0123456789abcdef"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": []})))
        .mount(&server)
        .await;

    let store = Arc::new(MemoryStore::default());
    let services = create_services(store.clone());

    let input = NewConnection {
        kind: ConnectionKind::OpenaiCompat,
        label: "Pasted".to_string(),
        base_url: format!("{}/v1", server.uri()),
        api_key: "  sk-pad-0123456789abcdef\n".to_string(),
    };
    let added = services.add_connection(input).await.unwrap();
    let id = added.connection.id;
    assert_eq!(added.connection.key_hint, "cdef");
    assert_eq!(
        store.get(id).unwrap().expose_secret(),
        "sk-pad-0123456789abcdef"
    );

    server.reset().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .and(header("authorization", "Bearer sk-new-0123456789abcdef"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": []})))
        .mount(&server)
        .await;

    let updated = services
        .replace_key(id, "\tsk-new-0123456789abcdef \r\n".to_string())
        .await
        .unwrap();
    assert_eq!(updated.key_hint, "cdef");
    assert_eq!(
        store.get(id).unwrap().expose_secret(),
        "sk-new-0123456789abcdef"
    );
}

#[tokio::test]
async fn failed_replace_keeps_old_key() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": []})))
        .mount(&server)
        .await;

    let store = Arc::new(MemoryStore::default());
    let services = create_services(store.clone());

    let input = NewConnection {
        kind: ConnectionKind::OpenaiCompat,
        label: "Keep Key".to_string(),
        base_url: format!("{}/v1", server.uri()),
        api_key: "sk-old-0123456789abcdef".to_string(),
    };
    let added = services.add_connection(input).await.unwrap();
    let id = added.connection.id;

    server.reset().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;

    let err = services
        .replace_key(id, "sk-bad-key".to_string())
        .await
        .unwrap_err();
    assert_eq!(
        err,
        AppError::Provider {
            error: ProviderError::InvalidKey,
        }
    );
    assert_eq!(
        store.get(id).unwrap().expose_secret(),
        "sk-old-0123456789abcdef"
    );
}

#[tokio::test]
async fn delete_removes_row_models_and_keychain_entry() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": []})))
        .mount(&server)
        .await;

    let store = Arc::new(MemoryStore::default());
    let services = create_services(store.clone());

    let input = NewConnection {
        kind: ConnectionKind::OpenaiCompat,
        label: "To Delete".to_string(),
        base_url: format!("{}/v1", server.uri()),
        api_key: "sk-test-key-1234".to_string(),
    };
    let added = services.add_connection(input).await.unwrap();
    let id = added.connection.id;

    services
        .set_models(
            id,
            vec![ModelInfo {
                id: "m1".to_string(),
                display_name: "M1".to_string(),
                context_window: None,
                supports_tools: None,
                effort_support: None,
            }],
        )
        .unwrap();

    services.delete_connection(id).unwrap();

    assert!(services.list_connections().unwrap().is_empty());
    assert!(services.chat_models().unwrap().is_empty());
    assert!(!store.contains(id));

    let err = services.delete_connection(id).unwrap_err();
    assert_eq!(err, AppError::NotFound);
}

#[tokio::test]
async fn delete_works_when_the_entry_is_already_gone() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": []})))
        .mount(&server)
        .await;

    let store = Arc::new(MemoryStore::default());
    let services = create_services(store.clone());

    let input = NewConnection {
        kind: ConnectionKind::OpenaiCompat,
        label: "Gone Entry".to_string(),
        base_url: format!("{}/v1", server.uri()),
        api_key: "sk-test-key-1234".to_string(),
    };
    let added = services.add_connection(input).await.unwrap();
    let id = added.connection.id;

    store.remove(id);

    let res = services.delete_connection(id);
    assert!(res.is_ok());
    assert!(services.list_connections().unwrap().is_empty());
}

#[tokio::test]
async fn set_models_default_and_chat_models() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": []})))
        .mount(&server)
        .await;

    let store = Arc::new(MemoryStore::default());
    let services = create_services(store);

    let input = NewConnection {
        kind: ConnectionKind::OpenaiCompat,
        label: "Conn".to_string(),
        base_url: format!("{}/v1", server.uri()),
        api_key: "sk-test-key-1234".to_string(),
    };
    let added = services.add_connection(input).await.unwrap();
    let id = added.connection.id;

    services
        .set_models(
            id,
            vec![
                ModelInfo {
                    id: "m1".to_string(),
                    display_name: "Model One".to_string(),
                    context_window: None,
                    supports_tools: None,
                    effort_support: None,
                },
                ModelInfo {
                    id: "m2".to_string(),
                    display_name: "Model Two".to_string(),
                    context_window: None,
                    supports_tools: None,
                    effort_support: None,
                },
            ],
        )
        .unwrap();

    services.set_default_model(id, "m2".to_string()).unwrap();

    let models = services.chat_models().unwrap();
    assert_eq!(models.len(), 2);
    assert_eq!(models[0].model_id, "m2");
    assert!(models[0].is_default);
    assert_eq!(models[1].model_id, "m1");
    assert!(!models[1].is_default);

    let unknown_err = services.set_models(99999, vec![]).unwrap_err();
    assert_eq!(unknown_err, AppError::NotFound);
}

#[tokio::test]
async fn stream_uses_the_stored_key() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": []})))
        .mount(&server)
        .await;

    let store = Arc::new(MemoryStore::default());
    let services = create_services(store);

    let input = NewConnection {
        kind: ConnectionKind::OpenaiCompat,
        label: "Stream Conn".to_string(),
        base_url: format!("{}/v1", server.uri()),
        api_key: "sk-stream-secret-key".to_string(),
    };
    let added = services.add_connection(input).await.unwrap();
    let id = added.connection.id;

    let sse_body = sse(&[
        r#"{"choices":[{"delta":{"content":"Hi"}}]}"#,
        r#"{"choices":[{"delta":{"content":" there"}}]}"#,
        "[DONE]",
    ]);

    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(header("authorization", "Bearer sk-stream-secret-key"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "text/event-stream")
                .set_body_string(sse_body),
        )
        .mount(&server)
        .await;

    let (channel, events_log) = capture();
    let cancel = CancellationToken::new();

    let usage = services
        .stream(
            id,
            "test-model".to_string(),
            vec![ChatMessage {
                role: Role::User,
                content: "Hello".to_string(),
            }],
            vec![],
            channel,
            cancel,
        )
        .await
        .unwrap();

    assert_eq!(deltas(&events_log), vec!["Hi", " there"]);
    assert_eq!(usage, Usage::default());
}

/// Matches a request that carries no Authorization header at all.
struct NoAuth;

impl wiremock::Match for NoAuth {
    fn matches(&self, request: &wiremock::Request) -> bool {
        !request.headers.contains_key("authorization")
    }
}

/// A local server such as LM Studio or Jan usually has no key (decision 0034):
/// it is added without one, nothing goes in the keychain, and no request
/// carries an Authorization header.
#[tokio::test]
async fn a_local_server_can_be_added_and_used_without_a_key() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .and(NoAuth)
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"data": [{"id": "local-model"}]})),
        )
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(NoAuth)
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "text/event-stream")
                .set_body_string(sse(&[
                    r#"{"choices":[{"delta":{"content":"ok"}}]}"#,
                    "[DONE]",
                ])),
        )
        .mount(&server)
        .await;

    let store = Arc::new(MemoryStore::default());
    let services = create_services(store.clone());
    let added = services
        .add_connection(NewConnection {
            kind: ConnectionKind::OpenaiCompat,
            label: "LM Studio".to_string(),
            base_url: format!("{}/v1", server.uri()),
            api_key: "   ".to_string(),
        })
        .await
        .unwrap();

    let id = added.connection.id;
    assert_eq!(added.connection.key_hint, "");
    assert!(!store.contains(id), "no keychain entry for a keyless connection");
    assert_eq!(added.available[0].id, "local-model");

    services.test_connection(id).await.unwrap();
    let (channel, events_log) = capture();
    services
        .stream(
            id,
            "local-model".to_string(),
            vec![ChatMessage {
                role: Role::User,
                content: "Hello".to_string(),
            }],
            vec![],
            channel,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(deltas(&events_log), vec!["ok"]);

    services.delete_connection(id).unwrap();
    assert!(services.list_connections().unwrap().is_empty());
}

/// Auto-detect checks each local address once, with no key: one that lists
/// models is found with its count, one that wants a key is found as needing one,
/// and a closed port or a reply that isn't a model list is left out.
#[tokio::test]
async fn detect_finds_local_servers_that_answer() {
    let answers = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .and(NoAuth)
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [{"id": "a"}, {"id": "b"}]
        })))
        .mount(&answers)
        .await;
    let wants_key = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&wants_key)
        .await;
    let not_a_model_server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_string("<html>hello</html>"))
        .mount(&not_a_model_server)
        .await;

    let answers_url = format!("{}/v1", answers.uri());
    let wants_key_url = format!("{}/v1", wants_key.uri());
    let html_url = format!("{}/v1", not_a_model_server.uri());
    let candidates = [
        LocalCandidate { preset: "lmstudio", label: "LM Studio", base_url: &answers_url },
        LocalCandidate { preset: "jan", label: "Jan", base_url: &wants_key_url },
        LocalCandidate { preset: "bionic", label: "LM Studio Bionic", base_url: &html_url },
        LocalCandidate { preset: "closed", label: "Closed", base_url: "http://127.0.0.1:9/v1" },
    ];

    let services = create_services(Arc::new(MemoryStore::default()));
    let found = services.detect_local_servers(&candidates).await;
    assert_eq!(
        found,
        vec![
            LocalServer {
                preset: "lmstudio".to_string(),
                label: "LM Studio".to_string(),
                base_url: answers_url.clone(),
                models: 2,
                needs_key: false,
            },
            LocalServer {
                preset: "jan".to_string(),
                label: "Jan".to_string(),
                base_url: wants_key_url.clone(),
                models: 0,
                needs_key: true,
            },
        ]
    );
}

/// A server already added as a connection isn't offered again, whether it was
/// added as localhost or 127.0.0.1.
#[tokio::test]
async fn detect_skips_a_server_already_added() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": [{"id": "m"}]})))
        .mount(&server)
        .await;
    let url_127 = format!("{}/v1", server.uri());
    let url_localhost = url_127.replace("127.0.0.1", "localhost");

    let services = create_services(Arc::new(MemoryStore::default()));
    services
        .add_connection(NewConnection {
            kind: ConnectionKind::OpenaiCompat,
            label: "Mine".to_string(),
            base_url: url_localhost,
            api_key: String::new(),
        })
        .await
        .unwrap();

    let candidates = [LocalCandidate { preset: "lmstudio", label: "LM Studio", base_url: &url_127 }];
    assert_eq!(services.detect_local_servers(&candidates).await, vec![]);
}

/// An installed app is stopped when none of its addresses answer. A 401 means
/// running (a key is set), and a server already added as a connection is still
/// checked, so Start stays on offer while it is off.
#[tokio::test]
async fn stopped_lists_installed_apps_whose_server_is_down() {
    let wants_key = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&wants_key)
        .await;
    let jan = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": [{"id": "m"}]})))
        .mount(&jan)
        .await;
    let lm_url = format!("{}/v1", wants_key.uri());
    let jan_url = format!("{}/v1", jan.uri());

    let services = create_services(Arc::new(MemoryStore::default()));
    services
        .add_connection(NewConnection {
            kind: ConnectionKind::OpenaiCompat,
            label: "Jan".to_string(),
            base_url: jan_url.clone(),
            api_key: String::new(),
        })
        .await
        .unwrap();
    jan.reset().await; // added, then its server stops answering

    let candidates = [
        LocalCandidate { preset: "lmstudio", label: "LM Studio", base_url: &lm_url },
        LocalCandidate { preset: "bionic", label: "LM Studio Bionic", base_url: "http://127.0.0.1:9/v1" },
        LocalCandidate { preset: "jan", label: "Jan", base_url: &jan_url },
    ];
    let both = [LocalApp::LmStudio, LocalApp::Jan];
    assert_eq!(services.stopped_local_apps(&both, &candidates).await, vec![LocalApp::Jan]);
    assert_eq!(services.stopped_local_apps(&[LocalApp::LmStudio], &candidates).await, vec![]);
}

/// Windows takes two seconds to say that nobody listens on a port. The Models screen
/// shows its Stopped cards after this check, so it must not wait for that.
#[tokio::test]
async fn a_server_that_is_off_is_noticed_at_once_and_a_slow_one_still_found() {
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let off = format!("http://{}/v1", free.local_addr().unwrap());
    drop(free);
    let services = create_services(Arc::new(MemoryStore::default()));
    let start = std::time::Instant::now();
    let candidates = [LocalCandidate { preset: "jan", label: "Jan", base_url: &off }];
    assert_eq!(services.stopped_local_apps(&[LocalApp::Jan], &candidates).await, vec![LocalApp::Jan]);
    assert!(start.elapsed() < std::time::Duration::from_millis(900), "{:?}", start.elapsed());

    let slow = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(std::time::Duration::from_millis(700))
                .set_body_json(json!({"data": [{"id": "m"}]})),
        )
        .mount(&slow)
        .await;
    let url = format!("{}/v1", slow.uri());
    let candidates = [LocalCandidate { preset: "jan", label: "Jan", base_url: &url }];
    assert_eq!(services.detect_local_servers(&candidates).await.len(), 1);
}

/// Live: LM Studio's server is off, Start runs the real `lms server start`, and
/// it answers again; never in CI.
/// Run: lms server stop, then cargo test --test connections live_start -- --ignored --nocapture
#[tokio::test]
#[ignore = "needs LM Studio or Bionic installed, with its server stopped"]
async fn live_start_lm_studio_server() {
    let services = create_services(Arc::new(MemoryStore::default()));
    let servers = &aidp_lib::connections::LOCAL_SERVERS;
    let lms = aidp_lib::local_apps::find(LocalApp::LmStudio).expect("install LM Studio or Bionic");
    let lm = [LocalApp::LmStudio];
    assert_eq!(services.stopped_local_apps(&lm, servers).await, lm, "run `lms server stop` first");
    aidp_lib::local_apps::start(LocalApp::LmStudio, &lms).await.unwrap();
    assert_eq!(services.stopped_local_apps(&lm, servers).await, vec![]);
}

/// Live check against whatever runs on this computer; never in CI.
/// Run: cargo test --test connections live_detect -- --ignored --nocapture
#[tokio::test]
#[ignore = "needs LM Studio, Bionic or Jan running locally"]
async fn live_detect_lists_running_local_servers() {
    let services = create_services(Arc::new(MemoryStore::default()));
    let found = services.detect_local_servers(&aidp_lib::connections::LOCAL_SERVERS).await;
    println!("found: {found:#?}");
    assert!(!found.is_empty(), "start LM Studio, Bionic or Jan's local server first");
}

/// Live chat through a local server found by auto-detect, added with no key,
/// streamed through the real adapter; never in CI.
/// Run: AIDP_LIVE_MODEL=<model id> cargo test --test connections live_local_chat -- --ignored --nocapture
#[tokio::test]
#[ignore = "needs a local server with a chat model loaded or loadable"]
async fn live_local_chat_streams_without_a_key() {
    let model = std::env::var("AIDP_LIVE_MODEL").unwrap();
    let store = Arc::new(MemoryStore::default());
    let services = create_services(store.clone());
    let server = services
        .detect_local_servers(&aidp_lib::connections::LOCAL_SERVERS)
        .await
        .into_iter()
        .next()
        .expect("start LM Studio, Bionic or Jan's local server first");
    let added = services
        .add_connection(NewConnection {
            kind: ConnectionKind::OpenaiCompat,
            label: server.label.clone(),
            base_url: server.base_url.clone(),
            api_key: String::new(),
        })
        .await
        .unwrap();
    let ids: Vec<&str> = added.available.iter().map(|m| m.id.as_str()).collect();
    println!("{} at {} lists: {ids:?}", server.label, server.base_url);
    assert!(ids.contains(&model.as_str()));
    assert!(!store.contains(added.connection.id));

    let (channel, events_log) = capture();
    let usage = services
        .stream(
            added.connection.id,
            model,
            vec![ChatMessage {
                role: Role::User,
                content: "Reply with only the second word: oak, maple, pine. /no_think".to_string(),
            }],
            vec![],
            channel,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    let reply = deltas(&events_log).concat();
    println!("reply: {reply:?}\nusage: {usage:?}");
    assert!(!reply.trim().is_empty());
}

/// No key is allowed only for an OpenAI-compatible server on this computer or the
/// local network: a cloud address or an Anthropic connection still needs one.
#[tokio::test]
async fn a_key_is_still_required_for_cloud_and_anthropic() {
    let services = create_services(Arc::new(MemoryStore::default()));
    for (kind, base_url) in [
        (ConnectionKind::OpenaiCompat, "https://api.openai.com/v1"),
        (ConnectionKind::Anthropic, "http://127.0.0.1:9/v1"),
    ] {
        let err = services
            .add_connection(NewConnection {
                kind,
                label: "No key".to_string(),
                base_url: base_url.to_string(),
                api_key: String::new(),
            })
            .await
            .unwrap_err();
        assert!(matches!(err, AppError::InvalidInput { .. }), "{kind:?} {base_url}: {err:?}");
    }
}

#[tokio::test]
async fn missing_key_is_reported() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": []})))
        .mount(&server)
        .await;

    let store = Arc::new(MemoryStore::default());
    let services = create_services(store.clone());

    let input = NewConnection {
        kind: ConnectionKind::OpenaiCompat,
        label: "Missing Key Conn".to_string(),
        base_url: format!("{}/v1", server.uri()),
        api_key: "sk-test-key-1234".to_string(),
    };
    let added = services.add_connection(input).await.unwrap();
    let id = added.connection.id;

    store.remove(id);

    let (channel, _) = capture();
    let cancel = CancellationToken::new();
    let err = services
        .stream(id, "model".to_string(), vec![], vec![], channel, cancel)
        .await
        .unwrap_err();

    assert_eq!(err, AppError::KeyMissing);
}

#[tokio::test]
async fn anthropic_connections_use_the_anthropic_adapter() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .and(header("x-api-key", "sk-ant-stream-key"))
        .and(header("anthropic-version", "2026-10-21"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": []})))
        .mount(&server)
        .await;

    let store = Arc::new(MemoryStore::default());
    let services = create_services(store);

    let input = NewConnection {
        kind: ConnectionKind::Anthropic,
        label: "Anthropic Conn".to_string(),
        base_url: format!("{}/v1", server.uri()),
        api_key: "sk-ant-stream-key".to_string(),
    };
    let added = services.add_connection(input).await.unwrap();
    let id = added.connection.id;

    let body = events(&[
        (
            "message_start",
            r#"{"type":"message_start","message":{"usage":{"input_tokens":5}}}"#,
        ),
        (
            "content_block_delta",
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Claude reply"}}"#,
        ),
        ("message_stop", r#"{"type":"message_stop"}"#),
    ]);

    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .and(header("x-api-key", "sk-ant-stream-key"))
        .and(header("anthropic-version", "2026-10-21"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "text/event-stream")
                .set_body_string(body),
        )
        .mount(&server)
        .await;

    let (channel, events_log) = capture();
    let cancel = CancellationToken::new();

    let usage = services
        .stream(
            id,
            "claude-3".to_string(),
            vec![ChatMessage {
                role: Role::User,
                content: "Hi".to_string(),
            }],
            vec![],
            channel,
            cancel,
        )
        .await
        .unwrap();

    assert_eq!(deltas(&events_log), vec!["Claude reply"]);
    assert_eq!(usage.tokens_in, Some(5));
}

#[tokio::test]
async fn ollama_connection_is_created_once() {
    let store = Arc::new(MemoryStore::default());
    let services = create_services(store.clone());
    let id1 = services.ensure_ollama_connection().unwrap();
    let id2 = services.ensure_ollama_connection().unwrap();
    assert_eq!(id1, id2);

    let conns = services.list_connections().unwrap();
    assert_eq!(conns.len(), 1);
    assert_eq!(conns[0].id, id1);
    assert_eq!(conns[0].kind, ConnectionKind::Ollama);
    assert_eq!(conns[0].key_hint, "");
    assert_eq!(store.len(), 0);
}

#[tokio::test]
async fn sync_reads_tools_and_context() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/tags"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "models": [
                {"name": "a:1b", "size": 1_000_000, "details": {"parameter_size": "1B", "quantization_level": "Q4"}},
                {"name": "b:2b", "size": 2_000_000, "details": {"parameter_size": "2B", "quantization_level": "Q4"}}
            ]
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/api/show"))
        .and(wiremock::matchers::body_json(json!({"model": "a:1b"})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "capabilities": ["tools", "vision"],
            "model_info": {"qwen2.context_length": 32768}
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/api/show"))
        .and(wiremock::matchers::body_json(json!({"model": "b:2b"})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "capabilities": [],
            "model_info": {}
        })))
        .mount(&server)
        .await;

    let store = Arc::new(MemoryStore::default());
    let services = create_services(store).with_ollama_url(server.uri());
    services.sync_local_models().await.unwrap();

    let models = services.chat_models().unwrap();
    assert_eq!(models.len(), 2);

    let model_a = models.iter().find(|m| m.model_id == "a:1b").unwrap();
    assert_eq!(model_a.supports_tools, Some(true));
    assert_eq!(model_a.supports_vision, Some(true));
    // The send path reads it from the database before any request.
    assert_eq!(services.supports_vision(model_a.connection_id, "a:1b"), Some(true));
    assert_eq!(services.supports_vision(model_a.connection_id, "b:2b"), Some(false));
    assert_eq!(services.supports_vision(model_a.connection_id, "missing"), None);
    assert!(model_a.is_local);
    assert_eq!(model_a.context_tokens, Some(8192));

    let model_b = models.iter().find(|m| m.model_id == "b:2b").unwrap();
    assert_eq!(model_b.supports_tools, Some(false));
    assert_eq!(model_b.supports_vision, Some(false));
    assert!(model_b.is_local);
    assert_eq!(model_b.context_tokens, Some(8192));
}

#[tokio::test]
async fn sync_leaves_out_embedding_models() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/tags"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "models": [
                {"name": "qwen3:8b", "size": 1_000_000, "details": {}},
                {"name": "nomic-embed-text:latest", "size": 1_000_000, "details": {}},
                {"name": "old:1b", "size": 1_000_000, "details": {}}
            ]
        })))
        .mount(&server)
        .await;
    for (model, caps) in [
        ("qwen3:8b", json!({"capabilities": ["completion", "tools"]})),
        ("nomic-embed-text:latest", json!({"capabilities": ["embedding"]})),
        // An older Ollama sends no capabilities: unknown, so it stays.
        ("old:1b", json!({})),
    ] {
        Mock::given(method("POST"))
            .and(path("/api/show"))
            .and(wiremock::matchers::body_json(json!({"model": model})))
            .respond_with(ResponseTemplate::new(200).set_body_json(caps))
            .mount(&server)
            .await;
    }

    let services = create_services(Arc::new(MemoryStore::default())).with_ollama_url(server.uri());
    services.sync_local_models().await.unwrap();

    let mut ids: Vec<String> = services.chat_models().unwrap().into_iter().map(|m| m.model_id).collect();
    ids.sort();
    assert_eq!(ids, ["old:1b", "qwen3:8b"]);
}

/// Live check against the Ollama on this computer; never in CI.
/// Run: cargo test --test connections live_sync -- --ignored --nocapture
#[tokio::test]
#[ignore = "needs Ollama running with all-minilm pulled"]
async fn live_sync_leaves_out_ollama_embedding_models() {
    let services = create_services(Arc::new(MemoryStore::default()));
    services.sync_local_models().await.unwrap();
    let ids: Vec<String> = services.chat_models().unwrap().into_iter().map(|m| m.model_id).collect();
    println!("picker: {ids:#?}");
    assert!(!ids.is_empty(), "pull a chat model too");
    assert!(ids.iter().all(|id| !id.starts_with("all-minilm")));
}

#[tokio::test]
async fn sync_keeps_default_and_num_ctx() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/tags"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "models": [
                {"name": "a:1b", "size": 1_000_000, "details": {}},
                {"name": "b:2b", "size": 2_000_000, "details": {}}
            ]
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/api/show"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "capabilities": ["tools"],
            "model_info": {"context_length": 32768}
        })))
        .mount(&server)
        .await;

    let store = Arc::new(MemoryStore::default());
    let services = create_services(store).with_ollama_url(server.uri());
    services.sync_local_models().await.unwrap();

    let conn_id = services.ensure_ollama_connection().unwrap();
    services.set_default_model(conn_id, "a:1b".to_string()).unwrap();
    services.set_model_context("a:1b", 4096).unwrap();

    server.reset().await;
    Mock::given(method("GET"))
        .and(path("/api/tags"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "models": [
                {"name": "a:1b", "size": 1_000_000, "details": {}},
                {"name": "c:3b", "size": 3_000_000, "details": {}}
            ]
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/api/show"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "capabilities": ["tools"],
            "model_info": {"context_length": 32768}
        })))
        .mount(&server)
        .await;

    services.sync_local_models().await.unwrap();

    let models = services.chat_models().unwrap();
    assert_eq!(models.len(), 2);
    let model_a = models.iter().find(|m| m.model_id == "a:1b").unwrap();
    assert!(model_a.is_default);
    assert_eq!(model_a.context_tokens, Some(4096));

    assert!(models.iter().all(|m| m.model_id != "b:2b"));
    assert!(models.iter().any(|m| m.model_id == "c:3b"));
}

#[tokio::test]
async fn provider_for_ollama_needs_no_key() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_string("{\"message\":{\"role\":\"assistant\",\"content\":\"Local hi\"}}\n{\"done\":true}\n"),
        )
        .mount(&server)
        .await;

    let store = Arc::new(MemoryStore::default());
    let services = create_services(store.clone()).with_ollama_url(server.uri());
    let id = services.ensure_ollama_connection().unwrap();

    let (channel, events_log) = capture();
    let cancel = CancellationToken::new();

    let _ = services
        .stream(
            id,
            "llama3:8b".to_string(),
            vec![ChatMessage {
                role: Role::User,
                content: "Hi".to_string(),
            }],
            vec![],
            channel,
            cancel,
        )
        .await
        .unwrap();

    assert_eq!(deltas(&events_log), vec!["Local hi"]);
    assert_eq!(store.len(), 0);
}

#[tokio::test]
async fn model_options_defaults() {
    let server = MockServer::start().await;
    let store = Arc::new(MemoryStore::default());
    let services = create_services(store).with_ollama_url(server.uri());
    let conn_id = services.ensure_ollama_connection().unwrap();

    services
        .set_models(
            conn_id,
            vec![
                ModelInfo {
                    id: "large:32k".to_string(),
                    display_name: "large:32k".to_string(),
                    supports_tools: Some(true),
                    effort_support: None,
                    context_window: Some(32768),
                },
                ModelInfo {
                    id: "small:4k".to_string(),
                    display_name: "small:4k".to_string(),
                    supports_tools: Some(true),
                    effort_support: None,
                    context_window: Some(4096),
                },
            ],
        )
        .unwrap();

    let opts = services.model_options(conn_id, "large:32k");
    assert_eq!(opts.num_ctx, Some(8192));

    let opts = services.model_options(conn_id, "small:4k");
    assert_eq!(opts.num_ctx, Some(4096));

    services.set_model_context("large:32k", 16384).unwrap();
    let opts = services.model_options(conn_id, "large:32k");
    assert_eq!(opts.num_ctx, Some(16384));

    let cloud_id = {
        let db = services.db_conn().unwrap();
        db::connections::insert_connection(
            &db,
            ConnectionKind::OpenaiCompat,
            "Cloud",
            "https://api.openai.com/v1",
            "1234",
            1,
        )
        .unwrap()
    };
    let opts = services.model_options(cloud_id, "gpt-4o");
    assert_eq!(opts.num_ctx, None);
}

#[tokio::test]
async fn set_model_context_bounds() {
    let server = MockServer::start().await;
    let store = Arc::new(MemoryStore::default());
    let services = create_services(store).with_ollama_url(server.uri());
    let conn_id = services.ensure_ollama_connection().unwrap();

    services
        .set_models(
            conn_id,
            vec![ModelInfo {
                id: "local:16k".to_string(),
                display_name: "local:16k".to_string(),
                supports_tools: Some(true),
                effort_support: None,
                context_window: Some(16384),
            }],
        )
        .unwrap();

    let err = services.set_model_context("local:16k", 1024).unwrap_err();
    assert!(matches!(err, AppError::InvalidInput { .. }));

    let err = services.set_model_context("local:16k", 32768).unwrap_err();
    assert!(matches!(err, AppError::InvalidInput { .. }));

    let cloud_id = {
        let db = services.db_conn().unwrap();
        db::connections::insert_connection(
            &db,
            ConnectionKind::OpenaiCompat,
            "Cloud",
            "https://api.openai.com/v1",
            "1234",
            1,
        )
        .unwrap()
    };
    services
        .set_models(
            cloud_id,
            vec![ModelInfo {
                id: "gpt-4o".to_string(),
                display_name: "gpt-4o".to_string(),
                supports_tools: Some(true),
                effort_support: None,
                context_window: Some(128_000),
            }],
        )
        .unwrap();
    let err = services.set_model_context("gpt-4o", 8192).unwrap_err();
    assert!(matches!(err, AppError::InvalidInput { .. }));
}

#[tokio::test]
async fn set_model_context_targets_the_local_model() {
    // A cloud model with the same name must not be picked instead of the local one.
    let server = MockServer::start().await;
    let store = Arc::new(MemoryStore::default());
    let services = create_services(store).with_ollama_url(server.uri());
    let cloud_id = {
        let db = services.db_conn().unwrap();
        db::connections::insert_connection(
            &db,
            ConnectionKind::OpenaiCompat,
            "Cloud",
            "https://api.openai.com/v1",
            "1234",
            1,
        )
        .unwrap()
    };
    let same = |cw| ModelInfo {
        id: "same:1b".to_string(),
        display_name: "same:1b".to_string(),
        supports_tools: Some(true),
        effort_support: None,
        context_window: Some(cw),
    };
    services.set_models(cloud_id, vec![same(4096)]).unwrap();
    let local_id = services.ensure_ollama_connection().unwrap();
    services.set_models(local_id, vec![same(32768)]).unwrap();

    services.set_model_context("same:1b", 16384).unwrap();

    let models = services.chat_models().unwrap();
    let local = models.iter().find(|m| m.is_local).unwrap();
    assert_eq!(local.context_tokens, Some(16384));
}

#[tokio::test]
async fn local_model_names_are_checked() {
    // Every request with a model name from the UI checks the name first (plan, Global Constraints).
    let server = MockServer::start().await;
    Mock::given(wiremock::matchers::any())
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&server)
        .await;
    let store = Arc::new(MemoryStore::default());
    let services = create_services(store).with_ollama_url(server.uri());

    for name in ["a b", "x;y", ""] {
        assert!(
            matches!(services.delete_local_model(name).await, Err(AppError::InvalidInput { .. })),
            "delete {name:?}"
        );
        assert!(
            matches!(services.unload_local_model(name).await, Err(AppError::InvalidInput { .. })),
            "unload {name:?}"
        );
    }
}

#[tokio::test]
async fn ollama_row_cannot_be_deleted() {
    let store = Arc::new(MemoryStore::default());
    let services = create_services(store);
    let conn_id = services.ensure_ollama_connection().unwrap();

    let err = services.delete_connection(conn_id).unwrap_err();
    assert_eq!(
        err,
        AppError::InvalidInput {
            message: "Ollama is managed on the Local panel.".to_string(),
        }
    );
}

#[tokio::test]
async fn pull_refuses_bad_names_and_a_second_pull() {
    use aidp_lib::commands::ollama::{self, OllamaState};
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/pull"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(std::time::Duration::from_millis(300))
                .set_body_string("{\"status\":\"success\"}\n"),
        )
        .mount(&server)
        .await;

    let store = Arc::new(MemoryStore::default());
    let services = Arc::new(create_services(store).with_ollama_url(server.uri()));
    let state = Arc::new(OllamaState::default());

    let (ch1, _) = capture_pull();
    let err = ollama::ollama_pull_impl(&services, &state, "a b".to_string(), ch1)
        .await
        .unwrap_err();
    assert!(matches!(err, AppError::InvalidInput { .. }));

    let (ch2, _) = capture_pull();
    let s_clone = services.clone();
    let st_clone = state.clone();
    let task = tokio::spawn(async move {
        ollama::ollama_pull_impl(&s_clone, &st_clone, "m1:latest".to_string(), ch2).await
    });

    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let (ch3, _) = capture_pull();
    let err2 = ollama::ollama_pull_impl(&services, &state, "m2:latest".to_string(), ch3)
        .await
        .unwrap_err();
    assert_eq!(
        err2,
        AppError::InvalidInput {
            message: "A download is already running.".to_string(),
        }
    );

    task.await.unwrap().unwrap();
}

#[tokio::test]
async fn settings_round_trip() {
    use aidp_lib::connections::{KeepAlive, TextSize, Theme};

    let store = Arc::new(MemoryStore::default());
    let services = create_services(store);

    let initial = services.get_settings().expect("read default settings");
    assert_eq!(initial.theme, Theme::Dark);
    assert_eq!(initial.keep_alive, KeepAlive::OllamaDefault);
    assert!(initial.check_updates_at_start);
    assert_eq!(initial.text_size, TextSize::Medium);
    assert_eq!(initial.zoom, 100);

    services.set_text_size(TextSize::ExtraLarge).expect("set text size");
    services.set_zoom(150).expect("set zoom");
    services.set_theme(Theme::Light).expect("set theme");
    services
        .set_keep_alive(KeepAlive::OneHour)
        .expect("set keep alive");
    services.set_check_updates(false).expect("set check updates");

    let updated = services.get_settings().expect("read updated settings");
    assert_eq!(updated.theme, Theme::Light);
    assert_eq!(updated.keep_alive, KeepAlive::OneHour);
    assert!(!updated.check_updates_at_start);
    assert_eq!(updated.text_size, TextSize::ExtraLarge);
    assert_eq!(updated.zoom, 150);

    let ollama_id = services
        .ensure_ollama_connection()
        .expect("ensure ollama connection");
    let options = services.model_options(ollama_id, "any_model");
    assert_eq!(options.keep_alive, Some(3600));
}

#[test]
fn zoom_stays_between_50_and_200() {
    let services = create_services(Arc::new(MemoryStore::default()));

    for percent in [50, 200] {
        services.set_zoom(percent).expect("set zoom");
    }
    for percent in [49, 201] {
        assert!(matches!(
            services.set_zoom(percent),
            Err(AppError::InvalidInput { .. })
        ));
    }
    assert_eq!(services.get_settings().expect("read settings").zoom, 200);

    for stored in ["big", "", "49", "201", "-100"] {
        services.set_setting("zoom", stored).expect("store");
        assert_eq!(services.get_settings().expect("read settings").zoom, 100);
    }
}

#[test]
fn mcp_server_rules() {
    let store = Arc::new(MemoryStore::default());
    let services = create_services(store);

    assert!(matches!(
        services.add_mcp_server("Browser", "npx x"),
        Err(AppError::InvalidInput { .. })
    ));

    let added = services.add_mcp_server("browser", " npx x ").unwrap();
    assert_eq!(added.name, "browser");
    assert_eq!(added.command, "npx x");
    assert!(added.enabled);
    assert_eq!(services.mcp_servers().unwrap(), vec![added.clone()]);

    assert_eq!(
        services.add_mcp_server("browser", "node y"),
        Err(AppError::InvalidInput {
            message: "A server with that name already exists.".to_string(),
        })
    );

    assert_eq!(
        services.set_mcp_server_enabled(999, true),
        Err(AppError::NotFound)
    );
    assert_eq!(services.delete_mcp_server(999), Err(AppError::NotFound));

    services.set_mcp_server_enabled(added.id, false).unwrap();
    assert!(!services.mcp_servers().unwrap()[0].enabled);

    services.delete_mcp_server(added.id).unwrap();
    assert!(services.mcp_servers().unwrap().is_empty());
}

fn gpt4o() -> ModelInfo {
    ModelInfo {
        id: "gpt-4o".to_string(),
        display_name: "gpt-4o".to_string(),
        supports_tools: Some(true),
        effort_support: None,
        context_window: Some(128_000),
    }
}

#[tokio::test]
async fn user_sets_vision_on_a_cloud_model_and_a_refresh_keeps_it() {
    let services = create_services(Arc::new(MemoryStore::default()));
    let cloud_id = {
        let db = services.db_conn().unwrap();
        db::connections::insert_connection(
            &db,
            ConnectionKind::OpenaiCompat,
            "Cloud",
            "https://api.openai.com/v1",
            "1234",
            1,
        )
        .unwrap()
    };
    services.set_models(cloud_id, vec![gpt4o()]).unwrap();
    assert_eq!(services.supports_vision(cloud_id, "gpt-4o"), None);

    services.set_model_vision(cloud_id, "gpt-4o".to_string(), Some(true)).unwrap();
    assert_eq!(services.supports_vision(cloud_id, "gpt-4o"), Some(true));
    let listed = services.chat_models().unwrap();
    assert_eq!(listed[0].supports_vision, Some(true));

    // Choose models saves the list again; the user's answer stays.
    services.set_models(cloud_id, vec![gpt4o()]).unwrap();
    assert_eq!(services.supports_vision(cloud_id, "gpt-4o"), Some(true));

    services.set_model_vision(cloud_id, "gpt-4o".to_string(), Some(false)).unwrap();
    assert_eq!(services.supports_vision(cloud_id, "gpt-4o"), Some(false));
    services.set_model_vision(cloud_id, "gpt-4o".to_string(), None).unwrap();
    assert_eq!(services.supports_vision(cloud_id, "gpt-4o"), None);

    let err = services
        .set_model_vision(cloud_id, "missing".to_string(), Some(true))
        .unwrap_err();
    assert!(matches!(err, AppError::NotFound));
}

#[tokio::test]
async fn vision_of_a_local_model_comes_from_ollama_not_the_user() {
    let server = MockServer::start().await;
    let services =
        create_services(Arc::new(MemoryStore::default())).with_ollama_url(server.uri());
    let ollama_id = services.ensure_ollama_connection().unwrap();
    services.set_models(ollama_id, vec![gpt4o()]).unwrap();
    let err = services
        .set_model_vision(ollama_id, "gpt-4o".to_string(), Some(true))
        .unwrap_err();
    assert!(matches!(err, AppError::InvalidInput { .. }));
}

fn cloud(services: &Services) -> u32 {
    let db = services.db_conn().unwrap();
    db::connections::insert_connection(
        &db,
        ConnectionKind::OpenaiCompat,
        "Cloud",
        "https://api.openai.com/v1",
        "1234",
        1,
    )
    .unwrap()
}

#[tokio::test]
async fn effort_reaches_model_options_for_cloud_and_local() {
    let server = MockServer::start().await;
    let services =
        create_services(Arc::new(MemoryStore::default())).with_ollama_url(server.uri());
    let cloud_id = cloud(&services);
    services.set_models(cloud_id, vec![gpt4o()]).unwrap();
    services
        .set_model_effort(cloud_id, "gpt-4o".to_string(), Some(Effort::High))
        .unwrap();
    let opts = services.model_options(cloud_id, "gpt-4o");
    assert_eq!(opts.effort, Some(Effort::High));
    assert_eq!(opts.num_ctx, None);

    let ollama_id = services.ensure_ollama_connection().unwrap();
    services.set_models(ollama_id, vec![gpt4o()]).unwrap();
    services
        .set_model_effort(ollama_id, "gpt-4o".to_string(), Some(Effort::Low))
        .unwrap();
    let opts = services.model_options(ollama_id, "gpt-4o");
    assert_eq!(opts.effort, Some(Effort::Low));
    assert!(opts.num_ctx.is_some());
}

#[tokio::test]
async fn effort_on_a_model_that_refuses_it_is_rejected() {
    let services = create_services(Arc::new(MemoryStore::default()));
    let id = cloud(&services);
    services.set_models(id, vec![gpt4o()]).unwrap();
    {
        let db = services.db_conn().unwrap();
        assert!(db::connections::set_effort_support(&db, id, "gpt-4o", Some("none")).unwrap());
    }
    let err = services
        .set_model_effort(id, "gpt-4o".to_string(), Some(Effort::High))
        .unwrap_err();
    assert!(matches!(
        err,
        AppError::InvalidInput { message } if message == "This model doesn't take an effort level."
    ));
    services.set_model_effort(id, "gpt-4o".to_string(), None).unwrap();
    let err = services
        .set_model_effort(id, "missing".to_string(), None)
        .unwrap_err();
    assert!(matches!(err, AppError::NotFound));
}

#[tokio::test]
async fn mark_effort_ignored_turns_it_off() {
    let services = create_services(Arc::new(MemoryStore::default()));
    let id = cloud(&services);
    services.set_models(id, vec![gpt4o()]).unwrap();
    services
        .set_model_effort(id, "gpt-4o".to_string(), Some(Effort::Medium))
        .unwrap();
    services.mark_effort_ignored(id, "gpt-4o");
    let m = &services.chat_models().unwrap()[0];
    assert_eq!(m.effort, None);
    assert_eq!(m.effort_support, Some(EffortSupport::None));
}

#[tokio::test]
async fn chat_models_carry_effort() {
    let services = create_services(Arc::new(MemoryStore::default()));
    let id = cloud(&services);
    services.set_models(id, vec![gpt4o()]).unwrap();
    {
        let db = services.db_conn().unwrap();
        db::connections::set_effort(&db, id, "gpt-4o", Some("medium")).unwrap();
    }
    assert_eq!(services.chat_models().unwrap()[0].effort, Some(Effort::Medium));
    {
        let db = services.db_conn().unwrap();
        db::connections::set_effort(&db, id, "gpt-4o", Some("bogus")).unwrap();
    }
    assert_eq!(services.chat_models().unwrap()[0].effort, None);
}

#[tokio::test]
async fn sync_writes_local_effort_support() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/tags"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "models": [{ "name": "qwen3:8b", "size": 1048576 }]
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/show"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "capabilities": ["completion", "thinking"], "model_info": {}
        })))
        .mount(&server)
        .await;
    let services =
        create_services(Arc::new(MemoryStore::default())).with_ollama_url(server.uri());
    services.sync_local_models().await.unwrap();
    let models = services.chat_models().unwrap();
    let m = models.iter().find(|m| m.model_id == "qwen3:8b").unwrap();
    assert_eq!(m.effort_support, Some(aidp_lib::gateway::EffortSupport::Toggle));
}

/// A fake Ollama with one model that can hold `max` tokens, and services that
/// have it listed.
async fn harness_ollama(max: u32) -> (MockServer, Services) {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/tags"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "models": [{"name": "qwen3.5:2b"}]
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/show"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "capabilities": ["completion", "tools"],
            "model_info": {"qwen3.context_length": max}
        })))
        .mount(&server)
        .await;
    let services =
        create_services(Arc::new(MemoryStore::default())).with_ollama_url(server.uri());
    services.sync_local_models().await.unwrap();
    (server, services)
}

async fn expect_copy(server: &MockServer, num_ctx: u32) {
    Mock::given(method("POST"))
        .and(path("/api/create"))
        .and(body_json(json!({
            "model": "aidp-harness:qwen3.5-2b",
            "from": "qwen3.5:2b",
            "parameters": {"num_ctx": num_ctx},
            "stream": false
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"status": "success"})))
        .expect(1)
        .mount(server)
        .await;
}

#[tokio::test]
async fn a_harness_model_is_a_copy_with_a_big_context() {
    let (server, services) = harness_ollama(262_144).await;
    expect_copy(&server, 65_536).await;
    let copy = services.prepare_harness_model("qwen3.5:2b").await.unwrap();
    assert_eq!(copy, "aidp-harness:qwen3.5-2b");
}

#[tokio::test]
async fn a_harness_copy_uses_a_big_enough_saved_context() {
    let (server, services) = harness_ollama(262_144).await;
    services.set_model_context("qwen3.5:2b", 40_000).unwrap();
    expect_copy(&server, 40_000).await;
    services.prepare_harness_model("qwen3.5:2b").await.unwrap();
}

#[tokio::test]
async fn a_small_model_is_refused_for_a_harness_and_nothing_is_created() {
    let (server, services) = harness_ollama(8_192).await;
    Mock::given(method("POST"))
        .and(path("/api/create"))
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&server)
        .await;
    let err = services.prepare_harness_model("qwen3.5:2b").await.unwrap_err();
    assert_eq!(
        err,
        AppError::InvalidInput {
            message: "qwen3.5:2b can hold only 8192 tokens. Coding agents need at least 32,768."
                .to_string()
        }
    );
}

#[tokio::test]
async fn a_cloud_model_goes_to_a_harness_as_it_is() {
    let server = MockServer::start().await;
    let services =
        create_services(Arc::new(MemoryStore::default())).with_ollama_url(server.uri());
    let model = services.prepare_harness_model("gpt-oss:120b-cloud").await.unwrap();
    assert_eq!(model, "gpt-oss:120b-cloud");
    assert!(server.received_requests().await.unwrap().is_empty());
    assert!(matches!(
        services.prepare_harness_model("bad name").await,
        Err(AppError::InvalidInput { .. })
    ));
}

#[tokio::test]
async fn deleting_a_model_deletes_its_harness_copy() {
    let server = MockServer::start().await;
    Mock::given(method("DELETE"))
        .and(path("/api/delete"))
        .and(body_json(json!({"model": "qwen3.5:2b"})))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;
    // No copy is the usual case: its 404 must not fail the delete.
    Mock::given(method("DELETE"))
        .and(path("/api/delete"))
        .and(body_json(json!({"model": "aidp-harness:qwen3.5-2b"})))
        .respond_with(ResponseTemplate::new(404))
        .expect(1)
        .mount(&server)
        .await;
    let services =
        create_services(Arc::new(MemoryStore::default())).with_ollama_url(server.uri());
    services.delete_local_model("qwen3.5:2b").await.unwrap();
}

#[tokio::test]
async fn a_model_loaded_as_its_harness_copy_shows_as_loaded() {
    let (server, services) = harness_ollama(262_144).await;
    Mock::given(method("GET"))
        .and(path("/api/ps"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "models": [{"name": "aidp-harness:qwen3.5-2b"}]
        })))
        .mount(&server)
        .await;
    let models = services.local_models().await.unwrap();
    let loaded = models[0].loaded.as_ref().expect("loaded");
    assert_eq!(loaded.name, "aidp-harness:qwen3.5-2b");
}

#[tokio::test]
async fn freeing_a_model_frees_its_harness_copy_too() {
    let server = MockServer::start().await;
    for (model, status) in [("qwen3.5:2b", 200), ("aidp-harness:qwen3.5-2b", 404)] {
        Mock::given(method("POST"))
            .and(path("/api/chat"))
            .and(body_json(json!({"model": model, "messages": [], "keep_alive": 0})))
            .respond_with(ResponseTemplate::new(status))
            .expect(1)
            .mount(&server)
            .await;
    }
    let services =
        create_services(Arc::new(MemoryStore::default())).with_ollama_url(server.uri());
    services.unload_local_model("qwen3.5:2b").await.unwrap();
}

#[test]
fn the_users_own_coding_agents_are_saved_in_order() {
    let services = create_services(Arc::new(MemoryStore::default()));
    assert_eq!(services.custom_harnesses().unwrap(), []);
    services.add_custom_harness("Aider", "aider --model {model}").unwrap();
    services.add_custom_harness("Goose", "goose {model}").unwrap();
    assert!(matches!(
        services.add_custom_harness("aider", "other {model}"),
        Err(AppError::InvalidInput { .. })
    ));
    let names = || -> Vec<String> {
        services.custom_harnesses().unwrap().into_iter().map(|h| h.name).collect()
    };
    assert_eq!(names(), ["Aider", "Goose"]);
    assert_eq!(services.custom_harnesses().unwrap()[0].command, "aider --model {model}");

    services.remove_custom_harness("Aider").unwrap();
    services.remove_custom_harness("never saved").unwrap();
    assert_eq!(names(), ["Goose"]);
}

/// As on a computer with a system proxy: one that refuses every connection.
fn behind_a_dead_proxy(store: Arc<dyn SecretStore>) -> Services {
    let dead = reqwest::Proxy::all("http://127.0.0.1:1").unwrap();
    let http = reqwest::Client::builder().proxy(dead).build().unwrap();
    Services::new(db::open_in_memory().unwrap(), store, http)
}

fn local(server: &MockServer, key: &str) -> NewConnection {
    NewConnection {
        kind: ConnectionKind::OpenaiCompat,
        label: "Home".to_string(),
        base_url: format!("{}/v1", server.uri()),
        api_key: key.to_string(),
    }
}

async fn local_server() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [{"id": "a"}], "models": [],
        })))
        .mount(&server)
        .await;
    server
}

#[tokio::test]
async fn this_computer_is_not_asked_for_through_the_proxy() {
    let server = local_server().await;
    let services = behind_a_dead_proxy(Arc::new(MemoryStore::default()))
        .with_ollama_url(server.uri());
    let candidates = [LocalCandidate {
        preset: "jan",
        label: "Jan",
        base_url: &format!("{}/v1", server.uri()),
    }];
    assert_eq!(services.detect_local_servers(&candidates).await.len(), 1);
    let added = services.add_connection(local(&server, "")).await.unwrap();
    services.test_connection(added.connection.id).await.unwrap();
    services.local_models().await.unwrap();
}

#[tokio::test]
async fn a_server_without_a_key_can_choose_models() {
    let server = local_server().await;
    let services = create_services(Arc::new(MemoryStore::default()));
    let id = services.add_connection(local(&server, "")).await.unwrap().connection.id;
    assert_eq!(services.available_models(id).await.unwrap().len(), 1);
}

#[tokio::test]
async fn a_short_key_is_kept_and_sent() {
    let server = local_server().await;
    let services = create_services(Arc::new(MemoryStore::default()));
    let added = services.add_connection(local(&server, "lm-key")).await.unwrap();
    assert_eq!(added.connection.key_hint, "\u{2022}\u{2022}");
    services.test_connection(added.connection.id).await.unwrap();
    let sent = server.received_requests().await.unwrap();
    let last = sent.last().unwrap().headers.get("authorization").unwrap();
    assert_eq!(last.to_str().unwrap(), "Bearer lm-key");
}

struct NoKeychain;

impl SecretStore for NoKeychain {
    fn set_entry(&self, _: &str, _: &secrecy::SecretString) -> Result<(), SecretError> {
        Err(SecretError::Unavailable("no Secret Service".to_string()))
    }
    fn get_entry(&self, _: &str) -> Result<secrecy::SecretString, SecretError> {
        Err(SecretError::Unavailable("no Secret Service".to_string()))
    }
    fn delete_entry(&self, _: &str) -> Result<(), SecretError> {
        Err(SecretError::Unavailable("no Secret Service".to_string()))
    }
}

#[tokio::test]
async fn a_server_without_a_key_is_deleted_without_a_keychain() {
    let server = local_server().await;
    let services = create_services(Arc::new(NoKeychain));
    let id = services.add_connection(local(&server, "")).await.unwrap().connection.id;
    services.delete_connection(id).unwrap();
    assert!(services.list_connections().unwrap().is_empty());
}
