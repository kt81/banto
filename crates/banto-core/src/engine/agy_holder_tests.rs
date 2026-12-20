//! An agy pane banto hosts may hold a conversation that is not the one under its
//! key: one made before its first prompt was reported, which is never bound
//! (agy 1.6.1 makes it on `/rename`; [`crate::agy_bind`]), or one it moved to with
//! `/new`, `/clear`, `/fork` or `/resume`, which banto does not follow. Such a row
//! reads open with no pane under its key, and every entrance to it is turned away
//! with the one answer of [`settle_agy_holder_refusal`]: nothing stored, nothing
//! opened past the shell's refusal, the pane brought to the stage and named.
//! Everything here is driven through real `Event`s, so the same tests describe the
//! behaviour before the answer existed.

use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::app::App;
use crate::config::{AgyInstall, BrigadeConfig, WorkerAgentSetting};
use crate::model::{Activity, AgeBucket, AgentKind, BrigadeRole, DIRECTOR_TOKEN, SessionRow};

use super::*;

const CONV: &str = "conv";
const FOLDER: &str = "/work/alpha";
/// Where the conversations bound panes were opened on live: not the row's folder,
/// since `/resume` crosses folders and no folder is compared.
const ELSEWHERE: &str = "/work/beta";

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

fn agy_row(id: &str, folder: &str, activity: Activity) -> SessionRow {
    SessionRow {
        id: id.to_string(),
        agent: AgentKind::Agy,
        title: Some(format!("{id} title")),
        cwd: Some(PathBuf::from(folder)),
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

fn idle() -> Activity {
    Activity::Idle(AgeBucket::Today)
}

/// How the conversation's row is reached.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Entrance {
    /// Enter on the row, in no Brigade: the open goes to the shell, which refuses
    /// it while the lock is held.
    Enter,
    /// `B` on the row, in no Brigade.
    Brigade,
    /// `x` on the row, which has no pane.
    Close,
    /// Enter on the row of a stored Brigade whose agy Director has no pane.
    StageDirector,
}

const ENTRANCES: [Entrance; 4] = [
    Entrance::Enter,
    Entrance::Brigade,
    Entrance::Close,
    Entrance::StageDirector,
];

/// One agy pane banto hosts.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Pane {
    /// Started with no conversation and never bound, in the row's folder.
    New,
    /// Opened on a conversation of its own elsewhere, whose row reads open or not.
    Bound { own_open: bool },
}

struct Scene {
    state: EmporiumState,
    app: App,
    panes: Vec<SessionKey>,
    /// Whether agy's lock on the row is held when it is read now.
    lock_held: bool,
    /// How many readings of the lock the core asked for.
    presence_reads: usize,
    at: Instant,
}

/// The row, read open by the list (`row_open`), and `panes`, with the operator in
/// the list and nothing on the stage (where a formation would have left them).
fn scene_with(panes: &[Pane], typed: bool, row_open: bool, lock_held: bool) -> Scene {
    let mut rows = vec![agy_row(
        CONV,
        FOLDER,
        if row_open { Activity::Alive } else { idle() },
    )];
    let mut keys = Vec::new();
    let mut state = EmporiumState::new(PrefixKey::default());
    for (index, pane) in panes.iter().enumerate() {
        keys.push(match pane {
            Pane::New => state.mint_plain_key(Path::new(FOLDER)),
            Pane::Bound { own_open } => {
                let id = format!("own{index}");
                rows.push(agy_row(
                    &id,
                    ELSEWHERE,
                    if *own_open { Activity::Alive } else { idle() },
                ));
                SessionKey::from_id(&id)
            }
        });
    }
    let mut app = App::new(rows);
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
    for key in &keys {
        state.pending_opens.insert(key.clone(), PendingOpen::Solo);
        feed(
            &mut state,
            &mut app,
            Event::Spawned {
                key: key.clone(),
                agent: Some(AgentKind::Agy),
            },
            at,
        );
        if typed {
            state.last_given_input.insert(key.clone(), at);
        }
    }
    assert!(keys.iter().all(|key| state.screens.contains_key(key)));
    state.stage = Stage::Empty;
    state.focus = Focus::Sidebar;
    Scene {
        state,
        app,
        panes: keys,
        lock_held,
        presence_reads: 0,
        at,
    }
}

/// `panes`, typed into or not, and the row open by the list and by its lock.
fn scene(panes: &[Pane], typed: bool) -> Scene {
    scene_with(panes, typed, true, true)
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

/// The membership answer, and the readings the route waits for: whether agy is
/// installed, and whether the row's lock is held now.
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
    loop {
        let answer = cmds.iter().find_map(|cmd| match cmd {
            Cmd::ReadAgyInstall => Some(Event::AgyInstallRead {
                install: AgyInstall::Ready,
            }),
            Cmd::ReadAgyPresence { conversation } => Some(Event::AgyPresenceRead {
                conversation: conversation.clone(),
                open: scene.lock_held,
            }),
            _ => None,
        });
        let Some(answer) = answer else {
            return cmds;
        };
        if matches!(answer, Event::AgyPresenceRead { .. }) {
            scene.presence_reads += 1;
        }
        cmds = feed(&mut scene.state, &mut scene.app, answer, scene.at);
    }
}

/// The shell refusing the open of the row as running, which it does while the
/// lock is held.
fn refuse_if_held(scene: &mut Scene, cmds: &mut Vec<Cmd>) {
    if scene.lock_held && opens_the_row(cmds) {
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
}

fn press(scene: &mut Scene, entrance: Entrance) -> Vec<Cmd> {
    let mut cmds = match entrance {
        Entrance::Enter => resolve(scene, PendingMembership::Activate, None),
        Entrance::Brigade => resolve(scene, PendingMembership::BrigadeKey, None),
        Entrance::Close => resolve(scene, PendingMembership::CloseKey, None),
        Entrance::StageDirector => resolve(
            scene,
            PendingMembership::Activate,
            Some((1, DIRECTOR_TOKEN.to_string(), BrigadeRole::Director)),
        ),
    };
    refuse_if_held(scene, &mut cmds);
    cmds
}

fn opens_the_row(cmds: &[Cmd]) -> bool {
    cmds.iter()
        .any(|cmd| matches!(cmd, Cmd::OpenEmbedded { target, .. } if target.id == CONV))
}

fn opens(cmds: &[Cmd]) -> bool {
    cmds.iter()
        .any(|cmd| matches!(cmd, Cmd::OpenEmbedded { .. }))
}

fn stores(cmds: &[Cmd]) -> bool {
    cmds.iter().any(|cmd| matches!(cmd, Cmd::Store(_)))
}

fn forms(cmds: &[Cmd]) -> bool {
    cmds.iter()
        .any(|cmd| matches!(cmd, Cmd::Store(StoreIntent::FormBrigade { .. })))
}

/// The answer says no more than banto knows: the row is open in agy, the marked
/// pane may have it because agy switches conversations inside one pane, closing
/// it frees the row, and otherwise the row is open outside banto.
fn names_a_holder(state: &EmporiumState) -> bool {
    state.status.as_deref().is_some_and(|status| {
        status.contains("is open in agy")
            && status.contains("agy can switch conversations inside one pane")
            && (status.contains("x there frees the row")
                || status.contains("x on the one that has it frees the row"))
            && status.contains("is open outside banto")
    })
}

fn marked(state: &EmporiumState, pane: &SessionKey) -> bool {
    state.tile_label(pane).ends_with(UNIDENTIFIED_MARK)
}

/// Whether the entrance did what it does when nothing holds the row back.
fn went_on(entrance: Entrance, scene: &Scene, cmds: &[Cmd]) -> bool {
    let status = scene.state.status.as_deref().unwrap_or_default();
    match entrance {
        // The shell refused it, the lock being held, and said only that.
        Entrance::Enter => opens_the_row(cmds) && status.starts_with("failed to open"),
        Entrance::Brigade => forms(cmds),
        Entrance::Close => status.ends_with("has no open pane"),
        Entrance::StageDirector => opens_the_row(cmds),
    }
}

/// Turned away to `pane`: nothing stored, nothing opened but what the shell
/// refused, the pane on the stage, focused, named, marked and left running.
fn assert_turned_away_to(scene: &Scene, entrance: Entrance, cmds: &[Cmd], pane: &SessionKey) {
    let what = format!("{entrance:?}: {cmds:?}, status {:?}", scene.state.status);
    assert!(!stores(cmds), "nothing is stored: {what}");
    if entrance != Entrance::Enter {
        assert!(!opens(cmds), "nothing is opened: {what}");
    }
    assert!(
        matches!(&scene.state.stage, Stage::Solo(shown) if shown == pane),
        "the pane is brought to the stage: {what}, stage {:?}",
        scene.state.stage
    );
    assert_eq!(scene.state.focus, Focus::Pane, "and focused: {what}");
    assert!(names_a_holder(&scene.state), "and named: {what}");
    assert!(marked(&scene.state, pane), "and its tile marked: {what}");
    assert!(
        scene.state.screens.contains_key(pane),
        "and left running: {what}"
    );
}

#[test]
fn every_entrance_is_turned_away_to_a_new_pane_that_may_hold_the_row() {
    for entrance in ENTRANCES {
        let mut scene = scene(&[Pane::New], true);
        let pane = scene.panes[0].clone();
        let cmds = press(&mut scene, entrance);
        assert_turned_away_to(&scene, entrance, &cmds, &pane);
    }
}

/// A pane bound to a conversation of its own that does not read open has moved
/// somewhere, and may be in this row's, in another folder.
#[test]
fn a_pane_that_left_its_own_row_may_hold_a_row_in_another_folder() {
    for entrance in ENTRANCES {
        let mut scene = scene(&[Pane::Bound { own_open: false }], true);
        let pane = scene.panes[0].clone();
        assert!(!pane.is_synthetic());
        let cmds = press(&mut scene, entrance);
        assert_turned_away_to(&scene, entrance, &cmds, &pane);
    }
}

/// One agy holds the lock of the conversation it is in and no other, so a pane
/// whose own row reads open is in it.
#[test]
fn a_pane_whose_own_row_reads_open_holds_nothing_back() {
    for entrance in ENTRANCES {
        let mut scene = scene(&[Pane::Bound { own_open: true }], true);
        let cmds = press(&mut scene, entrance);
        let what = format!("{entrance:?}: {cmds:?}, status {:?}", scene.state.status);
        assert!(went_on(entrance, &scene, &cmds), "{what}");
        assert!(!names_a_holder(&scene.state), "{what}");
        assert_eq!(scene.presence_reads, 0, "{what}");
    }
}

/// agy changes conversation only on something typed into it.
#[test]
fn a_pane_nobody_typed_into_holds_nothing_back() {
    for pane in [Pane::New, Pane::Bound { own_open: false }] {
        for entrance in ENTRANCES {
            let mut scene = scene(&[pane], false);
            let cmds = press(&mut scene, entrance);
            let what = format!(
                "{pane:?} {entrance:?}: {cmds:?}, status {:?}",
                scene.state.status
            );
            assert!(went_on(entrance, &scene, &cmds), "{what}");
            assert!(!names_a_holder(&scene.state), "{what}");
            assert_eq!(scene.presence_reads, 0, "{what}");
        }
    }
}

#[test]
fn with_two_panes_that_may_hold_the_row_both_are_named() {
    for entrance in ENTRANCES {
        let mut scene = scene(&[Pane::New, Pane::Bound { own_open: false }], true);
        let cmds = press(&mut scene, entrance);
        let what = format!("{entrance:?}: {cmds:?}, status {:?}", scene.state.status);
        assert!(!stores(&cmds), "{what}");
        assert!(names_a_holder(&scene.state), "{what}");
        let status = scene.state.status.clone().unwrap_or_default();
        assert!(status.contains("one of the 2 panes"), "{what}");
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
/// the others, so a pane the refusal named is never left reachable only from the
/// quit dialog (where a formation over the pane left it before).
#[test]
fn after_any_refusal_every_pane_that_may_hold_the_row_can_be_reached() {
    for entrance in ENTRANCES {
        for panes in [
            &[Pane::New][..],
            &[Pane::New, Pane::Bound { own_open: false }][..],
        ] {
            let mut scene = scene(panes, true);
            let mut shown = HashSet::new();
            let first = press(&mut scene, entrance);
            assert!(!stores(&first), "{entrance:?} {panes:?}: {first:?}");
            if let Some(key) = scene.state.stage.focused_key() {
                shown.insert(key.clone());
            }
            for _ in 1..panes.len() {
                let again = press(&mut scene, entrance);
                assert!(
                    !stores(&again) && (entrance == Entrance::Enter || !opens(&again)),
                    "{entrance:?} {panes:?}: {again:?}"
                );
                if let Some(key) = scene.state.stage.focused_key() {
                    shown.insert(key.clone());
                }
            }
            for pane in &scene.panes {
                assert!(
                    shown.contains(pane),
                    "{entrance:?} {panes:?}: {pane:?} never came to the stage; shown {shown:?}"
                );
                assert!(scene.state.screens.contains_key(pane));
            }
        }
    }
}

/// The refusal ends once the pane is gone: closing it frees the row, and `B` then
/// forms and Enter opens.
#[test]
fn once_the_pane_is_closed_the_row_forms_and_opens() {
    for entrance in [Entrance::Brigade, Entrance::Enter] {
        let mut scene = scene(&[Pane::New], true);
        let pane = scene.panes[0].clone();
        let cmds = press(&mut scene, entrance);
        assert!(!stores(&cmds), "{cmds:?}");
        assert!(names_a_holder(&scene.state));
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
        // The pane had it: with the pane gone, nothing holds the lock.
        scene.lock_held = false;
        let cmds = press(&mut scene, entrance);
        let what = format!("{entrance:?}: {cmds:?}, status {:?}", scene.state.status);
        match entrance {
            Entrance::Brigade => assert!(forms(&cmds), "{what}"),
            _ => assert!(opens_the_row(&cmds), "{what}"),
        }
        assert!(!names_a_holder(&scene.state), "{what}");
    }
}

/// `B` and staging store a Brigade or close panes, so they are judged by the lock
/// as it is read now and not by the list, which may be a reload old: a row the
/// list still reads open whose lock is free goes on, and one the list reads idle
/// whose lock is held is turned away.
#[test]
fn b_and_staging_are_judged_by_the_lock_read_now() {
    for entrance in [Entrance::Brigade, Entrance::StageDirector] {
        let mut scene = scene_with(&[Pane::New], true, true, false);
        let cmds = press(&mut scene, entrance);
        let what = format!("{entrance:?}: {cmds:?}, status {:?}", scene.state.status);
        assert_eq!(scene.presence_reads, 1, "{what}");
        assert!(went_on(entrance, &scene, &cmds), "{what}");
        assert!(!names_a_holder(&scene.state), "{what}");

        let mut scene = scene_with(&[Pane::New], true, false, true);
        let pane = scene.panes[0].clone();
        let cmds = press(&mut scene, entrance);
        assert_eq!(scene.presence_reads, 1);
        assert_turned_away_to(&scene, entrance, &cmds, &pane);
    }
}

/// With no pane out of sight there is nothing to point at, and nothing waits for
/// a reading.
#[test]
fn no_reading_is_asked_for_while_every_pane_is_where_banto_put_it() {
    for panes in [&[][..], &[Pane::Bound { own_open: true }][..]] {
        let mut scene = scene(panes, true);
        let cmds = press(&mut scene, Entrance::Brigade);
        assert_eq!(scene.presence_reads, 0, "{panes:?}");
        assert!(forms(&cmds), "{panes:?}: {cmds:?}");
    }
}

/// The lock taken between the reading and the Director's open: the shell refuses
/// the open, and the answer is the same. The pane that comes forward stands on the
/// stage, so no panel is left where the Director would have been: the words are
/// the status line's.
#[test]
fn the_shells_refusal_of_a_directors_open_gives_the_same_answer() {
    let mut scene = scene_with(&[Pane::New], true, true, false);
    let pane = scene.panes[0].clone();
    let mut cmds = resolve(
        &mut scene,
        PendingMembership::Activate,
        Some((1, DIRECTOR_TOKEN.to_string(), BrigadeRole::Director)),
    );
    assert!(opens_the_row(&cmds), "{cmds:?}");
    scene.lock_held = true;
    refuse_if_held(&mut scene, &mut cmds);
    assert!(!stores(&cmds), "{cmds:?}");
    assert!(names_a_holder(&scene.state), "{:?}", scene.state.status);
    assert!(marked(&scene.state, &pane));
    assert!(scene.state.stage.holds(&pane), "{:?}", scene.state.stage);
    assert!(scene.state.ended_panel.is_none());
}

/// A Claude or Codex row is never judged by an agy pane.
#[test]
fn other_products_rows_are_not_held_by_an_agy_pane() {
    for agent in [AgentKind::ClaudeCode, AgentKind::Codex] {
        for entrance in [Entrance::Brigade, Entrance::Close] {
            let mut scene = scene(&[Pane::New], true);
            let mut row = agy_row(CONV, FOLDER, Activity::Alive);
            row.agent = agent;
            scene.app = App::new(vec![row]);
            let cmds = press(&mut scene, entrance);
            let what = format!("{agent:?} {entrance:?}: {cmds:?}");
            // A Codex Director's formation asks about banto's hook first.
            let asks_trust = cmds.contains(&Cmd::CheckCodexTrust);
            assert!(asks_trust || went_on(entrance, &scene, &cmds), "{what}");
            assert!(!names_a_holder(&scene.state), "{what}");
            assert_eq!(scene.presence_reads, 0, "{what}");
        }
    }
}
