//! What the binary tests of the ledger commands (`list --json`, `archive`,
//! `unarchive`) share: a synthetic world of homes, config and data directory, and
//! the banto binary run against it. Synthetic data only.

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
    pub data: PathBuf,
    pub config: PathBuf,
}

impl World {
    pub fn new() -> World {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let world = World {
            claude: root.join("claude"),
            codex: root.join("codex"),
            data: root.join("data"),
            config: root.join("config.toml"),
            _dir: dir,
        };
        std::fs::create_dir_all(world.claude.join("projects").join("proj")).unwrap();
        std::fs::create_dir_all(&world.codex).unwrap();
        std::fs::create_dir_all(&world.data).unwrap();
        std::fs::write(&world.config, "").unwrap();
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

    /// banto with this world's config and homes, and no data directory yet.
    pub fn command(&self) -> Command {
        let mut cmd = isolated_command();
        cmd.arg("--config")
            .arg(&self.config)
            .env("CLAUDE_CONFIG_DIR", &self.claude)
            .env("CODEX_HOME", &self.codex);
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
