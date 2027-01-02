//! Signing in to an online MCP server (decision 0039): OAuth 2.1 with PKCE, as the MCP
//! specification describes it. The tokens stay in the keychain, and go only to the
//! server they are for and to its sign-in service.

use super::{is_safe_address, is_this_computer, PROTOCOL_VERSION};
use crate::gateway::http::Clients;
use crate::secrets::{SecretError, SecretStore};
use base64::engine::general_purpose::URL_SAFE_NO_PAD as BASE64URL;
use base64::Engine as _;
use futures_util::StreamExt;
use reqwest::{RequestBuilder, Response, Url};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;

/// How long the user has to finish in the browser.
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(300);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// More than any metadata or token answer needs.
const MAX_ANSWER: usize = 256 * 1024;
const MAX_TOKEN_CHARS: usize = 8_000;

const NO_REGISTRATION: &str = "This service doesn't let new apps sign in. If it gives out access tokens, make one there and choose Use a token.";

/// A sign-in or token as kept in the keychain. No Debug, so it can't end up in a log.
#[derive(Serialize, Deserialize, Clone)]
pub struct Credential {
    pub(super) access_token: String,
    /// In seconds since 1970.
    expires_at: Option<u64>,
    refresh: Option<Refresh>,
}

#[derive(Serialize, Deserialize, Clone)]
struct Refresh {
    token: String,
    endpoint: String,
    app: App,
    resource: String,
}

/// What the service registered A.I.D.P as, for this one sign-in.
#[derive(Serialize, Deserialize, Clone)]
struct App {
    id: String,
    secret: Option<String>,
    /// Send the secret in the Authorization header instead of the body.
    basic: bool,
}

impl Credential {
    pub fn from_token(token: &str) -> Result<Self, String> {
        let token = token.trim();
        let plain = token.bytes().all(|b| b.is_ascii_graphic());
        if token.is_empty() || token.len() > MAX_TOKEN_CHARS || !plain {
            return Err("That doesn't look like a token.".to_string());
        }
        Ok(Self {
            access_token: token.to_string(),
            expires_at: None,
            refresh: None,
        })
    }

    /// Whether it ends within a minute and can be renewed.
    pub(super) fn needs_renewal(&self) -> bool {
        self.refresh.is_some() && self.expires_at.is_some_and(|t| now() + 60 >= t)
    }

    pub(super) async fn renewed(&self, http: &Clients) -> Result<Self, String> {
        let Some(old) = &self.refresh else {
            return Err("there is nothing to renew it with".to_string());
        };
        let endpoint = Url::parse(&old.endpoint).map_err(|e| e.to_string())?;
        let params = [
            ("grant_type", "refresh_token"),
            ("refresh_token", old.token.as_str()),
            ("resource", old.resource.as_str()),
        ];
        token_request(http, &endpoint, &old.app, &params, &old.resource, Some(&old.token)).await
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn account(id: u32) -> String {
    format!("mcp-{id}")
}

pub fn load(secrets: &dyn SecretStore, id: u32) -> Option<Credential> {
    let kept = secrets.get_long(&account(id)).ok()?;
    serde_json::from_str(kept.expose_secret()).ok()
}

pub fn save(secrets: &dyn SecretStore, id: u32, credential: &Credential) -> Result<(), String> {
    let text = serde_json::to_string(credential).map_err(|e| e.to_string())?;
    secrets.set_long(&account(id), &SecretString::from(text)).map_err(keychain_error)
}

pub fn delete(secrets: &dyn SecretStore, id: u32) -> Result<(), String> {
    secrets.delete_long(&account(id)).map_err(keychain_error)
}

fn keychain_error(err: SecretError) -> String {
    match err {
        SecretError::NotFound => "It isn't in the system keychain.".to_string(),
        SecretError::Unavailable(m) => format!("Couldn't use the system keychain: {m}"),
    }
}

/// Signs the user in to `server`. `open` shows a page in their browser.
pub async fn sign_in(
    http: &Clients,
    server: &Url,
    open: impl Fn(&Url) -> Result<(), String> + Send + Sync,
    cancel: &CancellationToken,
) -> Result<Credential, String> {
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err("Sign-in cancelled.".to_string()),
        res = flow(http, server, open) => res,
        _ = tokio::time::sleep(SIGN_IN_TIMEOUT) => {
            Err("The sign-in wasn't finished in your browser in time.".to_string())
        }
    }
}

async fn flow(
    http: &Clients,
    server: &Url,
    open: impl Fn(&Url) -> Result<(), String> + Send + Sync,
) -> Result<Credential, String> {
    let wanted = discover(http, server).await?;

    let listener = TcpListener::bind(("127.0.0.1", 0)).await.map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let back = format!("http://127.0.0.1:{port}/callback");

    let app = register(http, &wanted, &back).await?;
    let verifier = random()?;
    let state = random()?;
    let challenge = BASE64URL.encode(Sha256::digest(verifier.as_bytes()));

    let mut page = wanted.authorize.clone();
    page.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", &app.id)
        .append_pair("redirect_uri", &back)
        .append_pair("state", &state)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("resource", &wanted.resource);
    if let Some(scope) = &wanted.scope {
        page.query_pairs_mut().append_pair("scope", scope);
    }
    open(&page)?;

    let code = wait_for_code(&listener, &state, &wanted.issuer).await?;
    let params = [
        ("grant_type", "authorization_code"),
        ("code", code.as_str()),
        ("redirect_uri", back.as_str()),
        ("code_verifier", verifier.as_str()),
        ("resource", wanted.resource.as_str()),
    ];
    token_request(http, &wanted.token, &app, &params, &wanted.resource, None).await
}

/// 32 random bytes, as text.
pub(crate) fn random() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(BASE64URL.encode(bytes))
}

/// Where and how to sign in to a server.
struct SignIn {
    resource: String,
    issuer: String,
    scope: Option<String>,
    authorize: Url,
    token: Url,
    register: Option<Url>,
}

async fn discover(http: &Clients, server: &Url) -> Result<SignIn, String> {
    let (pointer, mut scope) = ask_without_signing_in(http, server).await?;

    let path = server.path().trim_end_matches('/');
    let mut places = Vec::new();
    places.extend(pointer);
    places.push(at(server, &format!("/.well-known/oauth-protected-resource{path}")));
    places.push(at(server, "/.well-known/oauth-protected-resource"));
    let about = first_json(http, server, &places).await;

    let mut resource = server.to_string();
    let mut issuer = server.origin().ascii_serialization();
    if let Some(about) = &about {
        if let Some(named) = about.get("resource").and_then(Value::as_str) {
            let covers = Url::parse(named).is_ok_and(|r| {
                let base = r.path().trim_end_matches('/');
                r.origin() == server.origin()
                    && (path == base || path.starts_with(&format!("{base}/")))
            });
            if !covers {
                return Err("The service's sign-in is for a different address.".to_string());
            }
            resource = named.to_string();
        }
        if let Some(first) = about.pointer("/authorization_servers/0").and_then(Value::as_str) {
            issuer = first.to_string();
        }
        if scope.is_none() {
            scope = about.get("scopes_supported").and_then(Value::as_array).map(|all| {
                all.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ")
            });
        }
    }

    let issuer_url = Url::parse(&issuer).map_err(|_| no_sign_in())?;
    let path = issuer_url.path().trim_end_matches('/');
    let places = [
        at(&issuer_url, &format!("/.well-known/oauth-authorization-server{path}")),
        at(&issuer_url, &format!("/.well-known/openid-configuration{path}")),
        at(&issuer_url, &format!("{path}/.well-known/openid-configuration")),
    ];
    let meta = first_json(http, server, &places).await.ok_or_else(no_sign_in)?;

    // Another service's answer must not stand in for this one's.
    let same = meta.get("issuer").and_then(Value::as_str).is_some_and(|named| {
        named.trim_end_matches('/') == issuer.trim_end_matches('/')
    });
    if !same {
        return Err("The sign-in service names itself differently from its address.".to_string());
    }
    let s256 = meta
        .get("code_challenge_methods_supported")
        .and_then(Value::as_array)
        .is_some_and(|all| all.iter().any(|m| m == "S256"));
    if !s256 {
        return Err("The sign-in service doesn't support a safe sign-in (PKCE).".to_string());
    }
    let endpoint = |key: &str| {
        let url = meta.get(key).and_then(Value::as_str).and_then(|u| Url::parse(u).ok())?;
        allowed(&url, server).then_some(url)
    };
    Ok(SignIn {
        resource,
        scope: scope.filter(|s| !s.is_empty()),
        authorize: endpoint("authorization_endpoint").ok_or_else(no_sign_in)?,
        token: endpoint("token_endpoint").ok_or_else(no_sign_in)?,
        register: endpoint("registration_endpoint"),
        issuer,
    })
}

fn no_sign_in() -> String {
    "Couldn't find how to sign in to this service. If it gives out access tokens, choose Use a token.".to_string()
}

fn at(url: &Url, path: &str) -> Url {
    let mut url = url.clone();
    url.set_path(path);
    url.set_query(None);
    url.set_fragment(None);
    url
}

/// Addresses the service sends us to: https, or plain http only between programs on
/// this computer.
fn allowed(url: &Url, server: &Url) -> bool {
    is_safe_address(url) && (url.scheme() == "https" || is_this_computer(server))
}

/// The server's refusal says where its sign-in is described, and maybe what to ask for.
async fn ask_without_signing_in(
    http: &Clients,
    server: &Url,
) -> Result<(Option<Url>, Option<String>), String> {
    let hello = json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {
            "protocolVersion": PROTOCOL_VERSION, "capabilities": {},
            "clientInfo": { "name": "aidp", "version": env!("CARGO_PKG_VERSION") },
        },
    });
    let request = http
        .for_url(server.as_str())
        .post(server.clone())
        .header("accept", "application/json, text/event-stream")
        .header("content-type", "application/json")
        .body(hello.to_string());
    let resp = send(request).await?;
    match resp.status().as_u16() {
        401 => {}
        200..=299 => return Err("It doesn't need you to sign in: just use Test.".to_string()),
        code => return Err(format!("The service answered with an error (HTTP {code}).")),
    }
    let header: Vec<&str> = resp
        .headers()
        .get_all("www-authenticate")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .collect();
    let header = header.join(", ");
    let pointer = header_param(&header, "resource_metadata")
        .and_then(|u| Url::parse(&u).ok())
        .filter(|u| allowed(u, server));
    Ok((pointer, header_param(&header, "scope")))
}

/// `name="value"` or `name=value` in a WWW-Authenticate header.
fn header_param(header: &str, name: &str) -> Option<String> {
    let start = header
        .match_indices(name)
        .find(|(i, _)| {
            let before = header[..*i].chars().next_back();
            before.is_none_or(|c| c == ' ' || c == ',')
                && header[i + name.len()..].starts_with('=')
        })
        .map(|(i, _)| i + name.len() + 1)?;
    let rest = &header[start..];
    let value = match rest.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next()?,
        None => rest.split([',', ' ']).next()?,
    };
    Some(value.to_string())
}

async fn first_json(http: &Clients, server: &Url, places: &[Url]) -> Option<Value> {
    for url in places.iter().filter(|u| allowed(u, server)) {
        let request = http.for_url(url.as_str()).get(url.clone()).header("accept", "application/json");
        if let Ok(resp) = send(request).await
            && resp.status().is_success()
            && let Ok(body) = body(resp).await
            && let Ok(value) = serde_json::from_slice::<Value>(&body)
            && value.is_object()
        {
            return Some(value);
        }
    }
    None
}

/// Introduces A.I.D.P to the service for this one sign-in.
async fn register(http: &Clients, wanted: &SignIn, back: &str) -> Result<App, String> {
    let Some(url) = &wanted.register else {
        return Err(NO_REGISTRATION.to_string());
    };
    let mut about = json!({
        "client_name": "A.I.D.P",
        "client_uri": "https://github.com/Arachno-Sapien/A.I.D.P",
        "redirect_uris": [back],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
    });
    if let Some(scope) = &wanted.scope {
        about["scope"] = json!(scope);
    }
    let request = http
        .for_url(url.as_str())
        .post(url.clone())
        .header("content-type", "application/json")
        .body(about.to_string());
    let resp = send(request).await?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("{NO_REGISTRATION} (HTTP {})", status.as_u16()));
    }
    let given: Value = serde_json::from_slice(&body(resp).await?).map_err(|e| e.to_string())?;
    let text = |key: &str| given.get(key).and_then(Value::as_str).map(str::to_string);
    let method = text("token_endpoint_auth_method");
    Ok(App {
        id: text("client_id").ok_or(NO_REGISTRATION)?,
        secret: text("client_secret").filter(|_| method.as_deref() != Some("none")),
        basic: method.as_deref() == Some("client_secret_basic"),
    })
}

async fn token_request(
    http: &Clients,
    endpoint: &Url,
    app: &App,
    params: &[(&str, &str)],
    resource: &str,
    old_refresh: Option<&str>,
) -> Result<Credential, String> {
    // The query of an address is encoded the way a form is.
    let mut form = at(endpoint, "/");
    form.query_pairs_mut().extend_pairs(params).append_pair("client_id", &app.id);
    let mut request = http
        .for_url(endpoint.as_str())
        .post(endpoint.clone())
        .header("accept", "application/json")
        .header("content-type", "application/x-www-form-urlencoded");
    if let Some(secret) = &app.secret {
        if app.basic {
            request = request.basic_auth(&app.id, Some(secret));
        } else {
            form.query_pairs_mut().append_pair("client_secret", secret);
        }
    }
    let resp = send(request.body(form.query().unwrap_or_default().to_string())).await?;
    let status = resp.status();
    let answer: Value = serde_json::from_slice(&body(resp).await?).unwrap_or(Value::Null);
    let text = |key: &str| answer.get(key).and_then(Value::as_str);
    let Some(access) = text("access_token").filter(|_| status.is_success()) else {
        let why = text("error_description").or(text("error")).unwrap_or("no reason given");
        let why = crate::tools::head(why, 200);
        return Err(format!("The service refused the sign-in (HTTP {}): {why}", status.as_u16()));
    };

    let mut credential = Credential::from_token(access)?;
    // Some services say how long as text.
    let lasts = answer.get("expires_in").and_then(|v| {
        v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))
    });
    credential.expires_at = lasts.map(|secs| now().saturating_add(secs));
    credential.refresh = text("refresh_token").or(old_refresh).map(|token| Refresh {
        token: token.to_string(),
        endpoint: endpoint.to_string(),
        app: app.clone(),
        resource: resource.to_string(),
    });
    Ok(credential)
}

async fn send(request: RequestBuilder) -> Result<Response, String> {
    // `without_url`: an address can hold a code or state.
    request.timeout(REQUEST_TIMEOUT).send().await.map_err(|e| {
        format!("Couldn't reach the service: {}", e.without_url())
    })
}

async fn body(resp: Response) -> Result<Vec<u8>, String> {
    let mut stream = resp.bytes_stream();
    let mut all = Vec::new();
    while let Some(chunk) = stream.next().await {
        all.extend_from_slice(&chunk.map_err(|e| e.without_url().to_string())?);
        if all.len() > MAX_ANSWER {
            return Err("The service's answer was too long.".to_string());
        }
    }
    Ok(all)
}

/// The browser's answer, on a port only this computer can reach.
async fn wait_for_code(
    listener: &TcpListener,
    state: &str,
    issuer: &str,
) -> Result<String, String> {
    loop {
        let (mut stream, _) = listener.accept().await.map_err(|e| e.to_string())?;
        // A connection that says nothing must not hold up the real one for long.
        let target = tokio::time::timeout(Duration::from_secs(3), request_target(&mut stream)).await;
        let answer = target.ok().flatten().and_then(|t| read_answer(&t, state, issuer));
        let (status, text) = match &answer {
            Some(Ok(_)) => ("200 OK", "You're signed in. You can close this tab and go back to A.I.D.P."),
            Some(Err(_)) => ("200 OK", "That didn't work. Go back to A.I.D.P to see why."),
            None => ("404 Not Found", "Nothing here."),
        };
        let page = format!("<!doctype html><meta charset=\"utf-8\"><title>A.I.D.P</title><body style=\"font:16px system-ui;margin:4em auto;max-width:30em\">{text}</body>");
        let reply = format!(
            "HTTP/1.1 {status}\r\ncontent-type: text/html; charset=utf-8\r\ncontent-length: {}\r\ncache-control: no-store\r\nreferrer-policy: no-referrer\r\nconnection: close\r\n\r\n{page}",
            page.len()
        );
        let _ = tokio::time::timeout(Duration::from_secs(3), async {
            let _ = stream.write_all(reply.as_bytes()).await;
            let _ = stream.shutdown().await;
        })
        .await;
        if let Some(answer) = answer {
            return answer;
        }
    }
}

/// The path and query of a GET request.
async fn request_target(stream: &mut TcpStream) -> Option<String> {
    let mut seen = Vec::new();
    let mut chunk = [0u8; 2048];
    while !seen.contains(&b'\n') && seen.len() < 16 * 1024 {
        let n = stream.read(&mut chunk).await.ok().filter(|n| *n > 0)?;
        seen.extend_from_slice(&chunk[..n]);
    }
    let line = String::from_utf8_lossy(&seen);
    let mut words = line.lines().next()?.split(' ');
    (words.next()? == "GET").then_some(())?;
    words.next().map(str::to_string)
}

/// The code in the browser's answer; `None` if this isn't the answer to our question.
fn read_answer(target: &str, state: &str, issuer: &str) -> Option<Result<String, String>> {
    let url = Url::parse("http://127.0.0.1").ok()?.join(target).ok()?;
    let param = |name: &str| url.query_pairs().find(|(k, _)| k == name).map(|(_, v)| v.into_owned());
    if url.path() != "/callback" || param("state").as_deref() != Some(state) {
        return None;
    }
    if param("iss").is_some_and(|iss| iss.trim_end_matches('/') != issuer.trim_end_matches('/')) {
        return Some(Err("The answer came from a different sign-in service.".to_string()));
    }
    if let Some(error) = param("error") {
        let why = param("error_description").unwrap_or(error);
        return Some(Err(format!("The service said no: {}", crate::tools::head(&why, 200))));
    }
    Some(param("code").ok_or_else(|| "The service sent no code.".to_string()))
}

/// Shows a web page in the user's browser. Never through a shell: the address comes
/// from the service.
pub fn open_in_browser(url: &Url) -> Result<(), String> {
    if !is_safe_address(url) {
        return Err("The service's sign-in page isn't a safe web address.".to_string());
    }
    if show(url.as_str()) {
        Ok(())
    } else {
        Err("Couldn't open your browser.".to_string())
    }
}

#[cfg(windows)]
fn show(url: &str) -> bool {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (verb, url) = (wide("open"), wide(url));
    // SAFETY: both strings end with a zero and outlive the call; null is allowed for
    // the window, parameters and folder.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            url.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // Documented: more than 32 means it worked.
    result as usize > 32
}

#[cfg(not(windows))]
fn show(url: &str) -> bool {
    let program = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let spawned = std::process::Command::new(program)
        .arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    spawned.is_ok_and(opened)
}

/// Whether the opener worked. On some Linux desktops `xdg-open` runs until the browser
/// closes, so one still running after 2 seconds counts as opened.
#[cfg(not(windows))]
fn opened(mut child: std::process::Child) -> bool {
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if start.elapsed() < Duration::from_secs(2) => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Ok(None) => break,
            Err(_) => return false,
        }
    }
    // Reaped when it ends.
    std::thread::spawn(move || child.wait());
    true
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn an_opener_that_stays_running_is_not_waited_for() {
        let run = |script: &str| {
            std::process::Command::new("sh").args(["-c", script]).spawn().unwrap()
        };
        let start = std::time::Instant::now();
        assert!(opened(run("sleep 30")));
        assert!(start.elapsed() < Duration::from_secs(10));
        assert!(opened(run("exit 0")));
        assert!(!opened(run("exit 3")));
    }

    #[test]
    fn header_params() {
        let h = r#"Bearer error="invalid_request", resource_metadata="https://a.example/x", scope="read write""#;
        assert_eq!(header_param(h, "resource_metadata").unwrap(), "https://a.example/x");
        assert_eq!(header_param(h, "scope").unwrap(), "read write");
        assert_eq!(header_param("Bearer scope=read, x=1", "scope").unwrap(), "read");
        assert_eq!(header_param(h, "realm"), None);
        // Not the end of another name.
        assert_eq!(header_param(r#"Bearer my_scope="x""#, "scope"), None);
    }

    #[test]
    fn only_the_answer_to_our_question_counts() {
        let ok = |t: &str| read_answer(t, "st", "https://id.example");
        assert_eq!(ok("/callback?code=abc&state=st"), Some(Ok("abc".to_string())));
        assert_eq!(
            ok("/callback?code=a%2Bb&state=st&iss=https%3A%2F%2Fid.example%2F"),
            Some(Ok("a+b".to_string()))
        );
        assert_eq!(ok("/callback?code=abc&state=other"), None);
        assert_eq!(ok("/callback?code=abc"), None);
        assert_eq!(ok("/favicon.ico"), None);
        assert!(ok("/callback?state=st&error=access_denied").unwrap().is_err());
        assert!(ok("/callback?state=st").unwrap().is_err());
        assert!(ok("/callback?code=abc&state=st&iss=https%3A%2F%2Fevil.example").unwrap().is_err());
    }

    #[test]
    fn tokens_are_checked() {
        assert!(Credential::from_token("  tok_abc123\n").is_ok());
        for bad in ["", "   ", "two words", "caf\u{e9}", "line\nbreak"] {
            assert!(Credential::from_token(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn plain_http_stays_on_this_computer() {
        let url = |u: &str| Url::parse(u).unwrap();
        let far = url("https://mcp.example/mcp");
        let near = url("http://127.0.0.1:9/mcp");
        assert!(allowed(&url("https://id.example/x"), &far));
        assert!(!allowed(&url("http://id.example/x"), &far));
        assert!(!allowed(&url("http://127.0.0.1:1/x"), &far));
        assert!(allowed(&url("http://127.0.0.1:1/x"), &near));
        assert!(!allowed(&url("file:///etc/passwd"), &near));
    }

    #[test]
    fn random_is_long_and_different() {
        let (a, b) = (random().unwrap(), random().unwrap());
        assert_eq!(a.len(), 43);
        assert_ne!(a, b);
    }
}
