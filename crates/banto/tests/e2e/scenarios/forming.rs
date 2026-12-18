//! `B` on a session the real Claude made: banto forms a brigade on it, opens the
//! Director's pane and a Worker's with its default arguments, records both
//! sessions, and a message relayed to the Worker gives it a turn that its tile
//! shows going busy and back to idle.

use std::collections::BTreeMap;
use std::time::Duration;

use banto_core::engine::RELAY_NUDGE_LINE;
use banto_core::model::{DIRECTOR_TOKEN, PtyExitReason};
use serde_json::json;

use crate::brigade::{Brigade, tile_word};
use crate::claude;
use crate::driver::{Key, Place, Ui};
use crate::env::{Agents, Sandbox};
use crate::stub::{Api, Reply, Rule, Stub, When};

const SOURCE_PROMPT: &str = "e2e source session prompt 5170";
const SOURCE_REPLY: &str = "e2e source reply 8823";
const WORKER_REPLY: &str = "e2e worker reply 3946";
const MESSAGE: &str = "e2e message to the worker 7718";
/// How long the stub holds its answer to the Worker's turn: long enough for
/// the tile to show the turn whenever the screen is read.
const TURN_HOLD: Duration = Duration::from_secs(3);
const WORKER: &str = "worker-1";

#[test]
fn b_forms_a_brigade_on_a_real_claude_session_and_a_relayed_turn_goes_busy_then_idle() {
    let Some(claude_exe) = claude::find() else {
        return;
    };
    let stub = Stub::start().expect("start the stub");
    stub.add_rule(Rule::new(
        When::default()
            .api(Api::Messages)
            .fresh_contains(SOURCE_PROMPT),
        Reply::text(SOURCE_REPLY),
    ));
    let relay_rule = 1;
    stub.add_rule(
        Rule::new(
            When::default()
                .api(Api::Messages)
                .fresh_contains(RELAY_NUDGE_LINE)
                // The Worker's own MCP server, from the config banto hands it, is
                // connected by the time it is woken.
                .tool_offered("mcp__banto__check_messages"),
            Reply::text(WORKER_REPLY),
        )
        .delayed(TURN_HOLD),
    );
    let mut sandbox = Sandbox::new();
    claude::prepare(&mut sandbox, &stub);
    sandbox.set_agents(&Agents {
        binaries: vec![("claude", claude_exe.clone())],
        ..Agents::default()
    });
    let source = claude::session_from_one_turn(&sandbox, &claude_exe, SOURCE_PROMPT, SOURCE_REPLY);

    let mut ui = Ui::start(&sandbox);
    // The session's only row, titled by its prompt, selected by being the only one.
    ui.wait_for("the source session, alone in the list", |screen| {
        Place::List.shown(screen) && screen.contains("[1/1]") && screen.contains("e2e source")
    });
    let brigade = Brigade::form(&mut ui, &sandbox, &source);
    assert_eq!(brigade.tokens(), [DIRECTOR_TOKEN, WORKER]);
    assert_eq!(brigade.session_of(&mut ui, DIRECTOR_TOKEN), source);
    assert_ne!(brigade.session_of(&mut ui, WORKER), source);
    stub.watch_marker(
        "worker briefing",
        format!("You are {WORKER}, a Worker in banto brigade {}", brigade.id),
    );
    // On Windows the members' servers are handed the operator's own agy home:
    // banto finds it from the user's profile, which no variable moves. Nothing
    // in this scenario may show anything from there; the path itself stands in
    // for what is under it.
    let gemini = brigade
        .server_arg(&sandbox, WORKER, "--gemini-home")
        .filter(|home| !std::path::Path::new(home).starts_with(sandbox.root()));
    if let Some(home) = &gemini {
        eprintln!("the members' servers were handed an agy home outside the world");
        stub.watch_marker("real agy home", home.clone());
        stub.watch_marker("real agy home", home.replace('\\', "/"));
    }
    let shows_real_home = |text: &str| {
        gemini
            .as_ref()
            .is_some_and(|home| text.contains(home) || text.contains(&home.replace('\\', "/")))
    };

    // A pane's agent reads busy for a moment as it starts, before any turn.
    ui.wait_for("the Worker's tile idle", |screen| {
        tile_word(screen, WORKER) == Some("idle")
    });
    let delivered = brigade.call_as_director(
        &sandbox,
        "send_to_peer",
        json!({"to": WORKER, "text": MESSAGE}),
    );
    assert_eq!(delivered, format!("Delivered to {WORKER}."));
    assert!(!shows_real_home(&delivered));
    ui.wait_for("the Worker's tile busy with the relayed turn", |screen| {
        tile_word(screen, WORKER) == Some("busy")
    });
    ui.wait_for("the Worker's tile idle after the stub answered", |screen| {
        let answered = stub
            .records()
            .iter()
            .any(|record| record.rule == Some(relay_rule));
        answered && tile_word(screen, WORKER) == Some("idle")
    });
    assert!(!shows_real_home(&ui.text()));

    ui.let_agents_age(brigade.formed_at);
    ui.press(Place::Pane, Key::F(2), "the list with the keys", |screen| {
        Place::List.shown(screen)
    });
    assert_eq!(
        ui.press_to_exit(Place::List, Key::Char('q')),
        PtyExitReason::Code(0)
    );

    let records = stub.records();
    let mut kinds = BTreeMap::new();
    for record in &records {
        *kinds
            .entry(format!(
                "{:?} {:?} {}",
                record.api, record.kind, record.answered
            ))
            .or_insert(0) += 1;
    }
    eprintln!("requests the stub took: {kinds:?}");
    eprintln!("{}", stub.describe_unscripted());
    let turn = records
        .iter()
        .find(|record| record.rule == Some(relay_rule))
        .expect("the relayed turn reached the stub");
    assert!(
        turn.any_markers
            .iter()
            .any(|marker| marker == "worker briefing"),
        "the Worker's turn carried no briefing: {:?}",
        turn.any_markers
    );
    // banto's default Worker model, as the Worker's agent resolved it.
    assert!(
        turn.model
            .as_deref()
            .is_some_and(|model| model.contains("sonnet")),
        "{:?}",
        turn.model
    );
    assert!(
        records.iter().all(|record| !record
            .any_markers
            .iter()
            .any(|marker| marker == "real agy home")),
        "a request carried the real agy home"
    );
    assert!(stub.proxy_hits().is_empty(), "{:?}", stub.proxy_hits());
}
