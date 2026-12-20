//! `B` on a conversation the real agy made: banto forms a brigade on it, opens the
//! Director's pane on that conversation and a Worker's with its first line,
//! records both, and the Worker's first turn carries the briefing the hook hands
//! over and ends in the hold that wakes it. agy runs only from a copy inside the
//! world, against the stand-in model, on an OS where the world's `HOME` moves its
//! home (`agy.rs`).
//!
//! Judged by banto's own records (the database, the stub's requests) and the
//! panes on its screen. Green says the promises between banto and agy hold: that
//! the install registered banto's server and hooks, that a conversation agy made
//! is listed, and that banto's launch of a member reaches a turn. It says nothing
//! of a signed-in agy or of agy's terms screen, which the seeded files skip.

use banto_core::model::{AgentKind, DIRECTOR_TOKEN, PtyExitReason};

use crate::agy::{self, Trail};
use crate::brigade::Brigade;
use crate::driver::{Key, Place, Ui};
use crate::env::{Agents, Sandbox};
use crate::stub::{Api, Reply, RequestKind, Rule, Stub, When};

const SEED_PROMPT: &str = "e2e agy seed 2216";
const SEED_REPLY: &str = "e2e-agy-seed-reply-5047";
const WORKER_FIRST_REPLY: &str = "e2e-agy-worker-first-3318";
const WORKER: &str = "worker-1";

/// The rules, by the order they are added.
const SEED_TITLE: usize = 0;
const SEED_TURN: usize = 1;
const WORKER_FIRST: usize = 2;

#[test]
fn b_forms_a_brigade_on_a_real_agy_conversation_and_the_worker_is_briefed_and_held() {
    let Some(exe) = agy::find() else {
        return;
    };
    let stub = Stub::start().expect("start the stand-in model endpoint");
    let _trail = Trail(&stub);
    stub.watch_marker(
        "worker briefing",
        format!("You are {WORKER}, a Worker in banto brigade"),
    );
    let script = [
        // agy names a conversation from a side request to a small model and shows what
        // that answers. Unscripted, the stub's own words would be the title, and the
        // list would not show the prompt the scenario looks for.
        (
            SEED_TITLE,
            Rule::new(
                When::default()
                    .api(Api::Gemini)
                    .kind(RequestKind::Auxiliary)
                    .anywhere_contains(SEED_PROMPT),
                Reply::text(SEED_PROMPT),
            ),
        ),
        (
            SEED_TURN,
            Rule::new(
                When::default().api(Api::Gemini).fresh_contains(SEED_PROMPT),
                Reply::text(SEED_REPLY),
            ),
        ),
        (
            WORKER_FIRST,
            Rule::new(
                When::default()
                    .api(Api::Gemini)
                    .fresh_contains(agy::WORKER_FIRST_PROMPT),
                Reply::text(WORKER_FIRST_REPLY),
            ),
        ),
    ];
    for (n, (index, rule)) in script.into_iter().enumerate() {
        assert_eq!(
            index, n,
            "the rules' constants follow the order they are added in"
        );
        stub.add_rule(rule);
    }

    let mut sandbox = Sandbox::new();
    let agy_exe = agy::prepare(&mut sandbox, &stub, &exe);
    sandbox.set_agents(&Agents {
        listed: "agy",
        binaries: vec![("agy", agy_exe.clone())],
    });
    agy::install(&sandbox);
    let seed = agy::session_from_one_turn(&sandbox, &agy_exe, &stub, SEED_PROMPT, SEED_REPLY);

    let mut ui = Ui::start(&sandbox);
    ui.wait_for("the conversation agy made, in the list", |screen| {
        Place::List.shown(screen) && screen.contains(SEED_PROMPT)
    });
    let brigade = Brigade::form(&mut ui, &sandbox, &seed);
    let _members = agy::MembersTrail(&brigade);
    assert_eq!(brigade.tokens(), [DIRECTOR_TOKEN, WORKER]);
    for token in [DIRECTOR_TOKEN, WORKER] {
        let member = brigade.member(token).expect("the member's row");
        assert_eq!(member.agent, Some(AgentKind::Agy), "{token}");
    }
    assert_eq!(brigade.session_of(&mut ui, DIRECTOR_TOKEN), seed);

    let answered = |rule: usize| stub.records().iter().any(|r| r.rule == Some(rule));
    ui.wait_for("the Worker's first turn answered", |screen| {
        agy::refuse_approval(screen, "the Worker started");
        answered(WORKER_FIRST)
    });
    let first = stub
        .records()
        .into_iter()
        .find(|r| r.rule == Some(WORKER_FIRST))
        .expect("answered above");
    assert!(
        first
            .any_markers
            .iter()
            .any(|marker| marker == "worker briefing"),
        "the Worker's first turn carried no briefing: {:?}",
        first.any_markers
    );
    ui.wait_for("the Worker's turn held in its hook", |screen| {
        agy::refuse_approval(screen, "the Worker was held");
        brigade.agy_hold_armed(WORKER)
    });
    assert_ne!(brigade.session_of(&mut ui, WORKER), seed);

    ui.let_agents_age(brigade.formed_at);
    ui.press(Place::Pane, Key::F(2), "the list with the keys", |screen| {
        Place::List.shown(screen)
    });
    let (asked, exit) = ui.quit_answering(Place::List, Key::Char('q'));
    println!("banto's quit question: {asked:?}");
    assert_eq!(exit, PtyExitReason::Code(0));
    println!("{}", stub.describe_unscripted());
    agy::refuse_model_api_hits(&stub);
}
