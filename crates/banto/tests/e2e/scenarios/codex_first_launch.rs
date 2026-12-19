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
const WORKER_FIRST_REPLY: &str = "e2e-worker-first-turn-8842";
/// The start of the Worker briefing the hook hands Codex as `additionalContext`.
const BRIEFING_START: &str = "You are worker-1, a Worker in banto brigade";
const WORKER: &str = "worker-1";
/// The rule that answers the Worker's first turn, by the order rules are added.
const WORKER_TURN: usize = 1;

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
            .fresh_contains(codex::WORKER_FIRST_PROMPT),
        Reply::text(WORKER_FIRST_REPLY),
    ));

    // The conversation the Brigade is formed on: made by Codex itself, with its
    // prompt on the command line, in a home that has no trust record.
    let mut sb = Sandbox::new();
    codex::prepare(&mut sb, &stub);
    let seed = codex::session_from_one_turn(&sb, &codex, &stub, SEED_PROMPT, SEED_REPLY);
    sb.set_agents(&Agents {
        listed: "codex",
        binaries: vec![("codex", codex.clone())],
    });
    let home = CodexHome::new(sb.codex_home());
    assert_eq!(hook_trust_state(&home), HookTrustState::NotPrimed);

    let mut ui = Ui::start(&sb);
    ui.wait_for("the seeded Codex session in the list", |screen| {
        Place::List.shown(screen) && screen.contains(SEED_PROMPT)
    });

    codex::trust_hook_in_trust_pane(&mut ui, &sb, &codex, &home);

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
