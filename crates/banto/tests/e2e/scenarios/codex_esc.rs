//! Esc and Alt+Backspace in a Codex pane after a Shift+Enter. On Windows banto
//! writes Shift+Enter and Ctrl+J into a Codex pane in win32-input-mode, and after
//! the first of them the pane's ConPTY held a lone ESC, and Alt+Backspace's ESC
//! DEL, until the next key arrived (`close_for_win32_input` in banto-core's
//! `key_encode.rs`): Esc did nothing there until the next key, which then arrived
//! with Alt, and Alt+Backspace deleted nothing.
//!
//! In a resumed Codex pane, `/` opens Codex's command popup and Esc closes it,
//! and Alt+Backspace takes a typed word out of Codex's input, once before any
//! Shift+Enter and once after one. The Shift+Enter is seen to add a line to
//! Codex's input and is taken out again, so that `/` opens the popup. Linux and
//! macOS have no win32-input-mode, so there the second round is checked the same
//! way as the first. What is judged is how Codex answers a key, so this reads
//! Codex's own screen: its `›` prompt and a command in its popup. A change to
//! either turns it red as drift.

use std::time::Instant;

use banto_core::model::PtyExitReason;

use crate::codex;
use crate::driver::{Key, Place, Ui};
use crate::env::{Agents, Sandbox};
use crate::stub::{Api, Reply, Rule, Stub, When};

const SEED_PROMPT: &str = "e2e esc seed prompt 6631";
const SEED_REPLY: &str = "e2e-esc-seed-reply-2207";
/// The first command in the popup `/` opens, as the popup draws it with its
/// selection mark: `› /model  <what it does>`. Codex 0.175.0 also names the
/// command in the welcome text above (`/model - choose …`), so the word alone on
/// the screen is not a popup open: only the row with the mark is.
const POPUP_ROW: &str = "\u{203a} /model";
/// What is typed into Codex's input before the Shift+Enter.
const MARK: char = 'w';

/// The row where Codex's input line reads `› <text>`, as a cell between
/// banto's frame lines.
fn input_row(screen: &str, text: &str) -> Option<usize> {
    let line = format!("\u{203a} {text}");
    screen
        .lines()
        .position(|row| row.split('\u{2502}').any(|cell| cell.trim_end() == line))
}

/// The rows from Codex's input line reading `› w` down to the line that names
/// the model. Each line the input holds adds one.
fn input_height(screen: &str) -> Option<usize> {
    let top = input_row(screen, &MARK.to_string())?;
    screen
        .lines()
        .skip(top)
        .position(|row| row.contains(codex::MODEL))
}

/// Whether the command popup is open, with the `/` in Codex's input: a row of
/// the pane begins with [`POPUP_ROW`].
fn popup_shown(screen: &str) -> bool {
    input_row(screen, "/").is_some()
        && screen.lines().any(|row| {
            row.split('\u{2502}')
                .any(|cell| cell.trim_start().starts_with(POPUP_ROW))
        })
}

fn popup_opens_and_esc_closes_it(ui: &mut Ui, when: &str) {
    ui.press(
        Place::Pane,
        Key::Char('/'),
        &format!("Codex's command popup, {when}"),
        popup_shown,
    );
    ui.press(
        Place::Pane,
        Key::Esc,
        &format!("Codex's command popup closed by Esc, {when}"),
        // The `/` is still in the input: the popup went, not the whole line.
        |screen| input_row(screen, "/").is_some() && !popup_shown(screen),
    );
    // Esc leaves the `/` in the input.
    ui.press(
        Place::Pane,
        Key::Backspace,
        &format!("the `/` gone from Codex's input, {when}"),
        |screen| input_row(screen, "/").is_none(),
    );
}

/// `ab` typed and taken out by one Alt+Backspace: a Backspace would leave `a`.
fn alt_backspace_deletes_a_word(ui: &mut Ui, when: &str) {
    ui.press(
        Place::Pane,
        Key::Char('a'),
        &format!("`a` in Codex's input, {when}"),
        |screen| input_row(screen, "a").is_some(),
    );
    ui.press(
        Place::Pane,
        Key::Char('b'),
        &format!("`ab` in Codex's input, {when}"),
        |screen| input_row(screen, "ab").is_some(),
    );
    ui.press(
        Place::Pane,
        Key::AltBackspace,
        &format!("`ab` taken out of Codex's input by Alt+Backspace, {when}"),
        |screen| input_row(screen, "ab").is_none() && input_row(screen, "a").is_none(),
    );
}

#[test]
fn esc_and_alt_backspace_work_in_codex_after_a_shift_enter() {
    let Some(codex) = codex::find() else {
        return;
    };
    let stub = Stub::start().expect("start the stand-in model endpoint");
    stub.add_rule(Rule::new(
        When::default()
            .api(Api::Responses)
            .fresh_contains(SEED_PROMPT),
        Reply::text(SEED_REPLY),
    ));
    let mut sb = Sandbox::new();
    codex::prepare(&mut sb, &stub);
    codex::session_from_one_turn(&sb, &codex, &stub, SEED_PROMPT, SEED_REPLY);
    sb.set_agents(&Agents {
        listed: "codex",
        binaries: vec![("codex", codex.clone())],
    });

    let mut ui = Ui::start(&sb);
    ui.wait_for("the seeded Codex session in the list", |screen| {
        Place::List.shown(screen) && screen.contains(SEED_PROMPT)
    });
    let opened_at = Instant::now();
    ui.press(
        Place::List,
        Key::Enter,
        "the resumed Codex pane, its input drawn",
        |screen| {
            Place::Pane.shown(screen)
                && screen.contains(SEED_REPLY)
                && screen.contains(codex::MODEL)
        },
    );

    popup_opens_and_esc_closes_it(&mut ui, "before any Shift+Enter");
    alt_backspace_deletes_a_word(&mut ui, "before any Shift+Enter");

    ui.press(
        Place::Pane,
        Key::Char(MARK),
        "the mark in Codex's input",
        |screen| input_height(screen).is_some(),
    );
    let one_line = input_height(&ui.text()).expect("the mark was just seen");
    ui.press(
        Place::Pane,
        Key::ShiftEnter,
        "a second line in Codex's input",
        |screen| input_height(screen) == Some(one_line + 1),
    );
    ui.press(
        Place::Pane,
        Key::Backspace,
        "the second line gone from Codex's input",
        |screen| input_height(screen) == Some(one_line),
    );
    ui.press(
        Place::Pane,
        Key::Backspace,
        "the mark gone from Codex's input",
        |screen| input_row(screen, &MARK.to_string()).is_none(),
    );

    popup_opens_and_esc_closes_it(&mut ui, "after a Shift+Enter");
    alt_backspace_deletes_a_word(&mut ui, "after a Shift+Enter");

    ui.let_agents_age(opened_at);
    ui.press(Place::Pane, Key::F(2), "the list with the keys", |screen| {
        Place::List.shown(screen)
    });
    let (_, exit) = ui.quit_answering(Place::List, Key::Char('q'));
    assert_eq!(exit, PtyExitReason::Code(0));
}
