#![allow(clippy::unwrap_used)]

use aidp_lib::gateway::ConnectionKind;
use aidp_lib::relay::{Host, Lease, Relay, Upstream, Use, PAUSE_AFTER};
use futures_util::StreamExt;
use secrecy::SecretString;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

const KEY: &str = "sk-real-0123456789abcdef";

type Seen = Arc<Mutex<Vec<Use>>>;

fn upstream(kind: ConnectionKind, base: String, host: Host) -> Upstream {
    Upstream { kind, base_url: base, key: SecretString::from(KEY.to_string()), host }
}

fn compat(server: &MockServer, host: Host) -> Upstream {
    upstream(ConnectionKind::OpenaiCompat, format!("{}/v1", server.uri()), host)
}

fn anthropic(server: &MockServer) -> Upstream {
    upstream(ConnectionKind::Anthropic, format!("{}/v1", server.uri()), Host::Anthropic)
}

async fn open(relay: &Relay, id: u32, upstream: Upstream, model: &str) -> (Lease, Seen) {
    let seen: Seen = Arc::default();
    let into = seen.clone();
    let lease = relay
        .open(id, upstream, model.to_string(), move |u| into.lock().unwrap().push(u))
        .await
        .unwrap();
    (lease, seen)
}

fn client() -> reqwest::Client {
    reqwest::Client::builder().no_proxy().build().unwrap()
}

fn post(lease: &Lease, path: &str, body: &str) -> reqwest::RequestBuilder {
    client()
        .post(format!("{}{path}", lease.root()))
        .bearer_auth(lease.key())
        .header("content-type", "application/json")
        .body(body.to_string())
}

fn last(seen: &Seen) -> (u64, u64, u64, bool) {
    let u = *seen.lock().unwrap().last().unwrap();
    (u.tokens_in, u.tokens_cached, u.tokens_out, u.paused)
}

async fn mock(server: &MockServer, at: &str, answer: ResponseTemplate) {
    Mock::given(method("POST")).and(path(at)).respond_with(answer).mount(server).await;
}

fn stream(body: impl Into<String>) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(body.into(), "text/event-stream")
}

fn data(payloads: &[&str]) -> String {
    payloads.iter().map(|p| format!("data: {p}\n\n")).collect()
}

async fn requests(server: &MockServer) -> Vec<Request> {
    server.received_requests().await.unwrap()
}

fn header<'a>(request: &'a Request, name: &str) -> Option<&'a str> {
    request.headers.get(name).and_then(|v| v.to_str().ok())
}

const ASK: &str = r#"{"model":"m","stream":true,"metadata":{"user_id":"u"},"messages":[{"role":"user","content":"hi"}]}"#;

#[tokio::test]
async fn only_the_right_key_host_and_model_get_in() {
    let server = MockServer::start().await;
    mock(&server, "/v1/messages", stream("")).await;
    let relay = Relay::default();
    let (lease, _) = open(&relay, 1, anthropic(&server), "m").await;
    let url = format!("{}/v1/messages", lease.root());

    let none = client().post(&url).body(ASK).send().await.unwrap();
    assert_eq!(none.status(), 401);
    assert_eq!(none.json::<Value>().await.unwrap()["type"], "error");
    let wrong = client().post(&url).bearer_auth(KEY).body(ASK).send().await.unwrap();
    assert_eq!(wrong.status(), 401);
    let x_api_key = client().post(&url).header("x-api-key", lease.key()).body(ASK).send().await.unwrap();
    assert_eq!(x_api_key.status(), 200);
    let rebound = post(&lease, "/v1/messages", ASK).header("host", "evil.example:80").send().await.unwrap();
    assert_eq!(rebound.status(), 403);
    let port = lease.root().rsplit(':').next().unwrap().to_string();
    let named = post(&lease, "/v1/messages?beta=true", ASK)
        .header("host", format!("localhost:{port}"))
        .send()
        .await
        .unwrap();
    assert_eq!(named.status(), 200);
    let other = post(&lease, "/v1/messages", &ASK.replace("\"m\"", "\"n\"")).send().await.unwrap();
    assert_eq!(other.status(), 404);
    assert_eq!(other.json::<Value>().await.unwrap()["error"]["message"], "This tab only runs m.");
    let other = post(&lease, "/v1/responses", r#"{"model":"n"}"#).send().await.unwrap();
    assert_eq!(other.status(), 404);
    // Codex can't use Anthropic.
    let refused = post(&lease, "/v1/responses", r#"{"model":"m"}"#).send().await.unwrap();
    assert_eq!(refused.status(), 400);
    // Only the two good requests went out.
    assert_eq!(requests(&server).await.len(), 2);

    let head = client().head(lease.root()).send().await.unwrap();
    assert_eq!(head.status(), 200);
    let models = client().get(format!("{}/v1/models?limit=9", lease.root())).bearer_auth(lease.key()).send().await.unwrap();
    assert_eq!(
        models.json::<Value>().await.unwrap()["data"],
        json!([{"id":"m","object":"model","type":"model","display_name":"m"}])
    );
    assert_eq!(post(&lease, "/v1/other", ASK).send().await.unwrap().status(), 404);
}

#[tokio::test]
async fn anthropic_gets_the_same_bytes_with_the_real_key() {
    let server = MockServer::start().await;
    let reply = "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":10,\"cache_read_input_tokens\":90,\"output_tokens\":1}}}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":7}}\n\n";
    mock(&server, "/v1/messages", stream(reply).insert_header("request-id", "r1").insert_header("set-cookie", "no")).await;
    mock(&server, "/v1/messages/count_tokens", ResponseTemplate::new(200).set_body_json(json!({"input_tokens":5}))).await;
    let relay = Relay::default();
    let (lease, seen) = open(&relay, 1, anthropic(&server), "m").await;

    // Unusual spacing and order, to show the bytes aren't rewritten.
    let body = r#"{ "stream":true, "model":"m","metadata":{"user_id":"u"}, "messages":[] }"#;
    let answer = post(&lease, "/v1/messages", body)
        .header("anthropic-version", "2023-06-01")
        .header("anthropic-beta", "b1")
        .header("accept", "application/json")
        .header("user-agent", "claude-cli")
        .header("x-app", "cli")
        .send()
        .await
        .unwrap();
    assert_eq!(answer.status(), 200);
    assert_eq!(answer.headers()["request-id"], "r1");
    assert_eq!(answer.headers()["content-type"], "text/event-stream");
    assert!(!answer.headers().contains_key("set-cookie"));
    assert_eq!(answer.text().await.unwrap(), reply);

    let sent = &requests(&server).await[0];
    assert_eq!(sent.body, body.as_bytes());
    assert_eq!(header(sent, "x-api-key"), Some(KEY));
    assert_eq!(header(sent, "authorization"), None);
    assert_eq!(header(sent, "anthropic-version"), Some("2023-06-01"));
    assert_eq!(header(sent, "anthropic-beta"), Some("b1"));
    assert_eq!(header(sent, "accept"), Some("application/json"));
    assert_eq!(header(sent, "user-agent"), None);
    assert_eq!(header(sent, "x-app"), None);
    assert!(sent.headers.iter().all(|(_, v)| !v.to_str().unwrap().contains(lease.key())));
    assert_eq!(last(&seen), (100, 90, 7, false));

    let counted = post(&lease, "/v1/messages/count_tokens", r#"{"model":"m"}"#).send().await.unwrap();
    assert_eq!(counted.json::<Value>().await.unwrap()["input_tokens"], 5);
    // Counting isn't billed.
    assert_eq!(seen.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn others_get_no_account_ids_and_their_errors_come_back_without_the_key() {
    let server = MockServer::start().await;
    let refusal = format!(r#"{{"error":{{"message":"bad key {KEY}"}}}}"#);
    mock(&server, "/v1/messages", ResponseTemplate::new(429).set_body_string(refusal).insert_header("retry-after", "3")).await;
    mock(&server, "/v1/responses", ResponseTemplate::new(200).set_body_json(json!({"usage":{"input_tokens":4,"output_tokens":2}}))).await;
    let relay = Relay::default();
    let (lease, seen) = open(&relay, 1, compat(&server, Host::OpenRouter), "m").await;

    let answer = post(&lease, "/v1/messages", ASK).send().await.unwrap();
    assert_eq!(answer.status(), 429);
    assert_eq!(answer.headers()["retry-after"], "3");
    assert_eq!(answer.text().await.unwrap(), r#"{"error":{"message":"bad key [REDACTED]"}}"#);
    // A refused request used nothing.
    assert!(seen.lock().unwrap().is_empty());
    let count = post(&lease, "/v1/messages/count_tokens", ASK).send().await.unwrap();
    assert_eq!(count.status(), 404);

    let codex = r#"{"model":"m","client_metadata":{"x-codex-installation-id":"i"},"input":[]}"#;
    post(&lease, "/v1/responses", codex).send().await.unwrap().bytes().await.unwrap();
    assert_eq!(last(&seen), (4, 0, 2, false));

    let sent = requests(&server).await;
    assert_eq!(header(&sent[0], "authorization"), Some(format!("Bearer {KEY}").as_str()));
    assert!(!String::from_utf8_lossy(&sent[0].body).contains("metadata"));
    assert_eq!(sent[1].body, br#"{"model":"m","input":[]}"#);
}

#[tokio::test]
async fn chat_asks_for_usage_and_drops_the_ask_when_refused() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(wiremock::matchers::body_string_contains("stream_options"))
        .respond_with(ResponseTemplate::new(400).set_body_string("unknown field stream_options"))
        .mount(&server)
        .await;
    mock(&server, "/v1/chat/completions", stream(data(&[r#"{"choices":[]}"#, "[DONE]"]))).await;
    let relay = Relay::default();
    let mut nokey = compat(&server, Host::Other);
    nokey.key = SecretString::from(String::new());
    let (lease, seen) = open(&relay, 1, nokey, "m").await;
    let body = r#"{"model":"m","stream":true,"messages":[]}"#;
    let answer = post(&lease, "/v1/chat/completions", body).send().await.unwrap();
    assert_eq!(answer.status(), 200);
    answer.bytes().await.unwrap();
    let sent = requests(&server).await;
    assert_eq!(sent.len(), 2);
    assert!(String::from_utf8_lossy(&sent[0].body).contains(r#""include_usage":true"#));
    assert_eq!(sent[1].body, body.as_bytes());
    assert_eq!(header(&sent[0], "authorization"), None);
    // Never reported: the request's size stands for the input.
    assert_eq!(last(&seen), (body.len() as u64 / 4, 0, 0, false));
}

#[tokio::test]
async fn messages_are_translated_and_what_the_provider_added_comes_back() {
    let server = MockServer::start().await;
    let reply = data(&[
        r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","function":{"name":"Read","arguments":"{}"},"extra_content":{"sig":"s"}}]},"finish_reason":"tool_calls"}]}"#,
        r#"{"choices":[],"usage":{"prompt_tokens":50,"completion_tokens":5,"prompt_tokens_details":{"cached_tokens":20}}}"#,
        "[DONE]",
    ]);
    mock(&server, "/v1/chat/completions", stream(reply)).await;
    let relay = Relay::default();
    let (lease, seen) = open(&relay, 1, compat(&server, Host::Gemini), "m").await;

    let answer = post(&lease, "/v1/messages", ASK).header("anthropic-beta", "b").send().await.unwrap();
    assert_eq!(answer.status(), 200);
    assert_eq!(answer.headers()["content-type"], "text/event-stream");
    let text = answer.text().await.unwrap();
    assert!(text.starts_with("event: message_start\n"), "{text}");
    assert!(text.contains("event: content_block_start\n") && text.contains(r#""stop_reason":"tool_use""#));
    assert!(text.ends_with("event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"));
    assert_eq!(last(&seen), (50, 20, 5, false));

    let next = json!({"model":"m","messages":[
        {"role":"assistant","content":[{"type":"tool_use","id":"c1","name":"Read","input":{}}]},
        {"role":"user","content":[{"type":"tool_result","tool_use_id":"c1","content":"x"}]},
    ]});
    let whole = post(&lease, "/v1/messages", &next.to_string()).send().await.unwrap();
    let whole: Value = whole.json().await.unwrap();
    assert_eq!(whole["content"][0]["name"], "Read");
    assert_eq!(whole["usage"]["input_tokens"], 30);

    let sent = requests(&server).await;
    assert_eq!(header(&sent[0], "anthropic-beta"), None);
    let second: Value = sent[1].body_json().unwrap();
    assert_eq!(second["messages"][0]["tool_calls"][0]["extra_content"]["sig"], "s");
}

#[tokio::test]
async fn translated_errors_take_the_callers_shape() {
    let server = MockServer::start().await;
    mock(&server, "/v1/chat/completions", ResponseTemplate::new(429).set_body_json(json!({"error":{"message":"slow"}})).insert_header("retry-after", "9")).await;
    let relay = Relay::default();
    let (lease, _) = open(&relay, 1, compat(&server, Host::Other), "m").await;
    for (at, kind) in [("/v1/messages", "error"), ("/v1/responses", "")] {
        let answer = post(&lease, at, r#"{"model":"m","stream":true}"#).send().await.unwrap();
        assert_eq!(answer.status(), 429);
        assert_eq!(answer.headers()["retry-after"], "9");
        let body: Value = answer.json().await.unwrap();
        assert_eq!(body["error"]["message"], "slow");
        assert_eq!(body["error"]["type"], "rate_limit_error");
        assert_eq!(body["type"].as_str().unwrap_or(""), kind);
    }
}

#[tokio::test]
async fn a_cut_off_translation_fails_and_still_counts() {
    let server = MockServer::start().await;
    mock(&server, "/v1/chat/completions", stream(data(&[r#"{"choices":[{"delta":{"content":"Hel"}}]}"#]))).await;
    let relay = Relay::default();
    let (lease, seen) = open(&relay, 1, compat(&server, Host::Other), "m").await;
    let text = post(&lease, "/v1/responses", r#"{"model":"m","stream":true,"input":"hi"}"#)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(text.contains("response.output_text.delta") && text.contains("event: response.failed"), "{text}");
    assert!(last(&seen).0 > 0);
    let messages = post(&lease, "/v1/messages", r#"{"model":"m","stream":true}"#).send().await.unwrap();
    assert!(messages.text().await.unwrap().contains("event: error\n"));
    let whole = post(&lease, "/v1/messages", r#"{"model":"m"}"#).send().await.unwrap();
    assert_eq!(whole.status(), 502);
}

#[tokio::test]
async fn a_million_new_tokens_pause_the_tab_until_continue() {
    let server = MockServer::start().await;
    let usage = json!({"usage":{"prompt_tokens": PAUSE_AFTER + 500, "completion_tokens": 0,
        "prompt_tokens_details": {"cached_tokens": 501}}});
    mock(&server, "/v1/chat/completions", ResponseTemplate::new(200).set_body_json(usage)).await;
    let relay = Relay::default();
    let (lease, seen) = open(&relay, 7, compat(&server, Host::Other), "m").await;
    let ask = || post(&lease, "/v1/chat/completions", r#"{"model":"m"}"#).send();

    ask().await.unwrap().bytes().await.unwrap();
    // One short of the limit: cached input doesn't count.
    assert!(!last(&seen).3);
    ask().await.unwrap().bytes().await.unwrap();
    assert!(last(&seen).3);
    let paused = ask().await.unwrap();
    assert_eq!(paused.status(), 400);
    assert!(paused.text().await.unwrap().contains("Click Continue"));
    assert_eq!(requests(&server).await.len(), 2);

    relay.resume(7);
    assert!(!last(&seen).3);
    let answer = ask().await.unwrap();
    assert_eq!(answer.status(), 200);
}

/// A provider that answers with a stream whose pieces the test sends one by one.
/// Returns its base URL and the connection, once the relay has asked.
async fn hand_fed() -> (String, tokio::task::JoinHandle<TcpStream>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut seen = Vec::new();
        // The bodies here end with their messages list.
        while !seen.ends_with(b"]}") {
            let mut some = [0u8; 1024];
            let n = stream.read(&mut some).await.unwrap();
            assert!(n > 0);
            seen.extend_from_slice(&some[..n]);
        }
        let head = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\n\r\n";
        stream.write_all(head.as_bytes()).await.unwrap();
        stream
    });
    (base, server)
}

async fn chunk(stream: &mut TcpStream, text: &str) {
    stream.write_all(format!("{:x}\r\n{text}\r\n", text.len()).as_bytes()).await.unwrap();
}

/// The relay has hung up on the provider.
async fn hung_up(stream: &mut TcpStream) {
    let mut some = [0u8; 64];
    let read = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut some)).await.unwrap();
    assert!(matches!(read, Ok(0) | Err(_)), "{read:?}");
}

async fn until(what: impl Fn() -> bool) {
    for _ in 0..500 {
        if what() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("never happened");
}

const STREAM_CHAT: &str = r#"{"model":"m","stream":true,"stream_options":{"include_usage":true},"messages":[]}"#;

#[tokio::test]
async fn a_stream_arrives_in_pieces_and_a_dropped_one_counts() {
    let (base, provider) = hand_fed().await;
    let relay = Relay::default();
    let (lease, seen) = open(&relay, 1, upstream(ConnectionKind::OpenaiCompat, base, Host::Other), "m").await;
    let answer = post(&lease, "/v1/chat/completions", STREAM_CHAT).send().await.unwrap();
    let mut body = answer.bytes_stream();
    let mut provider = provider.await.unwrap();
    chunk(&mut provider, "data: one\n\n").await;
    let first = tokio::time::timeout(Duration::from_secs(5), body.next()).await.unwrap().unwrap().unwrap();
    assert_eq!(first, "data: one\n\n");
    chunk(&mut provider, "data: two\n\n").await;
    assert_eq!(body.next().await.unwrap().unwrap(), "data: two\n\n");
    drop(provider);
    // Cut off, not ended: the agent can't take it for the whole reply.
    assert!(body.next().await.unwrap().is_err());
    until(|| !seen.lock().unwrap().is_empty()).await;
    assert_eq!(last(&seen), (STREAM_CHAT.len() as u64 / 4, 0, 0, false));
}

#[tokio::test]
async fn hanging_up_stops_the_provider_and_counts() {
    let (base, provider) = hand_fed().await;
    let relay = Relay::default();
    let (lease, seen) = open(&relay, 1, upstream(ConnectionKind::OpenaiCompat, base, Host::Other), "m").await;
    let answer = post(&lease, "/v1/chat/completions", STREAM_CHAT).send().await.unwrap();
    let mut provider = provider.await.unwrap();
    chunk(&mut provider, "data: one\n\n").await;
    drop(answer);
    hung_up(&mut provider).await;
    until(|| !seen.lock().unwrap().is_empty()).await;
}

#[tokio::test]
async fn closing_the_tab_ends_its_request_and_the_last_one_closes_the_port() {
    let (base, provider) = hand_fed().await;
    let server = MockServer::start().await;
    mock(&server, "/v1/chat/completions", ResponseTemplate::new(200)).await;
    let relay = Relay::default();
    let (one, _) = open(&relay, 1, upstream(ConnectionKind::OpenaiCompat, base, Host::Other), "m").await;
    let (two, _) = open(&relay, 2, compat(&server, Host::Other), "n").await;
    assert_eq!(one.root(), two.root());
    assert_ne!(one.key(), two.key());
    let cross = post(&two, "/v1/chat/completions", r#"{"model":"m"}"#).send().await.unwrap();
    assert_eq!(cross.status(), 404);

    let answer = post(&one, "/v1/chat/completions", STREAM_CHAT).send().await.unwrap();
    let mut body = answer.bytes_stream();
    let mut provider = provider.await.unwrap();
    chunk(&mut provider, "data: one\n\n").await;
    body.next().await.unwrap().unwrap();
    let (root, key) = (one.root().to_string(), one.key().to_string());
    drop(one);
    assert!(body.next().await.unwrap().is_err());
    hung_up(&mut provider).await;
    let gone = client().get(format!("{root}/v1/models")).bearer_auth(key).send().await.unwrap();
    assert_eq!(gone.status(), 401);

    drop(two);
    let address = root.trim_start_matches("http://").to_string();
    for _ in 0..500 {
        if TcpStream::connect(&address).await.is_err() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the port stayed open");
}

#[tokio::test]
async fn an_unreachable_provider_is_a_502() {
    let relay = Relay::default();
    let nowhere = upstream(ConnectionKind::OpenaiCompat, "http://127.0.0.1:1/v1".to_string(), Host::Other);
    let (lease, seen) = open(&relay, 1, nowhere, "m").await;
    let answer = post(&lease, "/v1/messages", ASK).send().await.unwrap();
    assert_eq!(answer.status(), 502);
    assert!(seen.lock().unwrap().is_empty());
}
