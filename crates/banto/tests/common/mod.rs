//! What the binary tests of the ledger commands (`list --json`, `archive`,
//! `unarchive`) share: a synthetic world of homes and data directory, and the
//! banto binary run against it. Synthetic data only.

// Each test crate that includes this module uses some of it.
#![allow(dead_code)]

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use banto_core::model::SessionId;

/// A banto with every `BANTO_*` variable dropped. These commands do not read
/// `BANTO_PARENT_DB`, but they do read `BANTO_DATA_DIR` and `BANTO_CONFIG`, and an
/// operator running the tests from a pane or a shell that sets either would point
/// them at a real database.
pub fn isolated_command() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_banto"));
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("BANTO_") {
            cmd.env_remove(key);
        }
    }
    cmd
}

pub struct World {
    _dir: tempfile::TempDir,
    pub claude: PathBuf,
    pub codex: PathBuf,
    /// agy's home (`~/.gemini`). It has no variable, and the home directory the
    /// binary would derive it from is not something a test can move on every
    /// OS, so it is handed over like the other two.
    pub gemini: PathBuf,
    pub data: PathBuf,
}

impl World {
    pub fn new() -> World {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let world = World {
            claude: root.join("claude"),
            codex: root.join("codex"),
            gemini: root.join("gemini"),
            data: root.join("data"),
            _dir: dir,
        };
        std::fs::create_dir_all(world.claude.join("projects").join("proj")).unwrap();
        std::fs::create_dir_all(&world.codex).unwrap();
        std::fs::create_dir_all(&world.data).unwrap();
        world
    }

    pub fn db(&self) -> PathBuf {
        self.data.join("banto.db")
    }

    pub fn session(&self, id: &str, records: &str) {
        let path = self
            .claude
            .join("projects")
            .join("proj")
            .join(format!("{id}.jsonl"));
        std::fs::write(path, records).unwrap();
    }

    /// agy's index with one listable conversation, `id`.
    pub fn agy_conversation(&self, id: &str) {
        let dir = self.gemini.join("antigravity-cli");
        std::fs::create_dir_all(&dir).unwrap();
        let conn = rusqlite::Connection::open(dir.join("conversation_summaries.db")).unwrap();
        conn.execute_batch(&format!(
            "CREATE TABLE conversation_summaries (conversation_id TEXT, title TEXT, \
             preview TEXT, step_count INTEGER, last_modified_time TEXT, workspace_uris TEXT, \
             parent_conversation_id TEXT, nesting_depth INTEGER);
             INSERT INTO conversation_summaries VALUES \
             ('{id}', 'Agy title', 'hi', 3, '2026-12-08 01:02:03.1234567+00:00', '[]', NULL, 0);"
        ))
        .unwrap();
    }

    /// agy's index as a file that is not a database: the product cannot be read.
    pub fn agy_index_unreadable(&self) {
        let dir = self.gemini.join("antigravity-cli");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("conversation_summaries.db"),
            "this is not a database",
        )
        .unwrap();
    }

    /// banto with this world's homes, no config file and no data directory yet.
    /// The homes are the hand-off flags a parent banto passes its children: a
    /// process that finds its own would read the operator's real ones, agy's
    /// included.
    pub fn command(&self) -> Command {
        let mut cmd = isolated_command();
        cmd.arg("--parent-no-config")
            .arg("--claude-home")
            .arg(&self.claude)
            .arg("--codex-home")
            .arg(&self.codex)
            .arg("--gemini-home")
            .arg(&self.gemini);
        cmd
    }

    fn at_data_dir(&self) -> Command {
        let mut cmd = self.command();
        cmd.arg("--data-dir").arg(&self.data);
        cmd
    }

    /// `banto --data-dir <data> <args>`.
    pub fn run_args(&self, args: &[&str]) -> Output {
        self.at_data_dir().args(args).output().unwrap()
    }

    /// The same, with `input` on standard input.
    pub fn run_with_stdin(&self, args: &[&str], input: &str) -> Output {
        let mut child = self
            .at_data_dir()
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }

    pub fn run(&self) -> Output {
        self.run_args(&["list", "--json"])
    }
}

pub fn sid(id: &str) -> SessionId {
    SessionId(id.to_string())
}

pub fn title(text: &str) -> String {
    format!("{{\"type\":\"custom-title\",\"customTitle\":\"{text}\"}}\n")
}

pub fn stdout_json(output: &Output) -> serde_json::Value {
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

/// The standard error of a run that must have refused with `code` and printed
/// nothing to the standard output.
pub fn refusal(output: &Output, code: i32) -> String {
    assert_eq!(
        output.status.code(),
        Some(code),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "a refusal prints nothing to stdout"
    );
    String::from_utf8(output.stderr.clone()).unwrap()
}

/// A directory whose name holds every character a shell treats as its own: a
/// space, `$`, a backtick and both quotes. What a pane's variable must carry
/// intact to `sh` is a path like this one; a script run from it and an
/// executable inside it are what the process tests of the `sh` shape use.
#[cfg(unix)]
pub fn awkward_dir(parent: &std::path::Path) -> PathBuf {
    let dir = parent.join("a b $HOME `x` 'y' \"z\"");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A file with `body` and the execute bit.
#[cfg(unix)]
pub fn executable(path: &std::path::Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, body).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// Every `BANTO_*` variable of the operator's own environment dropped from `cmd`.
#[cfg(unix)]
pub fn without_banto_variables(cmd: &mut Command) {
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("BANTO_") {
            cmd.env_remove(key);
        }
    }
}
