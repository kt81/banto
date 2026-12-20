//! Finding which agy conversation a new pane made.
//!
//! agy takes no id to make a conversation under and says nothing of the one it
//! made: no file ties its process to it, and its presence lock is named by the
//! conversation, not by the process
//! (`docs/requirements/agy-data-sources-observed-2026-12-08.md`). So a pane that
//! was started with no conversation is matched to one afterwards, by what is
//! seen of agy's index and presence files around the first line the operator
//! sends into it.
//!
//! That line is not always a prompt. `/rename` sent before any prompt makes the
//! conversation too: its row is in the index at once, with no step and no time
//! (agy 1.6.1, Windows and macOS, against the stand-in model), so a read can see
//! it before the pane first reports a prompt, and rule 1 then counts it as known.
//! Rule 4 is what lets such a row be taken, and only once a turn has ended.
//!
//! agy also moves to another conversation inside one pane (`/new`, `/resume <id>`
//! even of another folder's, `/clear`, `/fork`; agy 1.6.1, Windows and macOS,
//! against the stand-in model), and holds that one's presence lock instead: one
//! agy holds the lock of the conversation it is in and no other
//! (`docs/requirements/agy-data-sources-observed-macos-2026-12-10.md`, "Presence").
//! A pane is bound once and not followed after: it keeps the id it was bound to,
//! whatever it holds later.
//!
//! A pane is bound to a conversation when all of these hold:
//!
//! 1. Until the pane first reports that it has taken a prompt, every read of the
//!    index adds every id it holds to the pane's `known` set, wherever the row
//!    says its conversation is and whether or not the row says at all, hidden
//!    rows included (a sub-agent, or a conversation with no step yet), and
//!    nothing is ever taken out. A conversation that was elsewhere and moves
//!    into the pane's folder later is still one it saw. The ids first seen after
//!    the operator sent a line into the pane (a plain Enter, or a paste, which may
//!    carry one) are also put in `late`: that line may have made them.
//! 2. From the first report that a prompt was taken, `known` is fixed. A pane
//!    that never read the index before that, or whose last read before it
//!    failed, is fixed on a `known` with a hole in it and binds nothing. A read
//!    that works after a failed one closes the hole, since it holds every id of
//!    the index, unless a line was sent while the reads were failing: an id first
//!    seen after that line may be another agy's, made before it, or the line's
//!    own, and nothing tells which. A read that fails after the line leaves no
//!    hole, since an id first seen after the line is in `late` anyway.
//! 3. A row can then be the pane's if it is in the pane's folder, is open, is not
//!    in `known`, and is not held by another pane.
//! 4. When no row fits 3 and the pane has reported `done`, a row in `late` can be
//!    the pane's instead, if it is in the pane's folder, is open, and is not held
//!    by another pane. This is the renamed conversation's case: its row is in the
//!    index from the `/rename` on, so it is in `known`, and it read open once its
//!    first turn had run (banto's list showed it alive some 6 seconds after the
//!    reply; the list hides a row until its step count is written, which agy does
//!    after `done`). Whether agy holds the lock between the `/rename` and the first
//!    prompt was not measured, and nothing here rests on it: rule 4 waits for
//!    `done`, and a row that does not read open yet is simply not taken yet. A
//!    `late` row that is the only open one is taken; with two, the other may be
//!    another agy's, made while the line was on its way. No timer stands in for
//!    `done`. A row that fits 3 is never passed over for one that fits 4.
//! 5. It is bound only when nothing else could be that row's owner: the pane has
//!    exactly one candidate (by 3, or else by 4), and no other pane in the row's
//!    folder could have made it. Another pane could have if it is fixed on a
//!    `known` without the row, or on one with a hole in it, or has the row in its
//!    `late`, or took its prompt with no line seen sent (a member's first prompt
//!    is not the operator's, and a key other than a plain Enter can send one:
//!    Ctrl+M is `\r` too), or has not taken a prompt yet but the operator has
//!    typed into it (its prompt may be on its way, and its row may show before
//!    the report of it does).
//!    Two panes in one folder that have both taken a prompt before either row is
//!    seen, or two candidates, bind nothing and never do, which costs a
//!    placeholder tile and cannot cross two panes.
//!
//! What this cannot tell: an agy the operator starts by hand in the same folder,
//! makes a conversation in, and holds open before this pane's own row appears is
//! a second candidate, or, if the pane's own never shows, the only one. The same
//! holds for 4 while the pane's own row does not read open yet and that other
//! agy's does. When the row of a conversation that was not renamed first appears
//! in the index was not measured either: seen before the prompt report it is in
//! `known` and `late` and 4 takes it, seen after it 3 does. The cost is the
//! wrong id on a tile, not a double resume: the resume of a conversation checks
//! that it is not open at the moment it is made (`launch::is_live`).
//!
//! Pure: the folder comparison and the presence read are the shell's, and arrive
//! as [`AgySeen`]. A decision is a function of the rows and the state, so a
//! recorded stream gives it back unchanged (`docs/DISCIPLINE.md` §8).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::engine::SessionKey;
use crate::program_state::{BlockedKind, ReportedState};

/// One conversation of agy's index, as the shell saw it in the folder of at
/// least one pane waiting to be bound. Every row there is sent, the ones the list
/// hides too: the rule needs the ids it must never take.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgySeen {
    pub id: String,
    /// Its presence lock is held: some agy has the conversation open now. Not
    /// being able to tell is `false`.
    pub open: bool,
    /// The waiting panes whose folder is the conversation's, which the shell
    /// decided from the spellings it measured when it started them.
    pub panes: Vec<SessionKey>,
}

/// Where a read of agy's index failed and what kind of failure it was, as the
/// shell classified it. Words and a number only: SQLite's message can name a path,
/// and stays with the shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgyIndexFailure {
    pub stage: AgyIndexStage,
    pub class: AgyIndexClass,
    /// SQLite's extended result code, when SQLite gave one.
    pub code: Option<i32>,
}

/// The step of a read of the index that failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgyIndexStage {
    /// The file's `stat`, for a reason other than its absence.
    Metadata,
    Open,
    /// Reading `sqlite_master` for the table.
    Schema,
    /// Preparing or starting the query.
    Query,
    /// Stepping through its rows.
    Row,
}

impl AgyIndexStage {
    pub fn as_word(self) -> &'static str {
        match self {
            Self::Metadata => "metadata",
            Self::Open => "open",
            Self::Schema => "schema",
            Self::Query => "query",
            Self::Row => "row",
        }
    }
}

/// What kind of failure a read of the index met.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgyIndexClass {
    /// No `conversation_summaries` table. A new world's first agy was seen on a
    /// Linux runner with the file there, 0 or 4096 bytes, and no table in it yet.
    NoTable,
    /// A column the reader asks for is missing.
    NoColumn,
    Busy,
    Locked,
    NotADb,
    Corrupt,
    CantOpen,
    Denied,
    Io,
    Other,
}

impl AgyIndexClass {
    pub fn as_word(self) -> &'static str {
        match self {
            Self::NoTable => "no_table",
            Self::NoColumn => "no_column",
            Self::Busy => "busy",
            Self::Locked => "locked",
            Self::NotADb => "not_a_db",
            Self::Corrupt => "corrupt",
            Self::CantOpen => "cant_open",
            Self::Denied => "denied",
            Self::Io => "io",
            Self::Other => "other",
        }
    }
}

/// What failed reads of the index have left in a pane's `known` while it collects
/// (2 of the rule).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Gap {
    /// No read has failed since the last one that worked.
    None,
    /// The last read failed, and no line has been sent since: the next read that
    /// works closes it.
    Open,
    /// A line was sent while it was open. Stays until the pane is fixed.
    Broken,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Before the pane has taken a prompt. `read` is whether the index has been
    /// read at least once in this phase.
    Collecting { read: bool, gap: Gap },
    /// From the first prompt. `complete` is whether `known` rests on at least
    /// one read and has no hole (2 of the rule); `done` is whether the pane has
    /// reported a turn done since (4 of the rule); `line_seen` is whether a line
    /// had been sent into the pane when it took the prompt, so that `late` holds
    /// what that line made (5 of the rule).
    Fixed {
        complete: bool,
        done: bool,
        line_seen: bool,
    },
}

/// Whether a pane's report says it has taken a prompt: it is working, waiting on
/// an answer mid-turn, or done with one. Not `working` alone: a chunk of output
/// that carried the whole of a short turn ends on `done`, and the `working` in it
/// would be missed. `idle` is what agy says before any prompt, and an error says
/// nothing of one.
///
/// Nor `blocked` for `kind=auth`: on macOS agy 1.5.28 sends it at every start, 0.14
/// to 0.47 s after launch and before any prompt, and `idle` about 0.05 s after
/// (`docs/requirements/agy-data-sources-observed-macos-2026-12-10.md`, "What the
/// pane reports"). Counted, it would fix a pane's `known` at its start and not at
/// its first prompt, which is the protection of rule 1 above. `permission` and
/// `question` are asked of a turn that is running, and a `blocked` that names no
/// kind is as it was, a prompt.
pub fn prompt_was_taken(report: ReportedState) -> bool {
    match report {
        ReportedState::Working | ReportedState::Done => true,
        ReportedState::Blocked(kind) => kind != Some(BlockedKind::Auth),
        ReportedState::Idle | ReportedState::Error => false,
    }
}

/// What one new agy pane is waiting to find out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgyBinder {
    known: BTreeSet<String>,
    /// The part of `known` first seen after the operator had sent a line into the
    /// pane: the conversation that line makes can show in the index before the
    /// report that a prompt was taken reaches the core (and `/rename` makes one with
    /// no such report at all), so these may be the pane's own. Nobody else may take
    /// one while it is possibly this pane's, and the pane itself takes one only by
    /// 4 of the rule.
    late: BTreeSet<String>,
    /// The operator has sent a line into the pane: from here, an id first seen is
    /// `late`.
    sent: bool,
    phase: Phase,
}

impl Default for AgyBinder {
    fn default() -> Self {
        Self {
            known: BTreeSet::new(),
            late: BTreeSet::new(),
            sent: false,
            phase: Phase::Collecting {
                read: false,
                gap: Gap::None,
            },
        }
    }
}

impl AgyBinder {
    /// A pane that has just been started.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether the pane has taken a prompt, which is when its `known` stops
    /// growing.
    pub fn is_fixed(&self) -> bool {
        matches!(self.phase, Phase::Fixed { .. })
    }

    /// Whether this pane could take `id` for its conversation if it were open:
    /// the pane is fixed on a read and has not seen the row. Anything else makes
    /// the row's presence of no use to it, which is what lets the shell not open
    /// the lock file of a conversation it already knows, once a second, for every
    /// old conversation in the folder.
    pub fn wants_presence(&self, id: &str) -> bool {
        self.trusted() && (!self.known.contains(id) || self.late.contains(id))
    }

    /// Fixed on a `known` that rests on a read and has no hole.
    fn trusted(&self) -> bool {
        matches!(self.phase, Phase::Fixed { complete: true, .. })
    }

    /// The operator sent a line into the pane: a plain Enter, or a paste, which
    /// may carry one. Other keys make no conversation, so they open no window.
    pub fn note_sent(&mut self) {
        self.sent = true;
        // An id the next read shows first may then be another agy's, made before
        // the line, or the line's own, and nothing tells which: in `late`, 4 of
        // the rule could take another agy's conversation for the pane's.
        if let Phase::Collecting { gap, .. } = &mut self.phase
            && *gap == Gap::Open
        {
            *gap = Gap::Broken;
        }
    }

    /// One read of the index, which covered this pane, and every id it held.
    /// Before the pane is fixed it collects, and closes the hole a failed read
    /// left, unless a line was sent while it was open; after, it changes nothing.
    pub fn note_read(&mut self, ids: &[String]) {
        if let Phase::Collecting { read, gap } = &mut self.phase {
            *read = true;
            if *gap == Gap::Open {
                *gap = Gap::None;
            }
            for id in ids {
                if self.known.insert(id.clone()) && self.sent {
                    self.late.insert(id.clone());
                }
            }
        }
    }

    /// A read of the index that could not be made, which would have covered this
    /// pane. What it missed may be a conversation made by another agy, which the
    /// pane would take for its own once it has taken a prompt. The next read that
    /// works puts it in `known`: a read holds every id of the index, so it holds
    /// every row the failed one would have seen. So a pane is marked only until
    /// then, and one fixed while marked never binds.
    ///
    /// A pane a line has already been sent into is not marked: what it missed is
    /// first seen by a later read, which puts it in `late`, as it would have
    /// without the failure. After the prompt, `known` is no longer being added to,
    /// and a miss costs nothing.
    pub fn note_unreadable(&mut self) {
        if let Phase::Collecting { gap, .. } = &mut self.phase
            && *gap == Gap::None
            && !self.sent
        {
            *gap = Gap::Open;
        }
    }

    /// The pane has taken a prompt: `known` is what it is. Once only.
    pub fn fix(&mut self) {
        if let Phase::Collecting { read, gap } = self.phase {
            self.phase = Phase::Fixed {
                complete: read && gap == Gap::None,
                done: false,
                line_seen: self.sent,
            };
        }
    }

    /// The pane has reported a turn done, which is also a prompt taken.
    pub fn note_done(&mut self) {
        self.fix();
        if let Phase::Fixed { done, .. } = &mut self.phase {
            *done = true;
        }
    }

    /// Whether this pane could be the one that made the open row `id` in a folder
    /// it shares, which is when the row is not another pane's to be bound to.
    /// `typed` is whether the operator has typed into this pane.
    fn could_own(&self, id: &str, typed: bool) -> bool {
        match self.phase {
            // Not fixed: its prompt may be on its way, and nothing yet says it
            // is not. A pane nobody typed into cannot have made anything.
            Phase::Collecting { .. } => typed,
            // Fixed on a `known` that cannot be trusted: anything could be its.
            Phase::Fixed {
                complete: false, ..
            } => true,
            // Its prompt came with no line seen sent, so the row it made may have
            // been read before the report of it and be in `known` but not `late`:
            // anything could be its, as before the prompt.
            Phase::Fixed {
                line_seen: false, ..
            } => true,
            Phase::Fixed { .. } => !self.known.contains(id) || self.late.contains(id),
        }
    }

    /// The rows that could be this pane's conversation, by 3 of the rule, or by 4
    /// when none fits 3. None for a pane that is not fixed or whose `known` rests
    /// on no read.
    fn candidates<'a>(
        &self,
        key: &SessionKey,
        rows: &'a [AgySeen],
        held: &impl Fn(&str) -> bool,
    ) -> Vec<&'a str> {
        let Phase::Fixed {
            complete: true,
            done,
            ..
        } = self.phase
        else {
            return Vec::new();
        };
        let open_here = |row: &&AgySeen| row.open && row.panes.contains(key) && !held(&row.id);
        let fresh: Vec<&str> = rows
            .iter()
            .filter(open_here)
            .filter(|row| !self.known.contains(&row.id))
            .map(|row| row.id.as_str())
            .collect();
        if !fresh.is_empty() || !done {
            return fresh;
        }
        rows.iter()
            .filter(open_here)
            .filter(|row| self.late.contains(&row.id))
            .map(|row| row.id.as_str())
            .collect()
    }
}

/// The panes to bind and the conversation each is bound to, from the latest read
/// (3 to 5 of the rule), ordered by the pane's key. `held` says whether something
/// already has the conversation: a pane hosted under its id, or an open for it
/// on the way. `typed` says whether the operator has typed into a pane.
pub fn settle<'a>(
    binders: impl IntoIterator<Item = (&'a SessionKey, &'a AgyBinder)>,
    rows: &[AgySeen],
    held: impl Fn(&str) -> bool,
    typed: impl Fn(&SessionKey) -> bool,
) -> Vec<(SessionKey, String)> {
    let binders: Vec<(&SessionKey, &AgyBinder)> = binders.into_iter().collect();
    let mut bound: Vec<(SessionKey, String)> = binders
        .iter()
        .filter_map(|(key, binder)| {
            let candidates = binder.candidates(key, rows, &held);
            let [id] = candidates.as_slice() else {
                return None;
            };
            let row = rows.iter().find(|row| row.id == *id)?;
            let another_could_own = binders.iter().any(|(other, binder)| {
                *other != *key && row.panes.contains(other) && binder.could_own(id, typed(other))
            });
            (!another_could_own).then(|| ((*key).clone(), (*id).to_string()))
        })
        .collect();
    bound.sort_by(|a, b| a.0.as_str().cmp(b.0.as_str()));
    bound
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(name: &str) -> SessionKey {
        SessionKey::from_id(name)
    }

    fn seen(id: &str, open: bool, panes: &[&SessionKey]) -> AgySeen {
        AgySeen {
            id: id.to_string(),
            open,
            panes: panes.iter().map(|key| (*key).clone()).collect(),
        }
    }

    fn ids_of(rows: &[AgySeen]) -> Vec<String> {
        rows.iter().map(|row| row.id.clone()).collect()
    }

    fn nobody(_: &str) -> bool {
        false
    }

    /// A pane that read `before`, then took a prompt.
    fn fixed(_pane: &SessionKey, before: &[AgySeen]) -> AgyBinder {
        let mut binder = AgyBinder::new();
        binder.note_read(&ids_of(before));
        binder.fix();
        binder
    }

    fn settled(binders: &[(&SessionKey, &AgyBinder)], rows: &[AgySeen]) -> Vec<(String, String)> {
        settle(binders.iter().copied(), rows, nobody, |_| false)
            .into_iter()
            .map(|(key, id)| (key.as_str().to_string(), id))
            .collect()
    }

    #[test]
    fn the_one_open_row_that_appeared_after_the_prompt_is_the_panes() {
        let pane = key("pane-a");
        let before = [seen("old", false, &[&pane])];
        let binder = fixed(&pane, &before);
        let after = [seen("old", false, &[&pane]), seen("made", true, &[&pane])];
        assert_eq!(
            settled(&[(&pane, &binder)], &after),
            [("pane-a".to_string(), "made".to_string())]
        );
    }

    #[test]
    fn nothing_is_bound_before_the_pane_has_taken_a_prompt() {
        let pane = key("pane-a");
        let mut binder = AgyBinder::new();
        binder.note_read(&ids_of(&[]));
        assert!(!binder.is_fixed());
        let rows = [seen("made", true, &[&pane])];
        assert!(settled(&[(&pane, &binder)], &rows).is_empty());
    }

    #[test]
    fn a_row_seen_before_the_prompt_is_never_the_panes_even_if_it_is_open_later() {
        let pane = key("pane-a");
        let mut binder = AgyBinder::new();
        // Another agy's conversation, not open yet, then the pane takes its prompt.
        binder.note_read(&ids_of(&[seen("early", false, &[&pane])]));
        binder.fix();
        // The same row, now open: still not a candidate.
        let rows = [seen("early", true, &[&pane])];
        assert!(settled(&[(&pane, &binder)], &rows).is_empty());
        // Nothing seen after the fix is added to what is known.
        binder.note_read(&ids_of(&rows));
        assert!(settled(&[(&pane, &binder)], &rows).is_empty());
    }

    #[test]
    fn a_hidden_row_counts_as_seen_like_any_other() {
        // The shell sends hidden rows (a sub-agent, no step yet) with the rest;
        // the rule takes none of them in.
        let pane = key("pane-a");
        let binder = fixed(&pane, &[seen("sub-agent", true, &[&pane])]);
        let rows = [seen("sub-agent", true, &[&pane])];
        assert!(settled(&[(&pane, &binder)], &rows).is_empty());
    }

    #[test]
    fn a_row_that_is_not_open_is_not_a_candidate_until_it_is() {
        let pane = key("pane-a");
        let binder = fixed(&pane, &[]);
        let closed = [seen("made", false, &[&pane])];
        assert!(settled(&[(&pane, &binder)], &closed).is_empty());
        let open = [seen("made", true, &[&pane])];
        assert_eq!(settled(&[(&pane, &binder)], &open).len(), 1);
    }

    #[test]
    fn a_row_in_another_folder_is_not_a_candidate() {
        let pane = key("pane-a");
        let elsewhere = key("pane-b");
        let binder = fixed(&pane, &[]);
        let rows = [seen("made", true, &[&elsewhere])];
        assert!(settled(&[(&pane, &binder)], &rows).is_empty());
    }

    #[test]
    fn a_row_another_pane_already_has_is_not_a_candidate() {
        let pane = key("pane-a");
        let binder = fixed(&pane, &[]);
        let rows = [seen("made", true, &[&pane])];
        let bound = settle([(&pane, &binder)], &rows, |id| id == "made", |_| false);
        assert!(bound.is_empty());
    }

    #[test]
    fn two_candidates_bind_nothing() {
        let pane = key("pane-a");
        let binder = fixed(&pane, &[]);
        let rows = [seen("one", true, &[&pane]), seen("two", true, &[&pane])];
        assert!(settled(&[(&pane, &binder)], &rows).is_empty());
    }

    #[test]
    fn two_fixed_panes_in_one_folder_bind_nothing_whether_one_row_shows_or_two() {
        let a = key("pane-a");
        let b = key("pane-b");
        let (binder_a, binder_b) = (fixed(&a, &[]), fixed(&b, &[]));
        let binders = [(&a, &binder_a), (&b, &binder_b)];
        let one = [seen("one", true, &[&a, &b])];
        assert!(settled(&binders, &one).is_empty());
        let two = [seen("one", true, &[&a, &b]), seen("two", true, &[&a, &b])];
        assert!(settled(&binders, &two).is_empty());
    }

    #[test]
    fn a_pane_nobody_typed_into_does_not_stop_the_fixed_one_beside_it() {
        // It has taken no prompt and has been given no input, so it can have made
        // nothing, and the new row is not its own.
        let a = key("pane-a");
        let b = key("pane-b");
        let binder_a = fixed(&a, &[]);
        let mut binder_b = AgyBinder::new();
        binder_b.note_read(&[]);
        let rows = [seen("made", true, &[&a, &b])];
        assert_eq!(
            settled(&[(&a, &binder_a), (&b, &binder_b)], &rows),
            [("pane-a".to_string(), "made".to_string())]
        );
        // And the row it saw before taking its prompt is in its known set.
        binder_b.note_read(&ids_of(&rows));
        binder_b.fix();
        assert!(settled(&[(&b, &binder_b)], &rows).is_empty());
    }

    #[test]
    fn a_pane_the_operator_typed_into_stops_the_fixed_one_beside_it_until_it_is_fixed() {
        // A took its prompt but its own row is not in yet; B's row is, and B's
        // prompt has not been processed. Without the input, A would take B's row.
        let a = key("pane-a");
        let b = key("pane-b");
        let binder_a = fixed(&a, &[]);
        let mut binder_b = AgyBinder::new();
        binder_b.note_read(&[]);
        let rows = [seen("b-made", true, &[&a, &b])];
        let typed_b = |pane: &SessionKey| *pane == b;
        let binders = [(&a, &binder_a), (&b, &binder_b)];
        assert!(settle(binders, &rows, nobody, typed_b).is_empty());
        // B's prompt is processed after a read that showed the row. B never takes
        // it (it was in the index before B's report), but it may be B's own, so A
        // still must not: neither binds, which is the safe side.
        binder_b.note_sent();
        binder_b.note_read(&ids_of(&rows));
        binder_b.fix();
        let binders = [(&a, &binder_a), (&b, &binder_b)];
        assert!(settle(binders, &rows, nobody, typed_b).is_empty());
        // B fixed on a known without the row is a second possible owner of it.
        let fixed_b = fixed(&b, &[]);
        let binders = [(&a, &binder_a), (&b, &fixed_b)];
        assert!(settle(binders, &rows, nobody, typed_b).is_empty());
        // A pane in another folder is no one's business.
        let c = key("pane-c");
        let mut binder_c = AgyBinder::new();
        binder_c.note_read(&[]);
        let binders = [(&a, &binder_a), (&c, &binder_c)];
        let only_c = |pane: &SessionKey| *pane == c;
        assert_eq!(settle(binders, &rows, nobody, only_c).len(), 1);
    }

    #[test]
    fn a_row_seen_before_the_operator_typed_is_not_possibly_the_typed_panes() {
        let a = key("pane-a");
        let b = key("pane-b");
        let binder_a = fixed(&a, &[]);
        let rows = [seen("old", true, &[&a, &b])];
        let mut binder_b = AgyBinder::new();
        binder_b.note_read(&ids_of(&rows));
        binder_b.note_sent();
        binder_b.fix();
        let binders = [(&a, &binder_a), (&b, &binder_b)];
        let typed_b = |pane: &SessionKey| *pane == b;
        assert_eq!(settle(binders, &rows, nobody, typed_b).len(), 1);
    }

    #[test]
    fn a_pane_that_took_its_prompt_with_no_line_seen_sent_could_own_a_row_it_saw_before() {
        let a = key("pane-a");
        let b = key("pane-b");
        let binder_a = fixed(&a, &[]);
        let rows = [seen("b-made", true, &[&a, &b])];
        let mut binder_b = AgyBinder::new();
        binder_b.note_read(&ids_of(&rows));
        binder_b.fix();
        let typed_b = |pane: &SessionKey| *pane == b;
        assert!(settle([(&a, &binder_a), (&b, &binder_b)], &rows, nobody, typed_b).is_empty());
        binder_b.note_done();
        assert!(settle([(&a, &binder_a), (&b, &binder_b)], &rows, nobody, typed_b).is_empty());
    }

    #[test]
    fn a_pane_fixed_on_no_trusted_known_set_could_own_any_open_row_beside_it() {
        let a = key("pane-a");
        let b = key("pane-b");
        let binder_a = fixed(&a, &[]);
        let mut blind = AgyBinder::new();
        blind.fix();
        let rows = [seen("made", true, &[&a, &b])];
        assert!(settled(&[(&a, &binder_a), (&b, &blind)], &rows).is_empty());
    }

    #[test]
    fn an_id_seen_anywhere_before_the_prompt_is_known_wherever_it_moves_to() {
        // X was in another folder (or said no folder) at the first read, and is in
        // this pane's folder and open after the prompt.
        let pane = key("pane-a");
        let mut binder = AgyBinder::new();
        binder.note_read(&["x".to_string()]);
        binder.fix();
        let rows = [seen("x", true, &[&pane])];
        assert!(settled(&[(&pane, &binder)], &rows).is_empty());
        // The same without the earlier sighting binds, which is what makes the
        // case above a test.
        let other = fixed(&pane, &[]);
        assert_eq!(settled(&[(&pane, &other)], &rows).len(), 1);
    }

    #[test]
    fn a_read_that_failed_last_before_the_prompt_leaves_the_pane_binding_nothing() {
        // Baseline read, then a read that fails, then the prompt, then the index
        // is back with a conversation another agy made in between.
        let pane = key("pane-a");
        let mut binder = AgyBinder::new();
        binder.note_read(&[]);
        binder.note_unreadable();
        binder.fix();
        let rows = [seen("x", true, &[&pane])];
        assert!(settled(&[(&pane, &binder)], &rows).is_empty());
        assert!(!binder.wants_presence("x"));
        // A read that works in between does not help when the last one failed.
        let mut again = AgyBinder::new();
        again.note_unreadable();
        again.note_read(&[]);
        again.note_unreadable();
        again.fix();
        assert!(settled(&[(&pane, &again)], &rows).is_empty());
        // A failed read after the prompt changes nothing.
        let mut after = fixed(&pane, &[]);
        after.note_unreadable();
        assert_eq!(settled(&[(&pane, &after)], &rows).len(), 1);
    }

    #[test]
    fn a_read_that_works_after_a_failed_one_before_the_prompt_mends_the_hole() {
        // A new world's first agy: its index read as absent, then failed once, then
        // was read, all before the prompt. The read after the failure holds every id
        // the failed one would have.
        let pane = key("pane-a");
        let mut binder = AgyBinder::new();
        binder.note_read(&[]);
        binder.note_unreadable();
        binder.note_read(&["other".to_string()]);
        binder.fix();
        let rows = [seen("other", true, &[&pane]), seen("x", true, &[&pane])];
        assert_eq!(
            settled(&[(&pane, &binder)], &rows),
            [("pane-a".to_string(), "x".to_string())],
            "what another agy made during the failure is known"
        );
        assert!(binder.wants_presence("x"));
        // The same when the failure came before any read.
        let mut early = AgyBinder::new();
        early.note_unreadable();
        early.note_read(&[]);
        early.fix();
        assert_eq!(settled(&[(&pane, &early)], &rows[1..]).len(), 1);
    }

    #[test]
    fn a_line_sent_while_the_index_cannot_be_read_leaves_a_hole_no_later_read_mends() {
        // The read after the line sees `x` for the first time: another agy may have
        // made it before the line, or the line may have, and nothing tells which.
        let pane = key("pane-a");
        let mut binder = AgyBinder::new();
        binder.note_read(&[]);
        binder.note_unreadable();
        binder.note_sent();
        binder.note_read(&["x".to_string()]);
        binder.note_read(&["x".to_string()]);
        binder.note_done();
        let rows = [seen("x", true, &[&pane]), seen("y", true, &[&pane])];
        assert!(settled(&[(&pane, &binder)], &rows).is_empty());
        assert!(settled(&[(&pane, &binder)], &rows[..1]).is_empty());
        assert!(!binder.wants_presence("x") && !binder.wants_presence("y"));
    }

    #[test]
    fn a_read_that_fails_after_a_line_was_sent_leaves_what_it_missed_in_late() {
        // Every id first seen after the line is in `late` whether or not a read
        // failed in between, so the failure costs nothing: `mine` is taken by 4 of
        // the rule, and only as 4 allows.
        let pane = key("pane-a");
        let mut binder = AgyBinder::new();
        binder.note_read(&["old".to_string()]);
        binder.note_sent();
        binder.note_unreadable();
        binder.note_read(&["old".to_string(), "mine".to_string()]);
        binder.fix();
        let rows = [seen("old", true, &[&pane]), seen("mine", true, &[&pane])];
        assert!(
            settled(&[(&pane, &binder)], &rows).is_empty(),
            "a late row waits for done"
        );
        assert!(binder.wants_presence("mine") && !binder.wants_presence("old"));
        binder.note_done();
        assert_eq!(
            settled(&[(&pane, &binder)], &rows),
            [("pane-a".to_string(), "mine".to_string())]
        );
        // A row first seen after the fix still comes first.
        let fresh = [seen("mine", true, &[&pane]), seen("new", true, &[&pane])];
        assert_eq!(
            settled(&[(&pane, &binder)], &fresh),
            [("pane-a".to_string(), "new".to_string())]
        );
    }

    #[test]
    fn panes_in_different_folders_are_settled_apart() {
        let a = key("pane-a");
        let b = key("pane-b");
        let (binder_a, binder_b) = (fixed(&a, &[]), fixed(&b, &[]));
        let rows = [seen("in-a", true, &[&a]), seen("in-b", true, &[&b])];
        assert_eq!(
            settled(&[(&b, &binder_b), (&a, &binder_a)], &rows),
            [
                ("pane-a".to_string(), "in-a".to_string()),
                ("pane-b".to_string(), "in-b".to_string()),
            ]
        );
    }

    #[test]
    fn a_pane_that_never_read_the_index_before_its_prompt_binds_nothing() {
        let pane = key("pane-a");
        let mut binder = AgyBinder::new();
        binder.fix();
        assert!(binder.is_fixed());
        let rows = [seen("made", true, &[&pane])];
        assert!(settled(&[(&pane, &binder)], &rows).is_empty());
    }

    #[test]
    fn a_read_that_found_no_row_in_the_folder_is_still_a_read() {
        let pane = key("pane-a");
        let binder = fixed(&pane, &[]);
        let rows = [seen("made", true, &[&pane])];
        assert_eq!(settled(&[(&pane, &binder)], &rows).len(), 1);
    }

    #[test]
    fn only_a_report_of_a_prompt_taken_fixes_the_pane() {
        assert!(!prompt_was_taken(ReportedState::Idle));
        assert!(!prompt_was_taken(ReportedState::Error));
        assert!(prompt_was_taken(ReportedState::Working));
        assert!(prompt_was_taken(ReportedState::Blocked(None)));
        assert!(prompt_was_taken(ReportedState::Done));
    }

    #[test]
    fn a_blocked_report_is_a_prompt_unless_it_is_the_auth_agy_sends_at_every_start() {
        assert!(prompt_was_taken(ReportedState::Blocked(Some(
            BlockedKind::Permission
        ))));
        assert!(prompt_was_taken(ReportedState::Blocked(Some(
            BlockedKind::Question
        ))));
        assert!(!prompt_was_taken(ReportedState::Blocked(Some(
            BlockedKind::Auth
        ))));
    }

    #[test]
    fn a_pane_wants_the_presence_of_a_row_only_once_fixed_on_a_read_and_not_having_seen_it() {
        let pane = key("pane-a");
        let before = [seen("old", false, &[&pane])];
        // Collecting: nothing can be bound yet, so nothing is worth asking.
        let mut binder = AgyBinder::new();
        assert!(!binder.wants_presence("new"));
        binder.note_read(&ids_of(&before));
        assert!(!binder.wants_presence("new"));
        binder.fix();
        assert!(binder.wants_presence("new"));
        assert!(
            !binder.wants_presence("old"),
            "a known row is never a candidate"
        );
        // Fixed on no read: it never binds, so nothing is worth asking either.
        let mut blind = AgyBinder::new();
        blind.fix();
        assert!(!blind.wants_presence("new"));
    }

    /// A pane that read `before`, had a line sent into it, then read `after` the
    /// line and took a prompt: what `/rename` followed by a first prompt does.
    fn sent_then_fixed(before: &[AgySeen], after: &[AgySeen]) -> AgyBinder {
        let mut binder = AgyBinder::new();
        binder.note_read(&ids_of(before));
        binder.note_sent();
        binder.note_read(&ids_of(after));
        binder.fix();
        binder
    }

    #[test]
    fn a_conversation_renamed_before_its_first_prompt_binds_once_its_turn_is_done() {
        // `/rename` makes the row before any prompt (step 0, no time), so the read
        // after it sees the row before the pane is fixed.
        let pane = key("pane-a");
        let before = [seen("old", false, &[&pane])];
        let renamed = [seen("old", false, &[&pane]), seen("mine", false, &[&pane])];
        let mut binder = sent_then_fixed(&before, &renamed);
        let open = [seen("old", false, &[&pane]), seen("mine", true, &[&pane])];
        assert!(
            settled(&[(&pane, &binder)], &open).is_empty(),
            "before done"
        );
        binder.note_done();
        assert_eq!(
            settled(&[(&pane, &binder)], &open),
            [("pane-a".to_string(), "mine".to_string())]
        );
    }

    #[test]
    fn a_late_row_is_taken_only_after_the_first_done() {
        let pane = key("pane-a");
        let rows = [seen("mine", true, &[&pane])];
        let mut binder = sent_then_fixed(&[], &rows);
        assert!(settled(&[(&pane, &binder)], &rows).is_empty());
        // Working, blocked and fixing again are not done.
        binder.fix();
        assert!(settled(&[(&pane, &binder)], &rows).is_empty());
        binder.note_done();
        assert_eq!(settled(&[(&pane, &binder)], &rows).len(), 1);
    }

    #[test]
    fn a_row_seen_after_the_fix_comes_before_a_late_one() {
        // Another agy made F in the folder while the pane's line was on its way;
        // the pane's own row shows only after the fix.
        let pane = key("pane-a");
        let window = [seen("f", true, &[&pane])];
        let mut binder = sent_then_fixed(&[], &window);
        let after = [seen("f", true, &[&pane]), seen("mine", true, &[&pane])];
        let mine = [("pane-a".to_string(), "mine".to_string())];
        assert_eq!(settled(&[(&pane, &binder)], &after), mine);
        binder.note_done();
        assert_eq!(settled(&[(&pane, &binder)], &after), mine);
    }

    #[test]
    fn two_open_late_rows_bind_nothing() {
        let pane = key("pane-a");
        let window = [seen("f", true, &[&pane]), seen("mine", true, &[&pane])];
        let mut binder = sent_then_fixed(&[], &window);
        binder.note_done();
        assert!(settled(&[(&pane, &binder)], &window).is_empty());
        // A late row that is closed, in another folder or held does not count.
        let other = key("pane-b");
        let closed = [seen("f", false, &[&pane]), seen("mine", true, &[&pane])];
        assert_eq!(settled(&[(&pane, &binder)], &closed).len(), 1);
        let elsewhere = [seen("f", true, &[&other]), seen("mine", true, &[&pane])];
        assert_eq!(settled(&[(&pane, &binder)], &elsewhere).len(), 1);
        let held = settle([(&pane, &binder)], &window, |id| id == "f", |_| false);
        assert_eq!(held, [(pane.clone(), "mine".to_string())]);
    }

    #[test]
    fn a_row_seen_before_the_first_sent_line_is_never_taken_as_late() {
        // Keys that are not a sent line open no window: a row made while the
        // operator was only typing is another agy's.
        let pane = key("pane-a");
        let rows = [seen("f", true, &[&pane])];
        let mut binder = AgyBinder::new();
        binder.note_read(&ids_of(&rows));
        binder.note_sent();
        binder.note_done();
        assert!(settled(&[(&pane, &binder)], &rows).is_empty());
    }

    #[test]
    fn a_late_row_another_pane_could_have_made_is_not_taken() {
        let a = key("pane-a");
        let b = key("pane-b");
        let rows = [seen("mine", true, &[&a, &b])];
        let mut binder_a = sent_then_fixed(&[], &rows);
        binder_a.note_done();
        let binder_b = fixed(&b, &[]);
        assert!(settled(&[(&a, &binder_a), (&b, &binder_b)], &rows).is_empty());
    }

    #[test]
    fn a_late_row_is_worth_its_presence_once_the_pane_is_fixed() {
        let pane = key("pane-a");
        let binder = sent_then_fixed(
            &[seen("old", false, &[&pane])],
            &[seen("mine", false, &[&pane])],
        );
        assert!(binder.wants_presence("mine"));
        assert!(!binder.wants_presence("old"));
    }

    #[test]
    fn done_fixes_a_pane_that_was_not_fixed() {
        let mut binder = AgyBinder::new();
        binder.note_read(&[]);
        binder.note_done();
        assert!(binder.is_fixed());
        let once = binder.clone();
        binder.note_done();
        assert_eq!(binder, once);
    }

    #[test]
    fn fixing_twice_changes_nothing() {
        let pane = key("pane-a");
        let mut binder = fixed(&pane, &[]);
        let once = binder.clone();
        binder.fix();
        assert_eq!(binder, once);
    }
}
