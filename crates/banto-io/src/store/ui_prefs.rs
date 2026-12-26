//! Window-wide interface preferences: a small key/value table for what
//! belongs to the whole emporium rather than to one brigade. Today that is
//! the sidebar width, the quiet bell switch and the agent the Worker
//! picker was last confirmed with, plus one kind of word the UI leaves for
//! `banto _mcp`: which members have unread mail nothing is delivering
//! (`banto_core::unread_mail`), kept here so that it costs no schema version.
//! Brigade arrangement
//! lives on the brigade's own rows (`brigades.rs`, migration v15).

use banto_core::model::{AgentKind, BrigadeId};
use rusqlite::{OptionalExtension, params};

use super::{Store, StoreError};

const SIDEBAR_WIDTH_KEY: &str = "sidebar_width";
const BELL_WHEN_FOCUSED_KEY: &str = "bell_when_focused";
const LAST_WORKER_AGENT_KEY: &str = "last_worker_agent";
/// Before `<brigade>:<member>`; a row is there while the mark is up.
const UNREAD_MAIL_PREFIX: &str = "unread_mail:";

fn unread_mail_key(brigade_id: BrigadeId, member: &str) -> String {
    format!("{UNREAD_MAIL_PREFIX}{brigade_id}:{member}")
}

impl Store {
    /// Whether the UI said this member has mail that nothing is going to make it
    /// read.
    pub fn unread_mail_mark(
        &self,
        brigade_id: BrigadeId,
        member: &str,
    ) -> Result<bool, StoreError> {
        Ok(self
            .conn
            .query_row(
                "SELECT 1 FROM ui_prefs WHERE key = ?1",
                [unread_mail_key(brigade_id, member)],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// Records or takes back that mark. Idempotent.
    pub fn set_unread_mail_mark(
        &self,
        brigade_id: BrigadeId,
        member: &str,
        unread: bool,
    ) -> Result<(), StoreError> {
        let key = unread_mail_key(brigade_id, member);
        if unread {
            self.conn.execute(
                "INSERT INTO ui_prefs (key, value) VALUES (?1, '1')
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                [key],
            )?;
        } else {
            self.conn
                .execute("DELETE FROM ui_prefs WHERE key = ?1", [key])?;
        }
        Ok(())
    }

    /// Takes back every mark: what a UI that was killed left behind is nobody's.
    pub fn clear_unread_mail_marks(&self) -> Result<(), StoreError> {
        self.conn.execute(
            "DELETE FROM ui_prefs WHERE substr(key, 1, length(?1)) = ?1",
            [UNREAD_MAIL_PREFIX],
        )?;
        Ok(())
    }

    /// The stored sidebar width in columns, if there is a usable one. A value
    /// that is not a whole number of columns between 1 and 1000 reads as "no
    /// preference": the file outlives versions, and the width is clamped to
    /// the terminal at use anyway.
    pub fn sidebar_width(&self) -> Result<Option<u16>, StoreError> {
        let value: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM ui_prefs WHERE key = ?1",
                [SIDEBAR_WIDTH_KEY],
                |row| row.get(0),
            )
            .optional()?;
        Ok(value
            .and_then(|text| text.trim().parse::<u16>().ok())
            .filter(|width| (1..=1000).contains(width)))
    }

    /// Stores the sidebar width. Idempotent.
    pub fn set_sidebar_width(&self, width: u16) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO ui_prefs (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![SIDEBAR_WIDTH_KEY, width.to_string()],
        )?;
        Ok(())
    }

    /// The stored "ring the quiet bell even when the pane that went quiet
    /// is focused" switch, if there is a usable value: only `1` and `0` are
    /// (anything else reads as "no preference", which the caller takes as off —
    /// the file outlives versions, and a stranger value must not turn a bell on).
    pub fn bell_when_focused(&self) -> Result<Option<bool>, StoreError> {
        let value: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM ui_prefs WHERE key = ?1",
                [BELL_WHEN_FOCUSED_KEY],
                |row| row.get(0),
            )
            .optional()?;
        Ok(match value.as_deref().map(str::trim) {
            Some("1") => Some(true),
            Some("0") => Some(false),
            _ => None,
        })
    }

    /// Stores the switch. Idempotent.
    pub fn set_bell_when_focused(&self, on: bool) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO ui_prefs (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![BELL_WHEN_FOCUSED_KEY, if on { "1" } else { "0" }],
        )?;
        Ok(())
    }

    /// The agent the Worker picker was last confirmed with, if there is a
    /// usable value: a product token this build knows. Anything else (a token a
    /// newer banto wrote, an empty or mangled value) reads as "none stored",
    /// which opens the picker on the Director's own product as before.
    pub fn last_worker_agent(&self) -> Result<Option<AgentKind>, StoreError> {
        let value: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM ui_prefs WHERE key = ?1",
                [LAST_WORKER_AGENT_KEY],
                |row| row.get(0),
            )
            .optional()?;
        Ok(value
            .as_deref()
            .map(str::trim)
            .and_then(AgentKind::from_token))
    }

    /// Stores the agent the picker was confirmed with. Idempotent.
    pub fn set_last_worker_agent(&self, agent: AgentKind) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO ui_prefs (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![LAST_WORKER_AGENT_KEY, agent.as_token()],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unread_mail_marks_are_per_member_and_clearing_them_leaves_the_preferences() {
        let store = Store::open_in_memory().unwrap();
        store.set_sidebar_width(30).unwrap();
        store.set_unread_mail_mark(1, "worker-1", true).unwrap();
        store.set_unread_mail_mark(2, "director", true).unwrap();
        assert!(store.unread_mail_mark(1, "worker-1").unwrap());
        assert!(!store.unread_mail_mark(1, "director").unwrap());
        store.set_unread_mail_mark(1, "worker-1", false).unwrap();
        assert!(!store.unread_mail_mark(1, "worker-1").unwrap());
        store.clear_unread_mail_marks().unwrap();
        assert!(!store.unread_mail_mark(2, "director").unwrap());
        assert_eq!(store.sidebar_width().unwrap(), Some(30));
    }

    #[test]
    fn the_sidebar_width_round_trips_and_defaults_to_no_preference() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.sidebar_width().unwrap(), None);

        store.set_sidebar_width(52).unwrap();
        assert_eq!(store.sidebar_width().unwrap(), Some(52));
        // Idempotent, and a later value replaces it.
        store.set_sidebar_width(52).unwrap();
        store.set_sidebar_width(40).unwrap();
        assert_eq!(store.sidebar_width().unwrap(), Some(40));
    }

    #[test]
    fn the_bell_switch_round_trips_and_defaults_to_no_preference() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.bell_when_focused().unwrap(), None);

        store.set_bell_when_focused(true).unwrap();
        assert_eq!(store.bell_when_focused().unwrap(), Some(true));
        store.set_bell_when_focused(true).unwrap();
        store.set_bell_when_focused(false).unwrap();
        assert_eq!(store.bell_when_focused().unwrap(), Some(false));
        // Its own key: the width is untouched.
        assert_eq!(store.sidebar_width().unwrap(), None);
    }

    #[test]
    fn the_last_worker_agent_round_trips_and_defaults_to_none_stored() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.last_worker_agent().unwrap(), None);

        store.set_last_worker_agent(AgentKind::Codex).unwrap();
        assert_eq!(store.last_worker_agent().unwrap(), Some(AgentKind::Codex));
        store.set_last_worker_agent(AgentKind::Codex).unwrap();
        store.set_last_worker_agent(AgentKind::ClaudeCode).unwrap();
        assert_eq!(
            store.last_worker_agent().unwrap(),
            Some(AgentKind::ClaudeCode)
        );
        // Its own key: the other preferences are untouched.
        assert_eq!(store.sidebar_width().unwrap(), None);
        assert_eq!(store.bell_when_focused().unwrap(), None);
    }

    #[test]
    fn an_unknown_or_mangled_stored_worker_agent_reads_as_none_stored() {
        let store = Store::open_in_memory().unwrap();
        for bad in ["", "gemini", "Claude", "claude code", "1"] {
            store
                .conn
                .execute(
                    "INSERT INTO ui_prefs (key, value) VALUES ('last_worker_agent', ?1)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    [bad],
                )
                .unwrap();
            assert_eq!(store.last_worker_agent().unwrap(), None, "{bad:?}");
        }
        store
            .conn
            .execute(
                "UPDATE ui_prefs SET value = ' codex ' WHERE key = 'last_worker_agent'",
                [],
            )
            .unwrap();
        assert_eq!(store.last_worker_agent().unwrap(), Some(AgentKind::Codex));
    }

    #[test]
    fn a_nonsensical_stored_bell_switch_reads_as_no_preference() {
        let store = Store::open_in_memory().unwrap();
        for bad in ["yes", "true", "2", "", "-1", "on"] {
            store
                .conn
                .execute(
                    "INSERT INTO ui_prefs (key, value) VALUES ('bell_when_focused', ?1)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    [bad],
                )
                .unwrap();
            assert_eq!(store.bell_when_focused().unwrap(), None, "{bad:?}");
        }
    }

    #[test]
    fn a_nonsensical_stored_width_reads_as_no_preference() {
        let store = Store::open_in_memory().unwrap();
        for bad in ["-5", "0", "1001", "99999999999", "wide", "", "36.5"] {
            store
                .conn
                .execute(
                    "INSERT INTO ui_prefs (key, value) VALUES ('sidebar_width', ?1)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    [bad],
                )
                .unwrap();
            assert_eq!(store.sidebar_width().unwrap(), None, "{bad:?}");
        }
        store
            .conn
            .execute(
                "UPDATE ui_prefs SET value = ' 48 ' WHERE key = 'sidebar_width'",
                [],
            )
            .unwrap();
        assert_eq!(store.sidebar_width().unwrap(), Some(48));
    }
}
