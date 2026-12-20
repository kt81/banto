//! A route that would start an agy Director asks whether agy is installed before it
//! does anything, and says why not in the words the launch uses. Everything here
//! is driven through real `Event`s: the shell's reading is an
//! `Event::AgyInstallRead`, and what the refusal must leave undone is what the
//! `Cmd`s would have done (a Brigade written, a pane killed, a member opened).

use std::path::PathBuf;
use std::time::Instant;

use crate::app::App;
use crate::config::{AgyInstall, BrigadeConfig, WorkerAgentSetting};
use crate::model::{Activity, AgentKind, BrigadeRole, SessionRow};
use crate::screen::Screen;

use super::*;

#[allow(clippy::disallowed_methods)]
fn now() -> Instant {
    Instant::now()
}

fn row(id: &str, agent: AgentKind) -> SessionRow {
    SessionRow {
        id: id.to_string(),
        agent,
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

/// A Worker whose product the Director's can follow, so formation does not stop
/// to ask which.
fn config() -> BrigadeConfig {
    BrigadeConfig {
        worker_agent: WorkerAgentSetting::Claude,
        ..BrigadeConfig::default()
    }
}

fn resolved(session_id: &str, membership: Option<(BrigadeId, MemberToken, BrigadeRole)>) -> Event {
    let members = membership.as_ref().map(|_| {
        vec![
            (
                DIRECTOR_TOKEN.to_string(),
                BrigadeRole::Director,
                Some(session_id.to_string()),
            ),
            (
                "worker-1".to_string(),
                BrigadeRole::Worker,
                Some("w1".to_string()),
            ),
        ]
    });
    Event::MembershipResolved {
        session_id: session_id.to_string(),
        membership,
        members,
        layout: None,
        names: Vec::new(),
        worker_rows: Vec::new(),
    }
}

fn read(state: &mut EmporiumState, app: &mut App, install: AgyInstall) -> Vec<Cmd> {
    update(
        state,
        app,
        &config(),
        Event::AgyInstallRead { install },
        now(),
    )
}

/// Enter on the Director's row of a stored Brigade.
fn stage(state: &mut EmporiumState, app: &mut App) -> Vec<Cmd> {
    state.pending_membership = Some((PendingMembership::Activate, "dir".to_string()));
    update(
        state,
        app,
        &config(),
        resolved(
            "dir",
            Some((1, DIRECTOR_TOKEN.to_string(), BrigadeRole::Director)),
        ),
        now(),
    )
}

/// `B` on a row that is in no Brigade.
fn form(state: &mut EmporiumState, app: &mut App) -> Vec<Cmd> {
    state.pending_membership = Some((PendingMembership::BrigadeKey, "dir".to_string()));
    update(state, app, &config(), resolved("dir", None), now())
}

fn app_of(agent: AgentKind) -> App {
    App::new(vec![row("dir", agent), row("w1", AgentKind::ClaudeCode)])
}

fn opens(cmds: &[Cmd]) -> usize {
    cmds.iter()
        .filter(|cmd| matches!(cmd, Cmd::OpenEmbedded { .. }))
        .count()
}

fn formed(cmds: &[Cmd]) -> bool {
    cmds.iter()
        .any(|cmd| matches!(cmd, Cmd::Store(StoreIntent::FormBrigade { .. })))
}

fn said_not_installed(state: &EmporiumState) -> bool {
    state.status.as_deref() == AgyInstall::NotInstalled.refusal()
}

#[test]
fn staging_an_agy_director_that_is_not_installed_opens_nothing() {
    let mut state = EmporiumState::new(PrefixKey::default());
    let mut app = app_of(AgentKind::Agy);
    // Nothing happens until the reading is in: the event is held.
    assert_eq!(stage(&mut state, &mut app), [Cmd::ReadAgyInstall]);
    assert!(
        state.pending_membership.is_some(),
        "the answer is still waited for"
    );
    let cmds = read(&mut state, &mut app, AgyInstall::NotInstalled);
    // Not the Director and not the Worker: a Worker started before the Director is
    // refused would be a pane, and a Claude Worker's wiring written, for nothing.
    assert_eq!(opens(&cmds), 0, "{cmds:?}");
    assert!(cmds.is_empty(), "{cmds:?}");
    assert!(said_not_installed(&state), "{:?}", state.status);
    assert!(state.pending_membership.is_none());
}

#[test]
fn an_attempt_that_waits_for_the_reading_says_so_and_the_answer_takes_it_back() {
    let mut state = EmporiumState::new(PrefixKey::default());
    let mut app = app_of(AgentKind::Agy);
    assert_eq!(stage(&mut state, &mut app), [Cmd::ReadAgyInstall]);
    assert_eq!(state.status.as_deref(), Some(AGY_CHECKING));
    read(&mut state, &mut app, AgyInstall::Ready);
    assert!(state.status.is_none(), "{:?}", state.status);
}

#[test]
fn an_answer_that_never_comes_does_not_hold_every_later_attempt() {
    let mut state = EmporiumState::new(PrefixKey::default());
    let mut app = app_of(AgentKind::Agy);
    let start = now();
    let attempt = |state: &mut EmporiumState, app: &mut App, at: Instant| {
        state.pending_membership = Some((PendingMembership::Activate, "dir".to_string()));
        update(
            state,
            app,
            &config(),
            resolved(
                "dir",
                Some((1, DIRECTOR_TOKEN.to_string(), BrigadeRole::Director)),
            ),
            at,
        )
    };
    assert_eq!(attempt(&mut state, &mut app, start), [Cmd::ReadAgyInstall]);
    // Within the limit the second attempt joins the read that is out.
    let soon = start + AGY_READ_GIVE_UP - Duration::from_secs(1);
    assert!(attempt(&mut state, &mut app, soon).is_empty());
    // Past it, with nothing having come back, the next attempt asks anew.
    let late = start + AGY_READ_GIVE_UP + Duration::from_secs(1);
    assert_eq!(attempt(&mut state, &mut app, late), [Cmd::ReadAgyInstall]);
    // Whichever answer comes replays every attempt that was held. The first
    // opens the Director, the others find that open out, and the Worker follows
    // the Director's spawn.
    let cmds = read(&mut state, &mut app, AgyInstall::Ready);
    assert_eq!(opens(&cmds), 1, "{cmds:?}");
    let cmds = with_the_staged_directors_spawn(&mut state, &mut app, &config(), cmds, late);
    assert_eq!(opens(&cmds), 2, "{cmds:?}");
}

#[test]
fn staging_an_agy_director_that_is_installed_opens_it_and_its_workers() {
    let mut state = EmporiumState::new(PrefixKey::default());
    let mut app = app_of(AgentKind::Agy);
    assert_eq!(stage(&mut state, &mut app), [Cmd::ReadAgyInstall]);
    let cmds = read(&mut state, &mut app, AgyInstall::Ready);
    let cmds = with_the_staged_directors_spawn(&mut state, &mut app, &config(), cmds, now());
    assert_eq!(opens(&cmds), 2, "{cmds:?}");
    assert!(state.status.is_none(), "{:?}", state.status);
}

#[test]
fn forming_a_brigade_from_an_agy_row_that_is_not_installed_writes_nothing() {
    let mut state = EmporiumState::new(PrefixKey::default());
    let mut app = app_of(AgentKind::Agy);
    assert_eq!(form(&mut state, &mut app), [Cmd::ReadAgyInstall]);
    let cmds = read(&mut state, &mut app, AgyInstall::NotInstalled);
    assert!(!formed(&cmds), "{cmds:?}");
    assert!(cmds.is_empty(), "{cmds:?}");
    assert!(said_not_installed(&state), "{:?}", state.status);
    assert!(
        app.modal().is_none(),
        "no question is asked for a Brigade that cannot form"
    );
    assert!(state.pending_brigade_formation.is_none());
}

#[test]
fn forming_a_brigade_from_an_agy_row_that_is_installed_forms_it() {
    let mut state = EmporiumState::new(PrefixKey::default());
    let mut app = app_of(AgentKind::Agy);
    assert_eq!(form(&mut state, &mut app), [Cmd::ReadAgyInstall]);
    let cmds = read(&mut state, &mut app, AgyInstall::Ready);
    assert!(formed(&cmds), "{cmds:?}");
}

#[test]
fn reopening_an_agy_director_that_is_not_installed_leaves_its_pane_running() {
    let mut state = EmporiumState::new(PrefixKey::default());
    state
        .screens
        .insert(SessionKey::from_id("dir"), Screen::new(24, 80));
    let mut app = app_of(AgentKind::Agy);
    assert_eq!(form(&mut state, &mut app), [Cmd::ReadAgyInstall]);
    let cmds = read(&mut state, &mut app, AgyInstall::NotInstalled);
    // No question, and so no confirmation that could kill the conversation that is
    // running for one that cannot start.
    assert!(cmds.is_empty(), "{cmds:?}");
    assert!(app.modal().is_none());
    assert!(state.pending_director_reopen.is_none());
    assert!(said_not_installed(&state), "{:?}", state.status);
    assert!(state.screens.contains_key(&SessionKey::from_id("dir")));

    // A confirmation that is already open and then finds agy gone does not kill
    // the pane either.
    app.open_confirm_director_reopen_modal("dir".to_string(), "dir".to_string());
    let cmds = confirm_director_reopen_modal(&mut state, &mut app, &config(), now());
    assert!(cmds.is_empty(), "{cmds:?}");
    assert!(state.pending_director_reopen.is_none());
}

#[test]
fn reopening_an_agy_director_that_is_installed_asks_first() {
    let mut state = EmporiumState::new(PrefixKey::default());
    state
        .screens
        .insert(SessionKey::from_id("dir"), Screen::new(24, 80));
    let mut app = app_of(AgentKind::Agy);
    assert_eq!(form(&mut state, &mut app), [Cmd::ReadAgyInstall]);
    let cmds = read(&mut state, &mut app, AgyInstall::Ready);
    assert!(cmds.is_empty(), "{cmds:?}");
    assert!(matches!(
        app.modal(),
        Some(Modal::ConfirmDirectorReopen { .. })
    ));
}

#[test]
fn the_reading_is_taken_again_for_each_attempt() {
    let mut state = EmporiumState::new(PrefixKey::default());
    let mut app = app_of(AgentKind::Agy);
    assert_eq!(form(&mut state, &mut app), [Cmd::ReadAgyInstall]);
    assert!(read(&mut state, &mut app, AgyInstall::NotInstalled).is_empty());
    // The operator ran `banto agy install` in another terminal: the next attempt
    // asks again, and passes, with no restart in between.
    assert_eq!(form(&mut state, &mut app), [Cmd::ReadAgyInstall]);
    let cmds = read(&mut state, &mut app, AgyInstall::Ready);
    assert!(formed(&cmds), "{cmds:?}");
    // And the other way: what was installed and no longer is stops the third.
    let mut app = app_of(AgentKind::Agy);
    assert_eq!(form(&mut state, &mut app), [Cmd::ReadAgyInstall]);
    let cmds = read(&mut state, &mut app, AgyInstall::NotInstalled);
    assert!(!formed(&cmds), "{cmds:?}");
}

#[test]
fn a_second_attempt_while_a_reading_is_out_joins_it() {
    let mut state = EmporiumState::new(PrefixKey::default());
    let mut app = app_of(AgentKind::Agy);
    assert_eq!(form(&mut state, &mut app), [Cmd::ReadAgyInstall]);
    // A reading is out already: the second is held for it and does not ask.
    assert!(form(&mut state, &mut app).is_empty());
    // One answer releases both, and only one Brigade is formed: the first took
    // the answer the second was held for.
    let cmds = read(&mut state, &mut app, AgyInstall::Ready);
    let forms = cmds
        .iter()
        .filter(|cmd| matches!(cmd, Cmd::Store(StoreIntent::FormBrigade { .. })))
        .count();
    assert_eq!(forms, 1, "{cmds:?}");
    assert!(state.agy_held.is_empty());
}

#[test]
fn a_route_that_starts_no_agy_director_is_not_held() {
    for agent in [AgentKind::ClaudeCode, AgentKind::Codex] {
        let mut state = EmporiumState::new(PrefixKey::default());
        let mut app = app_of(agent);
        let cmds = stage(&mut state, &mut app);
        assert!(!cmds.contains(&Cmd::ReadAgyInstall), "{agent:?}: {cmds:?}");
        assert!(state.agy_held.is_empty());
    }
    // An agy row that is a Worker, or is closed, never starts a Director.
    for purpose in [
        PendingMembership::CloseKey,
        PendingMembership::DismissWorker,
    ] {
        let mut state = EmporiumState::new(PrefixKey::default());
        let mut app = app_of(AgentKind::Agy);
        state.pending_membership = Some((purpose, "dir".to_string()));
        let cmds = update(
            &mut state,
            &mut app,
            &config(),
            resolved("dir", None),
            now(),
        );
        assert!(!cmds.contains(&Cmd::ReadAgyInstall), "{cmds:?}");
    }
}

#[test]
fn the_refusal_is_said_in_the_words_the_launch_uses() {
    use crate::config::MemberRefusal;
    assert_eq!(
        AgyInstall::NotInstalled.refusal(),
        MemberRefusal::AgyNotInstalled.agy_sentence()
    );
    assert_eq!(
        AgyInstall::Unsupported.refusal(),
        MemberRefusal::AgyUnsupportedHere.agy_sentence()
    );
    assert_eq!(AgyInstall::Ready.refusal(), None);
    let mut state = EmporiumState::new(PrefixKey::default());
    let mut app = app_of(AgentKind::Agy);
    form(&mut state, &mut app);
    read(&mut state, &mut app, AgyInstall::Unsupported);
    assert_eq!(state.status.as_deref(), AgyInstall::Unsupported.refusal());
}
