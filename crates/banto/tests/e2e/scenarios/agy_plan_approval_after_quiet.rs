//! The operator approves a Plan after the brigade has gone quiet, and the agy
//! Director reads the approval with no input: its `Stop` hook is still holding the
//! turn, so banto's wake line continues it.
//!
//! The brigade is formed on an agy conversation, the Worker takes its first turn and
//! is held, and one line typed into the Director's pane gives it the turn that ends
//! in the hold. Nothing is typed after that. The scenario then lets the brigade sit
//! idle for longer than banto's quiet settle (`BRIGADE_QUIET_SETTLE`, 5 s) with a
//! Plan in draft on the reading screen, and presses the key that approves it.
//!
//! What it judges is the hold. banto ended a Director's hold when its brigade had
//! been idle for the settle, on the reasoning that nothing was coming for it; a Plan
//! the operator approves some time later is mail that does come, and a Director whose
//! turn had ended reads it only when someone types at it
//! (`docs/notes/agy-director-hold-2026-12-20.md`). The scenario fails at the step that
//! says so (the hold is not armed when the quiet is over) and does not wait out a
//! wake that cannot come.

use std::time::Duration;

use banto_core::engine::RELAY_NUDGE_LINE;
use banto_core::model::{BrigadeRole, DIRECTOR_TOKEN, PtyExitReason};
use banto_io::store::Store;
use serde_json::json;

use crate::agy::{self, Trail};
use crate::brigade::Brigade;
use crate::driver::{Key, Place, Ui};
use crate::env::{Agents, Sandbox};
use crate::plans::PLAN;
use crate::seed;
use crate::stub::{Api, Reply, RequestKind, Rule, Stub, When};

const SEED_PROMPT: &str = "e2e agy approval 7716";
const SEED_REPLY: &str = "e2e-agy-approval-seed-reply-3052";
const KICKOFF: &str = "e2e agy director kickoff 2284";
const KICKOFF_REPLY: &str = "e2e-agy-approval-kickoff-reply-6190";
const WORKER_FIRST_REPLY: &str = "e2e-agy-approval-worker-first-8843";
const PLAN_TITLE: &str = "e2e plan approved late";
const PLAN_BODY: &str = "e2e plan body approved after the quiet 4107";
/// What banto tells a Director the key on its reading screen did
/// (`banto_core::plan::approval_notice`), up to the words that name the Plan.
const APPROVAL_NOTICE: &str = "The operator approved Plan 1, version 1";
const WORKER: &str = "worker-1";
/// How long a member is given to end a turn and settle in its hold.
const SETTLE: Duration = Duration::from_secs(2);
/// Longer than banto's quiet settle (5 s) and the ticks that read it, with room for a
/// slow runner. The brigade is idle throughout: the Worker is held, the Director is
/// held, and no mail is waiting.
const QUIET: Duration = Duration::from_secs(14);

/// The rules, by the order they are added.
const SEED_TITLE: usize = 0;
const SEED_TURN: usize = 1;
const WORKER_FIRST: usize = 2;
const DIRECTOR_KICKOFF: usize = 3;
const DIRECTOR_WOKEN: usize = 4;
const DIRECTOR_READ: usize = 5;

#[test]
fn a_plan_approved_after_the_brigade_went_quiet_is_read_by_the_agy_director_with_no_input() {
    let Some(exe) = agy::find() else {
        return;
    };
    let stub = Stub::start().expect("start the stand-in model endpoint");
    let _trail = Trail(&stub);
    stub.watch_marker("director briefing", "You are the Director of banto brigade");
    let worker = || {
        When::default()
            .api(Api::Gemini)
            .anywhere_contains(agy::WORKER_FIRST_PROMPT)
    };
    let director = || {
        When::default()
            .api(Api::Gemini)
            .anywhere_contains(SEED_PROMPT)
    };
    let script = [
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
                worker().fresh_contains(agy::WORKER_FIRST_PROMPT),
                Reply::text(WORKER_FIRST_REPLY),
            ),
        ),
        // The Director's one turn: it answers in words and sends nothing, so the
        // brigade has nothing in flight once it is over.
        (
            DIRECTOR_KICKOFF,
            Rule::new(
                director().fresh_contains(KICKOFF),
                Reply::text(KICKOFF_REPLY),
            ),
        ),
        (
            DIRECTOR_WOKEN,
            Rule::new(
                director()
                    .fresh_contains(RELAY_NUDGE_LINE)
                    .fresh_tool_result(false),
                Reply::mcp_tool("banto", "check_messages", json!({})),
            ),
        ),
        (
            DIRECTOR_READ,
            Rule::new(
                director()
                    .fresh_tool_result(true)
                    .fresh_contains(APPROVAL_NOTICE),
                Reply::text("e2e agy director read the approval"),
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

    let answered = |rule: usize| stub.records().iter().any(|r| r.rule == Some(rule));
    let no_approval = |screen: &str, what: &str| agy::refuse_approval(screen, what);
    ui.wait_for("the Worker's first turn answered and held", |screen| {
        no_approval(screen, "the Worker started");
        answered(WORKER_FIRST) && brigade.agy_hold_armed(WORKER)
    });
    ui.pump_for(SETTLE);
    ui.type_line(KICKOFF);
    ui.wait_for("the Director's first turn answered and held", |screen| {
        no_approval(screen, "the Director's first turn");
        answered(DIRECTOR_KICKOFF) && brigade.agy_hold_armed(DIRECTOR_TOKEN)
    });

    // The Plan the operator will approve: a draft with no unread mail for the
    // Director, so the only message it is ever sent is the approval.
    seed::plan_without_planner(&sandbox, brigade.id, PLAN_TITLE, PLAN_BODY);
    ui.press(
        Place::Pane,
        Key::F(5),
        "the draft on the reading screen, with its key offered",
        |screen| {
            Place::Reading.shown(screen)
                && screen.contains(PLAN_BODY)
                && screen.contains("A approve the draft")
        },
    );

    // The brigade is quiet from here: everyone is idle and nothing is waiting.
    ui.pump_for(QUIET);
    no_approval(&ui.text(), "the brigade sat quiet");
    assert!(
        brigade.agy_hold_armed(DIRECTOR_TOKEN),
        "the Director's hold ended while the brigade was quiet, so an approval that \
         comes now has nothing to wake:\n{}",
        brigade.describe_agy_members()
    );

    ui.press(
        Place::Reading,
        Key::Char('A'),
        "the draft approved, its key no longer offered",
        |screen| !screen.contains("A approve the draft"),
    );
    ui.wait_for(
        "the Director woken out of its hold, calling check_messages",
        |screen| {
            no_approval(screen, "the Director woke");
            answered(DIRECTOR_WOKEN)
        },
    );
    ui.wait_for("the Director's read holding the approval", |screen| {
        no_approval(screen, "the Director read");
        answered(DIRECTOR_READ)
    });

    let store = Store::open_current(&sandbox.db()).expect("read the UI's database");
    assert!(
        !store
            .has_unseen_brigade_messages(brigade.id, DIRECTOR_TOKEN, BrigadeRole::Director)
            .expect("read the Director's cursor"),
        "the Director's cursor did not move past the approval"
    );
    let plan = store
        .open_plan_view(brigade.id)
        .expect("read the open Plan")
        .expect("the Plan is still open");
    assert_eq!(plan.plan.number, PLAN);
    assert!(
        plan.in_force.is_some(),
        "the version the key approved is not in force: {plan:?}"
    );

    ui.press(Place::Reading, Key::Esc, "the pane again", |screen| {
        Place::Pane.shown(screen)
    });
    ui.pump_for(SETTLE);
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
