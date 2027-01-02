//! The relay that gives a coding agent a cloud model without its key (decision 0045).

pub(crate) mod chat;
pub(crate) mod messages;
pub(crate) mod responses;
pub(crate) mod usage;

use crate::gateway::http::Clients;
use crate::gateway::sse::SseLines;
use crate::gateway::ConnectionKind;
use chat::{ChatReader, Counts, Memory, Translator};
use futures_util::{Stream, StreamExt};
use http_body_util::combinators::UnsyncBoxBody;
use http_body_util::{BodyExt, Full, LengthLimitError, Limited, StreamBody};
use hyper::body::{Bytes, Frame, Incoming};
use hyper::header::{HeaderMap, HeaderName, HeaderValue, AUTHORIZATION, CONTENT_TYPE, HOST};
use hyper::{Method, Request, Response};
use secrecy::{ExposeSecret, SecretString};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use usage::Tap;

/// New tokens a tab may use before the user clicks Continue: input not read from
/// the provider's cache, plus output.
pub const PAUSE_AFTER: u64 = 1_000_000;
const PAUSED: &str = "A.I.D.P paused this after 1,000,000 new tokens. Click Continue above the terminal, then try again.";
const MAX_BODY: usize = 64 * 1024 * 1024;
/// How long a provider may say nothing before a translated reply says it is alive.
const QUIET: Duration = Duration::from_secs(15);
const CUT_OFF: &str = "the connection closed before the reply finished";
const UNREACHABLE: &str = "A.I.D.P couldn't reach the provider. Check your connection and try again.";

/// Where a session's requests go.
#[derive(Clone, Debug)]
pub struct Upstream {
    pub kind: ConnectionKind,
    pub base_url: String,
    /// Empty for a server added without one.
    pub key: SecretString,
    pub host: Host,
}

/// Which formats a provider takes is known by its host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Host {
    Anthropic,
    OpenAi,
    OpenRouter,
    DeepSeek,
    Gemini,
    Other,
}

impl Host {
    /// Whether it has a Messages endpoint of its own, so Claude Code needs no translation.
    pub fn takes_messages(self) -> bool {
        matches!(self, Host::Anthropic | Host::OpenRouter | Host::DeepSeek)
    }

    /// By the parsed host, like `url::reasoning_echo`.
    pub fn of(base_url: &str) -> Self {
        let parsed = reqwest::Url::parse(base_url).ok();
        let Some(host) = parsed.as_ref().and_then(|u| u.host_str()) else {
            return Host::Other;
        };
        let is = |domain: &str| host == domain || host.ends_with(&format!(".{domain}"));
        if is("api.anthropic.com") {
            Host::Anthropic
        } else if is("api.openai.com") {
            Host::OpenAi
        } else if is("openrouter.ai") {
            Host::OpenRouter
        } else if is("api.deepseek.com") {
            Host::DeepSeek
        } else if is("generativelanguage.googleapis.com") {
            Host::Gemini
        } else {
            Host::Other
        }
    }
}

impl Upstream {
    /// Whose formats it takes: an Anthropic connection speaks Anthropic's wherever it is.
    pub fn speaks(&self) -> Host {
        if self.kind == ConnectionKind::Anthropic {
            Host::Anthropic
        } else {
            self.host
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Format {
    Messages,
    Responses,
    Chat,
}

impl Format {
    fn error_body(self, status: u16, body: &str) -> Value {
        match self {
            Format::Messages => messages::error(status, body),
            _ => responses::error(status, body),
        }
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum Route {
    Pass(String),
    Translate,
    Refuse,
}

/// Pass-through where the provider speaks the caller's format, translation to
/// Chat Completions where it doesn't (decision 0045).
pub(crate) fn route(format: Format, host: Host, base_url: &str) -> Route {
    let base = base_url.trim_end_matches('/');
    let pass = |end: &str| Route::Pass(format!("{base}/{end}"));
    match (format, host) {
        (Format::Chat, _) => pass("chat/completions"),
        (Format::Messages, Host::Anthropic | Host::OpenRouter) => pass("messages"),
        (Format::Messages, Host::DeepSeek) => {
            Route::Pass("https://api.deepseek.com/anthropic/v1/messages".to_string())
        }
        (Format::Responses, Host::OpenAi | Host::OpenRouter) => pass("responses"),
        // No Responses endpoint, and its Chat Completions layer has no prompt caching.
        (Format::Responses, Host::Anthropic) => Route::Refuse,
        _ => Route::Translate,
    }
}

/// A tab's tokens so far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Use {
    /// All input, the cached part included.
    pub tokens_in: u64,
    pub tokens_cached: u64,
    pub tokens_out: u64,
    pub paused: bool,
}

struct Meter {
    used: Use,
    pause_at: u64,
}

impl Meter {
    fn new_tokens(&self) -> u64 {
        (self.used.tokens_in + self.used.tokens_out).saturating_sub(self.used.tokens_cached)
    }
}

struct Session {
    id: u32,
    upstream: Upstream,
    model: String,
    cache_key: String,
    client: reqwest::Client,
    cancel: CancellationToken,
    memory: Mutex<Memory>,
    meter: Mutex<Meter>,
    on_use: Box<dyn Fn(Use) + Send + Sync>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Session {
    /// Changes the meter and reports it, under its lock so reports arrive in order.
    fn meter(&self, change: impl FnOnce(&mut Meter)) {
        let mut meter = lock(&self.meter);
        change(&mut meter);
        meter.used.paused = meter.new_tokens() >= meter.pause_at;
        (self.on_use)(meter.used);
    }
}

#[derive(Default)]
struct State {
    /// By the SHA-256 of the session key.
    sessions: HashMap<[u8; 32], Arc<Session>>,
    /// The listener's port, and what stops it and its connections.
    server: Option<(u16, CancellationToken)>,
}

/// The relay. It listens only while some session is open.
#[derive(Clone, Default)]
pub struct Relay(Arc<Mutex<State>>);

/// One tab's session; dropping it ends it and cancels what it has in flight.
pub struct Lease {
    relay: Relay,
    hash: [u8; 32],
    root: String,
    key: String,
}

impl Lease {
    /// `http://127.0.0.1:PORT`, with no path.
    pub fn root(&self) -> &str {
        &self.root
    }

    /// The session key the agent sends. It is not the provider's.
    pub fn key(&self) -> &str {
        &self.key
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        let mut state = lock(&self.relay.0);
        if let Some(session) = state.sessions.remove(&self.hash) {
            session.cancel.cancel();
        }
        if state.sessions.is_empty()
            && let Some((_, stop)) = state.server.take()
        {
            stop.cancel();
        }
    }
}

impl Relay {
    /// A session for one tab: one connection and one model.
    pub async fn open(
        &self,
        id: u32,
        upstream: Upstream,
        model: String,
        on_use: impl Fn(Use) + Send + Sync + 'static,
    ) -> Result<Lease, String> {
        let key = crate::mcp::oauth::random()?;
        let hash: [u8; 32] = Sha256::digest(key.as_bytes()).into();
        let http = crate::gateway::http::client().map_err(|e| e.to_string())?;
        let client = Clients::new(http).for_url(&upstream.base_url);
        let session = Session {
            id,
            upstream,
            model,
            cache_key: chat::random_id("aidp-"),
            client,
            cancel: CancellationToken::new(),
            memory: Mutex::default(),
            meter: Mutex::new(Meter { used: Use::default(), pause_at: PAUSE_AFTER }),
            on_use: Box::new(on_use),
        };
        let mut state = lock(&self.0);
        let port = match &state.server {
            Some((port, _)) => *port,
            None => {
                let (port, stop) = self.listen().map_err(|e| format!("The relay couldn't start: {e}"))?;
                state.server = Some((port, stop));
                port
            }
        };
        state.sessions.insert(hash, Arc::new(session));
        Ok(Lease { relay: self.clone(), hash, root: format!("http://127.0.0.1:{port}"), key })
    }

    /// Continue: another `PAUSE_AFTER` new tokens.
    pub fn resume(&self, id: u32) {
        let sessions: Vec<Arc<Session>> =
            lock(&self.0).sessions.values().filter(|s| s.id == id).cloned().collect();
        for session in sessions {
            session.meter(|m| m.pause_at = m.new_tokens() + PAUSE_AFTER);
        }
    }

    fn listen(&self) -> std::io::Result<(u16, CancellationToken)> {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let listener = tokio::net::TcpListener::from_std(listener)?;
        let stop = CancellationToken::new();
        tokio::spawn(accept(listener, port, self.clone(), stop.clone()));
        Ok((port, stop))
    }

    fn session(&self, headers: &HeaderMap) -> Option<Arc<Session>> {
        let header = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
        let bearer = header("authorization").and_then(|v| v.strip_prefix("Bearer "));
        let state = lock(&self.0);
        [bearer, header("x-api-key")].into_iter().flatten().find_map(|key| {
            let hash: [u8; 32] = Sha256::digest(key.as_bytes()).into();
            state.sessions.get(&hash).cloned()
        })
    }
}

async fn accept(listener: tokio::net::TcpListener, port: u16, relay: Relay, stop: CancellationToken) {
    loop {
        let Some(accepted) = stop.run_until_cancelled(listener.accept()).await else {
            return;
        };
        let Ok((stream, _)) = accepted else {
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        let (relay, stop) = (relay.clone(), stop.clone());
        tokio::spawn(async move {
            let service = hyper::service::service_fn(move |request| {
                let relay = relay.clone();
                async move { Ok::<_, Infallible>(handle(relay, port, request).await) }
            });
            let connection = hyper::server::conn::http1::Builder::new()
                .serve_connection(hyper_util::rt::TokioIo::new(stream), service);
            // An agent that hangs up mid-reply is not worth reporting.
            let _ = stop.run_until_cancelled(connection).await;
        });
    }
}

type Body = UnsyncBoxBody<Bytes, std::io::Error>;

fn respond(status: u16, headers: HeaderMap, body: Body) -> Response<Body> {
    let mut response = Response::new(body);
    *response.status_mut() = hyper::StatusCode::from_u16(status).unwrap_or_default();
    *response.headers_mut() = headers;
    response
}

fn full(bytes: impl Into<Bytes>) -> Body {
    Full::new(bytes.into()).map_err(|never| match never {}).boxed_unsync()
}

fn content_type(value: &'static str) -> HeaderMap {
    HeaderMap::from_iter([(CONTENT_TYPE, HeaderValue::from_static(value))])
}

fn reply_json(status: u16, mut headers: HeaderMap, body: &Value) -> Response<Body> {
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    respond(status, headers, full(body.to_string()))
}

/// The relay's own refusal, in the caller's shape.
fn refuse(format: Format, status: u16, message: &str) -> Response<Body> {
    reply_json(status, HeaderMap::new(), &format.error_body(status, message))
}

async fn handle(relay: Relay, port: u16, request: Request<Incoming>) -> Response<Body> {
    let path = request.uri().path().to_string();
    let format = match path.as_str() {
        "/v1/responses" => Format::Responses,
        p if p.starts_with("/v1/messages") => Format::Messages,
        _ => Format::Chat,
    };
    // A web page that reached this port by DNS tricks sends its own name.
    let host = request.headers().get(HOST).and_then(|v| v.to_str().ok()).unwrap_or("");
    if host != format!("127.0.0.1:{port}") && host != format!("localhost:{port}") {
        return refuse(format, 403, "This address only answers to this computer.");
    }
    // Claude Code looks whether anything is there before it sends a key.
    if request.method() == Method::HEAD {
        return respond(200, HeaderMap::new(), full(""));
    }
    let Some(session) = relay.session(request.headers()) else {
        return refuse(format, 401, "Wrong or missing key.");
    };
    let count = path == "/v1/messages/count_tokens";
    match (request.method(), path.as_str()) {
        (&Method::GET, "/v1/models") => {
            let model = &session.model;
            let list = json!({ "object": "list", "has_more": false, "data":
                [{ "id": model, "object": "model", "type": "model", "display_name": model }] });
            return reply_json(200, HeaderMap::new(), &list);
        }
        (&Method::POST, "/v1/messages" | "/v1/responses" | "/v1/chat/completions") => {}
        (&Method::POST, "/v1/messages/count_tokens") => {}
        _ => return refuse(format, 404, "Not found."),
    }
    let cancel = session.cancel.clone();
    cancel
        .run_until_cancelled(serve(session, format, count, request))
        .await
        .unwrap_or_else(|| refuse(format, 401, "This tab was closed."))
}

async fn serve(session: Arc<Session>, format: Format, count: bool, request: Request<Incoming>) -> Response<Body> {
    let (head, body) = request.into_parts();
    let bytes = match Limited::new(body, MAX_BODY).collect().await {
        Ok(body) => body.to_bytes(),
        Err(e) if e.is::<LengthLimitError>() => return refuse(format, 413, "The request is too large."),
        Err(_) => return refuse(format, 400, "The request couldn't be read."),
    };
    let Ok(body) = serde_json::from_slice::<Value>(&bytes) else {
        return refuse(format, 400, "The request couldn't be read.");
    };
    if body["model"].as_str() != Some(&session.model) {
        return refuse(format, 404, &format!("This tab only runs {}.", session.model));
    }
    let upstream = &session.upstream;
    if count {
        // Counting is free, and only Anthropic does it: agents estimate on a 404.
        if upstream.speaks() != Host::Anthropic {
            return refuse(format, 404, "Not found.");
        }
        let url = format!("{}/messages/count_tokens", upstream.base_url.trim_end_matches('/'));
        return match send(&session, format, &url, Some(&head.headers), bytes, None).await {
            Ok(Sent::Accepted(answer)) => pass_on(session.clone(), answer, None),
            Ok(Sent::Refused(status, headers, text)) => respond(status, headers, full(text)),
            Err((status, why)) => refuse(format, status, why),
        };
    }
    if lock(&session.meter).used.paused {
        return refuse(format, 400, PAUSED);
    }
    match route(format, upstream.speaks(), &upstream.base_url) {
        Route::Refuse => refuse(
            format,
            400,
            "Anthropic has no Responses endpoint, so this agent can't use its models. Use Claude Code.",
        ),
        Route::Pass(url) => pass(session, format, &url, head.headers, body, bytes).await,
        Route::Translate => translate(session, format, body).await,
    }
}

enum Sent {
    Accepted(reqwest::Response),
    /// Status, the headers to pass on, and the provider's words.
    Refused(u16, HeaderMap, Bytes),
}

/// Posts to the provider with its real key. `from` is the caller's headers when the
/// body passes through. A server that refuses `stream_options` gets `without`.
async fn send(
    session: &Session,
    format: Format,
    url: &str,
    from: Option<&HeaderMap>,
    mut body: Bytes,
    mut without: Option<Bytes>,
) -> Result<Sent, (u16, &'static str)> {
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    for name in ["anthropic-version", "anthropic-beta", "accept"] {
        if let Some(value) = from.and_then(|h| h.get(name)) {
            headers.insert(HeaderName::from_static(name), value.clone());
        }
    }
    let key = session.upstream.key.expose_secret();
    if !key.is_empty() {
        let (name, value) = if format == Format::Messages && session.upstream.speaks() == Host::Anthropic {
            (HeaderName::from_static("x-api-key"), HeaderValue::from_str(key))
        } else {
            (AUTHORIZATION, HeaderValue::from_str(&format!("Bearer {key}")))
        };
        let Ok(mut value) = value else {
            return Err((401, "The provider's key can't be sent. Add the connection again."));
        };
        value.set_sensitive(true);
        headers.insert(name, value);
    }
    loop {
        let sent = session.client.post(url).headers(headers.clone()).body(body.clone()).send().await;
        let Ok(answer) = sent else {
            return Err((502, UNREACHABLE));
        };
        if answer.status().is_success() {
            return Ok(Sent::Accepted(answer));
        }
        let status = answer.status().as_u16();
        let kept = passed_headers(answer.headers());
        let mut text = answer.text().await.unwrap_or_default();
        if matches!(status, 400 | 422)
            && text.contains("stream_options")
            && let Some(plain) = without.take()
        {
            body = plain;
            continue;
        }
        // The key must not come back, even from a server that repeats what it was sent.
        if !key.is_empty() {
            text = text.replace(key, "[REDACTED]");
        }
        return Ok(Sent::Refused(status, kept, text.into()));
    }
}

fn passed_headers(from: &HeaderMap) -> HeaderMap {
    from.iter()
        .filter(|(name, _)| {
            let name = name.as_str();
            ["content-type", "retry-after", "x-should-retry", "request-id"].contains(&name)
                || name.starts_with("anthropic-ratelimit-")
        })
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

/// Counts a request when it is dropped, however it ended.
struct Count {
    /// `None` once the provider turned the request down: nothing was used.
    session: Option<Arc<Session>>,
    /// The guess for input the provider never reported: request bytes / 4.
    estimate: u64,
    tap: Option<Tap>,
    reported: Counts,
}

impl Count {
    fn new(session: &Arc<Session>, request_bytes: usize, tap: Option<Tap>) -> Self {
        Self {
            session: Some(session.clone()),
            estimate: request_bytes as u64 / 4,
            tap,
            reported: Counts::default(),
        }
    }
}

impl Drop for Count {
    fn drop(&mut self) {
        let Some(session) = self.session.take() else {
            return;
        };
        let mut used = self.tap.as_mut().map_or(self.reported, Tap::counts);
        if used.input == 0 {
            used.input = self.estimate;
        }
        session.meter(|m| {
            m.used.tokens_in += used.input;
            m.used.tokens_cached += used.cached;
            m.used.tokens_out += used.output;
        });
    }
}

type Chunks = mpsc::Sender<std::io::Result<Bytes>>;

/// A body fed by a task. Cancelling the session breaks it off, so that what was
/// sent can't pass for the whole reply.
fn streamed(chunks: mpsc::Receiver<std::io::Result<Bytes>>, cancel: CancellationToken) -> Body {
    let stream = futures_util::stream::unfold(Some((chunks, cancel)), |state| async move {
        let (mut chunks, cancel) = state?;
        let next = cancel.run_until_cancelled(chunks.recv()).await;
        // The producer stops on the same signal, so its end can arrive first.
        match next {
            Some(next) if !cancel.is_cancelled() => next.map(|chunk| (chunk, Some((chunks, cancel)))),
            _ => Some((Err(std::io::Error::other("the tab was closed")), None)),
        }
    });
    StreamBody::new(stream.map(|chunk| chunk.map(Frame::data))).boxed_unsync()
}

/// Runs `work` as the producer of a body, until it is done, the agent hangs up, or
/// the tab is closed.
fn produce<F>(cancel: CancellationToken, work: impl FnOnce(Chunks) -> F) -> Body
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    let (chunks, receiver) = mpsc::channel(16);
    let gone = chunks.clone();
    let work = work(chunks);
    let stop = cancel.clone();
    tokio::spawn(async move {
        tokio::select! {
            _ = stop.cancelled() => {}
            _ = gone.closed() => {}
            _ = work => {}
        }
    });
    streamed(receiver, cancel)
}

/// Sends the provider's reply on as it arrives.
fn pass_on(session: Arc<Session>, answer: reqwest::Response, count: Option<(Format, Count)>) -> Response<Body> {
    let status = answer.status().as_u16();
    let headers = passed_headers(answer.headers());
    let is_stream = headers
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/event-stream"));
    let count = count.map(|(format, mut count)| {
        count.tap = Some(Tap::new(format, is_stream));
        count
    });
    let body = produce(session.cancel.clone(), |chunks| copy(answer, chunks, count));
    respond(status, headers, body)
}

async fn copy(answer: reqwest::Response, chunks: Chunks, mut count: Option<Count>) {
    let mut stream = answer.bytes_stream();
    while let Some(next) = stream.next().await {
        let Ok(bytes) = next else {
            drop(count);
            let _ = chunks.send(Err(std::io::Error::other(CUT_OFF))).await;
            return;
        };
        if let Some(tap) = count.as_mut().and_then(|c| c.tap.as_mut()) {
            tap.feed(&bytes);
        }
        if chunks.send(Ok(bytes)).await.is_err() {
            return;
        }
    }
    // Counted before the body ends, so the usage is there when the reply is.
    drop(count);
}

async fn pass(
    session: Arc<Session>,
    format: Format,
    url: &str,
    headers: HeaderMap,
    mut body: Value,
    bytes: Bytes,
) -> Response<Body> {
    // The estimate is of what the agent sent, not of what is added here.
    let asked = bytes.len();
    // These hold ids of the agent's account or installation (decision 0045).
    let private = match format {
        Format::Messages => Some("metadata"),
        Format::Responses => Some("client_metadata"),
        Format::Chat => None,
    };
    let mut changed = false;
    if let Some(field) = private
        && !matches!(session.upstream.host, Host::Anthropic | Host::OpenAi)
        && let Some(map) = body.as_object_mut()
    {
        changed = map.shift_remove(field).is_some();
    }
    let mut without = None;
    // Without this a Chat Completions stream never reports its usage.
    if format == Format::Chat
        && body["stream"] == true
        && (body["stream_options"].is_null() || body["stream_options"].is_object())
        && body["stream_options"]["include_usage"].is_null()
    {
        without = Some(bytes.clone());
        body["stream_options"]["include_usage"] = json!(true);
        changed = true;
    }
    let bytes = if changed { Bytes::from(body.to_string()) } else { bytes };
    let mut count = Count::new(&session, asked, None);
    match send(&session, format, url, Some(&headers), bytes, without).await {
        Ok(Sent::Accepted(answer)) => pass_on(session, answer, Some((format, count))),
        Ok(Sent::Refused(status, headers, text)) => {
            count.session = None;
            respond(status, headers, full(text))
        }
        Err((status, why)) => {
            count.session = None;
            refuse(format, status, why)
        }
    }
}

async fn translate(session: Arc<Session>, format: Format, body: Value) -> Response<Body> {
    let host = session.upstream.speaks();
    let (mut request, mut reply): (Value, Box<dyn Translator>) = {
        let memory = lock(&session.memory);
        if format == Format::Messages {
            let (request, names) = messages::request(&body, host, &memory, &session.cache_key);
            (request, Box::new(messages::Reply::new(&session.model, names)))
        } else {
            let (request, tools) = responses::request(&body, host, &memory);
            (request, Box::new(responses::Reply::new(&session.model, tools)))
        }
    };
    let bytes = Bytes::from(request.to_string());
    if let Some(map) = request.as_object_mut() {
        map.shift_remove("stream_options");
    }
    let without = Some(Bytes::from(request.to_string()));
    let url = format!("{}/chat/completions", session.upstream.base_url.trim_end_matches('/'));
    let mut count = Count::new(&session, bytes.len(), None);
    let answer = match send(&session, format, &url, None, bytes, without).await {
        Ok(Sent::Accepted(answer)) => answer,
        Ok(Sent::Refused(status, mut headers, text)) => {
            count.session = None;
            headers.remove(CONTENT_TYPE);
            let text = String::from_utf8_lossy(&text);
            return reply_json(status, headers, &format.error_body(status, &text));
        }
        Err((status, why)) => {
            count.session = None;
            return refuse(format, status, why);
        }
    };
    if body["stream"] != true {
        let stream = answer.bytes_stream();
        return match run(stream, reply.as_mut(), None, QUIET, count, &session).await {
            Ok(()) => reply_json(200, HeaderMap::new(), &reply.result()),
            Err(message) => refuse(format, 502, &message),
        };
    }
    let mut headers = content_type("text/event-stream");
    headers.insert("cache-control", HeaderValue::from_static("no-cache"));
    let body = produce(session.cancel.clone(), |chunks| async move {
        let stream = answer.bytes_stream();
        let _ = run(stream, reply.as_mut(), Some(&chunks), QUIET, count, &session).await;
    });
    respond(200, headers, body)
}

async fn emit(out: Option<&Chunks>, events: Vec<Value>) {
    let Some(out) = out else {
        return;
    };
    let frames: String = events
        .iter()
        .map(|e| format!("event: {}\ndata: {e}\n\n", e["type"].as_str().unwrap_or_default()))
        .collect();
    if !frames.is_empty() {
        let _ = out.send(Ok(frames.into())).await;
    }
}

/// Reads a Chat Completions stream into `reply`, sending its events to `out`.
async fn run<E>(
    mut stream: impl Stream<Item = Result<Bytes, E>> + Unpin,
    reply: &mut dyn Translator,
    out: Option<&Chunks>,
    quiet: Duration,
    mut count: Count,
    session: &Session,
) -> Result<(), String> {
    let mut reader = ChatReader::default();
    let mut lines = SseLines::default();
    let mut failed = None;
    emit(out, reply.start()).await;
    'reading: loop {
        let Ok(next) = tokio::time::timeout(quiet, stream.next()).await else {
            if let Some(out) = out {
                let _ = out.send(Ok(Bytes::from_static(reply.keep_alive().as_bytes()))).await;
            }
            continue;
        };
        let (found, last) = match next {
            Some(Ok(bytes)) => (lines.push(&bytes), false),
            _ => (std::mem::take(&mut lines).finish().into_iter().collect(), true),
        };
        for line in found {
            match reader.line(&line) {
                Ok(pieces) => {
                    for piece in pieces {
                        emit(out, reply.piece(piece)).await;
                    }
                }
                Err(message) => {
                    failed = Some(message);
                    break 'reading;
                }
            }
            count.reported = reader.usage().unwrap_or_default();
            if reader.done() {
                break 'reading;
            }
        }
        if last {
            break;
        }
    }
    let ended = if failed.is_none() { reader.end() } else { None };
    match ended {
        Some(end) => {
            // Kept before the reply ends: the next request may follow at once.
            lock(&session.memory).keep(&end, session.upstream.speaks());
            let events = reply.end(end);
            drop(count);
            emit(out, events).await;
            Ok(())
        }
        None => {
            let mut message = failed.unwrap_or_else(|| CUT_OFF.to_string());
            let key = session.upstream.key.expose_secret();
            if !key.is_empty() {
                message = message.replace(key, "[REDACTED]");
            }
            drop(count);
            emit(out, reply.fail(&message)).await;
            Err(message)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_are_matched_exactly() {
        assert_eq!(Host::of("https://api.anthropic.com/v1"), Host::Anthropic);
        assert_eq!(Host::of("https://api.openai.com/v1"), Host::OpenAi);
        assert_eq!(Host::of("https://openrouter.ai/api/v1"), Host::OpenRouter);
        assert_eq!(Host::of("https://api.deepseek.com/v1"), Host::DeepSeek);
        assert_eq!(Host::of("https://generativelanguage.googleapis.com/v1beta/openai"), Host::Gemini);
        assert_eq!(Host::of("https://api.openai.com.evil.example/v1"), Host::Other);
        assert_eq!(Host::of("http://127.0.0.1:1234/v1"), Host::Other);
    }

    fn session(on_use: impl Fn(Use) + Send + Sync + 'static) -> Session {
        Session {
            id: 1,
            upstream: Upstream {
                kind: ConnectionKind::OpenaiCompat,
                base_url: String::new(),
                key: SecretString::from(String::new()),
                host: Host::Other,
            },
            model: "m".into(),
            cache_key: "c".into(),
            client: reqwest::Client::new(),
            cancel: CancellationToken::new(),
            memory: Mutex::default(),
            meter: Mutex::new(Meter { used: Use::default(), pause_at: PAUSE_AFTER }),
            on_use: Box::new(on_use),
        }
    }

    #[tokio::test]
    async fn a_quiet_provider_gets_pings_before_and_between_its_bytes() {
        let chunks = [
            "data: {\"choices\":[{\"delta\":{\"content\":\"a\"}}]}\n\n",
            "data: [DONE]\n\n",
        ];
        let slow = Box::pin(futures_util::stream::iter(chunks).then(|c| async move {
            tokio::time::sleep(Duration::from_millis(80)).await;
            Ok::<_, ()>(Bytes::from(c))
        }));
        let session = session(|_| {});
        let (tx, mut rx) = mpsc::channel(64);
        let mut reply = messages::Reply::new("m", messages::Names::new());
        let count = Count { session: None, estimate: 0, tap: None, reported: Counts::default() };
        run(slow, &mut reply, Some(&tx), Duration::from_millis(20), count, &session).await.unwrap();
        drop(tx);
        let mut all = String::new();
        while let Some(chunk) = rx.recv().await {
            all.push_str(&String::from_utf8_lossy(&chunk.unwrap()));
        }
        let at = |what: &str| all.find(what).unwrap();
        assert!(at("event: ping") < at("text_delta"), "{all}");
        assert!(all.rfind("event: ping").unwrap() > at("text_delta"), "{all}");
        assert!(at("text_delta") < at("message_stop"));
    }

    #[test]
    fn routes() {
        use Format::{Chat, Messages, Responses};
        let base = "https://x.example/v1";
        let pass = |end: &str| Route::Pass(format!("{base}/{end}"));
        for host in [Host::Anthropic, Host::OpenRouter] {
            assert_eq!(route(Messages, host, base), pass("messages"));
        }
        assert_eq!(
            route(Messages, Host::DeepSeek, base),
            Route::Pass("https://api.deepseek.com/anthropic/v1/messages".into())
        );
        for host in [Host::OpenAi, Host::Gemini, Host::Other] {
            assert_eq!(route(Messages, host, base), Route::Translate);
        }
        assert_eq!(route(Responses, Host::Anthropic, base), Route::Refuse);
        for host in [Host::OpenAi, Host::OpenRouter] {
            assert_eq!(route(Responses, host, base), pass("responses"));
        }
        for host in [Host::DeepSeek, Host::Gemini, Host::Other] {
            assert_eq!(route(Responses, host, base), Route::Translate);
        }
        for host in [Host::Anthropic, Host::OpenAi, Host::OpenRouter, Host::DeepSeek, Host::Gemini, Host::Other] {
            assert_eq!(route(Chat, host, &format!("{base}/")), pass("chat/completions"));
        }
    }
}
