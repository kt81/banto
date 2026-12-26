//! A Claude Worker whose woken turn is cut with Esc before it reads its mail.
//! Such a turn ends without `Stop`, so the waiter that wakes the Worker for the
//! next message is the one its prompt started.

use std::time::Duration;

use banto_core::engine::RELAY_NUDGE_LINE;
use banto_core::model::{DIRECTOR_TOKEN, PtyExitReason};
use serde_json::json;

use crate::brigade::{Brigade, tile_word};
use crate::claude;
use crate::driver::{Key, Place, Ui};
use crate::env::{Agents, Sandbox};
use crate::stub::{Api, Reply, Rule, Stub, When};

const SOURCE_PROMPT: &str = "e2e source session prompt 2958";
const SOURCE_REPLY: &str = "e2e source reply 8113";
const MESSAGE: &str = "e2e message whose turn is cut 6620";
const SECOND: &str = "e2e message after the cut 3094";
const WORKER: &str = "worker-1";
/// Long enough for Esc to land while the model has not answered.
const ANSWER_HELD_FOR: Duration = Duration::from_secs(20);
/// The relay leaves a minute between two wakes of one member.
const NEXT_WAKE_WAIT: Duration = Duration::from_secs(120);

#[test]
fn a_worker_whose_woken_turn_was_cut_is_woken_for_the_next_message() {
    let Some(claude_exe) = claude::find() else {
        return;
    };
    let stub = Stub::start().expect("start the stub");
    stub.watch_marker("wake", RELAY_NUDGE_LINE);
    stub.add_rule(Rule::new(
        When::default()
            .api(Api::Messages)
            .fresh_contains(SOURCE_PROMPT),
        Reply::text(SOURCE_REPLY),
    ));
    let mut sandbox = Sandbox::new();
    claude::prepare(&mut sandbox, &stub);
    sandbox.set_agents(&Agents {
        binaries: vec![("claude", claude_exe.clone())],
        ..Agents::default()
    });
    std::fs::write(
        sandbox.claude_home().join("settings.json"),
        json!({"permissions": {"allow": ["mcp__banto"]}}).to_string(),
    )
    .expect("write Claude's settings.json");
    let source = claude::session_from_one_turn(&sandbox, &claude_exe, SOURCE_PROMPT, SOURCE_REPLY);

    let mut ui = Ui::start(&sandbox);
    ui.wait_for("the source session, alone in the list", |screen| {
        Place::List.shown(screen) && screen.contains("[1/1]") && screen.contains("e2e source")
    });
    let brigade = Brigade::form(&mut ui, &sandbox, &source);
    brigade.session_of(&mut ui, WORKER);
    let worker = || {
        When::default()
            .api(Api::Messages)
            .anywhere_contains(format!(
                "You are {WORKER}, a Worker in banto brigade {}",
                brigade.id
            ))
    };
    let woken = || {
        worker()
            .fresh_contains(RELAY_NUDGE_LINE)
            .fresh_tool_result(false)
    };
    let check = || Reply::tool("mcp__banto__check_messages", json!({}));
    stub.add_rule(Rule::new(woken(), check()).once().delayed(ANSWER_HELD_FOR));
    stub.add_rule(Rule::new(woken(), check()));
    stub.add_rule(Rule::new(
        worker().fresh_tool_result(true).fresh_contains(SECOND),
        Reply::text("e2e worker read both"),
    ));
    let answered = |rule: usize| stub.records().iter().any(|r| r.rule == Some(rule));

    ui.wait_for("both tiles idle", |screen| {
        tile_word(screen, DIRECTOR_TOKEN) == Some("idle")
            && tile_word(screen, WORKER) == Some("idle")
    });
    ui.press(
        Place::Pane,
        Key::F(3),
        "the next pane with the keys",
        |_| true,
    );
    ui.pump_for(Duration::from_secs(1));
    assert!(
        ui.reversed_runs().iter().any(|run| run.contains(WORKER)),
        "F3 did not reach the Worker: {:?}",
        ui.reversed_runs()
    );

    let send = |text: &str| {
        let delivered = brigade.call_as_director(
            &sandbox,
            "send_to_peer",
            json!({"to": WORKER, "text": text}),
        );
        assert!(
            delivered.starts_with(&format!("Delivered to {WORKER}.")),
            "{delivered}"
        );
    };
    send(MESSAGE);
    ui.wait_for("the woken turn", |screen| {
        stub.records()
            .iter()
            .any(|r| r.fresh_markers.iter().any(|m| m == "wake"))
            && tile_word(screen, WORKER) == Some("busy")
    });
    ui.tap(Key::Esc);
    ui.wait_for("the turn cut", |screen| {
        tile_word(screen, WORKER) == Some("idle")
    });
    assert!(!answered(3), "the cut turn read its mail");

    send(SECOND);
    ui.wait_for_within(NEXT_WAKE_WAIT, "a wake for the next message", |screen| {
        answered(3) && tile_word(screen, WORKER) == Some("idle")
    });

    ui.let_agents_age(brigade.formed_at);
    ui.press(Place::Pane, Key::F(2), "the list with the keys", |screen| {
        Place::List.shown(screen)
    });
    assert_eq!(
        ui.press_to_exit(Place::List, Key::Char('q')),
        PtyExitReason::Code(0)
    );
}
