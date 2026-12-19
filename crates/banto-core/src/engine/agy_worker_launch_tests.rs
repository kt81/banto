//! An agy Worker whose launch binds no conversation, and the one that exits
//! before discovery has seen what it bound. Everything here is driven through
//! real `Event`s with hand-made ids; the store's side is the `Event` the shell
//! would answer with, so the three answers (a binding, none, an unreadable
//! store) are each a branch of the same exit.

use std::path::Path;
use std::time::{Duration, Instant};

use crate::app::App;
use crate::config::BrigadeConfig;
use crate::model::AgentKind;

use super::*;

const LAUNCHED_AT: i64 = 1_000;

#[allow(clippy::disallowed_methods)]
fn now() -> Instant {
    Instant::now()
}

fn feed(state: &mut EmporiumState, app: &mut App, event: Event, at: Instant) -> Vec<Cmd> {
    update(state, app, &BrigadeConfig::default(), event, at)
}

fn worker_key() -> SessionKey {
    SessionKey::new_worker(1, "worker-1")
}

/// A new agy Worker created the way the core asks for it and spawned the way the
/// shell reports it, launched at `launched_at`, with its tile on the stage.
fn launched(state: &mut EmporiumState, app: &mut App, launched_at: i64, at: Instant) -> Vec<Cmd> {
    let cmds = open_worker(
        state,
        1,
        "worker-1",
        Path::new("/work"),
        WorkerChoice {
            agent: AgentKind::Agy,
            model: "synthetic-model",
            effort: "",
        },
        RoleLaunch::default(),
    );
    let key = worker_key();
    if !state.stage.is_active() {
        state.stage = Stage::Brigade {
            id: 1,
            director: None,
            panes: vec![key.clone()],
            focused: 0,
        };
    }
    feed(
        state,
        app,
        Event::AgyLaunchStamped {
            key: key.clone(),
            launched_at_ms: launched_at,
        },
        at,
    );
    feed(
        state,
        app,
        Event::Spawned {
            key,
            agent: Some(AgentKind::Agy),
        },
        at,
    );
    cmds
}

fn supported() -> (EmporiumState, App) {
    let mut state = EmporiumState::new(PrefixKey::default());
    state.set_agy_support(AgySupport::worker_only(true));
    (state, App::new(Vec::new()))
}

fn exits(state: &mut EmporiumState, app: &mut App, key: &SessionKey, at: Instant) -> Vec<Cmd> {
    feed(
        state,
        app,
        Event::PtyExited {
            key: key.clone(),
            reason: None,
        },
        at,
    )
}

fn binding_read(
    state: &mut EmporiumState,
    app: &mut App,
    launched_at: i64,
    result: Result<Option<String>, String>,
    at: Instant,
) -> Vec<Cmd> {
    feed(
        state,
        app,
        Event::AgyWorkerBindingRead {
            brigade_id: 1,
            token: "worker-1".to_string(),
            launched_at_ms: launched_at,
            result,
        },
        at,
    )
}

/// Whether the tile for `key` is on the stage.
fn staged(state: &EmporiumState, key: &SessionKey) -> bool {
    match &state.stage {
        Stage::Empty => false,
        Stage::Solo(solo) => solo == key,
        Stage::Brigade { panes, .. } => panes.contains(key),
    }
}

fn dismisses(cmds: &[Cmd]) -> bool {
    cmds.iter()
        .any(|cmd| matches!(cmd, Cmd::Store(StoreIntent::DismissExitedWorker { .. })))
}

fn opens(cmds: &[Cmd]) -> Vec<&Cmd> {
    cmds.iter()
        .filter(|cmd| matches!(cmd, Cmd::OpenEmbedded { .. }))
        .collect()
}

fn tick(state: &mut EmporiumState, app: &mut App, at: Instant) -> Vec<Cmd> {
    feed(
        state,
        app,
        Event::Tick {
            relay: Vec::new(),
            brigades: Vec::new(),
        },
        at,
    )
}

fn status(state: &EmporiumState) -> String {
    state.status.clone().unwrap_or_default()
}

#[test]
fn an_exit_with_a_binding_adopts_the_conversation_and_resumes_it_without_creating() {
    let (mut state, mut app) = supported();
    let t0 = now();
    launched(&mut state, &mut app, LAUNCHED_AT, t0);
    let key = worker_key();

    let cmds = exits(&mut state, &mut app, &key, t0);
    assert_eq!(
        cmds,
        vec![Cmd::ReadAgyWorkerBinding {
            brigade_id: 1,
            token: "worker-1".to_string(),
            launched_at_ms: LAUNCHED_AT,
        }]
    );
    // The tile stays while the store is asked, and nothing may open the member.
    assert!(staged(&state, &key));
    assert!(member_open_or_opening(&state, 1, "worker-1", None));

    let cmds = binding_read(
        &mut state,
        &mut app,
        LAUNCHED_AT,
        Ok(Some("synthetic-conversation".to_string())),
        t0,
    );
    assert!(!dismisses(&cmds));
    assert!(cmds.iter().any(|cmd| matches!(
        cmd,
        Cmd::Store(StoreIntent::SetMemberSession { brigade_id: 1, token, session_id })
            if token == "worker-1" && session_id == "synthetic-conversation"
    )));
    let [
        Cmd::OpenEmbedded {
            key: opened,
            target,
            first_prompt,
            model,
            effort,
            ..
        },
    ] = opens(&cmds)[..]
    else {
        panic!("expected exactly one OpenEmbedded, got {cmds:?}");
    };
    // A resume: the conversation's own id, and nothing a creation carries.
    assert_eq!(opened, &SessionKey::from_id("synthetic-conversation"));
    assert_eq!(target.id, "synthetic-conversation");
    assert!(first_prompt.is_none() && model.is_none() && effort.is_none());
    assert!(staged(&state, opened));
    assert!(state.relaunching.contains(opened));
    assert!(!staged(&state, &key));
    // Nothing is created again by a later restage while the resume is in flight.
    assert!(member_open_or_opening(&state, 1, "worker-1", None));
}

#[test]
fn an_exit_with_no_binding_creates_once_more_and_a_second_failure_gives_up() {
    let (mut state, mut app) = supported();
    let t0 = now();
    launched(&mut state, &mut app, LAUNCHED_AT, t0);
    let key = worker_key();

    exits(&mut state, &mut app, &key, t0);
    let cmds = binding_read(&mut state, &mut app, LAUNCHED_AT, Ok(None), t0);
    let [
        Cmd::OpenEmbedded {
            key: opened,
            target,
            ..
        },
    ] = opens(&cmds)[..]
    else {
        panic!("expected exactly one OpenEmbedded, got {cmds:?}");
    };
    // A creation: the placeholder key, no conversation id, same folder.
    assert_eq!(opened, &key);
    assert!(target.id.is_empty());
    assert_eq!(target.cwd, Path::new("/work"));
    assert!(!dismisses(&cmds));
    assert!(status(&state).contains("starting it once more"));
    assert!(staged(&state, &key));

    // The second launch, stamped later, fails the same way.
    let t1 = t0 + Duration::from_secs(5);
    feed(
        &mut state,
        &mut app,
        Event::AgyLaunchStamped {
            key: key.clone(),
            launched_at_ms: LAUNCHED_AT + 5_000,
        },
        t1,
    );
    feed(
        &mut state,
        &mut app,
        Event::Spawned {
            key: key.clone(),
            agent: Some(AgentKind::Agy),
        },
        t1,
    );
    exits(&mut state, &mut app, &key, t1);
    let cmds = binding_read(&mut state, &mut app, LAUNCHED_AT + 5_000, Ok(None), t1);
    // No third process, no removal of the member, one notice, and the tile goes.
    assert!(cmds.is_empty(), "got {cmds:?}");
    assert!(status(&state).contains("already started once more"));
    assert!(!staged(&state, &key));
    assert!(!member_open_or_opening(&state, 1, "worker-1", None));
}

#[test]
fn an_exit_with_an_unreadable_store_creates_nothing_and_removes_nobody() {
    let (mut state, mut app) = supported();
    let t0 = now();
    launched(&mut state, &mut app, LAUNCHED_AT, t0);
    let key = worker_key();

    exits(&mut state, &mut app, &key, t0);
    let cmds = binding_read(
        &mut state,
        &mut app,
        LAUNCHED_AT,
        Err("synthetic store failure".to_string()),
        t0,
    );
    assert!(cmds.is_empty(), "got {cmds:?}");
    assert!(status(&state).contains("could not read"));
    assert!(status(&state).contains("synthetic store failure"));
    assert!(!staged(&state, &key));
    // Nothing was used up: a restage may still create it, once.
    assert!(
        !state
            .agy_creation_retried
            .contains(&(1, "worker-1".to_string()))
    );
}

#[test]
fn a_binding_of_another_launch_is_not_this_workers() {
    let (mut state, mut app) = supported();
    let t0 = now();
    launched(&mut state, &mut app, LAUNCHED_AT, t0);
    let key = worker_key();
    exits(&mut state, &mut app, &key, t0);
    // An answer for a launch this member did not make is not the check's answer.
    let cmds = binding_read(
        &mut state,
        &mut app,
        LAUNCHED_AT - 1,
        Ok(Some("synthetic-other".to_string())),
        t0,
    );
    assert!(cmds.is_empty());
    assert!(state.agy_unbound_checks.contains_key(&key));
}

#[test]
fn lost_output_never_starts_or_asks_for_a_launch() {
    let (mut state, mut app) = supported();
    let t0 = now();
    launched(&mut state, &mut app, LAUNCHED_AT, t0);
    let key = worker_key();

    let cmds = feed(
        &mut state,
        &mut app,
        Event::PtyOutputLost { key: key.clone() },
        t0,
    );
    assert!(opens(&cmds).is_empty());
    assert!(
        !cmds
            .iter()
            .any(|cmd| matches!(cmd, Cmd::ReadAgyWorkerBinding { .. }))
    );
    assert!(!dismisses(&cmds));
    assert!(state.agy_unbound_checks.is_empty());

    // The process's confirmed exit after the loss is the loss's, not a launch's.
    let cmds = exits(&mut state, &mut app, &key, t0);
    assert!(opens(&cmds).is_empty());
    assert!(
        !cmds
            .iter()
            .any(|cmd| matches!(cmd, Cmd::ReadAgyWorkerBinding { .. }))
    );
    assert!(!dismisses(&cmds));
    assert!(state.agy_unbound_checks.is_empty());
    assert!(
        !state
            .agy_creation_retried
            .contains(&(1, "worker-1".to_string()))
    );
}

#[test]
fn a_first_turn_that_binds_nothing_says_so_once_and_hangs_up_but_starts_nothing_yet() {
    let (mut state, mut app) = supported();
    let t0 = now();
    launched(&mut state, &mut app, LAUNCHED_AT, t0);
    let key = worker_key();
    assert!(state.first_turn_watch.contains_key(&key));

    // Before the allowance nothing happens.
    assert!(tick(&mut state, &mut app, t0 + Duration::from_secs(5)).is_empty());

    let late = t0 + FIRST_TURN_NOTICE_AFTER + Duration::from_secs(1);
    let cmds = tick(&mut state, &mut app, late);
    assert!(cmds.contains(&Cmd::HangUpPty { key: key.clone() }));
    assert!(
        opens(&cmds).is_empty(),
        "the old process may still be alive"
    );
    assert!(status(&state).contains("closing the pane to start it once more"));
    assert!(state.agy_restart_hangups.contains(&key));

    // Said once: the next tick neither says it nor hangs up again.
    state.status = None;
    let cmds = tick(&mut state, &mut app, late + Duration::from_secs(1));
    assert!(!cmds.contains(&Cmd::HangUpPty { key: key.clone() }));
    assert!(status(&state).is_empty());

    // Only the confirmed exit goes on to ask the store; with none bound, one
    // creation is made.
    let cmds = exits(&mut state, &mut app, &key, late);
    assert!(matches!(&cmds[..], [Cmd::ReadAgyWorkerBinding { .. }]));
    let cmds = binding_read(&mut state, &mut app, LAUNCHED_AT, Ok(None), late);
    assert_eq!(opens(&cmds).len(), 1);
}

#[test]
fn a_second_first_turn_timeout_ends_in_giving_up_with_the_row_kept() {
    let (mut state, mut app) = supported();
    let t0 = now();
    launched(&mut state, &mut app, LAUNCHED_AT, t0);
    let key = worker_key();

    let late = t0 + FIRST_TURN_NOTICE_AFTER + Duration::from_secs(1);
    tick(&mut state, &mut app, late);
    exits(&mut state, &mut app, &key, late);
    binding_read(&mut state, &mut app, LAUNCHED_AT, Ok(None), late);

    // The creation made once more times out too.
    let t1 = late + Duration::from_secs(2);
    feed(
        &mut state,
        &mut app,
        Event::AgyLaunchStamped {
            key: key.clone(),
            launched_at_ms: LAUNCHED_AT + 20_000,
        },
        t1,
    );
    feed(
        &mut state,
        &mut app,
        Event::Spawned {
            key: key.clone(),
            agent: Some(AgentKind::Agy),
        },
        t1,
    );
    state.status = None;
    let later = t1 + FIRST_TURN_NOTICE_AFTER + Duration::from_secs(1);
    let cmds = tick(&mut state, &mut app, later);
    assert!(cmds.contains(&Cmd::HangUpPty { key: key.clone() }));
    assert!(status(&state).contains("leaving it closed"));

    exits(&mut state, &mut app, &key, later);
    let cmds = binding_read(&mut state, &mut app, LAUNCHED_AT + 20_000, Ok(None), later);
    assert!(cmds.is_empty(), "got {cmds:?}");
    assert!(!dismisses(&cmds));
    assert!(!staged(&state, &key));
}

#[test]
fn a_timed_out_worker_whose_binding_arrived_late_is_resumed_not_created() {
    let (mut state, mut app) = supported();
    let t0 = now();
    launched(&mut state, &mut app, LAUNCHED_AT, t0);
    let key = worker_key();
    let late = t0 + FIRST_TURN_NOTICE_AFTER + Duration::from_secs(1);
    tick(&mut state, &mut app, late);
    exits(&mut state, &mut app, &key, late);
    let cmds = binding_read(
        &mut state,
        &mut app,
        LAUNCHED_AT,
        Ok(Some("synthetic-late".to_string())),
        late,
    );
    let [Cmd::OpenEmbedded { target, .. }] = opens(&cmds)[..] else {
        panic!("expected exactly one OpenEmbedded, got {cmds:?}");
    };
    assert_eq!(target.id, "synthetic-late");
    // The one fresh creation is still unspent.
    assert!(
        !state
            .agy_creation_retried
            .contains(&(1, "worker-1".to_string()))
    );
}

#[test]
fn a_hangup_that_the_operator_ends_the_brigade_with_does_not_start_anything() {
    let (mut state, mut app) = supported();
    let t0 = now();
    launched(&mut state, &mut app, LAUNCHED_AT, t0);
    let key = worker_key();
    exits(&mut state, &mut app, &key, t0);
    // The brigade starts closing while the read is out.
    state.closing.insert(1, Closing::from(t0));
    let cmds = binding_read(&mut state, &mut app, LAUNCHED_AT, Ok(None), t0);
    assert!(cmds.is_empty(), "got {cmds:?}");
    assert!(state.agy_unbound_checks.is_empty());
}

#[test]
fn with_the_fact_false_no_agy_worker_is_created_or_watched() {
    let mut state = EmporiumState::new(PrefixKey::default());
    let cmds = open_worker(
        &mut state,
        1,
        "worker-1",
        Path::new("/work"),
        WorkerChoice {
            agent: AgentKind::Agy,
            model: "",
            effort: "",
        },
        RoleLaunch::default(),
    );
    assert!(cmds.is_empty());
    assert!(state.agy_creations.is_empty());
    assert!(state.pending_opens.is_empty());
    assert_eq!(status(&state), AgentKind::AGY_WORKER_UNSUPPORTED_HERE);
}
