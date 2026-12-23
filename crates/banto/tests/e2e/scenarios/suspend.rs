//! Ctrl+Z typed into a pane. On Linux and macOS Claude Code answers byte 0x1a
//! by leaving its screen, printing that it is suspended and waiting for
//! `SIGCONT`. In a shell `fg` sends that; a pane has no shell, so nothing does:
//! what is typed afterwards is echoed by the terminal and read by nobody, while
//! the pane looks alive (measured with Claude Code 2.1.357 on Linux).
//!
//! What is judged is only what the operator relies on: the status line says the
//! key was not sent, and the pane still takes typing. On Windows banto forwards
//! the key and Claude ignores it, so there is nothing to guard and the scenario
//! skips.

use std::time::Duration;

use banto_core::model::PtyExitReason;

use crate::claude;
use crate::driver::{Key, Place, Ui};
use crate::env::{Agents, Sandbox};
use crate::stub::{Api, Reply, Rule, Stub, When};

const PROMPT: &str = "e2e suspend source prompt 6150";
const REPLY: &str = "e2e suspend source reply 6151";
const TYPED: &str = "typedafter6152";

#[test]
fn a_pane_still_takes_typing_after_ctrl_z() {
    if cfg!(windows) {
        eprintln!("skipped: banto forwards Ctrl+Z on Windows");
        return;
    }
    let Some(claude_exe) = claude::find() else {
        return;
    };
    let stub = Stub::start().expect("start the stub");
    stub.add_rule(Rule::new(
        When::default().api(Api::Messages).fresh_contains(PROMPT),
        Reply::text(REPLY),
    ));
    let mut sandbox = Sandbox::new();
    claude::prepare(&mut sandbox, &stub);
    sandbox.set_agents(&Agents {
        binaries: vec![("claude", claude_exe.clone())],
        ..Agents::default()
    });
    claude::session_from_one_turn(&sandbox, &claude_exe, PROMPT, REPLY);

    let mut ui = Ui::start(&sandbox);
    ui.wait_for("the session in the list", |screen| {
        Place::List.shown(screen) && screen.contains("e2e suspend")
    });
    let opened = std::time::Instant::now();
    ui.press(
        Place::List,
        Key::Enter,
        "Claude's input box in the pane",
        claude::input_box,
    );
    ui.press(
        Place::Pane,
        Key::Char('a'),
        "Claude taking a key",
        |screen| typed_in_input_box(screen, "a"),
    );
    ui.press(
        Place::Pane,
        Key::Backspace,
        "the key taken back",
        |screen| !typed_in_input_box(screen, "a"),
    );

    ui.tap(Key::Ctrl('z'));
    ui.wait_for_within(
        Duration::from_secs(10),
        "the status line saying Ctrl+Z was not sent",
        |screen| screen.contains("Ctrl+Z not sent"),
    );
    for c in TYPED.chars() {
        ui.tap(Key::Char(c));
        ui.pump_for(Duration::from_millis(40));
    }
    ui.wait_for_within(
        Duration::from_secs(10),
        "what was typed after Ctrl+Z, in Claude's input box",
        |screen| typed_in_input_box(screen, TYPED),
    );

    ui.let_agents_age(opened);
    ui.press(Place::Pane, Key::F(2), "the list with the keys", |screen| {
        Place::List.shown(screen)
    });
    // banto may ask first: text left in the input box.
    let (_, exit) = ui.quit_answering(Place::List, Key::Char('q'));
    assert_eq!(exit, PtyExitReason::Code(0));
}

/// Whether the pane's input box holds `text`. The terminal's own echo of a
/// suspended Claude shows the text too, but on a row with no prompt mark.
fn typed_in_input_box(screen: &str, text: &str) -> bool {
    claude::input_box(screen)
        && screen.lines().any(|line| {
            ['\u{276f}', '>'].iter().any(|mark| {
                line.split_once(&format!("\u{2502}{mark}"))
                    .is_some_and(|(_, rest)| rest.trim_start().starts_with(text))
            })
        })
}
