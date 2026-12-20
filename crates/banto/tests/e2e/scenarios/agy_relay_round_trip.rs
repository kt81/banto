//! One relay round trip between agy members. The Director sends the Worker a
//! message, and the Worker, which agy's `PostInvocation` hook is holding, is woken
//! by the hook continuing the turn with banto's wake line; it reads the message and
//! answers, and the answer reaches the Director the same way through its `Stop`
//! hook. Judged by the woken turns carrying the wake line, the cursors having
//! moved, and the Director's read holding the Worker's answer.
//!
//! An agy Director is given no first line, so the scenario types one into its pane:
//! an agy turn that is not held in a hook cannot be woken from outside, and that
//! first turn is what ends in the hold. It is the Director's own turn that sends
//! the message, the road a Director's mail takes. (It was also the way round a
//! hold banto ended when the brigade had been idle for a few seconds, which the
//! quiet no longer does: `agy_plan_approval_after_quiet` is what keeps that.)
//! Nothing else is typed into an agent.

use std::time::Duration;

use banto_core::engine::RELAY_NUDGE_LINE;
use banto_core::model::{BrigadeRole, DIRECTOR_TOKEN, PtyExitReason};
use banto_io::store::Store;
use serde_json::json;

use crate::agy::{self, Trail};
use crate::brigade::Brigade;
use crate::driver::{Key, Place, Ui};
use crate::env::{Agents, Sandbox};
use crate::stub::{Api, Reply, RequestKind, Rule, Stub, When};

const SEED_PROMPT: &str = "e2e agy relay 6093";
const SEED_REPLY: &str = "e2e-agy-relay-seed-reply-2718";
const KICKOFF: &str = "e2e agy director kickoff 4471";
const KICKOFF_REPLY: &str = "e2e-agy-director-kickoff-reply-9027";
const WORKER_FIRST_REPLY: &str = "e2e-agy-worker-first-4410";
const MESSAGE: &str = "e2e message to the agy worker 5172";
const ANSWER: &str = "e2e answer to the agy director 8635";
const WORKER: &str = "worker-1";
/// How long a member is given to end a turn and settle in its hold before the
/// next step: the hold is armed at the end of the turn, a moment after the
/// stub's last answer.
const SETTLE: Duration = Duration::from_secs(2);

/// The rules, by the order they are added.
const SEED_TITLE: usize = 0;
const SEED_TURN: usize = 1;
const WORKER_FIRST: usize = 2;
const DIRECTOR_KICKOFF: usize = 3;
const DIRECTOR_SENT: usize = 4;
const WORKER_WOKEN: usize = 5;
const WORKER_READ: usize = 6;
const WORKER_SENT: usize = 7;
const DIRECTOR_WOKEN: usize = 8;
const DIRECTOR_READ: usize = 9;

#[test]
fn a_message_to_an_agy_worker_is_answered_and_the_answer_wakes_the_agy_director() {
    let Some(exe) = agy::find() else {
        return;
    };
    let stub = Stub::start().expect("start the stand-in model endpoint");
    let _trail = Trail(&stub);
    stub.watch_marker("director briefing", "You are the Director of banto brigade");
    // A member is told by its own history: the Worker's holds the first line banto
    // gave it, the Director's the conversation it was formed on.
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
                    "send_to_peer",
                    json!({"to": WORKER, "text": MESSAGE}),
                ),
            ),
        ),
        (
            DIRECTOR_SENT,
            Rule::new(
                director()
                    .fresh_tool_result(true)
                    .fresh_contains("Delivered to worker-1."),
                Reply::text(KICKOFF_REPLY),
            ),
        ),
        (
            WORKER_WOKEN,
            Rule::new(
                worker()
                    .fresh_contains(RELAY_NUDGE_LINE)
                    .fresh_tool_result(false),
                Reply::mcp_tool("banto", "check_messages", json!({})),
            ),
        ),
        (
            WORKER_READ,
            Rule::new(
                worker().fresh_tool_result(true).fresh_contains(MESSAGE),
                Reply::mcp_tool("banto", "send_to_peer", json!({"text": ANSWER})),
            ),
        ),
        (
            WORKER_SENT,
            Rule::new(
                worker()
                    .fresh_tool_result(true)
                    .fresh_contains("Delivered to your Director."),
                Reply::text("e2e agy worker done"),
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
                director().fresh_tool_result(true).fresh_contains(ANSWER),
                Reply::text("e2e agy director done"),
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
    // The Director's pane has the keys. Its agy takes the line as a person's.
    ui.pump_for(SETTLE);
    ui.type_line(KICKOFF);
    ui.wait_for("the Director's first turn answered", |screen| {
        no_approval(screen, "the Director's first turn");
        answered(DIRECTOR_KICKOFF)
    });
    ui.wait_for("the Director told its message was delivered", |screen| {
        no_approval(screen, "the Director sent");
        answered(DIRECTOR_SENT)
    });
    ui.wait_for(
        "the Worker woken out of its hold, calling check_messages",
        |screen| {
            no_approval(screen, "the Worker woke");
            answered(WORKER_WOKEN)
        },
    );
    ui.wait_for("the Worker's answer sent to the Director", |screen| {
        no_approval(screen, "the Worker answered");
        answered(WORKER_SENT)
    });
    let store = Store::open_current(&sandbox.db()).expect("read the UI's database");
    assert!(
        !store
            .has_unseen_brigade_messages(brigade.id, WORKER, BrigadeRole::Worker)
            .expect("read the Worker's cursor"),
        "the Worker's cursor did not move past the message"
    );
    ui.wait_for(
        "the Director woken out of its hold, calling check_messages",
        |screen| {
            no_approval(screen, "the Director woke");
            answered(DIRECTOR_WOKEN)
        },
    );
    ui.wait_for("the Director's read holding the answer", |screen| {
        no_approval(screen, "the Director read");
        answered(DIRECTOR_READ)
    });
    assert!(
        !store
            .has_unseen_brigade_messages(brigade.id, DIRECTOR_TOKEN, BrigadeRole::Director)
            .expect("read the Director's cursor"),
        "the Director's cursor did not move past the answer"
    );

    // The Director's first turn was made with the briefing the hook handed over.
    let kickoff = stub
        .records()
        .into_iter()
        .find(|r| r.rule == Some(DIRECTOR_KICKOFF))
        .expect("answered above");
    assert!(
        kickoff.any_markers.iter().any(|m| m == "director briefing"),
        "the Director's first turn carried no briefing: {:?}",
        kickoff.any_markers
    );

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
