//! A Claude Worker whose waiter process is gone: mail for it wakes nothing, and
//! banto says `unread mail` on its tile, in `brigade_status` and to the sender
//! until the Worker reads it. The waiter (`banto _wake`) is ended the way the
//! operating system would end it, and the Worker reads the mail after a line
//! typed into its pane, whose turn arms a new waiter.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use banto_core::engine::RELAY_NUDGE_LINE;
use banto_core::model::{DIRECTOR_TOKEN, PtyExitReason};
use banto_core::unread_mail::ARMING_GRACE;
use serde_json::json;

use crate::brigade::{Brigade, tile_word};
use crate::claude;
use crate::driver::{Key, Place, Ui};
use crate::env::{Agents, Sandbox};
use crate::stub::{Api, Reply, Rule, Stub, When};

const SOURCE_PROMPT: &str = "e2e source session prompt 6112";
const SOURCE_REPLY: &str = "e2e source reply 2204";
const MESSAGE: &str = "e2e message nobody is woken for 9043";
const TYPED: &str = "e2e line typed to the worker 5571";
const WORKER: &str = "worker-1";

/// Whether `token`'s tile carries the mark beside its activity word.
fn marked(screen: &str, token: &str) -> bool {
    let label = format!("\u{250c} {token} ");
    screen.lines().any(|line| {
        line.find(&label).is_some_and(|at| {
            let title = &line[at..];
            title[..title.find('\u{2510}').unwrap_or(title.len())].contains("\u{b7} unread mail")
        })
    })
}

/// The pids of the Worker's waiters in the world whose database is `db`: by
/// command line, so that no other banto's waiter is ever among them.
#[cfg(unix)]
fn waiters(db: &Path) -> Vec<u32> {
    let out = Command::new("ps")
        .args(["-Aww", "-o", "pid=,args="])
        .output()
        .expect("run ps");
    let db = db.to_str().expect("a UTF-8 path");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|line| line.contains(" _wake ") && line.contains(db))
        .filter(|line| line.ends_with(&format!("--member {WORKER}")))
        .filter_map(|line| line.split_whitespace().next()?.parse().ok())
        .collect()
}

#[cfg(windows)]
fn waiters(db: &Path) -> Vec<u32> {
    let db = db.to_str().expect("a UTF-8 path").replace('\'', "''");
    let script = format!(
        "Get-CimInstance Win32_Process | Where-Object {{ $_.CommandLine -and \
         $_.CommandLine.Contains(' _wake ') -and $_.CommandLine.Contains('{db}') -and \
         $_.CommandLine.TrimEnd().EndsWith('{WORKER}') }} | ForEach-Object ProcessId"
    );
    let out = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .expect("run powershell");
    assert!(out.status.success(), "{out:?}");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| line.trim().parse().ok())
        .collect()
}

fn kill(pid: u32) {
    let pid = pid.to_string();
    #[cfg(unix)]
    let status = Command::new("kill").args(["-9", &pid]).status();
    #[cfg(windows)]
    let status = Command::new("taskkill").args(["/F", "/PID", &pid]).status();
    println!("killed waiter {pid}: {status:?}");
}

#[test]
fn mail_for_a_worker_whose_waiter_was_killed_shows_as_unread_until_it_is_read() {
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
    stub.add_rule(Rule::new(
        worker().fresh_contains(TYPED),
        Reply::text("e2e worker heard the line"),
    ));
    stub.add_rule(Rule::new(
        worker()
            .fresh_contains(RELAY_NUDGE_LINE)
            .fresh_tool_result(false),
        Reply::tool("mcp__banto__check_messages", json!({})),
    ));
    stub.add_rule(Rule::new(
        worker().fresh_tool_result(true).fresh_contains(MESSAGE),
        Reply::text("e2e worker read it"),
    ));

    ui.wait_for("both tiles idle", |screen| {
        tile_word(screen, DIRECTOR_TOKEN) == Some("idle")
            && tile_word(screen, WORKER) == Some("idle")
    });
    let mut pids = Vec::new();
    ui.wait_for("the Worker's waiter", |_| {
        pids = waiters(&sandbox.db());
        !pids.is_empty()
    });
    pids.into_iter().for_each(kill);
    ui.wait_for("no waiter of the Worker's left", |_| {
        waiters(&sandbox.db()).is_empty()
    });
    // A younger pane is not judged yet.
    ui.pump_for(ARMING_GRACE.saturating_sub(brigade.formed_at.elapsed()) + Duration::from_secs(1));

    let delivered = brigade.call_as_director(
        &sandbox,
        "send_to_peer",
        json!({"to": WORKER, "text": MESSAGE}),
    );
    assert_eq!(delivered, format!("Delivered to {WORKER}."));
    ui.wait_for("`unread mail` on the Worker's tile", |screen| {
        marked(screen, WORKER)
    });
    assert!(!marked(&ui.text(), DIRECTOR_TOKEN));
    let status = brigade.call_as_director(&sandbox, "brigade_status", json!({}));
    assert!(
        status.contains("unread mail that banto is not waking it for"),
        "{status}"
    );
    let again = brigade.call_as_director(
        &sandbox,
        "send_to_peer",
        json!({"to": WORKER, "text": "and again"}),
    );
    assert!(
        again.contains("has earlier mail that no wake got it to read"),
        "{again}"
    );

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
    ui.type_line(TYPED);
    ui.wait_for("the mail read and the mark gone", |screen| {
        stub.records().iter().any(|record| record.rule == Some(3))
            && !marked(screen, WORKER)
            && tile_word(screen, WORKER) == Some("idle")
    });
    let status = brigade.call_as_director(&sandbox, "brigade_status", json!({}));
    assert!(!status.contains("unread mail that banto"), "{status}");

    ui.let_agents_age(brigade.formed_at);
    ui.press(Place::Pane, Key::F(2), "the list with the keys", |screen| {
        Place::List.shown(screen)
    });
    // banto asks first: the typed turn can end before it has read the Worker as
    // busy, and the Worker is then not known to be idle.
    let (_, exit) = ui.quit_answering(Place::List, Key::Char('q'));
    assert_eq!(exit, PtyExitReason::Code(0));
}
