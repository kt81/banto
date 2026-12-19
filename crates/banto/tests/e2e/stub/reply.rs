//! What a scenario says the model answers, and how each API words it.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

/// The text an unscripted request gets: harmless, and the same every time so a
/// scenario that ends up here shows it on the screen.
pub const FALLBACK_TEXT: &str = "stub: no scripted reply for this request";

#[derive(Clone, Debug)]
enum Part {
    Text(String),
    Tool {
        /// Codex groups an MCP server's tools under a namespace item
        /// (`mcp__banto`) and a call names it; Claude's tool names carry the
        /// server in the name itself, so it ignores this.
        namespace: Option<String>,
        name: String,
        input: Value,
    },
    /// Responses API output items, verbatim: for a shape the two builders
    /// above do not cover (a namespaced MCP call, for one).
    RawResponsesItems(Vec<Value>),
}

/// One model answer: some text and tool calls, in order.
#[derive(Clone, Debug)]
pub struct Reply {
    parts: Vec<Part>,
}

impl Reply {
    pub fn text(s: impl Into<String>) -> Self {
        Self {
            parts: vec![Part::Text(s.into())],
        }
    }

    pub fn tool(name: impl Into<String>, input: Value) -> Self {
        Self {
            parts: vec![Part::Tool {
                namespace: None,
                name: name.into(),
                input,
            }],
        }
    }

    /// A call to a tool inside a Responses API namespace.
    pub fn tool_in(namespace: impl Into<String>, name: impl Into<String>, input: Value) -> Self {
        Self {
            parts: vec![Part::Tool {
                namespace: Some(namespace.into()),
                name: name.into(),
                input,
            }],
        }
    }

    pub fn raw_responses_items(items: Vec<Value>) -> Self {
        Self {
            parts: vec![Part::RawResponsesItems(items)],
        }
    }

    /// Adds a text part after what is there.
    pub fn and_text(mut self, s: impl Into<String>) -> Self {
        self.parts.push(Part::Text(s.into()));
        self
    }

    /// Adds a tool call after what is there.
    pub fn and_tool(mut self, name: impl Into<String>, input: Value) -> Self {
        self.parts.push(Part::Tool {
            namespace: None,
            name: name.into(),
            input,
        });
        self
    }

    fn has_tool(&self) -> bool {
        self.parts.iter().any(|p| match p {
            Part::Tool { .. } => true,
            Part::RawResponsesItems(items) => items
                .iter()
                .any(|i| i.get("type").and_then(Value::as_str) == Some("function_call")),
            Part::Text(_) => false,
        })
    }

    /// A short label for the request record; names the tool, not the text.
    pub fn label(&self) -> String {
        let names: Vec<String> = self
            .parts
            .iter()
            .map(|p| match p {
                Part::Text(_) => "text".to_string(),
                Part::Tool { name, .. } => format!("tool:{name}"),
                Part::RawResponsesItems(i) => format!("raw:{}", i.len()),
            })
            .collect();
        names.join("+")
    }
}

/// An id no earlier stub run produced either. A stub restarted between two
/// turns once repeated its tool-use ids, and the next request then carried
/// "[Tool use interrupted]" where the result should be (measured 2026-12-18;
/// that the repeated id caused it is an inference).
fn unique_id(prefix: &str) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    static BOOT: std::sync::OnceLock<u128> = std::sync::OnceLock::new();
    let boot = BOOT.get_or_init(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    });
    format!(
        "{prefix}_{boot:x}_{}",
        COUNTER.fetch_add(1, Ordering::SeqCst)
    )
}

fn sse(events: &[(String, Value)]) -> Vec<u8> {
    let mut out = String::new();
    for (name, data) in events {
        out.push_str(&format!("event: {name}\ndata: {data}\n\n"));
    }
    out.into_bytes()
}

// ---- Messages API (Claude) -------------------------------------------------

/// The `POST /v1/messages` answer, as a server-sent stream or one JSON body
/// when the request did not ask to stream.
pub fn messages_body(reply: &Reply, model: &str, stream: bool) -> (&'static str, Vec<u8>) {
    let msg_id = unique_id("msg_stub");
    let stop = if reply.has_tool() {
        "tool_use"
    } else {
        "end_turn"
    };
    if !stream {
        let content: Vec<Value> = reply
            .parts
            .iter()
            .filter_map(|p| match p {
                Part::Text(t) => Some(json!({"type": "text", "text": t})),
                Part::Tool { name, input, .. } => Some(
                    json!({"type": "tool_use", "id": unique_id("toolu_stub"), "name": name, "input": input}),
                ),
                Part::RawResponsesItems(_) => None,
            })
            .collect();
        let body = json!({
            "id": msg_id, "type": "message", "role": "assistant", "model": model,
            "content": content, "stop_reason": stop, "stop_sequence": null,
            "usage": {"input_tokens": 12, "output_tokens": 5},
        });
        return ("application/json", body.to_string().into_bytes());
    }
    let mut events: Vec<(String, Value)> = vec![(
        "message_start".into(),
        json!({"type": "message_start", "message": {
            "id": msg_id, "type": "message", "role": "assistant", "model": model,
            "content": [], "stop_reason": null, "stop_sequence": null,
            "usage": {"input_tokens": 12, "output_tokens": 1,
                      "cache_creation_input_tokens": 0, "cache_read_input_tokens": 0},
        }}),
    )];
    let mut index = 0;
    for part in &reply.parts {
        match part {
            Part::Text(t) => {
                events.push((
                    "content_block_start".into(),
                    json!({"type": "content_block_start", "index": index,
                           "content_block": {"type": "text", "text": ""}}),
                ));
                events.push((
                    "content_block_delta".into(),
                    json!({"type": "content_block_delta", "index": index,
                           "delta": {"type": "text_delta", "text": t}}),
                ));
            }
            Part::Tool { name, input, .. } => {
                events.push((
                    "content_block_start".into(),
                    json!({"type": "content_block_start", "index": index,
                           "content_block": {"type": "tool_use", "id": unique_id("toolu_stub"),
                                             "name": name, "input": {}}}),
                ));
                events.push((
                    "content_block_delta".into(),
                    json!({"type": "content_block_delta", "index": index,
                           "delta": {"type": "input_json_delta", "partial_json": input.to_string()}}),
                ));
            }
            Part::RawResponsesItems(_) => continue,
        }
        events.push((
            "content_block_stop".into(),
            json!({"type": "content_block_stop", "index": index}),
        ));
        index += 1;
    }
    events.push((
        "message_delta".into(),
        json!({"type": "message_delta",
               "delta": {"stop_reason": stop, "stop_sequence": null},
               "usage": {"output_tokens": 5}}),
    ));
    events.push(("message_stop".into(), json!({"type": "message_stop"})));
    ("text/event-stream", sse(&events))
}

// ---- Responses API (Codex) -------------------------------------------------

fn responses_items(reply: &Reply) -> Vec<Value> {
    let mut items = Vec::new();
    for part in &reply.parts {
        match part {
            Part::Text(t) => items.push(json!({
                "type": "message", "role": "assistant", "id": unique_id("msg_stub"),
                "content": [{"type": "output_text", "text": t}],
            })),
            Part::Tool {
                namespace,
                name,
                input,
            } => {
                let mut call = json!({
                    "type": "function_call", "id": unique_id("fc_stub"),
                    "call_id": unique_id("call_stub"),
                    "name": name, "arguments": input.to_string(),
                });
                if let Some(ns) = namespace {
                    call["namespace"] = json!(ns);
                }
                items.push(call);
            }
            Part::RawResponsesItems(raw) => items.extend(raw.iter().cloned()),
        }
    }
    items
}

fn usage() -> Value {
    json!({"input_tokens": 1, "input_tokens_details": {"cached_tokens": 0},
           "output_tokens": 1, "output_tokens_details": {"reasoning_tokens": 0},
           "total_tokens": 2})
}

/// The `POST <base>/responses` answer. Codex always streams; the JSON body is
/// for a client that does not.
pub fn responses_body(reply: &Reply, stream: bool) -> (&'static str, Vec<u8>) {
    let id = unique_id("resp_stub");
    let items = responses_items(reply);
    if !stream {
        let body = json!({"id": id, "object": "response", "status": "completed",
                          "output": items, "usage": usage()});
        return ("application/json", body.to_string().into_bytes());
    }
    let mut events: Vec<(String, Value)> = vec![(
        "response.created".into(),
        json!({"type": "response.created", "response": {"id": id}}),
    )];
    for (index, item) in items.iter().enumerate() {
        events.push((
            "response.output_item.added".into(),
            json!({"type": "response.output_item.added", "output_index": index, "item": item}),
        ));
        if item.get("type").and_then(Value::as_str) == Some("message") {
            for part in item["content"].as_array().into_iter().flatten() {
                events.push((
                    "response.output_text.delta".into(),
                    json!({"type": "response.output_text.delta", "item_id": item["id"],
                           "output_index": index, "content_index": 0, "delta": part["text"]}),
                ));
            }
        }
        events.push((
            "response.output_item.done".into(),
            json!({"type": "response.output_item.done", "output_index": index, "item": item}),
        ));
    }
    events.push((
        "response.completed".into(),
        json!({"type": "response.completed", "response": {"id": id, "usage": usage()}}),
    ));
    ("text/event-stream", sse(&events))
}
