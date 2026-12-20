//! The shell's half of finding the conversation a new agy pane made
//! ([`banto_core::agy_bind`] decides): read agy's index, keep the rows that sit in
//! the folder of a pane still waiting, ask each whether some agy holds it open,
//! and hand the core one [`Event::AgyIndexRead`] when what it would be told
//! differs from what it was told last, or one [`Event::AgyIndexUnreadable`] when
//! the index is there and cannot be read.

use banto_core::agy_bind::AgySeen;
use banto_core::engine::{Event, SessionKey};
use banto_io::agy_home::AgyHome;
use banto_io::agy_index::{AgyIndexError, AgyIndexRow, read_index};
use banto_io::agy_presence::{PresenceProbe, read_presence};
use banto_io::file_identity::DirectorySpellings;

/// A new agy pane whose conversation is not found yet, and the folder it was
/// started in, measured once when it was.
pub(super) struct WaitingPane<'a> {
    pub key: &'a SessionKey,
    pub folder: &'a DirectorySpellings,
}

/// What the core was last told, so that a quiet index sends nothing: one second
/// of ticking would otherwise put a line in the recorded stream every second for
/// as long as a pane waits, and a pane waits for as long as the operator takes to
/// type a first prompt.
#[derive(Default)]
pub(super) struct AgyIndexWatch {
    sent: Option<Sent>,
}

#[derive(PartialEq)]
enum Sent {
    Read {
        panes: Vec<SessionKey>,
        rows: Vec<AgySeen>,
        ids: Vec<String>,
    },
    Unreadable {
        panes: Vec<SessionKey>,
    },
}

impl Sent {
    fn panes(&self) -> &[SessionKey] {
        match self {
            Sent::Read { panes, .. } | Sent::Unreadable { panes } => panes,
        }
    }
}

impl AgyIndexWatch {
    /// The event to send now, if any. The index is read only when `tick_due`, or
    /// when a pane is here that the core was not told about: that read is the
    /// baseline, and it must come right after the spawn, not up to a second
    /// later, since the operator's first prompt may be sooner than that.
    pub(super) fn poll(
        &mut self,
        home: &AgyHome,
        panes: &[WaitingPane<'_>],
        tick_due: bool,
        probe: &dyn PresenceProbe,
        wants_presence: impl Fn(&SessionKey, &str) -> bool,
    ) -> Option<Event> {
        if panes.is_empty() {
            self.sent = None;
            return None;
        }
        if !tick_due && !self.has_unannounced(panes) {
            return None;
        }
        self.settle(
            read_index(home),
            panes,
            |id| read_presence(home, id, probe).is_open(),
            wants_presence,
        )
    }

    fn has_unannounced(&self, panes: &[WaitingPane<'_>]) -> bool {
        match &self.sent {
            Some(sent) => panes.iter().any(|pane| !sent.panes().contains(pane.key)),
            None => true,
        }
    }

    /// What one read amounts to. An index that is not there is an agy that never
    /// made a conversation, which is a read with no rows; one that is there and
    /// could not be read is told once per stretch, with where the first read of
    /// it failed, and the next read tries again.
    fn settle(
        &mut self,
        read: Result<Vec<AgyIndexRow>, AgyIndexError>,
        panes: &[WaitingPane<'_>],
        open: impl Fn(&str) -> bool,
        wants_presence: impl Fn(&SessionKey, &str) -> bool,
    ) -> Option<Event> {
        let told_panes: Vec<SessionKey> = panes.iter().map(|pane| pane.key.clone()).collect();
        let (sent, failure) = match read {
            Ok(rows) => (
                self.read_of(&rows, told_panes, panes, open, wants_presence),
                None,
            ),
            Err(AgyIndexError::Absent) => (
                self.read_of(&[], told_panes, panes, open, wants_presence),
                None,
            ),
            Err(AgyIndexError::Unreadable { failure, .. }) => {
                (Sent::Unreadable { panes: told_panes }, Some(failure))
            }
        };
        if self.sent.as_ref() == Some(&sent) {
            return None;
        }
        let event = match &sent {
            Sent::Read { panes, rows, ids } => Event::AgyIndexRead {
                panes: panes.clone(),
                rows: rows.clone(),
                ids: ids.clone(),
            },
            Sent::Unreadable { panes } => Event::AgyIndexUnreadable {
                panes: panes.clone(),
                failure,
            },
        };
        self.sent = Some(sent);
        Some(event)
    }

    fn read_of(
        &self,
        rows: &[AgyIndexRow],
        told_panes: Vec<SessionKey>,
        panes: &[WaitingPane<'_>],
        open: impl Fn(&str) -> bool,
        wants_presence: impl Fn(&SessionKey, &str) -> bool,
    ) -> Sent {
        // Every id, wherever the row says its conversation is and even when it
        // says nowhere: a conversation that moves into a pane's folder after the
        // pane took its prompt is still one the pane saw before it.
        let mut ids: Vec<String> = rows.iter().map(|row| row.conversation_id.clone()).collect();
        ids.sort();
        ids.dedup();
        Sent::Read {
            panes: told_panes,
            rows: seen_rows(rows, panes, open, wants_presence),
            ids,
        }
    }
}

/// The rows that lie in the folder of at least one waiting pane, by id.
///
/// A sub-agent's row is sent, so that it is never taken for the conversation of a
/// pane (the rule keeps what it has seen), but it is never `open`: a sub-agent is
/// not the conversation a pane was started to make, and an agy that has one
/// running would otherwise be a second candidate in the pane's folder for as long
/// as it runs, which would stop the pane from ever being bound.
///
/// Only a row that some pane in its folder could still take is asked about its
/// presence (`wants_presence`, the core's answer): each ask is a file open, an
/// index holds every conversation agy ever made, and this runs once a second. A row
/// nobody wants it of is sent as not open, which the core does not read.
fn seen_rows(
    rows: &[AgyIndexRow],
    panes: &[WaitingPane<'_>],
    open: impl Fn(&str) -> bool,
    wants_presence: impl Fn(&SessionKey, &str) -> bool,
) -> Vec<AgySeen> {
    let mut seen: Vec<AgySeen> = rows
        .iter()
        .filter_map(|row| {
            let place = row.place()?;
            let here: Vec<SessionKey> = panes
                .iter()
                .filter(|pane| pane.folder.names(&place))
                .map(|pane| pane.key.clone())
                .collect();
            if here.is_empty() {
                return None;
            }
            Some(AgySeen {
                id: row.conversation_id.clone(),
                open: !row.is_sub_agent()
                    && here
                        .iter()
                        .any(|pane| wants_presence(pane, &row.conversation_id))
                    && open(&row.conversation_id),
                panes: here,
            })
        })
        .collect();
    seen.sort_by(|a, b| a.id.cmp(&b.id));
    seen
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use banto_core::agy_bind::{AgyIndexClass, AgyIndexFailure, AgyIndexStage};

    use super::*;

    fn unreadable(class: AgyIndexClass) -> AgyIndexError {
        AgyIndexError::Unreadable {
            failure: AgyIndexFailure {
                stage: AgyIndexStage::Query,
                class,
                code: Some(1),
            },
            message: "synthetic".to_string(),
        }
    }

    fn row(id: &str, folder: &str) -> AgyIndexRow {
        AgyIndexRow {
            conversation_id: id.to_string(),
            title: None,
            preview: None,
            step_count: 1,
            last_modified_ms: None,
            workspace_uris: vec![format!("file:///{folder}")],
            parent_conversation_id: None,
            nesting_depth: 0,
        }
    }

    fn folder(path: &str) -> DirectorySpellings {
        DirectorySpellings::from_parts(&[Path::new(path)], false)
    }

    fn key(n: u32) -> SessionKey {
        SessionKey::from_id(&format!("pane-{n}"))
    }

    fn rows_of(event: Option<Event>) -> Vec<AgySeen> {
        match event {
            Some(Event::AgyIndexRead { rows, .. }) => rows,
            other => panic!("expected an AgyIndexRead, got {other:?}"),
        }
    }

    #[test]
    fn only_rows_in_a_waiting_panes_folder_are_sent_and_they_say_which_pane() {
        let (a, b) = (folder("/work/a"), folder("/work/b"));
        let (ka, kb) = (key(1), key(2));
        let panes = [
            WaitingPane {
                key: &ka,
                folder: &a,
            },
            WaitingPane {
                key: &kb,
                folder: &b,
            },
        ];
        let rows = [
            row("in-b", "work/b"),
            row("elsewhere", "work/c"),
            row("in-a", "work/a"),
        ];
        let seen = seen_rows(&rows, &panes, |_| false, |_, _| true);
        let ids: Vec<&str> = seen.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, ["in-a", "in-b"], "by id, and nothing from /work/c");
        assert_eq!(seen[0].panes, [ka]);
        assert_eq!(seen[1].panes, [kb]);
    }

    #[test]
    fn two_panes_in_one_folder_are_both_named_on_the_row() {
        let f = folder("/work/a");
        let (k1, k2) = (key(1), key(2));
        let panes = [
            WaitingPane {
                key: &k1,
                folder: &f,
            },
            WaitingPane {
                key: &k2,
                folder: &f,
            },
        ];
        let seen = seen_rows(&[row("x", "work/a")], &panes, |_| true, |_, _| true);
        assert_eq!(seen[0].panes, [k1, k2]);
    }

    #[test]
    fn a_sub_agent_is_sent_but_never_open_and_presence_is_not_asked_outside_the_folders() {
        let f = folder("/work/a");
        let k = key(1);
        let panes = [WaitingPane {
            key: &k,
            folder: &f,
        }];
        let mut sub = row("sub", "work/a");
        sub.parent_conversation_id = Some("root".to_string());
        let asked = std::cell::RefCell::new(Vec::new());
        let seen = seen_rows(
            &[sub, row("root", "work/a"), row("far", "work/z")],
            &panes,
            |id| {
                asked.borrow_mut().push(id.to_string());
                true
            },
            |_, _| true,
        );
        assert_eq!(seen.len(), 2);
        let by_id = |id: &str| seen.iter().find(|row| row.id == id).unwrap().open;
        assert!(!by_id("sub"));
        assert!(by_id("root"));
        assert_eq!(*asked.borrow(), ["root"]);
    }

    #[test]
    fn presence_is_asked_only_of_rows_some_pane_could_still_take() {
        let f = folder("/work/a");
        let (k1, k2) = (key(1), key(2));
        let panes = [
            WaitingPane {
                key: &k1,
                folder: &f,
            },
            WaitingPane {
                key: &k2,
                folder: &f,
            },
        ];
        let asked = std::cell::RefCell::new(Vec::new());
        let rows = [
            row("known-to-both", "work/a"),
            row("known-to-one", "work/a"),
            row("new", "work/a"),
        ];
        let seen = seen_rows(
            &rows,
            &panes,
            |id| {
                asked.borrow_mut().push(id.to_string());
                true
            },
            |pane, id| match id {
                "known-to-both" => false,
                "known-to-one" => *pane == k2,
                _ => true,
            },
        );
        let mut asked = asked.into_inner();
        asked.sort();
        assert_eq!(asked, ["known-to-one", "new"]);
        let open = |id: &str| seen.iter().find(|row| row.id == id).unwrap().open;
        assert!(!open("known-to-both"));
        assert!(open("known-to-one") && open("new"));
    }

    #[test]
    fn a_row_with_no_place_is_not_in_any_folder() {
        let f = folder("/work/a");
        let k = key(1);
        let panes = [WaitingPane {
            key: &k,
            folder: &f,
        }];
        let mut none = row("none", "work/a");
        none.workspace_uris.clear();
        assert!(seen_rows(&[none], &panes, |_| true, |_, _| true).is_empty());
    }

    #[test]
    fn a_read_that_changes_nothing_sends_nothing_a_new_pane_does() {
        let f = folder("/work/a");
        let (k1, k2) = (key(1), key(2));
        let mut watch = AgyIndexWatch::default();
        let one = [WaitingPane {
            key: &k1,
            folder: &f,
        }];
        let rows = || Ok(vec![row("x", "work/a")]);
        assert!(watch.settle(rows(), &one, |_| false, |_, _| true).is_some());
        assert!(watch.settle(rows(), &one, |_| false, |_, _| true).is_none());
        // The row opens: that is a change.
        let seen = rows_of(watch.settle(rows(), &one, |_| true, |_, _| true));
        assert!(seen[0].open);
        // A second pane in the same folder changes what is told.
        let two = [
            WaitingPane {
                key: &k1,
                folder: &f,
            },
            WaitingPane {
                key: &k2,
                folder: &f,
            },
        ];
        assert!(watch.settle(rows(), &two, |_| true, |_, _| true).is_some());
        assert!(watch.settle(rows(), &two, |_| true, |_, _| true).is_none());
    }

    #[test]
    fn a_missing_index_is_a_read_with_no_rows() {
        let f = folder("/work/a");
        let k = key(1);
        let panes = [WaitingPane {
            key: &k,
            folder: &f,
        }];
        let mut watch = AgyIndexWatch::default();
        let event = watch.settle(Err(AgyIndexError::Absent), &panes, |_| false, |_, _| true);
        assert!(matches!(
            event,
            Some(Event::AgyIndexRead { rows, ids, .. }) if rows.is_empty() && ids.is_empty()
        ));
    }

    #[test]
    fn an_unreadable_index_is_told_once_per_stretch_and_a_new_pane_is_told_too() {
        let f = folder("/work/a");
        let (k1, k2) = (key(1), key(2));
        let one = [WaitingPane {
            key: &k1,
            folder: &f,
        }];
        let mut watch = AgyIndexWatch::default();
        let fail = |watch: &mut AgyIndexWatch, panes: &[WaitingPane<'_>], class| {
            watch.settle(Err(unreadable(class)), panes, |_| false, |_, _| true)
        };
        assert!(matches!(
            fail(&mut watch, &one, AgyIndexClass::NoTable),
            Some(Event::AgyIndexUnreadable { panes, failure: Some(failure) })
                if panes == [k1.clone()] && failure.class == AgyIndexClass::NoTable
        ));
        // Failing again, even for another reason, is the same stretch.
        assert!(fail(&mut watch, &one, AgyIndexClass::Busy).is_none());
        assert!(!watch.has_unannounced(&one));
        let two = [
            WaitingPane {
                key: &k1,
                folder: &f,
            },
            WaitingPane {
                key: &k2,
                folder: &f,
            },
        ];
        assert!(watch.has_unannounced(&two));
        assert!(fail(&mut watch, &two, AgyIndexClass::Busy).is_some());
        // A read that works ends the stretch, and a later failure is a new one.
        assert!(
            watch
                .settle(Ok(Vec::new()), &two, |_| false, |_, _| true)
                .is_some()
        );
        assert!(fail(&mut watch, &two, AgyIndexClass::Busy).is_some());
    }

    #[test]
    fn the_read_after_a_failed_one_is_sent_even_when_it_holds_what_the_last_read_did() {
        // The core counts a failed read as mended only by a read it is told of.
        let f = folder("/work/a");
        let k = key(1);
        let panes = [WaitingPane {
            key: &k,
            folder: &f,
        }];
        let mut watch = AgyIndexWatch::default();
        let rows = || Ok(vec![row("x", "work/a")]);
        assert!(
            watch
                .settle(rows(), &panes, |_| false, |_, _| true)
                .is_some()
        );
        assert!(
            watch
                .settle(
                    Err(unreadable(AgyIndexClass::NoTable)),
                    &panes,
                    |_| false,
                    |_, _| true
                )
                .is_some()
        );
        match watch.settle(rows(), &panes, |_| false, |_, _| true) {
            Some(Event::AgyIndexRead { panes, ids, .. }) => {
                assert_eq!(panes, std::slice::from_ref(&k));
                assert_eq!(ids, ["x"]);
            }
            other => panic!("expected an AgyIndexRead, got {other:?}"),
        }
    }

    #[test]
    fn every_id_is_sent_whatever_its_folder_or_whether_it_has_one() {
        let f = folder("/work/a");
        let k = key(1);
        let panes = [WaitingPane {
            key: &k,
            folder: &f,
        }];
        let mut none = row("no-place", "work/a");
        none.workspace_uris.clear();
        let mut sub = row("sub", "work/a");
        sub.parent_conversation_id = Some("root".to_string());
        let rows = vec![
            row("here", "work/a"),
            row("far", "work/z"),
            none,
            sub,
            row("far", "work/z"),
        ];
        let mut watch = AgyIndexWatch::default();
        match watch.settle(Ok(rows), &panes, |_| false, |_, _| true) {
            Some(Event::AgyIndexRead { rows, ids, .. }) => {
                assert_eq!(ids, ["far", "here", "no-place", "sub"]);
                let sent: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
                assert_eq!(sent, ["here", "sub"], "the rows stay those in the folder");
            }
            other => panic!("expected an AgyIndexRead, got {other:?}"),
        }
    }

    #[test]
    fn a_new_pane_is_due_a_read_before_the_tick_and_a_told_one_is_not() {
        let f = folder("/work/a");
        let k = key(1);
        let mut watch = AgyIndexWatch::default();
        let panes = [WaitingPane {
            key: &k,
            folder: &f,
        }];
        assert!(watch.has_unannounced(&panes));
        let _ = watch.settle(Ok(Vec::new()), &panes, |_| false, |_, _| true);
        assert!(!watch.has_unannounced(&panes));
    }
}
