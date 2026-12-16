use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// A filesystem snapshot. An error in any read is represented by `Err(())`.
#[derive(Debug)]
pub struct MessageSnapshot {
    pub undelivered: Result<bool, ()>,
    pub messages: Result<Vec<(String, String)>, ()>,
    pub read: Result<Option<String>, ()>,
}

#[derive(Debug)]
pub struct IdleSnapshot {
    pub conversation: String,
    pub transcript: Result<String, ()>,
    pub messages: MessageSnapshot,
    pub subagents: Result<Vec<String>, ()>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    Idle,
    ToolCallTurn,
    /// The last response has neither `content` nor `tool_calls`: agy got an empty
    /// model output, which it answers with an `ERROR_MESSAGE` row and a new call
    /// (seen three times on macOS, agy version not settled for any of them; not
    /// seen on Windows). The turn goes on, so nothing is held and no nudge is injected in front of the
    /// retry, which a plain not-idle would allow.
    TurnContinues,
    NotIdle(&'static str),
}

fn messages(snapshot: &MessageSnapshot) -> Result<HashSet<String>, &'static str> {
    if snapshot
        .undelivered
        .as_ref()
        .map_err(|_| "undelivered unreadable")?
        == &true
    {
        return Err("undelivered messages");
    }
    let read: HashMap<String, bool> = match snapshot
        .read
        .as_ref()
        .map_err(|_| "read index unreadable")?
    {
        Some(data) => serde_json::from_str(data).map_err(|_| "invalid read index")?,
        None => HashMap::new(),
    };
    let mut senders = HashSet::new();
    for (id, data) in snapshot
        .messages
        .as_ref()
        .map_err(|_| "messages unreadable")?
    {
        let value: Value = serde_json::from_str(data).map_err(|_| "invalid message")?;
        let sender = value
            .get("sender")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or("invalid sender")?;
        if read.get(id) != Some(&true) {
            return Err("unread message");
        }
        senders.insert(sender.to_owned());
    }
    Ok(senders)
}

/// True also covers unreadable or malformed message state.
pub fn pending(snapshot: &MessageSnapshot) -> bool {
    messages(snapshot).is_err()
}

pub fn decide(snapshot: &IdleSnapshot) -> Decision {
    let result = decide_inner(snapshot);
    match result {
        Ok(decision) => decision,
        Err(reason) => Decision::NotIdle(reason),
    }
}

/// By key, not by value: an empty `content` was not measured, and every final
/// response that ended a turn (89 of them) had the key.
fn is_empty_response(row: &Value) -> bool {
    row.get("type").and_then(Value::as_str) == Some("PLANNER_RESPONSE")
        && row.get("tool_calls").is_none()
        && row.get("content").is_none()
}

fn decide_inner(snapshot: &IdleSnapshot) -> Result<Decision, &'static str> {
    let transcript = snapshot
        .transcript
        .as_ref()
        .map_err(|_| "transcript unreadable")?;
    // Before the scan, so that a row the scan would close on cannot hide it: an
    // empty last response says the turn goes on, and the answer to that is to do
    // nothing, which holds nothing and so is safe whatever the history says. A
    // last line that is not JSON is left to the scan to close on.
    if transcript
        .lines()
        .next_back()
        .and_then(|line| serde_json::from_str::<Value>(line).ok())
        .is_some_and(|row| is_empty_response(&row))
    {
        return Ok(Decision::TurnContinues);
    }
    let mut last = None;
    let mut running = Vec::new();
    for line in transcript.lines() {
        let v: Value = serde_json::from_str(line).map_err(|_| "invalid transcript")?;
        match v.get("type").and_then(Value::as_str) {
            // A value is known here only when the conversation was measured to go
            // on after a step that carried it, with nothing waited for to
            // report that step finished (macOS): `ERROR_MESSAGE` is agy retrying
            // an empty model output, and was `DONE` all three times (agy version
            // not settled); `CANCELED` is an Esc during a tool and `ERROR` an MCP
            // tool answering with an error (agy 1.5.32). Any other type or status
            // stays unknown, and an unknown row closes the whole transcript for
            // good, since every line is read, except when the last line is an empty
            // response, which was judged above before any line was read.
            Some("USER_INPUT" | "SYSTEM_MESSAGE") => {}
            Some("ERROR_MESSAGE") if v.get("status").and_then(Value::as_str) == Some("DONE") => {}
            Some("PLANNER_RESPONSE") => {
                if v.get("tool_calls").is_some_and(|calls| !calls.is_array()) {
                    return Err("invalid tool calls");
                }
            }
            Some("GENERIC") => match v.get("status").and_then(Value::as_str) {
                Some("DONE" | "CANCELED" | "ERROR") => {}
                Some("RUNNING") => running.push(
                    v.get("step_index")
                        .and_then(Value::as_u64)
                        .ok_or("missing step index")?,
                ),
                _ => return Err("unknown status"),
            },
            _ => return Err("unknown transcript type"),
        }
        last = Some(v);
    }
    let last = last.ok_or("empty transcript")?;
    if last.get("type").and_then(Value::as_str) != Some("PLANNER_RESPONSE") {
        return Err("not a final response");
    }
    if last
        .get("tool_calls")
        .and_then(Value::as_array)
        .is_some_and(|calls| !calls.is_empty())
    {
        return Ok(Decision::ToolCallTurn);
    }
    let senders = messages(&snapshot.messages)?;
    for index in running {
        if !senders.contains(&format!("{}/task-{index}", snapshot.conversation)) {
            return Err("unfinished task");
        }
    }
    for data in snapshot
        .subagents
        .as_ref()
        .map_err(|_| "subagents unreadable")?
    {
        let v: Value = serde_json::from_str(data).map_err(|_| "invalid subagent")?;
        let id = v
            .get("conversationId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or("invalid subagent id")?;
        if !senders.contains(id) {
            return Err("unfinished subagent");
        }
    }
    Ok(Decision::Idle)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(transcript: &str) -> IdleSnapshot {
        IdleSnapshot {
            conversation: "conv".into(),
            transcript: Ok(transcript.into()),
            messages: MessageSnapshot {
                undelivered: Ok(false),
                messages: Ok(vec![]),
                read: Ok(None),
            },
            subagents: Ok(vec![]),
        }
    }
    const FINAL: &str = r#"{"type":"PLANNER_RESPONSE","content":"done"}"#;
    fn stopped(s: &IdleSnapshot) {
        assert!(matches!(decide(s), Decision::NotIdle(_)));
    }
    #[test]
    fn accepts_final_and_completed_children() {
        assert_eq!(decide(&snapshot(FINAL)), Decision::Idle);
        let mut s = snapshot(concat!(
            "{\"type\":\"GENERIC\",\"status\":\"RUNNING\",\"step_index\":1}\n",
            "{\"type\":\"GENERIC\",\"status\":\"RUNNING\",\"step_index\":2}\n",
            "{\"type\":\"PLANNER_RESPONSE\",\"content\":\"done\"}"
        ));
        s.messages.messages = Ok(vec![
            ("a".into(), r#"{"sender":"conv/task-1"}"#.into()),
            ("b".into(), r#"{"sender":"conv/task-2"}"#.into()),
            ("c".into(), r#"{"sender":"sub"}"#.into()),
        ]);
        s.messages.read = Ok(Some(r#"{"a":true,"b":true,"c":true}"#.into()));
        s.subagents = Ok(vec![r#"{"conversationId":"sub"}"#.into()]);
        assert_eq!(decide(&s), Decision::Idle);
    }
    #[test]
    fn malformed_transcripts_fail_closed() {
        for text in [
            "",
            "{",
            "{}",
            r#"{"type":"OTHER"}"#,
            "{\"type\":\"GENERIC\",\"status\":\"OTHER\"}\n{\"type\":\"PLANNER_RESPONSE\",\"content\":\"done\"}",
            "{\"type\":\"GENERIC\",\"status\":\"RUNNING\"}\n{\"type\":\"PLANNER_RESPONSE\",\"content\":\"done\"}",
            "{\"type\":\"GENERIC\",\"status\":\"RUNNING\",\"step_index\":1}\n{\"type\":\"PLANNER_RESPONSE\",\"content\":\"done\"}",
            r#"{"type":"PLANNER_RESPONSE","tool_calls":null}"#,
        ] {
            stopped(&snapshot(text));
        }
        let mut s = snapshot(FINAL);
        s.transcript = Err(());
        stopped(&s);
        assert_eq!(
            decide(&snapshot(
                r#"{"type":"PLANNER_RESPONSE","tool_calls":[{}]}"#
            )),
            Decision::ToolCallTurn
        );
    }
    #[test]
    fn malformed_or_pending_messages_and_subagents_fail_closed() {
        let mut s = snapshot(FINAL);
        s.messages.undelivered = Ok(true);
        stopped(&s);
        assert!(pending(&s.messages));
        let mut s = snapshot(FINAL);
        s.messages.read = Ok(Some("{".into()));
        stopped(&s);
        assert!(pending(&s.messages));
        let mut s = snapshot(FINAL);
        s.messages.messages = Ok(vec![("a".into(), "{".into())]);
        stopped(&s);
        assert!(pending(&s.messages));
        let mut s = snapshot(FINAL);
        s.messages.messages = Ok(vec![("a".into(), r#"{"sender":"x"}"#.into())]);
        stopped(&s);
        assert!(pending(&s.messages));
        let mut s = snapshot(FINAL);
        s.subagents = Ok(vec!["{".into()]);
        stopped(&s);
        let mut s = snapshot(FINAL);
        s.subagents = Ok(vec![r#"{"conversationId":"x"}"#.into()]);
        stopped(&s);
    }
    #[test]
    fn rows_measured_on_macos_do_not_close_the_transcript() {
        let tool_error = r#"{"type":"GENERIC","status":"ERROR","error":"e","content":"c"}"#;
        let canceled = r#"{"type":"GENERIC","status":"CANCELED","content":"c"}"#;
        let retry = r#"{"type":"ERROR_MESSAGE","status":"DONE","content":"Error: e"}"#;
        let lines = [tool_error, canceled, retry, FINAL].join("\n");
        assert_eq!(decide(&snapshot(&lines)), Decision::Idle);
        // In any order, and with the ordinary rows between them.
        let lines = [
            retry,
            r#"{"type":"USER_INPUT"}"#,
            canceled,
            r#"{"type":"GENERIC","status":"DONE"}"#,
            tool_error,
            FINAL,
        ]
        .join("\n");
        assert_eq!(decide(&snapshot(&lines)), Decision::Idle);
    }

    #[test]
    fn an_error_message_as_the_last_line_is_not_a_final_response() {
        let retry = r#"{"type":"ERROR_MESSAGE","status":"DONE"}"#;
        assert_eq!(
            decide(&snapshot(&[FINAL, retry].join("\n"))),
            Decision::NotIdle("not a final response")
        );
        // Neutral only with the status that was measured: any other closes.
        for status in ["OTHER", "RUNNING", "ERROR"] {
            let odd = format!(r#"{{"type":"ERROR_MESSAGE","status":"{status}"}}"#);
            assert_eq!(
                decide(&snapshot(&[odd.as_str(), FINAL].join("\n"))),
                Decision::NotIdle("unknown transcript type")
            );
        }
        let no_status = r#"{"type":"ERROR_MESSAGE"}"#;
        stopped(&snapshot(&[no_status, FINAL].join("\n")));
    }

    #[test]
    fn a_running_step_is_judged_as_before_after_the_new_statuses() {
        let canceled = r#"{"type":"GENERIC","status":"CANCELED"}"#;
        let tool_error = r#"{"type":"GENERIC","status":"ERROR"}"#;
        let running = r#"{"type":"GENERIC","status":"RUNNING","step_index":3}"#;
        for before in [canceled, tool_error] {
            let lines = [before, running, FINAL].join("\n");
            assert_eq!(
                decide(&snapshot(&lines)),
                Decision::NotIdle("unfinished task")
            );
            let mut s = snapshot(&lines);
            s.messages.messages = Ok(vec![("a".into(), r#"{"sender":"conv/task-3"}"#.into())]);
            s.messages.read = Ok(Some(r#"{"a":true}"#.into()));
            assert_eq!(decide(&s), Decision::Idle);
        }
        stopped(&snapshot(
            "{\"type\":\"GENERIC\",\"status\":\"CANCELED\"}\n{\"type\":\"GENERIC\",\"status\":\"OTHER\"}\n{\"type\":\"PLANNER_RESPONSE\",\"content\":\"done\"}",
        ));
    }

    #[test]
    fn a_last_response_with_neither_content_nor_tool_calls_is_a_turn_that_goes_on() {
        let empty = r#"{"type":"PLANNER_RESPONSE","thinking":"t"}"#;
        assert_eq!(decide(&snapshot(empty)), Decision::TurnContinues);
        assert_eq!(
            decide(&snapshot(&[FINAL, empty].join("\n"))),
            Decision::TurnContinues
        );
        // Judged by the keys: either one makes it an ordinary last response.
        assert_eq!(
            decide(&snapshot(r#"{"type":"PLANNER_RESPONSE","content":""}"#)),
            Decision::Idle
        );
        assert_eq!(
            decide(&snapshot(r#"{"type":"PLANNER_RESPONSE","tool_calls":[]}"#)),
            Decision::Idle
        );
        // Only the last line counts: an empty response the turn went past is history.
        assert_eq!(
            decide(&snapshot(&[empty, FINAL].join("\n"))),
            Decision::Idle
        );
        // A row that is not a response is still not a final one, whatever follows.
        let retry = r#"{"type":"ERROR_MESSAGE","status":"DONE"}"#;
        assert_eq!(
            decide(&snapshot(&[empty, retry].join("\n"))),
            Decision::NotIdle("not a final response")
        );
    }

    #[test]
    fn an_empty_last_response_is_a_turn_that_goes_on_whatever_comes_before_it() {
        let empty = r#"{"type":"PLANNER_RESPONSE","thinking":"t"}"#;
        for before in [
            r#"{"type":"OTHER"}"#,
            r#"{"type":"GENERIC","status":"OTHER"}"#,
            "{",
            r#"{"type":"PLANNER_RESPONSE","tool_calls":null}"#,
        ] {
            assert_eq!(
                decide(&snapshot(&[before, empty].join("\n"))),
                Decision::TurnContinues,
                "{before}"
            );
        }
        // Only a last line that is JSON can say it; one that is not is left to the
        // scan, which closes on it.
        assert_eq!(
            decide(&snapshot(&[empty, "{"].join("\n"))),
            Decision::NotIdle("invalid transcript")
        );
        // A last response with tool_calls keeps its place, after the scan.
        assert_eq!(
            decide(&snapshot(
                &[
                    r#"{"type":"OTHER"}"#,
                    r#"{"type":"PLANNER_RESPONSE","tool_calls":[{}]}"#
                ]
                .join("\n")
            )),
            Decision::NotIdle("unknown transcript type")
        );
    }
}
