//! A new agy pane that the operator typed into before its first prompt was
//! reported is never bound to the conversation it made (agy 1.6.1 makes it on
//! `/rename`; [`crate::agy_bind`]), so its row reads open with no pane under its
//! key. Every entrance to that row is turned away with the one answer of
//! [`settle_agy_holder_refusal`]: nothing stored, nothing opened, the pane brought
//! to the stage and named. Everything here is driven through real `Event`s, so the
//! same tests describe the behaviour before the answer existed.

use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::agy_bind::AgySeen;
use crate::app::App;
use crate::config::{AgyInstall, BrigadeConfig, WorkerAgentSetting};
use crate::model::{Activity, AgeBucket, AgentKind, BrigadeRole, DIRECTOR_TOKEN, SessionRow};

use super::*;

const CONV: &str = "conv";
const FOLDER: &str = "/work/alpha";

#[allow(clippy::disallowed_methods)]
fn now() -> Instant {
    Instant::now()
}

/// A Worker whose product needs no question, so `B` goes straight to the store.
fn config() -> BrigadeConfig {
    BrigadeConfig {
        worker_agent: WorkerAgentSetting::Claude,
        ..BrigadeConfig::default()
    }
}

fn feed(state: &mut EmporiumState, app: &mut App, event: Event, at: Instant) -> Vec<Cmd> {
    update(state, app, &config(), event, at)
}

fn agy_row(activity: Activity) -> SessionRow {
    SessionRow {
        id: CONV.to_string(),
        agent: AgentKind::Agy,
        title: Some("renamed".to_string()),
        cwd: Some(PathBuf::from(FOLDER)),
        dialog_open: false,
        activity,
        is_agent: false,
        preview: None,
        mtime: std::time::SystemTime::UNIX_EPOCH,
        size: 0,
        source_archived: false,
        archived: false,
    }
}

/// How the conversation's row is reached.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Entrance {
    /// Enter on the row, in no Brigade.
    Enter,
    /// `B` on the row, in no Brigade.
    Brigade,
    /// `x` on the row, which has no pane.
    Close,
    /// Enter on the row of a stored Brigade whose agy Director has no pane.
    StageDirector,
    /// The shell refusing the resume as running elsewhere, the row read idle.
    AlreadyRunning,
}

const ENTRANCES: [Entrance; 5] = [
    Entrance::Enter,
    Entrance::Brigade,
    Entrance::Close,
    Entrance::StageDirector,
    Entrance::AlreadyRunning,
];

struct Scene {
    state: EmporiumState,
    app: App,
    panes: Vec<SessionKey>,
    at: Instant,
}

/// `count` new agy panes in `pane_folder`, the newest index read listing the
/// conversation in their folder only when it is the conversation's, and the
/// operator in the list with nothing on the stage (where a formation would have
/// left them).
fn scene(entrance: Entrance, count: usize, pane_folder: &str, typed: bool) -> Scene {
    let activity = if entrance == Entrance::AlreadyRunning {
        Activity::Idle(AgeBucket::Today)
    } else {
        Activity::Alive
    };
    let mut state = EmporiumState::new(PrefixKey::default());
    let mut app = App::new(vec![agy_row(activity)]);
    let at = now();
    feed(
        &mut state,
        &mut app,
        Event::Resized {
            width: 160,
            height: 48,
        },
        at,
    );
    let mut panes = Vec::new();
    for _ in 0..count {
        let pane = state.mint_plain_key(Path::new(pane_folder));
        state.pending_opens.insert(pane.clone(), PendingOpen::Solo);
        feed(
            &mut state,
            &mut app,
            Event::Spawned {
                key: pane.clone(),
                agent: Some(AgentKind::Agy),
            },
            at,
        );
        assert!(state.agy_binders.contains_key(&pane));
        if typed {
            state.last_given_input.insert(pane.clone(), at);
        }
        panes.push(pane);
    }
    let in_folder = if pane_folder == FOLDER {
        panes.clone()
    } else {
        Vec::new()
    };
    feed(
        &mut state,
        &mut app,
        Event::AgyIndexRead {
            panes: panes.clone(),
            rows: vec![AgySeen {
                id: CONV.to_string(),
                open: true,
                panes: in_folder,
            }],
            ids: vec![CONV.to_string()],
        },
        at,
    );
    assert!(
        panes.iter().all(|pane| state.screens.contains_key(pane)),
        "nothing is bound: no prompt was reported"
    );
    state.stage = Stage::Empty;
    state.focus = Focus::Sidebar;
    Scene {
        state,
        app,
        panes,
        at,
    }
}

fn resolved(membership: Option<(BrigadeId, MemberToken, BrigadeRole)>) -> Event {
    let members = membership.as_ref().map(|_| {
        vec![
            (
                DIRECTOR_TOKEN.to_string(),
                BrigadeRole::Director,
                Some(CONV.to_string()),
            ),
            (
                "worker-1".to_string(),
                BrigadeRole::Worker,
                Some("w1".to_string()),
            ),
        ]
    });
    Event::MembershipResolved {
        session_id: CONV.to_string(),
        membership,
        members,
        layout: None,
        names: Vec::new(),
        worker_rows: Vec::new(),
    }
}

/// The membership answer, and the reading of whether agy is installed when the
/// route waits for one.
fn resolve(
    scene: &mut Scene,
    purpose: PendingMembership,
    membership: Option<(BrigadeId, MemberToken, BrigadeRole)>,
) -> Vec<Cmd> {
    scene.state.pending_membership = Some((purpose, CONV.to_string()));
    let mut cmds = feed(
        &mut scene.state,
        &mut scene.app,
        resolved(membership),
        scene.at,
    );
    if cmds.contains(&Cmd::ReadAgyInstall) {
        cmds = feed(
            &mut scene.state,
            &mut scene.app,
            Event::AgyInstallRead {
                install: AgyInstall::Ready,
            },
            scene.at,
        );
    }
    cmds
}

fn press(scene: &mut Scene, entrance: Entrance) -> Vec<Cmd> {
    match entrance {
        Entrance::Enter => resolve(scene, PendingMembership::Activate, None),
        Entrance::Brigade => resolve(scene, PendingMembership::BrigadeKey, None),
        Entrance::Close => resolve(scene, PendingMembership::CloseKey, None),
        Entrance::StageDirector => resolve(
            scene,
            PendingMembership::Activate,
            Some((1, DIRECTOR_TOKEN.to_string(), BrigadeRole::Director)),
        ),
        Entrance::AlreadyRunning => {
            let mut cmds = resolve(scene, PendingMembership::Activate, None);
            if opens(&cmds) {
                cmds.extend(feed(
                    &mut scene.state,
                    &mut scene.app,
                    Event::SpawnFailed {
                        key: SessionKey::from_id(CONV),
                        error: "already running elsewhere".to_string(),
                        refusal: SpawnRefusal::AlreadyRunning,
                        os_error: None,
                    },
                    scene.at,
                ));
            }
            cmds
        }
    }
}

fn opens(cmds: &[Cmd]) -> bool {
    cmds.iter()
        .any(|cmd| matches!(cmd, Cmd::OpenEmbedded { .. }))
}

fn stores(cmds: &[Cmd]) -> bool {
    cmds.iter().any(|cmd| matches!(cmd, Cmd::Store(_)))
}

fn names_a_holder(state: &EmporiumState) -> bool {
    state
        .status
        .as_deref()
        .is_some_and(|status| status.contains("unidentified agy pane"))
}

fn marked(state: &EmporiumState, pane: &SessionKey) -> bool {
    state.tile_label(pane).ends_with(UNIDENTIFIED_MARK)
}

/// What each entrance does when nothing holds the row back.
fn went_on(entrance: Entrance, scene: &Scene, cmds: &[Cmd]) -> bool {
    match entrance {
        Entrance::Enter | Entrance::StageDirector => opens(cmds),
        Entrance::Brigade => cmds
            .iter()
            .any(|cmd| matches!(cmd, Cmd::Store(StoreIntent::FormBrigade { .. }))),
        Entrance::Close => scene
            .state
            .status
            .as_deref()
            .is_some_and(|status| status.ends_with("has no open pane")),
        Entrance::AlreadyRunning => scene
            .state
            .status
            .as_deref()
            .is_some_and(|status| status.starts_with("failed to open")),
    }
}

#[test]
fn every_entrance_is_turned_away_to_the_pane_that_may_hold_the_row() {
    for entrance in ENTRANCES {
        let mut scene = scene(entrance, 1, FOLDER, true);
        let pane = scene.panes[0].clone();
        let cmds = press(&mut scene, entrance);
        let what = format!("{entrance:?}: {cmds:?}, status {:?}", scene.state.status);
        assert!(!stores(&cmds), "nothing is stored: {what}");
        if entrance != Entrance::AlreadyRunning {
            assert!(!opens(&cmds), "nothing is opened: {what}");
        }
        assert!(
            matches!(&scene.state.stage, Stage::Solo(shown) if *shown == pane),
            "the pane is brought to the stage: {what}, stage {:?}",
            scene.state.stage
        );
        assert_eq!(scene.state.focus, Focus::Pane, "and focused: {what}");
        assert!(names_a_holder(&scene.state), "and named: {what}");
        assert!(marked(&scene.state, &pane), "and its tile marked: {what}");
        assert!(
            scene.state.screens.contains_key(&pane),
            "and left running: {what}"
        );
    }
}

#[test]
fn a_pane_in_another_folder_holds_nothing_back() {
    for entrance in ENTRANCES {
        let mut scene = scene(entrance, 1, "/work/beta", true);
        let cmds = press(&mut scene, entrance);
        let what = format!("{entrance:?}: {cmds:?}, status {:?}", scene.state.status);
        assert!(went_on(entrance, &scene, &cmds), "{what}");
        assert!(!names_a_holder(&scene.state), "{what}");
    }
}

#[test]
fn a_pane_nobody_typed_into_holds_nothing_back() {
    for entrance in ENTRANCES {
        let mut scene = scene(entrance, 1, FOLDER, false);
        let cmds = press(&mut scene, entrance);
        let what = format!("{entrance:?}: {cmds:?}, status {:?}", scene.state.status);
        assert!(went_on(entrance, &scene, &cmds), "{what}");
        assert!(!names_a_holder(&scene.state), "{what}");
    }
}

#[test]
fn with_two_panes_that_may_hold_the_row_both_are_named() {
    for entrance in ENTRANCES {
        let mut scene = scene(entrance, 2, FOLDER, true);
        let cmds = press(&mut scene, entrance);
        let what = format!("{entrance:?}: {cmds:?}, status {:?}", scene.state.status);
        assert!(!stores(&cmds), "{what}");
        let status = scene.state.status.clone().unwrap_or_default();
        assert!(status.contains("one of 2 unidentified agy panes"), "{what}");
        for pane in &scene.panes {
            assert!(marked(&scene.state, pane), "{pane:?} is marked: {what}");
        }
        assert!(
            scene.panes.iter().any(|pane| scene.state.stage.holds(pane)),
            "{what}"
        );
    }
}

/// After any refusal, no agy pane banto hosts is off the stage with no way back:
/// one is on the stage, and asking for the row again the same way brings each of
/// the others,
/// so a pane the refusal named is never left reachable only from the quit dialog
/// (where a formation over the pane left it before).
#[test]
fn after_any_refusal_every_pane_that_may_hold_the_row_can_be_reached() {
    for entrance in ENTRANCES {
        for count in [1, 2] {
            let mut scene = scene(entrance, count, FOLDER, true);
            let mut shown = HashSet::new();
            let first = press(&mut scene, entrance);
            assert!(!stores(&first), "{entrance:?} x{count}: {first:?}");
            if let Some(key) = scene.state.stage.focused_key() {
                shown.insert(key.clone());
            }
            for _ in 1..count {
                // The same entrance again. A row read idle is opened again, and the
                // shell refuses it again.
                let again = press(&mut scene, entrance);
                assert!(
                    !stores(&again) && (entrance == Entrance::AlreadyRunning || !opens(&again)),
                    "{entrance:?} x{count}: {again:?}"
                );
                if let Some(key) = scene.state.stage.focused_key() {
                    shown.insert(key.clone());
                }
            }
            for pane in &scene.panes {
                assert!(
                    shown.contains(pane),
                    "{entrance:?} x{count}: {pane:?} never came to the stage; shown {shown:?}"
                );
                assert!(scene.state.screens.contains_key(pane));
            }
        }
    }
}

/// The refusal ends once the pane is gone: closing it frees the row, and `B` then
/// forms (the scenario's second half).
#[test]
fn once_the_pane_is_closed_the_row_forms() {
    let mut scene = scene(Entrance::Brigade, 1, FOLDER, true);
    let pane = scene.panes[0].clone();
    let cmds = press(&mut scene, Entrance::Brigade);
    assert!(!stores(&cmds), "{cmds:?}");
    feed(
        &mut scene.state,
        &mut scene.app,
        Event::PtyExited {
            key: pane.clone(),
            reason: None,
        },
        scene.at,
    );
    assert!(!scene.state.screens.contains_key(&pane));
    let cmds = press(&mut scene, Entrance::Brigade);
    assert!(
        cmds.iter()
            .any(|cmd| matches!(cmd, Cmd::Store(StoreIntent::FormBrigade { .. }))),
        "{cmds:?}, status {:?}",
        scene.state.status
    );
}

/// A Claude or Codex row in the same folder is never judged by it.
#[test]
fn other_products_rows_are_not_held_by_an_agy_pane() {
    for agent in [AgentKind::ClaudeCode, AgentKind::Codex] {
        let mut scene = scene(Entrance::Enter, 1, FOLDER, true);
        let mut row = agy_row(Activity::Alive);
        row.agent = agent;
        scene.app = App::new(vec![row]);
        let cmds = press(&mut scene, Entrance::Enter);
        assert!(opens(&cmds), "{agent:?}: {cmds:?}");
        assert!(!names_a_holder(&scene.state));
    }
}
