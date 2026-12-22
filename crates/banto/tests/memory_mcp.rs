//! The shared memory through the real binary: a standalone pane's server, which
//! must run with no database, and a brigade member's. Synthetic data only.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use banto_core::model::BrigadeRole;
use serde_json::{Value, json};

mod common;
use common::isolated_command;

const PROJECT: &str = "01ARZ3NDEKTSV4RRFFQ69G5FAV";

/// Empty agent homes and an empty data directory in a temp dir.
struct World {
    dir: tempfile::TempDir,
}

impl World {
    fn new() -> World {
        let dir = tempfile::tempdir().unwrap();
        for name in ["data", "claude", "codex", "gemini"] {
            std::fs::create_dir_all(dir.path().join(name)).unwrap();
        }
        World { dir }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// The hand-off a parent makes to a server of either kind, less the database.
    fn mcp(&self) -> Command {
        let mut cmd = isolated_command();
        cmd.arg("--parent-no-config")
            .arg("--data-dir")
            .arg(self.path("data"))
            .arg("--claude-home")
            .arg(self.path("claude"))
            .arg("--codex-home")
            .arg(self.path("codex"))
            .arg("--gemini-home")
            .arg(self.path("gemini"))
            .arg("_mcp");
        cmd
    }

    /// The same for agy, whose server takes no argument.
    fn agy_mcp(&self) -> Command {
        let mut cmd = isolated_command();
        cmd.arg("_agy_mcp")
            .env("BANTO_PARENT_NO_CONFIG", "1")
            .env("BANTO_PARENT_DATA_DIR", self.path("data"))
            .env("BANTO_PARENT_CLAUDE_HOME", self.path("claude"))
            .env("BANTO_PARENT_CODEX_HOME", self.path("codex"))
            .env("BANTO_PARENT_GEMINI_HOME", self.path("gemini"))
            .env("BANTO_MEMORY_PROJECT_ID", PROJECT);
        cmd
    }
}

/// Sends the handshake, the tool list and then each call; returns the answers'
/// results in that order.
fn ask(mut cmd: Command, calls: &[(&str, Value)]) -> Vec<Value> {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut requests = vec![
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
    ];
    for (name, arguments) in calls {
        requests.push(json!({"jsonrpc":"2.0","id":3,"method":"tools/call",
            "params":{"name":name,"arguments":arguments}}));
    }
    let mut stdin = child.stdin.take().unwrap();
    for request in &requests {
        writeln!(stdin, "{request}").unwrap();
    }
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let answers: Vec<Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| {
            let answer: Value =
                serde_json::from_str(line).unwrap_or_else(|_| panic!("not JSON: {line:?}"));
            answer["result"].clone()
        })
        .collect();
    assert_eq!(answers.len(), requests.len());
    answers
}

fn tools(answers: &[Value]) -> usize {
    answers[1]["tools"].as_array().unwrap().len()
}

fn text(result: &Value) -> &str {
    result["content"][0]["text"].as_str().unwrap()
}

fn refused(result: &Value) -> bool {
    result["isError"].as_bool().unwrap()
}

fn save() -> (&'static str, Value) {
    (
        "memory_save",
        json!({"title":"Synthetic","description":"Synthetic","content":"Synthetic."}),
    )
}

fn databases_under(dir: &Path) -> bool {
    dir.join("data").join("banto.db").exists()
}

#[test]
fn a_standalone_server_saves_and_lists_with_no_database() {
    let world = World::new();
    let mut claude = world.mcp();
    claude.arg("--project-id").arg(PROJECT);
    for (cmd, listed) in [(claude, 5), (world.agy_mcp(), 23)] {
        let answers = ask(
            cmd,
            &[
                save(),
                ("memory_list", json!({})),
                ("brigade_status", json!({})),
            ],
        );
        assert!(answers[0]["instructions"].is_string());
        assert_eq!(tools(&answers), listed);
        assert!(!refused(&answers[2]), "{}", text(&answers[2]));
        assert!(
            text(&answers[3]).contains("Synthetic"),
            "{}",
            text(&answers[3])
        );
        assert!(refused(&answers[4]));
        assert!(text(&answers[4]).contains("in no brigade"));
    }
    assert!(!databases_under(world.dir.path()));
    let saved = std::fs::read_dir(
        world
            .path("data")
            .join("memories")
            .join("projects")
            .join(PROJECT),
    )
    .unwrap()
    .filter(|entry| entry.as_ref().unwrap().path().extension() == Some("md".as_ref()))
    .count();
    assert_eq!(saved, 2);
}

#[test]
fn a_standalone_server_with_an_id_that_is_no_file_name_refuses_and_writes_nothing() {
    let world = World::new();
    let mut claude = world.mcp();
    claude.arg("--project-id").arg("../escape");
    let mut agy = world.agy_mcp();
    agy.env("BANTO_MEMORY_PROJECT_ID", "../escape");
    for (cmd, listed) in [(claude, 5), (agy, 23)] {
        let answers = ask(cmd, &[save()]);
        assert_eq!(tools(&answers), listed);
        assert!(refused(&answers[2]), "{}", text(&answers[2]));
        assert!(text(&answers[2]).contains("shared memory is not available"));
    }
    assert!(!world.path("data").join("memories").exists());
}

#[test]
fn a_standalone_server_keeps_its_data_directory_out_of_the_agents_homes() {
    let world = World::new();
    let inside = world.path("claude").join("banto-data");
    let mut claude = isolated_command();
    claude
        .arg("--parent-no-config")
        .arg("--data-dir")
        .arg(&inside)
        .arg("--claude-home")
        .arg(world.path("claude"))
        .args(["_mcp", "--project-id", PROJECT]);
    let mut agy = world.agy_mcp();
    agy.env("BANTO_PARENT_DATA_DIR", &inside);
    // No server at all, as for any `_mcp`: it refuses to start.
    for mut cmd in [claude, agy] {
        let output = cmd.stdin(Stdio::null()).output().unwrap();
        assert!(!output.status.success());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("inside the Claude home"), "{stderr}");
    }
    assert!(!inside.exists());
}

/// Unix only: the home directory is moved by `HOME`, which Windows does not ask.
#[cfg(unix)]
#[test]
fn a_standalone_server_that_was_handed_no_home_still_keeps_out_of_the_default_ones() {
    let world = World::new();
    let user = world.path("user");
    for (dot, label) in [
        (".claude", "Claude home"),
        (".codex", "Codex home"),
        (".gemini", "Gemini home"),
    ] {
        std::fs::create_dir_all(user.join(dot)).unwrap();
        let inside = user.join(dot).join("banto-data");
        let mut claude = isolated_command();
        claude
            .arg("--parent-no-config")
            .arg("--data-dir")
            .arg(&inside)
            .args(["_mcp", "--project-id", PROJECT]);
        let mut agy = isolated_command();
        agy.arg("_agy_mcp")
            .env("BANTO_PARENT_NO_CONFIG", "1")
            .env("BANTO_PARENT_DATA_DIR", &inside)
            .env("BANTO_MEMORY_PROJECT_ID", PROJECT);
        for mut cmd in [claude, agy] {
            // A home moved by its variable leaves the default one still guarded.
            cmd.env("HOME", &user)
                .env("CLAUDE_CONFIG_DIR", world.path("claude"))
                .env("CODEX_HOME", world.path("codex"))
                .stdin(Stdio::null());
            let output = cmd.output().unwrap();
            assert!(!output.status.success(), "{dot}");
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(stderr.contains(label), "{stderr}");
        }
        assert!(!inside.exists());
    }
}

/// A member variable agy's server cannot read is still a member's: with no
/// membership to be found it is refused the memory, not given the standalone
/// pane's.
#[cfg(unix)]
#[test]
fn an_agy_server_with_an_unreadable_member_variable_is_not_a_standalone_one() {
    use std::os::unix::ffi::OsStrExt;
    let world = World::new();
    let mut agy = world.agy_mcp();
    agy.env("BANTO_BRIGADE", std::ffi::OsStr::from_bytes(&[0xff]))
        .env("BANTO_PARENT_DB", world.path("data").join("banto.db"));
    let answers = ask(agy, &[save()]);
    assert!(refused(&answers[2]), "{}", text(&answers[2]));
    assert!(!world.path("data").join("memories").exists());
}

#[test]
fn a_brigade_director_writes_the_memory_and_a_worker_only_reads_it() {
    let world = World::new();
    let db = world.path("data").join("banto.db");
    let mut store = banto_io::store::Store::open(&db).unwrap();
    let brigade = store.create_brigade("synthetic-memory").unwrap();
    for (member, role) in [
        ("director", BrigadeRole::Director),
        ("worker-1", BrigadeRole::Worker),
    ] {
        store
            .add_brigade_member(brigade, member, role, None)
            .unwrap();
    }
    drop(store);
    let member = |token: &str| {
        let mut cmd = world.mcp();
        cmd.arg("--brigade")
            .arg(brigade.to_string())
            .arg("--member")
            .arg(token)
            .arg("--project-id")
            .arg(PROJECT);
        // `--db-path` is a global flag, taken after the subcommand too.
        cmd.arg("--db-path").arg(&db);
        cmd
    };

    let director = ask(member("director"), &[save()]);
    assert_eq!(tools(&director), 23);
    assert!(!refused(&director[2]), "{}", text(&director[2]));

    let worker = ask(member("worker-1"), &[save(), ("memory_list", json!({}))]);
    assert_eq!(tools(&worker), 21);
    assert!(refused(&worker[2]), "{}", text(&worker[2]));
    assert!(!refused(&worker[3]), "{}", text(&worker[3]));
    assert!(text(&worker[3]).contains("Synthetic"));

    // Named like a member, and in no brigade: not a standalone pane.
    let gone = ask(member("worker-9"), &[("memory_list", json!({}))]);
    assert_eq!(tools(&gone), 18);
    assert!(refused(&gone[2]), "{}", text(&gone[2]));
}

/// A brigade of a Director and a Worker in `world`'s database, and `_agy_mcp` as
/// the Director's pane is given it: no project of its own.
fn agy_director(world: &World) -> Command {
    let db = world.path("data").join("banto.db");
    let mut store = banto_io::store::Store::open(&db).unwrap();
    let brigade = store.create_brigade("synthetic-memory-off").unwrap();
    store
        .add_brigade_member(brigade, "director", BrigadeRole::Director, None)
        .unwrap();
    drop(store);
    let mut agy = world.agy_mcp();
    agy.env_remove("BANTO_MEMORY_PROJECT_ID")
        .env("BANTO_PARENT_DB", &db)
        .env("BANTO_BRIGADE", brigade.to_string())
        .env("BANTO_MEMBER", "director")
        .env("BANTO_ROLE", "director");
    agy
}

/// Points the server at a database that is not there, which it serves as a
/// refusal.
fn refusing(world: &World, mut cmd: Command) -> Command {
    cmd.env(
        "BANTO_PARENT_DB",
        world.path("data").join("no-such-banto.db"),
    );
    cmd
}

#[test]
fn an_agy_member_server_lists_no_memory_where_it_is_off() {
    for refuses in [false, true] {
        let world = World::new();
        let mut cmd = agy_director(&world);
        if refuses {
            cmd = refusing(&world, cmd);
        }
        let answers = ask(cmd, &[("memory_list", json!({}))]);
        assert!(answers[0]["instructions"].is_null(), "{}", answers[0]);
        assert_eq!(tools(&answers), 18, "refuses: {refuses}");
        assert!(refused(&answers[2]), "{}", text(&answers[2]));
        assert_eq!(text(&answers[2]).contains("no-such-banto.db"), refuses);
        assert!(!world.path("data").join("memories").exists());
    }
}

#[test]
fn an_agy_member_server_lists_the_memory_where_it_is_on_whatever_the_directory_has() {
    for refuses in [false, true] {
        let world = World::new();
        let mut cmd = agy_director(&world);
        cmd.env("BANTO_MEMORY_ENABLED", "1");
        if refuses {
            cmd = refusing(&world, cmd);
        }
        let answers = ask(cmd, &[("memory_list", json!({}))]);
        assert!(
            answers[0]["instructions"]
                .as_str()
                .is_some_and(|told| told.contains("memory_search")),
            "{}",
            answers[0]
        );
        assert_eq!(tools(&answers), 23, "refuses: {refuses}");
        assert!(refused(&answers[2]), "{}", text(&answers[2]));
        let why = if refuses {
            "no-such-banto.db"
        } else {
            "disabled in config, or its directory has none"
        };
        assert!(text(&answers[2]).contains(why), "{}", text(&answers[2]));
        assert!(!world.path("data").join("memories").exists());
    }
}
