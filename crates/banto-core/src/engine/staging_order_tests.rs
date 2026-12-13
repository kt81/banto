//! A staging opens the Director alone and everyone else at the Director's
//! `Spawned`, driven through real `Event`s the way the shell feeds them: Enter on
//! the Director's row is a `MembershipResolved`, and the shell's answer to an
//! open is a `Spawned` or a `SpawnFailed`.
//!
//! What the order is for: a member opened beside a Director that the shell then
//! refused was hung up a millisecond after its spawn (`stage_brigade`'s doc has
//! the incident, and says what a young pane's hang-up waits for since). So the
//! question every test here asks is which opens exist at the moment the
//! Director's answer arrives.

use std::path::PathBuf;
use std::time::Instant;

use crate::app::App;
use crate::config::BrigadeConfig;
use crate::model::{Activity, AgentKind, BrigadeRole, MemberToken, SessionRow};
use crate::screen::Screen;

use super::*;

#[allow(clippy::disallowed_methods)]
fn now() -> Instant {
    Instant::now()
}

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

fn key(id: &str) -> SessionKey {
    SessionKey::from_id(id)
}

type Roster = Vec<(MemberToken, BrigadeRole, Option<String>)>;

fn member(
    token: &str,
    role: BrigadeRole,
    session: Option<&str>,
) -> (MemberToken, BrigadeRole, Option<String>) {
    (token.to_string(), role, session.map(str::to_string))
}

/// Every kind of member a staging opens: a Worker to resume, a Worker to create
/// (no session yet), a Goinkyo and a Planner to resume.
fn full_roster() -> Roster {
    vec![
        member("director", BrigadeRole::Director, Some("dir")),
        member("worker-1", BrigadeRole::Worker, Some("w1")),
        member("worker-2", BrigadeRole::Worker, None),
        member("goinkyo", BrigadeRole::Goinkyo, Some("g1")),
        member("planner", BrigadeRole::Planner, Some("p1")),
    ]
}

/// Nothing hosted, every session of [`full_roster`] in the list, and a solo
/// session `solo` beside them.
fn scene() -> (EmporiumState, App) {
    let state = EmporiumState::new(PrefixKey::default());
    let app = App::new(
        ["dir", "w1", "g1", "p1", "solo"]
            .into_iter()
            .map(row)
            .collect(),
    );
    (state, app)
}

fn send(state: &mut EmporiumState, app: &mut App, event: Event) -> Vec<Cmd> {
    send_at(state, app, event, now())
}

fn send_at(state: &mut EmporiumState, app: &mut App, event: Event, at: Instant) -> Vec<Cmd> {
    update(state, app, &BrigadeConfig::default(), event, at)
}

/// Enter on the Director's row of brigade 1, whose store holds `roster`.
fn stage(state: &mut EmporiumState, app: &mut App, roster: Roster) -> Vec<Cmd> {
    state.pending_membership = Some((PendingMembership::Activate, "dir".to_string()));
    send(
        state,
        app,
        Event::MembershipResolved {
            session_id: "dir".to_string(),
            membership: Some((1, DIRECTOR_TOKEN.to_string(), BrigadeRole::Director)),
            members: Some(roster),
            layout: None,
            names: Vec::new(),
            worker_rows: Vec::new(),
        },
    )
}

fn spawned(state: &mut EmporiumState, app: &mut App, key: SessionKey) -> Vec<Cmd> {
    send(state, app, Event::Spawned { key, agent: None })
}

/// The shell's refusal of a session that is already running in another pane or
/// another banto, which is what the Director's open met in the incident.
fn refused(state: &mut EmporiumState, app: &mut App, key: SessionKey) -> Vec<Cmd> {
    send(
        state,
        app,
        Event::SpawnFailed {
            key,
            error: "already running elsewhere".to_string(),
            refusal: SpawnRefusal::AlreadyRunning,
            os_error: None,
        },
    )
}

/// The member and the session id (empty for a creation) of every open in `cmds`,
/// sorted: the order within one batch is not what is under test.
fn opens(cmds: &[Cmd]) -> Vec<(String, String)> {
    let mut opens: Vec<(String, String)> = cmds
        .iter()
        .filter_map(|cmd| match cmd {
            Cmd::OpenEmbedded {
                target,
                brigade: Some((_, token, _)),
                ..
            } => Some((token.clone(), target.id.clone())),
            Cmd::OpenEmbedded { target, .. } => Some((String::new(), target.id.clone())),
            _ => None,
        })
        .collect();
    opens.sort();
    opens
}

fn pair(token: &str, session: &str) -> (String, String) {
    (token.to_string(), session.to_string())
}

fn hang_ups(cmds: &[Cmd]) -> Vec<SessionKey> {
    cmds.iter()
        .filter_map(|cmd| match cmd {
            Cmd::HangUpPty { key } => Some(key.clone()),
            _ => None,
        })
        .collect()
}

/// The opens of everyone in [`full_roster`] but the Director, as [`opens`]
/// sorts them.
fn everyone_else() -> Vec<(String, String)> {
    vec![
        pair("goinkyo", "g1"),
        pair("planner", "p1"),
        pair("worker-1", "w1"),
        pair("worker-2", ""),
    ]
}

#[test]
fn a_staging_whose_director_is_refused_has_opened_nobody_else() {
    let (mut state, mut app) = scene();

    let staged = stage(&mut state, &mut app, full_roster());
    assert_eq!(opens(&staged), [pair("director", "dir")], "{staged:?}");
    // Nor is anything begun for the others that a refusal would have to undo.
    assert!(
        staged
            .iter()
            .all(|cmd| matches!(cmd, Cmd::OpenEmbedded { .. })),
        "{staged:?}"
    );
    assert_eq!(
        state.pending_opens.keys().collect::<Vec<_>>(),
        [&key("dir")]
    );
    assert_eq!(
        state.member_tokens.keys().collect::<Vec<_>>(),
        [&key("dir")]
    );
    assert!(state.goinkyo_pane.is_empty() && state.planner_pane.is_empty());

    let after = refused(&mut state, &mut app, key("dir"));
    assert!(opens(&after).is_empty(), "{after:?}");
    assert!(hang_ups(&after).is_empty(), "nobody to end: {after:?}");
    assert!(state.pending_opens.is_empty());
    assert!(state.closing.is_empty(), "no close was started");
}

#[test]
fn a_refused_director_leaves_the_stage_empty_and_the_keys_with_the_list() {
    let (mut state, mut app) = scene();
    stage(&mut state, &mut app, full_roster());
    // What staging set while the Director's answer was out.
    assert!(
        matches!(&state.stage, Stage::Brigade { id: 1, panes, .. } if panes.is_empty()),
        "{:?}",
        state.stage
    );
    assert_eq!(state.focus, Focus::Pane);

    refused(&mut state, &mut app, key("dir"));

    assert!(matches!(state.stage, Stage::Empty), "{:?}", state.stage);
    assert_eq!(state.focus, Focus::Sidebar);
    assert!(
        state
            .status
            .as_deref()
            .is_some_and(|text| text.contains("already running elsewhere")),
        "{:?}",
        state.status
    );
}

#[test]
fn a_second_staging_while_the_directors_open_is_out_opens_nobody() {
    let (mut state, mut app) = scene();
    let first = stage(&mut state, &mut app, full_roster());
    assert_eq!(opens(&first), [pair("director", "dir")]);

    // Enter pressed twice.
    let second = stage(&mut state, &mut app, full_roster());
    assert!(opens(&second).is_empty(), "{second:?}");
    assert!(
        matches!(&state.stage, Stage::Brigade { id: 1, .. }),
        "still staged: {:?}",
        state.stage
    );

    // Refused after both: still nobody was opened, and nobody is ended.
    let after = refused(&mut state, &mut app, key("dir"));
    assert!(
        opens(&after).is_empty() && hang_ups(&after).is_empty(),
        "{after:?}"
    );
    assert!(matches!(state.stage, Stage::Empty));
}

#[test]
fn the_directors_spawn_opens_everyone_else_resumes_and_creations() {
    let (mut state, mut app) = scene();
    stage(&mut state, &mut app, full_roster());

    let after = spawned(&mut state, &mut app, key("dir"));
    assert_eq!(opens(&after), everyone_else(), "{after:?}");
    // The Director is on the stage it was opened for, and the others join it as
    // they arrive.
    let staged_panes = |state: &EmporiumState| match &state.stage {
        Stage::Brigade { id: 1, panes, .. } => panes.clone(),
        other => panic!("expected brigade 1 staged, got {other:?}"),
    };
    assert_eq!(staged_panes(&state), [key("dir")]);
    for cmd in &after {
        if let Cmd::OpenEmbedded { key, .. } = cmd {
            let more = spawned(&mut state, &mut app, key.clone());
            assert!(opens(&more).is_empty(), "{more:?}");
        }
    }
    assert_eq!(staged_panes(&state).len(), 5);
    assert!(state.pending_opens.is_empty());
}

#[test]
fn a_staging_repeated_before_the_directors_spawn_still_opens_each_member_once() {
    let (mut state, mut app) = scene();
    stage(&mut state, &mut app, full_roster());
    stage(&mut state, &mut app, full_roster());

    let after = spawned(&mut state, &mut app, key("dir"));
    assert_eq!(opens(&after), everyone_else(), "{after:?}");
    // And a staging after it finds every open out.
    let again = stage(&mut state, &mut app, full_roster());
    assert!(opens(&again).is_empty(), "{again:?}");
}

#[test]
fn the_directors_spawn_stages_from_the_newest_read() {
    // The store gained a Worker between two presses of Enter: the second read is
    // the one that knows it.
    let (mut state, mut app) = scene();
    let older = vec![
        member("director", BrigadeRole::Director, Some("dir")),
        member("worker-1", BrigadeRole::Worker, Some("w1")),
    ];
    let mut newer = older.clone();
    newer.push(member("worker-2", BrigadeRole::Worker, None));
    stage(&mut state, &mut app, older);
    stage(&mut state, &mut app, newer);

    let after = spawned(&mut state, &mut app, key("dir"));
    assert_eq!(
        opens(&after),
        [pair("worker-1", "w1"), pair("worker-2", "")],
        "{after:?}"
    );
}

#[test]
fn a_member_that_already_has_a_pane_is_shown_while_the_director_is_awaited() {
    // Adopting a live pane opens nothing, so it does not wait.
    let (mut state, mut app) = scene();
    let worker = key("w1");
    state.screens.insert(worker.clone(), Screen::new(24, 80));
    state
        .member_tokens
        .insert(worker.clone(), "worker-1".to_string());
    state.member_brigades.insert(worker.clone(), 1);

    let staged = stage(&mut state, &mut app, full_roster());
    assert_eq!(opens(&staged), [pair("director", "dir")], "{staged:?}");
    assert!(
        matches!(&state.stage, Stage::Brigade { id: 1, panes, .. } if *panes == [worker.clone()]),
        "{:?}",
        state.stage
    );

    let after = spawned(&mut state, &mut app, key("dir"));
    assert_eq!(
        opens(&after),
        [
            pair("goinkyo", "g1"),
            pair("planner", "p1"),
            pair("worker-2", "")
        ],
        "{after:?}"
    );
}

#[test]
fn with_the_director_already_hosted_a_staging_opens_the_others_at_once() {
    let (mut state, mut app) = scene();
    let director = key("dir");
    state.screens.insert(director.clone(), Screen::new(24, 80));
    state
        .member_tokens
        .insert(director.clone(), DIRECTOR_TOKEN.to_string());
    state.member_brigades.insert(director, 1);

    let staged = stage(&mut state, &mut app, full_roster());
    assert_eq!(opens(&staged), everyone_else(), "{staged:?}");
}

#[test]
fn an_operator_who_went_elsewhere_keeps_that_stage_and_the_members_open_behind_it() {
    let (mut state, mut app) = scene();
    stage(&mut state, &mut app, full_roster());
    let solo = key("solo");
    state.screens.insert(solo.clone(), Screen::new(24, 80));
    state.stage = Stage::Solo(solo.clone());

    let after = spawned(&mut state, &mut app, key("dir"));
    assert_eq!(opens(&after), everyone_else(), "{after:?}");
    assert!(
        matches!(&state.stage, Stage::Solo(staged) if *staged == solo),
        "{:?}",
        state.stage
    );
}

#[test]
fn a_brigade_disbanded_while_its_director_was_opening_opens_nobody_else() {
    // Its members would be ended as they arrived (`update_spawned`): the same
    // young pane hung up, by another road.
    let (mut state, mut app) = scene();
    stage(&mut state, &mut app, full_roster());
    send(
        &mut state,
        &mut app,
        Event::Disbanded {
            brigade_id: 1,
            result: Ok((Default::default(), Default::default())),
        },
    );

    let after = spawned(&mut state, &mut app, key("dir"));
    assert!(opens(&after).is_empty(), "{after:?}");
    assert!(
        hang_ups(&after).is_empty(),
        "the Director stays, as a single session: {after:?}"
    );
    assert!(state.screens.contains_key(&key("dir")));
}

#[test]
fn a_brigade_closed_while_its_director_was_opening_ends_the_director_and_opens_nobody() {
    let (mut state, mut app) = scene();
    stage(&mut state, &mut app, full_roster());
    state.closing.insert(1, now().into());

    let after = spawned(&mut state, &mut app, key("dir"));
    assert!(opens(&after).is_empty(), "{after:?}");
    // The Director has only just landed, so its end is on record and its hang-up
    // is held until it is `HANGUP_MIN_PANE_AGE` old.
    assert!(hang_ups(&after).is_empty(), "{after:?}");
    assert!(state.expected_exits.contains_key(&key("dir")));
    let later = send_at(
        &mut state,
        &mut app,
        Event::Tick {
            relay: Vec::new(),
            brigades: Vec::new(),
        },
        now() + HANGUP_MIN_PANE_AGE + std::time::Duration::from_millis(10),
    );
    assert!(opens(&later).is_empty(), "{later:?}");
    assert_eq!(hang_ups(&later), [key("dir")], "{later:?}");
}

#[test]
fn a_failure_of_another_open_while_the_directors_is_out_keeps_the_stage() {
    // The empty stage a failed open leaves behind is only emptied when nothing of
    // the brigade is still on its way: `pending_opens_of` counts the Director's
    // own open, which is what keeps the stage staging set for the Director's
    // answer. A solo session refused meanwhile has no say in it.
    let (mut state, mut app) = scene();
    stage(&mut state, &mut app, full_roster());
    state.pending_opens.insert(key("solo"), PendingOpen::Solo);

    refused(&mut state, &mut app, key("solo"));

    assert!(
        matches!(&state.stage, Stage::Brigade { id: 1, .. }),
        "{:?}",
        state.stage
    );
    let after = spawned(&mut state, &mut app, key("dir"));
    assert_eq!(opens(&after), everyone_else(), "{after:?}");
}
