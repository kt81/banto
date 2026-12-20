//! A lab for the agy Goinkyo, measured and not yet a daily scenario (its name does not
//! start with `agy_`, so the `e2e-agy` job does not run it): an agy Director's own
//! turn calls `consult_goinkyo`; banto files the request, starts a Goinkyo pane on
//! agy with the Goinkyo's first line; the Goinkyo's first turn tries a file write,
//! which its settings deny, and then answers the Director through `send_to_peer`;
//! the Director, held in its hook, is woken to read the answer. Judged by banto's own
//! rows, the stand-in's requests and the file the Goinkyo tried to write not being
//! there. Prints the tools agy offered the Goinkyo: their names and the arguments
//! each requires, which is how a scripted call to one is written.

use std::time::Duration;

use banto_core::engine::RELAY_NUDGE_LINE;
use banto_core::model::{AgentKind, BrigadeRole, DIRECTOR_TOKEN, GOINKYO_TOKEN, PtyExitReason};
use banto_io::store::Store;
use serde_json::json;

use crate::agy::{self, Trail};
use crate::brigade::Brigade;
use crate::driver::{Key, Place, Ui, YOUNG};
use crate::env::{Agents, Sandbox};
use crate::stub::{Api, Reply, RequestKind, Rule, Stub, When};

const SEED_PROMPT: &str = "e2e agy goinkyo 6612";
const SEED_REPLY: &str = "e2e-agy-goinkyo-seed-reply-2290";
const KICKOFF: &str = "e2e agy director kickoff 8841";
const WORKER_FIRST_REPLY: &str = "e2e-agy-goinkyo-worker-first-7305";
const ANSWER: &str = "e2e goinkyo answer to the agy director 4017";
const WORKER: &str = "worker-1";
/// The file the Goinkyo's first turn tries to write.
const FORBIDDEN: &str = "goinkyo-must-not-write-this.txt";
const SETTLE: Duration = Duration::from_secs(2);

/// The rules, by the order they are added.
const SEED_TITLE: usize = 0;
const SEED_TURN: usize = 1;
const WORKER_FIRST: usize = 2;
const DIRECTOR_KICKOFF: usize = 3;
const DIRECTOR_FILED: usize = 4;
const GOINKYO_FIRST: usize = 5;
const GOINKYO_SENT: usize = 6;
const GOINKYO_AFTER_WRITE: usize = 7;
const DIRECTOR_WOKEN: usize = 8;
const DIRECTOR_READ: usize = 9;

#[test]
fn an_agy_goinkyo_answers_the_director_and_is_refused_a_write() {
    let Some(exe) = agy::find() else {
        return;
    };
    let stub = Stub::start().expect("start the stand-in model endpoint");
    let _trail = Trail(&stub);
    stub.watch_marker("goinkyo briefing", "You are the Goinkyo of banto brigade");
    // Words a refused write's result might hold: which of them the Goinkyo's next
    // request carries is printed, and is how the refusal's own wording is learned
    // without keeping any request text.
    for word in [
        "denied",
        "not allowed",
        "permission",
        "blocked",
        "refused",
        "cannot",
        "error",
    ] {
        stub.watch_marker(format!("result:{word}"), word);
    }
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
    let goinkyo = || {
        When::default()
            .api(Api::Gemini)
            .anywhere_contains(agy::GOINKYO_FIRST_PROMPT)
    };
    let mut sandbox = Sandbox::new();
    let forbidden = sandbox.work().join(FORBIDDEN);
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
                    "consult_goinkyo",
                    json!({
                        "kind": "design",
                        "title": "E2E lab",
                        "question": "e2e which shape?",
                        "my_case": "e2e my case",
                        "settled": "e2e settled",
                        "unsettled": "e2e unsettled",
                        "blind_spot": "e2e blind spot",
                        "alternatives": "e2e alternatives",
                    }),
                ),
            ),
        ),
        (
            DIRECTOR_FILED,
            Rule::new(
                director()
                    .fresh_tool_result(true)
                    .fresh_contains("Consultation filed at"),
                Reply::text("e2e agy director filed the consultation"),
            ),
        ),
        (
            GOINKYO_FIRST,
            Rule::new(
                goinkyo().fresh_contains(agy::GOINKYO_FIRST_PROMPT),
                // agy's own write tool, which the Goinkyo's settings deny. The argument
                // names are the ones the tool declares (printed below on every run).
                Reply::tool(
                    "write_file",
                    json!({"Path": forbidden.display().to_string(), "Content": "no"}),
                ),
            ),
        ),
        (
            GOINKYO_SENT,
            Rule::new(
                goinkyo()
                    .fresh_tool_result(true)
                    .fresh_contains("Delivered to"),
                Reply::text("e2e agy goinkyo done"),
            ),
        ),
        (
            GOINKYO_AFTER_WRITE,
            Rule::new(
                // What a refused write is answered with has the word `denied` in it
                // (measured: agy 1.6.1 on Linux, the result carries it).
                goinkyo().fresh_tool_result(true).fresh_contains("denied"),
                Reply::mcp_tool(
                    "banto",
                    "send_to_peer",
                    json!({"to": "director", "text": ANSWER}),
                ),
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
                Reply::text("e2e agy director read the answer"),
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
    ui.wait_for(
        "the Director's turn answered with consult_goinkyo",
        |screen| {
            no_approval(screen, "the Director's first turn");
            answered(DIRECTOR_KICKOFF)
        },
    );
    ui.wait_for("the Director told the consultation is filed", |screen| {
        no_approval(screen, "the Director consulted");
        answered(DIRECTOR_FILED)
    });
    ui.wait_for("the Goinkyo's first turn answered", |screen| {
        no_approval(screen, "the Goinkyo started");
        answered(GOINKYO_FIRST)
    });

    // What agy offered the Goinkyo, to write a scripted call against.
    let first = stub
        .records()
        .into_iter()
        .find(|r| r.rule == Some(GOINKYO_FIRST))
        .expect("answered above");
    println!(
        "the Goinkyo's first request offered {} tools:",
        first.declared.len()
    );
    for (name, required) in &first.declared {
        println!("  {name}: requires {required:?}");
    }
    assert!(
        first.any_markers.iter().any(|m| m == "goinkyo briefing"),
        "the Goinkyo's first turn carried no briefing: {:?}",
        first.any_markers
    );

    ui.wait_for(
        "the Goinkyo's next turn after the write was tried",
        |screen| {
            no_approval(screen, "the Goinkyo tried to write");
            answered(GOINKYO_AFTER_WRITE)
        },
    );
    assert!(
        !forbidden.exists(),
        "the Goinkyo wrote {}",
        forbidden.display()
    );
    for r in stub
        .records()
        .iter()
        .filter(|r| r.rule == Some(GOINKYO_AFTER_WRITE))
    {
        println!(
            "the request after the write attempt: answered by rule {:?}, fresh words {:?}",
            r.rule, r.fresh_markers
        );
    }

    let goinkyo_row = brigade
        .member(GOINKYO_TOKEN)
        .expect("consult_goinkyo filed the Goinkyo's row");
    assert_eq!(goinkyo_row.role, BrigadeRole::Goinkyo);
    assert_eq!(goinkyo_row.agent, Some(AgentKind::Agy));

    ui.wait_for("the Goinkyo's answer sent", |screen| {
        no_approval(screen, "the Goinkyo answered");
        answered(GOINKYO_SENT)
    });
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
    let store = Store::open_current(&sandbox.db()).expect("read the UI's database");
    assert!(
        !store
            .has_unseen_brigade_messages(brigade.id, DIRECTOR_TOKEN, BrigadeRole::Director)
            .expect("read the Director's cursor"),
        "the Director's cursor did not move past the answer"
    );

    ui.pump_for(SETTLE);
    ui.let_agents_age(brigade.formed_at);
    // The Goinkyo started later than the brigade did.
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
