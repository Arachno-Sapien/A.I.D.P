//! Online MCP servers (decision 0039), against fake ones on this computer.
#![allow(clippy::unwrap_used)]

mod common;

use aidp_lib::mcp::hub::Hub;
use aidp_lib::mcp::oauth::{self, Credential};
use aidp_lib::mcp::{check_command, McpError, ServerConfig, CALL_TIMEOUT};
use aidp_lib::secrets::{MemoryStore, SecretError, SecretStore};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use common::TempDir;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio_util::sync::CancellationToken;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

/// A small MCP server over HTTP: one tool, `echo`.
struct Fake {
    /// The only token it takes; `None` takes anyone.
    token: Option<&'static str>,
    /// Answers as an event stream.
    stream: bool,
    /// Forgets the conversation at the nth tool call.
    forget_at: usize,
    calls: AtomicUsize,
}

impl Fake {
    fn new(token: Option<&'static str>) -> Self {
        Self { token, stream: false, forget_at: 0, calls: AtomicUsize::new(0) }
    }
}

impl Respond for Fake {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let header = |name: &str| {
            request.headers.get(name).and_then(|v| v.to_str().ok()).map(str::to_string)
        };
        if let Some(token) = self.token
            && header("authorization") != Some(format!("Bearer {token}"))
        {
            return ResponseTemplate::new(401);
        }
        let message: Value = request.body_json().unwrap();
        let result = match message["method"].as_str().unwrap() {
            // Newer than what A.I.D.P asks for, as TinyFish answers.
            "initialize" => json!({
                "protocolVersion": "2025-11-25", "capabilities": { "tools": {} },
                "serverInfo": { "name": "fake", "version": "1" },
            }),
            "tools/list" => json!({ "tools": [
                { "name": "echo", "description": "Returns its text.", "inputSchema": { "type": "object" } },
            ] }),
            "tools/call" => {
                let n = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
                if n == self.forget_at {
                    return ResponseTemplate::new(404);
                }
                let text = message["params"]["arguments"]["text"].clone();
                json!({ "content": [{ "type": "text", "text": text }] })
            }
            // Notifications.
            _ => return ResponseTemplate::new(202),
        };
        if message["method"] != "initialize" {
            assert_eq!(header("mcp-session-id").as_deref(), Some("s1"));
            assert_eq!(header("mcp-protocol-version").as_deref(), Some("2025-11-25"));
        }
        let answer = json!({ "jsonrpc": "2.0", "id": message["id"], "result": result });
        let reply = ResponseTemplate::new(200).insert_header("mcp-session-id", "s1");
        if self.stream {
            let progress = json!({ "jsonrpc": "2.0", "method": "notifications/progress", "params": {} });
            reply.set_body_raw(
                format!("event: message\ndata: {progress}\n\nevent: message\ndata: {answer}\n\n"),
                "text/event-stream",
            )
        } else {
            reply.set_body_json(answer)
        }
    }
}

struct Setup {
    server: MockServer,
    hub: Hub,
    secrets: Arc<MemoryStore>,
    _dir: TempDir,
}

async fn setup(fake: Fake) -> Setup {
    let server = MockServer::start().await;
    Mock::given(method("POST")).and(path("/mcp")).respond_with(fake).mount(&server).await;
    let dir = TempDir::new();
    let secrets = Arc::new(MemoryStore::default());
    let http = aidp_lib::gateway::http::client().unwrap();
    let hub = Hub::new(dir.path().to_path_buf()).with_online(http, secrets.clone());
    Setup { server, hub, secrets, _dir: dir }
}

impl Setup {
    fn config(&self) -> ServerConfig {
        ServerConfig {
            id: 7,
            name: "fake".to_string(),
            command: format!("{}/mcp", self.server.uri()),
            enabled: true,
            auto_approve: false,
            signed_in: Some(false),
        }
    }

    async fn start(&self) -> Result<usize, McpError> {
        self.hub.start(&self.config(), &CancellationToken::new()).await
    }

    async fn echo(&self, text: &str) -> Result<String, McpError> {
        let cancel = CancellationToken::new();
        let args = json!({ "text": text });
        let call = self.hub.call(7, "mcp__fake__echo", args, CALL_TIMEOUT, &cancel);
        call.await.map(|r| r.text)
    }

    /// The Authorization headers the MCP address got.
    async fn sent(&self) -> Vec<Option<String>> {
        let all = self.server.received_requests().await.unwrap();
        all.iter()
            .filter(|r| r.url.path() == "/mcp")
            .map(|r| r.headers.get("authorization").map(|v| v.to_str().unwrap().to_string()))
            .collect()
    }
}

#[tokio::test]
async fn tools_work_over_the_web() {
    for stream in [false, true] {
        let s = setup(Fake { stream, ..Fake::new(None) }).await;
        assert_eq!(s.start().await, Ok(1), "stream: {stream}");
        assert_eq!(s.echo("hi").await, Ok("hi".to_string()));
        assert_eq!(s.echo("again").await, Ok("again".to_string()));
        s.hub.stop_all().await;
        assert!(!s.hub.is_running(7).await);
    }
}

#[tokio::test]
async fn a_server_that_wants_a_sign_in_says_so() {
    let s = setup(Fake::new(Some("tok-right"))).await;
    assert_eq!(s.start().await, Err(McpError::SignIn));
    assert!(!s.hub.is_running(7).await);

    // A wrong token is the same: sign in.
    s.hub.use_token(&s.config(), "tok-wrong").await.unwrap();
    assert_eq!(s.start().await, Err(McpError::SignIn));

    s.hub.use_token(&s.config(), " tok-right ").await.unwrap();
    assert_eq!(s.start().await, Ok(1));
    assert_eq!(s.echo("hi").await, Ok("hi".to_string()));

    // Signing out ends it and forgets the token.
    s.hub.sign_out(7).await.unwrap();
    assert!(s.secrets.is_empty());
    assert_eq!(s.start().await, Err(McpError::SignIn));
    let sent = s.sent().await;
    assert_eq!(sent.first(), Some(&None));
    assert_eq!(sent.last(), Some(&None));
}

#[tokio::test]
async fn a_forgotten_conversation_starts_again_at_the_next_use() {
    let s = setup(Fake { forget_at: 1, ..Fake::new(None) }).await;
    s.start().await.unwrap();
    assert!(matches!(s.echo("hi").await, Err(McpError::Closed { .. })));
    s.start().await.unwrap();
    assert_eq!(s.echo("hi").await, Ok("hi".to_string()));
}

#[tokio::test]
async fn an_unreachable_or_broken_server_is_an_error() {
    let s = setup(Fake::new(None)).await;
    let gone = ServerConfig { command: "http://127.0.0.1:1/mcp".to_string(), ..s.config() };
    let err = s.hub.start(&gone, &CancellationToken::new()).await.unwrap_err();
    assert!(err.to_string().contains("couldn't reach it"), "{err}");

    let page = ServerConfig { command: format!("{}/nothing", s.server.uri()), ..s.config() };
    let err = s.hub.start(&page, &CancellationToken::new()).await.unwrap_err();
    assert!(err.to_string().contains("HTTP 404"), "{err}");
}

#[tokio::test]
async fn stop_ends_a_call_in_flight() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(30)))
        .mount(&server)
        .await;
    let dir = TempDir::new();
    let http = aidp_lib::gateway::http::client().unwrap();
    let hub = Hub::new(dir.path().to_path_buf())
        .with_online(http, Arc::new(MemoryStore::default()));
    let config = ServerConfig {
        id: 7,
        name: "slow".to_string(),
        command: server.uri(),
        enabled: true,
        auto_approve: false,
        signed_in: None,
    };
    let cancel = CancellationToken::new();
    let stop = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(200)).await;
        stop.cancel();
    });
    let started = std::time::Instant::now();
    assert_eq!(hub.start(&config, &cancel).await, Err(McpError::Stopped));
    assert!(started.elapsed() < Duration::from_secs(5));
}

/// The sign-in side of the fake: everything a service publishes, and its token address.
async fn mount_sign_in(server: &MockServer, registers: bool) {
    let uri = server.uri();
    let get = |p: &'static str, body: Value| {
        Mock::given(method("GET")).and(path(p)).respond_with(ResponseTemplate::new(200).set_body_json(body))
    };
    get(
        "/.well-known/oauth-protected-resource/mcp",
        json!({
            "resource": format!("{uri}/mcp"),
            "authorization_servers": [format!("{uri}/id")],
            "scopes_supported": ["read", "offline_access"],
        }),
    )
    .mount(server)
    .await;
    let mut about = json!({
        "issuer": format!("{uri}/id"),
        "authorization_endpoint": format!("{uri}/authorize?tenant=a"),
        "token_endpoint": format!("{uri}/token"),
        "code_challenge_methods_supported": ["S256"],
    });
    if registers {
        about["registration_endpoint"] = json!(format!("{uri}/register"));
    }
    get("/.well-known/oauth-authorization-server/id", about).mount(server).await;
    Mock::given(method("POST"))
        .and(path("/register"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({
            "client_id": "app-1", "token_endpoint_auth_method": "none",
        })))
        .mount(server)
        .await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "tok-right", "token_type": "Bearer",
            "expires_in": 3600, "refresh_token": "ref-1",
        })))
        .mount(server)
        .await;
}

fn form(request: &Request) -> std::collections::HashMap<String, String> {
    let body = String::from_utf8(request.body.clone()).unwrap();
    let url = reqwest::Url::parse(&format!("http://x/?{body}")).unwrap();
    url.query_pairs().into_owned().collect()
}

#[tokio::test]
async fn the_user_signs_in_in_the_browser() {
    let s = setup(Fake::new(Some("tok-right"))).await;
    mount_sign_in(&s.server, true).await;

    // The "browser": a stranger's answer first, then the user's.
    let page: Arc<Mutex<Option<reqwest::Url>>> = Arc::default();
    let seen = page.clone();
    let open = move |url: &reqwest::Url| {
        *seen.lock().unwrap() = Some(url.clone());
        let q: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        let (back, state) = (q["redirect_uri"].clone(), q["state"].clone());
        tokio::spawn(async move {
            let wrong = reqwest::get(format!("{back}?code=evil&state=guess")).await.unwrap();
            assert_eq!(wrong.status(), 404);
            let right = reqwest::get(format!("{back}?code=good%2Fcode&state={state}")).await.unwrap();
            assert!(right.text().await.unwrap().contains("You're signed in"));
        });
        Ok(())
    };
    s.hub.sign_in(&s.config(), open).await.unwrap();

    let page = page.lock().unwrap().clone().unwrap();
    assert_eq!(page.path(), "/authorize");
    let q: std::collections::HashMap<_, _> = page.query_pairs().into_owned().collect();
    assert_eq!(q["tenant"], "a");
    assert_eq!(q["client_id"], "app-1");
    assert_eq!(q["scope"], "read offline_access");
    assert_eq!(q["resource"], format!("{}/mcp", s.server.uri()));
    assert!(q["redirect_uri"].starts_with("http://127.0.0.1:"));

    let all = s.server.received_requests().await.unwrap();
    let token = form(all.iter().find(|r| r.url.path() == "/token").unwrap());
    assert_eq!(token["code"], "good/code");
    assert_eq!(token["client_id"], "app-1");
    assert_eq!(token["redirect_uri"], q["redirect_uri"]);
    assert_eq!(token["resource"], q["resource"]);
    // Only whoever started this sign-in can finish it.
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(token["code_verifier"].as_bytes()));
    assert_eq!(q["code_challenge"], challenge);
    assert_eq!(q["code_challenge_method"], "S256");

    assert_eq!(s.start().await, Ok(1));
    assert_eq!(s.echo("hi").await, Ok("hi".to_string()));
}

#[tokio::test]
async fn a_refused_sign_in_is_renewed_once_and_kept() {
    let s = setup(Fake::new(Some("tok-right"))).await;
    mount_sign_in(&s.server, true).await;
    let old: Credential = serde_json::from_value(json!({
        "access_token": "tok-old", "expires_at": null,
        "refresh": {
            "token": "ref-0", "endpoint": format!("{}/token", s.server.uri()),
            "app": { "id": "app-1", "secret": null, "basic": false },
            "resource": format!("{}/mcp", s.server.uri()),
        },
    }))
    .unwrap();
    oauth::save(s.secrets.as_ref(), 7, &old).unwrap();

    assert_eq!(s.start().await, Ok(1));
    assert_eq!(s.echo("hi").await, Ok("hi".to_string()));
    let all = s.server.received_requests().await.unwrap();
    let renewals: Vec<_> = all.iter().filter(|r| r.url.path() == "/token").collect();
    assert_eq!(renewals.len(), 1);
    let sent = form(renewals[0]);
    assert_eq!(sent["grant_type"], "refresh_token");
    assert_eq!(sent["refresh_token"], "ref-0");

    // After a restart the new one is there.
    let kept = serde_json::to_value(oauth::load(s.secrets.as_ref(), 7).unwrap()).unwrap();
    assert_eq!(kept["access_token"], "tok-right");
    assert_eq!(kept["refresh"]["token"], "ref-1");
}

#[tokio::test]
async fn a_service_without_registration_points_at_tokens() {
    let s = setup(Fake::new(Some("tok-right"))).await;
    mount_sign_in(&s.server, false).await;
    let opened = |_: &reqwest::Url| panic!("no page should open");
    let err = s.hub.sign_in(&s.config(), opened).await.unwrap_err();
    assert!(err.contains("Use a token"), "{err}");
    assert!(s.secrets.is_empty());
}

#[tokio::test]
async fn a_sign_in_for_another_address_is_refused() {
    let s = setup(Fake::new(Some("tok-right"))).await;
    let about = json!({
        "resource": "https://other.example/mcp",
        "authorization_servers": ["https://other.example"],
    });
    Mock::given(method("GET"))
        .and(path("/.well-known/oauth-protected-resource/mcp"))
        .respond_with(ResponseTemplate::new(200).set_body_json(about))
        .mount(&s.server)
        .await;
    let err = s.hub.sign_in(&s.config(), |_| Ok(())).await.unwrap_err();
    assert!(err.contains("different address"), "{err}");
}

#[tokio::test]
async fn cancel_ends_a_sign_in() {
    let s = setup(Fake::new(Some("tok-right"))).await;
    mount_sign_in(&s.server, true).await;
    let hub = s.hub.clone();
    let open = move |_: &reqwest::Url| {
        hub.cancel_test(7);
        Ok(())
    };
    let err = s.hub.sign_in(&s.config(), open).await.unwrap_err();
    assert_eq!(err, "Sign-in cancelled.");
    assert!(s.secrets.is_empty());
}

#[tokio::test]
async fn a_program_has_no_sign_in() {
    let s = setup(Fake::new(None)).await;
    let program = ServerConfig { command: "node x.js".to_string(), ..s.config() };
    assert!(s.hub.use_token(&program, "tok").await.is_err());
    assert!(s.hub.sign_in(&program, |_| Ok(())).await.is_err());
    assert!(s.secrets.is_empty());
}

#[test]
fn addresses_are_checked() {
    for ok in [
        "https://mcp.example/mcp",
        "HTTPS://mcp.example",
        "http://127.0.0.1:3845/mcp",
        "http://localhost:3845/mcp",
        "http://[::1]:3845/mcp",
    ] {
        assert!(check_command(ok).is_ok(), "{ok}");
    }
    for bad in [
        "http://mcp.example/mcp",
        "http://192.168.1.5/mcp",
        "https://user:pass@mcp.example/mcp",
        "https://mcp.example/mcp --flag",
        "https://",
    ] {
        assert!(check_command(bad).is_err(), "{bad}");
    }
    // Still a program.
    assert!(check_command("npx -y mcp-remote https://mcp.example/mcp").is_ok());
}

#[test]
fn a_program_is_never_signed_in() {
    let conn = aidp_lib::db::open_in_memory().unwrap();
    let keys = Arc::new(MemoryStore::default());
    let services =
        aidp_lib::connections::Services::new(conn, keys.clone(), reqwest::Client::new());
    services.add_mcp_server("local", "node x.js").unwrap();
    let online = services.add_mcp_server("web", "https://mcp.example/mcp").unwrap();
    let state = || -> Vec<Option<bool>> {
        services.mcp_servers().unwrap().iter().map(|s| s.signed_in).collect()
    };
    assert_eq!(state(), [None, Some(false)]);
    oauth::save(keys.as_ref(), online.id, &Credential::from_token("tok").unwrap()).unwrap();
    assert_eq!(state(), [None, Some(true)]);
    keys.delete_long(&format!("mcp-{}", online.id)).unwrap();
    assert_eq!(state(), [None, Some(false)]);
}

/// Real services: signing in gets as far as the page the browser would show.
#[tokio::test]
#[ignore = "needs the internet"]
async fn live_sign_in_pages() {
    let dir = TempDir::new();
    let http = aidp_lib::gateway::http::client().unwrap();
    let hub = Hub::new(dir.path().to_path_buf())
        .with_online(http, Arc::new(MemoryStore::default()));
    for (name, address) in [
        ("context7", "https://mcp.context7.com/mcp"),
        ("figma", "https://mcp.figma.com/mcp"),
        ("github", "https://api.githubcopilot.com/mcp/"),
        ("linear", "https://mcp.linear.app/mcp"),
        ("notion", "https://mcp.notion.com/mcp"),
        ("sentry", "https://mcp.sentry.dev/mcp"),
        ("supabase", "https://mcp.supabase.com/mcp"),
        ("tinyfish", "https://agent.tinyfish.ai/mcp"),
    ] {
        let config = ServerConfig {
            id: 1,
            name: name.to_string(),
            command: address.to_string(),
            enabled: true,
            auto_approve: false,
            signed_in: Some(false),
        };
        let cancel = CancellationToken::new();
        let started = hub.start(&config, &cancel).await.map_err(|e| e.to_string());
        let specs = hub.specs(&[1]).await;
        let tools: Vec<_> = specs.iter().map(|s| s.name.as_str()).collect();
        let page = Mutex::new(String::new());
        let open = |url: &reqwest::Url| {
            let names: Vec<_> = url.query_pairs().map(|(k, _)| k.into_owned()).collect();
            *page.lock().unwrap() =
                format!("{}{} [{}]", url.host_str().unwrap(), url.path(), names.join(" "));
            Err("stopped before the browser".to_string())
        };
        let sign_in = hub.sign_in(&config, open).await;
        let page = page.lock().unwrap().clone();
        println!("{name}\n  start: {started:?} {tools:?}\n  sign-in: {sign_in:?}\n  page: {page}");
        hub.stop_all().await;
    }
}

/// A real server that takes anyone.
#[tokio::test]
#[ignore = "needs the internet"]
async fn live_context7_answers() {
    let dir = TempDir::new();
    let http = aidp_lib::gateway::http::client().unwrap();
    let hub = Hub::new(dir.path().to_path_buf())
        .with_online(http, Arc::new(MemoryStore::default()));
    let config = ServerConfig {
        id: 1,
        name: "context7".to_string(),
        command: "https://mcp.context7.com/mcp".to_string(),
        enabled: true,
        auto_approve: false,
        signed_in: Some(false),
    };
    let cancel = CancellationToken::new();
    hub.start(&config, &cancel).await.unwrap();
    let args = json!({ "libraryName": "react", "query": "useState" });
    let res = hub
        .call(1, "mcp__context7__resolve-library-id", args, CALL_TIMEOUT, &cancel)
        .await
        .unwrap();
    println!("{}", res.text.chars().take(400).collect::<String>());
    assert!(!res.is_error);
    hub.stop_all().await;
}

fn online(server: &MockServer) -> ServerConfig {
    ServerConfig {
        id: 7,
        name: "web".to_string(),
        command: format!("{}/mcp", server.uri()),
        enabled: true,
        auto_approve: false,
        signed_in: None,
    }
}

struct Slow(Fake);

impl Respond for Slow {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        self.0.respond(request).set_delay(Duration::from_millis(300))
    }
}

#[tokio::test]
async fn signing_out_drops_a_start_in_flight() {
    let server = MockServer::start().await;
    Mock::given(method("POST")).respond_with(Slow(Fake::new(None))).mount(&server).await;
    let dir = TempDir::new();
    let http = aidp_lib::gateway::http::client().unwrap();
    let hub = Hub::new(dir.path().to_path_buf()).with_online(http, Arc::new(MemoryStore::default()));
    let (h, config) = (hub.clone(), online(&server));
    let start = tokio::spawn(async move { h.start(&config, &CancellationToken::new()).await });
    tokio::time::sleep(Duration::from_millis(200)).await;
    hub.sign_out(7).await.unwrap();
    assert_eq!(start.await.unwrap(), Err(McpError::Stopped));
    assert!(!hub.is_running(7).await);
}

/// Answers a renewal, after forgetting the sign-in as Sign out would.
struct SignOutThenRenew(Arc<MemoryStore>);

impl Respond for SignOutThenRenew {
    fn respond(&self, _: &Request) -> ResponseTemplate {
        oauth::delete(self.0.as_ref(), 7).unwrap();
        ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "tok-new", "token_type": "Bearer", "expires_in": 3600,
        }))
    }
}

#[tokio::test]
async fn a_renewal_does_not_bring_back_a_deleted_sign_in() {
    let server = MockServer::start().await;
    let store = Arc::new(MemoryStore::default());
    let ended = json!({
        "access_token": "tok-old", "expires_at": 0,
        "refresh": {
            "token": "ref-0", "endpoint": format!("{}/token", server.uri()),
            "app": { "id": "app-1", "secret": null, "basic": false },
            "resource": format!("{}/mcp", server.uri()),
        },
    });
    store.set_long("mcp-7", &ended.to_string().into()).unwrap();
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(SignOutThenRenew(store.clone()))
        .expect(1..)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/mcp"))
        .respond_with(Fake::new(None))
        .mount(&server)
        .await;
    let dir = TempDir::new();
    let http = aidp_lib::gateway::http::client().unwrap();
    let hub = Hub::new(dir.path().to_path_buf()).with_online(http, store.clone());
    hub.start(&online(&server), &CancellationToken::new()).await.unwrap();
    assert!(oauth::load(store.as_ref(), 7).is_none(), "the sign-in came back");
}

struct NoKeychain;

fn none<T>() -> Result<T, SecretError> {
    Err(SecretError::Unavailable("no Secret Service".to_string()))
}

impl SecretStore for NoKeychain {
    fn set_entry(&self, _: &str, _: &secrecy::SecretString) -> Result<(), SecretError> {
        none()
    }
    fn get_entry(&self, _: &str) -> Result<secrecy::SecretString, SecretError> {
        none()
    }
    fn delete_entry(&self, _: &str) -> Result<(), SecretError> {
        none()
    }
}

/// Linux with no Secret Service: a program has no sign-in, so the keychain is left alone.
#[tokio::test]
async fn removing_needs_the_keychain_for_online_servers_only() {
    let server = MockServer::start().await;
    Mock::given(method("POST")).respond_with(Fake::new(None)).mount(&server).await;
    let dir = TempDir::new();
    let http = aidp_lib::gateway::http::client().unwrap();
    let hub = Hub::new(dir.path().to_path_buf())
        .with_online(http, Arc::new(NoKeychain));

    let program = ServerConfig { id: 1, command: "node x.mjs".to_string(), ..online(&server) };
    assert_eq!(hub.remove(&program).await, Ok(()));

    let web = online(&server);
    hub.start(&web, &CancellationToken::new()).await.unwrap();
    assert!(hub.remove(&web).await.is_err());
    // Left as it was: running, and free to start.
    assert!(hub.is_running(7).await);
    assert_eq!(hub.start(&web, &CancellationToken::new()).await, Ok(1));
    hub.stop_all().await;
}
