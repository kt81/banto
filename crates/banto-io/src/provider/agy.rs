//! agy (the Antigravity CLI) session provider.
//!
//! One `SELECT` over agy's conversation index ([`crate::agy_index`]): no
//! per-conversation files are read, because agy keeps nothing per conversation
//! that banto may open (`docs/requirements/agy-data-sources-observed-2026-12-08.md`).
//!
//! What is listed. A conversation agy made for a sub-agent is not a session the
//! operator started, and a row with no step has had no input (agy's stub rows);
//! neither is returned. An absent index is an empty answer, like Codex before it
//! ran. An index that is there and cannot be used (a `-wal` with no `-shm`, a
//! file that is not a database, a locked one) is an error, so the caller can tell
//! the operator instead of letting every agy row vanish as if agy had none.
//!
//! Whether a row is *running* is not decided here: the index says nothing of it.
//! The list reads agy's presence file per row (`crate::agy_presence`).

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::{ProviderError, SessionProvider};
use crate::agy_home::AgyHome;
use crate::agy_index::{AgyIndexError, AgyIndexRow, read_index};
use crate::file_identity::DirectorySpellings;
use banto_core::model::{AgentKind, SessionId, SessionMeta};

/// Session provider for agy.
pub struct AgyProvider {
    home: AgyHome,
}

impl AgyProvider {
    pub fn new(home: AgyHome) -> Self {
        Self { home }
    }
}

impl SessionProvider for AgyProvider {
    fn name(&self) -> AgentKind {
        AgentKind::Agy
    }

    fn discover(&self) -> Result<Vec<SessionMeta>, ProviderError> {
        match read_index(&self.home) {
            Ok(rows) => Ok(metas_from_rows(rows, self.home.index_db_path().as_path())),
            Err(AgyIndexError::Absent) => Ok(Vec::new()),
            Err(error) => Err(ProviderError::Agy(error)),
        }
    }

    /// Not built: finding the id of a pane agy started is the resume work, and
    /// until then banto opens no agy pane that would ask.
    fn find_new_sessions_in(
        &self,
        _spawned: &DirectorySpellings,
        _since: SystemTime,
    ) -> Vec<SessionId> {
        Vec::new()
    }
}

/// The listed sessions among `rows`. `index_path` is every session's
/// `source_path`: agy has one file for all of them.
pub(crate) fn metas_from_rows(rows: Vec<AgyIndexRow>, index_path: &Path) -> Vec<SessionMeta> {
    rows.into_iter()
        .filter(|row| !row.is_sub_agent() && row.step_count > 0)
        .map(|row| {
            // A conversation with steps but no readable time sorts as the
            // oldest: the list never invents a recent time for it.
            let mtime = row
                .last_modified_ms
                .and_then(|ms| u64::try_from(ms).ok())
                .map_or(UNIX_EPOCH, |ms| UNIX_EPOCH + Duration::from_millis(ms));
            SessionMeta {
                cwd: row.place(),
                id: SessionId(row.conversation_id),
                agent: AgentKind::Agy,
                title: row.title,
                title_is_custom: false,
                source_path: index_path.to_path_buf(),
                mtime,
                // The one file is every conversation's; it has no size of its own.
                size: 0,
                is_agent: false,
                preview: row.preview,
                source_archived: false,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn row(id: &str, steps: i64, ms: Option<i64>) -> AgyIndexRow {
        AgyIndexRow {
            conversation_id: id.to_string(),
            title: Some(format!("title {id}")),
            preview: Some(format!("preview {id}")),
            step_count: steps,
            last_modified_ms: ms,
            workspace_uris: vec!["file:///synthetic/place".to_string()],
            parent_conversation_id: None,
            nesting_depth: 0,
        }
    }

    #[test]
    fn a_row_with_steps_becomes_a_session_with_its_title_place_and_time() {
        let metas = metas_from_rows(
            vec![row("c1", 3, Some(1_700_000_000_123))],
            Path::new("/synthetic/index.db"),
        );
        assert_eq!(metas.len(), 1);
        let meta = &metas[0];
        assert_eq!(meta.id.0, "c1");
        assert_eq!(meta.agent, AgentKind::Agy);
        assert_eq!(meta.title.as_deref(), Some("title c1"));
        assert_eq!(meta.preview.as_deref(), Some("preview c1"));
        assert_eq!(meta.cwd, Some(PathBuf::from("/synthetic/place")));
        assert_eq!(meta.source_path, PathBuf::from("/synthetic/index.db"));
        assert_eq!(
            meta.mtime,
            UNIX_EPOCH + Duration::from_millis(1_700_000_000_123)
        );
        assert!(!meta.is_agent && !meta.source_archived && !meta.title_is_custom);
    }

    #[test]
    fn sub_agent_rows_and_rows_with_no_step_are_not_listed() {
        let mut by_parent = row("child", 2, Some(1));
        by_parent.parent_conversation_id = Some("c1".to_string());
        let mut deep = row("deep", 2, Some(1));
        deep.nesting_depth = 1;
        let metas = metas_from_rows(
            vec![
                row("kept", 1, Some(1)),
                row("empty", 0, None),
                by_parent,
                deep,
            ],
            Path::new("/synthetic/index.db"),
        );
        let ids: Vec<_> = metas.iter().map(|meta| meta.id.0.as_str()).collect();
        assert_eq!(ids, ["kept"]);
    }

    #[test]
    fn a_row_with_steps_and_no_readable_time_sorts_as_the_oldest() {
        let metas = metas_from_rows(vec![row("c1", 1, None)], Path::new("/x"));
        assert_eq!(metas[0].mtime, UNIX_EPOCH);
    }

    #[test]
    fn an_absent_index_is_an_empty_answer() {
        let dir = tempfile::tempdir().unwrap();
        let provider = AgyProvider::new(AgyHome::new(dir.path().join("antigravity-cli")));
        assert!(provider.discover().unwrap().is_empty());
    }

    #[test]
    fn an_index_that_is_not_a_database_is_an_error_naming_the_cause() {
        let dir = tempfile::tempdir().unwrap();
        let home = AgyHome::new(dir.path().to_path_buf());
        std::fs::write(home.index_db_path(), "this is not a database").unwrap();
        let error = AgyProvider::new(home).discover().unwrap_err();
        assert!(matches!(
            error,
            ProviderError::Agy(AgyIndexError::Unreadable(_))
        ));
        assert!(error.to_string().contains("could not be read"), "{error}");
    }

    #[test]
    fn a_wal_without_its_shm_is_an_error_and_creates_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let home = AgyHome::new(dir.path().to_path_buf());
        let conn = rusqlite::Connection::open(home.index_db_path()).unwrap();
        conn.execute_batch(
            "CREATE TABLE conversation_summaries (conversation_id TEXT, title TEXT, preview TEXT, \
             step_count INTEGER, last_modified_time TEXT, workspace_uris TEXT, \
             parent_conversation_id TEXT, nesting_depth INTEGER)",
        )
        .unwrap();
        drop(conn);
        let wal = dir.path().join("conversation_summaries.db-wal");
        std::fs::write(&wal, b"").unwrap();
        let error = AgyProvider::new(home).discover().unwrap_err();
        assert!(matches!(
            error,
            ProviderError::Agy(AgyIndexError::WalWithoutShm)
        ));
        assert!(!dir.path().join("conversation_summaries.db-shm").exists());
    }

    #[test]
    fn discover_reads_a_real_index_file() {
        let dir = tempfile::tempdir().unwrap();
        let home = AgyHome::new(dir.path().to_path_buf());
        let conn = rusqlite::Connection::open(home.index_db_path()).unwrap();
        conn.execute_batch(
            "CREATE TABLE conversation_summaries (conversation_id TEXT, title TEXT, preview TEXT, \
             step_count INTEGER, last_modified_time TEXT, workspace_uris TEXT, \
             parent_conversation_id TEXT, nesting_depth INTEGER);
             INSERT INTO conversation_summaries VALUES \
             ('c1', 'First', 'hello', 4, '2026-12-08 01:02:03.1234567+00:00', \
              '[\"file:///synthetic/place\"]', NULL, 0);
             INSERT INTO conversation_summaries VALUES \
             ('stub', '', '', 0, '0001-01-01 00:00:00+00:00', '[]', NULL, 0);",
        )
        .unwrap();
        drop(conn);
        let metas = AgyProvider::new(home).discover().unwrap();
        assert_eq!(metas.len(), 1);
        assert_eq!(metas[0].id.0, "c1");
        assert!(metas[0].mtime > UNIX_EPOCH);
    }
}
