use super::{ACCEPTED_VERSIONS, MAX_LINE_BYTES, McpError, PROTOCOL_VERSION};
use crate::attachments::{detect, AttachmentKind, MAX_IMAGE};
use crate::gateway::ImageInput;
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{oneshot, Mutex as AsyncMutex};
use tokio::task::AbortHandle;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, PartialEq)]
pub struct RemoteTool {
    pub name: String,
    pub description: String,
    pub schema: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CallResult {
    pub text: String,
    pub is_error: bool,
    /// Images that passed the attachment checks (decision 0031); untrusted data.
    pub images: Vec<ImageInput>,
}

type PendingMap = HashMap<u64, oneshot::Sender<Result<Value, McpError>>>;

pub struct Client {
    next_id: AtomicU64,
    pending: Mutex<PendingMap>,
    writer: AsyncMutex<Box<dyn AsyncWrite + Unpin + Send>>,
    closed: AtomicBool,
    reader_abort: AbortHandle,
}

impl Drop for Client {
    fn drop(&mut self) {
        self.reader_abort.abort();
    }
}

impl Client {
    /// Spawns the reader task (`tokio::spawn`) and returns at once.
    pub fn new<R, W>(reader: R, writer: W) -> Arc<Client>
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        Arc::new_cyclic(|weak| {
            let weak_clone = Weak::clone(weak);
            let handle = tokio::spawn(async move {
                reader_loop(reader, weak_clone).await;
            });
            Client {
                next_id: AtomicU64::new(1),
                pending: Mutex::new(HashMap::new()),
                writer: AsyncMutex::new(Box::new(writer)),
                closed: AtomicBool::new(false),
                reader_abort: handle.abort_handle(),
            }
        })
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    fn close_and_fail(&self, err: McpError) {
        self.closed.store(true, Ordering::Release);
        let waiters: Vec<_> = {
            let mut guard = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
            guard.drain().map(|(_, tx)| tx).collect()
        };
        for tx in waiters {
            let _ = tx.send(Err(err.clone()));
        }
    }

    async fn write_value(&self, value: &Value) -> Result<(), McpError> {
        let mut line = serde_json::to_string(value).map_err(|e| McpError::Protocol {
            message: e.to_string(),
        })?;
        line.push('\n');
        let mut w = self.writer.lock().await;
        if w.write_all(line.as_bytes()).await.is_err() || w.flush().await.is_err() {
            drop(w);
            let err = McpError::Closed {
                stderr: String::new(),
            };
            self.close_and_fail(err.clone());
            return Err(err);
        }
        Ok(())
    }

    pub async fn request(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
        cancel: &CancellationToken,
    ) -> Result<Value, McpError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        {
            let mut guard = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
            if self.closed.load(Ordering::Acquire) {
                return Err(McpError::Closed {
                    stderr: String::new(),
                });
            }
            guard.insert(id, tx);
        }

        let payload = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });

        // Giving up mid-write may leave half a message in the stream, which would
        // spoil the next one: the client is closed, so the hub starts the server again.
        let write_res = tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                self.close_and_fail(McpError::Closed { stderr: String::new() });
                return Err(McpError::Stopped);
            }
            res = self.write_value(&payload) => res,
            _ = tokio::time::sleep(timeout) => {
                self.close_and_fail(McpError::Closed { stderr: String::new() });
                return Err(McpError::Timeout);
            }
        };

        if let Err(err) = write_res {
            let mut guard = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
            guard.remove(&id);
            return Err(err);
        }

        tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                {
                    let mut guard = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
                    guard.remove(&id);
                }
                let _ = tokio::time::timeout(
                    Duration::from_millis(200),
                    self.notify(
                        "notifications/cancelled",
                        Some(json!({ "requestId": id, "reason": "stopped" })),
                    ),
                )
                .await;
                Err(McpError::Stopped)
            }
            res = rx => match res {
                Ok(r) => r,
                Err(_) => Err(McpError::Closed {
                    stderr: String::new(),
                }),
            },
            _ = tokio::time::sleep(timeout) => {
                {
                    let mut guard = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
                    guard.remove(&id);
                }
                let _ = tokio::time::timeout(
                    Duration::from_millis(200),
                    self.notify(
                        "notifications/cancelled",
                        Some(json!({ "requestId": id, "reason": "timeout" })),
                    ),
                )
                .await;
                Err(McpError::Timeout)
            }
        }
    }

    pub async fn notify(&self, method: &str, params: Option<Value>) -> Result<(), McpError> {
        if self.is_closed() {
            return Err(McpError::Closed {
                stderr: String::new(),
            });
        }
        let payload = match params {
            Some(p) => json!({ "jsonrpc": "2.0", "method": method, "params": p }),
            None => json!({ "jsonrpc": "2.0", "method": method }),
        };
        self.write_value(&payload).await
    }

    pub async fn initialize(
        &self,
        timeout: Duration,
        cancel: &CancellationToken,
    ) -> Result<(), McpError> {
        let result = self
            .request(
                "initialize",
                json!({
                    "protocolVersion": PROTOCOL_VERSION,
                    "capabilities": {},
                    "clientInfo": {
                        "name": "aidp",
                        "version": env!("CARGO_PKG_VERSION"),
                    },
                }),
                timeout,
                cancel,
            )
            .await?;

        let version = result
            .get("protocolVersion")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if !ACCEPTED_VERSIONS.contains(&version) {
            return Err(McpError::Protocol {
                message: format!("protocol version {version}"),
            });
        }

        // A server that stopped reading would hold this write for ever.
        let gave_up = tokio::select! {
            biased;
            _ = cancel.cancelled() => McpError::Stopped,
            sent = self.notify("notifications/initialized", None) => return sent,
            _ = tokio::time::sleep(timeout) => McpError::Timeout,
        };
        self.close_and_fail(McpError::Closed { stderr: String::new() });
        Err(gave_up)
    }

    pub async fn list_tools(
        &self,
        timeout: Duration,
        cancel: &CancellationToken,
    ) -> Result<Vec<RemoteTool>, McpError> {
        let mut tools = Vec::new();
        let mut cursor: Option<String> = None;

        for _ in 0..20 {
            let params = match &cursor {
                Some(c) => json!({ "cursor": c }),
                None => json!({}),
            };
            let result = self.request("tools/list", params, timeout, cancel).await?;
            let list = result
                .get("tools")
                .and_then(|t| t.as_array())
                .ok_or_else(|| McpError::Protocol {
                    message: "missing tools list".into(),
                })?;

            for item in list {
                let Some(name) = item.get("name").and_then(|n| n.as_str()) else {
                    continue;
                };
                let description = item
                    .get("description")
                    .and_then(|d| d.as_str())
                    .unwrap_or("")
                    .to_string();
                let schema = item.get("inputSchema").cloned().unwrap_or(Value::Null);
                tools.push(RemoteTool {
                    name: name.to_string(),
                    description,
                    schema,
                });
            }

            match result.get("nextCursor").and_then(|c| c.as_str()) {
                Some(c) if !c.is_empty() => cursor = Some(c.to_string()),
                _ => break,
            }
        }

        Ok(tools)
    }

    pub async fn call_tool(
        &self,
        name: &str,
        arguments: Value,
        timeout: Duration,
        cancel: &CancellationToken,
    ) -> Result<CallResult, McpError> {
        let result = self
            .request(
                "tools/call",
                json!({ "name": name, "arguments": arguments }),
                timeout,
                cancel,
            )
            .await?;

        let (text, images) = flatten(result.get("content").unwrap_or(&Value::Null));
        Ok(CallResult {
            text,
            images,
            is_error: result
                .get("isError")
                .and_then(|b| b.as_bool())
                .unwrap_or(false),
        })
    }
}

enum LineRead {
    Line(Vec<u8>),
    Eof,
    TooLong,
}

async fn read_line_capped<R: AsyncBufReadExt + Unpin>(reader: &mut R) -> LineRead {
    let mut line = Vec::new();
    loop {
        let chunk = match reader.fill_buf().await {
            Ok(b) => b,
            Err(_) => return LineRead::Eof,
        };
        if chunk.is_empty() {
            if line.is_empty() {
                return LineRead::Eof;
            }
            return LineRead::Line(line);
        }
        if let Some(pos) = chunk.iter().position(|&b| b == b'\n') {
            if line.len() + pos > MAX_LINE_BYTES {
                reader.consume(pos + 1);
                return LineRead::TooLong;
            }
            line.extend_from_slice(&chunk[..pos]);
            reader.consume(pos + 1);
            return LineRead::Line(line);
        }
        let n = chunk.len();
        if line.len() + n > MAX_LINE_BYTES {
            reader.consume(n);
            return LineRead::TooLong;
        }
        line.extend_from_slice(chunk);
        reader.consume(n);
    }
}

async fn reader_loop<R: AsyncRead + Unpin>(reader: R, weak: Weak<Client>) {
    let mut buffered = BufReader::new(reader);
    loop {
        match read_line_capped(&mut buffered).await {
            LineRead::Eof => {
                if let Some(client) = weak.upgrade() {
                    client.close_and_fail(McpError::Closed {
                        stderr: String::new(),
                    });
                }
                break;
            }
            LineRead::TooLong => {
                if let Some(client) = weak.upgrade() {
                    client.close_and_fail(McpError::Protocol {
                        message: "a message over 8 MB".into(),
                    });
                }
                break;
            }
            LineRead::Line(mut bytes) => {
                if bytes.ends_with(b"\r") {
                    bytes.pop();
                }
                let Ok(msg) = serde_json::from_slice::<Value>(&bytes) else {
                    continue;
                };
                if let (Some(method), Some(id_val)) = (
                    msg.get("method").and_then(|m| m.as_str()),
                    msg.get("id").filter(|v| !v.is_null()),
                ) {
                    let reply = if method == "ping" {
                        json!({ "jsonrpc": "2.0", "id": id_val, "result": {} })
                    } else {
                        json!({
                            "jsonrpc": "2.0",
                            "id": id_val,
                            "error": { "code": -32601, "message": "Method not found" },
                        })
                    };
                    if let Some(client) = weak.upgrade() {
                        let _ = client.write_value(&reply).await;
                    }
                    continue;
                }
                if msg.get("method").is_some() {
                    continue;
                }
                let Some(id) = msg.get("id").and_then(|v| v.as_u64()) else {
                    continue;
                };
                let Some(client) = weak.upgrade() else {
                    break;
                };
                let sender = {
                    let mut guard = client
                        .pending
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner);
                    guard.remove(&id)
                };
                let Some(tx) = sender else {
                    continue;
                };
                if let Some(err) = msg.get("error").filter(|e| !e.is_null()) {
                    let code = err
                        .get("code")
                        .and_then(|c| c.as_i64())
                        .and_then(|c| i32::try_from(c).ok())
                        .unwrap_or(-32000);
                    let message = err
                        .get("message")
                        .and_then(|m| m.as_str())
                        .unwrap_or("Unknown error")
                        .to_string();
                    let _ = tx.send(Err(McpError::Rpc { code, message }));
                } else if let Some(result) = msg.get("result") {
                    let _ = tx.send(Ok(result.clone()));
                } else {
                    let _ = tx.send(Err(McpError::Protocol {
                        message: "missing result".into(),
                    }));
                }
            }
        }
    }
}

/// An image item's bytes, kept only when they are PNG, JPEG, GIF or WebP of at most
/// `MAX_IMAGE`, as for attachments. The MIME type comes from the bytes, not the server.
fn checked_image(item: &Value) -> Option<ImageInput> {
    let data = item.get("data")?.as_str()?;
    let bytes = BASE64.decode(data).ok()?;
    match detect(&bytes) {
        Some((AttachmentKind::Image, mime)) if bytes.len() <= MAX_IMAGE => Some(ImageInput {
            mime: mime.to_string(),
            data_base64: data.to_string(),
        }),
        _ => None,
    }
}

/// Joins a `tools/call` result's `content` items with `\n`, and returns the images
/// that passed `checked_image`; each still leaves an `[image ...]` line in the text.
pub fn flatten(content: &Value) -> (String, Vec<ImageInput>) {
    let Some(items) = content.as_array() else {
        return ("[content not shown]".to_string(), Vec::new());
    };

    let mut images = Vec::new();
    let text = items
        .iter()
        .map(|item| {
            let kind = item.get("type").and_then(|t| t.as_str()).unwrap_or("");
            match kind {
                "text" => item
                    .get("text")
                    .and_then(|t| t.as_str())
                    .unwrap_or("")
                    .to_string(),
                "image" => match checked_image(item) {
                    Some(image) => {
                        let line = format!("[image {}]", image.mime);
                        images.push(image);
                        line
                    }
                    None => {
                        let mime = item
                            .get("mimeType")
                            .and_then(|m| m.as_str())
                            .unwrap_or("");
                        format!("[image {mime}, not shown]")
                    }
                },
                "audio" => {
                    let mime = item
                        .get("mimeType")
                        .and_then(|m| m.as_str())
                        .unwrap_or("");
                    format!("[audio {mime}, not shown]")
                }
                "resource" => {
                    let res = item.get("resource");
                    if let Some(txt) = res.and_then(|r| r.get("text")).and_then(|t| t.as_str()) {
                        txt.to_string()
                    } else {
                        let uri = res
                            .and_then(|r| r.get("uri"))
                            .and_then(|u| u.as_str())
                            .unwrap_or("");
                        format!("[file {uri}, not shown]")
                    }
                }
                "resource_link" => {
                    let uri = item.get("uri").and_then(|u| u.as_str()).unwrap_or("");
                    format!("[link {uri}]")
                }
                _ => "[content not shown]".to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    (text, images)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::mcp::{McpError, MAX_LINE_BYTES};
    use serde_json::{json, Value};
    use std::sync::Arc;
    use std::time::Duration;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream};
    use tokio_util::sync::CancellationToken;

    /// A client wired to an in-memory "server": returns the client, a line reader of
    /// what the client wrote, and a writer for what the server says.
    fn pair() -> (Arc<Client>, tokio::io::Lines<BufReader<DuplexStream>>, DuplexStream) {
        let (client_out, server_in) = tokio::io::duplex(64 * 1024);
        let (server_out, client_in) = tokio::io::duplex(64 * 1024);
        (
            Client::new(client_in, client_out),
            BufReader::new(server_in).lines(),
            server_out,
        )
    }

    async fn read_json(lines: &mut tokio::io::Lines<BufReader<DuplexStream>>) -> Value {
        let line = tokio::time::timeout(Duration::from_secs(5), lines.next_line())
            .await
            .expect("timed out reading client line")
            .expect("read failed")
            .expect("client closed stream");
        serde_json::from_str(&line).expect("invalid json from client")
    }

    async fn write_json(out: &mut DuplexStream, v: &Value) {
        let mut s = serde_json::to_string(v).unwrap();
        s.push('\n');
        out.write_all(s.as_bytes()).await.unwrap();
        out.flush().await.unwrap();
    }

    /// A server that answers `initialize` and then reads nothing more.
    #[tokio::test]
    async fn the_last_initialize_message_can_time_out_or_be_stopped() {
        for stop in [false, true] {
            let (client_out, server_in) = tokio::io::duplex(16);
            let (mut to_client, client_in) = tokio::io::duplex(64 * 1024);
            let client = Client::new(client_in, client_out);
            let server = tokio::spawn(async move {
                let mut lines = BufReader::new(server_in).lines();
                let first = read_json(&mut lines).await;
                let result = json!({ "protocolVersion": "2025-06-18" });
                write_json(&mut to_client, &json!({ "jsonrpc": "2.0", "id": first["id"], "result": result })).await;
                (lines, to_client)
            });
            let cancel = CancellationToken::new();
            let later = cancel.clone();
            if stop {
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    later.cancel();
                });
            }
            let timeout = Duration::from_millis(if stop { 60_000 } else { 500 });
            let ran = tokio::time::timeout(Duration::from_secs(5), client.initialize(timeout, &cancel));
            let expected = if stop { McpError::Stopped } else { McpError::Timeout };
            assert_eq!(ran.await.expect("hung"), Err(expected));
            drop(server);
        }
    }

    #[tokio::test]
    async fn initialize_sends_version_and_initialized() {
        let (client, mut from_client, mut to_client) = pair();
        let cancel = CancellationToken::new();

        let srv = tokio::spawn(async move {
            let first = read_json(&mut from_client).await;
            assert_eq!(first["method"], "initialize");
            assert_eq!(first["params"]["protocolVersion"], "2025-06-18");
            assert_eq!(first["params"]["capabilities"], json!({}));
            assert_eq!(first["params"]["clientInfo"]["name"], "aidp");

            write_json(
                &mut to_client,
                &json!({
                    "jsonrpc": "2.0",
                    "id": first["id"],
                    "result": {
                        "protocolVersion": "2024-11-05",
                        "capabilities": { "tools": {} },
                        "serverInfo": { "name": "test", "version": "1" }
                    }
                }),
            )
            .await;

            let second = tokio::time::timeout(Duration::from_secs(5), from_client.next_line())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            assert_eq!(
                second,
                r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#
            );
        });

        let res = client.initialize(Duration::from_secs(5), &cancel).await;
        assert_eq!(res, Ok(()));
        srv.await.unwrap();
    }

    #[tokio::test]
    async fn unsupported_version_is_refused() {
        let (client, mut from_client, mut to_client) = pair();
        let cancel = CancellationToken::new();

        let srv = tokio::spawn(async move {
            let first = read_json(&mut from_client).await;
            write_json(
                &mut to_client,
                &json!({
                    "jsonrpc": "2.0",
                    "id": first["id"],
                    "result": {
                        "protocolVersion": "1999-01-01",
                        "capabilities": {}
                    }
                }),
            )
            .await;

            let next = tokio::time::timeout(Duration::from_millis(200), from_client.next_line()).await;
            assert!(next.is_err(), "client should not send notifications/initialized");
        });

        let res = client.initialize(Duration::from_secs(5), &cancel).await;
        assert!(matches!(res, Err(McpError::Protocol { .. })));
        srv.await.unwrap();
    }

    #[tokio::test]
    async fn non_json_and_notifications_are_skipped() {
        let (client, mut from_client, mut to_client) = pair();
        let cancel = CancellationToken::new();

        let srv = tokio::spawn(async move {
            let req = read_json(&mut from_client).await;
            to_client.write_all(b"starting up...\n").await.unwrap();
            write_json(
                &mut to_client,
                &json!({"jsonrpc": "2.0", "method": "notifications/message", "params": {}}),
            )
            .await;
            write_json(
                &mut to_client,
                &json!({"jsonrpc": "2.0", "id": req["id"], "result": {"ok": true}}),
            )
            .await;
        });

        let res = client
            .request("ping", json!({}), Duration::from_secs(5), &cancel)
            .await;
        assert_eq!(res, Ok(json!({"ok": true})));
        srv.await.unwrap();
    }

    #[tokio::test]
    async fn ping_from_server_is_answered() {
        let (client, mut from_client, mut to_client) = pair();

        write_json(
            &mut to_client,
            &json!({"jsonrpc": "2.0", "id": "s1", "method": "ping"}),
        )
        .await;
        let r1 = read_json(&mut from_client).await;
        assert_eq!(r1, json!({"jsonrpc": "2.0", "id": "s1", "result": {}}));

        write_json(
            &mut to_client,
            &json!({"jsonrpc": "2.0", "id": 9, "method": "roots/list"}),
        )
        .await;
        let r2 = read_json(&mut from_client).await;
        assert_eq!(r2["id"], json!(9));
        assert_eq!(r2["error"]["code"], json!(-32601));
        drop(client);
    }

    #[tokio::test]
    async fn rpc_error_is_returned() {
        let (client, mut from_client, mut to_client) = pair();
        let cancel = CancellationToken::new();

        let srv = tokio::spawn(async move {
            let req = read_json(&mut from_client).await;
            write_json(
                &mut to_client,
                &json!({
                    "jsonrpc": "2.0",
                    "id": req["id"],
                    "error": { "code": -32602, "message": "Unknown tool" }
                }),
            )
            .await;
        });

        let res = client
            .request("tools/call", json!({}), Duration::from_secs(5), &cancel)
            .await;
        assert_eq!(
            res,
            Err(McpError::Rpc {
                code: -32602,
                message: "Unknown tool".into()
            })
        );
        srv.await.unwrap();
    }

    #[tokio::test]
    async fn closed_stream_fails_pending_request() {
        let (client, mut from_client, to_client) = pair();
        let cancel = CancellationToken::new();

        let srv = tokio::spawn(async move {
            let _req = read_json(&mut from_client).await;
            drop(to_client);
        });

        let res = tokio::time::timeout(
            Duration::from_secs(1),
            client.request("ping", json!({}), Duration::from_secs(5), &cancel),
        )
        .await
        .unwrap();
        assert!(matches!(res, Err(McpError::Closed { .. })));
        assert!(client.is_closed());
        srv.await.unwrap();

        let second = client
            .request("ping", json!({}), Duration::from_secs(5), &cancel)
            .await;
        assert!(matches!(second, Err(McpError::Closed { .. })));
    }

    #[tokio::test]
    async fn timeout_sends_cancelled() {
        let (client, mut from_client, _to_client) = pair();
        let cancel = CancellationToken::new();

        let req_task = {
            let client = Arc::clone(&client);
            let cancel = cancel.clone();
            tokio::spawn(async move {
                client
                    .request("slow", json!({}), Duration::from_millis(100), &cancel)
                    .await
            })
        };

        let first = read_json(&mut from_client).await;
        let cancelled = read_json(&mut from_client).await;
        assert_eq!(cancelled["method"], "notifications/cancelled");
        assert_eq!(cancelled["params"]["requestId"], first["id"]);
        assert_eq!(cancelled["params"]["reason"], "timeout");

        let res = req_task.await.unwrap();
        assert_eq!(res, Err(McpError::Timeout));
    }

    #[tokio::test]
    async fn stop_sends_cancelled() {
        let (client, mut from_client, _to_client) = pair();
        let cancel = CancellationToken::new();

        let req_task = {
            let client = Arc::clone(&client);
            let cancel = cancel.clone();
            tokio::spawn(async move {
                client
                    .request("slow", json!({}), Duration::from_secs(5), &cancel)
                    .await
            })
        };

        let first = read_json(&mut from_client).await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        cancel.cancel();

        let res = tokio::time::timeout(Duration::from_secs(1), req_task)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(res, Err(McpError::Stopped));

        let cancelled = read_json(&mut from_client).await;
        assert_eq!(cancelled["method"], "notifications/cancelled");
        assert_eq!(cancelled["params"]["requestId"], first["id"]);
        assert_eq!(cancelled["params"]["reason"], "stopped");
    }

    #[tokio::test]
    async fn oversized_line_closes() {
        let (client, mut from_client, mut to_client) = pair();
        let cancel = CancellationToken::new();

        let srv = tokio::spawn(async move {
            let _req = read_json(&mut from_client).await;
            let chunk = vec![b'a'; 64 * 1024];
            let total = MAX_LINE_BYTES + 1;
            let mut written = 0;
            while written < total {
                let n = (total - written).min(chunk.len());
                if to_client.write_all(&chunk[..n]).await.is_err() {
                    break;
                }
                written += n;
            }
            let _ = to_client.flush().await;
            tokio::time::sleep(Duration::from_millis(100)).await;
        });

        let res = client
            .request("big", json!({}), Duration::from_secs(5), &cancel)
            .await;
        assert!(matches!(res, Err(McpError::Protocol { .. })));
        assert!(client.is_closed());
        let _ = srv.await;
    }

    #[tokio::test]
    async fn list_tools_follows_cursor() {
        let (client, mut from_client, mut to_client) = pair();
        let cancel = CancellationToken::new();

        let srv = tokio::spawn(async move {
            let p1 = read_json(&mut from_client).await;
            assert_eq!(p1["method"], "tools/list");
            write_json(
                &mut to_client,
                &json!({
                    "jsonrpc": "2.0",
                    "id": p1["id"],
                    "result": {
                        "tools": [{ "name": "a", "description": "tool a", "inputSchema": {"type": "object"} }],
                        "nextCursor": "c1"
                    }
                }),
            )
            .await;

            let p2 = read_json(&mut from_client).await;
            assert_eq!(p2["method"], "tools/list");
            assert_eq!(p2["params"]["cursor"], "c1");
            write_json(
                &mut to_client,
                &json!({
                    "jsonrpc": "2.0",
                    "id": p2["id"],
                    "result": {
                        "tools": [{ "name": "b", "inputSchema": {"type": "object"} }]
                    }
                }),
            )
            .await;
        });

        let tools = client.list_tools(Duration::from_secs(5), &cancel).await.unwrap();
        let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, vec!["a", "b"]);
        srv.await.unwrap();
    }

    /// The PNG signature: enough for `attachments::detect`.
    const PNG: &str = "iVBORw0KGgo=";

    #[tokio::test]
    async fn call_tool_flattens_content() {
        let (client, mut from_client, mut to_client) = pair();
        let cancel = CancellationToken::new();

        let srv = tokio::spawn(async move {
            let req = read_json(&mut from_client).await;
            assert_eq!(req["method"], "tools/call");
            assert_eq!(req["params"]["name"], "echo");
            assert_eq!(req["params"]["arguments"], json!({"text": "hi"}));
            write_json(
                &mut to_client,
                &json!({
                    "jsonrpc": "2.0",
                    "id": req["id"],
                    "result": {
                        "content": [
                            {"type": "text", "text": "one"},
                            {"type": "image", "mimeType": "image/png", "data": "AAAA"},
                            {"type": "resource_link", "uri": "file:///x"},
                            // Declared JPEG, but its bytes are a PNG: the bytes decide.
                            {"type": "image", "mimeType": "image/jpeg", "data": PNG}
                        ],
                        "isError": true
                    }
                }),
            )
            .await;
        });

        let result = client
            .call_tool("echo", json!({"text": "hi"}), Duration::from_secs(5), &cancel)
            .await
            .unwrap();
        assert_eq!(
            result,
            CallResult {
                text: "one\n[image image/png, not shown]\n[link file:///x]\n[image image/png]"
                    .to_string(),
                is_error: true,
                images: vec![ImageInput {
                    mime: "image/png".to_string(),
                    data_base64: PNG.to_string(),
                }],
            }
        );
        // Only an image whose bytes are PNG, JPEG, GIF or WebP is kept.
        assert_eq!(
            flatten(&json!([
                {"type": "image", "mimeType": "image/svg+xml", "data": "PHN2Zz4="},
                {"type": "image", "mimeType": "image/png", "data": "not base64!"},
                {"type": "image", "mimeType": "image/png"}
            ])),
            (
                "[image image/svg+xml, not shown]\n[image image/png, not shown]\n[image image/png, not shown]"
                    .to_string(),
                vec![]
            )
        );
        assert_eq!(
            flatten(&json!([
                {"type": "audio", "mimeType": "audio/wav"},
                {"type": "resource", "resource": {"text": "inline", "uri": "file:///a"}},
                {"type": "resource", "resource": {"uri": "file:///b"}},
                {"type": "other"}
            ])),
            (
                "[audio audio/wav, not shown]\ninline\n[file file:///b, not shown]\n[content not shown]"
                    .to_string(),
                vec![]
            )
        );
        assert_eq!(
            flatten(&json!("not an array")),
            ("[content not shown]".to_string(), vec![])
        );
        srv.await.unwrap();
    }

    #[test]
    fn error_display_texts() {
        assert_eq!(
            McpError::Start {
                message: "not found".into()
            }
            .to_string(),
            "The server could not be started: not found"
        );
        assert_eq!(
            McpError::Closed {
                stderr: String::new()
            }
            .to_string(),
            "The server stopped."
        );
        assert_eq!(
            McpError::Closed {
                stderr: "boom".into()
            }
            .to_string(),
            "The server stopped. Its last output: boom"
        );
        assert_eq!(
            McpError::Timeout.to_string(),
            "The server did not answer in time."
        );
        assert_eq!(McpError::Stopped.to_string(), "Stopped.");
        assert_eq!(
            McpError::Protocol {
                message: "bad json".into()
            }
            .to_string(),
            "The server sent something unexpected: bad json"
        );
        assert_eq!(
            McpError::Rpc {
                code: -32602,
                message: "Unknown tool".into()
            }
            .to_string(),
            "The server refused: Unknown tool"
        );
    }

    #[tokio::test]
    async fn stalled_write_respects_timeout_and_cancel() {
        let (client_out, _server_in) = tokio::io::duplex(8);
        let (_server_out, client_in) = tokio::io::duplex(64);
        let client = Client::new(client_in, client_out);

        let err = client
            .request(
                "ping",
                json!({}),
                Duration::from_millis(40),
                &CancellationToken::new(),
            )
            .await
            .unwrap_err();
        assert!(matches!(err, McpError::Timeout));
        // Half a message may be in the stream now: the client must not be reused.
        assert!(client.is_closed());

        let (client_out2, _server_in2) = tokio::io::duplex(8);
        let (_server_out2, client_in2) = tokio::io::duplex(64);
        let client2 = Client::new(client_in2, client_out2);
        let cancel = CancellationToken::new();
        let c2 = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            c2.cancel();
        });
        let err2 = client2
            .request("ping", json!({}), Duration::from_secs(5), &cancel)
            .await
            .unwrap_err();
        assert!(matches!(err2, McpError::Stopped));
        assert!(client2.is_closed());
    }
}

