//! Read-only access to a sqlite database its agent may be actively writing —
//! shared by [`crate::provider::codex`] (Codex's `state_5.sqlite`),
//! [`crate::codex_liveness`] (`logs_2.sqlite`), which independently
//! measured the same answer for their own database before sharing this
//! implementation (P2c re-ran every one of P2a's checks against
//! `logs_2.sqlite` specifically — this session's own scratchpad, plus a
//! read against a real, live `~/.codex/logs_2.sqlite` — rather than assume
//! `state_5.sqlite`'s answer transferred), and [`crate::agy_index`] (agy's
//! `conversation_summaries.db`). The two Codex readers take
//! [`open_read_only`]; agy's takes [`open_read_only_never_creating_shm`], which
//! declines the crash-residue state described below instead of accepting the
//! write, because nothing under `~/.gemini` has a named exception
//! (`docs/DISCIPLINE.md`, Appendix A).
//!
//! Correct in every case, and zero-write in every case but one. Stat for
//! the `-wal` sidecar first, then choose: present -> open `mode=ro`;
//! absent -> open `file:...?immutable=1`. Both forms were measured directly
//! (rusqlite 0.40.1 bundled; the crate has since moved to 0.43.0 and these
//! were not measured again): `immutable=1`
//! against a cleanly-checkpointed cold database reads every row with zero
//! filesystem writes; `mode=ro` against a warm database with an active
//! writer sees every commit and, on its own, writes nothing either (the
//! writer's own WAL growth is a separate, expected effect, not this
//! connection's). `immutable=1` alone is not always safe: against an
//! actively-written database it can silently return a stale or incomplete
//! snapshot — exactly the case `-wal`'s presence rules out, which is why
//! the stat comes first.
//!
//! One exception for Codex, named rather than reasoned away: opening `mode=ro`
//! against crash residue (`-wal` present, its `-shm` sidecar absent —
//! e.g. Codex was killed mid-write) recreates a fresh `-shm` on that first
//! read, a single ~32KB write into a directory banto otherwise never writes
//! to. It is SQLite's own coordination index, not banto's data, and Codex's
//! own next run would create it regardless — but it is a write, so it is
//! named here and in the README's read-only section rather than smoothed
//! over.
//!
//! This also means one poll's worth of staleness on the TOCTOU path: if a
//! writer starts and commits in the gap between this stat and this open, a
//! database that was cold a moment ago opens `immutable=1` and returns the
//! pre-write snapshot, not an error — benign, and self-correcting on the
//! next poll once `-wal` is seen to exist.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

/// Open `db_path` read-only — see the module doc for the stat-then-choose
/// strategy and what it costs.
pub(crate) fn open_read_only(db_path: &Path) -> rusqlite::Result<Connection> {
    if wal_sidecar_path(db_path).exists() {
        open_mode_ro(db_path)
    } else {
        open_immutable(db_path)
    }
}

/// What [`open_read_only_never_creating_shm`] did.
pub(crate) enum ReadOnlyOpen {
    Opened(Connection),
    /// `-wal` is present and `-shm` is not, so a `mode=ro` open would have
    /// created the `-shm`. Nothing was opened.
    WalWithoutShm,
}

/// [`open_read_only`] for a database in a directory banto must not write to
/// at all (agy's, where Codex's named `-shm` exception is not available). The
/// `-wal` and `-shm` stats and the open they choose live here together, so the
/// only gap is the one between the stats and the open. It is not closed: if
/// agy exits between them, a `mode=ro` open can still create the `-shm`. What
/// was measured: a reader that decided on `-wal` alone, polling every 200 ms,
/// created `-shm` and `-wal` at an agy exit once, and agy's exit deletes `-shm`
/// 3 to 121 ms before `-wal` (two exits). Deciding on `-shm` is the answer to
/// that; the instant between the decision and the open is what is left, and it
/// has not been seen to happen. Only `immutable=1` would close it, and that
/// reads stale data while agy runs.
pub(crate) fn open_read_only_never_creating_shm(db_path: &Path) -> rusqlite::Result<ReadOnlyOpen> {
    if wal_sidecar_path(db_path).exists() {
        if !shm_sidecar_path(db_path).exists() {
            return Ok(ReadOnlyOpen::WalWithoutShm);
        }
        open_mode_ro(db_path).map(ReadOnlyOpen::Opened)
    } else {
        open_immutable(db_path).map(ReadOnlyOpen::Opened)
    }
}

fn open_mode_ro(db_path: &Path) -> rusqlite::Result<Connection> {
    Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
}

fn open_immutable(db_path: &Path) -> rusqlite::Result<Connection> {
    let uri = format!(
        "file:{}?immutable=1",
        db_path.to_string_lossy().replace('\\', "/")
    );
    Connection::open_with_flags(
        &uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )
}

/// `<db_path>-wal`, the sidecar whose presence decides how [`open_read_only`]
/// opens the database. `pub(crate)`: also used directly by tests
/// constructing a specific sidecar-presence scenario.
pub(crate) fn wal_sidecar_path(db_path: &Path) -> PathBuf {
    let mut wal = db_path.to_path_buf();
    let name = wal
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    wal.set_file_name(format!("{name}-wal"));
    wal
}

/// `<db_path>-shm`, the shared-memory index a `mode=ro` open creates when it
/// is missing.
pub(crate) fn shm_sidecar_path(db_path: &Path) -> PathBuf {
    let mut shm = db_path.as_os_str().to_owned();
    shm.push("-shm");
    PathBuf::from(shm)
}
