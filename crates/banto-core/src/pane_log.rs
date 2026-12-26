//! The lines of the pane lifecycle log (`panes.log`), as pure values.
//!
//! The UI writes these lines through `banto-io`'s `pane_log`; nothing here reads
//! a clock or touches a file. A line is built only from fixed words, integers,
//! yes/no flags and identifiers that have passed [`token`] or [`id`]. No field
//! takes operator text: a title, a path, an error message, a pane's bytes or a
//! keystroke has no argument to go into. `every_text_carrying_variant_leaves_its_marker_out`
//! holds that property for each Event and Cmd that carries such text.
//!
//! Which Events and Cmds are written is decided by the exhaustive matches in this
//! file, with no wildcard arm, so a new variant does not compile until someone
//! has decided whether it is logged. That decision is recorded in
//! `docs/DISCIPLINE.md` §6.2.

use std::collections::HashMap;
use std::fmt::Display;
use std::hash::Hash;

use crate::crit;
use crate::engine::{Cmd, Event, GoinkyoLook, GoinkyoRow, SessionKey, StoreIntent};
use crate::model::{AgentKind, BrigadeId, MemberToken, PtyExitReason, Quiescence};

/// No line is longer than this. A line over it loses its trailing fields, whole
/// (see [`Line::render`]). The prefix, the kind, a `key=` and a `by=` are placed
/// first wherever a line has them, and at their longest they come to about 220
/// bytes, so the cut never removes them.
pub const MAX_LINE_BYTES: usize = 300;

/// Lines admitted per window of one minute; see [`RateLimit`].
pub const RATE_LIMIT_PER_MINUTE: u32 = 200;

/// The length of the window [`RateLimit`] counts in. Public so that a test that
/// drives the rate limit by hand does not have to repeat the number.
pub const WINDOW_MS: u128 = 60_000;
const UNKNOWN: &str = "?";
const MAX_TOKEN_CHARS: usize = 40;
const MAX_ID_CHARS: usize = 64;

/// The types a [`Line`] writes as a number. Integers only: a number field is
/// digits, so nothing that could carry operator text can stand in for one.
pub trait Integer: Display {}

macro_rules! integers {
    ($($ty:ty)*) => {$(
        impl Integer for $ty {}
        impl Integer for &$ty {}
    )*};
}
integers!(i8 i16 i32 i64 i128 isize u8 u16 u32 u64 u128 usize);

/// One line of the log, before its time prefix: a kind word and `name=value`
/// fields. Built only through the methods below.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    kind: &'static str,
    fields: String,
}

impl Line {
    pub fn new(kind: &'static str) -> Self {
        Self {
            kind,
            fields: String::new(),
        }
    }

    pub fn word(self, name: &'static str, value: &'static str) -> Self {
        self.push(name, value.to_string())
    }

    pub fn num<T: Integer>(self, name: &'static str, value: T) -> Self {
        self.push(name, value.to_string())
    }

    pub fn flag(self, name: &'static str, yes: bool) -> Self {
        self.word(name, if yes { "yes" } else { "no" })
    }

    pub fn token(self, name: &'static str, value: &str) -> Self {
        self.push(name, token(value))
    }

    pub fn key(self, name: &'static str, key: &SessionKey) -> Self {
        self.push(name, id(&key.log_id()))
    }

    /// A session id as the log names every session: through [`SessionKey::log_id`].
    pub fn session(self, name: &'static str, session_id: &str) -> Self {
        self.push(name, id(&SessionKey::from_id(session_id).log_id()))
    }

    fn push(mut self, name: &'static str, value: String) -> Self {
        self.fields.push(' ');
        self.fields.push_str(name);
        self.fields.push('=');
        self.fields.push_str(&value);
        self
    }

    /// The line as written, with its wall clock and its offset from the start of
    /// the UI process. A line over [`MAX_LINE_BYTES`] is cut back to the last
    /// space that fits. No field holds a space, so that drops whole trailing
    /// fields and never part of one.
    pub fn render(&self, wall_ms: u128, since_ms: u128) -> String {
        let mut text = format!("{wall_ms} panes +{since_ms}ms {}{}", self.kind, self.fields);
        if text.len() > MAX_LINE_BYTES {
            let mut end = MAX_LINE_BYTES;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            let cut = text[..end].rfind(' ').unwrap_or(0);
            text.truncate(cut);
        }
        text
    }

    /// The line without its time prefix: what two writes of the same state
    /// compare equal on.
    pub fn body(&self) -> String {
        format!("{}{}", self.kind, self.fields)
    }
}

/// An operator-chosen or externally-produced word, kept only when it is a plain
/// token: letters, digits, `_`, `.`, `-`, at most [`MAX_TOKEN_CHARS`].
pub(crate) fn token(value: &str) -> String {
    let plain = !value.is_empty()
        && value.chars().count() <= MAX_TOKEN_CHARS
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'));
    if plain {
        value.to_string()
    } else {
        UNKNOWN.to_string()
    }
}

/// An identifier as a session key's log form may carry it: a token that may also
/// hold `:` (the `new::` and `new-worker::` placeholders), at most
/// [`MAX_ID_CHARS`].
pub(crate) fn id(value: &str) -> String {
    let plain = !value.is_empty()
        && value.chars().count() <= MAX_ID_CHARS
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-' | ':'));
    if plain {
        value.to_string()
    } else {
        UNKNOWN.to_string()
    }
}

/// What the shell adds to an Event that the Event does not carry: the pane's
/// process id, which only the shell holds, and the facts [`PaneFacts`] reads
/// from state before the Event is folded.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PaneFacts {
    /// Whether an exit of this pane was asked for: a kill the shell sent.
    pub asked: bool,
    pub member: Option<(BrigadeId, MemberToken)>,
    pub pid: Option<u32>,
    /// What the pane's activity read as just before the Event, by the reading the
    /// quit question and the tiles use. `None` for an Event that reads no pane.
    pub was: Option<Quiescence>,
    /// Milliseconds since the operator last gave the pane a key or a paste, when
    /// the state still holds a stamp for it.
    pub input_ago_ms: Option<u128>,
}

/// What the shell adds to a Cmd: whether the pane's key held a handle before
/// the Cmd ran, and (for an open) whether the open replaced one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CmdFacts {
    pub handle_present: bool,
    pub replaced: bool,
    /// The pid of the handle an open left under its key, for the lines that name it.
    pub pid: Option<u32>,
}

/// The line for the start of the UI process.
pub fn start_line(version: &str, commit: &str, dirty: &str, schema: i64, pid: u32) -> Line {
    Line::new("start")
        .token("version", version)
        .token("commit", commit)
        .token("dirty", dirty)
        .num("schema", schema)
        .num("pid", pid)
}

/// The Event's variant name, as the `by=` field of the Cmds it produced names it.
/// Exhaustive: a variant added to [`Event`] needs a name here.
pub fn event_name(ev: &Event) -> &'static str {
    match ev {
        Event::Input(_) => "Input",
        Event::Resized { .. } => "Resized",
        Event::PtyOutput { .. } => "PtyOutput",
        Event::PtyExited { .. } => "PtyExited",
        Event::PtyOutputLost { .. } => "PtyOutputLost",
        Event::PtyWriteDropped { .. } => "PtyWriteDropped",
        Event::NewSessionCwdChecked { .. } => "NewSessionCwdChecked",
        Event::NewSessionDirsListed { .. } => "NewSessionDirsListed",
        Event::Spawned { .. } => "Spawned",
        Event::SpawnFailed { .. } => "SpawnFailed",
        Event::RowsLoaded { .. } => "RowsLoaded",
        Event::ProductsUnreadable { .. } => "ProductsUnreadable",
        Event::DiscoveryResult { .. } => "DiscoveryResult",
        Event::AgyIndexRead { .. } => "AgyIndexRead",
        Event::AgyIndexUnreadable { .. } => "AgyIndexUnreadable",
        Event::ClaudeWorkerDirectoryUntrusted { .. } => "ClaudeWorkerDirectoryUntrusted",
        Event::ArchiveDone { .. } => "ArchiveDone",
        Event::UnarchiveDone { .. } => "UnarchiveDone",
        Event::GroupJoinDone { .. } => "GroupJoinDone",
        Event::GroupRenameDone { .. } => "GroupRenameDone",
        Event::GroupDeleteDone { .. } => "GroupDeleteDone",
        Event::BrigadeReadingRead { .. } => "BrigadeReadingRead",
        Event::MembershipResolved { .. } => "MembershipResolved",
        Event::SidebarWidthLoaded { .. } => "SidebarWidthLoaded",
        Event::BellWhenFocusedLoaded { .. } => "BellWhenFocusedLoaded",
        Event::LastWorkerAgentLoaded { .. } => "LastWorkerAgentLoaded",
        Event::StartupNotices { .. } => "StartupNotices",
        Event::CodexTrustChecked { .. } => "CodexTrustChecked",
        Event::CodexCatalogRead { .. } => "CodexCatalogRead",
        Event::AgyInstallRead { .. } => "AgyInstallRead",
        Event::SharedMemoryUnavailable { .. } => "SharedMemoryUnavailable",
        Event::AgyPresenceRead { .. } => "AgyPresenceRead",
        Event::AgyWorkspaceTrustRead { .. } => "AgyWorkspaceTrustRead",
        Event::AgyLaunchStamped { .. } => "AgyLaunchStamped",
        Event::AgyWorkerBindingRead { .. } => "AgyWorkerBindingRead",
        Event::CodexMessageQueued { .. } => "CodexMessageQueued",
        Event::ClaudeWakeIssued { .. } => "ClaudeWakeIssued",
        Event::PreferenceSaveFailed { .. } => "PreferenceSaveFailed",
        Event::BrigadeFormed { .. } => "BrigadeFormed",
        Event::WorkerAdded { .. } => "WorkerAdded",
        Event::Disbanded { .. } => "Disbanded",
        Event::WorkerDismissed { .. } => "WorkerDismissed",
        Event::ExitedWorkerDismissed { .. } => "ExitedWorkerDismissed",
        Event::MemberSessionRecorded { .. } => "MemberSessionRecorded",
        Event::MemberSessionForked { .. } => "MemberSessionForked",
        Event::PaneSessionMoved { .. } => "PaneSessionMoved",
        Event::Tick { .. } => "Tick",
        Event::QuiescenceSampled { .. } => "QuiescenceSampled",
        Event::GoinkyoAwaitingSpawn { .. } => "GoinkyoAwaitingSpawn",
        Event::PlannerObserved { .. } => "PlannerObserved",
        Event::WorkersObserved { .. } => "WorkersObserved",
        Event::PlannerClosed { .. } => "PlannerClosed",
        Event::PlanApprovalAnswered { .. } => "PlanApprovalAnswered",
        Event::CritClientEnded { .. } => "CritClientEnded",
        Event::CritListened { .. } => "CritListened",
        Event::CritBrowserOpened { .. } => "CritBrowserOpened",
        Event::CritCommentsRead { .. } => "CritCommentsRead",
        Event::CritDraftRead { .. } => "CritDraftRead",
        Event::PlanReviewSent { .. } => "PlanReviewSent",
        Event::WindowFocusChanged { .. } => "WindowFocusChanged",
    }
}

/// The pane whose facts the log reads before an Event is folded, for the Events
/// that are about one pane's exit or spawn: the pid and the member, which
/// [`PaneFacts`] carries. Exhaustive, as [`event_name`] is.
pub fn pane_facts_key(ev: &Event) -> Option<&SessionKey> {
    match ev {
        Event::PtyExited { key, .. }
        | Event::PtyOutputLost { key }
        | Event::PtyWriteDropped { key }
        | Event::Spawned { key, .. }
        | Event::SpawnFailed { key, .. } => Some(key),
        Event::Input(_)
        | Event::Resized { .. }
        | Event::PtyOutput { .. }
        | Event::NewSessionCwdChecked { .. }
        | Event::NewSessionDirsListed { .. }
        | Event::RowsLoaded { .. }
        | Event::ProductsUnreadable { .. }
        | Event::DiscoveryResult { .. }
        | Event::AgyIndexRead { .. }
        | Event::AgyIndexUnreadable { .. }
        | Event::ClaudeWorkerDirectoryUntrusted { .. }
        | Event::ArchiveDone { .. }
        | Event::UnarchiveDone { .. }
        | Event::GroupJoinDone { .. }
        | Event::GroupRenameDone { .. }
        | Event::GroupDeleteDone { .. }
        | Event::MembershipResolved { .. }
        | Event::BrigadeReadingRead { .. }
        | Event::SidebarWidthLoaded { .. }
        | Event::BellWhenFocusedLoaded { .. }
        | Event::LastWorkerAgentLoaded { .. }
        | Event::StartupNotices { .. }
        | Event::CodexTrustChecked { .. }
        | Event::CodexCatalogRead { .. }
        | Event::AgyInstallRead { .. }
        | Event::AgyPresenceRead { .. }
        | Event::AgyWorkspaceTrustRead { .. }
        | Event::AgyLaunchStamped { .. }
        | Event::AgyWorkerBindingRead { .. }
        | Event::SharedMemoryUnavailable { .. }
        | Event::CodexMessageQueued { .. }
        | Event::ClaudeWakeIssued { .. }
        | Event::PreferenceSaveFailed { .. }
        | Event::BrigadeFormed { .. }
        | Event::WorkerAdded { .. }
        | Event::Disbanded { .. }
        | Event::WorkerDismissed { .. }
        | Event::ExitedWorkerDismissed { .. }
        | Event::MemberSessionRecorded { .. }
        | Event::MemberSessionForked { .. }
        | Event::PaneSessionMoved { .. }
        | Event::Tick { .. }
        | Event::QuiescenceSampled { .. }
        | Event::GoinkyoAwaitingSpawn { .. }
        | Event::PlannerObserved { .. }
        | Event::WorkersObserved { .. }
        | Event::PlannerClosed { .. }
        | Event::PlanApprovalAnswered { .. }
        | Event::CritClientEnded { .. }
        | Event::CritListened { .. }
        | Event::CritBrowserOpened { .. }
        | Event::CritCommentsRead { .. }
        | Event::CritDraftRead { .. }
        | Event::PlanReviewSent { .. }
        | Event::WindowFocusChanged { .. } => None,
    }
}

/// The lines an Event is written as: none for an Event the log does not record,
/// one for most, and one per roster entry for a membership resolution. Nothing
/// is written per tick, per output chunk or per key.
///
/// Exhaustive, as [`event_name`] is.
pub fn event_lines(ev: &Event, facts: &PaneFacts) -> Vec<Line> {
    match ev {
        Event::PtyExited { key, reason } => vec![
            with_member(
                with_pid(Line::new("PtyExited").key("key", key), facts.pid),
                &facts.member,
            )
            .flag("asked", facts.asked)
            .word("was", was_word(facts.was))
            .input_ago(facts.input_ago_ms)
            .exit(reason.as_ref()),
        ],
        Event::PtyOutputLost { key } => vec![with_member(
            Line::new("PtyOutputLost").key("key", key),
            &facts.member,
        )],
        Event::PtyWriteDropped { key } => vec![with_member(
            Line::new("PtyWriteDropped").key("key", key),
            &facts.member,
        )],
        Event::Spawned { key, agent } => vec![with_pid(
            Line::new("Spawned")
                .key("key", key)
                .word("agent", agent_word(*agent)),
            facts.pid,
        )],
        Event::SharedMemoryUnavailable { key, reason } => vec![
            Line::new("SharedMemoryUnavailable")
                .key("key", key)
                .word("reason", reason.as_word()),
        ],
        Event::SpawnFailed {
            key,
            refusal,
            os_error,
            ..
        } => vec![
            Line::new("SpawnFailed")
                .key("key", key)
                .word("refusal", refusal.as_word())
                .os_error(*os_error),
        ],
        // Counts only. What the rows held is what the pane's folder was.
        Event::AgyIndexRead { panes, rows, ids } => vec![
            Line::new("AgyIndexRead")
                .num("panes", panes.len())
                .num("rows", rows.len())
                .num("ids", ids.len())
                .num("open", rows.iter().filter(|row| row.open).count()),
        ],
        // Where the read failed, as fixed words and SQLite's code, never its
        // message: that can name a path.
        Event::AgyIndexUnreadable { panes, failure } => vec![
            Line::new("AgyIndexUnreadable")
                .num("panes", panes.len())
                .agy_index_failure(*failure),
        ],
        Event::DiscoveryResult {
            key,
            session_id,
            member,
        } => vec![with_member(
            Line::new("DiscoveryResult")
                .key("key", key)
                .session("session", session_id),
            member,
        )],
        Event::MemberSessionForked {
            brigade_id,
            token,
            old_id,
            new_id,
            held_by_row,
        } => vec![
            Line::new("MemberSessionForked")
                .num("brigade", brigade_id)
                .token("member", token)
                .session("old", old_id)
                .session("new", new_id)
                .flag("held_by_row", *held_by_row),
        ],
        Event::PaneSessionMoved {
            old_id,
            new_id,
            held_by_row,
        } => vec![
            Line::new("PaneSessionMoved")
                .session("old", old_id)
                .session("new", new_id)
                .flag("held_by_row", *held_by_row),
        ],
        Event::MembershipResolved {
            session_id,
            membership,
            members,
            ..
        } => {
            let head = Line::new("MembershipResolved").session("session", session_id);
            let head = match membership {
                Some((brigade_id, token, role)) => head
                    .num("brigade", brigade_id)
                    .token("member", token)
                    .word("role", role.as_token()),
                None => head.word("brigade", "none"),
            };
            let mut lines = vec![head.num("roster", members.as_ref().map_or(0, Vec::len))];
            let brigade = membership.as_ref().map(|(brigade_id, _, _)| *brigade_id);
            for (token, role, member_session) in members.iter().flatten() {
                let line = Line::new("MembershipRoster")
                    .token("member", token)
                    .word("role", role.as_token());
                let line = match brigade {
                    Some(brigade_id) => line.num("brigade", brigade_id),
                    None => line.word("brigade", "none"),
                };
                lines.push(match member_session {
                    Some(session_id) => line.session("member_session", session_id),
                    None => line.word("member_session", "none"),
                });
            }
            lines
        }
        Event::BrigadeFormed { result, .. } => {
            let line = Line::new("BrigadeFormed").flag("ok", result.is_ok());
            vec![match result {
                Ok((brigade_id, tokens)) => {
                    line.num("brigade", brigade_id).num("members", tokens.len())
                }
                Err(_) => line.word("brigade", "none"),
            }]
        }
        Event::WorkerAdded {
            brigade_id,
            worker_agent,
            result,
            ..
        } => vec![
            Line::new("WorkerAdded")
                .num("brigade", brigade_id)
                .word("agent", worker_agent.as_token())
                .flag("ok", result.is_ok()),
        ],
        Event::Disbanded { brigade_id, result } => vec![
            Line::new("Disbanded")
                .num("brigade", brigade_id)
                .flag("ok", result.is_ok()),
        ],
        Event::WorkerDismissed { brigade_id, result } => vec![
            Line::new("WorkerDismissed")
                .num("brigade", brigade_id)
                .flag("ok", result.is_ok()),
        ],
        Event::ExitedWorkerDismissed {
            brigade_id,
            token,
            repeated,
            result,
        } => vec![
            Line::new("ExitedWorkerDismissed")
                .num("brigade", brigade_id)
                .token("member", token)
                .flag("repeated", *repeated)
                .flag("ok", result.is_ok()),
        ],
        Event::AgyWorkerBindingRead {
            brigade_id,
            token,
            result,
            ..
        } => {
            let line = Line::new("AgyWorkerBindingRead")
                .num("brigade", brigade_id)
                .token("member", token);
            vec![match result {
                Ok(Some(conversation)) => line.session("bound", conversation),
                Ok(None) => line.word("bound", "none"),
                Err(_) => line.word("bound", "unreadable"),
            }]
        }
        // What the client came to: `code` with its number, `no_code` for an end with
        // none (a signal, or banto's own stop; a pane line's `exit=none` means
        // something else), `error` when crit could not be started or waited for,
        // and the verdict `read_client_end` made of it. Whether the end was still wanted (a client
        // stopped by banto ends after its stop line, and is then ignored) is the
        // order of the lines, not a field.
        Event::CritClientEnded {
            brigade_id,
            generation,
            result,
        } => {
            let line = Line::new("CritClientEnded")
                .num("brigade", brigade_id)
                .num("generation", generation);
            vec![match result {
                Ok(exit) => {
                    let line = match exit.code {
                        Some(code) => line.word("exit", "code").num("code", code),
                        None => line.word("exit", "no_code"),
                    };
                    line.word(
                        "verdict",
                        match crit::read_client_end(exit.code, &exit.stderr) {
                            crit::ClientEnd::Approved => "approved",
                            crit::ClientEnd::Rejected => "rejected",
                            crit::ClientEnd::Unknown(_) => "none",
                        },
                    )
                }
                Err(_) => line.word("exit", "error").word("verdict", "none"),
            }]
        }
        // What the daemon's listener reported. `CritFinishHeard` is the Finish itself and
        // carries only the verdict (the event's body holds the operator's words and is
        // never read past `approved`); `why` is a short word `read_finish_event` and the
        // shell's handshake chose, never crit's text.
        Event::CritListened {
            brigade_id,
            generation,
            heard,
        } => {
            let line = |kind| {
                Line::new(kind)
                    .num("brigade", brigade_id)
                    .num("generation", generation)
            };
            vec![match heard {
                crit::Listened::Attached => line("CritListening"),
                crit::Listened::Heard(verdict) => line("CritFinishHeard")
                    .word("via", "listener")
                    .flag("approved", *verdict == crit::Verdict::Approved),
                crit::Listened::CannotListen(why) => line("CritCannotListen").token("why", why),
                crit::Listened::Silent(why) => line("CritDaemonSilent").token("why", why),
                crit::Listened::Gone => line("CritDaemonGone"),
            }]
        }
        Event::Input(_)
        | Event::Resized { .. }
        | Event::PtyOutput { .. }
        | Event::NewSessionCwdChecked { .. }
        | Event::NewSessionDirsListed { .. }
        | Event::RowsLoaded { .. }
        | Event::ProductsUnreadable { .. }
        | Event::ClaudeWorkerDirectoryUntrusted { .. }
        | Event::ArchiveDone { .. }
        | Event::UnarchiveDone { .. }
        | Event::GroupJoinDone { .. }
        | Event::GroupRenameDone { .. }
        | Event::GroupDeleteDone { .. }
        | Event::BrigadeReadingRead { .. }
        | Event::SidebarWidthLoaded { .. }
        | Event::BellWhenFocusedLoaded { .. }
        | Event::LastWorkerAgentLoaded { .. }
        | Event::StartupNotices { .. }
        | Event::CodexTrustChecked { .. }
        | Event::CodexCatalogRead { .. }
        | Event::AgyInstallRead { .. }
        | Event::AgyPresenceRead { .. }
        | Event::AgyWorkspaceTrustRead { .. }
        | Event::AgyLaunchStamped { .. }
        | Event::CodexMessageQueued { .. }
        | Event::ClaudeWakeIssued { .. }
        | Event::PreferenceSaveFailed { .. }
        | Event::MemberSessionRecorded { .. }
        | Event::Tick { .. }
        | Event::QuiescenceSampled { .. }
        | Event::GoinkyoAwaitingSpawn { .. }
        | Event::PlannerObserved { .. }
        | Event::WorkersObserved { .. }
        | Event::PlannerClosed { .. }
        | Event::PlanApprovalAnswered { .. }
        | Event::CritBrowserOpened { .. }
        | Event::CritCommentsRead { .. }
        | Event::CritDraftRead { .. }
        | Event::PlanReviewSent { .. }
        | Event::WindowFocusChanged { .. } => Vec::new(),
    }
}

/// The pane a Cmd acts on through its handle, for the Cmds the log writes. Read
/// before the Cmd runs, to say whether the key held a handle.
///
/// Exhaustive, as [`event_name`] is.
pub fn cmd_handle_key(cmd: &Cmd) -> Option<&SessionKey> {
    match cmd {
        Cmd::OpenEmbedded { key, .. }
        | Cmd::OpenCodexTrustPane { key }
        | Cmd::HangUpPty { key }
        | Cmd::KillPty { key } => Some(key),
        Cmd::RekeyPty { from, .. } => Some(from),
        Cmd::Store(_)
        | Cmd::WritePty { .. }
        | Cmd::ResizePty { .. }
        | Cmd::CheckNewSessionCwd { .. }
        | Cmd::ListNewSessionDirs { .. }
        | Cmd::CheckCodexTrust
        | Cmd::ReadCodexCatalog { .. }
        | Cmd::ReadAgyInstall
        | Cmd::ReadAgyPresence { .. }
        | Cmd::ReadAgyWorkspaceTrust { .. }
        | Cmd::ReadAgyWorkerBinding { .. }
        | Cmd::QueueCodexMessage { .. }
        | Cmd::SweepDataDir
        | Cmd::StartCrit { .. }
        | Cmd::ListenCrit { .. }
        | Cmd::StopCrit { .. }
        | Cmd::OpenCritBrowser { .. }
        | Cmd::NoteCritKeyIgnored { .. }
        | Cmd::NoteCritSuperseded { .. }
        | Cmd::ReadCritComments { .. }
        | Cmd::ForwardClipboardToHost { .. }
        | Cmd::RingHostBell { .. }
        | Cmd::NotifyHost { .. }
        | Cmd::NoteWake(_)
        | Cmd::Reload => None,
    }
}

/// Whether the log writes this Cmd. A store intent is written only when
/// [`store_line`] writes it, so the two cannot disagree.
///
/// Exhaustive, as [`event_name`] is.
pub fn is_logged_cmd(cmd: &Cmd) -> bool {
    match cmd {
        Cmd::OpenEmbedded { .. }
        | Cmd::OpenCodexTrustPane { .. }
        | Cmd::HangUpPty { .. }
        | Cmd::KillPty { .. }
        | Cmd::RekeyPty { .. }
        | Cmd::StartCrit { .. }
        | Cmd::ListenCrit { .. }
        | Cmd::StopCrit { .. }
        | Cmd::OpenCritBrowser { .. }
        | Cmd::NoteCritKeyIgnored { .. }
        | Cmd::NoteCritSuperseded { .. } => true,
        Cmd::Store(intent) => store_line(intent, "").is_some(),
        Cmd::WritePty { .. }
        | Cmd::ResizePty { .. }
        | Cmd::CheckNewSessionCwd { .. }
        | Cmd::ListNewSessionDirs { .. }
        | Cmd::CheckCodexTrust
        | Cmd::ReadCodexCatalog { .. }
        | Cmd::ReadAgyInstall
        | Cmd::ReadAgyPresence { .. }
        | Cmd::ReadAgyWorkspaceTrust { .. }
        | Cmd::ReadAgyWorkerBinding { .. }
        | Cmd::QueueCodexMessage { .. }
        | Cmd::SweepDataDir
        | Cmd::ReadCritComments { .. }
        | Cmd::ForwardClipboardToHost { .. }
        | Cmd::RingHostBell { .. }
        | Cmd::NotifyHost { .. }
        | Cmd::NoteWake(_)
        | Cmd::Reload => false,
    }
}

/// The line a Cmd is written as, or `None` for a Cmd the log does not record.
/// `by` is the name of the Event whose update produced the Cmd. It follows the
/// key (or the intent) so that a cut line keeps it.
///
/// Exhaustive, as [`event_name`] is.
pub fn cmd_line(cmd: &Cmd, by: &'static str, facts: CmdFacts) -> Option<Line> {
    let line = match cmd {
        Cmd::OpenEmbedded {
            key,
            target,
            brigade,
            ..
        } => {
            let line = Line::new("OpenEmbedded")
                .key("key", key)
                .word("by", by)
                .word("agent", target.agent.as_token())
                .flag("replaced", facts.replaced);
            let line = match brigade {
                Some((brigade_id, token, role)) => line
                    .num("brigade", brigade_id)
                    .token("member", token)
                    .word("role", role.as_token()),
                None => line.word("brigade", "none"),
            };
            if target.id.is_empty() {
                line.word("session", "none")
            } else {
                line.session("session", &target.id)
            }
        }
        Cmd::OpenCodexTrustPane { key } => with_pid(
            Line::new("OpenCodexTrustPane")
                .key("key", key)
                .word("by", by)
                .flag("replaced", facts.replaced),
            facts.pid,
        ),
        Cmd::HangUpPty { key } => Line::new("HangUpPty")
            .key("key", key)
            .word("by", by)
            .flag("handle", facts.handle_present),
        Cmd::KillPty { key } => Line::new("KillPty")
            .key("key", key)
            .word("by", by)
            .flag("handle", facts.handle_present),
        Cmd::RekeyPty { from, to } => Line::new("RekeyPty")
            .key("from", from)
            .key("to", to)
            .word("by", by)
            .flag("handle", facts.handle_present),
        Cmd::StartCrit {
            brigade_id,
            number,
            version,
            generation,
            no_open,
            ..
        } => {
            let line = Line::new("CritStart")
                .word("by", by)
                .num("brigade", brigade_id)
                .num("plan", number)
                .num("version", version)
                .num("generation", generation);
            // Only the rounds banto starts itself carry the word: they are the
            // ones that move a tab the operator did not ask to be moved.
            if *no_open {
                line.word("follow", "yes")
            } else {
                line
            }
        }
        // The count of rounds a newer draft overtook before their Finish.
        Cmd::NoteCritSuperseded {
            brigade_id,
            number,
            shown,
            draft,
        } => Line::new("CritSuperseded")
            .word("by", by)
            .num("brigade", brigade_id)
            .num("plan", number)
            .num("shown", shown)
            .num("draft", draft),
        Cmd::ListenCrit {
            brigade_id,
            number,
            version,
            generation,
        } => Line::new("CritListen")
            .word("by", by)
            .num("brigade", brigade_id)
            .num("plan", number)
            .num("version", version)
            .num("generation", generation),
        Cmd::StopCrit {
            brigade_id,
            number,
            reason,
        } => Line::new("CritStop")
            .word("by", by)
            .num("brigade", brigade_id)
            .num("plan", number)
            .word("reason", reason.as_word()),
        Cmd::OpenCritBrowser { brigade_id, number } => Line::new("CritReopen")
            .word("by", by)
            .num("brigade", brigade_id)
            .num("plan", number),
        Cmd::NoteCritKeyIgnored { reason } => Line::new("CritKeyIgnored")
            .word("by", by)
            .word("reason", reason.as_word()),
        Cmd::Store(intent) => return store_line(intent, by),
        Cmd::WritePty { .. }
        | Cmd::ResizePty { .. }
        | Cmd::CheckNewSessionCwd { .. }
        | Cmd::ListNewSessionDirs { .. }
        | Cmd::CheckCodexTrust
        | Cmd::ReadCodexCatalog { .. }
        | Cmd::ReadAgyInstall
        | Cmd::ReadAgyPresence { .. }
        | Cmd::ReadAgyWorkspaceTrust { .. }
        | Cmd::ReadAgyWorkerBinding { .. }
        | Cmd::QueueCodexMessage { .. }
        | Cmd::SweepDataDir
        | Cmd::ReadCritComments { .. }
        | Cmd::ForwardClipboardToHost { .. }
        | Cmd::RingHostBell { .. }
        | Cmd::NotifyHost { .. }
        | Cmd::NoteWake(_)
        | Cmd::Reload => return None,
    };
    Some(line)
}

/// The line for a store intent that sets, clears or removes a member's session
/// or row. Every other intent is not written.
///
/// Exhaustive over [`StoreIntent`].
fn store_line(intent: &StoreIntent, by: &'static str) -> Option<Line> {
    let line = match intent {
        StoreIntent::FormBrigade {
            worker_count,
            worker_agent,
            ..
        } => Line::new("Store")
            .word("intent", "FormBrigade")
            .word("by", by)
            .num("workers", worker_count)
            .word("agent", worker_agent.as_token()),
        StoreIntent::AddWorker {
            brigade_id,
            worker_agent,
            ..
        } => Line::new("Store")
            .word("intent", "AddWorker")
            .word("by", by)
            .num("brigade", brigade_id)
            .word("agent", worker_agent.as_token()),
        StoreIntent::Disband { brigade_id } => Line::new("Store")
            .word("intent", "Disband")
            .word("by", by)
            .num("brigade", brigade_id),
        StoreIntent::ClosePlanner { brigade_id } => Line::new("Store")
            .word("intent", "ClosePlanner")
            .word("by", by)
            .num("brigade", brigade_id),
        StoreIntent::ApprovePlan {
            brigade_id,
            number,
            version,
            approval,
        } => Line::new("Store")
            .word("intent", "ApprovePlan")
            .word("by", by)
            .num("brigade", brigade_id)
            .num("plan", number)
            .num("version", version)
            .word("via", approval.as_token()),
        // The Plan, never the message: it names the operator's comments' file.
        StoreIntent::SendPlanReview {
            brigade_id, number, ..
        } => Line::new("Store")
            .word("intent", "SendPlanReview")
            .word("by", by)
            .num("brigade", brigade_id)
            .num("plan", number),
        StoreIntent::DismissWorker { brigade_id, token } => Line::new("Store")
            .word("intent", "DismissWorker")
            .word("by", by)
            .num("brigade", brigade_id)
            .token("member", token),
        StoreIntent::DismissExitedWorker {
            brigade_id,
            token,
            repeated,
        } => Line::new("Store")
            .word("intent", "DismissExitedWorker")
            .word("by", by)
            .num("brigade", brigade_id)
            .token("member", token)
            .flag("repeated", *repeated),
        StoreIntent::SetMemberSession {
            brigade_id,
            token,
            session_id,
        } => Line::new("Store")
            .word("intent", "SetMemberSession")
            .word("by", by)
            .num("brigade", brigade_id)
            .token("member", token)
            .session("session", session_id),
        StoreIntent::ClearMemberSession { brigade_id, token } => Line::new("Store")
            .word("intent", "ClearMemberSession")
            .word("by", by)
            .num("brigade", brigade_id)
            .token("member", token),
        // The decision and, for `no-pane`, the fixed word for the reason.
        // Never a line of the Director's message or of the pane.
        StoreIntent::RecordInterruptOutcome {
            brigade_id,
            token,
            message_id,
            outcome,
            why,
        } => {
            let line = Line::new("Store")
                .word("intent", "RecordInterruptOutcome")
                .word("by", by)
                .num("brigade", brigade_id)
                .token("member", token)
                .num("message", message_id)
                .word("outcome", outcome.as_token());
            match why {
                Some(why) => line.word("why", why.as_token()),
                None => line,
            }
        }
        StoreIntent::IssueWake { .. }
        | StoreIntent::EndHold { .. }
        | StoreIntent::EndAgyWorkerHold { .. }
        | StoreIntent::SetAgyTurnOpen { .. }
        | StoreIntent::SetUnreadMail { .. }
        | StoreIntent::SetPin { .. }
        | StoreIntent::Archive { .. }
        | StoreIntent::Unarchive { .. }
        | StoreIntent::JoinGroup { .. }
        | StoreIntent::RenameGroup { .. }
        | StoreIntent::DeleteGroup { .. }
        | StoreIntent::ResolveMembership { .. }
        | StoreIntent::SaveBrigadeLayout { .. }
        | StoreIntent::SaveSidebarWidth { .. }
        | StoreIntent::SaveBellWhenFocused { .. }
        | StoreIntent::ClearRequest { .. }
        | StoreIntent::ReadBrigadeReading { .. }
        | StoreIntent::ReadCritDraft { .. }
        | StoreIntent::SaveLastWorkerAgent { .. } => return None,
    };
    Some(line)
}

/// The Goinkyo state line of one brigade: the row, the Director, the roster read,
/// the one-shot guard and whether its pane is open or being opened.
///
/// When `roster_read` is `unreadable` the `row` and `director` fields are
/// placeholders, as [`GoinkyoLook`] says.
pub fn goinkyo_line(look: &GoinkyoLook) -> Line {
    // An unreadable roster says nothing about the row or the Director, so the
    // line writes no value for either: it must not claim what was not read.
    let (row, director) = if look.roster_read {
        let row = match &look.row {
            GoinkyoRow::Absent => "absent".to_string(),
            GoinkyoRow::NoSession => "no_session".to_string(),
            GoinkyoRow::Session(session_id) => {
                format!("session:{}", id(&SessionKey::from_id(session_id).log_id()))
            }
        };
        let director = if look.director_hosted {
            "hosted"
        } else {
            "not_hosted"
        };
        (row, director)
    } else {
        ("unread".to_string(), "unknown")
    };
    let guard = match &look.guard.guard {
        None => "none".to_string(),
        Some(key) if key.is_synthetic() => "placeholder".to_string(),
        Some(key) => format!("session:{}", id(&key.log_id())),
    };
    let mut line = Line::new("goinkyo").num("brigade", look.brigade_id);
    line = line.push("row", row);
    line = line.word("director", director);
    line = line.word(
        "roster",
        if look.roster_read {
            "read"
        } else {
            "unreadable"
        },
    );
    line = line.push("guard", guard);
    line.flag("pane", look.guard.pane)
        .flag("opening", look.guard.opening)
}

fn with_pid(line: Line, pid: Option<u32>) -> Line {
    match pid {
        Some(pid) => line.num("pid", pid),
        None => line.word("pid", "none"),
    }
}

fn with_member(line: Line, member: &Option<(BrigadeId, MemberToken)>) -> Line {
    match member {
        Some((brigade_id, token)) => line.num("brigade", brigade_id).token("member", token),
        None => line.word("member", "none"),
    }
}

fn agent_word(agent: Option<AgentKind>) -> &'static str {
    match agent {
        Some(agent) => agent.as_token(),
        None => "none",
    }
}

/// The fixed word for what a pane's activity read as. A pane nothing was read for
/// is `unknown`, as one the reading could not tell.
fn was_word(was: Option<Quiescence>) -> &'static str {
    match was {
        Some(Quiescence::Idle) => "idle",
        Some(Quiescence::NotIdle) => "not_idle",
        Some(Quiescence::Background) => "background",
        Some(Quiescence::Unknown) | None => "unknown",
    }
}

impl Line {
    fn input_ago(self, ago_ms: Option<u128>) -> Self {
        match ago_ms {
            Some(ms) => self.num("input_ago_ms", ms),
            None => self.word("input_ago_ms", "none"),
        }
    }

    fn exit(self, reason: Option<&PtyExitReason>) -> Self {
        match reason {
            Some(PtyExitReason::Code(code)) => self.word("exit", "code").num("code", code),
            Some(PtyExitReason::Signal(name)) => self.word("exit", "signal").token("signal", name),
            Some(PtyExitReason::Unknown) => self.word("exit", "unknown"),
            None => self.word("exit", "none"),
        }
    }

    fn os_error(self, os_error: Option<i32>) -> Self {
        match os_error {
            Some(code) => self.num("os_error", code),
            None => self.word("os_error", "none"),
        }
    }

    fn agy_index_failure(self, failure: Option<crate::agy_bind::AgyIndexFailure>) -> Self {
        let Some(failure) = failure else {
            return self
                .word("stage", "none")
                .word("class", "none")
                .word("code", "none");
        };
        let line = self
            .word("stage", failure.stage.as_word())
            .word("class", failure.class.as_word());
        match failure.code {
            Some(code) => line.num("code", code),
            None => line.word("code", "none"),
        }
    }
}

/// The admission rule for lines: at most [`RATE_LIMIT_PER_MINUTE`] per window of
/// a minute, counted from the first line of that window. Lines over the limit
/// are counted and dropped; the count is reported with the next line that is
/// admitted, so a storm costs one extra line, not a flood.
#[derive(Debug, Default)]
pub struct RateLimit {
    window_start_ms: Option<u128>,
    admitted: u32,
    suppressed: u64,
}

/// What the writer does with one line the rule was asked about.
#[derive(Debug, PartialEq, Eq)]
pub enum Admission {
    /// Write the line. `suppressed` lines were dropped since the last admission
    /// and are reported first when it is non-zero.
    Write {
        suppressed: u64,
    },
    Drop,
}

impl RateLimit {
    pub fn admit(&mut self, now_ms: u128) -> Admission {
        self.admit_counting(now_ms, true)
    }

    /// [`Self::admit`] for a line that was already counted as suppressed when it
    /// was first dropped and is offered again unchanged: a state line held by the
    /// limit is offered again on every tick, and counting each offer would report
    /// one held line as many. It still uses a slot of the window when admitted.
    pub fn readmit(&mut self, now_ms: u128) -> Admission {
        self.admit_counting(now_ms, false)
    }

    fn admit_counting(&mut self, now_ms: u128, count_drop: bool) -> Admission {
        let in_window = self
            .window_start_ms
            .is_some_and(|start| now_ms.saturating_sub(start) < WINDOW_MS);
        if !in_window {
            self.window_start_ms = Some(now_ms);
            self.admitted = 0;
        }
        if self.admitted < RATE_LIMIT_PER_MINUTE {
            self.admitted += 1;
            Admission::Write {
                suppressed: std::mem::take(&mut self.suppressed),
            }
        } else {
            if count_drop {
                self.suppressed += 1;
            }
            Admission::Drop
        }
    }
}

/// A pane's handle reaped: the pane has no screen left and its process is
/// being closed. The process id is the one the handle held, if it had one.
pub fn reaped_line(key: &SessionKey, pid: Option<u32>) -> Line {
    with_pid(Line::new("Reaped").key("key", key), pid)
}

/// The line that reports lines the rate limit dropped.
pub fn suppressed_line(count: u64) -> Line {
    Line::new("suppressed").num("count", count)
}

/// A run of terminal input is written when its pastes carried this many
/// characters in all, or when [`INPUT_BURST_MIN_KEYS`] keys that could join a
/// paste came in it. An input method's commit is a paste of a few characters. On
/// macOS and Linux the terminal's own paste is one event the UI does not join,
/// and counts toward neither.
pub const INPUT_BURST_MIN_PASTED: u64 = 256;

/// The other way a run is written: this many keys that could join a paste
/// (`absorbed` and `flushing`), however they came out. A paste split so finely
/// that nearly every key came out alone carries few pasted characters, and its
/// keys cannot be told from typing: measured on Windows with every core of the
/// machine busy, they reached the pane 2 to 16 a second. So a run of this much
/// typing without a second's pause writes a line too.
pub const INPUT_BURST_MIN_KEYS: u64 = 512;

/// One run of terminal input, counted by the UI from the moment an event arrives
/// to the moment input has stopped for a while with no key held for a paste. Kept
/// because a 20,000-character paste on Windows was once seen split: about 3,400
/// characters arrived as one paste and the rest as single keys, and nothing
/// recorded why. A gap in the reader's stamps and a key judged out of scope are
/// the two causes these counts can tell apart.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct InputBurstCounts {
    /// Every event read from the terminal in the run.
    pub events: u64,
    /// Keys the paste buffer took.
    pub absorbed: u64,
    /// Key releases, dropped.
    pub releases: u64,
    /// Keys that went to `update` on their own because they were out of scope
    /// for a paste (a focus, prefix or modifier that does not join).
    pub out_of_scope: u64,
    /// Gaps of `PASTE_GAP` or more between the stamps of two keys that could
    /// join one paste, each of which split one.
    pub gaps: u64,
    pub max_gap_ms: u64,
    /// Pastes the buffer made, and their characters in all.
    pub pastes: u64,
    pub paste_chars: u64,
    /// Keys the buffer released alone, as typed keys.
    pub lone_keys: u64,
    /// Keys that flushed the buffer before joining it (a gap or the size cap).
    pub flushing: u64,
    /// Key presses with no code in banto, dropped.
    pub unbound: u64,
    /// Everything else: mouse, resize, window focus, a real paste.
    pub other: u64,
    /// Loop iterations that took input, which the drain keeps far below
    /// `events`.
    pub iterations: u64,
    /// From the first stamp to the last.
    pub span_ms: u64,
    /// The longest an event waited between its stamp and the loop taking it.
    pub max_wait_ms: u64,
}

/// The `InputBurst` line for a finished run, or `None` for a run under both
/// [`INPUT_BURST_MIN_PASTED`] and [`INPUT_BURST_MIN_KEYS`]. Fields run from the
/// ones that tell a split apart to the ones that say how fast it went, so a cut
/// drops the latter.
pub fn input_burst_line(counts: &InputBurstCounts) -> Option<Line> {
    let keys = counts.absorbed.saturating_add(counts.flushing);
    (counts.paste_chars >= INPUT_BURST_MIN_PASTED || keys >= INPUT_BURST_MIN_KEYS).then(|| {
        Line::new("InputBurst")
            .num("events", counts.events)
            .num("absorbed", counts.absorbed)
            .num("releases", counts.releases)
            .num("out_of_scope", counts.out_of_scope)
            .num("gaps", counts.gaps)
            .num("max_gap_ms", counts.max_gap_ms)
            .num("pastes", counts.pastes)
            .num("paste_chars", counts.paste_chars)
            .num("lone_keys", counts.lone_keys)
            .num("flushing", counts.flushing)
            .num("unbound", counts.unbound)
            .num("other", counts.other)
            .num("iterations", counts.iterations)
            .num("span_ms", counts.span_ms)
            .num("max_wait_ms", counts.max_wait_ms)
    })
}

/// Keeps the body last written per key, so that a state line is written when it
/// changes and not on every tick that repeats it. A body is remembered only once
/// it has been written: a line the rate limit dropped is still a change next tick.
#[derive(Debug, Default)]
pub struct ChangedOnly<K: Hash + Eq> {
    last: HashMap<K, String>,
}

impl<K: Hash + Eq> ChangedOnly<K> {
    /// Whether `body` differs from the one last remembered for `key`.
    pub fn changed(&self, key: &K, body: &str) -> bool {
        self.last.get(key).is_none_or(|last| last != body)
    }

    /// Records `body` as the state `key` was last written in.
    pub fn remember(&mut self, key: K, body: &str) {
        self.last.insert(key, body.to_string());
    }

    /// Forgets every body, so each key reads as changed again and is written
    /// again the next time it is offered.
    pub fn clear(&mut self) {
        self.last.clear();
    }
}

#[cfg(test)]
#[path = "pane_log_tests.rs"]
mod tests;
