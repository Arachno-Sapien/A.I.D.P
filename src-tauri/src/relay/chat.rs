//! Reading a Chat Completions stream, and what both translators share (decision 0045).

use super::Host;
use crate::gateway::http::{map_http_error, parse_error_detail};
use crate::gateway::{ProviderError, TOOL_IMAGES_NOTE};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;

/// Both formats and OpenAI allow no longer a tool name than this.
const MAX_NAME: usize = 64;

/// A tool name Chat Completions takes. A long one (an MCP tool's, often) is cut and
/// marked with its hash, so the same name always comes out the same.
pub(crate) fn short_name(name: &str) -> String {
    if name.len() <= MAX_NAME {
        return name.to_string();
    }
    let hash: String = Sha256::digest(name.as_bytes()).iter().take(4).map(|b| format!("{b:02x}")).collect();
    let kept = &name[..name.floor_char_boundary(MAX_NAME - 9)];
    format!("{kept}_{hash}")
}

/// An id of our own. OpenAI takes at most 40 characters for a call's.
pub(crate) fn random_id(prefix: &str) -> String {
    let random = crate::mcp::oauth::random().unwrap_or_default();
    format!("{prefix}{}", &random[..random.len().min(24)])
}

/// Takes out of a tool's schema what Gemini refuses. The names under `properties`
/// are the tool's own and stay, whatever they are called.
pub(crate) fn clean_schema(schema: &mut Value) {
    match schema {
        Value::Array(list) => list.iter_mut().for_each(clean_schema),
        Value::Object(map) => {
            for key in ["$schema", "propertyNames", "exclusiveMinimum", "exclusiveMaximum"] {
                map.shift_remove(key);
            }
            if map.get("format").and_then(Value::as_str).is_some_and(|f| f != "enum" && f != "date-time") {
                map.shift_remove("format");
            }
            for (key, value) in map.iter_mut() {
                match key.as_str() {
                    "properties" | "patternProperties" | "$defs" | "definitions" => {
                        if let Value::Object(named) = value {
                            named.values_mut().for_each(clean_schema);
                        }
                    }
                    // Data, not schema.
                    "enum" | "const" | "default" | "example" | "examples" | "required" => {}
                    _ => clean_schema(value),
                }
            }
        }
        _ => {}
    }
}

/// A function tool as Chat Completions takes it.
pub(crate) fn function(name: &str, description: &str, mut schema: Value, host: Host) -> Value {
    if host == Host::Gemini {
        clean_schema(&mut schema);
    }
    json!({ "type": "function", "function": { "name": name, "description": description, "parameters": schema } })
}

/// A message's parts: plain text when there is nothing else, which every server takes.
pub(crate) fn content(parts: Vec<Value>) -> Value {
    let texts: Vec<&str> = parts.iter().filter_map(|p| p["text"].as_str()).collect();
    if texts.len() == parts.len() {
        json!(texts.join("\n\n"))
    } else {
        Value::Array(parts)
    }
}

/// A tool message takes text only, so a round's images follow as a user message.
pub(crate) fn push_tool_images(messages: &mut Vec<Value>, images: &mut Vec<Value>) {
    if images.is_empty() {
        return;
    }
    let mut parts = vec![json!({ "type": "text", "text": TOOL_IMAGES_NOTE })];
    parts.append(images);
    messages.push(json!({ "role": "user", "content": parts }));
}

/// The request both translators end with.
pub(crate) fn chat_body(model: &Value, messages: Vec<Value>, tools: Vec<Value>, choice: Option<Value>) -> Value {
    let mut body = json!({ "model": model, "messages": messages });
    if !tools.is_empty() {
        body["tools"] = Value::Array(tools);
        if let Some(choice) = choice {
            body["tool_choice"] = choice;
        }
    }
    body["stream"] = json!(true);
    body["stream_options"] = json!({ "include_usage": true });
    body
}

/// Whether a refusal says the prompt was too long, and what it says.
pub(crate) fn refusal(status: u16, body: &str) -> (bool, String) {
    let too_long = map_http_error(status, None, body) == ProviderError::ContextTooLong;
    (too_long, parse_error_detail(body))
}

/// Tokens used by one request. `input` includes the cached ones.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(crate) struct Counts {
    pub input: u64,
    pub cached: u64,
    pub output: u64,
    pub reasoning: u64,
}

/// A Chat Completions `usage` object, OpenAI's way of naming cache hits or DeepSeek's.
pub(crate) fn chat_counts(usage: &Value) -> Counts {
    Counts {
        input: usage["prompt_tokens"].as_u64().unwrap_or(0),
        cached: usage["prompt_tokens_details"]["cached_tokens"]
            .as_u64()
            .or_else(|| usage["prompt_cache_hit_tokens"].as_u64())
            .unwrap_or(0),
        output: usage["completion_tokens"].as_u64().unwrap_or(0),
        reasoning: usage["completion_tokens_details"]["reasoning_tokens"].as_u64().unwrap_or(0),
    }
}

/// What a stream has to say as it goes. Calls and usage come at its end.
#[derive(Debug, PartialEq)]
pub(crate) enum Piece {
    Text(String),
    Reasoning(String),
}

#[derive(Default)]
pub(crate) struct Call {
    index: u64,
    pub id: String,
    pub name: String,
    pub arguments: String,
    /// Fields the provider added to the call, to send back with it (Gemini's thought signature).
    pub extra: Map<String, Value>,
}

pub(crate) struct Ending {
    pub calls: Vec<Call>,
    pub reasoning: String,
    pub finish: String,
    pub usage: Option<Counts>,
}

/// Reads the `data:` lines of one reply, as tolerant as `openai_compat.rs`.
#[derive(Default)]
pub(crate) struct ChatReader {
    calls: Vec<Call>,
    reasoning: String,
    finish: Option<String>,
    done: bool,
    usage: Option<Counts>,
}

impl ChatReader {
    pub(crate) fn line(&mut self, data: &str) -> Result<Vec<Piece>, String> {
        if data == "[DONE]" {
            self.done = true;
            return Ok(Vec::new());
        }
        let unreadable = || "the provider sent data the app could not read".to_string();
        let chunk: Value = serde_json::from_str(data).map_err(|_| unreadable())?;
        if !chunk.is_object() {
            return Err(unreadable());
        }
        if !chunk["error"].is_null() {
            let message = chunk["error"]["message"].as_str().unwrap_or("the provider reported an error during the reply");
            return Err(message.chars().take(200).collect());
        }
        if chunk["usage"].is_object() {
            self.usage = Some(chat_counts(&chunk["usage"]));
        }
        let choice = &chunk["choices"][0];
        if let Some(reason) = choice["finish_reason"].as_str() {
            self.finish = Some(reason.to_string());
        }
        let delta = &choice["delta"];
        let mut pieces = Vec::new();
        let thought = delta["reasoning_content"].as_str().or_else(|| delta["reasoning"].as_str());
        if let Some(text) = thought.filter(|t| !t.is_empty()) {
            self.reasoning.push_str(text);
            pieces.push(Piece::Reasoning(text.to_string()));
        }
        if let Some(text) = delta["content"].as_str().filter(|t| !t.is_empty()) {
            pieces.push(Piece::Text(text.to_string()));
        }
        for (position, item) in delta["tool_calls"].as_array().into_iter().flatten().enumerate() {
            self.call(position as u64, item);
        }
        Ok(pieces)
    }

    fn call(&mut self, position: u64, item: &Value) {
        let index = item["index"].as_u64().unwrap_or(position);
        let id = item["id"].as_str().unwrap_or("");
        // Without an index, two calls differ only by their id.
        let found = self
            .calls
            .iter()
            .rposition(|c| c.index == index)
            .filter(|&at| id.is_empty() || self.calls[at].id.is_empty() || self.calls[at].id == id);
        let at = found.unwrap_or_else(|| {
            self.calls.push(Call { index, ..Call::default() });
            self.calls.len() - 1
        });
        let call = &mut self.calls[at];
        if !id.is_empty() {
            call.id = id.to_string();
        }
        if let Some(name) = item["function"]["name"].as_str().filter(|n| !n.is_empty()) {
            call.name = name.to_string();
        }
        if let Some(arguments) = item["function"]["arguments"].as_str() {
            call.arguments.push_str(arguments);
        }
        for (key, value) in item.as_object().into_iter().flatten() {
            if !["index", "id", "type", "function"].contains(&key.as_str()) {
                call.extra.insert(key.clone(), value.clone());
            }
        }
    }

    /// `[DONE]` has come: nothing more will.
    pub(crate) fn done(&self) -> bool {
        self.done
    }

    pub(crate) fn usage(&self) -> Option<Counts> {
        self.usage
    }

    /// The whole reply's end, or `None` if the stream was cut off before it.
    pub(crate) fn end(self) -> Option<Ending> {
        if self.finish.is_none() && !self.done {
            return None;
        }
        let mut calls = self.calls;
        calls.retain(|c| !c.name.is_empty());
        for call in &mut calls {
            if call.id.is_empty() {
                call.id = random_id("call_");
            }
            // Some providers send "" for a call without arguments.
            if call.arguments.trim().is_empty() {
                call.arguments = "{}".to_string();
            }
        }
        Some(Ending {
            calls,
            reasoning: self.reasoning,
            finish: self.finish.unwrap_or_else(|| "stop".to_string()),
            usage: self.usage,
        })
    }
}

/// What a provider wants back with a tool call that neither Messages nor Responses
/// can carry, kept by the call's id for as long as the tab is open.
// ponytail: in memory only; an agent resumed in a new tab starts without it.
#[derive(Default)]
pub(crate) struct Memory(HashMap<String, (Map<String, Value>, Option<String>)>);

impl Memory {
    pub(crate) fn keep(&mut self, end: &Ending, host: Host) {
        let reasoning = (host == Host::DeepSeek && !end.reasoning.is_empty()).then_some(&end.reasoning);
        for call in &end.calls {
            if !call.extra.is_empty() || reasoning.is_some() {
                self.0.insert(call.id.clone(), (call.extra.clone(), reasoning.cloned()));
            }
        }
    }

    /// Puts it back on the assistant messages of a translated request.
    pub(crate) fn restore(&self, messages: &mut [Value]) {
        for message in messages.iter_mut().filter(|m| m["role"] == "assistant") {
            let mut reasoning = None;
            for call in message.get_mut("tool_calls").and_then(Value::as_array_mut).into_iter().flatten() {
                let Some((extra, thought)) = call["id"].as_str().and_then(|id| self.0.get(id)) else {
                    continue;
                };
                reasoning = thought.clone().or(reasoning);
                if let Some(call) = call.as_object_mut() {
                    call.extend(extra.clone());
                }
            }
            if let Some(reasoning) = reasoning {
                message["reasoning_content"] = Value::String(reasoning);
            }
        }
    }
}

/// Turns one Chat Completions reply into the caller's format. Each method returns
/// the events to send, each with its name in `type`.
pub(crate) trait Translator: Send {
    fn start(&mut self) -> Vec<Value>;
    fn piece(&mut self, piece: Piece) -> Vec<Value>;
    fn end(&mut self, end: Ending) -> Vec<Value>;
    fn fail(&mut self, message: &str) -> Vec<Value>;
    /// The whole reply, for a caller that didn't ask for a stream.
    fn result(&self) -> Value;
    /// What to send while the provider is quiet.
    fn keep_alive(&self) -> &'static str;
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    /// A recorded-style reply: reasoning, text, two calls in pieces, usage.
    pub(crate) const CHUNKS: &[&str] = &[
        r#"{"choices":[{"delta":{"role":"assistant","reasoning_content":"Look "}}]}"#,
        r#"{"choices":[{"delta":{"reasoning":"first. héllo 👋"}}]}"#,
        r#"{"choices":[{"delta":{"content":"On "}}]}"#,
        r#"{"choices":[{"delta":{"content":"it."}}]}"#,
        r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_a","type":"function","function":{"name":"Read","arguments":""},"extra_content":{"google":{"thought_signature":"sig"}}}]}}]}"#,
        r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"","function":{"name":"","arguments":"{\"path\":"}}]}}]}"#,
        r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"a.rs\"}"}}]}}]}"#,
        r#"{"choices":[{"delta":{"tool_calls":[{"index":1,"function":{"name":"List","arguments":""}}]}}]}"#,
        r#"{"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#,
        r#"{"choices":[],"usage":{"prompt_tokens":100,"completion_tokens":20,"prompt_tokens_details":{"cached_tokens":60},"completion_tokens_details":{"reasoning_tokens":5}}}"#,
        "[DONE]",
    ];

    fn read(lines: &[&str]) -> (Vec<Piece>, Option<Ending>) {
        let mut reader = ChatReader::default();
        let pieces = lines.iter().flat_map(|l| reader.line(l).unwrap()).collect();
        (pieces, reader.end())
    }

    #[test]
    fn reads_a_reply_with_reasoning_text_and_calls() {
        let (pieces, end) = read(CHUNKS);
        assert_eq!(
            pieces,
            [
                Piece::Reasoning("Look ".into()),
                Piece::Reasoning("first. héllo 👋".into()),
                Piece::Text("On ".into()),
                Piece::Text("it.".into()),
            ]
        );
        let end = end.unwrap();
        assert_eq!(end.finish, "tool_calls");
        assert_eq!(end.usage, Some(Counts { input: 100, cached: 60, output: 20, reasoning: 5 }));
        assert_eq!(end.calls.len(), 2);
        assert_eq!((end.calls[0].id.as_str(), end.calls[0].name.as_str()), ("call_a", "Read"));
        assert_eq!(end.calls[0].arguments, r#"{"path":"a.rs"}"#);
        assert_eq!(end.calls[0].extra["extra_content"]["google"]["thought_signature"], "sig");
        // No id ever came, and no arguments.
        assert!(end.calls[1].id.starts_with("call_") && end.calls[1].id.len() > 20);
        assert_eq!(end.calls[1].arguments, "{}");
    }

    #[test]
    fn calls_without_an_index_stay_apart_by_id() {
        let (_, end) = read(&[
            r#"{"choices":[{"delta":{"tool_calls":[{"id":"a","function":{"name":"one","arguments":"{}"}}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"id":"b","function":{"name":"two","arguments":"{}"}}]},"finish_reason":"tool_calls"}]}"#,
        ]);
        let calls = end.unwrap().calls;
        assert_eq!(calls.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["one", "two"]);
    }

    #[test]
    fn an_error_chunk_and_junk_are_errors_and_a_cut_reply_has_no_end() {
        let mut reader = ChatReader::default();
        assert_eq!(reader.line(r#"{"error":{"message":"gone"},"choices":[]}"#), Err("gone".into()));
        assert!(reader.line("<html>").is_err());
        assert!(read(&[r#"{"choices":[{"delta":{"content":"Hel"}}]}"#]).1.is_none());
        assert_eq!(read(&["[DONE]"]).1.unwrap().finish, "stop");
    }

    #[test]
    fn long_names_are_shortened_the_same_way_every_time() {
        assert_eq!(short_name("Read"), "Read");
        let long = "mcp__22dec799-2ca5-457d-aadf-58b8cd61d79c__get_code_connect_suggestions";
        assert_eq!(short_name(long).len(), 64);
        assert_eq!(short_name(long), short_name(long));
        assert_ne!(short_name(long), short_name(&format!("{long}x")));
    }

    #[test]
    fn gemini_schemas_lose_what_it_refuses_but_keep_property_names() {
        let mut schema = json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "type": "object",
            "propertyNames": {"type": "string"},
            "properties": {
                "format": {"type": "string", "format": "uri"},
                "$schema": {"type": "string", "format": "date-time"},
                "n": {"type": "integer", "exclusiveMinimum": 0, "exclusiveMaximum": 9},
                "e": {"type": "string", "format": "enum", "default": {"format": "keep"}},
                "list": {"type": "array", "items": {"type": "string", "format": "email"}},
            },
            "anyOf": [{"exclusiveMinimum": 1}],
        });
        clean_schema(&mut schema);
        assert_eq!(
            schema,
            json!({
                "type": "object",
                "properties": {
                    "format": {"type": "string"},
                    "$schema": {"type": "string", "format": "date-time"},
                    "n": {"type": "integer"},
                    "e": {"type": "string", "format": "enum", "default": {"format": "keep"}},
                    "list": {"type": "array", "items": {"type": "string"}},
                },
                "anyOf": [{}],
            })
        );
    }
}
