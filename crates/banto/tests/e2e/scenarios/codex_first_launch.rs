//! A Brigade with Codex members, formed from a `CODEX_HOME` that holds no record
//! that banto's `SessionStart` hook is trusted: the way the operator meets Codex
//! the first time.
//!
//! The first `B` is answered by banto with its trust modal, which opens a pane
//! of Codex's own startup (`codex_trust::trust_argv`). Codex asks "Hooks need
//! review" there, the answer is stored in the `CODEX_HOME`'s `config.toml`, and
//! the pane is ended with banto's keys (nothing is typed into Codex's input).
//! The Brigade is not formed by that `B`; the next one forms it. That second `B`
//! is the verdict: a Director and a Worker open, the Worker's first turn runs on
//! the prompt in its launch's argv, and the hook records the Worker's briefing in
//! banto's database.

use std::cell::RefCell;

use banto_core::model::PtyExitReason;
use banto_io::codex_home::CodexHome;
use banto_io::codex_trust::{HookTrustState, hook_trust_state};

use crate::brigade::Brigade;
use crate::codex;
use crate::driver::{Key, Place, Ui};
use crate::env::{Agents, Sandbox};
use crate::stub::{Api, Reply, Rule, Stub, When};

const SEED_PROMPT: &str = "e2e seed prompt 5521";
const SEED_REPLY: &str = "e2e-seed-reply-7310";
/// The first message banto gives a Codex Worker in its launch's argv
/// (`launch::AgentLaunch`), which is not typed by anything.
const WORKER_FIRST_PROMPT: &str = "This pane just started as a brigade member";
const WORKER_FIRST_REPLY: &str = "e2e-worker-first-turn-8842";
/// The start of the Worker briefing the hook hands Codex as `additionalContext`.
const BRIEFING_START: &str = "You are worker-1, a Worker in banto brigade";
const WORKER: &str = "worker-1";
/// The rule that answers the Worker's first turn, by the order rules are added.
const WORKER_TURN: usize = 1;

/// What Codex printed after `Error:`, taken from the pane's columns of a frame:
/// the pane's text wraps at its width, so a continuation row joins the line
/// without a space.
fn codex_error(screen: &str) -> Option<String> {
    let rows: Vec<&str> = screen.lines().collect();
    let at = rows.iter().position(|row| row.contains("Error:"))?;
    let first = &rows[at][rows[at].find("Error:")?..];
    let mut words = first.trim_end_matches(['\u{2502}', ' ']).to_string();
    if let Some((_, pane)) = rows
        .get(at + 1)
        .and_then(|next| next.split_once("\u{2502}\u{2502}"))
    {
        words.push_str(pane.trim_end_matches(['\u{2502}', ' ']));
    }
    Some(words)
}

#[test]
fn a_codex_brigade_forms_once_the_hook_is_trusted_in_the_trust_pane() {
    let Some(codex) = codex::find() else {
        return;
    };
    let stub = Stub::start().expect("start the stand-in model endpoint");
    stub.watch_marker("briefing", BRIEFING_START);
    stub.add_rule(Rule::new(
        When::default()
            .api(Api::Responses)
            .fresh_contains(SEED_PROMPT),
        Reply::text(SEED_REPLY),
    ));
    stub.add_rule(Rule::new(
        When::default()
            .api(Api::Responses)
            .fresh_contains(WORKER_FIRST_PROMPT),
        Reply::text(WORKER_FIRST_REPLY),
    ));

    // The conversation the Brigade is formed on: made by Codex itself, with its
    // prompt on the command line, in a home that has no trust record.
    let mut sb = Sandbox::new();
    codex::prepare(&mut sb, &stub);
    let seed = codex::session_from_one_turn(&sb, &codex, &stub, SEED_PROMPT, SEED_REPLY);
    sb.set_agents(&Agents {
        listed: "codex",
        binaries: vec![("codex", codex)],
    });
    let home = CodexHome::new(sb.codex_home());
    assert_eq!(hook_trust_state(&home), HookTrustState::NotPrimed);

    let mut ui = Ui::start(&sb);
    ui.wait_for("the seeded Codex session in the list", |screen| {
        Place::List.shown(screen) && screen.contains(SEED_PROMPT)
    });

    // First `B`: banto does not form the Brigade; it asks to open the trust pane.
    const MODAL: &str = "Codex Hook Trust";
    ui.press(
        Place::List,
        Key::Char('B'),
        "banto's Codex hook trust modal",
        |screen| screen.contains(MODAL),
    );

    // Codex draws its input first and the hook review a moment later (measured:
    // 143 ms and 206-268 ms after the pane opened), so a wait for "the review or
    // the input" ends on the input and misses the question. The home has no trust
    // record, so the review is waited for; a Codex that no longer asks fails
    // here, which is the first launch no longer being the one this scenario
    // exercises.
    //
    // A Codex that rejects banto's hook override (an unknown field in it) prints
    // why and exits within a second, and banto drops the pane with it: the words
    // are on screen for a frame or two, so they are kept as they pass.
    const DIALOG: &str = "Hooks need review";
    let said = RefCell::new(String::new());
    ui.press_when(
        "banto's Codex hook trust modal",
        |screen| screen.contains(MODAL),
        Key::Enter,
        "Codex's hook review, or the end of the trust pane",
        |screen| {
            if said.borrow().is_empty()
                && let Some(words) = codex_error(screen)
            {
                *said.borrow_mut() = words;
            }
            screen.contains(DIALOG) || screen.contains("session ended:")
        },
    );
    let screen = ui.text();
    assert!(
        screen.contains(DIALOG),
        "the trust pane ended before Codex asked about the hook.\nbanto said: {}\nCodex printed: {}",
        screen
            .lines()
            .find(|line| line.contains("session ended:"))
            .unwrap_or("(nothing)")
            .trim(),
        if said.borrow().is_empty() {
            "(nothing seen)".to_string()
        } else {
            said.borrow().clone()
        }
    );
    // `2` moves the selection to "Trust all and continue"; Enter takes it. The
    // answer is judged by the record banto reads before it forms a Brigade.
    const TRUST_ALL: &str = "\u{203a} 2. Trust all and continue";
    ui.press_when(
        "Codex's hook review",
        |screen| screen.contains(DIALOG),
        Key::Char('2'),
        "the selection on \"Trust all and continue\"",
        |screen| screen.contains(TRUST_ALL),
    );
    ui.press_when(
        "the selection on \"Trust all and continue\"",
        |screen| screen.contains(TRUST_ALL),
        Key::Enter,
        "the review gone and the trust in Codex's config",
        |screen| !screen.contains(DIALOG) && hook_trust_state(&home) == HookTrustState::Primed,
    );

    // End the trust pane with banto's keys: the prefix chord, `x`, and Enter on
    // its confirmation, after which the keys are back on the list.
    const PREFIX_ARMED: &str = "prefix: Esc cancel";
    const END_SESSION: &str = "End Session";
    ui.press(
        Place::Pane,
        Key::Ctrl('b'),
        "the prefix chord armed",
        |screen| screen.contains(PREFIX_ARMED),
    );
    ui.press_when(
        "the prefix chord armed",
        |screen| screen.contains(PREFIX_ARMED),
        Key::Char('x'),
        "the end-session confirmation",
        |screen| screen.contains(END_SESSION),
    );
    ui.press_when(
        "the end-session confirmation",
        |screen| screen.contains(END_SESSION),
        Key::Enter,
        "the list with the keys, the trust pane ended",
        |screen| Place::List.shown(screen),
    );

    // Second `B`: the Brigade forms. A Director and a Worker open, and the
    // Worker's first turn runs on the prompt in its launch, carrying the
    // briefing the hook handed over.
    let brigade = Brigade::form(&mut ui, &sb, &seed);
    assert_eq!(brigade.tokens(), ["director", WORKER]);
    let mut turn = None;
    ui.wait_for("the Worker's first turn answered", |_| {
        turn = stub
            .records()
            .into_iter()
            .find(|record| record.rule == Some(WORKER_TURN));
        turn.is_some()
    });
    let turn = turn.expect("the wait ends only with the turn");
    assert!(
        turn.any_markers.iter().any(|label| label == "briefing"),
        "the Worker's first turn did not carry its briefing, so the hook did not hand it over\n{}",
        stub.describe_unscripted()
    );
    ui.wait_for("the Worker's briefing recorded by the hook", |_| {
        brigade.member(WORKER).is_some_and(|member| {
            member.briefed_at.is_some() && member.briefed_session_id.is_some()
        })
    });

    // TEMP DIAGNOSTIC (to be reverted)
    let t0 = std::time::Instant::now();
    ui.wait_for("diag", |_| t0.elapsed() > std::time::Duration::from_secs(5));
    eprintln!("DIAG-SCREEN-BEGIN\n{}\nDIAG-SCREEN-END", ui.text());
    ui.let_agents_age(brigade.formed_at);
    ui.press(Place::Pane, Key::F(2), "the list with the keys", |screen| {
        Place::List.shown(screen)
    });
    assert_eq!(
        ui.press_to_exit(Place::List, Key::Char('q')),
        PtyExitReason::Code(0)
    );
    let unknown = codex::unknown_hosts(&stub);
    assert!(
        unknown.is_empty(),
        "a destination Codex did not use before: {unknown:?}"
    );
}
