//! Anthropic Messages ⇄ Chat Completions, for Claude Code on providers without Messages.

use super::chat::{
    chat_body, content, function, push_tool_images, random_id, refusal, short_name, Ending,
    Memory, Piece, Translator,
};
use super::Host;
use crate::gateway::openai_compat::image_part;
use crate::gateway::ImageInput;
use serde_json::{json, Value};
use std::collections::HashMap;

/// Shortened tool names, back to the caller's.
pub(crate) type Names = HashMap<String, String>;

fn text_of<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or("")
}

/// A content field that is a string or a list of blocks, as blocks.
fn blocks(content: &Value) -> Vec<Value> {
    match content {
        Value::String(text) => vec![json!({ "type": "text", "text": text })],
        Value::Array(blocks) => blocks.clone(),
        _ => Vec::new(),
    }
}

/// A text or image block as a Chat Completions part.
fn part(block: &Value) -> Option<Value> {
    match text_of(block, "type") {
        "text" => Some(json!({ "type": "text", "text": text_of(block, "text") })),
        "image" => {
            let source = &block["source"];
            Some(match source["url"].as_str() {
                Some(url) => json!({ "type": "image_url", "image_url": { "url": url } }),
                None => image_part(&ImageInput {
                    mime: text_of(source, "media_type").to_string(),
                    data_base64: text_of(source, "data").to_string(),
                }),
            })
        }
        "document" => Some(json!({ "type": "text", "text": "(A document was attached. This model can't receive it.)" })),
        _ => None,
    }
}

fn user_turn(turn: &[Value], messages: &mut Vec<Value>) {
    let mut images = Vec::new();
    let mut rest = Vec::new();
    for block in turn {
        if block["type"] != "tool_result" {
            rest.extend(part(block));
            continue;
        }
        let mut text = Vec::new();
        for inner in blocks(&block["content"]).iter().filter_map(part) {
            match inner["text"].as_str() {
                Some(t) => text.push(t.to_string()),
                None => images.push(inner),
            }
        }
        let mut text = text.join("\n");
        if block["is_error"] == true {
            text = format!("Error: {text}");
        }
        messages.push(json!({ "role": "tool", "tool_call_id": block["tool_use_id"], "content": text }));
    }
    push_tool_images(messages, &mut images);
    if !rest.is_empty() {
        messages.push(json!({ "role": "user", "content": content(rest) }));
    }
}

fn assistant_turn(turn: &[Value], messages: &mut Vec<Value>) {
    let text: String = turn.iter().filter(|b| b["type"] == "text").map(|b| text_of(b, "text")).collect();
    let calls: Vec<Value> = turn
        .iter()
        .filter(|b| b["type"] == "tool_use")
        .map(|b| {
            let arguments = b["input"].to_string();
            json!({ "id": b["id"], "type": "function",
                    "function": { "name": short_name(text_of(b, "name")), "arguments": arguments } })
        })
        .collect();
    // A turn of thinking alone has nothing to send.
    if text.is_empty() && calls.is_empty() {
        return;
    }
    let mut message = json!({ "role": "assistant", "content": if text.is_empty() { Value::Null } else { json!(text) } });
    if !calls.is_empty() {
        message["tool_calls"] = Value::Array(calls);
    }
    messages.push(message);
}

/// The Chat Completions request for a Messages request.
pub(crate) fn request(body: &Value, host: Host, memory: &Memory, cache_key: &str) -> (Value, Names) {
    let mut messages = Vec::new();
    let system: Vec<Value> = blocks(&body["system"]).iter().filter_map(part).collect();
    if !system.is_empty() {
        messages.push(json!({ "role": "system", "content": content(system) }));
    }
    for message in body["messages"].as_array().into_iter().flatten() {
        let turn = blocks(&message["content"]);
        match text_of(message, "role") {
            "assistant" => assistant_turn(&turn, &mut messages),
            "system" => {
                let parts = turn.iter().filter_map(part).collect();
                messages.push(json!({ "role": "user", "content": content(parts) }));
            }
            _ => user_turn(&turn, &mut messages),
        }
    }
    memory.restore(&mut messages);

    let mut names = Names::new();
    let mut tools = Vec::new();
    for tool in body["tools"].as_array().into_iter().flatten() {
        // A server tool (web search) has no schema: only Anthropic can run it.
        if tool["input_schema"].is_null() {
            continue;
        }
        let name = text_of(tool, "name");
        let short = short_name(name);
        if short != name {
            names.insert(short.clone(), name.to_string());
        }
        tools.push(function(&short, text_of(tool, "description"), tool["input_schema"].clone(), host));
    }
    let choice = match text_of(&body["tool_choice"], "type") {
        "auto" => Some(json!("auto")),
        "any" => Some(json!("required")),
        "none" => Some(json!("none")),
        "tool" => Some(json!({ "type": "function",
            "function": { "name": short_name(text_of(&body["tool_choice"], "name")) } })),
        _ => None,
    };

    let mut out = chat_body(&body["model"], messages, tools, choice);
    // OpenAI's reasoning models refuse `stop`. `temperature` is never sent on: they
    // refuse that too, and agents set it for Claude.
    if host != Host::OpenAi && body["stop_sequences"].as_array().is_some_and(|s| !s.is_empty()) {
        out["stop"] = body["stop_sequences"].clone();
    }
    if host == Host::OpenAi {
        out["prompt_cache_key"] = json!(cache_key);
    }
    (out, names)
}

/// Anthropic's error shape.
pub(crate) fn error(status: u16, body: &str) -> Value {
    let (too_long, detail) = refusal(status, body);
    let kind = match status {
        400 => "invalid_request_error",
        401 => "authentication_error",
        403 => "permission_error",
        404 => "not_found_error",
        413 => "request_too_large",
        429 => "rate_limit_error",
        529 => "overloaded_error",
        _ => "api_error",
    };
    // Claude Code compacts the conversation when it reads these words.
    let message = if too_long { format!("prompt is too long: {detail}") } else { detail };
    json!({ "type": "error", "error": { "type": kind, "message": message } })
}

/// A Messages reply, built as its events go out.
pub(crate) struct Reply {
    id: String,
    model: String,
    names: Names,
    content: Vec<Value>,
    /// The last block of `content` is still being written.
    open: bool,
    stop_reason: Value,
    usage: Value,
}

impl Reply {
    pub(crate) fn new(model: &str, names: Names) -> Self {
        Self {
            id: random_id("msg_"),
            model: model.to_string(),
            names,
            content: Vec::new(),
            open: false,
            stop_reason: Value::Null,
            usage: json!({ "input_tokens": 0, "output_tokens": 0 }),
        }
    }

    fn close(&mut self, events: &mut Vec<Value>) {
        if std::mem::take(&mut self.open) {
            events.push(json!({ "type": "content_block_stop", "index": self.content.len() - 1 }));
        }
    }

    fn open(&mut self, block: Value, events: &mut Vec<Value>) {
        self.close(events);
        events.push(json!({ "type": "content_block_start", "index": self.content.len(), "content_block": block }));
        self.content.push(block);
        self.open = true;
    }
}

impl Translator for Reply {
    fn start(&mut self) -> Vec<Value> {
        vec![json!({ "type": "message_start", "message": self.result() })]
    }

    fn piece(&mut self, piece: Piece) -> Vec<Value> {
        let (kind, text) = match piece {
            Piece::Text(text) => ("text", text),
            Piece::Reasoning(text) => ("thinking", text),
        };
        let mut events = Vec::new();
        if !self.open || self.content.last().is_none_or(|b| b["type"] != kind) {
            let mut block = json!({ "type": kind });
            block[kind] = json!("");
            // An empty signature: there is no Anthropic to check it.
            if kind == "thinking" {
                block["signature"] = json!("");
            }
            self.open(block, &mut events);
        }
        let index = self.content.len() - 1;
        if let Some(Value::String(so_far)) = self.content[index].get_mut(kind) {
            so_far.push_str(&text);
        }
        let mut delta = json!({ "type": format!("{kind}_delta") });
        delta[kind] = json!(text);
        events.push(json!({ "type": "content_block_delta", "index": index, "delta": delta }));
        events
    }

    fn end(&mut self, end: Ending) -> Vec<Value> {
        let mut events = Vec::new();
        self.close(&mut events);
        let cut = end.finish == "length";
        let mut called = false;
        for call in end.calls {
            let input = serde_json::from_str::<Value>(&call.arguments).ok().filter(Value::is_object);
            // Half a call, cut off by the length limit, must not be run.
            if cut && input.is_none() {
                continue;
            }
            called = true;
            let name = self.names.get(&call.name).unwrap_or(&call.name).clone();
            let index = self.content.len();
            self.open(json!({ "type": "tool_use", "id": call.id, "name": name, "input": {} }), &mut events);
            events.push(json!({ "type": "content_block_delta", "index": index,
                "delta": { "type": "input_json_delta", "partial_json": call.arguments } }));
            self.content[index]["input"] = input.unwrap_or_else(|| json!({}));
            self.close(&mut events);
        }
        self.stop_reason = json!(if cut { "max_tokens" } else if called { "tool_use" } else { "end_turn" });
        let used = end.usage.unwrap_or_default();
        self.usage = json!({
            "input_tokens": used.input.saturating_sub(used.cached),
            "cache_read_input_tokens": used.cached,
            "cache_creation_input_tokens": 0,
            "output_tokens": used.output,
        });
        events.push(json!({ "type": "message_delta",
            "delta": { "stop_reason": self.stop_reason, "stop_sequence": null }, "usage": self.usage }));
        events.push(json!({ "type": "message_stop" }));
        events
    }

    fn fail(&mut self, message: &str) -> Vec<Value> {
        // As a 400 would, the words decide whether this was a long prompt.
        vec![error(if refusal(400, message).0 { 400 } else { 500 }, message)]
    }

    fn result(&self) -> Value {
        json!({
            "id": self.id, "type": "message", "role": "assistant", "model": self.model,
            "content": self.content, "stop_reason": self.stop_reason, "stop_sequence": null,
            "usage": self.usage,
        })
    }

    fn keep_alive(&self) -> &'static str {
        "event: ping\ndata: {\"type\":\"ping\"}\n\n"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::relay::chat::tests::CHUNKS;
    use crate::relay::chat::ChatReader;
    use serde_json::json;

    fn translate(body: Value, host: Host) -> Value {
        request(&body, host, &Memory::default(), "cache-1").0
    }

    #[test]
    fn a_tool_round_trip_becomes_chat_messages() {
        let out = translate(
            json!({
                "model": "m",
                "max_tokens": 32000,
                "thinking": {"type": "adaptive"},
                "output_config": {"effort": "high"},
                "metadata": {"user_id": "u"},
                "stream": true,
                "temperature": 1,
                "stop_sequences": ["END"],
                "system": [{"type":"text","text":"One","cache_control":{"type":"ephemeral"}},{"type":"text","text":"Two"}],
                "messages": [
                    {"role":"user","content":[{"type":"text","text":"Read it"},{"type":"image","source":{"type":"base64","media_type":"image/png","data":"AAA="}}]},
                    {"role":"system","content":"Note"},
                    {"role":"assistant","content":[{"type":"thinking","thinking":"hm","signature":"s"},{"type":"text","text":"Sure"},{"type":"tool_use","id":"t1","name":"Read","input":{"path":"a"}},{"type":"tool_use","id":"t2","name":"Read","input":{}}]},
                    {"role":"user","content":[
                        {"type":"tool_result","tool_use_id":"t1","content":[{"type":"text","text":"ok"},{"type":"image","source":{"type":"base64","media_type":"image/jpeg","data":"BBB="}}]},
                        {"type":"tool_result","tool_use_id":"t2","content":"nope","is_error":true},
                        {"type":"text","text":"Go on"}
                    ]},
                ],
                "tools": [
                    {"name":"Read","description":"Reads","input_schema":{"type":"object","properties":{}}},
                    {"type":"web_search_20250305","name":"web_search"}
                ],
                "tool_choice": {"type":"any"},
            }),
            Host::Other,
        );
        assert_eq!(
            out,
            json!({
                "model": "m",
                "messages": [
                    {"role":"system","content":"One\n\nTwo"},
                    {"role":"user","content":[{"type":"text","text":"Read it"},{"type":"image_url","image_url":{"url":"data:image/png;base64,AAA="}}]},
                    {"role":"user","content":"Note"},
                    {"role":"assistant","content":"Sure","tool_calls":[
                        {"id":"t1","type":"function","function":{"name":"Read","arguments":"{\"path\":\"a\"}"}},
                        {"id":"t2","type":"function","function":{"name":"Read","arguments":"{}"}}
                    ]},
                    {"role":"tool","tool_call_id":"t1","content":"ok"},
                    {"role":"tool","tool_call_id":"t2","content":"Error: nope"},
                    {"role":"user","content":[{"type":"text","text":crate::gateway::TOOL_IMAGES_NOTE},{"type":"image_url","image_url":{"url":"data:image/jpeg;base64,BBB="}}]},
                    {"role":"user","content":"Go on"},
                ],
                "tools": [{"type":"function","function":{"name":"Read","description":"Reads","parameters":{"type":"object","properties":{}}}}],
                "tool_choice": "required",
                "stream": true,
                "stream_options": {"include_usage": true},
                "stop": ["END"],
            })
        );
    }

    #[test]
    fn hosts_change_the_cache_key_and_schemas() {
        let body = json!({"model":"m","messages":[{"role":"user","content":"hi"}],
            "tools":[{"name":"T","input_schema":{"$schema":"x","type":"object"}}],
            "tool_choice":{"type":"tool","name":"T"}});
        let openai = translate(body.clone(), Host::OpenAi);
        assert_eq!(openai["prompt_cache_key"], "cache-1");
        assert_eq!(openai["tools"][0]["function"]["parameters"]["$schema"], "x");
        assert_eq!(openai["tool_choice"], json!({"type":"function","function":{"name":"T"}}));
        let gemini = translate(body, Host::Gemini);
        assert!(gemini.get("prompt_cache_key").is_none());
        assert_eq!(gemini["tools"][0]["function"]["parameters"], json!({"type":"object"}));
    }

    #[test]
    fn long_tool_names_are_shortened_and_mapped_back() {
        let long = "mcp__22dec799-2ca5-457d-aadf-58b8cd61d79c__get_code_connect_suggestions";
        let (out, names) = request(
            &json!({"model":"m","messages":[],"tools":[{"name":long,"input_schema":{}}]}),
            Host::OpenAi,
            &Memory::default(),
            "c",
        );
        let short = out["tools"][0]["function"]["name"].as_str().unwrap();
        assert_eq!(short.len(), 64);
        assert_eq!(names[short], long);
    }

    fn reply(lines: &[&str]) -> (Vec<Value>, Value) {
        let mut reader = ChatReader::default();
        let mut reply = Reply::new("m", Names::new());
        let mut events = reply.start();
        for line in lines {
            for piece in reader.line(line).unwrap() {
                events.extend(reply.piece(piece));
            }
        }
        events.extend(reply.end(reader.end().unwrap()));
        (events, reply.result())
    }

    #[test]
    fn a_reply_is_a_correct_event_sequence() {
        let (events, message) = reply(CHUNKS);
        let shape: Vec<String> = events
            .iter()
            .map(|e| {
                let kind = e["delta"]["type"].as_str().or(e["content_block"]["type"].as_str());
                format!("{} {} {}", e["type"].as_str().unwrap(), e["index"], kind.unwrap_or(""))
            })
            .collect();
        assert_eq!(
            shape,
            [
                "message_start null ",
                "content_block_start 0 thinking",
                "content_block_delta 0 thinking_delta",
                "content_block_delta 0 thinking_delta",
                "content_block_stop 0 ",
                "content_block_start 1 text",
                "content_block_delta 1 text_delta",
                "content_block_delta 1 text_delta",
                "content_block_stop 1 ",
                "content_block_start 2 tool_use",
                "content_block_delta 2 input_json_delta",
                "content_block_stop 2 ",
                "content_block_start 3 tool_use",
                "content_block_delta 3 input_json_delta",
                "content_block_stop 3 ",
                "message_delta null ",
                "message_stop null ",
            ]
        );
        let delta = &events[events.len() - 2];
        assert_eq!(delta["delta"]["stop_reason"], "tool_use");
        assert_eq!(
            delta["usage"],
            json!({"input_tokens":40,"cache_read_input_tokens":60,"cache_creation_input_tokens":0,"output_tokens":20})
        );
        assert_eq!(message["stop_reason"], "tool_use");
        assert_eq!(message["usage"], delta["usage"]);
        assert_eq!(message["content"][0], json!({"type":"thinking","thinking":"Look first. héllo 👋","signature":""}));
        assert_eq!(message["content"][1], json!({"type":"text","text":"On it."}));
        assert_eq!(message["content"][2], json!({"type":"tool_use","id":"call_a","name":"Read","input":{"path":"a.rs"}}));
    }

    #[test]
    fn a_reply_cut_by_length_drops_the_half_written_call() {
        let (events, message) = reply(&[
            r#"{"choices":[{"delta":{"content":"a"}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c","function":{"name":"W","arguments":"{\"x\":"}}]},"finish_reason":"length"}]}"#,
        ]);
        assert_eq!(message["stop_reason"], "max_tokens");
        assert_eq!(message["content"].as_array().unwrap().len(), 1);
        assert!(!events.iter().any(|e| e["content_block"]["type"] == "tool_use"));
    }

    #[test]
    fn errors_have_anthropics_shape_and_a_long_prompt_says_so() {
        assert_eq!(
            error(429, r#"{"error":{"message":"slow down"}}"#),
            json!({"type":"error","error":{"type":"rate_limit_error","message":"slow down"}})
        );
        assert_eq!(
            error(400, r#"{"error":{"message":"maximum context length is 8k","code":"context_length_exceeded"}}"#)["error"]["message"],
            "prompt is too long: maximum context length is 8k"
        );
    }
}
