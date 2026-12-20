//! An agy Director opens a Planner, and the Planner writes a draft. The Director's
//! own turn calls `open_planner`; banto files the request, starts a Planner pane on
//! agy with the Planner's first line, and the Planner's first turn calls
//! `write_plan`. Judged by the draft being in the store as the Planner's version 1
//! and on the reading screen, the Planner having run on agy with its briefing, and
//! the Director, which the draft's first version tells, being woken out of its hold
//! to read that.
//!
//! The stand-in Planner does not read the request file or talk to the operator: what
//! is under test is the road from the tool call to the pane and back to the store,
//! not what a model would plan. Nothing is typed into an agent but the Director's
//! first line, which gives it the turn that ends in its hold.

use std::time::Duration;

use banto_core::engine::RELAY_NUDGE_LINE;
use banto_core::model::{AgentKind, BrigadeRole, DIRECTOR_TOKEN, PLANNER_TOKEN, PtyExitReason};
use banto_io::store::Store;
use serde_json::json;

use crate::agy::{self, Trail};
use crate::brigade::Brigade;
use crate::driver::{Key, Place, Ui, YOUNG};
use crate::env::{Agents, Sandbox};
use crate::plans::PLAN;
use crate::stub::{Api, Reply, RequestKind, Rule, Stub, When};

const SEED_PROMPT: &str = "e2e agy planner 5528";
const SEED_REPLY: &str = "e2e-agy-planner-seed-reply-9314";
const KICKOFF: &str = "e2e agy director kickoff 3396";
const WORKER_FIRST_REPLY: &str = "e2e-agy-planner-worker-first-1157";
const PLAN_TITLE: &str = "e2e agy planned work";
const PLAN_REQUEST: &str = "e2e operator request for the planner 7740";
const PLAN_BODY: &str = "e2e plan body the agy planner wrote 2063";
const PLAN_SUMMARY: &str = "e2e agy planner summary";
const WORKER: &str = "worker-1";
/// How long a member is given to end a turn and settle in its hold.
const SETTLE: Duration = Duration::from_secs(2);

/// The rules, by the order they are added.
const SEED_TITLE: usize = 0;
const SEED_TURN: usize = 1;
const WORKER_FIRST: usize = 2;
const DIRECTOR_KICKOFF: usize = 3;
const DIRECTOR_OPENED: usize = 4;
const PLANNER_FIRST: usize = 5;
const PLANNER_WROTE: usize = 6;
const DIRECTOR_WOKEN: usize = 7;
const DIRECTOR_READ: usize = 8;

#[test]
fn an_agy_director_opens_a_planner_on_agy_that_writes_a_draft() {
    let Some(exe) = agy::find() else {
        return;
    };
    let stub = Stub::start().expect("start the stand-in model endpoint");
    let _trail = Trail(&stub);
    stub.watch_marker("planner briefing", "You are the Planner of banto brigade");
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
    let planner = || {
        When::default()
            .api(Api::Gemini)
            .anywhere_contains(agy::PLANNER_FIRST_PROMPT)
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
        (
            DIRECTOR_KICKOFF,
            Rule::new(
                director().fresh_contains(KICKOFF),
                Reply::mcp_tool(
                    "banto",
                    "open_planner",
                    json!({"title": PLAN_TITLE, "request": PLAN_REQUEST}),
                ),
            ),
        ),
        (
            DIRECTOR_OPENED,
            Rule::new(
                director()
                    .fresh_tool_result(true)
                    .fresh_contains("Plan 1 opened"),
                Reply::text("e2e agy director opened the planner"),
            ),
        ),
        (
            PLANNER_FIRST,
            Rule::new(
                planner().fresh_contains(agy::PLANNER_FIRST_PROMPT),
                Reply::mcp_tool(
                    "banto",
                    "write_plan",
                    json!({"body": PLAN_BODY, "summary": PLAN_SUMMARY}),
                ),
            ),
        ),
        (
            PLANNER_WROTE,
            Rule::new(
                planner()
                    .fresh_tool_result(true)
                    .fresh_contains("Recorded as version 1 of Plan 1"),
                Reply::text("e2e agy planner wrote the draft"),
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
                    .fresh_contains("The Planner wrote the first draft of Plan 1, version 1."),
                Reply::text("e2e agy director read the draft notice"),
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
    ui.wait_for("the Director's turn answered with open_planner", |screen| {
        no_approval(screen, "the Director's first turn");
        answered(DIRECTOR_KICKOFF)
    });
    ui.wait_for("the Director told the Planner is opened", |screen| {
        no_approval(screen, "the Director opened the Planner");
        answered(DIRECTOR_OPENED)
    });
    ui.wait_for("the Planner's first turn, calling write_plan", |screen| {
        no_approval(screen, "the Planner started");
        answered(PLANNER_FIRST)
    });
    ui.wait_for("the Planner told its draft is recorded", |screen| {
        no_approval(screen, "the Planner wrote");
        answered(PLANNER_WROTE)
    });

    let store = Store::open_current(&sandbox.db()).expect("read the UI's database");
    let planner_row = brigade
        .member(PLANNER_TOKEN)
        .expect("open_planner filed the Planner's row");
    assert_eq!(planner_row.role, BrigadeRole::Planner);
    assert_eq!(
        planner_row.agent,
        Some(AgentKind::Agy),
        "the Planner is not an agy one"
    );
    let view = store
        .open_plan_view(brigade.id)
        .expect("read the open Plan")
        .expect("the Plan is open");
    assert_eq!(view.plan.number, PLAN);
    assert_eq!(view.plan.title, PLAN_TITLE);
    let draft = view.pending.expect("the Planner's draft is pending");
    assert_eq!(draft.version, 1);
    assert!(
        draft.body.contains(PLAN_BODY),
        "the draft holds another body: {draft:?}"
    );

    // The Planner's first turn was made with the briefing the hook handed over.
    let first = stub
        .records()
        .into_iter()
        .find(|r| r.rule == Some(PLANNER_FIRST))
        .expect("answered above");
    assert!(
        first.any_markers.iter().any(|m| m == "planner briefing"),
        "the Planner's first turn carried no briefing: {:?}",
        first.any_markers
    );

    // The first draft is told to the Director, which is held and woken to read it.
    ui.wait_for(
        "the Director woken out of its hold, calling check_messages",
        |screen| {
            no_approval(screen, "the Director woke");
            answered(DIRECTOR_WOKEN)
        },
    );
    ui.wait_for("the Director's read holding the draft notice", |screen| {
        no_approval(screen, "the Director read");
        answered(DIRECTOR_READ)
    });
    assert!(
        !store
            .has_unseen_brigade_messages(brigade.id, DIRECTOR_TOKEN, BrigadeRole::Director)
            .expect("read the Director's cursor"),
        "the Director's cursor did not move past the notice"
    );

    ui.press(
        Place::Pane,
        Key::F(5),
        "the Planner's draft on the reading screen",
        |screen| Place::Reading.shown(screen) && screen.contains(PLAN_BODY),
    );
    ui.press(Place::Reading, Key::Esc, "the pane again", |screen| {
        Place::Pane.shown(screen)
    });
    ui.pump_for(SETTLE);
    ui.let_agents_age(brigade.formed_at);
    // The Planner started later than the brigade did.
    ui.pump_for(YOUNG);
    ui.press(Place::Pane, Key::F(2), "the list with the keys", |screen| {
        Place::List.shown(screen)
    });
    let (asked, exit) = ui.quit_answering(Place::List, Key::Char('q'));
    println!("banto's quit question: {asked:?}");
    assert_eq!(exit, PtyExitReason::Code(0));
    println!("{}", stub.describe_unscripted());
    agy::refuse_model_api_hits(&stub);
}
