//! The session list as a program reads it (`banto list --json`). Pure.
//!
//! The rows are the ones the session list shows at its widest level (`a` pressed
//! until archived sessions show), decided by [`crate::app::is_listed`], the same
//! rule `App` filters by. What this module adds is the shape of a row on the
//! wire, and the pure steps from what the store holds to the facts a row carries
//! (archive mark, group, pin, role), which the UI's own loaders share.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::app::{GroupId, Reveal, is_listed};
use crate::model::{ProductUnreadable, SessionId, SessionRow};

/// Drop archived sessions from `rows` and mark the rest: the union of two
/// independent facts, banto's own archive (soft-hide via `d`) and, for Codex,
/// `SessionRow::source_archived` (`threads.archived`, set by `codex archive`).
/// Two facts, not one: banto's archive is per-session-id and product-neutral,
/// entirely independent of whatever the session's own product thinks;
/// `source_archived` is the reverse, a fact banto can only ever read, since
/// `~/.codex` stays read-only to it (never a write, so never an unarchive from
/// banto's side either). Either one hides the row; neither is cleared by the
/// other disagreeing. Concretely: unarchiving in Codex (`codex unarchive`) clears
/// `source_archived` on the next reload, and the row reappears *unless* the
/// operator separately archived that same session in banto too, in which case it
/// stays hidden until banto's own archive is lifted.
pub fn mark_archived(rows: Vec<SessionRow>, archived: &HashSet<String>) -> Vec<SessionRow> {
    rows.into_iter()
        // `source_archived` is dropped outright, and always will be: it is the
        // source product's own flag, banto can only read it, and a row offering
        // `D` that banto could never carry out would be worse than one that is
        // simply absent. banto's own archive is a different fact: carried on the
        // row and hidden by `Reveal`, so `D` can reach it at the level that shows
        // it.
        .filter(|row| !row.source_archived)
        .map(|mut row| {
            row.archived = archived.contains(&row.id);
            row
        })
        .collect()
}

/// The known groups, alphabetical by name: the order the list's sections and the
/// "later group wins" rule of [`session_groups`] both follow.
pub fn groups_by_name(mut groups: Vec<(GroupId, String)>) -> Vec<(GroupId, String)> {
    groups.sort_by(|a, b| a.1.cmp(&b.1));
    groups
}

/// The session -> group id map from each group's members, walking `groups` in the
/// order given (see [`groups_by_name`]). A session in two groups (possible
/// through the store's primitive, never through the UI) belongs to the one that
/// comes later, which is the one the list shows it under.
pub fn session_groups(
    groups: &[(GroupId, String)],
    members: &HashMap<GroupId, Vec<SessionId>>,
) -> HashMap<String, GroupId> {
    let mut map = HashMap::new();
    for &(group_id, _) in groups {
        for session_id in members.get(&group_id).into_iter().flatten() {
            map.insert(session_id.0.clone(), group_id);
        }
    }
    map
}

/// What the store says about the sessions, as the UI reads it at startup.
#[derive(Debug, Default)]
pub struct Facts {
    /// Brigade members' session ids (Workers, Goinkyo, Planners): never listed.
    pub hidden: HashSet<String>,
    /// Directors' session ids: listed, with `role: "director"`.
    pub directors: HashSet<String>,
    pub pinned: HashSet<String>,
    /// Alphabetical ([`groups_by_name`]).
    pub groups: Vec<(GroupId, String)>,
    /// From [`session_groups`].
    pub session_group: HashMap<String, GroupId>,
}

/// One session on the wire. Exactly these eleven keys, and the test pins them: a
/// program reads this, so a key added or renamed is a change to a promise.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct ListedRow {
    pub id: String,
    /// `claude` or `codex` ([`crate::model::AgentKind::as_token`]).
    pub agent: &'static str,
    pub cwd: Option<String>,
    pub archived: bool,
    /// Started by an agent (a subagent, a teammate) and not by a person
    /// (`SessionRow::is_agent`). The key is this field's name, here and nowhere
    /// else.
    pub spawned: bool,
    /// As the list shows it; `None` when there is nothing readable.
    pub title: Option<String>,
    /// [`crate::model::Activity::tag`]: busy, waiting, alive, today, week, older.
    pub activity: &'static str,
    /// Seconds since the Unix epoch; negative before it.
    pub mtime: i64,
    pub pinned: bool,
    /// The group's name, or `None`.
    pub group: Option<String>,
    /// `"director"` for a brigade Director's session, else `None`.
    pub role: Option<&'static str>,
}

impl ListedRow {
    fn new(row: &SessionRow, facts: &Facts) -> Self {
        Self {
            id: row.id.clone(),
            agent: row.agent.as_token(),
            cwd: row
                .cwd
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned()),
            archived: row.archived,
            spawned: row.is_agent,
            title: row.title().map(str::to_string),
            activity: row.activity.tag(),
            mtime: unix_seconds(row.mtime),
            pinned: facts.pinned.contains(&row.id),
            group: facts
                .session_group
                .get(&row.id)
                .and_then(|group_id| facts.groups.iter().find(|(id, _)| id == group_id))
                .map(|(_, name)| name.clone()),
            role: facts.directors.contains(&row.id).then_some("director"),
        }
    }
}

fn unix_seconds(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_secs()).unwrap_or(i64::MAX),
        Err(before) => i64::try_from(before.duration().as_secs()).map_or(i64::MIN, |secs| -secs),
    }
}

/// The rows the list shows with `a` pressed all the way, in the order given.
/// `rows` is what [`mark_archived`] returned.
pub fn listed(rows: &[SessionRow], facts: &Facts) -> Vec<ListedRow> {
    rows.iter()
        .filter(|row| is_listed(row, &facts.hidden, Reveal::Archived))
        .map(|row| ListedRow::new(row, facts))
        .collect()
}

/// The whole output: the database the facts came from, then the rows. One line of
/// JSON and a newline.
pub fn to_json(db_path: &Path, sessions: &[ListedRow]) -> String {
    #[derive(Serialize)]
    struct Document<'a> {
        db_path: std::borrow::Cow<'a, str>,
        sessions: &'a [ListedRow],
    }
    let document = Document {
        db_path: db_path.to_string_lossy(),
        sessions,
    };
    // A struct of strings, bools and integers cannot fail to serialize.
    let mut out = serde_json::to_string(&document).expect("the list document serializes");
    out.push('\n');
    out
}

/// One line per product whose sessions could not be read, for a command that
/// answers with the rest (`banto list`, `banto list --json`) or refuses and wants
/// to say why a session is missing (`archive`, `unarchive`). `command` is what the
/// operator typed. No trailing newline. Empty when every product read.
pub fn unreadable_notice(command: &str, unreadable: &[ProductUnreadable]) -> String {
    unreadable
        .iter()
        .map(|product| {
            format!(
                "{command}: {}: sessions could not be read — {}",
                product.agent.label(),
                product.reason
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Why a ledger command (`list --json`, `archive`, `unarchive`) stops before it
/// reads or writes anything, and the words for it. `command` is what the operator
/// typed, so the message answers the call that failed. Each leaves the database
/// untouched and the standard output empty.
///
/// The way to find the database again is named in the words an operator can
/// read in `docs/configuration.md` (`--config`, `--data-dir`, `$BANTO_CONFIG`,
/// `$BANTO_DATA_DIR`). `--db-path` is the parent banto's hand-off to its children
/// and never appears here.
pub fn refuse_missing_database(command: &str, path: &Path) -> String {
    format!(
        "{command}: there is no banto database at {}.\n\
         Nothing was changed and nothing was created. Start banto once (the UI creates it), or \
         run this where the running banto's location resolves: the same --config or --data-dir, \
         or the same $BANTO_CONFIG or $BANTO_DATA_DIR.",
        path.display()
    )
}

/// `found` is the database's schema, `this_build` the one this banto reads.
pub fn refuse_schema(command: &str, path: &Path, found: i64, this_build: i64) -> String {
    let next = if found < this_build {
        "The database is older than this build: start this banto once (the UI migrates it), then \
         run this again."
    } else {
        "The database is newer than this build: run this from the banto that runs the UI, which \
         is the newer one."
    };
    format!(
        "{command}: the database at {} has schema {found}; this banto reads schema \
         {this_build}.\nNothing was changed. {next} Only the UI migrates a database.",
        path.display()
    )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::Duration;

    use super::*;
    use crate::app::App;
    use crate::model::{Activity, AgeBucket, AgentKind};

    #[test]
    fn the_unreadable_notice_is_one_line_per_product_and_empty_when_all_read() {
        assert_eq!(unreadable_notice("banto list", &[]), "");
        let products = [
            ProductUnreadable {
                agent: AgentKind::Codex,
                reason: "database is locked".to_string(),
            },
            ProductUnreadable {
                agent: AgentKind::Agy,
                reason: "its write-ahead log has no shared-memory file".to_string(),
            },
        ];
        assert_eq!(
            unreadable_notice("banto list --json", &products),
            "banto list --json: Codex: sessions could not be read — database is locked\n\
             banto list --json: agy: sessions could not be read — its write-ahead log has \
             no shared-memory file"
        );
    }

    fn row(id: &str) -> SessionRow {
        SessionRow {
            id: id.to_string(),
            agent: AgentKind::ClaudeCode,
            title: Some(format!("title {id}")),
            cwd: Some(PathBuf::from("/work/x")),
            activity: Activity::Idle(AgeBucket::Older),
            dialog_open: false,
            is_agent: false,
            preview: None,
            mtime: UNIX_EPOCH + Duration::from_secs(1_000),
            size: 0,
            source_archived: false,
            archived: false,
        }
    }

    fn ids(rows: &[ListedRow]) -> Vec<&str> {
        rows.iter().map(|row| row.id.as_str()).collect()
    }

    /// Every row at `Reveal::Archived`, the way the UI lists them after `a`, `a`.
    fn ui_ids(rows: Vec<SessionRow>, hidden: &HashSet<String>) -> HashSet<String> {
        let mut app = App::new(rows).with_hidden_member_ids(hidden.clone());
        while app.reveal() != Reveal::Archived {
            app.cycle_reveal();
        }
        let mut seen = HashSet::new();
        // Walk the whole filtered list by selection, which is how a program with
        // no access to the private field reads it.
        app.select_first();
        for _ in 0..app.filtered_len() {
            seen.insert(app.selected_row().unwrap().id.clone());
            app.select_next();
        }
        seen
    }

    #[test]
    fn the_rows_are_the_ones_the_list_shows_with_everything_revealed() {
        let mut rows = vec![row("plain"), row("agent-run"), row("archived")];
        rows[1].is_agent = true;
        rows.push(row("worker"));
        rows.push(row("director"));
        rows.push(row("codex-archived"));
        rows[5].source_archived = true;
        rows[5].agent = AgentKind::Codex;
        let archived: HashSet<String> = ["archived".to_string()].into();
        let rows = mark_archived(rows, &archived);
        let facts = Facts {
            hidden: ["worker".to_string()].into(),
            directors: ["director".to_string()].into(),
            ..Facts::default()
        };

        let listed = listed(&rows, &facts);

        assert_eq!(ids(&listed), ["plain", "agent-run", "archived", "director"]);
        let from_ui = ui_ids(rows, &facts.hidden);
        let from_list: HashSet<String> = listed.iter().map(|row| row.id.clone()).collect();
        assert_eq!(from_list, from_ui);
        assert!(listed.iter().find(|r| r.id == "archived").unwrap().archived);
        assert_eq!(
            listed.iter().find(|r| r.id == "director").unwrap().role,
            Some("director")
        );
    }

    #[test]
    fn a_row_has_exactly_these_eleven_keys() {
        let facts = Facts::default();
        let json = to_json(Path::new("/db"), &listed(&[row("a")], &facts));
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        let mut keys: Vec<&str> = value["sessions"][0]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "activity", "agent", "archived", "cwd", "group", "id", "mtime", "pinned", "role",
                "spawned", "title"
            ]
        );
        let mut top: Vec<&str> = value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        top.sort_unstable();
        assert_eq!(top, ["db_path", "sessions"]);
        assert!(json.ends_with("}\n") && json.matches('\n').count() == 1);
    }

    #[test]
    fn a_row_carries_what_the_list_would_show() {
        let mut one = row("a");
        one.agent = AgentKind::Codex;
        one.activity = Activity::Waiting;
        one.title = Some("   ".to_string());
        one.cwd = None;
        one.is_agent = true;
        let facts = Facts {
            pinned: ["a".to_string()].into(),
            groups: vec![(1, "alpha".to_string()), (2, "beta".to_string())],
            session_group: [("a".to_string(), 2)].into(),
            ..Facts::default()
        };
        let value = serde_json::to_value(&listed(&[one], &facts)[0]).unwrap();
        assert_eq!(
            value,
            serde_json::json!({
                "id": "a", "agent": "codex", "cwd": null, "archived": false,
                "spawned": true, "title": null, "activity": "waiting",
                "mtime": 1000, "pinned": true, "group": "beta", "role": null
            })
        );
    }

    #[test]
    fn a_session_in_two_groups_is_in_the_one_that_sorts_later() {
        let groups = groups_by_name(vec![(7, "zeta".to_string()), (3, "alpha".to_string())]);
        assert_eq!(groups[0].1, "alpha");
        let members = HashMap::from([
            (3, vec![SessionId("s".to_string())]),
            (7, vec![SessionId("s".to_string())]),
        ]);
        assert_eq!(session_groups(&groups, &members)["s"], 7);
    }

    #[test]
    fn a_time_before_the_epoch_is_negative() {
        assert_eq!(unix_seconds(UNIX_EPOCH - Duration::from_secs(5)), -5);
        assert_eq!(unix_seconds(UNIX_EPOCH + Duration::from_secs(5)), 5);
    }

    #[test]
    fn the_refusals_name_the_path_and_both_schemas() {
        let missing = refuse_missing_database("banto archive", Path::new("/d/banto.db"));
        assert!(missing.starts_with("banto archive: "));
        assert!(missing.contains("/d/banto.db") && missing.contains("no banto database"));
        assert!(
            !missing.contains("--db-path"),
            "the hand-off flag is not the operator's"
        );
        let older = refuse_schema("banto list --json", Path::new("/d/banto.db"), 24, 25);
        assert!(older.contains("schema 24") && older.contains("schema 25"));
        assert!(older.contains("older than this build"));
        let newer = refuse_schema("banto list --json", Path::new("/d/banto.db"), 26, 25);
        assert!(newer.contains("newer than this build"));
        assert!(!older.contains("replaced on disk"));
    }

    /// The words are a promise to a program's reader and to the operator who reads
    /// them; a line continuation that swallows or keeps a space shows up here.
    #[test]
    fn the_refusal_texts_are_exactly_these() {
        assert_eq!(
            refuse_missing_database("banto archive", Path::new("/d/banto.db")),
            "banto archive: there is no banto database at /d/banto.db.\n\
             Nothing was changed and nothing was created. Start banto once (the UI creates it), \
             or run this where the running banto's location resolves: the same --config or \
             --data-dir, or the same $BANTO_CONFIG or $BANTO_DATA_DIR."
        );
        assert_eq!(
            refuse_schema("banto list --json", Path::new("/d/banto.db"), 24, 25),
            "banto list --json: the database at /d/banto.db has schema 24; this banto reads \
             schema 25.\nNothing was changed. The database is older than this build: start this \
             banto once (the UI migrates it), then run this again. Only the UI migrates a \
             database."
        );
        assert_eq!(
            refuse_schema("banto unarchive", Path::new("/d/banto.db"), 26, 25),
            "banto unarchive: the database at /d/banto.db has schema 26; this banto reads \
             schema 25.\nNothing was changed. The database is newer than this build: run this \
             from the banto that runs the UI, which is the newer one. Only the UI migrates a \
             database."
        );
    }
}
