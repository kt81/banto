//! Everything the session list takes from the store, read in one go.
//!
//! The UI reads these a piece at a time and forgives a failed read (an empty list
//! of pins is better than no list); `banto list --json` cannot, because a program
//! acting on the answer must not mistake a failed read for "nothing is hidden".

use std::collections::HashMap;

use banto_core::model::SessionId;

use super::{GroupId, Store, StoreError};

/// What [`Store::read_ledger`] returns, each part as its own reader gives it.
#[derive(Debug, Default)]
pub struct LedgerRead {
    /// Ended Goinkyo consultations: (session, title).
    pub consultation_titles: Vec<(SessionId, String)>,
    /// Ended Planners: (session, Plan title).
    pub planner_titles: Vec<(SessionId, String)>,
    /// Workers', Goinkyo's and Planners' sessions, in every brigade.
    pub hidden: Vec<SessionId>,
    pub directors: Vec<SessionId>,
    pub archived: Vec<SessionId>,
    pub pinned: Vec<SessionId>,
    pub groups: Vec<(GroupId, String)>,
    pub group_members: HashMap<GroupId, Vec<SessionId>>,
}

impl Store {
    /// Reads the whole of [`LedgerRead`] inside one read transaction, so the parts
    /// agree with each other: a Goinkyo dismissed while this runs is archived and
    /// released from hiding in one write, and a read in pieces could see the first
    /// half of it. Any failed part fails the whole read.
    ///
    /// A plain `BEGIN` holds the read lock from the first query to the end, which
    /// is all a reader needs; there is no write to take a lock for.
    pub fn read_ledger(&self) -> Result<LedgerRead, StoreError> {
        self.conn.execute_batch("BEGIN")?;
        let read = self.read_ledger_parts();
        let end = self.conn.execute_batch("ROLLBACK");
        let read = read?;
        end?;
        Ok(read)
    }

    fn read_ledger_parts(&self) -> Result<LedgerRead, StoreError> {
        let groups: Vec<(GroupId, String)> = self
            .list_groups()?
            .into_iter()
            .map(|group| (group.id, group.name))
            .collect();
        let mut group_members = HashMap::new();
        for &(id, _) in &groups {
            group_members.insert(id, self.group_members(id)?);
        }
        Ok(LedgerRead {
            consultation_titles: self.consultation_titles()?,
            planner_titles: self.planner_titles()?,
            hidden: self.brigade_hidden_session_ids()?,
            directors: self.brigade_director_session_ids()?,
            archived: self.archived_ids()?,
            pinned: self.pinned_ids()?,
            groups,
            group_members,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use banto_core::model::{AgentKind, BrigadeRole};

    fn sid(s: &str) -> SessionId {
        SessionId(s.to_string())
    }

    #[test]
    fn it_reads_every_part_and_leaves_no_transaction_open() {
        let mut store = Store::open_in_memory().unwrap();
        store.archive_session(&sid("arch")).unwrap();
        store.pin(&sid("pin")).unwrap();
        let group = store.create_group("work").unwrap();
        store.add_group_member(group, &sid("grouped")).unwrap();
        let brigade = store
            .create_brigade_with_director("cell", "director", &sid("dir"), AgentKind::ClaudeCode)
            .unwrap();
        store
            .add_brigade_member(brigade, "worker-1", BrigadeRole::Worker, Some(&sid("w1")))
            .unwrap();
        store
            .conn
            .execute(
                "INSERT INTO consultations (session_id, title, ended_at_ms, role)
                 VALUES ('g1', 'a title', 1, 'goinkyo')",
                [],
            )
            .unwrap();

        let read = store.read_ledger().unwrap();

        assert_eq!(read.archived, [sid("arch")]);
        assert_eq!(read.pinned, [sid("pin")]);
        assert_eq!(read.groups, [(group, "work".to_string())]);
        assert_eq!(read.group_members[&group], [sid("grouped")]);
        assert_eq!(read.directors, [sid("dir")]);
        assert_eq!(read.hidden, [sid("w1")]);
        assert_eq!(
            read.consultation_titles,
            [(sid("g1"), "a title".to_string())]
        );
        assert!(read.planner_titles.is_empty());
        assert!(store.conn.is_autocommit(), "the read transaction is closed");
        // Readable again straight away: nothing was left holding the connection.
        store.read_ledger().unwrap();
    }

    #[test]
    fn a_failed_part_fails_the_read_and_still_closes_the_transaction() {
        let store = Store::open_in_memory().unwrap();
        store.conn.execute_batch("DROP TABLE pins").unwrap();

        assert!(store.read_ledger().is_err());
        assert!(store.conn.is_autocommit());
    }
}
