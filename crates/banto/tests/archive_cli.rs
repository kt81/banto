//! `banto archive` and `banto unarchive` through the real binary, on synthetic
//! homes and a synthetic database only.

mod common;

use std::collections::BTreeSet;

use banto_core::model::{AgentKind, BrigadeRole};
use banto_io::store::{SCHEMA_VERSION, Store};
use serde_json::{Value, json};

use common::{World, refusal, sid, stdout_json, title};

/// plain, other, a Director's session and an archived one are listed; a
/// Worker's session is on disk but belongs to the brigade.
fn world() -> World {
    let world = World::new();
    for id in ["plain", "other", "director", "worker", "was-archived"] {
        world.session(id, &title(id));
    }
    let mut store = Store::open(&world.db()).unwrap();
    store.archive_session(&sid("was-archived")).unwrap();
    let brigade = store
        .create_brigade_with_director("cell", "director", &sid("director"), AgentKind::ClaudeCode)
        .unwrap();
    store
        .add_brigade_member(
            brigade,
            "worker-1",
            BrigadeRole::Worker,
            Some(&sid("worker")),
        )
        .unwrap();
    world
}

/// The ids `list --json` shows as archived.
fn archived(world: &World) -> BTreeSet<String> {
    stdout_json(&world.run())["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["archived"] == true)
        .map(|row| row["id"].as_str().unwrap().to_string())
        .collect()
}

fn set(ids: &[&str]) -> BTreeSet<String> {
    ids.iter().map(|id| id.to_string()).collect()
}

fn ids_of(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_str().unwrap())
        .collect()
}

#[test]
fn it_archives_and_says_what_it_changed_and_what_already_was() {
    let world = world();

    let answer = stdout_json(&world.run_args(&["archive", "plain", "was-archived"]));

    assert_eq!(answer["changed"], json!(["plain"]));
    assert_eq!(answer["unchanged"], json!(["was-archived"]));
    assert_eq!(
        answer["db_path"].as_str().map(std::path::PathBuf::from),
        Some(world.db())
    );
    let keys: BTreeSet<&str> = answer
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(keys, BTreeSet::from(["db_path", "changed", "unchanged"]));
    assert_eq!(archived(&world), set(&["plain", "was-archived"]));
}

#[test]
fn a_second_run_reports_everything_as_unchanged() {
    let world = world();
    world.run_args(&["archive", "plain", "other"]);

    let answer = stdout_json(&world.run_args(&["archive", "plain", "other"]));

    assert_eq!(answer["changed"], json!([]));
    assert_eq!(answer["unchanged"], json!(["plain", "other"]));
    let again = stdout_json(&world.run_args(&["unarchive", "plain", "other"]));
    assert_eq!(again["changed"], json!(["plain", "other"]));
    let twice = stdout_json(&world.run_args(&["unarchive", "plain", "other"]));
    assert_eq!(twice["changed"], json!([]));
    assert_eq!(twice["unchanged"], json!(["plain", "other"]));
}

#[test]
fn the_changed_ids_given_to_the_opposite_command_put_everything_back() {
    let world = world();
    let before = archived(&world);

    let done = stdout_json(&world.run_args(&["archive", "plain", "other", "was-archived"]));
    assert_eq!(archived(&world), set(&["plain", "other", "was-archived"]));
    let undo_ids = ids_of(&done["changed"]);
    assert_eq!(undo_ids, ["plain", "other"]);
    let mut args = vec!["unarchive"];
    args.extend(undo_ids);
    stdout_json(&world.run_args(&args));

    assert_eq!(
        archived(&world),
        before,
        "the session that was archived already stays so"
    );
}

#[test]
fn an_id_the_list_does_not_show_refuses_the_whole_call_and_is_named() {
    let world = world();

    let message = refusal(
        &world.run_args(&["archive", "plain", "ghost", "worker", "other"]),
        4,
    );

    assert!(message.contains("\n  ghost\n  worker\n"), "{message}");
    assert!(!message.contains("  plain"), "{message}");
    assert!(message.contains("nothing was changed"), "{message}");
    assert_eq!(
        archived(&world),
        set(&["was-archived"]),
        "no id of the call was written"
    );
    refusal(&world.run_args(&["unarchive", "was-archived", "ghost"]), 4);
    assert_eq!(archived(&world), set(&["was-archived"]));
}

/// An id may be missing from the list only because its product could not be
/// read; the refusal says which product, and is still exit 4.
#[test]
fn an_id_missing_because_a_product_could_not_be_read_names_the_product() {
    let world = world();
    world.agy_index_unreadable();
    // `archived` reads through `list --json`, which now ends with 5 here; the
    // store is read directly.
    let archived_now = || {
        Store::open(&world.db())
            .unwrap()
            .read_ledger()
            .unwrap()
            .archived
    };
    let before = archived_now();

    let message = refusal(&world.run_args(&["archive", "plain", "agy-1"]), 4);

    assert!(message.contains("\n  agy-1\n"), "{message}");
    if banto_io::agy_presence::READABLE_HERE {
        assert!(
            message.contains("archive: agy: sessions could not be read"),
            "{message}"
        );
    } else {
        assert!(!message.contains("could not be read"), "{message}");
    }
    assert_eq!(archived_now(), before, "nothing was written");
}

#[test]
fn a_directors_row_is_accepted() {
    let world = world();

    let answer = stdout_json(&world.run_args(&["archive", "director"]));

    assert_eq!(answer["changed"], json!(["director"]));
    assert!(archived(&world).contains("director"));
}

#[test]
fn a_lone_dash_reads_ids_from_standard_input_with_crlf_and_blank_lines() {
    let world = world();

    let answer = stdout_json(
        &world.run_with_stdin(&["archive", "-"], "plain\r\n\r\n   \r\nother\r\nplain\r\n"),
    );

    assert_eq!(answer["changed"], json!(["plain", "other"]));
    assert_eq!(answer["unchanged"], json!([]));
    assert_eq!(archived(&world), set(&["plain", "other", "was-archived"]));
}

#[test]
fn a_dash_among_ids_is_a_usage_error_and_writes_nothing() {
    let world = world();

    let message = refusal(
        &world.run_with_stdin(&["archive", "plain", "-"], "other\n"),
        2,
    );

    assert!(message.contains("not both"), "{message}");
    assert_eq!(archived(&world), set(&["was-archived"]));
}

#[test]
fn a_repeated_id_is_in_one_array_only_and_once() {
    let world = world();

    let answer = stdout_json(&world.run_args(&["archive", "plain", "other", "plain"]));

    assert_eq!(answer["changed"], json!(["plain", "other"]));
    assert_eq!(answer["unchanged"], json!([]));
}

#[test]
fn no_id_at_all_is_a_usage_error_and_an_empty_standard_input_changes_nothing() {
    let world = world();

    refusal(&world.run_args(&["archive"]), 2);
    let answer = stdout_json(&world.run_with_stdin(&["unarchive", "-"], "\r\n\r\n"));

    assert_eq!(answer["changed"], json!([]));
    assert_eq!(answer["unchanged"], json!([]));
    assert_eq!(archived(&world), set(&["was-archived"]));
}

#[test]
fn a_missing_database_is_refused_like_list_and_not_created() {
    for command in ["archive", "unarchive"] {
        let world = World::new();
        world.session("plain", &title("plain"));

        let message = refusal(&world.run_args(&[command, "plain"]), 3);

        assert!(
            message.starts_with(&format!("banto {command}: there is no banto database at ")),
            "{message}"
        );
        assert!(
            message.contains(&world.db().display().to_string()),
            "{message}"
        );
        assert!(!message.contains("--db-path"), "{message}");
        assert!(!message.contains("replaced on disk"), "{message}");
        assert!(!world.db().exists());
    }
}

#[test]
fn a_database_at_another_schema_is_refused_like_list_and_left_alone() {
    for command in ["archive", "unarchive"] {
        let world = World::new();
        world.session("plain", &title("plain"));
        let db = rusqlite::Connection::open(world.db()).unwrap();
        db.pragma_update(None, "user_version", SCHEMA_VERSION + 1)
            .unwrap();
        drop(db);

        let message = refusal(&world.run_args(&[command, "plain"]), 3);

        assert!(
            message.contains(&format!("has schema {}", SCHEMA_VERSION + 1)),
            "{message}"
        );
        assert!(
            message.contains(&format!("reads schema {SCHEMA_VERSION}")),
            "{message}"
        );
        assert!(!message.contains("replaced on disk"), "{message}");
        let db = rusqlite::Connection::open(world.db()).unwrap();
        let version: i64 = db
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION + 1);
    }
}
