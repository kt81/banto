//! What `logs/wake.log` says: one line per step in the life of a Claude wake
//! waiter (`banto _wake`) and per step the UI takes about a wake.
//!
//! A waiter that dies leaves nothing behind and the member simply stops being
//! woken, so the record has to be written while it can still be.
//!
//! As in [`crate::pane_log`], no field takes message text. The one free text is
//! a store error's own, cut to one short line and written last.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::engine::SessionKey;
use crate::model::{BrigadeId, MemberToken};
use crate::pane_log::{id, token};

const MAX_ERROR_CHARS: usize = 200;

/// A step the UI takes about a member's wake.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WakeNote {
    pub brigade_id: BrigadeId,
    pub token: MemberToken,
    pub step: WakeStep,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum WakeStep {
    /// The wake went out: written to the store for the waiter, or handed to
    /// `codex queue`.
    Issued {
        attempt: u32,
    },
    IssueFailed,
    Received,
    /// The mail a wake was out for was read before its receipt was seen.
    MailRead,
    Held {
        cause: String,
    },
    /// No further wake goes out for this batch of mail.
    AttemptsUsedUp,
    /// The tile's `unread mail` mark ([`crate::unread_mail`]) went up.
    UnreadMailMarked,
    UnreadMailCleared,
}

/// What a waiter keeps of its hook's stdin JSON.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HookInput {
    pub event: Option<String>,
    pub source: Option<String>,
    pub session_id: Option<String>,
}

impl HookInput {
    pub fn from_value(value: &Value) -> Self {
        let field = |name| value.get(name).and_then(Value::as_str).map(str::to_string);
        Self {
            event: field("hook_event_name"),
            source: field("source"),
            session_id: field("session_id"),
        }
    }
}

/// How a waiter ended. A kill it cannot catch has no line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaiterEnd<'a> {
    Delivered,
    /// A later waiter of the same member holds the wait now.
    Superseded,
    MemberGone,
    GaveUp(&'a str),
    /// `SIGTERM`, which is how Claude ends a hook at its `timeout`.
    Signalled,
    Panicked,
}

/// Who a waiter is: on every one of its lines, since several write to one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaiterId<'a> {
    pub brigade_id: BrigadeId,
    pub token: &'a str,
    /// Absent until the store has handed one out.
    pub generation: Option<i64>,
    pub pid: u32,
}

impl WaiterId<'_> {
    fn line(&self, wall_ms: u128, kind: &str) -> String {
        let mut line = format!(
            "{wall_ms} wake {kind} brigade={} member={} pid={}",
            self.brigade_id,
            token(self.token),
            self.pid
        );
        if let Some(generation) = self.generation {
            line.push_str(&format!(" generation={generation}"));
        }
        line
    }
}

pub fn armed_line(wall_ms: u128, waiter: &WaiterId<'_>, input: &HookInput) -> String {
    let mut line = waiter.line(wall_ms, "armed");
    for (name, value) in [("event", &input.event), ("source", &input.source)] {
        if let Some(value) = value {
            line.push_str(&format!(" {name}={}", token(value)));
        }
    }
    if let Some(session_id) = &input.session_id {
        let shown = SessionKey::from_id(session_id).log_id();
        line.push_str(&format!(" session={}", id(&shown)));
    }
    line
}

/// A poll that failed and will be tried again, written once per waiter.
pub fn poll_error_line(wall_ms: u128, waiter: &WaiterId<'_>, error: &str) -> String {
    format!(
        "{} error={}",
        waiter.line(wall_ms, "poll_error"),
        one_line(error)
    )
}

/// `failed_polls` is how many polls failed over the whole wait.
pub fn end_line(
    wall_ms: u128,
    waiter: &WaiterId<'_>,
    end: WaiterEnd<'_>,
    failed_polls: u64,
) -> String {
    let kind = match end {
        WaiterEnd::Delivered => "delivered",
        WaiterEnd::Superseded => "superseded",
        WaiterEnd::MemberGone => "member_gone",
        WaiterEnd::GaveUp(_) => "gave_up",
        WaiterEnd::Signalled => "signalled",
        WaiterEnd::Panicked => "panicked",
    };
    let mut line = waiter.line(wall_ms, kind);
    if failed_polls > 0 {
        line.push_str(&format!(" failed_polls={failed_polls}"));
    }
    if let WaiterEnd::GaveUp(error) = end {
        line.push_str(&format!(" error={}", one_line(error)));
    }
    line
}

pub fn note_line(wall_ms: u128, note: &WakeNote) -> String {
    let (kind, extra) = match &note.step {
        WakeStep::Issued { attempt } => ("issued", format!(" attempt={attempt}")),
        WakeStep::IssueFailed => ("issue_failed", String::new()),
        WakeStep::Received => ("received", String::new()),
        WakeStep::MailRead => ("read", String::new()),
        WakeStep::Held { cause } => ("held", format!(" cause={}", token(cause))),
        WakeStep::AttemptsUsedUp => ("attempts_used_up", String::new()),
        WakeStep::UnreadMailMarked => ("unread_mail_marked", String::new()),
        WakeStep::UnreadMailCleared => ("unread_mail_cleared", String::new()),
    };
    format!(
        "{wall_ms} wake {kind} brigade={} member={}{extra}",
        note.brigade_id,
        token(&note.token)
    )
}

fn one_line(text: &str) -> String {
    text.chars()
        .take(MAX_ERROR_CHARS)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const WAITER: WaiterId<'static> = WaiterId {
        brigade_id: 3,
        token: "worker-1",
        generation: Some(7),
        pid: 42,
    };

    #[test]
    fn the_armed_line_keeps_three_fields_of_the_hook_input_and_nothing_else() {
        let input = HookInput::from_value(&json!({
            "hook_event_name": "SessionStart",
            "source": "resume",
            "session_id": "00000000-1111-2222-3333-444444444444",
            "last_assistant_message": "synthetic secret",
            "cwd": "/synthetic/place",
        }));
        let line = armed_line(1000, &WAITER, &input);
        assert!(line.starts_with(
            "1000 wake armed brigade=3 member=worker-1 pid=42 generation=7 \
             event=SessionStart source=resume session="
        ));
        assert!(!line.contains("synthetic"), "{line}");
    }

    #[test]
    fn a_field_that_is_not_a_plain_token_is_not_written() {
        let input = HookInput::from_value(&json!({
            "hook_event_name": "two words\nand a line",
            "source": 5,
        }));
        assert_eq!(
            armed_line(1, &WAITER, &input),
            "1 wake armed brigade=3 member=worker-1 pid=42 generation=7 event=?"
        );
    }

    #[test]
    fn an_error_is_one_bounded_line_and_comes_last() {
        let error = format!("first\nsecond {}", "x".repeat(500));
        let line = end_line(1, &WAITER, WaiterEnd::GaveUp(&error), 2);
        assert!(!line.contains('\n'));
        let (head, tail) = line.split_once(" error=").unwrap();
        assert_eq!(
            head,
            "1 wake gave_up brigade=3 member=worker-1 pid=42 generation=7 failed_polls=2"
        );
        assert_eq!(tail.chars().count(), MAX_ERROR_CHARS);
    }
}
