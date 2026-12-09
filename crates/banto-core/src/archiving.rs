//! `banto archive` / `banto unarchive`: which ids a call means, whether the list
//! has them, and what the call says it did. Pure; the store and standard input
//! are the bin's.
//!
//! "The list has them" is [`crate::app::is_listed`] at `Reveal::Archived`, the
//! rule `banto list --json` prints by, so an id that command shows is an id these
//! accept, and one it does not show is refused. A Director's row, a running
//! session and an already archived one are all listed; the UI's `d` takes the
//! same rows.

use std::collections::HashSet;
use std::path::Path;

use serde::Serialize;

use crate::app::{Reveal, is_listed};
use crate::listing::unreadable_notice;
use crate::model::{ProductUnreadable, SessionRow};

/// The one argument that means "read the ids from standard input".
pub const STDIN_MARK: &str = "-";

/// Where a call's ids come from.
#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    /// The arguments, each id once, in the order first given.
    Ids(Vec<String>),
    /// Standard input, one id a line ([`ids_from_stdin`]).
    Stdin,
}

/// `-` mixed with ids: which ones the call means is not something to guess.
#[derive(Debug, PartialEq, Eq)]
pub struct MixedStdin;

impl std::fmt::Display for MixedStdin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "give either session ids or a single `{STDIN_MARK}` (read the ids from standard \
             input), not both"
        )
    }
}

/// Reads the arguments after the subcommand. `-` is standard input only when it
/// is the whole call.
pub fn request(args: &[String]) -> Result<Request, MixedStdin> {
    if args.iter().any(|arg| arg == STDIN_MARK) {
        return match args {
            [_] => Ok(Request::Stdin),
            _ => Err(MixedStdin),
        };
    }
    Ok(Request::Ids(unique(args.to_vec())))
}

/// The ids in standard input's text: one a line, a trailing `\r` dropped (a
/// PowerShell pipe sends CRLF), blank lines skipped, each id once. A UTF-8 byte
/// order mark in front of the first line is not part of its id.
pub fn ids_from_stdin(text: &str) -> Vec<String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    unique(
        text.lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect(),
    )
}

/// Each id once, at its first place. The store answers `false` for the second
/// mention of an id it already wrote; left in, that id would be in both arrays of
/// the answer.
fn unique(ids: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    ids.into_iter()
        .filter(|id| seen.insert(id.clone()))
        .collect()
}

/// The ids that the list does not show, in the order given. `rows` is what
/// [`crate::listing::mark_archived`] returned and `hidden` the brigade members'
/// session ids.
pub fn unlisted(ids: &[String], rows: &[SessionRow], hidden: &HashSet<String>) -> Vec<String> {
    let listed: HashSet<&str> = rows
        .iter()
        .filter(|row| is_listed(row, hidden, Reveal::Archived))
        .map(|row| row.id.as_str())
        .collect();
    ids.iter()
        .filter(|id| !listed.contains(id.as_str()))
        .cloned()
        .collect()
}

/// The words for a call that named ids the list does not show. Nothing was
/// written. `command` is what the operator typed. `unreadable` are the products
/// whose sessions could not be read in this call: an id of theirs is missing from
/// the list for that reason, and the words say so instead of leaving the operator
/// to think the id is wrong.
pub fn refuse_unlisted(command: &str, ids: &[String], unreadable: &[ProductUnreadable]) -> String {
    let mut message = format!(
        "{command}: {} not in the session list, so nothing was changed:",
        if ids.len() == 1 {
            "this id is"
        } else {
            "these ids are"
        }
    );
    for id in ids {
        message.push_str("\n  ");
        message.push_str(id);
    }
    message.push_str(
        "\nTake the ids from `banto list --json`. A session of a brigade's Worker, Goinkyo or \
         Planner is never in it.",
    );
    if !unreadable.is_empty() {
        message.push_str("\nAn id may be missing only because its product could not be read:\n");
        message.push_str(&unreadable_notice(command, unreadable));
    }
    message
}

/// What a call did, as one line of JSON and a newline: the database it wrote,
/// the ids it changed and the ids that already were as asked. Handing `changed`
/// to the opposite command puts back exactly what this call did.
///
/// `changed` is the store's answer, one flag per id, in `ids`' order.
pub fn outcome_json(db_path: &Path, ids: &[String], changed: &[bool]) -> String {
    assert_eq!(ids.len(), changed.len(), "the store answers once per id");
    #[derive(Serialize)]
    struct Outcome<'a> {
        db_path: std::borrow::Cow<'a, str>,
        changed: Vec<&'a str>,
        unchanged: Vec<&'a str>,
    }
    let mut outcome = Outcome {
        db_path: db_path.to_string_lossy(),
        changed: Vec::new(),
        unchanged: Vec::new(),
    };
    for (id, &was_changed) in ids.iter().zip(changed) {
        if was_changed {
            outcome.changed.push(id);
        } else {
            outcome.unchanged.push(id);
        }
    }
    // Strings only: it cannot fail to serialize.
    let mut out = serde_json::to_string(&outcome).expect("the outcome serializes");
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;
    use crate::model::{Activity, AgeBucket, AgentKind};

    fn strings(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| id.to_string()).collect()
    }

    fn row(id: &str) -> SessionRow {
        SessionRow {
            id: id.to_string(),
            agent: AgentKind::ClaudeCode,
            title: None,
            cwd: None,
            activity: Activity::Idle(AgeBucket::Older),
            dialog_open: false,
            is_agent: false,
            preview: None,
            mtime: UNIX_EPOCH + Duration::from_secs(1),
            size: 0,
            source_archived: false,
            archived: false,
        }
    }

    #[test]
    fn a_lone_dash_reads_standard_input_and_a_dash_among_ids_is_refused() {
        assert_eq!(request(&strings(&["-"])), Ok(Request::Stdin));
        assert_eq!(request(&strings(&["a", "-"])), Err(MixedStdin));
        assert_eq!(request(&strings(&["-", "-"])), Err(MixedStdin));
        assert_eq!(
            request(&strings(&["a", "b"])),
            Ok(Request::Ids(strings(&["a", "b"])))
        );
        assert!(MixedStdin.to_string().contains("not both"));
    }

    #[test]
    fn an_id_given_twice_is_one_id_at_its_first_place() {
        assert_eq!(
            request(&strings(&["b", "a", "b", "c", "a"])),
            Ok(Request::Ids(strings(&["b", "a", "c"])))
        );
    }

    #[test]
    fn standard_input_is_one_id_a_line_with_crlf_and_blank_lines_and_a_mark_dropped() {
        assert_eq!(
            ids_from_stdin("\u{feff}a\r\n\r\n  \r\nb\r\na\nc"),
            strings(&["a", "b", "c"])
        );
        assert_eq!(ids_from_stdin(""), Vec::<String>::new());
        assert_eq!(ids_from_stdin("\r\n\n"), Vec::<String>::new());
    }

    #[test]
    fn the_ids_the_list_does_not_show_are_named_in_the_order_given() {
        let mut archived = row("archived");
        archived.archived = true;
        let rows = vec![row("plain"), archived];
        let hidden: HashSet<String> = ["worker".to_string()].into();
        // `worker` has a row on disk but belongs to a brigade; `gone` has none.
        let rows_with_worker: Vec<SessionRow> = rows
            .iter()
            .cloned()
            .chain(std::iter::once(row("worker")))
            .collect();

        assert_eq!(
            unlisted(
                &strings(&["plain", "worker", "archived", "gone"]),
                &rows_with_worker,
                &hidden
            ),
            strings(&["worker", "gone"])
        );
        assert!(unlisted(&strings(&["plain", "archived"]), &rows, &hidden).is_empty());
    }

    #[test]
    fn the_unlisted_message_names_every_id_and_says_nothing_was_changed() {
        let one = refuse_unlisted("banto archive", &strings(&["x"]), &[]);
        assert!(one.contains("this id is not in the session list"));
        assert!(one.contains("\n  x\n"));
        let two = refuse_unlisted("banto unarchive", &strings(&["x", "y"]), &[]);
        assert!(two.starts_with("banto unarchive: these ids are not"));
        assert!(two.contains("\n  x\n  y\n"));
        assert!(two.contains("nothing was changed"));
        assert!(!two.contains("--db-path"));
        assert!(!two.contains("could not be read"));
    }

    #[test]
    fn the_unlisted_message_names_a_product_that_could_not_be_read() {
        let unreadable = [ProductUnreadable {
            agent: AgentKind::Agy,
            reason: "agy's conversation index could not be read: database is locked".to_string(),
        }];
        let message = refuse_unlisted("banto archive", &strings(&["x"]), &unreadable);
        assert!(message.contains("\n  x\n"));
        assert!(
            message.ends_with(
                "banto archive: agy: sessions could not be read — agy's conversation index \
                 could not be read: database is locked"
            ),
            "{message}"
        );
    }

    #[test]
    fn the_outcome_splits_the_ids_by_the_stores_answer_and_is_one_line() {
        let json = outcome_json(
            Path::new("/d/banto.db"),
            &strings(&["a", "b", "c"]),
            &[true, false, true],
        );
        assert!(json.ends_with('\n') && json.matches('\n').count() == 1);
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(
            value,
            serde_json::json!({
                "db_path": PathBuf::from("/d/banto.db").to_string_lossy(),
                "changed": ["a", "c"],
                "unchanged": ["b"],
            })
        );
        let empty = outcome_json(Path::new("/d/banto.db"), &[], &[]);
        let value: serde_json::Value = serde_json::from_str(&empty).unwrap();
        assert_eq!(value["changed"], serde_json::json!([]));
        assert_eq!(value["unchanged"], serde_json::json!([]));
    }
}
