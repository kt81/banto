//! Whether a Codex brigade member's session is actively generating right
//! now, or waiting for its next instruction — the Codex-side half of the
//! relay engine's busy/idle signal (`crate::status::LiveSession`/
//! `SysinfoProbe` is the Claude-side half; Claude publishes its own
//! `status: busy` in `sessions/<pid>.json`, which Codex has no equivalent
//! of).
//!
//! # Why this is a state read, not a timing heuristic
//!
//! Two timing-based designs were tried here and both were measured, on this
//! machine, to be unsound — not just imprecise, unsound:
//!
//! 1. **Rollout file mtime.** A rollout `.jsonl`'s `LastWriteTime`, read via
//!    both `stat` and `System.IO.FileInfo`, stayed pinned at its *first*-
//!    write timestamp for an entire generation — file size grew from 18KB to
//!    75KB across roughly a minute of active writing, and the reported mtime
//!    never moved, not even after the process exited and the file closed.
//!    Whatever NTFS or the writer's I/O pattern does here, "touched in the
//!    last N seconds" reads as permanently stale from the first write
//!    onward — backwards from what a busy/idle probe needs.
//! 2. **`logs_2.sqlite` write-staleness.** An earlier version of this module
//!    called a thread idle once its `logs` rows (`crate::codex_liveness`'s
//!    module doc has the schema) went quiet for 120 seconds, a threshold
//!    picked from real gaps that were, at the time, *guessed* to be
//!    within-turn versus between-turn by raw gap size. Re-checked against
//!    the same three real sessions using the rollout's own `task_started`/
//!    `task_complete` markers (see below) as ground truth instead of a
//!    guess: the guess was wrong. The largest genuinely-within-a-turn gap
//!    measured was 135 seconds; the smallest genuinely-between-turns gap
//!    was 1 second. Those two distributions overlap completely — no fixed
//!    threshold, at any value, can separate them. A rate-limit retry or slow
//!    tool call stretching a within-turn gap past whatever threshold is
//!    chosen reads as idle and nudges a member that is still generating,
//!    which is the one failure mode this whole mechanism exists to prevent.
//!
//! What actually tracks turn state: the rollout `.jsonl` itself. Every
//! observed real turn (9, across three independent sessions) opens with an
//! `{"type":"event_msg","payload":{"type":"task_started"}}` record and
//! closes with an `{"type":"event_msg","payload":{"type":"task_complete"}}`
//! one, paired 1:1 with no exceptions. Read live against one throwaway
//! interactive session, driving two consecutive turns: the file's last such
//! marker read `task_started` throughout an active 8-second generation,
//! flipped to `task_complete` within about a second of the turn's actual
//! completion, and stayed there. This is a state read, not a clock: a
//! stalled turn — however long the stall — simply hasn't reached
//! `task_complete` yet, so it never misreads as idle no matter how long a
//! retry backoff runs. [`is_thread_idle`] reads exactly this.
//!
//! # What closes a turn
//!
//! Besides `task_complete`, Codex writes `turn_aborted` (payload `reason`:
//! `interrupted`, `replaced`, `review_ended` or `budget_limited`) when a turn is
//! aborted — the operator pressing Esc, say — and accepts `turn_started` /
//! `turn_complete` as aliases of the other two. These come from reading Codex's
//! source at tag `rust-v0.168.0`, not from a measurement made here; the
//! `task_*` pair and its 1:1 pairing below are the ones that were measured. An
//! aborted turn must read as ended, or an interrupted member would look busy
//! until its next turn. What a `replaced` abort is followed by is not among those
//! facts, so the scan does not assume anything: it reads the last lifecycle
//! record, a start after the abort as mid-turn and an abort with nothing after it
//! as ended.
//!
//! # A turn cut by the process's death
//!
//! A turn that dies with its process writes no end record, and Codex's resume
//! does not write one either: on real rollouts nothing was written until the
//! operator's next turn (`docs/requirements/`, "Codex data sources", has the
//! count). Read alone, that start would stay "mid-turn" for ever, and a member
//! restarted with banto would never be woken.
//!
//! So a start is also dated: each lifecycle line carries a top-level `timestamp`
//! (`YYYY-MM-DDTHH:MM:SS.mmmZ`, UTC, on every marker line seen), and a start written before the process that now owns the thread
//! was started is not a turn in progress, because that process did not run it.
//! The owner's start time is the caller's to give; without one, or with a
//! timestamp that cannot be read, a start is mid-turn as it always was. End records
//! are not dated against anything: an end is an end whoever wrote it.
//!
//! The rule rests on one premise, that the turn is run by the pane's own Codex
//! process. banto always passes a non-boolean `-c` override, which makes Codex run
//! an in-process app-server instead of connecting to the shared daemon
//! (`docs/notes/codex-wake-spike-2026-11-23.md`, measured with `/daemon` inside the
//! TUI). A pane attached to a shared daemon could have a turn that began before
//! the TUI did and is still running, and this rule would read it as idle.
//!
//! # A trap this module works around
//!
//! `task_complete`'s own record can be large — it was observed re-embedding
//! the turn's full final message, one single JSON line north of 11KB for an
//! ordinary response. A naive "read the last few KB" tail read can land
//! entirely inside that one line with no newline in the window at all,
//! finding nothing and misreporting `None` right when the answer matters
//! most (turn just finished). [`tail_turn_marker`] starts with a modest
//! window and grows it until a complete marker line is found or
//! [`TAIL_MAX_BYTES`] is hit.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rusqlite::OptionalExtension;

use crate::codex_home::CodexHome;
use crate::provider::codex::optional_column;
use crate::sqlite_ro::open_read_only;
use crate::status::{days_from_civil, days_in_month};

/// First tail-read window size, in bytes — comfortably larger than a bare
/// `task_started` record, small in the overwhelmingly common case where the
/// most recent turn marker is near the end of the file.
const TAIL_START_BYTES: u64 = 8 * 1024;

/// Ceiling the tail window grows to (quadrupling each retry) before
/// [`tail_turn_marker`] gives up and reports "no marker found". An ordinary
/// `task_complete` line was observed at ~11KB; this leaves roughly two
/// orders of magnitude of headroom for an unusually long single turn without
/// ever reading a whole multi-megabyte rollout just to answer one query.
const TAIL_MAX_BYTES: u64 = 4 * 1024 * 1024;

/// What the rollout's last turn-lifecycle record says — see the module doc for
/// why this is a state read and which record types it covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TurnMarker {
    /// A turn began and no record has ended it.
    TaskStarted,
    /// The turn ended: completed (with or without an error) or aborted. The
    /// name is the common case's.
    TaskComplete,
}

/// A [`TurnMarker`] with when its line says it was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TurnRecord {
    marker: TurnMarker,
    /// The line's top-level `timestamp`, in milliseconds since the Unix epoch;
    /// `None` when the line has none or it does not read as one.
    at_ms: Option<u64>,
}

/// How much older than a process's start a turn's start must be to read as cut,
/// when that start is known only to the second (see [`owner_start_from_seconds`]).
///
/// What the margin guards is a turn the owner really did run being read as cut,
/// which would wake a member that is generating. Reading a start time to the
/// second loses under a second, and on Linux the start is the boot time plus
/// ticks, which can move with a suspend or a clock step (not measured); two
/// seconds is room for both. The other side of the trade costs
/// nothing it did not already cost: a cut turn that began within the margin of the
/// owner's start stays busy, which is how every cut turn read before this rule. A
/// cut turn is older than the owner by at least a banto restart (the process was
/// killed, banto exited and started, and only then the pane's process was
/// spawned), which is longer than that.
const OWNER_START_MARGIN: Duration = Duration::from_secs(2);

/// What to hand [`is_thread_idle`] as `owner_started` for a process whose start
/// time is known to the second only (`ProcessStartTime`), as the `_mcp` process
/// has it: that second less [`OWNER_START_MARGIN`]. A caller that has the exact
/// instant, the pane's spawn time, passes that instead.
pub fn owner_start_from_seconds(start_seconds: u64) -> SystemTime {
    // Saturating in seconds, not `SystemTime::checked_sub`: Windows can name a time
    // before the epoch, so that would never clamp.
    UNIX_EPOCH + Duration::from_secs(start_seconds.saturating_sub(OWNER_START_MARGIN.as_secs()))
}

/// Where [`is_thread_idle`]'s own cost actually goes — the sqlite lookup
/// ([`rollout_path_for`]: stat, open, one `SELECT`) and the rollout tail
/// read ([`tail_turn_marker`]: open plus a growing 8KiB-to-4MiB read) have
/// nothing in common and completely different fixes if either turns out
/// slow, so a caller bracketing the whole call from outside cannot tell
/// which one to chase. Measured unconditionally, same discretion as
/// `banto::embedded::emporium`'s own `StageTimings`: durations only.
#[derive(Debug, Clone, Copy, Default)]
pub struct CodexActivityTiming {
    pub sqlite: Duration,
    pub rollout: Duration,
}

/// Whether `session_id`'s Codex session looks idle right now, read from its
/// rollout file's most recent turn marker. `None` when nothing can be
/// determined: `state_5.sqlite` missing/unopenable, no `threads` row for
/// this id, the rollout file missing/unopenable, or a rollout with no turn
/// marker in it at all (e.g. a brand-new session that hasn't sent a first
/// message yet). Never guesses toward "idle" on missing data — see this
/// module's doc for why a false idle is the one outcome to avoid.
///
/// `owner_started` is a lower bound on when the process that now owns the thread
/// started: nothing that process wrote is dated before it. A turn start dated
/// strictly before it was cut by the death of an earlier process and reads as
/// ended (the module doc's "A turn cut by the process's death", which also has the
/// premise this rests on). `None`, or a start whose timestamp cannot be read,
/// leaves the answer as the marker alone gives it. The comparison is in whole
/// milliseconds, the precision of the rollout's timestamps, so truncating the
/// owner's start can only make a cut start look newer, never the owner's own turn
/// older. A caller with the exact instant (a pane's spawn time) passes it with no
/// margin, since nothing was lost reading it. A wall clock stepped back between the
/// spawn and the turn's start line could make a running turn read idle; that is
/// accepted, because a false idle only queues a message behind the running turn.
///
/// `timing`, when given, is filled in regardless of the answer — an
/// out-parameter rather than a second return value, deliberately, so the
/// call sites that do not care about it stay
/// exactly as clean as the result alone would leave them, and so this
/// matches the shape `banto::embedded::emporium`'s own
/// `gather_session_moves`/`gather_relay_observations`/
/// `gather_goinkyo_observations` already use for the identical concern:
/// `Option<&mut Timings>`, accumulated into by the callee, not returned —
/// one shape for "does anyone want to know how long this took" across the
/// whole change, rather than a different one just because this function
/// happens to sit in a different crate.
pub fn is_thread_idle(
    codex_home: &CodexHome,
    session_id: &str,
    owner_started: Option<SystemTime>,
    mut timing: Option<&mut CodexActivityTiming>,
) -> Option<bool> {
    let sqlite_start = Instant::now();
    let rollout_path = rollout_path_for(codex_home, session_id);
    if let Some(t) = timing.as_deref_mut() {
        t.sqlite = sqlite_start.elapsed();
    }
    let rollout_path = rollout_path?;

    let rollout_start = Instant::now();
    let marker = tail_turn_marker(&rollout_path);
    if let Some(t) = timing {
        t.rollout = rollout_start.elapsed();
    }
    let record = marker?;

    Some(match record.marker {
        TurnMarker::TaskComplete => true,
        TurnMarker::TaskStarted => started_before_owner(record.at_ms, owner_started),
    })
}

/// Whether a turn start dated `at_ms` was written before `owner_started`. False
/// when either is missing: with nothing to compare, a start is a turn in progress.
fn started_before_owner(at_ms: Option<u64>, owner_started: Option<SystemTime>) -> bool {
    let (Some(at_ms), Some(owner)) = (at_ms, owner_started) else {
        return false;
    };
    let Ok(since_epoch) = owner.duration_since(UNIX_EPOCH) else {
        return false;
    };
    u128::from(at_ms) < since_epoch.as_millis()
}

/// Looks up `<codex_home>/state_5.sqlite`'s `threads.rollout_path` for
/// `session_id` — read-only, through [`open_read_only`]'s safe-against-a-
/// concurrent-writer strategy, the same one [`crate::provider::codex`] and
/// [`crate::codex_liveness`] already use against this product's databases.
fn rollout_path_for(codex_home: &CodexHome, session_id: &str) -> Option<PathBuf> {
    let db_path = codex_home.threads_db_path();
    if !db_path.exists() {
        return None;
    }
    let conn = open_read_only(&db_path).ok()?;
    let path: Option<String> = conn
        .query_row(
            "SELECT rollout_path FROM threads WHERE id = ?1",
            [session_id],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten();
    path.map(PathBuf::from)
}

/// The model and reasoning effort Codex holds for a thread, from the same
/// `threads` row [`rollout_path_for`] reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadSettings {
    pub model: Option<String>,
    pub effort: Option<String>,
}

/// What looking a thread's settings up came to. A thread that is not in a
/// database that was read is ordinary (a Worker that has not taken its first turn);
/// a database that is not there, will not open or fails the query is not, since it is
/// what Codex moving its state file or changing its schema looks like.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThreadRead {
    Row(ThreadSettings),
    /// The database was read and has no row for the id.
    NoRow,
    /// There is no database, it did not open, or the query failed (`no such table:
    /// threads`, for one).
    Unreadable,
}

/// `threads.model` and `threads.reasoning_effort` for `session_id`. A column this
/// Codex version does not have, or a NULL or non-text value in one, reads as `None`
/// for that field alone: the row is still there, so a caller can tell a thread with no
/// recorded setting from one that does not exist.
///
/// Each column is looked up by name first (the way `provider::codex` reads its
/// optional ones) because a select naming a missing column fails the whole row,
/// and this schema is Codex's to change.
pub fn thread_settings(codex_home: &CodexHome, session_id: &str) -> ThreadRead {
    let db_path = codex_home.threads_db_path();
    if !db_path.exists() {
        return ThreadRead::Unreadable;
    }
    let Ok(conn) = open_read_only(&db_path) else {
        return ThreadRead::Unreadable;
    };
    let sql = format!(
        "SELECT {}, {} FROM threads WHERE id = ?1",
        optional_column(&conn, "model"),
        optional_column(&conn, "reasoning_effort"),
    );
    let row = conn
        .query_row(&sql, [session_id], |row| {
            let text = |index| {
                Ok::<_, rusqlite::Error>(match row.get_ref(index)? {
                    rusqlite::types::ValueRef::Text(bytes) => {
                        Some(String::from_utf8_lossy(bytes).into_owned())
                    }
                    _ => None,
                })
            };
            Ok(ThreadSettings {
                model: text(0)?,
                effort: text(1)?,
            })
        })
        .optional();
    match row {
        Ok(Some(settings)) => ThreadRead::Row(settings),
        Ok(None) => ThreadRead::NoRow,
        Err(_) => ThreadRead::Unreadable,
    }
}

/// Reads `path` from the end, in a growing window (see [`TAIL_MAX_BYTES`]),
/// and returns the most recent [`TurnMarker`] found, with the time its line
/// says — a non-marker record
/// after it (e.g. a `thread_settings_applied` sync event observed trailing
/// a real `task_complete`) does not shadow it, since this scans backward
/// for the marker specifically rather than trusting the literal last line.
fn tail_turn_marker(path: &Path) -> Option<TurnRecord> {
    tail_find(path, last_turn_marker_in)
}

/// The growing-window tail read [`tail_turn_marker`] describes, for any scan of
/// the tail that either finds its answer in a window or says to widen it.
pub(crate) fn tail_find<T>(path: &Path, scan: fn(&[u8], bool) -> Option<T>) -> Option<T> {
    match tail_search(path, scan) {
        TailEnd::Found(found) => Some(found),
        TailEnd::Exhausted | TailEnd::Unread => None,
    }
}

/// How a growing-window tail search ended.
pub(crate) enum TailEnd<T> {
    Found(T),
    /// The window reached the start of the file and `scan` found nothing in all of it.
    Exhausted,
    /// The search stopped before the start of the file: the cap was reached, or the file
    /// could not be read.
    Unread,
}

/// [`tail_find`] that says why it found nothing, for a caller that must tell "there is
/// nothing in the file" from "the part that was read had nothing in it". `scan` may
/// keep what it saw of the last window it was given.
pub(crate) fn tail_search<T>(
    path: &Path,
    mut scan: impl FnMut(&[u8], bool) -> Option<T>,
) -> TailEnd<T> {
    let Ok(mut file) = File::open(path) else {
        return TailEnd::Unread;
    };
    let Ok(size) = file.metadata().map(|meta| meta.len()) else {
        return TailEnd::Unread;
    };
    let mut window = TAIL_START_BYTES;
    loop {
        let read_size = window.min(size);
        let mut buf = vec![0u8; read_size as usize];
        if file.seek(SeekFrom::Start(size - read_size)).is_err()
            || file.read_exact(&mut buf).is_err()
        {
            return TailEnd::Unread;
        }
        if let Some(found) = scan(&buf, read_size < size) {
            return TailEnd::Found(found);
        }
        if read_size >= size {
            return TailEnd::Exhausted;
        }
        if window >= TAIL_MAX_BYTES {
            return TailEnd::Unread;
        }
        window = (window * 4).min(TAIL_MAX_BYTES);
    }
}

/// Scans `buf` (a tail slice of a rollout file) line by line, from the end,
/// for the most recent [`TurnMarker`]. `leading_may_be_partial` drops the
/// first line when `buf` doesn't start at byte 0 of the file — a seek into
/// the middle of a line otherwise reads as a corrupt one, which
/// [`parse_turn_marker`] already tolerates, but dropping it avoids relying
/// on that tolerance for something that isn't actually malformed.
fn last_turn_marker_in(buf: &[u8], leading_may_be_partial: bool) -> Option<TurnRecord> {
    let text = String::from_utf8_lossy(buf);
    let mut lines: Vec<&str> = text.split('\n').collect();
    if leading_may_be_partial && !lines.is_empty() {
        lines.remove(0);
    }
    lines
        .into_iter()
        .rev()
        .find_map(|line| parse_turn_marker(line.trim()))
}

/// Parses one rollout JSONL line, returning `Some` only for an `event_msg`
/// whose payload type is one of the turn-lifecycle records: `task_started`
/// (alias `turn_started`) opens a turn; `task_complete` (alias
/// `turn_complete`, which also carries an `error` when the turn ended on one)
/// and `turn_aborted` (written when a turn is aborted, whatever the `reason`)
/// end it. Every other record shape (malformed JSON, a different `type`, a
/// different `event_msg` payload) is `None` — leniently, the same contract
/// as every other rollout/log reader in this crate. A marker whose line has no
/// readable `timestamp` is still a marker, only an undated one.
fn parse_turn_marker(line: &str) -> Option<TurnRecord> {
    if line.is_empty() {
        return None;
    }
    let value: serde_json::Value = serde_json::from_str(line).ok()?;
    if value.get("type")?.as_str()? != "event_msg" {
        return None;
    }
    let marker = match value.get("payload")?.get("type")?.as_str()? {
        "task_started" | "turn_started" => TurnMarker::TaskStarted,
        "task_complete" | "turn_complete" | "turn_aborted" => TurnMarker::TaskComplete,
        _ => return None,
    };
    let at_ms = value
        .get("timestamp")
        .and_then(serde_json::Value::as_str)
        .and_then(parse_timestamp_ms);
    Some(TurnRecord { marker, at_ms })
}

/// Milliseconds since the Unix epoch from a rollout line's `timestamp`,
/// `YYYY-MM-DDTHH:MM:SS.mmmZ` in UTC. The fraction may be missing or longer than
/// three digits (cut to milliseconds); any other zone, a field out of range or a
/// shape that is not this one is `None`, which reads as an undated line.
pub(crate) fn parse_timestamp_ms(text: &str) -> Option<u64> {
    let text = text.strip_suffix('Z')?;
    let (date, time) = text.split_once('T')?;
    let (time, fraction) = match time.split_once('.') {
        Some((time, fraction)) => (time, fraction),
        None => (time, ""),
    };
    if !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut parts = date.split('-');
    let (year, month, day) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let mut clock = time.split(':');
    let (hour, minute, second) = (clock.next()?, clock.next()?, clock.next()?);
    if clock.next().is_some() {
        return None;
    }
    // Fixed widths: a bare `parse` would take `+5`, ` 5` and the like.
    let digits = |field: &str, width: usize| {
        (field.len() == width && field.bytes().all(|b| b.is_ascii_digit()))
            .then(|| field.parse::<u32>().ok())
            .flatten()
    };
    let year = i64::from(digits(year, 4)?);
    let (month, day) = (digits(month, 2)?, digits(day, 2)?);
    let (hour, minute, second) = (digits(hour, 2)?, digits(minute, 2)?, digits(second, 2)?);
    if year < 1970
        || !(1..=12).contains(&month)
        || day == 0
        || day > days_in_month(year, month)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return None;
    }
    let milliseconds: u64 = format!("{fraction:0<3}")[..3].parse().ok()?;
    let days = u64::try_from(days_from_civil(year, month, day)).ok()?;
    let seconds = days * 86_400 + u64::from(hour * 3_600 + minute * 60 + second);
    Some(seconds * 1_000 + milliseconds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use banto_core::model::Quiescence;
    use rusqlite::Connection;
    use tempfile::TempDir;

    fn write_rollout(dir: &Path, name: &str, lines: &[String]) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, lines.join("\n") + "\n").unwrap();
        path
    }

    fn task_started() -> String {
        r#"{"type":"event_msg","payload":{"type":"task_started"}}"#.to_string()
    }

    fn task_complete() -> String {
        r#"{"type":"event_msg","payload":{"type":"task_complete"}}"#.to_string()
    }

    fn user_message() -> String {
        r#"{"type":"event_msg","payload":{"type":"user_message","message":"hi"}}"#.to_string()
    }

    // -- tail_turn_marker ---------------------------------------------

    fn marker_at(path: &Path) -> Option<TurnMarker> {
        tail_turn_marker(path).map(|record| record.marker)
    }

    #[test]
    fn a_rollout_ending_in_task_started_is_mid_turn() {
        let dir = TempDir::new().unwrap();
        let path = write_rollout(dir.path(), "r.jsonl", &[task_started(), user_message()]);
        assert_eq!(marker_at(&path), Some(TurnMarker::TaskStarted));
    }

    #[test]
    fn a_rollout_ending_in_task_complete_is_idle() {
        let dir = TempDir::new().unwrap();
        let path = write_rollout(
            dir.path(),
            "r.jsonl",
            &[task_started(), user_message(), task_complete()],
        );
        assert_eq!(marker_at(&path), Some(TurnMarker::TaskComplete));
    }

    #[test]
    fn a_second_turn_flips_back_to_task_started() {
        let dir = TempDir::new().unwrap();
        let path = write_rollout(
            dir.path(),
            "r.jsonl",
            &[
                task_started(),
                task_complete(),
                task_started(),
                user_message(),
            ],
        );
        assert_eq!(marker_at(&path), Some(TurnMarker::TaskStarted));
    }

    #[test]
    fn trailing_non_turn_events_after_task_complete_do_not_hide_it() {
        // Observed on a real idle session: a settings-sync event_msg trails
        // the real task_complete. The literal last line is not the marker,
        // but the backward scan must still find it.
        let dir = TempDir::new().unwrap();
        let settings_synced =
            r#"{"type":"event_msg","payload":{"type":"thread_settings_applied"}}"#.to_string();
        let path = write_rollout(
            dir.path(),
            "r.jsonl",
            &[
                task_started(),
                task_complete(),
                settings_synced.clone(),
                settings_synced,
            ],
        );
        assert_eq!(marker_at(&path), Some(TurnMarker::TaskComplete));
    }

    #[test]
    fn an_oversized_task_complete_line_is_still_found_by_growing_the_window() {
        // Reproduces the exact bug this module's growing-window read exists
        // to avoid: task_complete's own line can re-embed the full final
        // message and run well past a small fixed tail window. A single
        // fixed 8KB read that happens to land inside this line (no newline
        // in the window at all) would report no marker found.
        let dir = TempDir::new().unwrap();
        let huge_payload = "x".repeat(20 * 1024); // well past TAIL_START_BYTES
        let huge_task_complete = format!(
            r#"{{"type":"event_msg","payload":{{"type":"task_complete","message":"{huge_payload}"}}}}"#
        );
        let path = write_rollout(
            dir.path(),
            "r.jsonl",
            &[task_started(), user_message(), huge_task_complete],
        );
        assert_eq!(marker_at(&path), Some(TurnMarker::TaskComplete));
    }

    #[test]
    fn a_rollout_with_no_turn_marker_at_all_is_none() {
        let dir = TempDir::new().unwrap();
        let path = write_rollout(dir.path(), "r.jsonl", &[user_message()]);
        assert_eq!(marker_at(&path), None);
    }

    #[test]
    fn a_missing_rollout_file_is_none() {
        let dir = TempDir::new().unwrap();
        assert_eq!(marker_at(&dir.path().join("nope.jsonl")), None);
    }

    #[test]
    fn an_empty_rollout_file_is_none() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("r.jsonl");
        std::fs::write(&path, "").unwrap();
        assert_eq!(marker_at(&path), None);
    }

    #[test]
    fn a_malformed_trailing_line_falls_back_to_the_last_good_marker() {
        let dir = TempDir::new().unwrap();
        let path = write_rollout(
            dir.path(),
            "r.jsonl",
            &[task_started(), "{not valid json".to_string()],
        );
        assert_eq!(marker_at(&path), Some(TurnMarker::TaskStarted));
    }

    fn turn_aborted(reason: &str) -> String {
        format!(r#"{{"type":"event_msg","payload":{{"type":"turn_aborted","reason":"{reason}"}}}}"#)
    }

    fn lifecycle(kind: &str) -> String {
        format!(r#"{{"type":"event_msg","payload":{{"type":"{kind}"}}}}"#)
    }

    fn marker_of(lines: &[String]) -> Option<TurnMarker> {
        let dir = TempDir::new().unwrap();
        let path = write_rollout(dir.path(), "r.jsonl", lines);
        marker_at(&path)
    }

    #[test]
    fn a_turn_that_was_aborted_after_it_started_is_idle() {
        let lines = [task_started(), user_message(), turn_aborted("interrupted")];
        assert_eq!(marker_of(&lines), Some(TurnMarker::TaskComplete));
    }

    #[test]
    fn every_abort_reason_ends_the_turn() {
        for reason in ["interrupted", "replaced", "review_ended", "budget_limited"] {
            let lines = [task_started(), turn_aborted(reason)];
            assert_eq!(
                marker_of(&lines),
                Some(TurnMarker::TaskComplete),
                "{reason}"
            );
        }
    }

    #[test]
    fn a_turn_started_after_an_abort_is_mid_turn_again() {
        let lines = [
            task_started(),
            turn_aborted("interrupted"),
            task_started(),
            user_message(),
        ];
        assert_eq!(marker_of(&lines), Some(TurnMarker::TaskStarted));
        // A replaced turn followed by the turn that replaced it.
        let lines = [task_started(), turn_aborted("replaced"), task_started()];
        assert_eq!(marker_of(&lines), Some(TurnMarker::TaskStarted));
    }

    #[test]
    fn the_turn_spellings_are_the_same_markers_as_the_task_ones() {
        assert_eq!(
            marker_of(&[lifecycle("turn_started")]),
            Some(TurnMarker::TaskStarted)
        );
        assert_eq!(
            marker_of(&[lifecycle("turn_started"), lifecycle("turn_complete")]),
            Some(TurnMarker::TaskComplete)
        );
        // Mixed spellings pair like any other.
        assert_eq!(
            marker_of(&[lifecycle("task_started"), lifecycle("turn_complete")]),
            Some(TurnMarker::TaskComplete)
        );
        assert_eq!(
            marker_of(&[
                lifecycle("turn_started"),
                lifecycle("task_complete"),
                lifecycle("turn_started")
            ]),
            Some(TurnMarker::TaskStarted)
        );
    }

    #[test]
    fn a_turn_that_ended_on_an_error_is_idle() {
        let complete_with_error =
            r#"{"type":"event_msg","payload":{"type":"turn_complete","error":"stream closed"}}"#
                .to_string();
        assert_eq!(
            marker_of(&[task_started(), complete_with_error]),
            Some(TurnMarker::TaskComplete)
        );
    }

    #[test]
    fn a_start_with_no_end_stays_mid_turn_and_nothing_readable_stays_unknown() {
        // The marker alone: a start with no end after it is a start. Whether that
        // turn is still running is `is_thread_idle`'s to say, from the owner's start
        // (tests below), and with no owner time it says what this does.
        assert_eq!(
            marker_of(&[task_started(), user_message()]),
            Some(TurnMarker::TaskStarted)
        );
        // An abort-shaped record that is not an `event_msg` is no marker.
        let not_an_event =
            r#"{"type":"response_item","payload":{"type":"turn_aborted"}}"#.to_string();
        assert_eq!(marker_of(&[not_an_event]), None);
        assert_eq!(marker_of(&[user_message()]), None);
    }

    // -- rollout_path_for -----------------------------------------------

    fn threads_db(dir: &TempDir) -> CodexHome {
        let home = CodexHome::new(dir.path().to_path_buf());
        std::fs::create_dir_all(home.root()).unwrap();
        let conn = Connection::open(home.threads_db_path()).unwrap();
        conn.execute_batch(
            "CREATE TABLE threads (id TEXT PRIMARY KEY, rollout_path TEXT NOT NULL)",
        )
        .unwrap();
        home
    }

    #[test]
    fn rollout_path_for_reads_the_matching_row() {
        let dir = TempDir::new().unwrap();
        let home = threads_db(&dir);
        Connection::open(home.threads_db_path())
            .unwrap()
            .execute(
                "INSERT INTO threads (id, rollout_path) VALUES ('t1', 'C:/rollouts/t1.jsonl')",
                [],
            )
            .unwrap();
        assert_eq!(
            rollout_path_for(&home, "t1"),
            Some(PathBuf::from("C:/rollouts/t1.jsonl"))
        );
    }

    #[test]
    fn rollout_path_for_is_none_for_an_unknown_id() {
        let dir = TempDir::new().unwrap();
        let home = threads_db(&dir);
        assert_eq!(rollout_path_for(&home, "nope"), None);
    }

    #[test]
    fn rollout_path_for_is_none_when_state_db_is_missing() {
        let dir = TempDir::new().unwrap();
        let home = CodexHome::new(dir.path().to_path_buf());
        assert_eq!(rollout_path_for(&home, "t1"), None);
    }

    // -- thread_settings ------------------------------------------------

    /// A `threads` table with the settings columns, as this Codex writes it.
    fn threads_db_with_settings(dir: &TempDir) -> CodexHome {
        let home = CodexHome::new(dir.path().to_path_buf());
        std::fs::create_dir_all(home.root()).unwrap();
        Connection::open(home.threads_db_path())
            .unwrap()
            .execute_batch(
                "CREATE TABLE threads (id TEXT PRIMARY KEY, rollout_path TEXT NOT NULL,                  model TEXT, reasoning_effort TEXT)",
            )
            .unwrap();
        home
    }

    fn insert_thread(home: &CodexHome, values: &str) {
        Connection::open(home.threads_db_path())
            .unwrap()
            .execute(
                &format!(
                    "INSERT INTO threads (id, rollout_path, model, reasoning_effort)                      VALUES ('t1', 'r.jsonl', {values})"
                ),
                [],
            )
            .unwrap();
    }

    #[test]
    fn thread_settings_reads_the_model_and_the_effort_as_written() {
        let dir = TempDir::new().unwrap();
        let home = threads_db_with_settings(&dir);
        insert_thread(&home, "'gpt-0-fixture', 'high'");
        assert_eq!(
            thread_settings(&home, "t1"),
            ThreadRead::Row(ThreadSettings {
                model: Some("gpt-0-fixture".to_string()),
                effort: Some("high".to_string()),
            })
        );
    }

    #[test]
    fn thread_settings_with_null_columns_is_a_row_with_nothing_in_it() {
        let dir = TempDir::new().unwrap();
        let home = threads_db_with_settings(&dir);
        insert_thread(&home, "NULL, NULL");
        assert_eq!(
            thread_settings(&home, "t1"),
            ThreadRead::Row(ThreadSettings {
                model: None,
                effort: None,
            })
        );
        // One of them set does not borrow the other's answer.
        Connection::open(home.threads_db_path())
            .unwrap()
            .execute("UPDATE threads SET model = 'gpt-0-fixture'", [])
            .unwrap();
        assert_eq!(
            thread_settings(&home, "t1"),
            ThreadRead::Row(ThreadSettings {
                model: Some("gpt-0-fixture".to_string()),
                effort: None,
            })
        );
    }

    #[test]
    fn thread_settings_on_a_schema_without_the_columns_still_finds_the_row() {
        let dir = TempDir::new().unwrap();
        let home = threads_db(&dir);
        Connection::open(home.threads_db_path())
            .unwrap()
            .execute(
                "INSERT INTO threads (id, rollout_path) VALUES ('t1', 'r.jsonl')",
                [],
            )
            .unwrap();
        assert_eq!(
            thread_settings(&home, "t1"),
            ThreadRead::Row(ThreadSettings {
                model: None,
                effort: None,
            })
        );
    }

    #[test]
    fn thread_settings_has_no_row_only_when_the_database_was_read() {
        let dir = TempDir::new().unwrap();
        let home = threads_db_with_settings(&dir);
        assert_eq!(thread_settings(&home, "nope"), ThreadRead::NoRow);
    }

    #[test]
    fn thread_settings_is_unreadable_for_a_missing_database_a_missing_table_and_a_bad_file() {
        let empty = TempDir::new().unwrap();
        let home = CodexHome::new(empty.path().to_path_buf());
        assert_eq!(thread_settings(&home, "t1"), ThreadRead::Unreadable);

        // A database that opens and has no `threads` table: Codex moved its state.
        let dir = TempDir::new().unwrap();
        let home = CodexHome::new(dir.path().to_path_buf());
        Connection::open(home.threads_db_path())
            .unwrap()
            .execute("CREATE TABLE other (id TEXT)", [])
            .unwrap();
        assert_eq!(thread_settings(&home, "t1"), ThreadRead::Unreadable);

        // A file that is not a database.
        let dir = TempDir::new().unwrap();
        let home = CodexHome::new(dir.path().to_path_buf());
        std::fs::write(home.threads_db_path(), "not a database, only text").unwrap();
        assert_eq!(thread_settings(&home, "t1"), ThreadRead::Unreadable);
    }

    // -- is_thread_idle: the full path ------------------------------------

    #[test]
    fn is_thread_idle_end_to_end_mid_turn_and_idle() {
        let dir = TempDir::new().unwrap();
        let home = threads_db(&dir);
        let rollout = write_rollout(dir.path(), "r.jsonl", &[task_started(), user_message()]);
        Connection::open(home.threads_db_path())
            .unwrap()
            .execute(
                "INSERT INTO threads (id, rollout_path) VALUES ('t1', ?1)",
                [rollout.to_string_lossy().to_string()],
            )
            .unwrap();
        assert_eq!(is_thread_idle(&home, "t1", None, None), Some(false));

        std::fs::write(
            &rollout,
            format!(
                "{}\n{}\n{}\n",
                task_started(),
                user_message(),
                task_complete()
            ),
        )
        .unwrap();
        assert_eq!(is_thread_idle(&home, "t1", None, None), Some(true));
    }

    #[test]
    fn a_hosted_codex_threads_quiescence_follows_its_last_turn_marker() {
        let dir = TempDir::new().unwrap();
        let home = threads_db(&dir);
        let rollout = write_rollout(dir.path(), "r.jsonl", &[task_started()]);
        Connection::open(home.threads_db_path())
            .unwrap()
            .execute(
                "INSERT INTO threads (id, rollout_path) VALUES ('t1', ?1)",
                [rollout.to_string_lossy().to_string()],
            )
            .unwrap();
        let quiescence = || Quiescence::from_probe(is_thread_idle(&home, "t1", None, None));

        assert_eq!(quiescence(), Quiescence::NotIdle, "task_started: mid-turn");

        std::fs::write(
            &rollout,
            format!("{}\n{}\n", task_started(), task_complete()),
        )
        .unwrap();
        assert_eq!(quiescence(), Quiescence::Idle, "task_complete: turn ended");

        // Nothing usable is Unknown, never Idle: no marker, no such thread,
        // an unreadable rollout.
        std::fs::write(&rollout, format!("{}\n", user_message())).unwrap();
        assert_eq!(quiescence(), Quiescence::Unknown, "no marker");
        assert_eq!(
            Quiescence::from_probe(is_thread_idle(&home, "nope", None, None)),
            Quiescence::Unknown,
            "no such thread"
        );
        std::fs::remove_file(&rollout).unwrap();
        assert_eq!(quiescence(), Quiescence::Unknown, "rollout gone");
    }

    #[test]
    fn an_interrupted_thread_reads_idle_end_to_end() {
        let dir = TempDir::new().unwrap();
        let home = threads_db(&dir);
        let rollout = write_rollout(
            dir.path(),
            "r.jsonl",
            &[task_started(), user_message(), turn_aborted("interrupted")],
        );
        Connection::open(home.threads_db_path())
            .unwrap()
            .execute(
                "INSERT INTO threads (id, rollout_path) VALUES ('t1', ?1)",
                [rollout.to_string_lossy().to_string()],
            )
            .unwrap();
        assert_eq!(is_thread_idle(&home, "t1", None, None), Some(true));
        assert_eq!(
            Quiescence::from_probe(is_thread_idle(&home, "t1", None, None)),
            Quiescence::Idle
        );
    }

    #[test]
    fn is_thread_idle_is_none_for_an_unknown_session() {
        let dir = TempDir::new().unwrap();
        let home = threads_db(&dir);
        assert_eq!(is_thread_idle(&home, "nope", None, None), None);
    }

    #[test]
    fn is_thread_idle_reports_sqlite_time_but_no_rollout_time_when_the_thread_is_unknown() {
        // The rollout lookup never runs at all when the sqlite step already
        // came up empty — `rollout` should read as the zero default, not
        // some incidental non-zero value. Not asserting `sqlite` is
        // non-zero: a real read can land at 0us on a fast machine with a
        // warm page cache, and this test must not become flaky by
        // demanding otherwise — the shape this proves is that `rollout`
        // specifically is skipped, not that either duration is large.
        let dir = TempDir::new().unwrap();
        let home = threads_db(&dir);
        let mut timing = CodexActivityTiming::default();
        is_thread_idle(&home, "nope", None, Some(&mut timing));
        assert_eq!(timing.rollout, Duration::ZERO);
    }

    // -- a turn cut by the process's death -------------------------------

    const MORNING: &str = "2026-12-01T10:00:00.000Z";

    fn dated(kind: &str, timestamp: &str) -> String {
        format!(r#"{{"timestamp":"{timestamp}","type":"event_msg","payload":{{"type":"{kind}"}}}}"#)
    }

    fn at_utc(timestamp: &str) -> SystemTime {
        UNIX_EPOCH + Duration::from_millis(parse_timestamp_ms(timestamp).unwrap())
    }

    /// What `is_thread_idle` says for a thread whose rollout is `lines`, when the
    /// process that owns it started at `owner`.
    fn idle_for(lines: &[String], owner: Option<SystemTime>) -> Option<bool> {
        let dir = TempDir::new().unwrap();
        let home = threads_db(&dir);
        let rollout = write_rollout(dir.path(), "r.jsonl", lines);
        Connection::open(home.threads_db_path())
            .unwrap()
            .execute(
                "INSERT INTO threads (id, rollout_path) VALUES ('t1', ?1)",
                [rollout.to_string_lossy().to_string()],
            )
            .unwrap();
        is_thread_idle(&home, "t1", owner, None)
    }

    #[test]
    fn a_start_older_than_the_owner_reads_idle() {
        let lines = [
            dated("task_started", "2026-12-01T09:59:59.999Z"),
            user_message(),
        ];
        assert_eq!(idle_for(&lines, Some(at_utc(MORNING))), Some(true));
        // A day older, and with later non-lifecycle records after it.
        let lines = [
            dated("task_started", "2026-11-30T10:00:00.000Z"),
            user_message(),
            user_message(),
        ];
        assert_eq!(idle_for(&lines, Some(at_utc(MORNING))), Some(true));
        // The spelling is no different.
        let lines = [dated("turn_started", "2026-11-30T10:00:00.000Z")];
        assert_eq!(idle_for(&lines, Some(at_utc(MORNING))), Some(true));
    }

    #[test]
    fn a_start_newer_than_the_owner_reads_busy() {
        // Written by the owner itself, the instant it started or any time after.
        for timestamp in [
            MORNING,
            "2026-12-01T10:00:00.001Z",
            "2026-12-01T10:05:00.000Z",
        ] {
            let lines = [dated("task_started", timestamp), user_message()];
            assert_eq!(
                idle_for(&lines, Some(at_utc(MORNING))),
                Some(false),
                "{timestamp}"
            );
        }
        // The newest marker decides: the cut start is followed by the owner's own.
        let lines = [
            dated("task_started", "2026-11-30T10:00:00.000Z"),
            user_message(),
            dated("task_started", "2026-12-01T10:01:00.000Z"),
        ];
        assert_eq!(idle_for(&lines, Some(at_utc(MORNING))), Some(false));
    }

    #[test]
    fn with_no_owner_time_a_start_reads_busy() {
        let lines = [dated("task_started", "2020-01-01T00:00:00.000Z")];
        assert_eq!(idle_for(&lines, None), Some(false));
        // An owner from before the epoch is no time at all.
        let before_epoch = UNIX_EPOCH - Duration::from_secs(1);
        assert_eq!(idle_for(&lines, Some(before_epoch)), Some(false));
    }

    #[test]
    fn a_start_with_an_unreadable_timestamp_reads_busy() {
        let owner = Some(at_utc(MORNING));
        let undated = task_started();
        let number =
            r#"{"timestamp":1606780800,"type":"event_msg","payload":{"type":"task_started"}}"#;
        for line in [
            undated.as_str(),
            number,
            &dated("task_started", "yesterday"),
            &dated("task_started", "2020-01-01T00:00:00.000+09:00"),
            &dated("task_started", "2020-01-01 00:00:00.000Z"),
            &dated("task_started", "2020-02-30T00:00:00.000Z"),
            &dated("task_started", "2020-01-01T24:00:00.000Z"),
            &dated("task_started", ""),
        ] {
            assert_eq!(idle_for(&[line.to_string()], owner), Some(false), "{line}");
        }
    }

    #[test]
    fn end_markers_read_as_they_did_whatever_the_owner_time() {
        let owner = Some(at_utc(MORNING));
        for end in ["task_complete", "turn_complete", "turn_aborted"] {
            for timestamp in ["2026-11-30T10:00:00.000Z", "2026-12-01T11:00:00.000Z"] {
                let lines = [
                    dated("task_started", "2026-11-30T09:59:00.000Z"),
                    dated(end, timestamp),
                ];
                assert_eq!(idle_for(&lines, owner), Some(true), "{end} {timestamp}");
                assert_eq!(idle_for(&lines, None), Some(true), "{end} {timestamp}");
            }
        }
        // And a rollout with no marker at all is still nothing known.
        assert_eq!(idle_for(&[user_message()], owner), None);
    }

    #[test]
    fn the_seconds_precision_owner_reads_a_start_cut_only_beyond_the_margin() {
        // The owner's start as `ProcessStartTime` gives it: whole seconds.
        let started = parse_timestamp_ms(MORNING).unwrap() / 1000;
        let owner = Some(owner_start_from_seconds(started));
        let read = |timestamp| idle_for(&[dated("task_started", timestamp)], owner);
        // Strictly older than the start by more than the margin: cut.
        assert_eq!(read("2026-12-01T09:59:57.999Z"), Some(true));
        assert_eq!(read("2026-12-01T09:00:00.000Z"), Some(true));
        // Exactly the margin, and anything nearer the start or after it: busy,
        // the way a start always read before it was dated.
        assert_eq!(read("2026-12-01T09:59:58.000Z"), Some(false));
        assert_eq!(read("2026-12-01T09:59:59.999Z"), Some(false));
        assert_eq!(read(MORNING), Some(false));
        assert_eq!(read("2026-12-01T10:00:01.000Z"), Some(false));
        // The margin is the one this module documents, and cannot run before 1970.
        assert_eq!(
            owner_start_from_seconds(started),
            at_utc("2026-12-01T09:59:58.000Z")
        );
        assert_eq!(owner_start_from_seconds(1), UNIX_EPOCH);
    }

    #[test]
    fn a_rollout_timestamp_reads_to_the_millisecond_in_utc() {
        assert_eq!(parse_timestamp_ms("1970-01-01T00:00:00.000Z"), Some(0));
        assert_eq!(parse_timestamp_ms("1970-01-01T00:00:01.250Z"), Some(1_250));
        assert_eq!(
            parse_timestamp_ms("2000-01-01T00:00:00.000Z"),
            Some(946_684_800_000)
        );
        assert_eq!(
            parse_timestamp_ms("2026-12-01T00:00:00.000Z"),
            Some(1_796_083_200_000)
        );
        // A leap day, and the last second of a year.
        assert_eq!(
            parse_timestamp_ms("2024-02-29T12:34:56.789Z"),
            Some(1_709_210_096_789)
        );
        assert_eq!(
            parse_timestamp_ms("2026-12-31T23:59:59.999Z"),
            Some(1_798_761_599_999)
        );
        // The fraction is cut to milliseconds, or absent.
        assert_eq!(
            parse_timestamp_ms("2026-12-01T00:00:00.1234567Z"),
            Some(1_796_083_200_123)
        );
        assert_eq!(
            parse_timestamp_ms("2026-12-01T00:00:00.5Z"),
            Some(1_796_083_200_500)
        );
        assert_eq!(
            parse_timestamp_ms("2026-12-01T00:00:00Z"),
            Some(1_796_083_200_000)
        );
        // Not this shape: no zone, another zone, a field short or out of range.
        for bad in [
            "",
            "2026-12-01T00:00:00.000",
            "2026-12-01T00:00:00.000+00:00",
            "2026-12-01T00:00:00.abcZ",
            "2026-12-1T00:00:00.000Z",
            "2026-13-01T00:00:00.000Z",
            "2026-00-01T00:00:00.000Z",
            "2026-12-00T00:00:00.000Z",
            "2023-02-29T00:00:00.000Z",
            "2026-12-01T00:60:00.000Z",
            "2026-12-01T00:00:60.000Z",
            "1969-12-31T23:59:59.999Z",
            "+026-12-01T00:00:00.000Z",
            "2026-12-01T00:00.000Z",
        ] {
            assert_eq!(parse_timestamp_ms(bad), None, "{bad:?}");
        }
    }
}
