//! The real Claude Code in a scenario's world, talking to the stub: what its
//! home and the world's environment need before it starts without a question
//! (measured on Windows with 2.1.352 and 2.1.353), and a session made by one
//! turn of it, for a scenario to open or form a brigade from.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use banto_core::model::SessionId;
use serde_json::json;

use crate::env::Sandbox;
use crate::real_agents::{find_executable, skip_or_fail};
use crate::stub::Stub;

/// How long one scripted turn of `claude -p` may take. Far above the seconds
/// it does take, and above the ten seconds below which a Claude must not be
/// killed (`driver::YOUNG`).
const TURN_LIMIT: Duration = Duration::from_secs(120);

/// The Claude executable on this process's `PATH`, or `None` after saying it
/// is skipped (a failure where `BANTO_E2E_REQUIRE` names it).
pub fn find() -> Option<PathBuf> {
    let found = find_executable("claude");
    if found.is_none() {
        skip_or_fail("claude", "no claude executable on PATH");
    }
    found
}

/// Whether the pane shows Claude's input box: a row that starts with the prompt
/// mark between two horizontal rules. Which mark depends on the terminal Claude
/// finds: with 2.1.355 on Windows it was `>` in a world, which sets no
/// `WT_SESSION`, and `❯` once that was set (`TERM=xterm-256color` alone did not
/// change it). History lines start with the same mark, so the mark alone is not
/// what is looked for.
pub fn input_box(screen: &str) -> bool {
    let lines: Vec<&str> = screen.lines().collect();
    let rule = |line: &str| line.contains("\u{2502}\u{2500}\u{2500}\u{2500}");
    lines.windows(3).any(|three| {
        rule(three[0])
            && (three[1].contains("\u{2502}\u{276f}") || three[1].contains("\u{2502}>"))
            && rule(three[2])
    })
}

/// Makes the world one the real Claude starts in without a dialog and talks
/// only to `stub` from: onboarding done and the work folder trusted in its
/// home, the model API at the stub with a dummy token, and nothing else
/// reached for. banto hands its own environment to its panes, so this reaches
/// the Claude a brigade starts as well as one a scenario runs itself.
pub fn prepare(sandbox: &mut Sandbox, stub: &Stub) {
    std::fs::write(
        claude_json_path(sandbox),
        json!({ "hasCompletedOnboarding": true }).to_string(),
    )
    .expect("write Claude's .claude.json");
    trust_folder(sandbox, &sandbox.work());
    sandbox.set_var("ANTHROPIC_BASE_URL", stub.anthropic_base_url());
    sandbox.set_var("ANTHROPIC_AUTH_TOKEN", "dummy-token-for-the-stub");
    // The executable is the one installed on the machine, which an update rewrites.
    sandbox.set_var("DISABLE_AUTOUPDATER", "1");
    // With only TMPDIR in the world, 2.1.353 on the macOS runner still wrote its
    // session markers and a file-watch probe to /private/tmp/claude-<uid>; with
    // this set they were in the world and nothing was added there.
    let tmp = sandbox.tmp().display().to_string();
    sandbox.set_var("CLAUDE_CODE_TMPDIR", tmp);
    sandbox.set_var("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1");
    sandbox.set_var("CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL", "1");
    // Keeps instruction files out of what an agent sends, so that a request
    // does not depend on the folders above the world: a CLAUDE.md in the work
    // folder no longer reached the stub with it set. It did not keep the
    // dialog above away.
    sandbox.set_var("CLAUDE_CODE_DISABLE_CLAUDE_MDS", "1");
    sandbox.route_through_proxy(&stub.proxy_url());
}

/// Records `folder` in the world's `.claude.json` as one Claude starts in
/// without a dialog. [`prepare`] does this for the work folder; a scenario that
/// opens a pane somewhere else calls it for that folder, after `prepare`.
pub fn trust_folder(sandbox: &Sandbox, folder: &Path) {
    let config = claude_json_path(sandbox);
    let mut claude_json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&config).expect("read .claude.json"))
            .expect("parse .claude.json");
    // Slash-separated: Claude compares the project key as written, and a
    // backslash key did not clear the trust dialog on Windows. The world's
    // temporary directory can sit inside the operator's own home, and Claude
    // looks for instruction files in every folder above the one it starts in:
    // with 2.1.353 on Windows a pane stopped on "Allow external CLAUDE.md file
    // imports?" for a rules folder there that links outside, until the last two
    // keys said the imports were declined.
    let key = folder.to_string_lossy().replace('\\', "/");
    claude_json["projects"][key] = json!({
        "hasTrustDialogAccepted": true,
        "hasClaudeMdExternalIncludesApproved": false,
        "hasClaudeMdExternalIncludesWarningShown": true,
    });
    std::fs::write(&config, claude_json.to_string()).expect("write .claude.json");
}

fn claude_json_path(sandbox: &Sandbox) -> PathBuf {
    sandbox.claude_home().join(".claude.json")
}

/// One turn of `claude -p <prompt>` in the world's work folder, and the
/// session it left there: how a brigade's Director session comes to exist
/// before banto starts, with the prompt on the command line and never typed.
/// The turn must print `reply`, which the scenario scripted.
pub fn session_from_one_turn(
    sandbox: &Sandbox,
    claude: &Path,
    prompt: &str,
    reply: &str,
) -> SessionId {
    let stdout = sandbox.tmp().join("source-turn.out");
    let stderr = sandbox.tmp().join("source-turn.err");
    let mut child = Command::new(claude)
        .env_clear()
        .envs(sandbox.vars())
        .current_dir(sandbox.work())
        .args(["-p", prompt])
        .stdin(Stdio::null())
        .stdout(File::create(&stdout).expect("create the turn's output file"))
        .stderr(File::create(&stderr).expect("create the turn's error file"))
        .spawn()
        .unwrap_or_else(|error| panic!("cannot start {}: {error}", claude.display()));
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().expect("poll claude") {
            break Some(status);
        }
        if started.elapsed() > TURN_LIMIT {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let read = |path: &Path| std::fs::read_to_string(path).unwrap_or_default();
    let said = format!(
        "claude -p: {status:?}\nstdout: {}\nstderr: {}",
        read(&stdout).trim(),
        read(&stderr).trim()
    );
    assert!(status.is_some_and(|s| s.success()), "{said}");
    assert!(read(&stdout).contains(reply), "{said}");
    let mut sessions = Vec::new();
    for project in std::fs::read_dir(sandbox.claude_home().join("projects")).expect("projects") {
        for file in std::fs::read_dir(project.expect("project").path()).expect("project folder") {
            let path = file.expect("session file").path();
            if path.extension().is_some_and(|ext| ext == "jsonl") {
                sessions.push(path);
            }
        }
    }
    assert_eq!(sessions.len(), 1, "one turn left {sessions:?}\n{said}");
    let id = sessions[0]
        .file_stem()
        .expect("a session file has a name")
        .to_string_lossy()
        .into_owned();
    SessionId(id)
}

#[cfg(test)]
mod tests {
    use super::input_box;

    #[test]
    fn the_input_box_is_told_from_other_rows_with_its_mark() {
        let rule = "  \u{2502}\u{2500}\u{2500}\u{2500}\u{2500}\u{2502}";
        for mark in ['\u{276f}', '>'] {
            let input = format!("  \u{2502}{mark}   \u{2502}");
            assert!(input_box(&format!("{rule}\n{input}\n{rule}")));
            let history = format!("  \u{2502}{mark} a prompt sent \u{2502}");
            assert!(!input_box(&format!("\n{history}\n")));
            let choice = format!("  \u{2502}  {mark} No, exit \u{2502}");
            assert!(!input_box(&format!("{rule}\n{choice}\n{rule}")));
        }
    }
}
