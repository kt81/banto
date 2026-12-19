//! One relay round trip between Codex members, with no keystroke into an agent:
//! a message put into the brigade from outside as the Director reaches the
//! Worker, banto wakes the Worker through Codex's own queue (`codex queue`,
//! never the pane's input), the Worker reads it and answers, and the answer
//! wakes the Director the same way. Judged by the woken turns carrying the
//! wake line, the Worker's cursor having moved, and the Director's read
//! holding the Worker's answer.
//!
//! The Director is a resumed session, so no first prompt starts it and its
//! briefing is not recorded when its pane opens: the hook runs at a turn. Its
//! first turn in banto is the wake, which must carry the briefing and leave it
//! recorded under the resumed session.

use std::collections::BTreeMap;
use std::time::Duration;

use banto_core::engine::RELAY_NUDGE_LINE;
use banto_core::model::{BrigadeRole, DIRECTOR_TOKEN, PtyExitReason};
use banto_io::codex_home::CodexHome;
use banto_io::store::Store;
use serde_json::json;

use crate::brigade::{Brigade, tile_word};
use crate::codex;
use crate::driver::{Key, Place, Ui};
use crate::env::{Agents, Sandbox};
use crate::stub::{Api, Reply, Rule, Stub, When};

const SEED_PROMPT: &str = "e2e codex director seed 6093";
const SEED_REPLY: &str = "e2e-codex-seed-reply-2718";
const WORKER_FIRST_REPLY: &str = "e2e-codex-worker-first-4410";
const MESSAGE: &str = "e2e message to the codex worker 5172";
const ANSWER: &str = "e2e answer to the codex director 8635";
const WORKER: &str = "worker-1";
/// How long both tiles must read idle, with no look at them that does not,
/// before the scenario goes on to quit: the end of a woken turn (see the wait
/// that uses it).
const SETTLED: Duration = Duration::from_secs(1);

/// Codex offers an MCP server's tools inside a namespace named for the server,
/// and a call names it. Measured with Codex 0.178.0: a call under another
/// namespace never reaches banto's server, and the Worker's read stays empty.
const NAMESPACE: &str = "mcp__banto";

/// The rules, by the order they are added.
const SEED_TURN: usize = 0;
const WORKER_FIRST: usize = 1;
const WORKER_WOKEN: usize = 2;
const WORKER_READ: usize = 3;
const WORKER_SENT: usize = 4;
const DIRECTOR_WOKEN: usize = 5;
const DIRECTOR_READ: usize = 6;

#[test]
fn a_message_to_a_codex_worker_is_answered_and_the_answer_wakes_the_codex_director() {
    let Some(codex) = codex::find() else {
        return;
    };
    let stub = Stub::start().expect("start the stand-in model endpoint");
    stub.watch_marker("director briefing", "You are the Director of banto brigade");
    // A member is told by its own history: the Worker's holds the first prompt
    // banto gave it, the Director's the conversation it was formed on. Neither
    // depends on a briefing, which the Director's first turn is to bring.
    let worker = || {
        When::default()
            .api(Api::Responses)
            .anywhere_contains(codex::WORKER_FIRST_PROMPT)
    };
    let director = || {
        When::default()
            .api(Api::Responses)
            .anywhere_contains(SEED_PROMPT)
    };
    let script = [
        (
            SEED_TURN,
            Rule::new(
                When::default()
                    .api(Api::Responses)
                    .fresh_contains(SEED_PROMPT),
                Reply::text(SEED_REPLY),
            ),
        ),
        (
            WORKER_FIRST,
            Rule::new(
                worker().fresh_contains(codex::WORKER_FIRST_PROMPT),
                Reply::text(WORKER_FIRST_REPLY),
            ),
        ),
        (
            WORKER_WOKEN,
            Rule::new(
                worker()
                    .fresh_contains(RELAY_NUDGE_LINE)
                    .fresh_tool_result(false),
                Reply::tool_in(NAMESPACE, "check_messages", json!({})),
            ),
        ),
        (
            WORKER_READ,
            Rule::new(
                worker().fresh_tool_result(true).fresh_contains(MESSAGE),
                Reply::tool_in(NAMESPACE, "send_to_peer", json!({"text": ANSWER})),
            ),
        ),
        (
            WORKER_SENT,
            Rule::new(
                worker()
                    .fresh_tool_result(true)
                    .fresh_contains("Delivered to your Director."),
                Reply::text("e2e worker done"),
            ),
        ),
        (
            DIRECTOR_WOKEN,
            Rule::new(
                director()
                    .fresh_contains(RELAY_NUDGE_LINE)
                    .fresh_tool_result(false),
                Reply::tool_in(NAMESPACE, "check_messages", json!({})),
            ),
        ),
        (
            DIRECTOR_READ,
            Rule::new(
                director().fresh_tool_result(true).fresh_contains(ANSWER),
                Reply::text("e2e director done"),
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

    let mut sb = Sandbox::new();
    codex::prepare(&mut sb, &stub);
    let seed = codex::session_from_one_turn(&sb, &codex, &stub, SEED_PROMPT, SEED_REPLY);
    sb.set_agents(&Agents {
        listed: "codex",
        binaries: vec![("codex", codex.clone())],
    });
    let home = CodexHome::new(sb.codex_home());

    let mut ui = Ui::start(&sb);
    ui.wait_for("the seeded Codex session in the list", |screen| {
        Place::List.shown(screen) && screen.contains(SEED_PROMPT)
    });
    codex::trust_hook_in_trust_pane(&mut ui, &sb, &codex, &home);
    let brigade = Brigade::form(&mut ui, &sb, &seed);
    assert_eq!(brigade.tokens(), [DIRECTOR_TOKEN, WORKER]);

    let answered = |rule: usize| stub.records().iter().any(|r| r.rule == Some(rule));
    let both_idle = |screen: &str| {
        tile_word(screen, DIRECTOR_TOKEN) == Some("idle")
            && tile_word(screen, WORKER) == Some("idle")
    };
    ui.wait_for(
        "the Worker's first turn over, both members idle",
        |screen| answered(WORKER_FIRST) && both_idle(screen),
    );
    // The resumed Director has had no turn, so the hook has not run for it.
    let director_row = brigade.member(DIRECTOR_TOKEN).expect("the Director's row");
    assert_eq!(director_row.briefed_at, None);

    assert_eq!(
        brigade.call_as_director(&sb, "send_to_peer", json!({"to": WORKER, "text": MESSAGE}),),
        format!("Delivered to {WORKER}.")
    );
    ui.wait_for(
        "the Worker woken by the queue, calling check_messages",
        |_| answered(WORKER_WOKEN),
    );
    ui.wait_for("the Worker's answer sent to the Director", |_| {
        answered(WORKER_SENT)
    });
    let store = Store::open_current(&sb.db()).expect("read the UI's database");
    assert!(
        !store
            .has_unseen_brigade_messages(brigade.id, WORKER, BrigadeRole::Worker)
            .expect("read the Worker's cursor"),
        "the Worker's cursor did not move past the message"
    );
    ui.wait_for(
        "the Director woken by the queue, calling check_messages",
        |_| answered(DIRECTOR_WOKEN),
    );
    ui.wait_for("the Director's read holding the answer", |_| {
        answered(DIRECTOR_READ)
    });
    // Idle on the screen right after the stand-in's last answer proves nothing.
    // The Director's woken turn is two requests the stand-in answers at once;
    // measured on Linux, the tile read busy only after the second answer was
    // recorded and was idle again 100 to 160 ms later, so the idle still on the
    // screen from before the turn passed the wait above while the turn was
    // ending. A quit there is asked about the Director as busy once banto has
    // seen it work, which is right. A second with no look that is not idle is
    // several times that tail.
    ui.wait_calm(
        "both members idle and staying so after the Director's read",
        SETTLED,
        both_idle,
    );

    // The wake was the Director's first turn: the hook ran for it, handed over
    // the briefing and recorded it under the session it resumed.
    let woken = stub
        .records()
        .into_iter()
        .find(|r| r.rule == Some(DIRECTOR_WOKEN))
        .expect("answered above");
    assert!(
        woken.any_markers.iter().any(|m| m == "director briefing"),
        "the Director's first turn did not carry its briefing: {:?}",
        woken.any_markers
    );
    ui.wait_for("the Director's briefing recorded by the hook", |_| {
        brigade.member(DIRECTOR_TOKEN).is_some_and(|member| {
            member.briefed_at.is_some() && member.briefed_session_id.as_ref() == Some(&seed)
        })
    });

    ui.let_agents_age(brigade.formed_at);
    ui.press(Place::Pane, Key::F(2), "the list with the keys", |screen| {
        Place::List.shown(screen)
    });
    // The Director was woken a moment ago, and banto counts a member it woke as
    // "nudged", not idle, for a few seconds after the wake and until it has
    // judged it, a look at the relay behind the turn (`prompted_recently` in the
    // engine). Measured once: `q` right after the Director's read was asked
    // about the Director, and the question was gone within a quarter of a
    // second. Any pane it names must be for that reason.
    let (seen, exit) = ui.quit_answering_seen(Place::List, Key::Char('q'));
    let asked = seen.as_ref().map(|(line, _)| line);
    if let Some((question, screen)) = &seen {
        let reasons: Vec<&str> = question
            .split('(')
            .skip(1)
            .filter_map(|rest| rest.split_once(')').map(|(word, _)| word))
            .collect();
        assert!(
            !reasons.is_empty() && reasons.iter().all(|word| *word == "nudged"),
            "banto asked about a pane for another reason: {question}\n\
             tiles when it asked: {DIRECTOR_TOKEN} {:?}, {WORKER} {:?}",
            tile_word(screen, DIRECTOR_TOKEN),
            tile_word(screen, WORKER),
        );
    }
    println!("banto's quit question: {asked:?}");
    assert_eq!(exit, PtyExitReason::Code(0));

    let mut kinds = BTreeMap::new();
    for record in stub.records() {
        *kinds
            .entry(format!(
                "{:?} {:?} {}",
                record.api, record.kind, record.answered
            ))
            .or_insert(0) += 1;
    }
    println!("requests: {kinds:?}\n{}", stub.describe_unscripted());
    let unknown = codex::unknown_hosts(&stub);
    assert!(
        unknown.is_empty(),
        "a destination Codex did not use before: {unknown:?}"
    );
}
