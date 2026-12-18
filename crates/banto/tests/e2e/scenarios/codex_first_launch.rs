//! A Brigade with Codex members, formed from a `CODEX_HOME` that holds no record
//! that banto's `SessionStart` hook is trusted: the way the operator meets Codex
//! the first time.
//!
//! The first `B` is answered by banto with its trust modal, which opens a pane
//! of Codex's own startup (`codex_trust::trust_argv`). Codex asks "Hooks need
//! review" there, the answer is stored in the `CODEX_HOME`'s `config.toml`, and
//! the pane is ended with banto's keys (nothing is typed into Codex's input).
//! The Brigade is not formed by that `B`; the next one forms it. That second `B`
//! is the verdict: a Director and a Worker open, the hook runs and records the
//! Worker's briefing, and the first prompt in the launch's argv starts its first
//! turn.

use std::path::Path;
use std::time::Duration;

use crate::driver::{Key, Place, Ui};
use crate::env::Sandbox;
use crate::real_agents::{command, find_executable, report, run, skip_or_fail, write_codex_config};
use crate::stub::{Api, Reply, Rule, Stub, When};

const SEED_PROMPT: &str = "e2e seed prompt 5521";
const SEED_REPLY: &str = "e2e-seed-reply-7310";
/// The first message banto gives a Codex Worker in its launch's argv
/// (`launch::AgentLaunch`), which is not typed by anything.
const WORKER_FIRST_PROMPT: &str = "This pane just started as a brigade member";
const WORKER_FIRST_REPLY: &str = "e2e-worker-first-turn-8842";
/// The start of the Worker briefing the hook hands Codex as `additionalContext`.
const BRIEFING_START: &str = "You are worker-1, a Worker in banto brigade";

const ENTER: Key = Key::Char('\r');
const PREFIX: Key = Key::Char('\x02');

/// The scenario's `config.toml`: Codex is the only product, and its binary is the
/// one found on `PATH` (the world's `PATH` has system directories only).
fn write_banto_config(sb: &Sandbox, codex: &Path) {
    let mut binaries = toml::Table::new();
    for product in ["claude", "agy"] {
        binaries.insert(
            product.to_string(),
            toml::Value::String(sb.absent_binary(product).display().to_string()),
        );
    }
    binaries.insert(
        "codex".to_string(),
        toml::Value::String(codex.display().to_string()),
    );
    let mut config = toml::Table::new();
    config.insert(
        "agents".to_string(),
        toml::Value::String("codex".to_string()),
    );
    config.insert("agent_binaries".to_string(), toml::Value::Table(binaries));
    std::fs::write(
        sb.config(),
        toml::to_string(&config).expect("a table of strings"),
    )
    .expect("write the config file");
}

/// The proxy variables the agents inherit from banto: anything that honours one
/// reaches the stub's refusing proxy, which records where it was going.
fn proxy_env(stub: &Stub) -> Vec<(String, String)> {
    let proxy = stub.proxy_url();
    let mut env: Vec<(String, String)> = ["HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy"]
        .iter()
        .map(|name| (name.to_string(), proxy.clone()))
        .collect();
    env.push(("NO_PROXY".to_string(), "127.0.0.1,localhost".to_string()));
    env
}

/// What Codex printed after `Error:`, taken from the pane's columns of a frame:
/// the pane's text wraps at its width, so a continuation row joins the line
/// without a space.
fn codex_error(screen: &str) -> Option<String> {
    let rows: Vec<&str> = screen.lines().collect();
    let at = rows.iter().position(|row| row.contains("Error:"))?;
    let first = &rows[at][rows[at].find("Error:")?..];
    let mut words = first.trim_end_matches(['\u{2502}', ' ']).to_string();
    if let Some((_, pane)) = rows
        .get(at + 1)
        .and_then(|next| next.split_once("\u{2502}\u{2502}"))
    {
        words.push_str(pane.trim_end_matches(['\u{2502}', ' ']));
    }
    Some(words)
}

/// What the briefing columns of the Brigade's members hold, read from outside
/// banto: `(member, briefed_at_ms, briefed_session_id)`.
fn briefings(sb: &Sandbox) -> Vec<(String, Option<i64>, Option<String>)> {
    let conn =
        rusqlite::Connection::open_with_flags(sb.db(), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .expect("open banto's database read-only");
    let mut statement = conn
        .prepare("SELECT member_token, briefed_at_ms, briefed_session_id FROM brigade_members")
        .expect("prepare the members query");
    statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .expect("query the members")
        .map(|row| row.expect("read a member row"))
        .collect()
}

#[test]
fn a_codex_brigade_forms_once_the_hook_is_trusted_in_the_trust_pane() {
    let Some(codex) = find_executable("codex") else {
        return skip_or_fail("codex", "no codex executable on PATH");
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
            .fresh_contains(WORKER_FIRST_PROMPT),
        Reply::text(WORKER_FIRST_REPLY),
    ));

    // The conversation the Brigade is formed on: made by Codex itself, with its
    // prompt on the command line, in a home that has no trust record.
    let sb = Sandbox::new();
    write_codex_config(&sb, &stub);
    let mut seed = command(&sb, &codex, &stub);
    seed.args(["exec", "--skip-git-repo-check", SEED_PROMPT]);
    let outcome = run(seed);
    let why = report(&outcome, &stub);
    assert_eq!(outcome.code, Some(0), "{why}");
    assert!(outcome.stdout.contains(SEED_REPLY), "{why}");
    write_banto_config(&sb, &codex);

    let mut ui = Ui::start_with(&sb, &proxy_env(&stub));
    ui.wait_for("the seeded Codex session in the list", |screen| {
        Place::List.shown(screen) && screen.contains(SEED_PROMPT)
    });

    // First `B`: banto does not form the Brigade; it asks to open the trust pane.
    ui.press(
        Place::List,
        Key::Char('B'),
        "banto's Codex hook trust modal",
        |screen| screen.contains("Codex Hook Trust"),
    );
    ui.send(ENTER);

    // Codex draws its input first and the hook review a moment later (measured:
    // 143 ms and 206-268 ms after the pane opened), so a wait for "the review or
    // the input" ends on the input and misses the question. The home has no trust
    // record, so the review is waited for; a Codex that no longer asks fails
    // here, which is the first launch no longer being the one this scenario
    // exercises.
    //
    // A Codex that rejects banto's hook override (an unknown field in it) prints
    // why and exits within a second, and banto drops the pane with it: the words
    // are on screen for a frame or two, so they are kept as they pass.
    const DIALOG: &str = "Hooks need review";
    const INPUT: &str = "Ask Codex to do anything";
    let said = std::cell::RefCell::new(String::new());
    ui.wait_for(
        "Codex's hook review, or the end of the trust pane",
        |screen| {
            if said.borrow().is_empty()
                && let Some(words) = codex_error(screen)
            {
                *said.borrow_mut() = words;
            }
            screen.contains(DIALOG) || screen.contains("session ended:")
        },
    );
    let screen = ui.text();
    assert!(
        screen.contains(DIALOG),
        "the trust pane ended before Codex asked about the hook.\nbanto said: {}\nCodex printed: {}",
        screen
            .lines()
            .find(|line| line.contains("session ended:"))
            .unwrap_or("(nothing)")
            .trim(),
        if said.borrow().is_empty() {
            "(nothing seen)".to_string()
        } else {
            said.borrow().clone()
        }
    );
    // `2` moves the selection to "Trust all and continue"; Enter takes it.
    ui.send(Key::Char('2'));
    ui.wait_for("the selection on \"Trust all and continue\"", |screen| {
        screen.contains("\u{203a} 2. Trust all and continue")
    });
    ui.send(ENTER);
    ui.wait_for("Codex at its input after the answer", |screen| {
        !screen.contains(DIALOG) && screen.contains(INPUT)
    });

    // End the trust pane with banto's keys: the prefix chord, `x`, and Enter on
    // the confirmation.
    ui.send(PREFIX);
    ui.wait_for("the prefix chord armed", |screen| {
        screen.contains("prefix: Esc cancel")
    });
    ui.send(Key::Char('x'));
    ui.wait_for("the end-session confirmation", |screen| {
        screen.contains("End Session")
    });
    ui.send(ENTER);
    ui.wait_for("the trust pane gone", |screen| !screen.contains(INPUT));

    // Second `B`: the Brigade forms. A Director and a Worker open, and the
    // Worker's first turn runs on the prompt in its launch.
    ui.press(
        Place::List,
        Key::Char('B'),
        "the Director and the Worker as panes",
        |screen| screen.contains("worker-1") && screen.contains("director"),
    );
    ui.wait_for("the Worker's first turn answered", |screen| {
        screen.contains(WORKER_FIRST_REPLY)
    });
    let briefed = stub.wait_for_request(Duration::from_secs(30), |r| {
        r.any_markers.iter().any(|label| label == "briefing")
    });
    assert!(
        briefed.is_some(),
        "no request carried the Worker's briefing, so the hook did not hand it over\n{}",
        stub.describe_unscripted()
    );
    let members = briefings(&sb);
    let worker = members
        .iter()
        .find(|(member, ..)| member == "worker-1")
        .unwrap_or_else(|| panic!("no worker-1 row: {members:?}"));
    assert!(
        worker.1.is_some() && worker.2.is_some(),
        "the Worker's briefing was not recorded: {members:?}"
    );
}
