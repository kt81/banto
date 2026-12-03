//! Archived sessions.
//!
//! Archiving hides a session from the default list without deleting
//! anything or touching pins/groups; `unarchive_session` reverses it.
//! Mirrors the `pins` table/API shape: a loose reference (no foreign key),
//! so an archived id survives a source that is temporarily unavailable.

use std::time::SystemTime;

use rusqlite::params;

use banto_core::model::SessionId;

use super::{Store, StoreError, system_time_to_unix_ms};

/// The one statement that archives a session, on whatever connection or open
/// transaction the caller holds: a brigade write that archives a session in the
/// same transaction as the rows it deletes ([`Store::dismiss_worker`]) must not
/// carry its own copy of this SQL, whose `ON CONFLICT` is what keeps the first
/// archive time. `true` when the session was not archived before.
pub(super) fn archive_on(
    conn: &rusqlite::Connection,
    session_id: &SessionId,
) -> Result<bool, StoreError> {
    let inserted = conn.execute(
        "INSERT INTO archived (session_id, archived_at_ms) VALUES (?1, ?2)
         ON CONFLICT(session_id) DO NOTHING",
        params![session_id.0, system_time_to_unix_ms(SystemTime::now())],
    )?;
    Ok(inserted > 0)
}

/// The statement that undoes [`archive_on`], on whatever connection or open
/// transaction the caller holds. `true` when the session was archived.
pub(super) fn unarchive_on(
    conn: &rusqlite::Connection,
    session_id: &SessionId,
) -> Result<bool, StoreError> {
    let deleted = conn.execute(
        "DELETE FROM archived WHERE session_id = ?1",
        [&session_id.0],
    )?;
    Ok(deleted > 0)
}

impl Store {
    /// Archives a session. Idempotent: archiving an already-archived session
    /// keeps the original archive time.
    pub fn archive_session(&self, session_id: &SessionId) -> Result<(), StoreError> {
        archive_on(&self.conn, session_id)?;
        Ok(())
    }

    /// Unarchives a session. Unarchiving a session that isn't archived is a
    /// no-op.
    pub fn unarchive_session(&self, session_id: &SessionId) -> Result<(), StoreError> {
        unarchive_on(&self.conn, session_id)?;
        Ok(())
    }

    /// Archives every id in `ids` in one transaction and says, for each in the
    /// order given, whether this call archived it (`true`) or it already was
    /// (`false`, its first archive time kept). A failure rolls all of it back. An
    /// id given twice is archived by its first mention and reads `false` at its
    /// second. The ids are written as they are: whether each names a session the
    /// list shows is for the caller to settle first.
    ///
    /// `BEGIN IMMEDIATE`, so a writer in another process makes this wait out
    /// `busy_timeout` once, before anything is written. A deferred transaction
    /// that read before it wrote would fail at once with "database is locked"
    /// instead; this one starts with a write, but the guarantee should not hang on
    /// that staying true.
    pub fn archive_sessions(&mut self, ids: &[SessionId]) -> Result<Vec<bool>, StoreError> {
        self.in_immediate_transaction(ids, archive_on)
    }

    /// The reverse of [`Self::archive_sessions`]: `true` for each id this call
    /// took out of the archive, `false` for one that was not in it.
    pub fn unarchive_sessions(&mut self, ids: &[SessionId]) -> Result<Vec<bool>, StoreError> {
        self.in_immediate_transaction(ids, unarchive_on)
    }

    fn in_immediate_transaction(
        &mut self,
        ids: &[SessionId],
        write: fn(&rusqlite::Connection, &SessionId) -> Result<bool, StoreError>,
    ) -> Result<Vec<bool>, StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let changed = ids
            .iter()
            .map(|id| write(&tx, id))
            .collect::<Result<Vec<_>, _>>()?;
        tx.commit()?;
        Ok(changed)
    }

    /// Returns archived session ids, oldest archive first (id as
    /// tie-breaker).
    pub fn archived_ids(&self) -> Result<Vec<SessionId>, StoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT session_id FROM archived ORDER BY archived_at_ms, session_id")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0).map(SessionId))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::run_against_a_held_write_lock;

    fn sid(s: &str) -> SessionId {
        SessionId(s.to_string())
    }

    #[test]
    fn archive_unarchive_roundtrip() {
        let store = Store::open_in_memory().unwrap();
        assert!(store.archived_ids().unwrap().is_empty());

        store.archive_session(&sid("a")).unwrap();
        store.archive_session(&sid("b")).unwrap();
        assert_eq!(store.archived_ids().unwrap(), [sid("a"), sid("b")]);

        store.unarchive_session(&sid("a")).unwrap();
        assert_eq!(store.archived_ids().unwrap(), [sid("b")]);

        // Unarchiving something not archived is a no-op.
        store.unarchive_session(&sid("never-archived")).unwrap();
        assert_eq!(store.archived_ids().unwrap(), [sid("b")]);
    }

    #[test]
    fn archiving_many_says_per_id_whether_it_changed_and_keeps_the_first_time() {
        let mut store = Store::open_in_memory().unwrap();
        store.archive_session(&sid("old")).unwrap();
        let time_of = |store: &Store, id: &str| -> i64 {
            store
                .conn
                .query_row(
                    "SELECT archived_at_ms FROM archived WHERE session_id = ?1",
                    [id],
                    |row| row.get(0),
                )
                .unwrap()
        };
        let first = time_of(&store, "old");
        std::thread::sleep(std::time::Duration::from_millis(5));

        let ids = [sid("new"), sid("old"), sid("new"), sid("other")];
        assert_eq!(
            store.archive_sessions(&ids).unwrap(),
            [true, false, false, true]
        );
        assert_eq!(time_of(&store, "old"), first, "the first time stands");
        assert_eq!(store.archived_ids().unwrap().len(), 3);

        // A second run changes nothing.
        assert_eq!(store.archive_sessions(&ids).unwrap(), [false; 4]);
        assert_eq!(store.archived_ids().unwrap().len(), 3);
        assert_eq!(store.archive_sessions(&[]).unwrap(), Vec::<bool>::new());
    }

    #[test]
    fn unarchiving_many_says_per_id_whether_it_changed() {
        let mut store = Store::open_in_memory().unwrap();
        store
            .archive_sessions(&[sid("a"), sid("b"), sid("c")])
            .unwrap();

        let ids = [sid("a"), sid("never"), sid("a"), sid("c")];
        assert_eq!(
            store.unarchive_sessions(&ids).unwrap(),
            [true, false, false, true]
        );
        assert_eq!(store.archived_ids().unwrap(), [sid("b")]);
        assert_eq!(store.unarchive_sessions(&ids).unwrap(), [false; 4]);
        assert_eq!(store.archived_ids().unwrap(), [sid("b")]);
    }

    #[test]
    fn a_failure_part_way_through_writes_nothing() {
        let mut store = Store::open_in_memory().unwrap();
        store.archive_session(&sid("kept")).unwrap();
        // The third write cannot happen: the table is gone by then.
        let result =
            store.in_immediate_transaction(&[sid("a"), sid("kept"), sid("b")], |conn, id| {
                if id.0 == "b" {
                    conn.execute_batch("DROP TABLE archived")?;
                }
                archive_on(conn, id)
            });
        assert!(result.is_err());
        assert_eq!(store.archived_ids().unwrap(), [sid("kept")]);
    }

    #[test]
    fn archiving_many_waits_for_a_held_write_lock_instead_of_failing() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("banto.db");
        drop(Store::open(&db).unwrap());

        let (still_waiting, changed) =
            run_against_a_held_write_lock(&db, |mut store| store.archive_sessions(&[sid("a")]));
        assert!(
            still_waiting,
            "must wait for the write lock, not fail at once: {changed:?}"
        );
        assert_eq!(changed.unwrap(), [true]);

        let (still_waiting, changed) =
            run_against_a_held_write_lock(&db, |mut store| store.unarchive_sessions(&[sid("a")]));
        assert!(
            still_waiting,
            "must wait for the write lock, not fail at once: {changed:?}"
        );
        assert_eq!(changed.unwrap(), [true]);
    }

    #[test]
    fn archive_is_idempotent() {
        let store = Store::open_in_memory().unwrap();
        store.archive_session(&sid("a")).unwrap();
        store.archive_session(&sid("a")).unwrap();
        assert_eq!(store.archived_ids().unwrap(), [sid("a")]);
    }
}
