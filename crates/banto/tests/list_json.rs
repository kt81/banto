//! `banto list --json` through the real binary, on synthetic homes and a
//! synthetic database only.

mod common;
// The end-to-end scenarios' world, tested here because `cargo test --workspace`
// runs this target and does not build theirs (`e2e/env_tests.rs`).
#[path = "e2e/env.rs"]
mod e2e_env;
#[path = "e2e/env_tests.rs"]
mod e2e_env_tests;

use std::collections::BTreeSet;
use std::path::PathBuf;

use banto_core::model::{AgentKind, BrigadeRole};
use banto_io::store::{SCHEMA_VERSION, Store};

use common::{World, refusal, sid, stdout_json, title};

#[test]
fn it_lists_what_the_ui_shows_with_everything_revealed() {
    let world = World::new();
    world.session("plain", &title("Plain"));
    world.session("by-agent", "{\"type\":\"agent-setting\"}\n");
    world.session("archived", &title("Archived"));
    world.session("worker", &title("Worker"));
    world.session("director", &title("Director"));
    world.session("grouped", &title("Grouped"));
    let mut store = Store::open(&world.db()).unwrap();
    store.archive_session(&sid("archived")).unwrap();
    store.pin(&sid("plain")).unwrap();
    let group = store.create_group("work").unwrap();
    store.add_group_member(group, &sid("grouped")).unwrap();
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
    drop(store);

    let json = stdout_json(&world.run());

    assert_eq!(
        json["db_path"].as_str().map(PathBuf::from).unwrap(),
        world.db()
    );
    let sessions = json["sessions"].as_array().unwrap();
    let ids: BTreeSet<&str> = sessions.iter().map(|s| s["id"].as_str().unwrap()).collect();
    assert_eq!(
        ids,
        BTreeSet::from(["plain", "by-agent", "archived", "director", "grouped"]),
        "the Worker's session is a brigade member's and is never listed"
    );
    let by_id = |id: &str| sessions.iter().find(|s| s["id"] == id).unwrap();
    assert_eq!(by_id("archived")["archived"], true);
    assert_eq!(by_id("plain")["archived"], false);
    assert_eq!(by_id("by-agent")["spawned"], true);
    assert_eq!(by_id("plain")["pinned"], true);
    assert_eq!(by_id("plain")["title"], "Plain");
    assert_eq!(by_id("grouped")["group"], "work");
    assert_eq!(by_id("director")["role"], "director");
    assert_eq!(by_id("plain")["agent"], "claude");
    assert!(by_id("plain")["role"].is_null());
    for session in sessions {
        let keys: BTreeSet<&str> = session
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            keys,
            BTreeSet::from([
                "id", "agent", "cwd", "archived", "spawned", "title", "activity", "mtime",
                "pinned", "group", "role"
            ])
        );
    }
}

#[test]
fn a_session_without_a_title_reads_null() {
    let world = World::new();
    world.session("bare", "{\"type\":\"summary\"}\n");
    Store::open(&world.db()).unwrap();

    let json = stdout_json(&world.run());

    assert!(json["sessions"][0]["title"].is_null());
}

#[test]
fn a_missing_database_is_refused_and_not_created() {
    let world = World::new();

    let message = refusal(&world.run(), 3);

    assert!(message.contains("no banto database"), "{message}");
    assert!(
        message.contains(&world.db().display().to_string()),
        "{message}"
    );
    assert!(!world.db().exists());
    assert!(!message.contains("replaced on disk"));
    assert!(!message.contains("--db-path"));
}

#[test]
fn a_database_at_another_schema_is_refused_with_both_schemas() {
    let world = World::new();
    let db = rusqlite::Connection::open(world.db()).unwrap();
    db.pragma_update(None, "user_version", SCHEMA_VERSION + 1)
        .unwrap();
    drop(db);

    let message = refusal(&world.run(), 3);

    assert!(
        message.contains(&format!("has schema {}", SCHEMA_VERSION + 1)),
        "{message}"
    );
    assert!(
        message.contains(&format!("reads schema {SCHEMA_VERSION}")),
        "{message}"
    );
    assert!(!message.contains("replaced on disk"));
    // Untouched: the version is still the one it was given.
    let db = rusqlite::Connection::open(world.db()).unwrap();
    let version: i64 = db
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, SCHEMA_VERSION + 1);
}

#[test]
fn a_store_that_cannot_be_read_fails_instead_of_listing_without_it() {
    let world = World::new();
    world.session("plain", &title("Plain"));
    Store::open(&world.db()).unwrap();
    // The right schema number and a table gone: the kind of read the UI forgives
    // with an empty default.
    let db = rusqlite::Connection::open(world.db()).unwrap();
    db.execute_batch("DROP TABLE archived").unwrap();
    drop(db);

    let output = world.run();

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(!output.stderr.is_empty());
}

/// Where agy is listed at all (Windows, macOS and Linux): a conversation of its index
/// is a row with the agent `agy`. Elsewhere the same index is not read.
#[test]
fn an_agy_conversation_is_listed_where_agy_is_listed_and_nowhere_else() {
    let world = World::new();
    world.session("plain", &title("Plain"));
    world.agy_conversation("agy-1");
    drop(Store::open(&world.db()).unwrap());

    let json = stdout_json(&world.run());

    let ids: BTreeSet<&str> = json["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap())
        .collect();
    if banto_io::agy_presence::READABLE_HERE {
        assert_eq!(ids, BTreeSet::from(["plain", "agy-1"]));
        let agy = json["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == "agy-1")
            .unwrap();
        assert_eq!(agy["agent"], "agy");
        assert_eq!(agy["title"], "Agy title");
    } else {
        assert_eq!(ids, BTreeSet::from(["plain"]));
    }
}

/// A product that cannot be read leaves the others whole, says why on standard
/// error and exits 5. Where agy is not listed its index is never opened, so the
/// same file is no failure.
#[test]
fn an_unreadable_agy_gives_the_readable_rows_the_reason_on_stderr_and_exit_5() {
    let world = World::new();
    world.session("plain", &title("Plain"));
    world.agy_index_unreadable();
    drop(Store::open(&world.db()).unwrap());

    let output = world.run();

    if banto_io::agy_presence::READABLE_HERE {
        assert_eq!(output.status.code(), Some(5), "{output:?}");
        let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(json["sessions"].as_array().unwrap().len(), 1);
        assert_eq!(json["sessions"][0]["id"], "plain");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(
            stderr.starts_with("banto list --json: agy: sessions could not be read"),
            "{stderr}"
        );
        assert_eq!(stderr.trim_end().lines().count(), 1, "{stderr}");
    } else {
        assert!(output.status.success(), "{output:?}");
        assert!(output.stderr.is_empty());
    }
}

/// `banto list` answers an unreadable product the way `list --json` does.
#[test]
fn the_plain_list_answers_an_unreadable_agy_the_same_way() {
    let world = World::new();
    world.session("plain", &title("Plain"));
    world.agy_index_unreadable();

    let output = world.run_args(&["list"]);

    let stdout = String::from_utf8(output.stdout.clone()).unwrap();
    assert!(stdout.contains("plain"), "{stdout}");
    if banto_io::agy_presence::READABLE_HERE {
        assert_eq!(output.status.code(), Some(5), "{output:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(
            stderr.starts_with("banto list: agy: sessions could not be read"),
            "{stderr}"
        );
    } else {
        assert!(output.status.success(), "{output:?}");
    }
}

#[test]
fn a_database_inside_an_agent_home_is_refused_like_everywhere_else() {
    let world = World::new();
    let inside = world.claude.join("banto.db");

    let output = world
        .command()
        .arg("--db-path")
        .arg(&inside)
        .args(["list", "--json"])
        .output()
        .unwrap();

    let message = refusal(&output, 1);
    assert!(message.contains("never writes inside an agent's home"));
    assert!(!inside.exists());
}
