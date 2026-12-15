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

fn decide_inner(snapshot: &IdleSnapshot) -> Result<Decision, &'static str> {
    let transcript = snapshot
        .transcript
        .as_ref()
        .map_err(|_| "transcript unreadable")?;
    let mut last = None;
    let mut running = Vec::new();
    for line in transcript.lines() {
        let v: Value = serde_json::from_str(line).map_err(|_| "invalid transcript")?;
        match v.get("type").and_then(Value::as_str) {
            Some("USER_INPUT" | "SYSTEM_MESSAGE") => {}
            Some("PLANNER_RESPONSE") => {
                if v.get("tool_calls").is_some_and(|calls| !calls.is_array()) {
                    return Err("invalid tool calls");
                }
            }
            Some("GENERIC") => match v.get("status").and_then(Value::as_str) {
                Some("DONE") => {}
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
    const FINAL: &str = r#"{"type":"PLANNER_RESPONSE"}"#;
    fn stopped(s: &IdleSnapshot) {
        assert!(matches!(decide(s), Decision::NotIdle(_)));
    }
    #[test]
    fn accepts_final_and_completed_children() {
        assert_eq!(decide(&snapshot(FINAL)), Decision::Idle);
        let mut s = snapshot(concat!(
            "{\"type\":\"GENERIC\",\"status\":\"RUNNING\",\"step_index\":1}\n",
            "{\"type\":\"GENERIC\",\"status\":\"RUNNING\",\"step_index\":2}\n",
            "{\"type\":\"PLANNER_RESPONSE\"}"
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
            "{\"type\":\"GENERIC\",\"status\":\"OTHER\"}\n{\"type\":\"PLANNER_RESPONSE\"}",
            "{\"type\":\"GENERIC\",\"status\":\"RUNNING\"}\n{\"type\":\"PLANNER_RESPONSE\"}",
            "{\"type\":\"GENERIC\",\"status\":\"RUNNING\",\"step_index\":1}\n{\"type\":\"PLANNER_RESPONSE\"}",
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
}
