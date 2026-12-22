//! Counting tokens off a reply that passes through.

use super::chat::{chat_counts, Counts};
use super::Format;
use crate::gateway::sse::SseLines;
use serde_json::Value;

/// A reply that isn't a stream is read whole, up to this much.
const MAX_WHOLE: usize = 32 * 1024 * 1024;

/// Reads the usage off a reply's bytes as they pass.
pub(crate) struct Tap {
    format: Format,
    lines: Option<SseLines>,
    whole: Vec<u8>,
    too_big: bool,
    /// Messages: input, cache read, cache write, output, as last reported.
    anthropic: [u64; 4],
    counts: Counts,
}

impl Tap {
    pub(crate) fn new(format: Format, stream: bool) -> Self {
        Self {
            format,
            lines: stream.then(SseLines::default),
            whole: Vec::new(),
            too_big: false,
            anthropic: [0; 4],
            counts: Counts::default(),
        }
    }

    pub(crate) fn feed(&mut self, chunk: &[u8]) {
        if let Some(lines) = &mut self.lines {
            for line in lines.push(chunk) {
                self.read(&line);
            }
        } else if !self.too_big {
            self.too_big = self.whole.len() + chunk.len() > MAX_WHOLE;
            if self.too_big {
                self.whole = Vec::new();
            } else {
                self.whole.extend_from_slice(chunk);
            }
        }
    }

    /// What was counted; call once, when the reply is over or dropped.
    pub(crate) fn counts(&mut self) -> Counts {
        match &mut self.lines {
            Some(lines) => {
                if let Some(tail) = std::mem::take(lines).finish() {
                    self.read(&tail);
                }
            }
            None => {
                let whole = std::mem::take(&mut self.whole);
                self.read(&String::from_utf8_lossy(&whole));
            }
        }
        self.counts
    }

    fn read(&mut self, data: &str) {
        // Most events carry no usage: don't parse them.
        if !data.contains("\"usage\"") {
            return;
        }
        let Ok(value) = serde_json::from_str::<Value>(data) else {
            return;
        };
        match self.format {
            Format::Messages => {
                let usage = if value["type"] == "message_start" { &value["message"]["usage"] } else { &value["usage"] };
                let fields = ["input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens", "output_tokens"];
                // OpenRouter starts with zeros and reports in the last event; Anthropic the reverse.
                for (seen, field) in self.anthropic.iter_mut().zip(fields) {
                    if let Some(n) = usage[field].as_u64().filter(|n| *n > 0) {
                        *seen = n;
                    }
                }
                let [input, read, write, output] = self.anthropic;
                self.counts = Counts { input: input + read + write, cached: read, output, reasoning: 0 };
            }
            Format::Responses => {
                let usage = if value["response"].is_object() { &value["response"]["usage"] } else { &value["usage"] };
                if usage.is_object() {
                    self.counts = Counts {
                        input: usage["input_tokens"].as_u64().unwrap_or(0),
                        cached: usage["input_tokens_details"]["cached_tokens"].as_u64().unwrap_or(0),
                        output: usage["output_tokens"].as_u64().unwrap_or(0),
                        reasoning: 0,
                    };
                }
            }
            Format::Chat => {
                if value["usage"].is_object() {
                    self.counts = chat_counts(&value["usage"]);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(format: Format, stream: bool, body: &str) -> Counts {
        let mut tap = Tap::new(format, stream);
        // Every way the bytes can be cut.
        for byte in body.as_bytes() {
            tap.feed(std::slice::from_ref(byte));
        }
        tap.counts()
    }

    fn counts(input: u64, cached: u64, output: u64) -> Counts {
        Counts { input, cached, output, reasoning: 0 }
    }

    #[test]
    fn each_format_streamed_and_whole() {
        let messages = concat!(
            "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":10,\"cache_read_input_tokens\":100,\"cache_creation_input_tokens\":5,\"output_tokens\":1}}}\n\n",
            "event: message_delta\ndata: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":42}}\n\n",
        );
        assert_eq!(count(Format::Messages, true, messages), counts(115, 100, 42));
        assert_eq!(
            count(Format::Messages, false, r#"{"usage":{"input_tokens":3,"output_tokens":4}}"#),
            counts(3, 0, 4)
        );
        let responses = "data: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":50,\"input_tokens_details\":{\"cached_tokens\":20},\"output_tokens\":7}}}";
        assert_eq!(count(Format::Responses, true, responses), counts(50, 20, 7));
        assert_eq!(
            count(Format::Responses, false, r#"{"usage":{"input_tokens":1,"output_tokens":2}}"#),
            counts(1, 0, 2)
        );
        let chat = "data: {\"usage\":null,\"choices\":[]}\n\ndata: {\"usage\":{\"prompt_tokens\":30,\"prompt_cache_hit_tokens\":25,\"completion_tokens\":9},\"choices\":[]}\n\ndata: [DONE]\n\n";
        assert_eq!(count(Format::Chat, true, chat), counts(30, 25, 9));
        assert_eq!(
            count(Format::Chat, false, r#"{"usage":{"prompt_tokens":8,"completion_tokens":2,"prompt_tokens_details":{"cached_tokens":4}}}"#),
            counts(8, 4, 2)
        );
        assert_eq!(count(Format::Chat, true, "data: {}\n\n"), counts(0, 0, 0));
    }
}
