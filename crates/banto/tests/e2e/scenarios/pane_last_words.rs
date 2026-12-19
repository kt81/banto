//! What an agent says as it dies. A pane whose process prints a line and ends at
//! once is how a refused flag, a missing login or an unreadable config shows
//! itself, and the line is the only place the reason is written. banto closes the
//! pane with the process, and on Linux and macOS the exit reaches it in the same
//! pass as the output (0-1 ms apart in CI), so no frame ever shows the line:
//! it has to be in what banto says about the exit.
//!
//! The words are also left where the pane was, as long as the stage is empty: the
//! status line lets go of them after a few seconds, and the reason must not go with
//! it.
//!
//! The stand-in is a program of its own (a script would not run on Windows) that
//! writes [`WORDS`] to stderr and ends with code 1, started as the session's agent
//! by `Enter` on a list row.

use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use crate::driver::{Key, Place, Ui};
use crate::env::{Agents, Sandbox};
use crate::{panes, seed};

const WORDS: &str = "standin-last-words-5521";
const SESSION_ID: &str = "e2e00000-0000-4000-8000-000000000051";
const TITLE: &str = "e2e last words session 5521";

/// What banto says when the pane ends, as `engine::update_pty_exited` words it.
fn said() -> String {
    format!("session ended: {TITLE} \u{2014} exited with code 1 \u{2014} it printed: {WORDS}")
}

fn standin(sandbox: &Sandbox) -> PathBuf {
    let dir = sandbox.tmp().join("standin-agent");
    std::fs::create_dir_all(&dir).expect("create the stand-in's folder");
    let source = dir.join("agent.rs");
    std::fs::write(
        &source,
        format!("fn main() {{ eprintln!(\"{WORDS}\"); std::process::exit(1); }}\n"),
    )
    .expect("write the stand-in");
    let exe = dir.join(if cfg!(windows) {
        "claude.exe"
    } else {
        "claude"
    });
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let output = Command::new(&rustc)
        .args(["--edition", "2024", "-o"])
        .arg(&exe)
        .arg(&source)
        .output()
        .unwrap_or_else(|error| panic!("cannot run {rustc:?} to build the stand-in: {error}"));
    assert!(
        output.status.success(),
        "the stand-in did not build:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    exe
}

#[test]
fn what_an_agent_prints_as_it_dies_is_said_in_the_status_line_and_left_in_the_panel() {
    let sandbox = Sandbox::new();
    seed::claude_session(&sandbox, SESSION_ID, TITLE);
    let exe = standin(&sandbox);
    sandbox.set_agents(&Agents {
        listed: "claude",
        binaries: vec![("claude", exe)],
    });

    let mut ui = Ui::start(&sandbox);
    ui.wait_for("the session in the list", |screen| {
        Place::List.shown(screen) && screen.contains(TITLE)
    });
    let said = said();
    ui.press(
        Place::List,
        Key::Enter,
        "the exit and what the pane printed, in the status line",
        |screen| screen.contains(&said),
    );

    // The stage is empty again, and the panel that stands there says what the
    // process wrote, above its hints.
    assert!(
        ui.text().contains("Select a session and press Enter."),
        "the stage after the pane ended:\n{}",
        ui.text()
    );
    let panel = |screen: &str| {
        let heading = format!("{TITLE} exited with code 1. It printed:");
        let rows: Vec<&str> = screen.lines().map(str::trim_end).collect();
        let at = |needle: &str| rows.iter().position(|row| row.contains(needle));
        matches!(
            (at(&heading), at(WORDS), at("Select a session and press Enter.")),
            (Some(heading), Some(words), Some(hints)) if heading < words && words < hints
        )
    };
    assert!(
        panel(&ui.text()),
        "the panel after the pane ended:\n{}",
        ui.text()
    );

    // It stays when the status line has let go: the clock does not end it. The
    // status line lasts 5 s, so 8 s more of the panel on a calm screen is past it.
    ui.wait_for("the status line to let go of the sentence", |screen| {
        !screen.contains(&said)
    });
    ui.wait_calm(
        "the panel to stay once the status line is gone",
        Duration::from_secs(8),
        |screen| panel(screen) && !screen.contains(&said),
    );

    // What the process wrote was kept nowhere else: not in the pane log, which
    // holds no text a process wrote.
    let log = std::fs::read_to_string(sandbox.data().join("logs").join("panes.log"))
        .expect("the pane log");
    assert!(
        !log.contains(WORDS),
        "the pane log holds what the process printed:\n{log}"
    );
    assert!(
        !panes::lines_of(&sandbox, "PtyExited").is_empty(),
        "no PtyExited line: {:?}",
        panes::kinds(&sandbox)
    );
}
