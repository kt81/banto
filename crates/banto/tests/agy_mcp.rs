//! agy's MCP server (`_agy_mcp`) is the same server as `_mcp`, started a different
//! way: agy runs the command it was registered with once, which can carry no
//! argument, so the member's identity and the parent's answers come in the
//! environment. These tests run the real binary both ways over the same
//! synthetic database and compare what each says, so a wiring that reached the
//! wrong database, member or role would show. Synthetic data only.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use banto_core::model::BrigadeRole;
use serde_json::{Value, json};

mod common;
use common::isolated_command;

/// A database with one brigade of a Director and a Worker, in a temp dir with the
/// three agent homes and the data directory beside it.
struct World {
    _dir: tempfile::TempDir,
    db: PathBuf,
    data: PathBuf,
    claude: PathBuf,
    codex: PathBuf,
    gemini: PathBuf,
    brigade: i64,
}

impl World {
    fn new() -> World {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let db = root.join("data").join("banto.db");
        std::fs::create_dir_all(root.join("data")).unwrap();
        for home in ["claude", "codex", "gemini"] {
            std::fs::create_dir_all(root.join(home)).unwrap();
        }
        let mut store = banto_io::store::Store::open(&db).unwrap();
        let brigade = store.create_brigade("synthetic-agy-wiring").unwrap();
        store
            .add_brigade_member(brigade, "director", BrigadeRole::Director, None)
            .unwrap();
        store
            .add_brigade_member(brigade, "worker-1", BrigadeRole::Worker, None)
            .unwrap();
        drop(store);
        World {
            data: root.join("data"),
            claude: root.join("claude"),
            codex: root.join("codex"),
            gemini: root.join("gemini"),
            db,
            brigade,
            _dir: dir,
        }
    }

    /// What `banto _mcp` is given by a Claude pane: the hand-off as flags and the
    /// member on the command line.
    fn mcp(&self, member: &str) -> Command {
        let mut cmd = isolated_command();
        cmd.arg("--parent-no-config")
            .arg("--db-path")
            .arg(&self.db)
            .arg("--data-dir")
            .arg(&self.data)
            .arg("--claude-home")
            .arg(&self.claude)
            .arg("--codex-home")
            .arg(&self.codex)
            .arg("--gemini-home")
            .arg(&self.gemini)
            .arg("_mcp")
            .arg("--brigade")
            .arg(self.brigade.to_string())
            .arg("--member")
            .arg(member);
        cmd
    }

    /// What `banto _agy_mcp` is given by an agy pane: no argument at all, the same
    /// answers as the variables `Resolved::child_env` writes, and the member as the
    /// variables `brigade_env` sets.
    fn agy_mcp(&self, member: &str, role: &str) -> Command {
        let mut cmd = isolated_command();
        cmd.arg("_agy_mcp")
            .env("BANTO_PARENT_NO_CONFIG", "1")
            .env("BANTO_PARENT_DB", &self.db)
            .env("BANTO_PARENT_DATA_DIR", &self.data)
            .env("BANTO_PARENT_CLAUDE_HOME", &self.claude)
            .env("BANTO_PARENT_CODEX_HOME", &self.codex)
            .env("BANTO_PARENT_GEMINI_HOME", &self.gemini)
            .env("BANTO_BRIGADE", self.brigade.to_string())
            .env("BANTO_MEMBER", member)
            .env("BANTO_ROLE", role);
        cmd
    }
}

/// Sends the handshake, the tool list and a `brigade_status` call, and returns
/// the three answers.
fn ask(mut cmd: Command) -> Vec<Value> {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let requests = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call",
               "params":{"name":"brigade_status","arguments":{}}}),
    ];
    let mut stdin = child.stdin.take().unwrap();
    for request in requests {
        writeln!(stdin, "{request}").unwrap();
    }
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap_or_else(|_| panic!("not JSON: {line:?}")))
        .collect()
}

fn status_text(answers: &[Value]) -> String {
    answers[2]["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_else(|| panic!("no text in {:?}", answers[2]))
        .to_string()
}

#[test]
fn an_agy_mcp_server_serves_the_same_member_of_the_same_database_as_mcp_does() {
    let world = World::new();
    for (member, role, label) in [
        ("director", "director", "Director"),
        ("worker-1", "worker", "Worker"),
    ] {
        let through_flags = ask(world.mcp(member));
        let through_env = ask(world.agy_mcp(member, role));
        assert_eq!(through_flags.len(), 3, "{member}");
        assert_eq!(through_env.len(), 3, "{member}");
        // The same tools.
        assert_eq!(through_env[1], through_flags[1], "{member}");
        // The same member, found in the same database: the identity came from the
        // environment, and the answer says who it is.
        let text = status_text(&through_env);
        assert!(
            text.contains(&format!(
                "You are {member} ({label}) in banto brigade {}",
                world.brigade
            )),
            "{member}: {text}"
        );
        assert_eq!(text, status_text(&through_flags), "{member}");
    }
}

#[test]
fn an_agy_mcp_server_without_its_member_in_the_environment_is_in_no_brigade() {
    let world = World::new();
    let mut cmd = world.agy_mcp("director", "director");
    cmd.env_remove("BANTO_BRIGADE").env_remove("BANTO_MEMBER");
    let text = status_text(&ask(cmd));
    assert!(!text.contains("You are director"), "{text}");
}
