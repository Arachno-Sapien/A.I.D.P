//! OpenAI Responses ⇄ Chat Completions, for Codex on providers without Responses.

use super::chat::{
    chat_body, content, function, push_tool_images, random_id, refusal, short_name, Ending,
    Memory, Piece, Translator,
};
use super::Host;
use serde_json::{json, Value};
use std::collections::HashMap;

/// What a function sent to Chat Completions was in the caller's request.
pub(crate) struct ToolName {
    namespace: Option<String>,
    name: String,
    /// A freeform tool: its one argument is the text itself.
    custom: bool,
}

pub(crate) type Tools = HashMap<String, ToolName>;

fn text_of<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or("")
}

/// The name a call has in Chat Completions.
fn chat_name(item: &Value) -> String {
    match item["namespace"].as_str() {
        Some(namespace) => short_name(&format!("{namespace}__{}", text_of(item, "name"))),
        None => short_name(text_of(item, "name")),
    }
}

/// A message's content or a call's output, as Chat Completions parts.
fn parts(content: &Value) -> Vec<Value> {
    match content {
        Value::String(text) => vec![json!({ "type": "text", "text": text })],
        Value::Array(list) => list
            .iter()
            .filter_map(|p| match text_of(p, "type") {
                "input_text" | "output_text" | "text" => Some(json!({ "type": "text", "text": text_of(p, "text") })),
                "input_image" => p["image_url"]
                    .as_str()
                    .map(|url| json!({ "type": "image_url", "image_url": { "url": url } })),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Calls in a row, and text just before them, are one assistant message.
fn push_call(messages: &mut Vec<Value>, item: &Value, arguments: String) {
    let call = json!({ "id": item["call_id"], "type": "function",
        "function": { "name": chat_name(item), "arguments": arguments } });
    if messages.last().is_none_or(|m| m["role"] != "assistant") {
        messages.push(json!({ "role": "assistant", "content": null }));
    }
    if let Some(last) = messages.last_mut() {
        match last.get_mut("tool_calls").and_then(Value::as_array_mut) {
            Some(calls) => calls.push(call),
            None => last["tool_calls"] = json!([call]),
        }
    }
}

fn push_system(messages: &mut Vec<Value>, text: &str) {
    if let Some(last) = messages.last_mut().filter(|m| m["role"] == "system") {
        let joined = format!("{}\n\n{text}", text_of(last, "content"));
        last["content"] = json!(joined);
    } else {
        messages.push(json!({ "role": "system", "content": text }));
    }
}

fn messages_of(body: &Value) -> Vec<Value> {
    let mut messages = Vec::new();
    if let Some(text) = body["instructions"].as_str().filter(|t| !t.is_empty()) {
        push_system(&mut messages, text);
    }
    if let Some(text) = body["input"].as_str() {
        messages.push(json!({ "role": "user", "content": text }));
    }
    let mut images = Vec::new();
    for item in body["input"].as_array().into_iter().flatten() {
        let kind = item["type"].as_str().unwrap_or("message");
        if !kind.ends_with("_call_output") {
            push_tool_images(&mut messages, &mut images);
        }
        match kind {
            "message" => {
                let parts = parts(&item["content"]);
                if parts.is_empty() {
                    continue;
                }
                match text_of(item, "role") {
                    "developer" | "system" => {
                        let texts: Vec<&str> = parts.iter().filter_map(|p| p["text"].as_str()).collect();
                        push_system(&mut messages, &texts.join("\n\n"));
                    }
                    role => messages.push(json!({ "role": role, "content": content(parts) })),
                }
            }
            "function_call" => push_call(&mut messages, item, text_of(item, "arguments").to_string()),
            "custom_tool_call" => {
                push_call(&mut messages, item, json!({ "input": item["input"] }).to_string())
            }
            "function_call_output" | "custom_tool_call_output" => {
                let mut text = Vec::new();
                for part in parts(&item["output"]) {
                    match part["text"].as_str() {
                        Some(t) => text.push(t.to_string()),
                        None => images.push(part),
                    }
                }
                messages.push(json!({ "role": "tool", "tool_call_id": item["call_id"], "content": text.join("\n") }));
            }
            // Reasoning, and what only OpenAI can run.
            _ => {}
        }
    }
    push_tool_images(&mut messages, &mut images);
    messages
}

/// One `function` or `custom` tool, under its namespace if it is in one.
fn add_tool(tool: &Value, namespace: Option<&str>, host: Host, out: &mut Vec<Value>, names: &mut Tools) {
    let custom = tool["type"] == "custom";
    if !custom && tool["type"] != "function" {
        return;
    }
    let name = text_of(tool, "name");
    let short = chat_name(&json!({ "name": name, "namespace": namespace }));
    let mut description = text_of(tool, "description").to_string();
    let schema = if custom {
        // The model can only follow the grammar if it sees it.
        if let Some(grammar) = tool["format"]["definition"].as_str() {
            description = format!("{description}\n\nThe input must follow this grammar:\n{grammar}");
        }
        json!({ "type": "object", "properties": { "input": { "type": "string" } }, "required": ["input"] })
    } else {
        tool["parameters"].clone()
    };
    out.push(function(&short, &description, schema, host));
    let namespace = namespace.map(str::to_string);
    names.insert(short, ToolName { namespace, name: name.to_string(), custom });
}

/// The Chat Completions request for a Responses request.
pub(crate) fn request(body: &Value, host: Host, memory: &Memory) -> (Value, Tools) {
    let mut messages = messages_of(body);
    memory.restore(&mut messages);

    let mut names = Tools::new();
    let mut tools = Vec::new();
    for tool in body["tools"].as_array().into_iter().flatten() {
        if tool["type"] == "namespace" {
            for member in tool["tools"].as_array().into_iter().flatten() {
                add_tool(member, tool["name"].as_str(), host, &mut tools, &mut names);
            }
        } else {
            add_tool(tool, None, host, &mut tools, &mut names);
        }
    }
    let choice = match &body["tool_choice"] {
        Value::String(choice) => Some(json!(choice)),
        Value::Object(_) => Some(json!({ "type": "function",
            "function": { "name": chat_name(&body["tool_choice"]) } })),
        _ => None,
    };

    let with_tools = !tools.is_empty();
    let mut out = chat_body(&body["model"], messages, tools, choice);
    if with_tools && !body["parallel_tool_calls"].is_null() {
        out["parallel_tool_calls"] = body["parallel_tool_calls"].clone();
    }
    (out, names)
}

/// OpenAI's error shape, which Chat Completions callers get too.
pub(crate) fn error(status: u16, body: &str) -> Value {
    let (too_long, message) = refusal(status, body);
    let kind = match status {
        429 => "rate_limit_error",
        500.. => "server_error",
        _ => "invalid_request_error",
    };
    let code = too_long.then_some("context_length_exceeded");
    json!({ "error": { "message": message, "type": kind, "code": code } })
}

/// A Responses reply, built as its events go out.
pub(crate) struct Reply {
    id: String,
    model: String,
    tools: Tools,
    output: Vec<Value>,
    /// The item being written: "message" or "reasoning", its id and its text so far.
    open: Option<(&'static str, String, String)>,
    sequence: u64,
    status: &'static str,
    usage: Value,
    detail: Option<(&'static str, Value)>,
}

fn item(kind: &str, id: &str, text: Option<&str>) -> Value {
    if kind == "reasoning" {
        let summary: Vec<Value> = text.into_iter().map(|t| json!({ "type": "summary_text", "text": t })).collect();
        json!({ "type": "reasoning", "id": id, "summary": summary })
    } else {
        let content: Vec<Value> =
            text.into_iter().map(|t| json!({ "type": "output_text", "text": t, "annotations": [] })).collect();
        let status = if text.is_some() { "completed" } else { "in_progress" };
        json!({ "type": "message", "id": id, "role": "assistant", "status": status, "content": content })
    }
}

impl Reply {
    pub(crate) fn new(model: &str, tools: Tools) -> Self {
        Self {
            id: random_id("resp_"),
            model: model.to_string(),
            tools,
            output: Vec::new(),
            open: None,
            sequence: 0,
            status: "in_progress",
            usage: Value::Null,
            detail: None,
        }
    }

    fn event(&mut self, kind: &str, mut fields: Value) -> Value {
        fields["type"] = json!(kind);
        fields["sequence_number"] = json!(self.sequence);
        self.sequence += 1;
        fields
    }

    fn close(&mut self, events: &mut Vec<Value>) {
        if let Some((kind, id, text)) = self.open.take() {
            let done = item(kind, &id, Some(&text));
            let index = self.output.len();
            events.push(self.event("response.output_item.done", json!({ "output_index": index, "item": done })));
            self.output.push(done);
        }
    }

    fn last(&mut self, kind: &str) -> Vec<Value> {
        let response = self.result();
        vec![self.event(kind, json!({ "response": response }))]
    }
}

impl Translator for Reply {
    fn start(&mut self) -> Vec<Value> {
        self.last("response.created")
    }

    fn piece(&mut self, piece: Piece) -> Vec<Value> {
        let (kind, delta) = match piece {
            Piece::Text(text) => ("message", text),
            Piece::Reasoning(text) => ("reasoning", text),
        };
        let mut events = Vec::new();
        if self.open.as_ref().is_none_or(|(open, _, _)| *open != kind) {
            self.close(&mut events);
            let id = random_id(if kind == "message" { "msg_" } else { "rs_" });
            let index = self.output.len();
            let added = item(kind, &id, None);
            events.push(self.event("response.output_item.added", json!({ "output_index": index, "item": added })));
            if kind == "reasoning" {
                events.push(self.event(
                    "response.reasoning_summary_part.added",
                    json!({ "item_id": id, "output_index": index, "summary_index": 0,
                            "part": { "type": "summary_text", "text": "" } }),
                ));
            }
            self.open = Some((kind, id, String::new()));
        }
        let index = self.output.len();
        let Some((_, id, text)) = &mut self.open else {
            return events;
        };
        text.push_str(&delta);
        let fields = json!({ "item_id": id, "output_index": index, "delta": delta });
        events.push(if kind == "message" {
            let mut fields = fields;
            fields["content_index"] = json!(0);
            self.event("response.output_text.delta", fields)
        } else {
            let mut fields = fields;
            fields["summary_index"] = json!(0);
            self.event("response.reasoning_summary_text.delta", fields)
        });
        events
    }

    fn end(&mut self, end: Ending) -> Vec<Value> {
        let mut events = Vec::new();
        self.close(&mut events);
        let incomplete = match end.finish.as_str() {
            "length" => Some("max_output_tokens"),
            "content_filter" => Some("content_filter"),
            _ => None,
        };
        // Codex would run a call cut off by the length limit, so none is sent.
        for call in end.calls.into_iter().filter(|_| incomplete.is_none()) {
            let tool = self.tools.get(&call.name);
            let name = tool.map_or(call.name.as_str(), |t| &t.name).to_string();
            let done = if tool.is_some_and(|t| t.custom) {
                let input = serde_json::from_str::<Value>(&call.arguments)
                    .ok()
                    .and_then(|v| v["input"].as_str().map(str::to_string))
                    .unwrap_or(call.arguments);
                json!({ "type": "custom_tool_call", "id": random_id("ctc_"), "status": "completed",
                        "call_id": call.id, "name": name, "input": input })
            } else {
                let mut done = json!({ "type": "function_call", "id": random_id("fc_"), "status": "completed",
                    "call_id": call.id, "name": name, "arguments": call.arguments });
                if let Some(namespace) = tool.and_then(|t| t.namespace.as_deref()) {
                    done["namespace"] = json!(namespace);
                }
                done
            };
            let index = self.output.len();
            events.push(self.event("response.output_item.done", json!({ "output_index": index, "item": done })));
            self.output.push(done);
        }
        let used = end.usage.unwrap_or_default();
        self.usage = json!({
            "input_tokens": used.input,
            "input_tokens_details": { "cached_tokens": used.cached },
            "output_tokens": used.output,
            "output_tokens_details": { "reasoning_tokens": used.reasoning },
            "total_tokens": used.input + used.output,
        });
        match incomplete {
            Some(reason) => {
                self.status = "incomplete";
                self.detail = Some(("incomplete_details", json!({ "reason": reason })));
                events.extend(self.last("response.incomplete"));
            }
            None => {
                self.status = "completed";
                events.extend(self.last("response.completed"));
            }
        }
        events
    }

    fn fail(&mut self, message: &str) -> Vec<Value> {
        let too_long = refusal(400, message).0;
        let code = if too_long { "context_length_exceeded" } else { "server_error" };
        self.status = "failed";
        self.detail = Some(("error", json!({ "code": code, "message": message })));
        self.last("response.failed")
    }

    fn result(&self) -> Value {
        let mut response = json!({ "id": self.id, "object": "response", "status": self.status,
            "model": self.model, "output": self.output });
        if !self.usage.is_null() {
            response["usage"] = self.usage.clone();
        }
        if let Some((key, value)) = &self.detail {
            response[*key] = value.clone();
        }
        response
    }

    fn keep_alive(&self) -> &'static str {
        ": keep-alive\n\n"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::relay::chat::tests::CHUNKS;
    use crate::relay::chat::ChatReader;
    use serde_json::json;

    fn body() -> Value {
        json!({
            "model": "m",
            "stream": true,
            "instructions": "Be brief",
            "input": [
                {"type":"message","role":"developer","content":[{"type":"input_text","text":"Dev"}]},
                {"type":"message","role":"user","content":[{"type":"input_text","text":"Look"},{"type":"input_image","image_url":"data:image/png;base64,AAA="}]},
                {"type":"reasoning","summary":[],"encrypted_content":"x"},
                {"type":"message","role":"assistant","content":[{"type":"output_text","text":"Sure"}]},
                {"type":"function_call","name":"run","arguments":"{\"c\":1}","call_id":"c1"},
                {"type":"function_call","name":"spawn","namespace":"multi","arguments":"{}","call_id":"c2"},
                {"type":"custom_tool_call","name":"apply_patch","input":"*** patch","call_id":"c3"},
                {"type":"function_call_output","call_id":"c1","output":"done"},
                {"type":"function_call_output","call_id":"c2","output":[{"type":"input_text","text":"see"},{"type":"input_image","image_url":"data:image/png;base64,BBB="}]},
                {"type":"custom_tool_call_output","call_id":"c3","output":"patched"},
                {"type":"web_search_call","status":"completed"},
                {"type":"message","role":"user","content":[{"type":"input_text","text":"Next"}]}
            ],
            "tools": [
                {"type":"function","name":"run","description":"Runs","strict":false,"parameters":{"type":"object"}},
                {"type":"namespace","name":"multi","description":"d","tools":[{"type":"function","name":"spawn","description":"S","parameters":{"type":"object"}}]},
                {"type":"custom","name":"apply_patch","description":"Patch","format":{"type":"grammar","syntax":"lark","definition":"start: x"}},
                {"type":"web_search","external_web_access":false}
            ],
            "tool_choice": "auto",
            "parallel_tool_calls": true,
            "client_metadata": {"session_id":"s"},
        })
    }

    #[test]
    fn a_codex_request_becomes_chat_messages() {
        let (out, _) = request(&body(), Host::Other, &Memory::default());
        assert_eq!(
            out["messages"],
            json!([
                {"role":"system","content":"Be brief\n\nDev"},
                {"role":"user","content":[{"type":"text","text":"Look"},{"type":"image_url","image_url":{"url":"data:image/png;base64,AAA="}}]},
                {"role":"assistant","content":"Sure","tool_calls":[
                    {"id":"c1","type":"function","function":{"name":"run","arguments":"{\"c\":1}"}},
                    {"id":"c2","type":"function","function":{"name":"multi__spawn","arguments":"{}"}},
                    {"id":"c3","type":"function","function":{"name":"apply_patch","arguments":"{\"input\":\"*** patch\"}"}}
                ]},
                {"role":"tool","tool_call_id":"c1","content":"done"},
                {"role":"tool","tool_call_id":"c2","content":"see"},
                {"role":"tool","tool_call_id":"c3","content":"patched"},
                {"role":"user","content":[{"type":"text","text":crate::gateway::TOOL_IMAGES_NOTE},{"type":"image_url","image_url":{"url":"data:image/png;base64,BBB="}}]},
                {"role":"user","content":"Next"}
            ])
        );
        let names: Vec<&str> = out["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["function"]["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["run", "multi__spawn", "apply_patch"]);
        assert_eq!(out["tools"][2]["function"]["parameters"]["required"], json!(["input"]));
        assert!(out["tools"][2]["function"]["description"].as_str().unwrap().contains("start: x"));
        assert_eq!(out["tool_choice"], "auto");
        assert_eq!(out["parallel_tool_calls"], true);
        assert_eq!(out["stream_options"], json!({"include_usage": true}));
        assert!(out.get("client_metadata").is_none() && out.get("prompt_cache_key").is_none());
    }

    #[test]
    fn a_reply_is_what_codex_reads_with_names_mapped_back() {
        let (_, tools) = request(&body(), Host::Other, &Memory::default());
        let lines = [
            CHUNKS[0],
            CHUNKS[2],
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"a","function":{"name":"multi__spawn","arguments":"{}"}},{"index":1,"id":"b","function":{"name":"apply_patch","arguments":"{\"input\":\"*** p\"}"}}]},"finish_reason":"tool_calls"}]}"#,
            CHUNKS[9],
        ];
        let mut reader = ChatReader::default();
        let mut reply = Reply::new("m", tools);
        let mut events = reply.start();
        for line in lines {
            for piece in reader.line(line).unwrap() {
                events.extend(reply.piece(piece));
            }
        }
        events.extend(reply.end(reader.end().unwrap()));
        let kinds: Vec<&str> = events.iter().map(|e| e["type"].as_str().unwrap()).collect();
        assert_eq!(
            kinds,
            [
                "response.created",
                "response.output_item.added",
                "response.reasoning_summary_part.added",
                "response.reasoning_summary_text.delta",
                "response.output_item.done",
                "response.output_item.added",
                "response.output_text.delta",
                "response.output_item.done",
                "response.output_item.done",
                "response.output_item.done",
                "response.completed",
            ]
        );
        assert_eq!(events[7]["item"]["content"], json!([{"type":"output_text","text":"On ","annotations":[]}]));
        let call = &events[8]["item"];
        assert_eq!((&call["type"], &call["name"], &call["namespace"], &call["call_id"]), (&json!("function_call"), &json!("spawn"), &json!("multi"), &json!("a")));
        assert_eq!(call["arguments"], "{}");
        let custom = &events[9]["item"];
        assert_eq!((&custom["type"], &custom["name"], &custom["input"]), (&json!("custom_tool_call"), &json!("apply_patch"), &json!("*** p")));
        let done = &events[10]["response"];
        assert!(done["id"].as_str().unwrap().starts_with("resp_"));
        assert_eq!(
            done["usage"],
            json!({"input_tokens":100,"input_tokens_details":{"cached_tokens":60},"output_tokens":20,"output_tokens_details":{"reasoning_tokens":5},"total_tokens":120})
        );
        assert_eq!(reply.result()["output"].as_array().unwrap().len(), 4);
    }

    #[test]
    fn length_is_incomplete_without_the_call_and_failures_are_failed() {
        let mut reader = ChatReader::default();
        let mut reply = Reply::new("m", Tools::new());
        reply.start();
        reader
            .line(r#"{"choices":[{"delta":{"tool_calls":[{"id":"c","function":{"name":"w","arguments":"{"}}]},"finish_reason":"length"}]}"#)
            .unwrap();
        let events = reply.end(reader.end().unwrap());
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["type"], "response.incomplete");
        assert_eq!(events[0]["response"]["incomplete_details"]["reason"], "max_output_tokens");
        let failed = Reply::new("m", Tools::new()).fail("boom");
        assert_eq!(failed[0]["type"], "response.failed");
        assert_eq!(failed[0]["response"]["error"]["message"], "boom");
    }

    #[test]
    fn errors_name_a_too_long_prompt() {
        assert_eq!(error(413, "")["error"]["code"], "context_length_exceeded");
        assert_eq!(
            error(401, r#"{"error":{"message":"no"}}"#),
            json!({"error":{"message":"no","type":"invalid_request_error","code":null}})
        );
    }
}
