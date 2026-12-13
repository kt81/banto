//! How a pane that banto ends leaves: hung up first, killed only if it is still
//! there when `PANE_END_GRACE` runs out. Driven through real `Event`s, as
//! `close_brigade_tests` is.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::app::App;
use crate::config::BrigadeConfig;
use crate::input::{KeyCode, KeyEvent, Modifiers};
use crate::model::{Activity, AgentKind, PtyExitReason, SessionRow};
use crate::screen::Screen;

use super::*;

fn row(id: &str) -> SessionRow {
    SessionRow {
        id: id.to_string(),
        agent: AgentKind::ClaudeCode,
        title: Some(id.to_string()),
        cwd: Some(PathBuf::from("/work/alpha")),
        dialog_open: false,
        activity: Activity::Alive,
        is_agent: false,
        preview: None,
        mtime: std::time::SystemTime::UNIX_EPOCH,
        size: 0,
        source_archived: false,
        archived: false,
    }
}

#[allow(clippy::disallowed_methods)]
fn now() -> Instant {
    Instant::now()
}

fn key(id: &str) -> SessionKey {
    SessionKey::from_id(id)
}

fn send(state: &mut EmporiumState, app: &mut App, event: Event, at: Instant) -> Vec<Cmd> {
    update(state, app, &BrigadeConfig::default(), event, at)
}

fn tick(state: &mut EmporiumState, app: &mut App, at: Instant) -> Vec<Cmd> {
    send(
        state,
        app,
        Event::Tick {
            relay: Vec::new(),
            brigades: Vec::new(),
        },
        at,
    )
}

fn press(state: &mut EmporiumState, app: &mut App, code: KeyCode, at: Instant) -> Vec<Cmd> {
    send(
        state,
        app,
        Event::Input(InputEvent::Key(KeyEvent::new(code, Modifiers::NONE))),
        at,
    )
}

fn only(cmds: &[Cmd], wanted: fn(&Cmd) -> Option<&SessionKey>) -> Vec<SessionKey> {
    cmds.iter().filter_map(wanted).cloned().collect()
}

fn hang_ups(cmds: &[Cmd]) -> Vec<SessionKey> {
    only(cmds, |cmd| match cmd {
        Cmd::HangUpPty { key } => Some(key),
        _ => None,
    })
}

fn kills(cmds: &[Cmd]) -> Vec<SessionKey> {
    only(cmds, |cmd| match cmd {
        Cmd::KillPty { key } => Some(key),
        _ => None,
    })
}

/// A single session on stage with its confirmed end asked for at `at`. Returns
/// what that update produced.
fn solo_ended_at(at: Instant) -> (EmporiumState, App, Vec<Cmd>) {
    let mut state = EmporiumState::new(PrefixKey::default());
    state.screens.insert(key("solo"), Screen::new(24, 80));
    state.stage = Stage::Solo(key("solo"));
    state.focus = Focus::Pane;
    let mut app = App::new(vec![row("solo")]);
    state.prefix_armed = Some(at);
    press(&mut state, &mut app, KeyCode::Char('x'), at);
    let cmds = press(&mut state, &mut app, KeyCode::Enter, at);
    (state, app, cmds)
}

/// Brigade 1: the Director `dir` and Workers `w1`, `w2`, hosted and staged.
fn staged_brigade() -> (EmporiumState, App) {
    let mut state = EmporiumState::new(PrefixKey::default());
    let panes: Vec<SessionKey> = [
        ("dir", DIRECTOR_TOKEN),
        ("w1", "worker-1"),
        ("w2", "worker-2"),
    ]
    .into_iter()
    .map(|(id, token)| {
        let pane = key(id);
        state.screens.insert(pane.clone(), Screen::new(24, 80));
        state.member_tokens.insert(pane.clone(), token.to_string());
        state.member_brigades.insert(pane.clone(), 1);
        pane
    })
    .collect();
    state.stage = Stage::Brigade {
        id: 1,
        director: Some(key("dir")),
        panes,
        focused: 0,
    };
    state.focus = Focus::Pane;
    (state, App::new(vec![row("dir")]))
}

#[test]
fn an_end_is_a_hang_up_and_not_a_kill() {
    let t = now();
    let (state, _app, cmds) = solo_ended_at(t);
    assert_eq!(hang_ups(&cmds), vec![key("solo")]);
    assert!(kills(&cmds).is_empty(), "{cmds:?}");
    assert!(state.expected_exits.contains_key(&key("solo")));
}

#[test]
fn a_tick_before_the_deadline_does_nothing_and_one_at_it_kills_once() {
    let t = now();
    let (mut state, mut app, _) = solo_ended_at(t);

    let early = tick(
        &mut state,
        &mut app,
        t + PANE_END_GRACE - Duration::from_millis(1),
    );
    assert!(
        kills(&early).is_empty() && hang_ups(&early).is_empty(),
        "{early:?}"
    );

    let due = tick(&mut state, &mut app, t + PANE_END_GRACE);
    assert_eq!(kills(&due), vec![key("solo")], "{due:?}");
    assert!(hang_ups(&due).is_empty());

    let after = tick(&mut state, &mut app, t + PANE_END_GRACE * 3);
    assert!(kills(&after).is_empty(), "killed once only: {after:?}");
    // What banto asked for stays until the exit, so the exit is still its own.
    assert!(state.expected_exits.contains_key(&key("solo")));
}

#[test]
fn the_deadline_is_counted_from_the_event_that_asked_not_from_the_next_tick() {
    let t = now();
    let (mut state, mut app, _) = solo_ended_at(t);
    // The first event after the request comes late; the grace still began at `t`.
    let late = tick(&mut state, &mut app, t + Duration::from_secs(3));
    assert!(kills(&late).is_empty());
    let due = tick(&mut state, &mut app, t + PANE_END_GRACE);
    assert_eq!(kills(&due), vec![key("solo")]);
}

#[test]
fn an_exit_before_the_deadline_is_never_killed_and_drops_the_deadline() {
    let t = now();
    let (mut state, mut app, _) = solo_ended_at(t);
    assert!(state.hangups.contains_key(&key("solo")));

    send(
        &mut state,
        &mut app,
        Event::PtyExited {
            key: key("solo"),
            reason: Some(PtyExitReason::Code(129)),
        },
        t + Duration::from_millis(800),
    );
    assert!(state.hangups.is_empty());

    let after = tick(&mut state, &mut app, t + PANE_END_GRACE * 2);
    assert!(kills(&after).is_empty(), "{after:?}");
}

#[test]
fn a_second_request_is_no_second_hang_up_and_does_not_move_the_deadline() {
    let t = now();
    let (mut state, mut app, _) = solo_ended_at(t);

    let again = kill_pane(&mut state, key("solo"));
    assert!(again.is_none(), "{again:?}");
    // Ending it again later keeps the first deadline.
    tick(&mut state, &mut app, t + Duration::from_secs(4));
    assert!(kill_pane(&mut state, key("solo")).is_none());
    let due = tick(&mut state, &mut app, t + PANE_END_GRACE);
    assert_eq!(kills(&due), vec![key("solo")]);
}

#[test]
fn a_new_process_under_the_key_is_not_ended_by_the_old_ones_deadline() {
    let t = now();
    let (mut state, mut app, _) = solo_ended_at(t);
    state.pending_opens.insert(key("solo"), PendingOpen::Solo);
    send(
        &mut state,
        &mut app,
        Event::Spawned {
            key: key("solo"),
            agent: None,
        },
        t + Duration::from_secs(1),
    );
    let due = tick(&mut state, &mut app, t + PANE_END_GRACE * 2);
    assert!(kills(&due).is_empty(), "{due:?}");
}

#[test]
fn a_pane_whose_output_was_lost_is_hung_up_and_still_killed_at_the_deadline() {
    let t = now();
    let mut state = EmporiumState::new(PrefixKey::default());
    state.screens.insert(key("solo"), Screen::new(24, 80));
    state.stage = Stage::Solo(key("solo"));
    let mut app = App::new(vec![row("solo")]);

    let lost = send(
        &mut state,
        &mut app,
        Event::PtyOutputLost { key: key("solo") },
        t,
    );
    assert_eq!(hang_ups(&lost), vec![key("solo")], "{lost:?}");
    assert!(
        !state.screens.contains_key(&key("solo")),
        "no screen is left to hang the deadline on"
    );

    let due = tick(&mut state, &mut app, t + PANE_END_GRACE);
    assert_eq!(kills(&due), vec![key("solo")], "{due:?}");
}

#[test]
fn closing_a_brigade_hangs_every_pane_up_then_kills_the_stragglers_only() {
    let t = now();
    let (mut state, mut app) = staged_brigade();
    state.prefix_armed = Some(t);
    press(&mut state, &mut app, KeyCode::Char('x'), t);
    let cmds = press(&mut state, &mut app, KeyCode::Enter, t);
    let mut ended = hang_ups(&cmds);
    ended.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    assert_eq!(ended, vec![key("dir"), key("w1"), key("w2")], "{cmds:?}");
    assert!(kills(&cmds).is_empty());

    // Two leave within the grace; one does not.
    for pane in ["dir", "w2"] {
        send(
            &mut state,
            &mut app,
            Event::PtyExited {
                key: key(pane),
                reason: Some(PtyExitReason::Code(129)),
            },
            t + Duration::from_millis(800),
        );
    }
    let due = tick(&mut state, &mut app, t + PANE_END_GRACE);
    assert_eq!(kills(&due), vec![key("w1")], "{due:?}");

    // The force's own exit settles the close well inside the give-up limit.
    send(
        &mut state,
        &mut app,
        Event::PtyExited {
            key: key("w1"),
            reason: Some(PtyExitReason::Code(1)),
        },
        t + PANE_END_GRACE + Duration::from_millis(200),
    );
    assert!(!state.closing.contains_key(&1));
    assert!(
        !state
            .status
            .clone()
            .unwrap_or_default()
            .contains("did not end"),
        "{:?}",
        state.status
    );
}

#[test]
fn a_re_key_carries_the_deadline_to_the_new_key() {
    let t = now();
    let (mut state, mut app, _) = solo_ended_at(t);
    state.rekey_pane_state(&key("solo"), &key("sess-2"));
    let due = tick(&mut state, &mut app, t + PANE_END_GRACE);
    assert_eq!(kills(&due), vec![key("sess-2")], "{due:?}");
}

#[test]
fn the_output_ending_because_of_the_hang_up_adds_no_second_request_and_keeps_the_deadline() {
    // Closing the console closes the pane's output as well, and a child slower
    // than the shell's output-loss wait is reported as lost output while it is
    // still shutting down. Its tile is gone then; the process is not.
    let t = now();
    let (mut state, mut app, _) = solo_ended_at(t);

    let lost = send(
        &mut state,
        &mut app,
        Event::PtyOutputLost { key: key("solo") },
        t + Duration::from_millis(1100),
    );
    assert!(
        hang_ups(&lost).is_empty() && kills(&lost).is_empty(),
        "{lost:?}"
    );
    assert!(state.lost_output_waiting_for_exit.contains(&key("solo")));

    let due = tick(&mut state, &mut app, t + PANE_END_GRACE);
    assert_eq!(kills(&due), vec![key("solo")], "{due:?}");
}

// --- a pane younger than HANGUP_MIN_PANE_AGE ---------------------------------------

/// [`solo_ended_at`] for a pane that spawned at `spawned`: the one pane there is,
/// on stage, with its confirmed end asked for at `at`.
fn young_solo_ended(spawned: Instant, at: Instant) -> (EmporiumState, App, Vec<Cmd>) {
    let mut state = EmporiumState::new(PrefixKey::default());
    let mut app = App::new(vec![row("solo")]);
    state.pending_opens.insert(key("solo"), PendingOpen::Solo);
    send(
        &mut state,
        &mut app,
        Event::Spawned {
            key: key("solo"),
            agent: None,
        },
        spawned,
    );
    state.stage = Stage::Solo(key("solo"));
    state.focus = Focus::Pane;
    state.prefix_armed = Some(at);
    press(&mut state, &mut app, KeyCode::Char('x'), at);
    let cmds = press(&mut state, &mut app, KeyCode::Enter, at);
    (state, app, cmds)
}

#[test]
fn a_pane_ended_before_the_minimum_age_is_hung_up_only_when_it_reaches_it() {
    let t = now();
    let (mut state, mut app, asked) = young_solo_ended(t, t + Duration::from_millis(1));
    assert!(
        hang_ups(&asked).is_empty() && kills(&asked).is_empty(),
        "no hang-up for a pane 1 ms old: {asked:?}"
    );
    // The intent is on record at once: it is ending, whatever was sent.
    assert!(state.expected_exits.contains_key(&key("solo")));
    assert!(state.hangups.contains_key(&key("solo")));

    let early = tick(
        &mut state,
        &mut app,
        t + HANGUP_MIN_PANE_AGE - Duration::from_millis(1),
    );
    assert!(
        hang_ups(&early).is_empty() && kills(&early).is_empty(),
        "{early:?}"
    );

    let ripe = tick(&mut state, &mut app, t + HANGUP_MIN_PANE_AGE);
    assert_eq!(hang_ups(&ripe), vec![key("solo")], "{ripe:?}");
    assert!(kills(&ripe).is_empty());

    let again = tick(
        &mut state,
        &mut app,
        t + HANGUP_MIN_PANE_AGE + Duration::from_millis(1),
    );
    assert!(hang_ups(&again).is_empty(), "sent once only: {again:?}");
}

#[test]
fn the_grace_of_a_held_pane_counts_from_the_hang_up_and_not_from_the_request_or_the_spawn() {
    let t = now();
    let (mut state, mut app, _) = young_solo_ended(t, t);
    let sent_at = t + HANGUP_MIN_PANE_AGE;
    let sent = tick(&mut state, &mut app, sent_at);
    assert_eq!(hang_ups(&sent), vec![key("solo")], "{sent:?}");

    // `PANE_END_GRACE` after the spawn, or after the request, is too early.
    let early = tick(&mut state, &mut app, t + PANE_END_GRACE);
    assert!(kills(&early).is_empty(), "{early:?}");
    let just_before = tick(
        &mut state,
        &mut app,
        sent_at + PANE_END_GRACE - Duration::from_millis(1),
    );
    assert!(kills(&just_before).is_empty(), "{just_before:?}");

    let due = tick(&mut state, &mut app, sent_at + PANE_END_GRACE);
    assert_eq!(kills(&due), vec![key("solo")], "{due:?}");
    let after = tick(&mut state, &mut app, sent_at + PANE_END_GRACE * 3);
    assert!(kills(&after).is_empty(), "killed once only: {after:?}");
}

#[test]
fn a_late_first_tick_still_counts_the_grace_from_the_moment_of_the_hang_up() {
    // The hang-up goes out on the first update after the age is reached, and
    // that update's own clock is the start of the grace.
    let t = now();
    let (mut state, mut app, _) = young_solo_ended(t, t);
    let late = t + Duration::from_secs(3);
    let sent = tick(&mut state, &mut app, late);
    assert_eq!(hang_ups(&sent), vec![key("solo")], "{sent:?}");
    let early = tick(
        &mut state,
        &mut app,
        late + PANE_END_GRACE - Duration::from_millis(1),
    );
    assert!(kills(&early).is_empty(), "{early:?}");
    let due = tick(&mut state, &mut app, late + PANE_END_GRACE);
    assert_eq!(kills(&due), vec![key("solo")], "{due:?}");
}

#[test]
fn a_pane_at_least_the_minimum_age_is_hung_up_at_once() {
    let t = now();
    let (state, _app, cmds) = young_solo_ended(t, t + HANGUP_MIN_PANE_AGE);
    assert_eq!(hang_ups(&cmds), vec![key("solo")], "{cmds:?}");
    assert!(kills(&cmds).is_empty());
    assert!(state.expected_exits.contains_key(&key("solo")));
}

#[test]
fn a_held_pane_is_ending_for_every_reader_of_that_state() {
    let t = now();
    let (mut state, mut app, _) = young_solo_ended(t, t);
    assert!(pane_is_ending(&state, &key("solo")));
    assert!(state.hangups.contains_key(&key("solo")));

    // A second request neither sends the hang-up early nor moves the release.
    assert!(kill_pane(&mut state, key("solo")).is_none());
    let early = tick(
        &mut state,
        &mut app,
        t + HANGUP_MIN_PANE_AGE - Duration::from_millis(1),
    );
    assert!(hang_ups(&early).is_empty(), "{early:?}");

    // Its exit before the age is reached ends the wait with no hang-up at all.
    send(
        &mut state,
        &mut app,
        Event::PtyExited {
            key: key("solo"),
            reason: Some(PtyExitReason::Code(0)),
        },
        t + Duration::from_millis(500),
    );
    assert!(state.hangups.is_empty());
    let after = tick(&mut state, &mut app, t + PANE_END_GRACE * 2);
    assert!(
        hang_ups(&after).is_empty() && kills(&after).is_empty(),
        "{after:?}"
    );
}

#[test]
fn a_held_hang_up_follows_its_pane_through_a_re_key_and_a_forgotten_tile() {
    let t = now();
    let (mut state, mut app, _) = young_solo_ended(t, t);
    state.rekey_pane_state(&key("solo"), &key("sess-2"));
    let early = tick(&mut state, &mut app, t + Duration::from_millis(10));
    assert!(hang_ups(&early).is_empty(), "{early:?}");
    let ripe = tick(&mut state, &mut app, t + HANGUP_MIN_PANE_AGE);
    assert_eq!(hang_ups(&ripe), vec![key("sess-2")], "{ripe:?}");

    // The tile is forgotten while the child still runs: the hang-up is still owed,
    // and still not due. The pane's age is no longer on the state's books then, so
    // what holds it is the time the owed hang-up carries itself.
    let (mut state, mut app, _) = young_solo_ended(t, t);
    state.unstage(&key("solo"));
    assert!(state.hangups.contains_key(&key("solo")));
    let early = tick(&mut state, &mut app, t + Duration::from_millis(10));
    assert!(hang_ups(&early).is_empty(), "{early:?}");
    let ripe = tick(&mut state, &mut app, t + HANGUP_MIN_PANE_AGE);
    assert_eq!(hang_ups(&ripe), vec![key("solo")], "{ripe:?}");
}

#[test]
fn a_pane_re_keyed_while_young_and_then_ended_is_still_held_until_it_is_old_enough() {
    // A session id arriving re-keys a pane that is already running; the age goes
    // with it. An age left under the old key would read the pane as old and
    // hang it up at once.
    let t = now();
    let mut state = EmporiumState::new(PrefixKey::default());
    let mut app = App::new(vec![row("solo")]);
    state.pending_opens.insert(key("solo"), PendingOpen::Solo);
    send(
        &mut state,
        &mut app,
        Event::Spawned {
            key: key("solo"),
            agent: None,
        },
        t,
    );
    state.rekey_pane_state(&key("solo"), &key("sess-2"));
    state.stage = Stage::Solo(key("sess-2"));
    state.focus = Focus::Pane;
    let at = t + Duration::from_millis(1);
    state.prefix_armed = Some(at);
    press(&mut state, &mut app, KeyCode::Char('x'), at);
    let asked = press(&mut state, &mut app, KeyCode::Enter, at);
    assert!(
        hang_ups(&asked).is_empty() && kills(&asked).is_empty(),
        "no hang-up for a pane 1 ms old: {asked:?}"
    );
    assert!(state.expected_exits.contains_key(&key("sess-2")));

    let early = tick(&mut state, &mut app, t + Duration::from_millis(500));
    assert!(hang_ups(&early).is_empty(), "{early:?}");
    let ripe = tick(&mut state, &mut app, t + HANGUP_MIN_PANE_AGE);
    assert_eq!(hang_ups(&ripe), vec![key("sess-2")], "{ripe:?}");
}
