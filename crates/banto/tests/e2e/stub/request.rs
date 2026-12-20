//! What the stand-in keeps of a model request.
//!
//! A request body carries the agent's own instructions, and a public CI log
//! must not hold them. So the body is reduced here to a `Digest` whose text is
//! only ever *searched* (by a rule's `When`, or for a watched marker); nothing
//! public exposes it, and `Digest` has no `Debug`.

use serde_json::Value;

/// Which wire format a request spoke, decided by its path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Api {
    /// `POST /v1/messages` (Claude).
    Messages,
    /// `POST <base>/responses` (Codex).
    Responses,
    /// `POST <base>/models/<model>:streamGenerateContent` or `:generateContent`
    /// (agy, which talks to the Gemini API).
    Gemini,
}

/// What a request is for. Only `Main` is the agent's own loop; the rest are
/// the agents' own side requests, which a scenario's script normally does not
/// mean to answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestKind {
    /// The agent's conversation loop: it offers tools.
    Main,
    /// Claude naming the session (no tools, a naming system prompt).
    Title,
    /// Claude's client-side auto-mode check (no tools, a security-monitor
    /// system prompt).
    Classifier,
    /// Any other request that offers no tools.
    Auxiliary,
    /// Not a model request at all (an unknown path, `count_tokens`).
    Other,
}

/// A tool the request declared, with the arguments its schema requires and
/// their types: what a scripted call to an MCP tool is filled in against
/// (`reply::gemini_body`).
#[derive(Clone, Debug)]
pub struct DeclaredTool {
    pub name: String,
    pub required: Vec<(String, String)>,
}

/// What the request's URL says, which the body does not: the Gemini wire puts
/// the model and whether the answer streams in the path.
#[derive(Clone, Debug, Default)]
pub struct Target {
    pub model: Option<String>,
    pub stream: bool,
    /// `alt=sse`: a stream of `data:` events, and not one JSON array.
    pub sse: bool,
}

pub struct Digest {
    pub api: Api,
    pub model: Option<String>,
    pub stream: bool,
    pub kind: RequestKind,
    pub tools: Vec<String>,
    /// False when the body was not JSON (or arrived compressed): then the
    /// text fields are empty and no rule that needs text can match.
    pub parsed: bool,
    /// Everything after the last assistant item. Claude 2.1.352 puts a dated
    /// system message *behind* the relay's text, so the last message alone
    /// misses it.
    pub fresh_text: String,
    /// The whole conversation plus the agent's instructions: how a request is
    /// told from another member's ("You are worker-1").
    pub all_text: String,
    /// A tool result sits among the fresh items: the agent is handing back
    /// what a tool said, not starting from a person's text.
    pub fresh_has_tool_result: bool,
    /// The declared tools with their required arguments (Gemini only).
    pub declared: Vec<DeclaredTool>,
    pub sse: bool,
}

pub fn digest(api: Api, body: &[u8], target: &Target) -> Digest {
    let value: Option<Value> = serde_json::from_slice(body).ok();
    let mut d = Digest {
        api,
        model: None,
        stream: false,
        kind: RequestKind::Auxiliary,
        tools: Vec::new(),
        parsed: value.is_some(),
        fresh_text: String::new(),
        all_text: String::new(),
        fresh_has_tool_result: false,
        declared: Vec::new(),
        sse: target.sse,
    };
    if api == Api::Gemini {
        d.model.clone_from(&target.model);
        d.stream = target.stream;
    }
    let Some(v) = value else { return d };
    if api != Api::Gemini {
        d.model = v.get("model").and_then(Value::as_str).map(str::to_string);
        d.stream = v.get("stream").and_then(Value::as_bool).unwrap_or(false);
    }
    match api {
        Api::Messages => read_messages(&v, &mut d),
        Api::Responses => read_responses(&v, &mut d),
        Api::Gemini => read_gemini(&v, &mut d),
    }
    // agy's own side requests (naming the conversation, and the like) go to a
    // `flash-lite` model, and some of them offer tools all the same.
    let side = api == Api::Gemini && d.model.as_deref().is_some_and(|m| m.contains("flash-lite"));
    d.kind = if side {
        RequestKind::Auxiliary
    } else if !d.tools.is_empty() {
        RequestKind::Main
    } else if api == Api::Messages {
        let system = system_text(&v).to_lowercase();
        if system.contains("naming a coding session") {
            RequestKind::Title
        } else if system.contains("security monitor") {
            RequestKind::Classifier
        } else {
            RequestKind::Auxiliary
        }
    } else {
        RequestKind::Auxiliary
    };
    d
}

/// A Gemini request: `systemInstruction`, and `contents` whose entries hold
/// `parts`. The parts are read one by one, not by their entry's role: the entry
/// that carried a tool's answer was `user` under one model and `model` under
/// another (measured, agy 1.6.1).
fn read_gemini(v: &Value, d: &mut Digest) {
    for group in v
        .get("tools")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        for decl in group
            .get("functionDeclarations")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(name) = decl.get("name").and_then(Value::as_str) else {
                continue;
            };
            d.tools.push(name.to_string());
            let schema = decl
                .get("parametersJsonSchema")
                .or_else(|| decl.get("parameters"));
            d.declared.push(DeclaredTool {
                name: name.to_string(),
                required: required_arguments(schema),
            });
        }
    }
    if let Some(system) = v.get("systemInstruction") {
        d.all_text.push_str(&gemini_entry_text(system));
    }
    let parts: Vec<(&str, &Value)> = v
        .get("contents")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .flat_map(|entry| {
            let role = entry.get("role").and_then(Value::as_str).unwrap_or("");
            entry
                .get("parts")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(move |part| (role, part))
        })
        .collect();
    let first_fresh = parts
        .iter()
        .rposition(|(role, part)| is_model_step(role, part))
        .map_or(0, |i| i + 1);
    for (i, (role, part)) in parts.iter().enumerate() {
        let text = gemini_part_text(part);
        d.all_text.push('\n');
        d.all_text.push_str(&text);
        // What the model wrote earlier is not a message to it.
        if i >= first_fresh && (*role != "model" || part.get("functionResponse").is_some()) {
            d.fresh_text.push('\n');
            d.fresh_text.push_str(&text);
            d.fresh_has_tool_result |= part.get("functionResponse").is_some();
        }
    }
}

/// A part the model wrote: a call, or text that says something. A tool's
/// answer is never one, whatever its entry's role, and neither is an empty or
/// thought-only part.
fn is_model_step(role: &str, part: &Value) -> bool {
    if role != "model" || part.get("functionResponse").is_some() {
        return false;
    }
    part.get("functionCall").is_some()
        || (part.get("thought").and_then(Value::as_bool) != Some(true)
            && part
                .get("text")
                .and_then(Value::as_str)
                .is_some_and(|t| !t.trim().is_empty()))
}

fn gemini_part_text(part: &Value) -> String {
    if let Some(text) = part.get("text").and_then(Value::as_str) {
        return text.to_string();
    }
    part.get("functionResponse")
        .and_then(|r| r.get("response"))
        .map(Value::to_string)
        .unwrap_or_default()
}

fn gemini_entry_text(entry: &Value) -> String {
    entry
        .get("parts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(gemini_part_text)
        .collect::<Vec<_>>()
        .join("\n")
}

/// The names in a tool's `required`, with the `type` its property declares.
fn required_arguments(schema: Option<&Value>) -> Vec<(String, String)> {
    let Some(schema) = schema else {
        return Vec::new();
    };
    schema
        .get("required")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|name| {
            let ty = schema
                .get("properties")
                .and_then(|p| p.get(name))
                .and_then(|p| p.get("type"))
                .map(|t| match t {
                    Value::Array(list) => list
                        .iter()
                        .filter_map(Value::as_str)
                        .find(|t| *t != "null")
                        .unwrap_or("string"),
                    other => other.as_str().unwrap_or("string"),
                })
                .unwrap_or("string");
            (name.to_string(), ty.to_lowercase())
        })
        .collect()
}

fn system_text(v: &Value) -> String {
    v.get("system").map(blocks_text).unwrap_or_default()
}

fn read_messages(v: &Value, d: &mut Digest) {
    collect_tool_names(v.get("tools"), &mut d.tools);
    let system = system_text(v);
    let messages = v
        .get("messages")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let last_assistant = messages
        .iter()
        .rposition(|m| m.get("role").and_then(Value::as_str) == Some("assistant"));
    let first_fresh = last_assistant.map_or(0, |i| i + 1);
    d.all_text.push_str(&system);
    for (i, m) in messages.iter().enumerate() {
        let content = m.get("content").unwrap_or(&Value::Null);
        let text = blocks_text(content);
        d.all_text.push('\n');
        d.all_text.push_str(&text);
        if i >= first_fresh {
            d.fresh_text.push('\n');
            d.fresh_text.push_str(&text);
            d.fresh_has_tool_result |= has_block_type(content, "tool_result");
        }
    }
}

fn read_responses(v: &Value, d: &mut Digest) {
    collect_tool_names(v.get("tools"), &mut d.tools);
    if let Some(s) = v.get("instructions").and_then(Value::as_str) {
        d.all_text.push_str(s);
    }
    let items: Vec<Value> = match v.get("input") {
        Some(Value::Array(a)) => a.clone(),
        // A bare string is one user message.
        Some(Value::String(s)) => {
            vec![serde_json::json!({"type":"message","role":"user","content":s})]
        }
        _ => Vec::new(),
    };
    let last_assistant = items.iter().rposition(is_assistant_item);
    let first_fresh = last_assistant.map_or(0, |i| i + 1);
    for (i, item) in items.iter().enumerate() {
        // Codex 0.178 offers its tools in an `additional_tools` input item
        // instead of the top-level `tools` once banto's MCP server is wired.
        if item.get("type").and_then(Value::as_str) == Some("additional_tools") {
            collect_tool_names(item.get("tools"), &mut d.tools);
            continue;
        }
        let text = item_text(item);
        d.all_text.push('\n');
        d.all_text.push_str(&text);
        if i >= first_fresh {
            d.fresh_text.push('\n');
            d.fresh_text.push_str(&text);
            d.fresh_has_tool_result |= matches!(
                item.get("type").and_then(Value::as_str),
                Some("function_call_output" | "custom_tool_call_output")
            );
        }
    }
}

/// The items the model itself produced. Everything after the last of them is
/// what the agent added since.
fn is_assistant_item(item: &Value) -> bool {
    match item.get("type").and_then(Value::as_str) {
        Some("message") | None => item.get("role").and_then(Value::as_str) == Some("assistant"),
        Some(t) => matches!(
            t,
            "function_call" | "custom_tool_call" | "reasoning" | "local_shell_call"
        ),
    }
}

fn item_text(item: &Value) -> String {
    match item.get("type").and_then(Value::as_str) {
        Some("function_call_output" | "custom_tool_call_output") => {
            item.get("output").map(blocks_text).unwrap_or_default()
        }
        Some("function_call" | "custom_tool_call") => {
            // The arguments hold what the agent sent a tool; they can carry a
            // marker the same way a message does.
            item.get("arguments")
                .or_else(|| item.get("input"))
                .map(blocks_text)
                .unwrap_or_default()
        }
        _ => item.get("content").map(blocks_text).unwrap_or_default(),
    }
}

/// The text in a string, or in an array of content blocks (`text`, and the
/// content of a `tool_result`), whichever wire format wrote it.
fn blocks_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .map(|b| match b {
                Value::String(s) => s.clone(),
                Value::Object(o) => {
                    if let Some(t) = o.get("text").and_then(Value::as_str) {
                        t.to_string()
                    } else if let Some(c) = o.get("content") {
                        blocks_text(c)
                    } else {
                        String::new()
                    }
                }
                _ => String::new(),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn has_block_type(content: &Value, ty: &str) -> bool {
    content.as_array().is_some_and(|a| {
        a.iter()
            .any(|b| b.get("type").and_then(Value::as_str) == Some(ty))
    })
}

/// Names of the offered tools, from a flat list (Claude) or one that nests
/// tools under namespaces (Codex).
fn collect_tool_names(tools: Option<&Value>, out: &mut Vec<String>) {
    let Some(Value::Array(list)) = tools else {
        return;
    };
    for t in list {
        if let Some(name) = t.get("name").and_then(Value::as_str) {
            out.push(name.to_string());
        }
        collect_tool_names(t.get("tools"), out);
    }
}
