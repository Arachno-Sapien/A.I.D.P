use crate::gateway::sse::{JsonLines, SseLines};
use crate::gateway::url::{check_base_url, Transport};
use crate::gateway::ProviderError;
use futures_util::StreamExt;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

pub const LIST_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    Continue,
    Done,
}

#[derive(serde::Deserialize)]
struct ErrorEnvelope {
    error: Option<ErrorMessage>,
}

#[derive(serde::Deserialize)]
struct ErrorMessage {
    message: Option<String>,
}

pub(crate) fn parse_error_detail(body: &str) -> String {
    let msg = serde_json::from_str::<ErrorEnvelope>(body)
        .ok()
        .and_then(|e| e.error)
        .and_then(|e| e.message)
        .unwrap_or_else(|| body.to_string());

    let char_count = msg.chars().count();
    if char_count > 200 {
        msg.chars().take(200).collect()
    } else {
        msg
    }
}

/// The client, and its twin without a proxy for this computer and the local network:
/// a system proxy can't reach those, or would be handed the prompts on the way.
#[derive(Clone)]
pub struct Clients {
    proxied: reqwest::Client,
    direct: reqwest::Client,
}

impl Clients {
    pub fn new(proxied: reqwest::Client) -> Self {
        // It fails only where `client` would have failed already.
        let direct = builder().no_proxy().build().unwrap_or_else(|_| proxied.clone());
        Self { proxied, direct }
    }

    /// The client for a request to `url`.
    pub fn for_url(&self, url: &str) -> reqwest::Client {
        match check_base_url(url) {
            Some(Transport::LocalHttp) => self.direct.clone(),
            _ => self.proxied.clone(),
        }
    }
}

/// The one HTTP client every provider and Ollama call uses. It follows a redirect only
/// within the same origin (scheme, host and port): keys ride in headers such as
/// `x-api-key`, which reqwest would otherwise send on to any host, or over plain http.
pub fn client() -> reqwest::Result<reqwest::Client> {
    builder().build()
}

fn builder() -> reqwest::ClientBuilder {
    let same_origin = reqwest::redirect::Policy::custom(|attempt| {
        let first = attempt.previous().first().map(|u| u.origin());
        if attempt.previous().len() >= 5 || first != Some(attempt.url().origin()) {
            attempt.stop()
        } else {
            attempt.follow()
        }
    });
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .redirect(same_origin)
}

pub fn map_http_error(status: u16, retry_after: Option<&str>, body: &str) -> ProviderError {
    let lower = body.to_ascii_lowercase();
    // Only known refusals: a tool schema error ("...tools[0]... not supported") keeps its detail.
    const TOOL_REFUSALS: [&str; 4] = [
        "not support tool",
        "support tool use",
        "tools is not supported",
        "tool use is not supported",
    ];
    if (status == 400 || status == 404) && TOOL_REFUSALS.iter().any(|p| lower.contains(p)) {
        return ProviderError::Provider {
            message: crate::gateway::TOOLS_UNSUPPORTED.to_string(),
        };
    }

    match status {
        401 | 403 => ProviderError::InvalidKey,
        // OpenRouter: the model exists, but no provider takes this input (images, say).
        404 if lower.contains("no endpoints found") => ProviderError::Provider {
            message: format!("HTTP 404: {}", parse_error_detail(body)),
        },
        404 => ProviderError::ModelNotFound,
        413 => ProviderError::ContextTooLong,
        429 => ProviderError::RateLimited {
            retry_after_secs: retry_after.and_then(|h| h.trim().parse::<u32>().ok()),
        },
        400 if body.contains("context_length_exceeded")
            || body.contains("maximum context length")
            || body.contains("prompt is too long") =>
        {
            ProviderError::ContextTooLong
        }
        _ => {
            let detail = parse_error_detail(body);
            ProviderError::Provider {
                message: format!("HTTP {status}: {detail}"),
            }
        }
    }
}

pub fn list_error(e: ProviderError) -> ProviderError {
    if matches!(e, ProviderError::ModelNotFound) {
        ProviderError::Provider {
            message: "the provider has no models endpoint at this URL (HTTP 404). Check the base URL.".to_string(),
        }
    } else {
        e
    }
}

pub fn map_reqwest_error(e: reqwest::Error) -> ProviderError {
    if e.is_connect() || e.is_timeout() {
        ProviderError::Offline
    } else {
        ProviderError::Provider {
            message: e.to_string(),
        }
    }
}

pub async fn read_sse(
    resp: reqwest::Response,
    cancel: &CancellationToken,
    mut on_data: impl FnMut(&str) -> Result<Step, ProviderError>,
) -> Result<(), ProviderError> {
    let mut stream = resp.bytes_stream();
    let mut sse_lines = SseLines::default();
    let mut done = false;

    while !done {
        let next_chunk = match cancel.run_until_cancelled(stream.next()).await {
            Some(Some(Ok(bytes))) => bytes,
            Some(Some(Err(_))) => {
                return Err(ProviderError::Provider {
                    message: "the connection closed before the reply finished".to_string(),
                });
            }
            Some(None) => break,
            None => return Err(ProviderError::Cancelled),
        };

        let lines = sse_lines.push(&next_chunk);
        for line in lines {
            match on_data(&line)? {
                Step::Done => {
                    done = true;
                    break;
                }
                Step::Continue => {}
            }
        }
    }

    if !done && let Some(tail) = sse_lines.finish() {
        done = matches!(on_data(&tail)?, Step::Done);
    }

    if !done {
        return Err(ProviderError::Provider {
            message: "the connection closed before the reply finished".to_string(),
        });
    }

    Ok(())
}

pub async fn read_json_lines(
    resp: reqwest::Response,
    cancel: &CancellationToken,
    mut on_line: impl FnMut(&str) -> Result<Step, ProviderError>,
) -> Result<(), ProviderError> {
    let mut stream = resp.bytes_stream();
    let mut lines_buf = JsonLines::default();
    let mut done = false;

    while !done {
        let next_chunk = match cancel.run_until_cancelled(stream.next()).await {
            Some(Some(Ok(bytes))) => bytes,
            Some(Some(Err(_))) => {
                return Err(ProviderError::Provider {
                    message: "the connection closed before the reply finished".to_string(),
                });
            }
            Some(None) => break,
            None => return Err(ProviderError::Cancelled),
        };

        let lines = lines_buf.push(&next_chunk);
        for line in lines {
            match on_line(&line)? {
                Step::Done => {
                    done = true;
                    break;
                }
                Step::Continue => {}
            }
        }
    }

    if !done && let Some(tail) = lines_buf.finish() {
        done = matches!(on_line(&tail)?, Step::Done);
    }

    if !done {
        return Err(ProviderError::Provider {
            message: "the connection closed before the reply finished".to_string(),
        });
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_http_error_table() {
        assert_eq!(map_http_error(401, None, ""), ProviderError::InvalidKey);
        assert_eq!(map_http_error(403, None, ""), ProviderError::InvalidKey);
        assert_eq!(
            map_http_error(404, None, "No endpoints found that support tool use"),
            ProviderError::Provider {
                message: crate::gateway::TOOLS_UNSUPPORTED.to_string()
            }
        );
        assert_eq!(
            map_http_error(400, None, "tools is not supported with this model"),
            ProviderError::Provider {
                message: crate::gateway::TOOLS_UNSUPPORTED.to_string()
            }
        );
        assert_eq!(
            map_http_error(400, None, "model does not support tools"),
            ProviderError::Provider {
                message: crate::gateway::TOOLS_UNSUPPORTED.to_string()
            }
        );
        // A tool schema error is not "this model can't use tools": keep the detail.
        let schema = "tools[0].function_declarations[7].parameters.properties[url].format: only 'enum' and 'date-time' are supported for STRING type";
        assert_eq!(
            map_http_error(400, None, schema),
            ProviderError::Provider {
                message: format!("HTTP 400: {schema}")
            }
        );
        // OpenRouter's "no endpoints" 404 means the input isn't supported, not a missing model.
        assert_eq!(
            map_http_error(
                404,
                None,
                r#"{"error":{"message":"No endpoints found that support image input"}}"#
            ),
            ProviderError::Provider {
                message: "HTTP 404: No endpoints found that support image input".to_string()
            }
        );
        assert_eq!(map_http_error(404, None, "model not found"), ProviderError::ModelNotFound);
        assert_eq!(
            map_http_error(429, Some("7"), ""),
            ProviderError::RateLimited {
                retry_after_secs: Some(7)
            }
        );
        assert_eq!(
            map_http_error(413, None, ""),
            ProviderError::ContextTooLong
        );
        assert_eq!(
            map_http_error(400, None, "prompt is too long: 250000 tokens"),
            ProviderError::ContextTooLong
        );
        assert_eq!(
            map_http_error(400, None, "maximum context length exceeded"),
            ProviderError::ContextTooLong
        );
        assert_eq!(
            map_http_error(500, None, r#"{"error":{"message":"boom"}}"#),
            ProviderError::Provider {
                message: "HTTP 500: boom".to_string()
            }
        );
    }
}

