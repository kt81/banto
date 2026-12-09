//! A product whose sessions could not be read ([`Event::ProductsUnreadable`]):
//! its listed rows stay, and the operator is told once per spell of failing.

use std::time::{Duration, Instant, SystemTime};

use crate::app::{App, ListLine};
use crate::config::BrigadeConfig;
use crate::model::{Activity, AgeBucket, AgentKind, ProductUnreadable, SessionRow};

use super::*;

#[allow(clippy::disallowed_methods)]
fn now() -> Instant {
    Instant::now()
}

fn send(state: &mut EmporiumState, app: &mut App, event: Event, at: Instant) {
    update(state, app, &BrigadeConfig::default(), event, at);
}

fn tick(state: &mut EmporiumState, app: &mut App, at: Instant) {
    send(
        state,
        app,
        Event::Tick {
            relay: Vec::new(),
            brigades: Vec::new(),
        },
        at,
    );
}

fn row(id: &str, agent: AgentKind, secs: u64) -> SessionRow {
    SessionRow {
        id: id.to_string(),
        agent,
        title: Some(id.to_string()),
        cwd: None,
        dialog_open: false,
        activity: Activity::Idle(AgeBucket::Older),
        is_agent: false,
        preview: None,
        mtime: SystemTime::UNIX_EPOCH + Duration::from_secs(secs),
        size: 0,
        source_archived: false,
        archived: false,
    }
}

fn unreadable(agent: AgentKind, reason: &str) -> Event {
    Event::ProductsUnreadable {
        unreadable: vec![ProductUnreadable {
            agent,
            reason: reason.to_string(),
        }],
    }
}

fn readable() -> Event {
    Event::ProductsUnreadable {
        unreadable: Vec::new(),
    }
}

fn loaded(rows: Vec<SessionRow>) -> Event {
    Event::RowsLoaded {
        rows,
        hidden: Default::default(),
        directors: Default::default(),
    }
}

fn listed_ids(app: &App) -> Vec<String> {
    app.visible()
        .into_iter()
        .filter_map(|line| match line {
            ListLine::Row(visible) => Some(visible.row.id.clone()),
            ListLine::Header { .. } => None,
        })
        .collect()
}

fn fresh() -> (EmporiumState, App) {
    let mut app = App::new(Vec::new());
    app.set_viewport_height(60);
    (EmporiumState::new(PrefixKey::default()), app)
}

#[test]
fn the_rows_of_an_unreadable_product_stay_and_the_others_are_replaced() {
    let (mut state, mut app) = fresh();
    let t = now();
    send(
        &mut state,
        &mut app,
        loaded(vec![
            row("claude-new", AgentKind::ClaudeCode, 30),
            row("agy-1", AgentKind::Agy, 20),
            row("claude-old", AgentKind::ClaudeCode, 10),
        ]),
        t,
    );

    // The next read gives no agy rows because it could not read them, and the
    // Claude list changed.
    send(
        &mut state,
        &mut app,
        unreadable(AgentKind::Agy, "locked"),
        t,
    );
    send(
        &mut state,
        &mut app,
        loaded(vec![row("claude-newer", AgentKind::ClaudeCode, 40)]),
        t,
    );

    assert_eq!(listed_ids(&app), vec!["claude-newer", "agy-1"]);
}

#[test]
fn a_product_that_reads_again_is_replaced_like_any_other() {
    let (mut state, mut app) = fresh();
    let t = now();
    send(
        &mut state,
        &mut app,
        loaded(vec![row("agy-1", AgentKind::Agy, 20)]),
        t,
    );
    send(
        &mut state,
        &mut app,
        unreadable(AgentKind::Agy, "locked"),
        t,
    );
    send(&mut state, &mut app, loaded(vec![]), t);
    assert_eq!(listed_ids(&app), vec!["agy-1"], "kept while unreadable");

    send(&mut state, &mut app, readable(), t);
    send(&mut state, &mut app, loaded(vec![]), t);
    assert!(
        listed_ids(&app).is_empty(),
        "an agy with no sessions is an empty product once it reads"
    );
}

#[test]
fn a_stream_without_the_event_reads_every_product_as_readable() {
    let (mut state, mut app) = fresh();
    let t = now();
    send(
        &mut state,
        &mut app,
        loaded(vec![row("agy-1", AgentKind::Agy, 20)]),
        t,
    );
    send(&mut state, &mut app, loaded(vec![]), t);
    assert!(listed_ids(&app).is_empty());
}

#[test]
fn the_operator_is_told_once_in_one_line_however_many_reloads_fail() {
    let (mut state, mut app) = fresh();
    let t = now();
    send(
        &mut state,
        &mut app,
        unreadable(AgentKind::Agy, "locked"),
        t,
    );
    assert_eq!(
        state.displayed_status(),
        Some("agy: sessions could not be read \u{2014} locked")
    );

    // The line runs out, and every later reload fails the same way.
    let later = t + STATUS_TIMEOUT;
    tick(&mut state, &mut app, later);
    assert_eq!(state.displayed_status(), None);
    for step in 1..=3 {
        send(
            &mut state,
            &mut app,
            unreadable(AgentKind::Agy, "locked"),
            later + Duration::from_secs(step),
        );
        assert_eq!(state.displayed_status(), None, "told once, not again");
    }
}

#[test]
fn a_product_that_recovers_and_fails_again_is_told_again() {
    let (mut state, mut app) = fresh();
    let t = now();
    send(
        &mut state,
        &mut app,
        unreadable(AgentKind::Agy, "locked"),
        t,
    );
    send(&mut state, &mut app, readable(), t);
    tick(&mut state, &mut app, t + STATUS_TIMEOUT);
    assert_eq!(state.displayed_status(), None);

    send(
        &mut state,
        &mut app,
        unreadable(AgentKind::Agy, "locked again"),
        t + STATUS_TIMEOUT,
    );
    assert_eq!(
        state.displayed_status(),
        Some("agy: sessions could not be read \u{2014} locked again")
    );
}

#[test]
fn two_products_failing_together_are_told_one_line_after_the_other() {
    let (mut state, mut app) = fresh();
    let t = now();
    send(
        &mut state,
        &mut app,
        Event::ProductsUnreadable {
            unreadable: vec![
                ProductUnreadable {
                    agent: AgentKind::Codex,
                    reason: "busy".to_string(),
                },
                ProductUnreadable {
                    agent: AgentKind::Agy,
                    reason: "locked".to_string(),
                },
            ],
        },
        t,
    );
    assert_eq!(
        state.displayed_status(),
        Some("Codex: sessions could not be read \u{2014} busy")
    );
    tick(&mut state, &mut app, t + STATUS_TIMEOUT);
    assert_eq!(
        state.displayed_status(),
        Some("agy: sessions could not be read \u{2014} locked")
    );
}
