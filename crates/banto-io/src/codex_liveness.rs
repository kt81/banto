//! Codex session liveness — the Codex-side half of AGENTS.md invariant 4
//! (never double-resume). Separate from [`crate::status`], which stays
//! product-agnostic (bare pid arithmetic, no process-name matching) and is
//! not touched by this module at all: the per-product dispatch this would
//! otherwise force into `status/` lives here, and in this module's own
//! callers, instead.
//!
//! Codex has no per-session live-state file the way Claude's
//! `sessions/<pid>.json` is one. What it has: `logs_2.sqlite`'s `logs`
//! table —
//! ```sql
//! CREATE TABLE logs (
//!     id INTEGER PRIMARY KEY AUTOINCREMENT, ts INTEGER NOT NULL,
//!     ts_nanos INTEGER NOT NULL, level TEXT NOT NULL, target TEXT NOT NULL,
//!     thread_id TEXT, process_uuid TEXT, ...
//! );
//! CREATE INDEX idx_logs_thread_id_ts ON logs(thread_id, ts DESC, ts_nanos DESC, id DESC);
//! ```
//! (real schema, read from a real `~/.codex/logs_2.sqlite` on this machine,
//! 2026-07-27 — not assumed). `process_uuid` is `pid:<PID>:<suffix>`; the
//! newest row per `thread_id` (the index above exists for exactly this
//! query) names the pid that most recently wrote to that session. Confirmed
//! against that same real, live database: the newest row's pid for the
//! session actually running that moment matched a real, live process
//! (cross-checked via `Win32_Process`), and three finished sessions'
//! newest rows named three dead pids.

use std::collections::BTreeSet;

use rusqlite::{Connection, OptionalExtension};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

use crate::codex_home::CodexHome;
use crate::sqlite_ro::open_read_only;

/// A process's own start time, for the pid-recycling guard
/// [`is_thread_alive`] needs. Its own small trait, not a `status::
/// ProcessProbe` method: `status/` stays free of any Codex-shaped concern,
/// full stop — see this module's own doc.
pub trait ProcessStartTime {
    /// `None` if no process is alive at `pid` right now, or if one is but its
    /// start time could not be read (a process of another account, say).
    /// `Some(unix_seconds)` — that process's own start time — otherwise. Both
    /// facts come from one query so there is no gap between "is it alive" and
    /// "when did it start" for a pid to change identity in.
    fn start_time(&self, pid: u32) -> Option<u64>;
}

/// `sysinfo` reports a start time of 0 for a process it found but could not
/// open (read from sysinfo 0.39.6's source, not observed: on Windows
/// `OpenProcess` fails for a process of another account and the process stays
/// listed). No real process starts at the Unix epoch, so 0 means "unreadable",
/// and it must not reach the recycling guard: `0 <= log_ts` always passes, so
/// a dead thread whose pid now belongs to such a process read as alive.
fn readable_start_time(seconds: u64) -> Option<u64> {
    (seconds != 0).then_some(seconds)
}

/// [`ProcessStartTime`] backed by the `sysinfo` crate — the same query
/// pattern as `status::probe::SysinfoProbe::is_alive` (refresh only the
/// queried pid, cheapest refresh kind, never walk the full process table),
/// duplicated rather than reused: that type lives in `status/`, which this
/// module does not depend on.
///
/// Deliberately *does* go through `sysinfo`'s own `Process::start_time()`
/// here — unlike `SysinfoProbe::is_alive_matching`, which avoids it because
/// that check needs Claude's raw `/proc` tick count for an exact match.
/// This check only needs a wall-clock comparison against `logs.ts` (unix
/// seconds — confirmed against a real log row's value next to the current
/// time), which is exactly what `start_time()` reports, on every platform
/// `sysinfo` supports — including Windows, where the Claude-side ticks
/// comparison has no equivalent at all.
#[derive(Debug, Default, Clone, Copy)]
pub struct SysinfoStartTime;

impl ProcessStartTime for SysinfoStartTime {
    fn start_time(&self, pid: u32) -> Option<u64> {
        let pid = Pid::from_u32(pid);
        let mut system = System::new();
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[pid]),
            true,
            ProcessRefreshKind::nothing(),
        );
        system
            .process(pid)
            .and_then(|p| readable_start_time(p.start_time()))
    }
}

/// Whether `thread_id`'s Codex session is currently alive.
///
/// Degrades to `false` — never an error, never a panic — for every failure
/// mode: a missing `logs_2.sqlite` (Codex never run, or logging off), a
/// `thread_id` with no rows yet (the startup window before anything is
/// tagged), a malformed `process_uuid`, or a pruned/corrupt log database.
/// `false` is the safe direction here: a caller uses this to *refuse* a
/// resume (AGENTS.md invariant 4) only when it gets back a positive "yes,
/// this is live" signal, so under-reporting liveness never manufactures a
/// refusal banto can't justify — the same asymmetry `banto_io::status`'s
/// own bare-pid fallback already accepts on the Claude side. The residual
/// risk this leaves — a session live in that startup window still gets
/// resumed — is the same class of risk Claude's own live-file check
/// already carries for a session that hasn't written `sessions/<pid>.json`
/// yet; both are secondary guards behind the engine's own reuse of a pane
/// banto already hosts, not the only line of defense.
pub fn is_thread_alive(
    codex_home: &CodexHome,
    thread_id: &str,
    start_time: &dyn ProcessStartTime,
) -> bool {
    let db_path = codex_home.logs_db_path();
    if !db_path.exists() {
        return false;
    }
    let Ok(conn) = open_read_only(&db_path) else {
        return false;
    };
    newest_thread_is_alive(&conn, thread_id, start_time)
}

/// Whether `thread_id`'s newest log row names `pid` as a live process that wrote
/// it (the recycling guard of [`is_thread_alive`]). A pane's own child is the
/// process that switched threads inside it with `/new`, `/clear`, `/fork` or
/// `/resume`, so a thread the pane's pid wrote last is the pane's, and one a
/// different process wrote last is not. `false` for every failure mode, like
/// [`is_thread_alive`]: a caller moves a pane onto a thread only on a positive
/// answer.
pub fn is_thread_owned_by(
    codex_home: &CodexHome,
    thread_id: &str,
    pid: u32,
    start_time: &dyn ProcessStartTime,
) -> bool {
    let db_path = codex_home.logs_db_path();
    if !db_path.exists() {
        return false;
    }
    let Ok(conn) = open_read_only(&db_path) else {
        return false;
    };
    newest_live_pid(&conn, thread_id, start_time) == Some(pid)
}

/// When the process that owns `thread_id` started, in unix seconds: `Some` exactly
/// when [`is_thread_alive`] is true. For a reader that has no pane handle to ask
/// (the `_mcp` process), this is the owner time `codex_activity::is_thread_idle`
/// dates a turn start against. Whole seconds is all `ProcessStartTime` gives, so
/// `codex_activity::owner_start_from_seconds` is how to turn it into that time.
pub fn thread_owner_started_at(
    codex_home: &CodexHome,
    thread_id: &str,
    start_time: &dyn ProcessStartTime,
) -> Option<u64> {
    let db_path = codex_home.logs_db_path();
    if !db_path.exists() {
        return None;
    }
    let conn = open_read_only(&db_path).ok()?;
    newest_live_process(&conn, thread_id, start_time).map(|(_, started_at)| started_at)
}

/// An incremental, bounded scan of log rows written after a child was spawned.
pub struct CodexLogScan {
    file: same_file::Handle,
    cursor: i64,
    associations: BTreeSet<String>,
    started: Option<u64>,
    invalid: bool,
}

/// Decline SQLite crash residue that a read-only open could recreate a sidecar for.
pub fn attribution_db_readable(path: &std::path::Path) -> bool {
    let wal = crate::sqlite_ro::wal_sidecar_path(path);
    let mut shm = path.as_os_str().to_owned();
    shm.push("-shm");
    !wal.exists() || std::path::Path::new(&shm).exists()
}

impl CodexLogScan {
    /// Capture the log's current high-water mark before spawning the child.
    pub fn open(home: &CodexHome) -> Option<Self> {
        let path = home.logs_db_path();
        if !attribution_db_readable(&path) {
            return None;
        }
        let file = same_file::Handle::from_path(&path).ok()?;
        let conn = open_read_only(&path).ok()?;
        let cursor = conn
            .query_row("SELECT COALESCE(MAX(id), 0) FROM logs", [], |row| {
                row.get(0)
            })
            .ok()?;
        if file != same_file::Handle::from_path(&path).ok()? {
            return None;
        }
        Some(Self {
            file,
            cursor,
            associations: BTreeSet::new(),
            started: None,
            invalid: false,
        })
    }

    /// Bind the snapshot to the spawned process while its PID is still fresh.
    pub fn bind_pid(&mut self, pid: u32, start_time: &dyn ProcessStartTime) -> bool {
        self.started = start_time.start_time(pid);
        self.started.is_some()
    }

    /// Return an identity only after all rows through this poll's high-water mark
    /// are read, and only when exactly one of the pid's logged threads is among
    /// `candidates` (the caller's `threads` rows for this pane).
    pub fn poll(
        &mut self,
        home: &CodexHome,
        candidates: &[String],
        pid: u32,
        since: u64,
        start_time: &dyn ProcessStartTime,
    ) -> Option<String> {
        const BATCH: i64 = 2048;
        if self.invalid {
            return None;
        }
        let started = self.started?;
        if start_time.start_time(pid)? != started {
            return None;
        }
        let path = home.logs_db_path();
        if !attribution_db_readable(&path) || !attribution_db_readable(&home.threads_db_path()) {
            return None;
        }
        if self.file != same_file::Handle::from_path(&path).ok()? {
            self.invalid = true;
            return None;
        }
        let conn = open_read_only(&path).ok()?;
        conn.execute_batch("BEGIN").ok()?;
        let high: i64 = conn
            .query_row("SELECT COALESCE(MAX(id), 0) FROM logs", [], |row| {
                row.get(0)
            })
            .ok()?;
        if high < self.cursor {
            self.invalid = true;
            return None;
        }
        let mut stmt = conn.prepare("SELECT id, ts, thread_id, process_uuid FROM logs WHERE id > ?1 AND id <= ?2 ORDER BY id LIMIT ?3").ok()?;
        let rows = stmt
            .query_map(rusqlite::params![self.cursor, high, BATCH], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            })
            .ok()?;
        for result in rows {
            let (id, ts, thread, uuid) = result.ok()?;
            self.cursor = id;
            if ts >= 0
                && ts as u64 >= since
                && ts as u64 >= started
                && uuid.as_deref().and_then(parse_pid) == Some(pid)
                && let Some(thread) = thread
            {
                self.associations.insert(thread);
                if self.associations.len() > 1024 {
                    self.invalid = true;
                    return None;
                }
            }
        }
        if self.file != same_file::Handle::from_path(&path).ok()? {
            self.invalid = true;
            return None;
        }
        if self.cursor < high {
            return None;
        }
        // Only an id the caller holds a `threads` row for can be the pane's
        // thread. Codex logs other ids from the same pid that never get a row:
        // its TUI starts an ephemeral thread to title the conversation after the
        // first message (seen on codex-cli 0.171.0), and counting those made
        // every operator-started pane ambiguous for good. Brigade panes escaped
        // because their title thread fails to start. The candidates already
        // exclude sub-agent threads (`find_new_sessions_in`), so that test is
        // not repeated here. A real thread's row exists only once its first
        // message is persisted, which comes before the title thread's first log
        // row, so until then nothing resolves and afterwards the real id is the
        // one candidate.
        let mut eligible = self
            .associations
            .iter()
            .filter(|id| candidates.contains(id));
        let id = eligible.next()?;
        eligible.next().is_none().then(|| id.clone())
    }
}

/// Every thread for which Codex's log database can currently prove a live
/// process.  Opens the database once for a pull that needs to inspect many
/// sessions, rather than repeating the connection setup per row.
pub fn live_thread_ids(
    codex_home: &CodexHome,
    start_time: &dyn ProcessStartTime,
) -> BTreeSet<String> {
    let db_path = codex_home.logs_db_path();
    if !db_path.exists() {
        return BTreeSet::new();
    }
    let Ok(conn) = open_read_only(&db_path) else {
        return BTreeSet::new();
    };
    let Ok(mut statement) = conn.prepare(
        "SELECT DISTINCT thread_id FROM logs WHERE thread_id IS NOT NULL AND process_uuid IS NOT NULL",
    ) else {
        return BTreeSet::new();
    };
    let Ok(ids) = statement.query_map([], |row| row.get::<_, String>(0)) else {
        return BTreeSet::new();
    };
    ids.flatten()
        .filter(|thread_id| newest_thread_is_alive(&conn, thread_id, start_time))
        .collect()
}

/// Return the subset of `candidate_ids` whose newest Codex log row still
/// proves a live process.  This is the resident-list counterpart to
/// [`live_thread_ids`]: it deliberately limits SQLite work to the rows the
/// caller is about to render, then refreshes every candidate PID through one
/// `sysinfo::System` snapshot rather than constructing one system per PID.
///
/// Missing/corrupt data degrades to an empty set.  That is an honest absence
/// of proof, never a claim that a Codex session is dead.
pub fn live_candidate_thread_ids(
    codex_home: &CodexHome,
    candidate_ids: impl IntoIterator<Item = String>,
) -> BTreeSet<String> {
    let candidate_ids = candidate_ids.into_iter().collect::<Vec<_>>();
    if candidate_ids.is_empty() {
        return BTreeSet::new();
    }
    let db_path = codex_home.logs_db_path();
    if !db_path.exists() {
        return BTreeSet::new();
    }
    let Ok(conn) = open_read_only(&db_path) else {
        return BTreeSet::new();
    };
    let candidates = newest_candidate_processes(&conn, &candidate_ids);
    if candidates.is_empty() {
        return BTreeSet::new();
    }
    // One process can own several candidates, and sysinfo removes a process
    // whose pid it is handed a second time.
    let pids = candidates
        .iter()
        .map(|candidate| Pid::from_u32(candidate.pid))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&pids),
        true,
        ProcessRefreshKind::nothing(),
    );
    candidates
        .into_iter()
        .filter(|candidate| {
            system
                .process(Pid::from_u32(candidate.pid))
                .and_then(|process| readable_start_time(process.start_time()))
                .is_some_and(|started_at| started_at as i64 <= candidate.log_ts)
        })
        .map(|candidate| candidate.thread_id)
        .collect()
}

#[derive(Debug, PartialEq, Eq)]
struct CandidateProcess {
    thread_id: String,
    log_ts: i64,
    pid: u32,
}

/// Read one newest process record per already-known candidate.  The resident
/// caller supplies the list from `threads`, so this never scans every thread
/// that has ever appeared in `logs` (unlike pull-only [`live_thread_ids`]).
fn newest_candidate_processes(
    conn: &Connection,
    candidate_ids: &[String],
) -> Vec<CandidateProcess> {
    let Ok(mut statement) = conn.prepare(
        "SELECT ts, process_uuid FROM logs \
         WHERE thread_id = ?1 AND process_uuid IS NOT NULL \
         ORDER BY ts DESC, ts_nanos DESC, id DESC LIMIT 1",
    ) else {
        return Vec::new();
    };
    candidate_ids
        .iter()
        .filter_map(|thread_id| {
            statement
                .query_row([thread_id], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
                })
                .optional()
                .ok()
                .flatten()
                .and_then(|(log_ts, process_uuid)| {
                    parse_pid(&process_uuid).map(|pid| CandidateProcess {
                        thread_id: thread_id.clone(),
                        log_ts,
                        pid,
                    })
                })
        })
        .collect()
}

fn newest_thread_is_alive(
    conn: &Connection,
    thread_id: &str,
    start_time: &dyn ProcessStartTime,
) -> bool {
    newest_live_process(conn, thread_id, start_time).is_some()
}

/// The pid `thread_id`'s newest log row names, when that process is alive and
/// started no later than the row: the process that wrote it.
fn newest_live_pid(
    conn: &Connection,
    thread_id: &str,
    start_time: &dyn ProcessStartTime,
) -> Option<u32> {
    newest_live_process(conn, thread_id, start_time).map(|(pid, _)| pid)
}

/// [`newest_live_pid`] with that process's start time (unix seconds) beside it.
fn newest_live_process(
    conn: &Connection,
    thread_id: &str,
    start_time: &dyn ProcessStartTime,
) -> Option<(u32, u64)> {
    let newest: Option<(i64, String)> = conn
        .query_row(
            "SELECT ts, process_uuid FROM logs \
             WHERE thread_id = ?1 AND process_uuid IS NOT NULL \
             ORDER BY ts DESC, ts_nanos DESC, id DESC LIMIT 1",
            [thread_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .ok()
        .flatten();
    let (log_ts, process_uuid) = newest?;
    let pid = parse_pid(&process_uuid)?;
    let started_at = start_time.start_time(pid)?;
    // Recycling guard: a process that started strictly after this log row
    // was written cannot be the one that wrote it, even though it now
    // holds the same pid.
    (started_at as i64 <= log_ts).then_some((pid, started_at))
}

/// Parse the pid out of a `process_uuid` column value (`pid:<PID>:<suffix>`).
fn parse_pid(process_uuid: &str) -> Option<u32> {
    process_uuid
        .strip_prefix("pid:")?
        .split(':')
        .next()?
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;
    use std::collections::HashMap;
    use tempfile::TempDir;

    const CREATE_LOGS: &str = "\
        CREATE TABLE logs (\
            id INTEGER PRIMARY KEY AUTOINCREMENT, \
            ts INTEGER NOT NULL, \
            ts_nanos INTEGER NOT NULL, \
            level TEXT NOT NULL, \
            target TEXT NOT NULL, \
            thread_id TEXT, \
            process_uuid TEXT\
        )";

    fn codex_home(dir: &TempDir) -> CodexHome {
        CodexHome::new(dir.path().to_path_buf())
    }

    fn write_log_row(home: &CodexHome, ts: i64, thread_id: &str, process_uuid: Option<&str>) {
        std::fs::create_dir_all(home.root()).unwrap();
        let conn = Connection::open(home.logs_db_path()).unwrap();
        conn.execute_batch(CREATE_LOGS).ok(); // no-op once the table exists
        conn.execute(
            "INSERT INTO logs (ts, ts_nanos, level, target, thread_id, process_uuid) \
             VALUES (?1, 0, 'INFO', 'codex_core', ?2, ?3)",
            rusqlite::params![ts, thread_id, process_uuid],
        )
        .unwrap();
    }

    /// A [`ProcessStartTime`] backed by a fixed map, for deterministic tests.
    struct MockStartTime(HashMap<u32, u64>);

    impl ProcessStartTime for MockStartTime {
        fn start_time(&self, pid: u32) -> Option<u64> {
            self.0.get(&pid).copied()
        }
    }

    #[test]
    fn a_thread_is_owned_by_the_pid_its_newest_row_names_while_that_process_lives() {
        let dir = TempDir::new().unwrap();
        let home = codex_home(&dir);
        write_log_row(&home, 1_000, "t", Some("pid:100:a"));
        // A later row from another process: the thread was last written there.
        write_log_row(&home, 1_100, "moved", Some("pid:100:a"));
        write_log_row(&home, 1_200, "moved", Some("pid:200:b"));
        let starts = MockStartTime(HashMap::from([(100, 900), (200, 900)]));

        assert!(is_thread_owned_by(&home, "t", 100, &starts));
        assert!(!is_thread_owned_by(&home, "t", 200, &starts), "another pid");
        assert!(
            !is_thread_owned_by(&home, "moved", 100, &starts),
            "newest row decides"
        );
        assert!(is_thread_owned_by(&home, "moved", 200, &starts));
        assert!(!is_thread_owned_by(&home, "unknown", 100, &starts));
        // The process is gone, or a recycled pid that started after the row.
        let gone = MockStartTime(HashMap::new());
        assert!(!is_thread_owned_by(&home, "t", 100, &gone));
        let recycled = MockStartTime(HashMap::from([(100, 1_001)]));
        assert!(!is_thread_owned_by(&home, "t", 100, &recycled));
    }

    #[test]
    fn the_owner_start_is_the_newest_rows_live_process_start_and_only_then() {
        let dir = TempDir::new().unwrap();
        let home = codex_home(&dir);
        write_log_row(&home, 1_000, "t", Some("pid:100:a"));
        write_log_row(&home, 1_100, "moved", Some("pid:100:a"));
        write_log_row(&home, 1_200, "moved", Some("pid:200:b"));
        let starts = MockStartTime(HashMap::from([(100, 900), (200, 950)]));

        assert_eq!(thread_owner_started_at(&home, "t", &starts), Some(900));
        assert_eq!(thread_owner_started_at(&home, "moved", &starts), Some(950));
        assert_eq!(thread_owner_started_at(&home, "unknown", &starts), None);
        // It agrees with `is_thread_alive`: gone, or recycled after the row, is no owner.
        let gone = MockStartTime(HashMap::new());
        assert_eq!(thread_owner_started_at(&home, "t", &gone), None);
        let recycled = MockStartTime(HashMap::from([(100, 1_001)]));
        assert_eq!(thread_owner_started_at(&home, "t", &recycled), None);
        assert!(!is_thread_alive(&home, "t", &recycled));
        // No logs database at all.
        let empty = TempDir::new().unwrap();
        assert_eq!(
            thread_owner_started_at(&codex_home(&empty), "t", &starts),
            None
        );
    }

    #[test]
    fn two_candidates_of_one_live_process_are_both_alive() {
        let dir = TempDir::new().unwrap();
        let home = codex_home(&dir);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        let process_uuid = format!("pid:{}:a", std::process::id());
        write_log_row(&home, now, "first", Some(&process_uuid));
        write_log_row(&home, now, "second", Some(&process_uuid));

        assert_eq!(
            live_candidate_thread_ids(&home, ["first".into(), "second".into()]),
            BTreeSet::from(["first".into(), "second".into()])
        );
    }

    #[test]
    fn candidate_identity_requires_one_fresh_matching_live_pid() {
        let dir = TempDir::new().unwrap();
        let home = codex_home(&dir);
        write_log_row(&home, 500, "old", Some("pid:100:old"));
        let mut scan = CodexLogScan::open(&home).unwrap();
        write_log_row(&home, 1_000, "own", Some("pid:100:abc"));
        write_log_row(&home, 1_000, "other", Some("pid:101:abc"));
        let ids = vec!["own".into(), "other".into()];
        let starts = MockStartTime(HashMap::from([(100, 900)]));
        assert!(scan.bind_pid(100, &starts));
        assert_eq!(
            scan.poll(&home, &ids, 100, 950, &starts),
            Some("own".into())
        );
        assert_eq!(
            scan.poll(
                &home,
                &ids,
                100,
                950,
                &MockStartTime(HashMap::from([(100, 1001)]))
            ),
            None
        );
        write_log_row(&home, 1_001, "other", Some("pid:100:def"));
        assert_eq!(scan.poll(&home, &ids, 100, 950, &starts), None);
    }

    #[test]
    fn identity_ignores_a_logged_thread_that_is_not_a_candidate() {
        let dir = TempDir::new().unwrap();
        let home = codex_home(&dir);
        write_log_row(&home, 500, "old", Some("pid:100:old"));
        let mut scan = CodexLogScan::open(&home).unwrap();
        write_log_row(&home, 1_000, "own", Some("pid:100:abc"));
        write_log_row(&home, 1_000, "unindexed", Some("pid:100:abc"));
        let starts = MockStartTime(HashMap::from([(100, 900)]));
        assert!(scan.bind_pid(100, &starts));
        assert_eq!(
            scan.poll(&home, &["own".into()], 100, 950, &starts),
            Some("own".into())
        );
    }

    #[test]
    fn two_candidate_threads_from_one_pid_stay_unresolved() {
        let dir = TempDir::new().unwrap();
        let home = codex_home(&dir);
        let db = Connection::open(home.threads_db_path()).unwrap();
        db.execute_batch(
            "CREATE TABLE threads (id TEXT, source TEXT, cwd TEXT);              INSERT INTO threads VALUES ('first', 'cli', '/work/project'),              ('second', 'cli', '/work/project');",
        )
        .unwrap();
        write_log_row(&home, 500, "old", Some("pid:100:old"));
        let mut scan = CodexLogScan::open(&home).unwrap();
        // A `/new` inside the pane: the pid has written two real threads.
        write_log_row(&home, 1_000, "first", Some("pid:100:abc"));
        write_log_row(&home, 1_100, "second", Some("pid:100:abc"));
        let starts = MockStartTime(HashMap::from([(100, 900)]));
        assert!(scan.bind_pid(100, &starts));
        let ids = vec!["first".into(), "second".into()];
        assert_eq!(scan.poll(&home, &ids, 100, 950, &starts), None);
    }

    #[test]
    fn the_real_thread_resolves_once_its_row_exists_whatever_logs_beside_it() {
        let dir = TempDir::new().unwrap();
        let home = codex_home(&dir);
        let db = Connection::open(home.threads_db_path()).unwrap();
        db.execute_batch("CREATE TABLE threads (id TEXT, source TEXT, cwd TEXT);")
            .unwrap();
        write_log_row(&home, 500, "old", Some("pid:100:old"));
        let mut scan = CodexLogScan::open(&home).unwrap();
        let starts = MockStartTime(HashMap::from([(100, 900)]));
        assert!(scan.bind_pid(100, &starts));
        // The real thread logs from TUI start, before it has a row: nothing to
        // resolve yet.
        write_log_row(&home, 1_000, "real", Some("pid:100:abc"));
        assert_eq!(scan.poll(&home, &[], 100, 950, &starts), None);
        // The first message persists the row, then the title thread logs.
        db.execute(
            "INSERT INTO threads VALUES ('real', 'cli', '/work/project')",
            [],
        )
        .unwrap();
        write_log_row(&home, 1_001, "title", Some("pid:100:abc"));
        assert_eq!(
            scan.poll(&home, &["real".into()], 100, 950, &starts),
            Some("real".into())
        );
    }

    /// The sub-agent thread Codex starts beside a launch is kept out by the
    /// candidates, which `poll` takes as given: built here the way the shell
    /// builds them, from the provider.
    #[test]
    fn recognized_subagent_does_not_make_the_root_ambiguous() {
        use crate::provider::SessionProvider;
        let dir = TempDir::new().unwrap();
        let home = codex_home(&dir);
        let cwd = dir.path().join("project");
        std::fs::create_dir_all(&cwd).unwrap();
        let db = Connection::open(home.threads_db_path()).unwrap();
        db.execute_batch(
            "CREATE TABLE threads (id TEXT, source TEXT, cwd TEXT, updated_at_ms INTEGER);",
        )
        .unwrap();
        for (id, source) in [("own", "cli"), ("guardian", "{\"subagent\":{}}")] {
            db.execute(
                "INSERT INTO threads VALUES (?1, ?2, ?3, 2000000)",
                rusqlite::params![id, source, cwd.to_str().unwrap()],
            )
            .unwrap();
        }
        let candidates: Vec<String> = crate::provider::codex::CodexProvider::new(home.clone())
            .find_new_sessions_in(
                &crate::file_identity::DirectorySpellings::of(&cwd),
                std::time::UNIX_EPOCH,
            )
            .into_iter()
            .map(|id| id.0)
            .collect();
        assert_eq!(candidates, ["own"]);
        write_log_row(&home, 500, "old", Some("pid:100:old"));
        let mut scan = CodexLogScan::open(&home).unwrap();
        write_log_row(&home, 1_000, "own", Some("pid:100:abc"));
        write_log_row(&home, 1_000, "guardian", Some("pid:100:abc"));
        let starts = MockStartTime(HashMap::from([(100, 900)]));
        assert!(scan.bind_pid(100, &starts));
        assert_eq!(
            scan.poll(&home, &candidates, 100, 950, &starts),
            Some("own".into())
        );
    }

    /// Codex logs a second thread id from the same pid around the first user
    /// message (the TUI's title thread, seen live on codex-cli 0.171.0) and
    /// never gives it a `threads` row. The pane's own thread has one: this is
    /// the shape that left an operator-started pane unidentified for good.
    #[test]
    fn identity_resolves_the_thread_with_a_row_beside_an_auxiliary_one_without() {
        let dir = TempDir::new().unwrap();
        let home = codex_home(&dir);
        let db = Connection::open(home.threads_db_path()).unwrap();
        db.execute_batch(
            "CREATE TABLE threads (id TEXT, source TEXT, cwd TEXT);              INSERT INTO threads VALUES ('real', 'cli', '/work/project');",
        )
        .unwrap();
        write_log_row(&home, 500, "old", Some("pid:100:old"));
        let mut scan = CodexLogScan::open(&home).unwrap();
        write_log_row(&home, 1_000, "real", Some("pid:100:abc"));
        write_log_row(&home, 1_000, "auxiliary", Some("pid:100:abc"));
        let starts = MockStartTime(HashMap::from([(100, 900)]));
        assert!(scan.bind_pid(100, &starts));
        assert_eq!(
            scan.poll(&home, &["real".into()], 100, 950, &starts),
            Some("real".into())
        );
    }

    #[test]
    fn attribution_refuses_wal_without_shm() {
        let dir = TempDir::new().unwrap();
        let home = codex_home(&dir);
        write_log_row(&home, 500, "old", Some("pid:100:old"));
        let wal = crate::sqlite_ro::wal_sidecar_path(&home.logs_db_path());
        std::fs::write(&wal, []).unwrap();
        assert!(CodexLogScan::open(&home).is_none());
        let mut shm = home.logs_db_path().into_os_string();
        shm.push("-shm");
        assert!(!std::path::Path::new(&shm).exists());
    }

    #[test]
    fn identity_waits_for_all_bounded_batches_before_deciding() {
        let dir = TempDir::new().unwrap();
        let home = codex_home(&dir);
        write_log_row(&home, 500, "old", Some("pid:100:old"));
        let mut scan = CodexLogScan::open(&home).unwrap();
        let conn = Connection::open(home.logs_db_path()).unwrap();
        conn.execute_batch("BEGIN; INSERT INTO logs (ts, ts_nanos, level, target, thread_id, process_uuid) VALUES (1000, 0, 'INFO', 'test', 'own', 'pid:100:x'); WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x < 2048) INSERT INTO logs (ts, ts_nanos, level, target, thread_id, process_uuid) SELECT 1000, 0, 'INFO', 'test', 'other', 'pid:101:x' FROM n; INSERT INTO logs (ts, ts_nanos, level, target, thread_id, process_uuid) VALUES (1000, 0, 'INFO', 'test', 'hidden', 'pid:100:x'); COMMIT;").unwrap();
        let starts = MockStartTime(HashMap::from([(100, 900)]));
        assert!(scan.bind_pid(100, &starts));
        // `hidden` is a candidate that only the last batch reaches: deciding on
        // `own` before it is read would resolve a pane that is ambiguous.
        let ids = vec!["own".into(), "hidden".into()];
        assert_eq!(scan.poll(&home, &ids, 100, 950, &starts), None);
        assert_eq!(scan.poll(&home, &ids, 100, 950, &starts), None);
    }

    #[test]
    fn attribution_observes_a_writer_entering_wal_after_the_snapshot() {
        let dir = TempDir::new().unwrap();
        let home = codex_home(&dir);
        write_log_row(&home, 500, "old", Some("pid:100:old"));
        let mut scan = CodexLogScan::open(&home).unwrap();
        let starts = MockStartTime(HashMap::from([(100, 900)]));
        assert!(scan.bind_pid(100, &starts));
        let writer = Connection::open(home.logs_db_path()).unwrap();
        writer.pragma_update(None, "journal_mode", "WAL").unwrap();
        writer.execute("INSERT INTO logs (ts, ts_nanos, level, target, thread_id, process_uuid) VALUES (1000, 0, 'INFO', 'test', 'own', 'pid:100:x')", []).unwrap();
        assert_eq!(
            scan.poll(&home, &["own".into()], 100, 950, &starts),
            Some("own".into())
        );
    }
    #[test]
    fn parse_pid_extracts_the_middle_field() {
        assert_eq!(parse_pid("pid:44220:6596caaf-a68f"), Some(44220));
    }
    #[test]
    fn parse_pid_rejects_a_non_numeric_or_malformed_value() {
        assert_eq!(parse_pid("pid:not-a-number:x"), None);
        assert_eq!(parse_pid("not-even-close"), None);
        assert_eq!(parse_pid(""), None);
    }

    #[test]
    fn missing_logs_db_is_not_alive() {
        let dir = TempDir::new().unwrap();
        let home = codex_home(&dir);
        let start_time = MockStartTime(HashMap::new());
        assert!(!is_thread_alive(&home, "thread-1", &start_time));
    }

    #[test]
    fn a_thread_with_no_rows_yet_is_not_alive() {
        let dir = TempDir::new().unwrap();
        let home = codex_home(&dir);
        write_log_row(&home, 1_000, "other-thread", Some("pid:100:x"));
        let start_time = MockStartTime(HashMap::from([(100, 500)]));
        assert!(!is_thread_alive(&home, "thread-1", &start_time));
    }

    #[test]
    fn a_dead_pid_is_not_alive() {
        let dir = TempDir::new().unwrap();
        let home = codex_home(&dir);
        write_log_row(&home, 1_000, "thread-1", Some("pid:100:x"));
        // No entry for pid 100: MockStartTime reports it as not running.
        let start_time = MockStartTime(HashMap::new());
        assert!(!is_thread_alive(&home, "thread-1", &start_time));
    }

    #[test]
    fn a_start_time_of_zero_is_unreadable_and_any_other_is_kept() {
        assert_eq!(readable_start_time(0), None);
        assert_eq!(readable_start_time(1), Some(1));
        assert_eq!(readable_start_time(1_764_000_000), Some(1_764_000_000));
    }

    /// What `SysinfoStartTime` does with sysinfo's answer, without sysinfo: the
    /// raw seconds go through [`readable_start_time`] before the guard sees them.
    struct RawSeconds(HashMap<u32, u64>);

    impl ProcessStartTime for RawSeconds {
        fn start_time(&self, pid: u32) -> Option<u64> {
            self.0.get(&pid).and_then(|s| readable_start_time(*s))
        }
    }

    /// A process of another account is listed by sysinfo with a start time of 0.
    /// The guard's `0 <= log_ts` passed for it, so a dead thread whose pid had
    /// been taken by such a process read as alive on every path that asks.
    #[test]
    fn a_pid_whose_start_time_cannot_be_read_is_not_the_threads_process() {
        let dir = TempDir::new().unwrap();
        let home = codex_home(&dir);
        write_log_row(&home, 1_000, "thread-1", Some("pid:100:x"));

        let unreadable = RawSeconds(HashMap::from([(100, 0)]));
        assert!(!is_thread_alive(&home, "thread-1", &unreadable));
        assert!(!is_thread_owned_by(&home, "thread-1", 100, &unreadable));
        assert_eq!(
            thread_owner_started_at(&home, "thread-1", &unreadable),
            None
        );
        assert!(live_thread_ids(&home, &unreadable).is_empty());

        // Same row, same pid, a start time that was read: the zero was the
        // only difference.
        let readable = RawSeconds(HashMap::from([(100, 900)]));
        assert!(is_thread_alive(&home, "thread-1", &readable));
        assert!(is_thread_owned_by(&home, "thread-1", 100, &readable));
        assert_eq!(
            thread_owner_started_at(&home, "thread-1", &readable),
            Some(900)
        );
    }

    #[test]
    fn a_live_pid_that_started_before_the_log_row_is_alive() {
        let dir = TempDir::new().unwrap();
        let home = codex_home(&dir);
        write_log_row(&home, 1_000, "thread-1", Some("pid:100:x"));
        let start_time = MockStartTime(HashMap::from([(100, 900)]));
        assert!(is_thread_alive(&home, "thread-1", &start_time));
    }

    #[test]
    fn a_recycled_pid_that_started_after_the_log_row_is_not_alive() {
        let dir = TempDir::new().unwrap();
        let home = codex_home(&dir);
        write_log_row(&home, 1_000, "thread-1", Some("pid:100:x"));
        // A different, unrelated process now holds pid 100, started well
        // after this log row was written — not the process that wrote it.
        let start_time = MockStartTime(HashMap::from([(100, 5_000)]));
        assert!(!is_thread_alive(&home, "thread-1", &start_time));
    }

    #[test]
    fn the_newest_row_for_a_thread_wins_over_an_older_dead_one() {
        let dir = TempDir::new().unwrap();
        let home = codex_home(&dir);
        write_log_row(&home, 1_000, "thread-1", Some("pid:100:x")); // older, dead
        write_log_row(&home, 2_000, "thread-1", Some("pid:200:x")); // newer, alive
        let start_time = MockStartTime(HashMap::from([(200, 1_500)]));
        assert!(is_thread_alive(&home, "thread-1", &start_time));
    }

    #[test]
    fn a_row_with_no_process_uuid_is_skipped_in_favor_of_an_older_one_that_has_one() {
        let dir = TempDir::new().unwrap();
        let home = codex_home(&dir);
        write_log_row(&home, 1_000, "thread-1", Some("pid:100:x"));
        write_log_row(&home, 2_000, "thread-1", None); // newest, but no pid info
        let start_time = MockStartTime(HashMap::from([(100, 500)]));
        assert!(is_thread_alive(&home, "thread-1", &start_time));
    }

    #[test]
    fn live_thread_ids_collects_only_threads_with_a_live_current_process() {
        let dir = TempDir::new().unwrap();
        let home = codex_home(&dir);
        write_log_row(&home, 1_000, "live", Some("pid:100:x"));
        write_log_row(&home, 1_000, "dead", Some("pid:200:x"));
        let start_time = MockStartTime(HashMap::from([(100, 900)]));
        assert_eq!(
            live_thread_ids(&home, &start_time),
            std::collections::BTreeSet::from(["live".to_string()])
        );
    }

    #[test]
    fn candidate_processes_reads_only_requested_newest_rows() {
        let dir = TempDir::new().unwrap();
        let home = codex_home(&dir);
        write_log_row(&home, 1_000, "wanted", Some("pid:100:old"));
        write_log_row(&home, 2_000, "wanted", Some("pid:200:new"));
        write_log_row(&home, 3_000, "unwanted", Some("pid:300:x"));
        let conn = open_read_only(&home.logs_db_path()).unwrap();
        assert_eq!(
            newest_candidate_processes(&conn, &["wanted".to_string(), "missing".to_string()]),
            vec![CandidateProcess {
                thread_id: "wanted".to_string(),
                log_ts: 2_000,
                pid: 200,
            }]
        );
    }

    #[test]
    fn a_malformed_process_uuid_is_not_alive() {
        let dir = TempDir::new().unwrap();
        let home = codex_home(&dir);
        write_log_row(&home, 1_000, "thread-1", Some("garbage"));
        let start_time = MockStartTime(HashMap::from([(100, 500)]));
        assert!(!is_thread_alive(&home, "thread-1", &start_time));
    }

    #[test]
    fn discover_reads_a_warm_database_with_an_active_writer() {
        // The connection is deliberately kept open (not dropped): -wal and
        // -shm stay present, so this exercises the mode=ro open path
        // against a database an active writer still holds — the same
        // independent re-check P2a ran against state_5.sqlite, this time
        // against logs_2.sqlite's own schema.
        let dir = TempDir::new().unwrap();
        let home = codex_home(&dir);
        std::fs::create_dir_all(home.root()).unwrap();
        let conn = Connection::open(home.logs_db_path()).unwrap();
        conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        conn.execute_batch(CREATE_LOGS).unwrap();
        conn.execute(
            "INSERT INTO logs (ts, ts_nanos, level, target, thread_id, process_uuid) \
             VALUES (1000, 0, 'INFO', 'codex_core', 'thread-1', 'pid:100:x')",
            [],
        )
        .unwrap();
        std::mem::forget(conn); // leave -wal/-shm behind for this process's lifetime

        let start_time = MockStartTime(HashMap::from([(100, 500)]));
        assert!(is_thread_alive(&home, "thread-1", &start_time));
    }
}
