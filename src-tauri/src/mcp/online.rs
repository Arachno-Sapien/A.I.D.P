//! An online MCP server (decision 0039). The client speaks to it as it does to a
//! program, in lines of JSON; a task here posts each line to the server's address and
//! hands back what it answers (the "Streamable HTTP" transport). So Stop, time limits
//! and size limits are the client's own.

use super::oauth::{self, Credential};
use super::{McpError, CALL_TIMEOUT, MAX_LINE_BYTES};
use crate::gateway::http::Clients;
use crate::gateway::sse::SseLines;
use crate::secrets::SecretStore;
use futures_util::StreamExt;
use reqwest::{Response, Url};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, ReadHalf, WriteHalf};
use tokio::sync::Mutex as AsyncMutex;
use tokio::task::{JoinHandle, JoinSet};

/// The error code, between this task and the hub, for "sign in first".
const SIGN_IN_CODE: i32 = -32_401;

/// The client only knows JSON errors, so "sign in first" comes back as one.
pub fn unmask(err: McpError) -> McpError {
    match err {
        McpError::Rpc { code: SIGN_IN_CODE, .. } => McpError::SignIn,
        err => err,
    }
}

/// An online server and the user's sign-in to it.
pub struct Account {
    id: u32,
    url: Url,
    http: Clients,
    secrets: Arc<dyn SecretStore>,
    credential: AsyncMutex<Option<Credential>>,
    session: Mutex<Session>,
}

/// What the server said when the conversation started.
#[derive(Default, Clone)]
struct Session {
    id: Option<String>,
    version: Option<String>,
}

enum Failure {
    SignIn,
    Other(String),
}

impl Account {
    pub fn new(id: u32, url: Url, http: Clients, secrets: Arc<dyn SecretStore>) -> Self {
        let credential = oauth::load(secrets.as_ref(), id);
        Self {
            id,
            url,
            http,
            secrets,
            credential: AsyncMutex::new(credential),
            session: Mutex::new(Session::default()),
        }
    }

    fn session(&self) -> std::sync::MutexGuard<'_, Session> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The token to send, renewed first when it is ending or the server refused it.
    async fn token(&self, refused: Option<&str>) -> Result<Option<String>, Failure> {
        // Held while renewing, so requests at the same time renew it once.
        let mut held = self.credential.lock().await;
        let Some(current) = held.as_ref() else {
            return Ok(None);
        };
        let was_refused = refused == Some(current.access_token.as_str());
        if was_refused || current.needs_renewal() {
            match current.renewed(&self.http).await {
                Ok(new) => {
                    // Not over a sign-out or a newer sign-in made meanwhile.
                    let kept = oauth::load(self.secrets.as_ref(), self.id)
                        .is_some_and(|k| k.access_token == current.access_token);
                    // If it can't be saved, it still works until the app closes.
                    if kept {
                        let _ = oauth::save(self.secrets.as_ref(), self.id, &new);
                    }
                    *held = Some(new);
                }
                Err(_) if was_refused => return Err(Failure::SignIn),
                Err(_) => {}
            }
        }
        Ok(held.as_ref().map(|c| c.access_token.clone()))
    }

    async fn post(&self, line: &str) -> Result<Response, Failure> {
        let mut refused: Option<String> = None;
        loop {
            let token = self.token(refused.as_deref()).await?;
            let mut request = self
                .http
                .for_url(self.url.as_str())
                .post(self.url.clone())
                .header("accept", "application/json, text/event-stream")
                .header("content-type", "application/json")
                .body(line.to_string());
            let session = self.session().clone();
            if let Some(id) = session.id {
                request = request.header("mcp-session-id", id);
            }
            if let Some(version) = session.version {
                request = request.header("mcp-protocol-version", version);
            }
            if let Some(token) = &token {
                // Marks the header as sensitive, so it is never printed.
                request = request.bearer_auth(token);
            }
            let resp = request
                .send()
                .await
                .map_err(|e| Failure::Other(format!("couldn't reach it: {}", e.without_url())))?;
            if resp.status().as_u16() != 401 {
                return Ok(resp);
            }
            if token.is_none() || refused.is_some() {
                return Err(Failure::SignIn);
            }
            refused = token;
        }
    }
}

type Out = Arc<AsyncMutex<WriteHalf<DuplexStream>>>;

/// The two ends a `Client` needs, and the task behind them.
pub fn connect(
    account: Account,
) -> (ReadHalf<DuplexStream>, WriteHalf<DuplexStream>, JoinHandle<()>) {
    let (ours, theirs) = tokio::io::duplex(64 * 1024);
    let (reader, writer) = tokio::io::split(theirs);
    let task = tokio::spawn(carry(Arc::new(account), ours));
    (reader, writer, task)
}

/// Ends, which closes the client, when the client goes away or the server has
/// forgotten the conversation; the hub then starts a new one at the next use.
async fn carry(account: Arc<Account>, ours: DuplexStream) {
    let (reader, writer) = tokio::io::split(ours);
    let out: Out = Arc::new(AsyncMutex::new(writer));
    let mut lines = BufReader::new(reader).lines();
    let mut posts: JoinSet<bool> = JoinSet::new();
    loop {
        tokio::select! {
            line = lines.next_line() => {
                let Ok(Some(line)) = line else { break };
                let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
                let is_request = message.get("method").is_some() && message.get("id").is_some();
                if is_request {
                    // Together: a slow call must not hold up the next.
                    let limit = CALL_TIMEOUT + Duration::from_secs(30);
                    posts.spawn(exchange(account.clone(), out.clone(), line, message, limit));
                } else if !exchange(
                    account.clone(), out.clone(), line, message, Duration::from_secs(10),
                ).await {
                    // In order: the server must hear "initialized" before a request.
                    break;
                }
            }
            Some(done) = posts.join_next() => {
                if matches!(done, Ok(false)) {
                    break;
                }
            }
        }
    }
}

/// Posts one message and hands back the answer. False once the server has forgotten
/// the conversation.
async fn exchange(
    account: Arc<Account>,
    out: Out,
    line: String,
    message: Value,
    limit: Duration,
) -> bool {
    let id = message.get("id").filter(|_| message.get("method").is_some()).cloned();
    let starting = message.get("method").and_then(Value::as_str) == Some("initialize");
    let done = tokio::time::timeout(limit, async {
        let resp = account.post(&line).await?;
        read(&account, &out, resp, id.as_ref(), starting).await
    })
    .await
    .unwrap_or_else(|_| Err(Failure::Other("it did not answer in time".to_string())));

    let (code, text) = match done {
        Ok(alive) => return alive,
        Err(Failure::SignIn) => (SIGN_IN_CODE, "sign in first".to_string()),
        Err(Failure::Other(text)) => (-32_000, text),
    };
    if let Some(id) = id {
        let error = json!({
            "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": text },
        });
        write(&out, &error).await;
    }
    true
}

/// Hands the server's answer to the client. `Ok(false)`: the conversation is over.
async fn read(
    account: &Account,
    out: &Out,
    resp: Response,
    id: Option<&Value>,
    starting: bool,
) -> Result<bool, Failure> {
    let status = resp.status();
    if status.as_u16() == 404 && !starting && account.session().id.is_some() {
        return Ok(false);
    }
    let header = |name: &str| {
        resp.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string)
    };
    let kind = header("content-type").unwrap_or_default().to_ascii_lowercase();
    let session = header("mcp-session-id");
    if !status.is_success() {
        let body = String::from_utf8_lossy(&whole(resp).await.unwrap_or_default()).into_owned();
        let detail = crate::tools::head(error_words(&body).trim(), 300);
        return Err(Failure::Other(format!("HTTP {}: {detail}", status.as_u16())));
    }
    let Some(id) = id else {
        return Ok(true);
    };
    let begin = starting.then_some(session);

    if !kind.starts_with("text/event-stream") {
        let body = whole(resp).await.map_err(Failure::Other)?;
        let answer: Value = serde_json::from_slice(&body)
            .map_err(|_| Failure::Other("it sent something that isn't an MCP answer".to_string()))?;
        let answers = match answer {
            Value::Array(all) => all,
            one => vec![one],
        };
        for answer in answers {
            hand_over(account, out, answer, id, &begin).await;
        }
        return Ok(true);
    }

    // ponytail: one JSON message per `data:` line, as servers send them; a message
    // spread over several would be skipped.
    let mut lines = SseLines::default();
    let mut stream = resp.bytes_stream();
    let mut size = 0;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| Failure::Other(e.without_url().to_string()))?;
        size += chunk.len();
        if size > MAX_LINE_BYTES {
            return Err(Failure::Other("its answer is over 8 MB".to_string()));
        }
        for data in lines.push(&chunk) {
            if let Ok(answer) = serde_json::from_str::<Value>(&data)
                && hand_over(account, out, answer, id, &begin).await
            {
                return Ok(true);
            }
        }
    }
    if let Some(answer) = lines.finish().and_then(|d| serde_json::from_str(&d).ok())
        && hand_over(account, out, answer, id, &begin).await
    {
        return Ok(true);
    }
    Err(Failure::Other("the connection closed before it answered".to_string()))
}

/// True for the answer to request `id`. `begin` holds the session of a conversation
/// this answer starts.
async fn hand_over(
    account: &Account,
    out: &Out,
    answer: Value,
    id: &Value,
    begin: &Option<Option<String>>,
) -> bool {
    let is_ours = answer.get("method").is_none() && answer.get("id") == Some(id);
    if is_ours && let Some(session) = begin {
        let version = answer.pointer("/result/protocolVersion").and_then(Value::as_str);
        *account.session() = Session {
            id: session.clone(),
            version: version.map(str::to_string),
        };
    }
    write(out, &answer).await;
    is_ours
}

/// A JSON error's own words, or the whole answer.
fn error_words(body: &str) -> String {
    let parsed = serde_json::from_str::<Value>(body).ok();
    let words = parsed.as_ref().and_then(|v| {
        v.pointer("/error/message").or(v.get("message")).or(v.get("error_description"))
    });
    words.and_then(Value::as_str).unwrap_or(body).to_string()
}

async fn whole(resp: Response) -> Result<Vec<u8>, String> {
    let mut stream = resp.bytes_stream();
    let mut all = Vec::new();
    while let Some(chunk) = stream.next().await {
        all.extend_from_slice(&chunk.map_err(|e| e.without_url().to_string())?);
        if all.len() > MAX_LINE_BYTES {
            return Err("its answer is over 8 MB".to_string());
        }
    }
    Ok(all)
}

async fn write(out: &Out, message: &Value) {
    let mut line = message.to_string();
    line.push('\n');
    let mut out = out.lock().await;
    // If the client is gone, so is this task, at its next read.
    let _ = out.write_all(line.as_bytes()).await;
    let _ = out.flush().await;
}
