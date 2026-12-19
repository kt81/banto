//! A Plan open with no Planner row keeps its review: `o` on the reading screen
//! starts crit, and the ticks that read the brigade as having no Planner leave it
//! running. banto once stopped the review on every such tick, about a second after
//! it started, when only the Plan going should end it (`update_planner_observed`).
//!
//! The store never leaves an open Plan without its Planner's row: the row goes only
//! with its Plan (`Store::close_plan`). The run that met this had a data directory
//! seeded by hand, and this scenario seeds its Plan the same way. banto reads
//! "no Planner" only for a brigade whose Director has a pane (`decide_planner`), so
//! the brigade is formed with `B` on a session the real Claude made.

use std::time::{SystemTime, UNIX_EPOCH};

use banto_core::model::{BrigadeId, PtyExitReason};
use banto_io::status::SysinfoProbe;
use banto_io::store::{MemberNaming, Store};

use crate::brigade::Brigade;
use crate::claude;
use crate::crit::CritStandIn;
use crate::driver::{Key, Place, Ui};
use crate::env::{Agents, Sandbox};
use crate::panes;
use crate::stub::{Api, Reply, Rule, Stub, When};

const SOURCE_PROMPT: &str = "e2e source session prompt 6402";
const SOURCE_REPLY: &str = "e2e source reply 2219";
const PLAN_TITLE: &str = "e2e plan with no planner";
const PLAN_BODY: &str = "e2e plan body read with no planner 5531";
const WORKER: &str = "worker-1";
/// The name the scenario gives the Worker once crit is running: the tile shows it
/// only after a tick has read it, which is how the scenario knows a tick has run
/// since.
const TICK_MARK: &str = "e2e tick mark";

#[test]
fn a_plan_with_no_planner_keeps_the_review_o_started() {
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
    let crit = CritStandIn::install(&mut sandbox);
    sandbox.set_agents(&Agents {
        binaries: vec![("claude", claude_exe.clone())],
        ..Agents::default()
    });
    let source = claude::session_from_one_turn(&sandbox, &claude_exe, SOURCE_PROMPT, SOURCE_REPLY);

    let mut ui = Ui::start(&sandbox);
    ui.wait_for("the source session, alone in the list", |screen| {
        Place::List.shown(screen) && screen.contains("[1/1]") && screen.contains("e2e source")
    });
    let brigade = Brigade::form(&mut ui, &sandbox, &source);
    plan_without_planner(&sandbox, brigade.id);

    ui.press(
        Place::Pane,
        Key::F(5),
        "the Plan on the reading screen",
        |screen| Place::Reading.shown(screen) && screen.contains(PLAN_BODY),
    );
    ui.press(
        Place::Reading,
        Key::Char('o'),
        "crit started on the draft",
        |_| crit.count("plan") == 1 && panes::lines_of(&sandbox, "CritStart").len() == 1,
    );
    let client = crit
        .calls()
        .into_iter()
        .find(|call| call.sub == "plan")
        .expect("the plan call")
        .pid;

    // Every tick reads this brigade as having no Planner, and handles that before
    // the frame it draws (`next_event` in the emporium's loop). A tick that read
    // the name began after crit started, so once the name is on screen, a stop
    // that tick called for is in the log.
    let mut store = Store::open_current(&sandbox.db()).expect("open the UI's database");
    let named = store
        .name_member(brigade.id, WORKER, TICK_MARK)
        .expect("name the Worker");
    assert!(matches!(named, MemberNaming::Set { .. }), "{named:?}");
    ui.wait_for("a tick that read the Worker's new name", |screen| {
        screen.contains(&format!("{TICK_MARK} ({WORKER})"))
    });
    assert_eq!(
        panes::lines_of(&sandbox, "CritStop"),
        Vec::<String>::new(),
        "the review was stopped"
    );
    assert_eq!(
        panes::lines_of(&sandbox, "CritClientEnded"),
        Vec::<String>::new()
    );
    assert!(
        SysinfoProbe::alive_pids([client]).contains(&client),
        "the crit client is gone"
    );
    assert_eq!(crit.count("plan"), 1, "{:?}", crit.calls());

    ui.press(Place::Reading, Key::Esc, "the pane again", |screen| {
        Place::Pane.shown(screen)
    });
    ui.let_agents_age(brigade.formed_at);
    ui.press(Place::Pane, Key::F(2), "the list with the keys", |screen| {
        Place::List.shown(screen)
    });
    assert_eq!(
        ui.press_to_exit(Place::List, Key::Char('q')),
        PtyExitReason::Code(0)
    );
    crit.assert_none_left();
    eprintln!("{}", stub.describe_unscripted());
    assert!(stub.proxy_hits().is_empty(), "{:?}", stub.proxy_hits());
}

/// The brigade's Plan 1 in draft, written straight into the database with no
/// Planner row beside it, as a hand-seeded store has it.
fn plan_without_planner(sandbox: &Sandbox, brigade: BrigadeId) {
    let mut db = rusqlite::Connection::open(sandbox.db()).expect("open the UI's database");
    db.busy_timeout(std::time::Duration::from_secs(5))
        .expect("wait for the UI's writes");
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("a clock after 1970")
        .as_millis() as i64;
    let tx = db.transaction().expect("begin");
    tx.execute(
        "INSERT INTO plans (brigade_id, number, title, request, state, opened_at_ms)
         VALUES (?1, 1, ?2, 'A synthetic request.', 'drafting', ?3)",
        rusqlite::params![brigade, PLAN_TITLE, now],
    )
    .expect("write the Plan");
    tx.execute(
        "INSERT INTO plan_versions
         (brigade_id, plan_number, version, body, summary, kind, created_at_ms)
         VALUES (?1, 1, 1, ?2, 'A synthetic draft.', 'draft', ?3)",
        rusqlite::params![brigade, PLAN_BODY, now],
    )
    .expect("write the draft");
    let planners: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM brigade_members WHERE brigade_id = ?1 AND role = 'planner'",
            [brigade],
            |row| row.get(0),
        )
        .expect("count the Planners");
    assert_eq!(planners, 0, "the formed brigade already has a Planner");
    tx.commit().expect("commit the Plan");
}
