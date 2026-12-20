//! The stub's own tests: a hand-written client talks to it the way Claude and
//! Codex do, and the answers are read back as those agents read them.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::*;

struct Answer {
    status: u16,
    content_type: String,
    body: String,
}

impl Answer {
    /// The `data:` payloads of a server-sent stream, as (event name, json).
    fn events(&self) -> Vec<(String, Value)> {
        self.body
            .split("\n\n")
            .filter(|b| !b.trim().is_empty())
            .map(|block| {
                let name = block
                    .lines()
                    .find_map(|l| l.strip_prefix("event: "))
                    .expect("an event line")
                    .to_string();
                let data = block
                    .lines()
                    .find_map(|l| l.strip_prefix("data: "))
                    .expect("a data line");
                (name, serde_json::from_str(data).expect("data is JSON"))
            })
            .collect()
    }
}

fn read_answer(stream: &mut TcpStream) -> Answer {
    let mut raw = Vec::new();
    if let Err(e) = stream.read_to_end(&mut raw) {
        panic!("read failed after {} bytes: {e}", raw.len());
    }
    let text = String::from_utf8(raw).unwrap();
    let (head, body) = text.split_once("\r\n\r\n").expect("a header block");
    let status = head
        .lines()
        .next()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    let content_type = head
        .lines()
        .find_map(|l| l.strip_prefix("Content-Type: "))
        .unwrap_or("")
        .to_string();
    Answer {
        status,
        content_type,
        body: body.to_string(),
    }
}

fn post(stub: &Stub, path: &str, body: &Value) -> Answer {
    let payload = body.to_string();
    let mut s = TcpStream::connect(("127.0.0.1", stub.port)).unwrap();
    write!(
        s,
        "POST {path} HTTP/1.1\r\nHost: stub\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    )
    .unwrap();
    read_answer(&mut s)
}

fn messages_request(system: &str, messages: Vec<Value>, tools: &[&str], stream: bool) -> Value {
    let tools: Vec<Value> = tools.iter().map(|n| json!({"name": n})).collect();
    json!({"model": "claude-test", "stream": stream, "system": system,
           "messages": messages, "tools": tools})
}

fn user(text: &str) -> Value {
    json!({"role": "user", "content": [{"type": "text", "text": text}]})
}

fn assistant(text: &str) -> Value {
    json!({"role": "assistant", "content": [{"type": "text", "text": text}]})
}

fn main_when() -> When {
    When::default()
}

#[test]
fn messages_stream_carries_the_scripted_text() {
    let stub = Stub::start().unwrap();
    stub.add_rule(Rule::new(main_when(), Reply::text("hello from the script")));
    let a = post(
        &stub,
        "/v1/messages?beta=true",
        &messages_request("sys", vec![user("hi")], &["Bash"], true),
    );
    assert_eq!(a.status, 200);
    assert_eq!(a.content_type, "text/event-stream");
    let ev = a.events();
    let names: Vec<&str> = ev.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        [
            "message_start",
            "content_block_start",
            "content_block_delta",
            "content_block_stop",
            "message_delta",
            "message_stop"
        ]
    );
    assert_eq!(ev[0].1["message"]["model"], "claude-test");
    assert_eq!(ev[2].1["delta"]["text"], "hello from the script");
    assert_eq!(ev[4].1["delta"]["stop_reason"], "end_turn");
}

#[test]
fn messages_tool_call_streams_its_input_as_json_and_stops_for_tool_use() {
    let stub = Stub::start().unwrap();
    let input = json!({"to": "worker-1", "text": "go"});
    stub.add_rule(Rule::new(
        main_when(),
        Reply::text("calling").and_tool("mcp__banto__send_to_peer", input.clone()),
    ));
    let a = post(
        &stub,
        "/v1/messages",
        &messages_request("sys", vec![user("hi")], &["Bash"], true),
    );
    let ev = a.events();
    // text block 0, tool block 1
    assert_eq!(ev[1].1["content_block"]["type"], "text");
    let start = ev
        .iter()
        .find(|(n, d)| n == "content_block_start" && d["content_block"]["type"] == "tool_use")
        .unwrap();
    assert_eq!(start.1["index"], 1);
    assert_eq!(start.1["content_block"]["name"], "mcp__banto__send_to_peer");
    let partial = ev
        .iter()
        .find(|(_, d)| d["delta"]["type"] == "input_json_delta")
        .unwrap();
    let parsed: Value =
        serde_json::from_str(partial.1["delta"]["partial_json"].as_str().unwrap()).unwrap();
    assert_eq!(parsed, input);
    assert_eq!(
        ev.iter().find(|(n, _)| n == "message_delta").unwrap().1["delta"]["stop_reason"],
        "tool_use"
    );
}

#[test]
fn tool_use_ids_differ_between_calls() {
    let stub = Stub::start().unwrap();
    stub.add_rule(Rule::new(main_when(), Reply::tool("t", json!({}))));
    let req = messages_request("sys", vec![user("hi")], &["t"], true);
    let id = |a: &Answer| {
        a.events()
            .iter()
            .find(|(n, _)| n == "content_block_start")
            .unwrap()
            .1["content_block"]["id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let first = id(&post(&stub, "/v1/messages", &req));
    let second = id(&post(&stub, "/v1/messages", &req));
    assert_ne!(first, second);
}

#[test]
fn messages_without_stream_answers_one_json_message() {
    let stub = Stub::start().unwrap();
    stub.add_rule(Rule::new(
        When::default().any_kind(),
        Reply::text("<severity>5</severity>"),
    ));
    let a = post(
        &stub,
        "/v1/messages",
        &messages_request("You are a security monitor", vec![user("x")], &[], false),
    );
    assert_eq!(a.content_type, "application/json");
    let v: Value = serde_json::from_str(&a.body).unwrap();
    assert_eq!(v["content"][0]["text"], "<severity>5</severity>");
    assert_eq!(v["stop_reason"], "end_turn");
    assert_eq!(stub.records()[0].kind, RequestKind::Classifier);
}

fn responses_request(items: Vec<Value>, tools: Value) -> Value {
    json!({"model": "stub-model", "stream": true, "input": items, "tools": tools})
}

fn resp_user(text: &str) -> Value {
    json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": text}]})
}

#[test]
fn responses_text_is_a_message_item_between_created_and_completed() {
    let stub = Stub::start().unwrap();
    stub.add_rule(Rule::new(
        When::default().api(Api::Responses),
        Reply::text("codex says hi"),
    ));
    let a = post(
        &stub,
        "/v1/responses",
        &responses_request(vec![resp_user("hi")], json!([{"name": "exec"}])),
    );
    let ev = a.events();
    let names: Vec<&str> = ev.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        [
            "response.created",
            "response.output_item.added",
            "response.output_text.delta",
            "response.output_item.done",
            "response.completed"
        ]
    );
    assert_eq!(ev[1].1["item"]["role"], "assistant");
    assert_eq!(ev[2].1["delta"], "codex says hi");
    assert_eq!(ev[4].1["response"]["usage"]["total_tokens"], 2);
}

#[test]
fn responses_tool_call_is_a_function_call_with_string_arguments() {
    let stub = Stub::start().unwrap();
    stub.add_rule(Rule::new(
        When::default().api(Api::Responses),
        Reply::text("a")
            .and_tool("check_messages", json!({}))
            .and_tool("brigade_status", json!({"x": 1})),
    ));
    let a = post(
        &stub,
        "/v1/responses",
        &responses_request(vec![resp_user("hi")], json!([{"name": "exec"}])),
    );
    let calls: Vec<Value> = a
        .events()
        .into_iter()
        .filter(|(n, d)| n == "response.output_item.done" && d["item"]["type"] == "function_call")
        .map(|(_, d)| d["item"].clone())
        .collect();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0]["name"], "check_messages");
    assert_eq!(calls[0]["arguments"], "{}");
    assert_eq!(calls[1]["arguments"], r#"{"x":1}"#);
    assert_ne!(calls[0]["call_id"], calls[1]["call_id"]);
}

#[test]
fn an_unscripted_request_gets_minimal_text_and_is_recorded_not_failed() {
    let stub = Stub::start().unwrap();
    let a = post(
        &stub,
        "/v1/messages",
        &messages_request("sys", vec![user("hi")], &["Bash"], true),
    );
    assert_eq!(a.status, 200);
    assert!(a.body.contains(FALLBACK_TEXT));
    let records = stub.records();
    assert_eq!(records.len(), 1);
    assert!(records[0].is_unscripted());
    assert_eq!(records[0].answered, "fallback");
    assert!(stub.describe_unscripted().contains("Main"));
}

#[test]
fn a_marker_after_the_last_assistant_message_is_found_even_behind_other_messages() {
    let stub = Stub::start().unwrap();
    stub.add_rule(Rule::new(
        main_when().fresh_contains("[banto relay]"),
        Reply::text("matched"),
    ));
    // Claude 2.1.352: a dated system message sits after the relay's text.
    let behind = vec![
        user("first"),
        assistant("ok"),
        user("[banto relay] check your messages"),
        user("Today's date is 2026-12-19."),
    ];
    let a = post(
        &stub,
        "/v1/messages",
        &messages_request("s", behind, &["Bash"], true),
    );
    assert!(a.body.contains("matched"));

    // The same text *before* the last assistant message is history, not news.
    let old = vec![
        user("[banto relay] check your messages"),
        assistant("ok"),
        user("nothing new"),
    ];
    let a = post(
        &stub,
        "/v1/messages",
        &messages_request("s", old, &["Bash"], true),
    );
    assert!(a.body.contains(FALLBACK_TEXT));
}

#[test]
fn responses_fresh_text_starts_after_the_last_model_item() {
    let stub = Stub::start().unwrap();
    stub.add_rule(Rule::new(
        When::default()
            .api(Api::Responses)
            .fresh_contains("PING")
            .fresh_tool_result(true),
        Reply::text("saw the tool result"),
    ));
    let items = vec![
        resp_user("start"),
        json!({"type": "function_call", "name": "t", "call_id": "c1", "arguments": "{}"}),
        json!({"type": "function_call_output", "call_id": "c1", "output": "PING from the tool"}),
    ];
    let a = post(
        &stub,
        "/v1/responses",
        &responses_request(items, json!([{"name": "t"}])),
    );
    assert!(a.body.contains("saw the tool result"));

    let history = vec![
        resp_user("PING"),
        json!({"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "done"}]}),
        resp_user("again"),
    ];
    let a = post(
        &stub,
        "/v1/responses",
        &responses_request(history, json!([{"name": "t"}])),
    );
    assert!(a.body.contains(FALLBACK_TEXT));
}

#[test]
fn a_rule_for_the_main_loop_is_not_spent_on_a_title_request() {
    let stub = Stub::start().unwrap();
    stub.add_rule(Rule::new(main_when(), Reply::text("scripted")).once());
    let title = messages_request(
        "You are naming a coding session",
        vec![user("x")],
        &[],
        true,
    );
    let a = post(&stub, "/v1/messages", &title);
    assert!(a.body.contains(FALLBACK_TEXT));
    assert_eq!(stub.records()[0].kind, RequestKind::Title);
    let a = post(
        &stub,
        "/v1/messages",
        &messages_request("sys", vec![user("hi")], &["Bash"], true),
    );
    assert!(a.body.contains("scripted"));
}

#[test]
fn a_once_rule_steps_aside_for_the_next_matching_rule() {
    let stub = Stub::start().unwrap();
    stub.add_rule(Rule::new(main_when(), Reply::text("first")).once());
    stub.add_rule(Rule::new(main_when(), Reply::text("then always")));
    let req = messages_request("s", vec![user("hi")], &["Bash"], true);
    assert!(post(&stub, "/v1/messages", &req).body.contains("first"));
    assert!(
        post(&stub, "/v1/messages", &req)
            .body
            .contains("then always")
    );
    assert!(
        post(&stub, "/v1/messages", &req)
            .body
            .contains("then always")
    );
    let rules: Vec<_> = stub.records().iter().map(|r| r.rule).collect();
    assert_eq!(rules, [Some(0), Some(1), Some(1)]);
}

#[test]
fn simultaneous_members_are_told_apart_by_what_their_requests_say() {
    let stub = std::sync::Arc::new(Stub::start().unwrap());
    for i in 1..=6 {
        stub.add_rule(Rule::new(
            main_when().anywhere_contains(format!("You are worker-{i},")),
            Reply::text(format!("answer-for-{i}")),
        ));
    }
    let handles: Vec<_> = (1..=6)
        .map(|i| {
            let stub = stub.clone();
            thread::spawn(move || {
                let req = messages_request(
                    &format!("You are worker-{i}, a Worker"),
                    vec![user("hi")],
                    &["Bash"],
                    true,
                );
                (i, post(&stub, "/v1/messages", &req))
            })
        })
        .collect();
    for h in handles {
        let (i, a) = h.join().unwrap();
        assert!(
            a.body.contains(&format!("answer-for-{i}")),
            "worker-{i} got another's answer"
        );
    }
}

#[test]
fn records_hold_kinds_sizes_and_marker_labels_never_the_body() {
    let stub = Stub::start().unwrap();
    stub.watch_marker("relay", "SECRET-NEEDLE-TEXT");
    let secret_in_body = "AGENT-INSTRUCTIONS-DO-NOT-PRINT";
    let req = messages_request(
        secret_in_body,
        vec![user("please SECRET-NEEDLE-TEXT now")],
        &["Bash"],
        true,
    );
    post(&stub, "/v1/messages", &req);
    let records = stub.records();
    assert_eq!(records[0].fresh_markers, ["relay"]);
    assert_eq!(records[0].any_markers, ["relay"]);
    assert!(records[0].body_len > secret_in_body.len());
    let shown = format!("{records:?} {}", stub.describe_unscripted());
    assert!(!shown.contains(secret_in_body));
    assert!(!shown.contains("SECRET-NEEDLE-TEXT"));
    assert!(!shown.contains("please"));
}

#[test]
fn a_delayed_rule_holds_the_answer_back() {
    let stub = Stub::start().unwrap();
    stub.add_rule(Rule::new(main_when(), Reply::text("late")).delayed(Duration::from_millis(400)));
    let started = Instant::now();
    let a = post(
        &stub,
        "/v1/messages",
        &messages_request("s", vec![user("x")], &["B"], true),
    );
    assert!(started.elapsed() >= Duration::from_millis(400));
    assert!(a.body.contains("late"));
    // The request is on record before the answer leaves.
    assert_eq!(stub.records().len(), 1);
}

#[test]
fn other_routes_get_404_and_count_tokens_a_number_and_both_are_recorded() {
    let stub = Stub::start().unwrap();
    let a = post(&stub, "/v1/something-new", &json!({}));
    assert_eq!(a.status, 404);
    let a = post(&stub, "/v1/messages/count_tokens", &json!({}));
    assert_eq!(a.status, 200);
    assert!(a.body.contains("input_tokens"));
    let kinds: Vec<_> = stub
        .records()
        .iter()
        .map(|r| (r.kind, r.answered.clone()))
        .collect();
    assert_eq!(
        kinds,
        [
            (RequestKind::Other, "404".to_string()),
            (RequestKind::Other, "count_tokens".to_string())
        ]
    );
    assert!(stub.unscripted().is_empty());
}

#[test]
fn one_connection_carries_several_requests_and_a_chunked_body_is_read() {
    let stub = Stub::start().unwrap();
    stub.add_rule(Rule::new(main_when(), Reply::text("k")));
    let body = messages_request("s", vec![user("x")], &["B"], false).to_string();
    let mut s = TcpStream::connect(("127.0.0.1", stub.port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    // First: Content-Length, keep-alive. Second: chunked, then close.
    write!(
        s,
        "POST /v1/messages HTTP/1.1\r\nHost: stub\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let (first, second) = body.split_at(body.len() / 2);
    write!(
        s,
        "POST /v1/messages HTTP/1.1\r\nHost: stub\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n\
         {:x}\r\n{first}\r\n{:x}\r\n{second}\r\n0\r\n\r\n",
        first.len(),
        second.len()
    )
    .unwrap();
    let mut raw = String::new();
    s.read_to_string(&mut raw).unwrap();
    assert_eq!(raw.matches("HTTP/1.1 200 OK").count(), 2);
    let records = stub.records();
    assert_eq!(records.len(), 2);
    assert!(records.iter().all(|r| r.parsed && r.body_len == body.len()));
}

#[test]
fn wait_for_request_returns_when_a_request_arrives_and_gives_up_at_the_bound() {
    let stub = std::sync::Arc::new(Stub::start().unwrap());
    let nothing = stub.wait_for_request(Duration::from_millis(150), |_| true);
    assert!(nothing.is_none());
    let sender = {
        let stub = stub.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            post(
                &stub,
                "/v1/messages",
                &messages_request("s", vec![user("x")], &["B"], true),
            );
        })
    };
    let got = stub.wait_for_request(Duration::from_secs(10), |r| r.kind == RequestKind::Main);
    assert!(got.is_some());
    sender.join().unwrap();
}

#[test]
fn the_proxy_refuses_and_records_where_a_connection_was_headed() {
    let stub = Stub::start().unwrap();
    let port: u16 = stub
        .proxy_url()
        .rsplit(':')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(
        s,
        "CONNECT example.invalid:443 HTTP/1.1\r\nHost: example.invalid:443\r\n\r\n"
    )
    .unwrap();
    assert_eq!(read_answer(&mut s).status, 502);
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(
        s,
        "GET http://other.invalid:8080/a/path?q=1 HTTP/1.1\r\nHost: other.invalid:8080\r\n\r\n"
    )
    .unwrap();
    assert_eq!(read_answer(&mut s).status, 502);
    assert_eq!(
        stub.proxy_hits(),
        [
            ProxyHit {
                method: "CONNECT".into(),
                target: "example.invalid:443".into()
            },
            ProxyHit {
                method: "GET".into(),
                target: "other.invalid:8080".into()
            },
        ]
    );
}

#[test]
fn dropping_the_stub_closes_its_listeners_promptly() {
    let stub = Stub::start().unwrap();
    // An idle keep-alive connection must not hold the drop up.
    let _idle = TcpStream::connect(("127.0.0.1", stub.port)).unwrap();
    let started = Instant::now();
    drop(stub);
    assert!(started.elapsed() < Duration::from_secs(5));
}

// ---- Gemini (agy) ----------------------------------------------------------

fn gemini_request(system: &str, contents: Vec<Value>, tools: Value) -> Value {
    json!({"systemInstruction": {"parts": [{"text": system}]},
           "contents": contents, "tools": tools})
}

fn gemini_user(text: &str) -> Value {
    json!({"role": "user", "parts": [{"text": text}]})
}

fn gemini_declarations(declarations: Value) -> Value {
    json!([{"functionDeclarations": declarations}])
}

fn gemini_main() -> When {
    When::default().api(Api::Gemini)
}

const STREAM_PATH: &str = "/v1beta/models/gemini-test:streamGenerateContent";

#[test]
fn gemini_stream_with_alt_sse_is_one_data_event_ending_with_a_blank_line() {
    let stub = Stub::start().unwrap();
    stub.add_rule(Rule::new(
        gemini_main(),
        Reply::text("hello from the script"),
    ));
    let tools = gemini_declarations(json!([{"name": "run_command"}]));
    let a = post(
        &stub,
        &format!("{STREAM_PATH}?alt=sse"),
        &gemini_request("sys", vec![gemini_user("hi")], tools),
    );
    assert_eq!(a.status, 200);
    assert_eq!(a.content_type, "text/event-stream");
    let data = a.body.strip_prefix("data: ").expect("a data line");
    assert!(a.body.ends_with("\r\n\r\n"));
    let answer: Value = serde_json::from_str(data.trim()).unwrap();
    assert_eq!(
        answer["candidates"][0]["content"]["parts"][0]["text"],
        "hello from the script"
    );
    assert_eq!(answer["candidates"][0]["finishReason"], "STOP");
    assert_eq!(answer["modelVersion"], "gemini-test");
    let record = &stub.records()[0];
    assert_eq!(record.api, Some(Api::Gemini));
    assert_eq!(record.model.as_deref(), Some("gemini-test"));
    assert!(record.stream);
    assert_eq!(record.tools, ["run_command"]);
}

#[test]
fn gemini_stream_without_alt_is_a_json_array_and_the_plain_method_one_object() {
    let stub = Stub::start().unwrap();
    stub.add_rule(Rule::new(gemini_main(), Reply::text("x")));
    let tools = gemini_declarations(json!([{"name": "run_command"}]));
    let body = gemini_request("sys", vec![gemini_user("hi")], tools);
    let a = post(&stub, STREAM_PATH, &body);
    let parsed: Value = serde_json::from_str(&a.body).unwrap();
    assert_eq!(
        parsed[0]["candidates"][0]["content"]["parts"][0]["text"],
        "x"
    );
    let a = post(&stub, "/v1beta/models/gemini-test:generateContent", &body);
    let parsed: Value = serde_json::from_str(&a.body).unwrap();
    assert_eq!(parsed["candidates"][0]["content"]["parts"][0]["text"], "x");
    assert!(!stub.records()[1].stream);
}

#[test]
fn gemini_fresh_text_starts_after_the_models_last_step_and_a_tool_answer_is_never_a_step() {
    let stub = Stub::start().unwrap();
    stub.watch_marker("nudge", "Call the check_messages tool now");
    stub.watch_marker("old", "an earlier prompt");
    let tools = gemini_declarations(json!([{"name": "run_command"}]));
    let contents = vec![
        gemini_user("an earlier prompt"),
        json!({"role": "model", "parts": [
            {"text": "thinking", "thought": true},
            {"functionCall": {"name": "run_command", "args": {}}},
        ]}),
        // The entry that carries a tool's answer was `model` under one model of
        // agy's: the answer is not a step, and what follows it is fresh.
        json!({"role": "model", "parts": [
            {"functionResponse": {"name": "run_command", "response": {"output": "tool said so"}}},
        ]}),
        gemini_user("Call the check_messages tool now"),
    ];
    stub.add_rule(Rule::new(
        gemini_main()
            .fresh_contains("Call the check_messages tool now")
            .fresh_contains("tool said so")
            .fresh_tool_result(true),
        Reply::text("seen"),
    ));
    let a = post(
        &stub,
        &format!("{STREAM_PATH}?alt=sse"),
        &gemini_request("sys", contents, tools),
    );
    assert!(a.body.contains("seen"), "{}", a.body);
    let record = &stub.records()[0];
    assert_eq!(record.fresh_markers, ["nudge"]);
    // The earlier prompt precedes the model's step: seen in the request, not fresh.
    assert_eq!(record.any_markers, ["nudge", "old"]);
    assert!(record.fresh_has_tool_result);
}

#[test]
fn a_request_to_a_flash_lite_model_is_a_side_request_whatever_it_offers() {
    let stub = Stub::start().unwrap();
    stub.add_rule(Rule::new(gemini_main(), Reply::text("main")));
    let tools = gemini_declarations(json!([{"name": "run_command"}]));
    let body = gemini_request("sys", vec![gemini_user("hi")], tools);
    let a = post(
        &stub,
        "/v1beta/models/gemini-3-flash-lite:generateContent",
        &body,
    );
    assert!(a.body.contains(FALLBACK_TEXT), "{}", a.body);
    assert_eq!(stub.records()[0].kind, RequestKind::Auxiliary);
    assert_eq!(stub.unscripted().len(), 1);
}

#[test]
fn an_mcp_call_is_worded_in_the_form_the_request_declared() {
    let stub = Stub::start().unwrap();
    stub.add_rule(Rule::new(
        gemini_main(),
        Reply::mcp_tool("banto", "check_messages", json!({})),
    ));
    let call_of = |declarations: Value| -> Value {
        let a = post(
            &stub,
            &format!("{STREAM_PATH}?alt=sse"),
            &gemini_request(
                "sys",
                vec![gemini_user("hi")],
                gemini_declarations(declarations),
            ),
        );
        let data = a.body.strip_prefix("data: ").unwrap();
        let answer: Value = serde_json::from_str(data.trim()).unwrap();
        answer["candidates"][0]["content"]["parts"][0].clone()
    };
    // Behind one tool: the server and the tool are arguments.
    let part = call_of(json!([{"name": "call_mcp_tool"}]));
    assert_eq!(part["functionCall"]["name"], "call_mcp_tool");
    assert_eq!(
        part["functionCall"]["args"],
        json!({"ServerName": "banto", "ToolName": "check_messages", "Arguments": {}})
    );
    assert!(part["functionCall"]["id"].as_str().is_some());
    // As its own tool, with the extra required argument of agy's filled in.
    let part = call_of(json!([{
        "name": "mcp_banto_check_messages",
        "parametersJsonSchema": {
            "type": "object",
            "properties": {"toolSummary": {"type": "string"}, "depth": {"type": ["null", "integer"]}},
            "required": ["toolSummary", "depth"],
        },
    }]));
    assert_eq!(part["functionCall"]["name"], "mcp_banto_check_messages");
    assert_eq!(
        part["functionCall"]["args"],
        json!({"toolSummary": "e2e", "depth": 0})
    );
}

#[test]
fn an_mcp_call_to_claude_and_to_codex_names_the_server_the_way_each_agent_does() {
    let stub = Stub::start().unwrap();
    stub.add_rule(Rule::new(
        When::default().api(Api::Messages),
        Reply::mcp_tool("banto", "check_messages", json!({})),
    ));
    stub.add_rule(Rule::new(
        When::default().api(Api::Responses),
        Reply::mcp_tool("banto", "check_messages", json!({})),
    ));
    let a = post(
        &stub,
        "/v1/messages",
        &messages_request("sys", vec![user("hi")], &["Bash"], false),
    );
    let message: Value = serde_json::from_str(&a.body).unwrap();
    assert_eq!(message["content"][0]["name"], "mcp__banto__check_messages");
    let a = post(
        &stub,
        "/v1/responses",
        &responses_request(vec![resp_user("hi")], json!([{"name": "shell"}])),
    );
    assert!(
        a.body.contains("\"namespace\":\"mcp__banto\""),
        "{}",
        a.body
    );
}

#[test]
fn gemini_model_list_and_token_count_are_answered_and_recorded() {
    let stub = Stub::start().unwrap();
    let a = post(
        &stub,
        "/v1beta/models/gemini-test:countTokens",
        &json!({"contents": []}),
    );
    assert_eq!(a.status, 200);
    assert!(a.body.contains("totalTokens"));
    let mut s = TcpStream::connect(("127.0.0.1", stub.port)).unwrap();
    write!(
        s,
        "GET /v1beta/models?pageSize=1000 HTTP/1.1\r\nHost: stub\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let a = read_answer(&mut s);
    assert_eq!(a.status, 200);
    assert!(a.body.contains("streamGenerateContent"));
    let answered: Vec<_> = stub.records().iter().map(|r| r.answered.clone()).collect();
    assert_eq!(answered, ["count_tokens", "models"]);
    assert!(stub.unscripted().is_empty());
}
