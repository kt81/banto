//! One round trip of the relay between Claude members, with no keystroke into
//! either agent. A message put into the brigade from outside, through a second
//! copy of the Director's own MCP server (`banto _mcp`), wakes the Worker; the
//! Worker reads it with `check_messages` and answers with `send_to_peer`; the
//! answer wakes the Director, which reads it in turn. The tool calls are the
//! stub's script. banto is judged by what it alone could have done: the turn
//! each member was given carries banto's wake line, the answer the Director
//! read is the one the Worker sent, and the Worker's read cursor in the
//! database has moved past the message.
//!
//! The Worker runs in Claude's manual permission mode, with banto's tools on an
//! allow list in the world's Claude settings, which the Director reads too.

use std::collections::BTreeMap;

use banto_core::engine::RELAY_NUDGE_LINE;
use banto_core::model::{BrigadeRole, DIRECTOR_TOKEN, PtyExitReason};
use banto_io::store::Store;
use serde_json::json;

use crate::brigade::{Brigade, tile_word};
use crate::claude;
use crate::driver::{Key, Place, Ui};
use crate::env::{Agents, Sandbox};
use crate::stub::{Api, Reply, Rule, Stub, When};

const SOURCE_PROMPT: &str = "e2e source session prompt 7304";
const SOURCE_REPLY: &str = "e2e source reply 1587";
const MESSAGE: &str = "e2e message to the worker 3381";
const ANSWER: &str = "e2e answer to the director 4826";
const WORKER: &str = "worker-1";

/// The stub's rules, by the order they are added in; the source turn's is 0.
const WORKER_WOKEN: usize = 1;
const WORKER_READ: usize = 2;
const WORKER_SENT: usize = 3;
const DIRECTOR_WOKEN: usize = 4;
const DIRECTOR_READ: usize = 5;

#[test]
fn a_message_put_in_from_outside_is_answered_by_a_manual_worker_and_wakes_the_director() {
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
    let mut sandbox = Sandbox::new();
    claude::prepare(&mut sandbox, &stub);
    sandbox.set_agents(&Agents {
        binaries: vec![("claude", claude_exe.clone())],
        ..Agents::default()
    });
    sandbox.configure(|config| {
        let mut claude = toml::Table::new();
        claude.insert("worker_permission_mode".into(), "manual".into());
        let mut brigade = toml::Table::new();
        brigade.insert("claude".into(), toml::Value::Table(claude));
        config.insert("brigade".into(), toml::Value::Table(brigade));
    });
    // `mcp__banto` allows every tool of the server banto names `banto` in a
    // member's MCP config. Without it a manual member stops on an approval
    // prompt at its first call to one: docs/notes/claude-wake-spike-2026-11-23.md
    // ("Permission modes"), and in this world with 2.1.353 on Windows.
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
    assert_eq!(brigade.tokens(), [DIRECTOR_TOKEN, WORKER]);
    assert_eq!(brigade.session_of(&mut ui, DIRECTOR_TOKEN), source);
    brigade.session_of(&mut ui, WORKER);

    // Each member is told apart by the first words of its briefing.
    let worker = || {
        When::default()
            .api(Api::Messages)
            .anywhere_contains(format!(
                "You are {WORKER}, a Worker in banto brigade {}",
                brigade.id
            ))
    };
    let director = || {
        When::default()
            .api(Api::Messages)
            .anywhere_contains(format!(
                "You are the Director of banto brigade {}",
                brigade.id
            ))
    };
    let script = [
        (
            WORKER_WOKEN,
            Rule::new(
                worker()
                    .fresh_contains(RELAY_NUDGE_LINE)
                    .fresh_tool_result(false),
                Reply::tool("mcp__banto__check_messages", json!({})),
            ),
        ),
        (
            WORKER_READ,
            Rule::new(
                worker().fresh_tool_result(true).fresh_contains(MESSAGE),
                Reply::tool("mcp__banto__send_to_peer", json!({"text": ANSWER})),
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
                Reply::tool("mcp__banto__check_messages", json!({})),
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
            index,
            n + 1,
            "the rules' constants follow the order they are added in"
        );
        stub.add_rule(rule);
    }
    let answered = |rule: usize| {
        stub.records()
            .iter()
            .any(|record| record.rule == Some(rule))
    };
    let both_idle = |screen: &str| {
        tile_word(screen, DIRECTOR_TOKEN) == Some("idle")
            && tile_word(screen, WORKER) == Some("idle")
    };

    // banto wakes only a member it has read as idle, and a pane's agent reads
    // busy for a moment as it starts.
    ui.wait_for("both tiles idle", both_idle);
    let delivered = brigade.call_as_director(
        &sandbox,
        "send_to_peer",
        json!({"to": WORKER, "text": MESSAGE}),
    );
    assert_eq!(delivered, format!("Delivered to {WORKER}."));
    ui.wait_for("a turn of the Worker's that banto's wake began", |_| {
        answered(WORKER_WOKEN)
    });
    ui.wait_for("the Worker's answer delivered to the Director", |_| {
        answered(WORKER_SENT)
    });
    let store = Store::open_current(&sandbox.db()).expect("read the UI's database");
    assert!(
        !store
            .has_unseen_brigade_messages(brigade.id, WORKER, BrigadeRole::Worker)
            .expect("read the Worker's cursor"),
        "the Worker's read cursor did not move past the message"
    );
    ui.wait_for("a turn of the Director's that banto's wake began", |_| {
        answered(DIRECTOR_WOKEN)
    });
    ui.wait_for(
        "the Director's read holding the Worker's answer, and both tiles idle",
        |screen| answered(DIRECTOR_READ) && both_idle(screen),
    );

    ui.let_agents_age(brigade.formed_at);
    ui.press(Place::Pane, Key::F(2), "the list with the keys", |screen| {
        Place::List.shown(screen)
    });
    assert_eq!(
        ui.press_to_exit(Place::List, Key::Char('q')),
        PtyExitReason::Code(0)
    );

    let mut kinds = BTreeMap::new();
    for record in stub.records() {
        *kinds
            .entry(format!(
                "{:?} {:?} {}",
                record.api, record.kind, record.answered
            ))
            .or_insert(0) += 1;
    }
    eprintln!("requests the stub took: {kinds:?}");
    eprintln!("{}", stub.describe_unscripted());
    assert!(stub.proxy_hits().is_empty(), "{:?}", stub.proxy_hits());
}
