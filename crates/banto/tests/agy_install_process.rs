//! `banto agy check` / `install` / `uninstall` as the real binary runs them, and the
//! processes that must never write in agy's home. The logic of the three commands
//! is tested in the crate against a fake agy; what only the binary shows is here:
//! how the flags reach it, what it does without an agy, and that nothing but
//! `install` and `uninstall` writes under `~/.gemini`. Synthetic data only, and no
//! real agy is run.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use banto_core::agy_hook::AgyShell;

mod common;
use common::isolated_command;

/// The shell banto runs agy's commands with on this OS, as the binary decides it:
/// `cmd` on Windows, `sh` on macOS and Linux, none elsewhere, where nothing is
/// looked at.
fn shell_here() -> Option<AgyShell> {
    if cfg!(windows) {
        Some(AgyShell::Cmd)
    } else if cfg!(any(target_os = "macos", target_os = "linux")) {
        Some(AgyShell::Sh)
    } else {
        None
    }
}

struct Home {
    _dir: tempfile::TempDir,
    root: PathBuf,
    gemini: PathBuf,
    config: PathBuf,
}

impl Home {
    /// A `~/.gemini` as agy leaves one, and a config that says where agy is not.
    fn new() -> Home {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let gemini = root.join("gemini");
        for (relative, content) in [
            ("config/mcp_config.json", ""),
            ("config/settings.json", "{\"synthetic\": true}\n"),
            ("antigravity-cli/conversation_summaries.db", "synthetic"),
            ("antigravity-cli/mcp/other/tools.json", "{}"),
        ] {
            let path = gemini.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        }
        for home in ["claude", "codex", "data"] {
            std::fs::create_dir_all(root.join(home)).unwrap();
        }
        let no_agy = root.join("no-such-agy").join("agy.exe");
        let config = root.join("config.toml");
        std::fs::write(
            &config,
            format!(
                "[agent_binaries]\nagy = \"{}\"\n",
                no_agy.to_string_lossy().replace('\\', "/")
            ),
        )
        .unwrap();
        Home {
            _dir: dir,
            root,
            gemini,
            config,
        }
    }

    /// `banto <args>` with every home and the config handed over, as a parent banto
    /// hands them to its children, so that nothing of the machine's own is read.
    fn banto(&self, args: &[&str]) -> Command {
        let mut cmd = isolated_command();
        // The homes are the hand-off flags of a child, which banto accepts only
        // beside `--parent-config`: no command of the operator's can move them.
        cmd.arg("--parent-config")
            .arg(&self.config)
            .arg("--claude-home")
            .arg(self.root.join("claude"))
            .arg("--codex-home")
            .arg(self.root.join("codex"))
            .arg("--gemini-home")
            .arg(&self.gemini)
            .arg("--data-dir")
            .arg(self.root.join("data"))
            .args(args);
        cmd
    }

    /// Every file under agy's home, with its bytes.
    fn snapshot(&self) -> BTreeMap<String, Vec<u8>> {
        fn walk(dir: &Path, root: &Path, into: &mut BTreeMap<String, Vec<u8>>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                let name = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                if path.is_dir() {
                    into.insert(format!("{name}/"), Vec::new());
                    walk(&path, root, into);
                } else {
                    into.insert(name, std::fs::read(&path).unwrap());
                }
            }
        }
        let mut all = BTreeMap::new();
        walk(&self.gemini, &self.gemini, &mut all);
        all
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

#[test]
fn check_says_what_is_missing_exits_nonzero_and_writes_nothing() {
    let home = Home::new();
    let before = home.snapshot();
    let output = home.banto(&["agy", "check"]).output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    if shell_here().is_some() {
        let said = text(&output.stdout);
        assert!(said.contains("agy:          not found"), "{said}");
        assert!(said.contains("no MCP server named banto"), "{said}");
        assert!(said.contains("banto's plugin is not installed"), "{said}");
        assert!(said.contains("Not ready:"), "{said}");
    } else {
        // Nothing is looked at where banto does not start agy members.
        assert!(text(&output.stderr).contains("Windows, macOS and Linux only"));
    }
    assert_eq!(home.snapshot(), before);
}

#[test]
fn install_with_no_agy_changes_nothing_and_says_why() {
    let home = Home::new();
    let before = home.snapshot();
    let output = home.banto(&["agy", "install"]).output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(text(&output.stdout), "");
    let said = text(&output.stderr);
    if shell_here().is_some() {
        assert!(said.contains("no agy executable was found"), "{said}");
        assert!(said.contains("Nothing was changed."), "{said}");
    } else {
        assert!(said.contains("Windows, macOS and Linux only"), "{said}");
    }
    assert_eq!(home.snapshot(), before);
}

#[test]
fn uninstall_of_what_was_never_installed_needs_no_agy_and_changes_nothing() {
    let home = Home::new();
    let before = home.snapshot();
    let output = home.banto(&["agy", "uninstall"]).output().unwrap();
    if shell_here().is_some() {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert!(text(&output.stdout).contains("Nothing to remove."));
    } else {
        assert_eq!(output.status.code(), Some(1));
    }
    assert_eq!(home.snapshot(), before);
}

#[test]
fn banto_with_no_agy_subcommand_asks_for_one() {
    let home = Home::new();
    let output = home.banto(&["agy"]).output().unwrap();
    assert!(!output.status.success());
    let said = text(&output.stderr);
    for word in ["install", "uninstall", "check"] {
        assert!(said.contains(word), "{said}");
    }
}

/// The hook and the MCP server agy starts, run the way a pane's agy would start
/// them, over a home that has banto installed. Neither may write anything under
/// it: `AGENTS.md` allows that to `banto agy install` and `uninstall` only.
#[test]
fn the_processes_agy_starts_write_nothing_in_agys_home() {
    let home = Home::new();
    // As much of an install as the files go: the plugin and an entry in the shape
    // agy writes for it.
    // The shell of this OS, or the Windows one where banto starts no agy: the
    // processes below do not depend on it, and the files only have to be there.
    let shell = shell_here().unwrap_or(AgyShell::Cmd);
    banto_io::agy_install::write_plugin(&banto_io::agy_install::Layout::new(&home.gemini), shell)
        .unwrap();
    let entry = serde_json::json!({"mcpServers": {"banto": {
        "args": banto_core::agy_install::mcp_args_for(shell),
        "command": banto_core::agy_install::mcp_command(shell),
        "disabled": false}}});
    std::fs::write(
        home.gemini.join("config").join("mcp_config.json"),
        entry.to_string(),
    )
    .unwrap();
    let before = home.snapshot();

    let mut hook = home.banto(&["_agy_hook"]);
    hook.env("BANTO_PARENT_GEMINI_HOME", &home.gemini)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    let mut child = hook.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(br#"{"hookEventName":"PreInvocation","conversationId":"synthetic-1"}"#)
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(text(&output.stdout).trim(), "{}");
    assert_eq!(home.snapshot(), before, "_agy_hook wrote in agy's home");

    let mut mcp = home.banto(&["_agy_mcp"]);
    mcp.env("BANTO_PARENT_GEMINI_HOME", &home.gemini)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    mcp.status().unwrap();
    assert_eq!(home.snapshot(), before, "_agy_mcp wrote in agy's home");

    home.banto(&["agy", "check"]).output().unwrap();
    assert_eq!(home.snapshot(), before, "check wrote in agy's home");
}

/// The registration's `/bin/sh -c <script>` itself, started as agy starts a
/// registered MCP server: the command directly, with no shell between. Under
/// `cfg(unix)` so that the script is held to POSIX `sh` on every runner.
#[cfg(unix)]
mod mcp_sh {
    use super::*;
    use banto_core::agy_hook::ENV_AGY_MCP;
    use banto_core::agy_install::{mcp_args_for, mcp_command};
    use common::{awkward_dir, without_banto_variables};

    fn registered(variable: Option<&Path>, dir: &Path) -> Command {
        // What `mcp_config.json` holds, read back as agy would run it.
        let mut cmd = Command::new(mcp_command(AgyShell::Sh));
        cmd.args(mcp_args_for(AgyShell::Sh)).current_dir(dir);
        without_banto_variables(&mut cmd);
        if let Some(variable) = variable {
            cmd.env(ENV_AGY_MCP, variable);
        }
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        cmd
    }

    #[test]
    fn with_no_variable_it_ends_at_once_cleanly_and_says_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let output = registered(None, dir.path()).output().unwrap();
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert!(output.stdout.is_empty() && output.stderr.is_empty());
        let output = registered(Some(Path::new("")), dir.path())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert!(output.stdout.is_empty() && output.stderr.is_empty());
    }

    #[test]
    fn with_the_variable_it_becomes_that_executable_with_the_subcommand() {
        let dir = tempfile::tempdir().unwrap();
        let stub = awkward_dir(dir.path()).join("banto stub");
        // A fork in another test can inherit a freshly written executable's open
        // descriptor and make exec fail with ETXTBSY, even after this test closes it.
        // A symlink to the system shell keeps the awkward path without writing it.
        std::os::unix::fs::symlink("/bin/sh", &stub).unwrap();
        std::fs::write(
            dir.path().join("_agy_mcp"),
            "printf '%s|%s|%s' \"$$\" \"$#\" \"$0\"\n",
        )
        .unwrap();
        let child = registered(Some(&stub), dir.path()).spawn().unwrap();
        let pid = child.id();
        let output = child.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        // The shell consumes the subcommand as its script name: $0 proves which
        // argument it received, and $# proves there were no further arguments.
        assert_eq!(text(&output.stdout), format!("{pid}|0|_agy_mcp"));
        assert!(output.stderr.is_empty());
    }

    #[test]
    fn a_variable_that_cannot_be_run_ends_the_server_and_runs_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let gone = dir.path().join("banto-is-gone");
        let output = registered(Some(&gone), dir.path()).output().unwrap();
        assert!(!output.status.success(), "{output:?}");
        assert!(output.stdout.is_empty());
    }
}
