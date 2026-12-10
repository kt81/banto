//! Read-only access to a sqlite database its agent may be actively writing —
//! shared by [`crate::provider::codex`] (Codex's `state_5.sqlite`),
//! [`crate::codex_liveness`] (`logs_2.sqlite`), which independently
//! measured the same answer for their own database before sharing this
//! implementation (P2c re-ran every one of P2a's checks against
//! `logs_2.sqlite` specifically — this session's own scratchpad, plus a
//! read against a real, live `~/.codex/logs_2.sqlite` — rather than assume
//! `state_5.sqlite`'s answer transferred), and [`crate::agy_index`] (agy's
//! `conversation_summaries.db`). All three take [`open_read_only`]; the one
//! write it can cause is named below, in the README's read-only section and in
//! `docs/DISCIPLINE.md`, Appendix A.
//!
//! Stat for the `-wal` sidecar first, then choose: present -> open `mode=ro`;
//! absent -> open `file:...?immutable=1`. Both forms were measured directly
//! (rusqlite 0.40.1 bundled; the crate has since moved to 0.43.0): `immutable=1`
//! against a cleanly-checkpointed cold database reads every row with zero
//! filesystem writes, and `mode=ro` against a warm database with an active
//! writer sees every commit. `immutable=1` alone is not always safe: against an
//! actively-written database it can silently return a stale or incomplete
//! snapshot — exactly the case `-wal`'s presence rules out, which is why the
//! stat comes first. A row that only the `-wal` holds is invisible to it
//! (`a_row_only_the_wal_holds_is_seen_through_mode_ro` shows both reads).
//!
//! **`mode=ro` is not write-free, and was once believed to be.** The first
//! version of this note said it "on its own, writes nothing"; that came from
//! comparing a directory's names, sizes and modification times before and
//! after, which cannot see a change to the *contents* of the `-shm`. SQLite's
//! `-shm` is the WAL's shared index: the first connection rebuilds it and every
//! reader records its read position in it, so a `mode=ro` open with a `-wal`
//! beside it writes there whether or not a writer is alive. Measured on macOS on
//! 2026-12-10, with the bundled SQLite 3.54.1 (rusqlite 0.43.0):
//!
//! - on the residue agy left (both sidecars, no agy running: after `kill -9` three
//!   times, after a long idle exit once), the first read changed the `-shm`'s
//!   modification time and sha256, 4 of 4, and changed neither the `-wal` nor the
//!   main file (`docs/requirements/agy-data-sources-observed-macos-2026-12-10.md`);
//! - on a scratch database whose writer was alive (system SQLite 3.54.0 as well as
//!   the bundled one), the first read changed the `-shm`'s bytes and not its
//!   modification time, which a comparison by mtime would have missed.
//!
//! Neither was compared by hash on Windows, so whether the same holds there is
//! not measured; the mechanism says it does. `immutable=1` on the same residue
//! changed nothing at all (the whole directory, `-shm` included).
//!
//! The write is SQLite's own coordination index, not banto's data, and the
//! agent's next run rewrites it regardless. It is a write, so it is named
//! rather than smoothed over, for Codex's two databases and for agy's index
//! alike. Banto stays out of the one place it does not have to be: with no
//! `-wal` the open is `immutable=1`, so a database nobody has open is read
//! without a write.
//!
//! One case adds a *file*, not just bytes: opening `mode=ro` against crash
//! residue (`-wal` present, its `-shm` sidecar absent — e.g. the agent was
//! killed mid-write) creates a fresh `-shm` on that first read, about 32KB.
//! agy's reader once declined that state and reported the index unreadable; it
//! no longer does, because the common residue (both sidecars left) writes into
//! the `-shm` anyway, so declining the rarer state bought no read-only promise.
//!
//! This also means one poll's worth of staleness on the TOCTOU path: if a
//! writer starts and commits in the gap between this stat and this open, a
//! database that was cold a moment ago opens `immutable=1` and returns the
//! pre-write snapshot, not an error — benign, and self-correcting on the next
//! poll once `-wal` is seen to exist.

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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// Every file of `dir` by name, with its bytes: a comparison that sees a
    /// change to the `-shm`'s contents, which names, sizes and mtimes do not.
    fn contents(dir: &Path) -> BTreeMap<String, Vec<u8>> {
        std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                (
                    entry.file_name().to_string_lossy().into_owned(),
                    std::fs::read(entry.path()).unwrap(),
                )
            })
            .collect()
    }

    fn count(conn: &Connection) -> i64 {
        conn.query_row("SELECT count(*) FROM t", [], |row| row.get(0))
            .unwrap()
    }

    #[test]
    fn a_row_only_the_wal_holds_is_seen_through_mode_ro() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("synthetic.db");
        let writer = Connection::open(&db).unwrap();
        writer.pragma_update(None, "journal_mode", "WAL").unwrap();
        writer
            .execute_batch("CREATE TABLE t (n INTEGER); INSERT INTO t VALUES (1);")
            .unwrap();
        // The first row goes to the main file; the second stays in the `-wal`
        // because the writer is still open and no checkpoint runs after it.
        writer
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE); INSERT INTO t VALUES (2);")
            .unwrap();
        assert!(wal_sidecar_path(&db).exists());

        let through_the_rule = open_read_only(&db).unwrap();
        assert_eq!(count(&through_the_rule), 2);
        // The other form is what the rule exists to avoid here.
        assert_eq!(count(&open_immutable(&db).unwrap()), 1);
    }

    #[test]
    fn a_database_with_no_wal_is_read_and_the_directory_is_left_byte_for_byte() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("synthetic.db");
        let writer = Connection::open(&db).unwrap();
        writer.pragma_update(None, "journal_mode", "WAL").unwrap();
        writer
            .execute_batch("CREATE TABLE t (n INTEGER); INSERT INTO t VALUES (1);")
            .unwrap();
        drop(writer);
        assert!(
            !wal_sidecar_path(&db).exists(),
            "a clean close leaves no -wal"
        );
        let before = contents(dir.path());

        let conn = open_read_only(&db).unwrap();
        assert_eq!(count(&conn), 1);
        drop(conn);

        assert_eq!(
            contents(dir.path()),
            before,
            "no sidecar, and no byte moved"
        );
    }

    /// [`contents`] without the `-shm`, which is not read at all: a writer that is
    /// alive has it mapped, and what the named exception changes is in it.
    fn contents_except_shm(dir: &Path) -> BTreeMap<String, Vec<u8>> {
        std::fs::read_dir(dir)
            .unwrap()
            .filter_map(|entry| {
                let entry = entry.unwrap();
                let name = entry.file_name().to_string_lossy().into_owned();
                (!name.ends_with("-shm")).then(|| (name, std::fs::read(entry.path()).unwrap()))
            })
            .collect()
    }

    /// A database in WAL mode with `rows` in it, the last of them only in the `-wal`,
    /// and the writer still open so that the sidecars are there.
    fn live_database(dir: &Path) -> (PathBuf, Connection) {
        let db = dir.join("synthetic.db");
        let writer = Connection::open(&db).unwrap();
        writer.pragma_update(None, "journal_mode", "WAL").unwrap();
        writer
            .execute_batch("CREATE TABLE t (n INTEGER); INSERT INTO t VALUES (1);")
            .unwrap();
        writer
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE); INSERT INTO t VALUES (2);")
            .unwrap();
        (db, writer)
    }

    #[test]
    fn a_mode_ro_read_leaves_everything_but_the_shm_identical_by_content() {
        // By content and not by name, size and mtime: what `mode=ro` writes into the
        // `-shm` is invisible to those, and the module doc is about not trusting
        // them. The main file and the `-wal` are the agent's data; they must not move.
        let dir = tempfile::tempdir().unwrap();
        let (db, _writer) = live_database(dir.path());
        assert!(wal_sidecar_path(&db).exists());
        let before = contents_except_shm(dir.path());
        assert!(before.keys().any(|name| name.ends_with("-wal")));

        for _ in 0..2 {
            let conn = open_read_only(&db).unwrap();
            assert_eq!(count(&conn), 2);
            drop(conn);
            assert_eq!(contents_except_shm(dir.path()), before);
        }
    }

    #[test]
    fn a_wal_with_no_shm_is_read_and_only_the_shm_is_made() {
        // What a killed agent leaves: the main file and the `-wal`, the row in the
        // `-wal` alone. Reading it is not refused (a refusal bought no read-only
        // promise: the common residue has an `-shm` and a read writes into that), and
        // what it adds is the `-shm`, the one named exception.
        let live = tempfile::tempdir().unwrap();
        let (db, writer) = live_database(live.path());
        let residue = tempfile::tempdir().unwrap();
        let copy = residue.path().join("synthetic.db");
        std::fs::copy(&db, &copy).unwrap();
        std::fs::copy(wal_sidecar_path(&db), wal_sidecar_path(&copy)).unwrap();
        drop(writer);
        assert!(!residue.path().join("synthetic.db-shm").exists());
        let before = contents(residue.path());

        let conn = open_read_only(&copy).unwrap();
        assert_eq!(count(&conn), 2, "the row only the -wal holds");
        drop(conn);

        let after = contents(residue.path());
        assert!(after.contains_key("synthetic.db-shm"));
        let without_shm = |map: &BTreeMap<String, Vec<u8>>| {
            map.iter()
                .filter(|(name, _)| !name.ends_with("-shm"))
                .map(|(name, bytes)| (name.clone(), bytes.clone()))
                .collect::<BTreeMap<_, _>>()
        };
        assert_eq!(without_shm(&after), without_shm(&before));
    }
}
