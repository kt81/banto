//! The Worker rows a Director's `add_workers` and `remove_workers` write, and what
//! the tick does with them: create the pane of a row nobody has opened, end the
//! pane of a row that vanished. Driven through real `Event`s with the stack fixture
//! of `stack_order_tests`.
//!
//! The decision that matters is "gone". The core's own record of its members lists
//! a Worker the operator added a moment ago whose row is not written yet, and one
//! the core is dismissing itself, so neither may be read as removed by the
//! Director; the two tests that say so are the ones to keep if the rest change.

use std::path::PathBuf;

use crate::model::{BrigadeRole, StoredMemberLayout};

use super::stack_order_tests::{Arrival, Member, Scene};
use super::*;

const NEW_WORKER: Member = ("worker-3", BrigadeRole::Worker, None);
const THIRD: &str = "worker-3";

fn fact(token: &str, has_session: bool) -> WorkerRowFact {
    WorkerRowFact {
        token: token.to_string(),
        has_session,
        agent: None,
        model: None,
        effort: None,
    }
}

/// The rows of the two Workers `Scene::two_brigades` starts with, which are
/// identified.
fn existing() -> Vec<WorkerRowFact> {
    vec![fact("worker-1", true), fact("worker-2", true)]
}

/// What a tool leaves for `worker-3`: no session, and the values it resolved.
fn tool_made() -> WorkerRowFact {
    WorkerRowFact {
        token: THIRD.to_string(),
        has_session: false,
        agent: Some(AgentKind::ClaudeCode),
        model: Some("sonnet".to_string()),
        effort: Some("high".to_string()),
    }
}

fn rows_with(extra: WorkerRowFact) -> Vec<WorkerRowFact> {
    let mut rows = existing();
    rows.push(extra);
    rows
}

/// `token` stored as collapsed, as `add_workers` writes it.
fn collapsed(token: &str) -> StoredLayout {
    StoredLayout {
        master_permille: None,
        collapsed_stack_width: None,
        solo_member: None,
        members: vec![StoredMemberLayout {
            token: token.to_string(),
            stack_rank: None,
            row_weight: None,
            minimized: true,
        }],
    }
}

fn observe_as(
    scene: &mut Scene,
    rows: Vec<WorkerRowFact>,
    hosted: bool,
    layout: Option<StoredLayout>,
) -> Vec<Cmd> {
    let roster = scene
        .roster(1)
        .into_iter()
        .map(|(token, ..)| token)
        .collect();
    scene.feed(Event::WorkersObserved {
        observation: WorkersObservation {
            brigade_id: 1,
            director_hosted: hosted,
            cwd: PathBuf::from("/work/alpha"),
            director_agent: Some(AgentKind::ClaudeCode),
            rows,
            roster,
            layout,
        },
    })
}

fn observe(scene: &mut Scene, rows: Vec<WorkerRowFact>) -> Vec<Cmd> {
    observe_as(scene, rows, true, None)
}

/// Brigade 1 staged with its two identified Workers, and the first reading of them
/// made, so that the next reading has something to be compared with.
fn staged() -> Scene {
    let mut scene = Scene::two_brigades(true);
    scene.stage_one();
    scene.run_a_while();
    let cmds = observe(&mut scene, existing());
    assert!(cmds.is_empty(), "{cmds:?}");
    scene
}

/// [`staged`], and a tool has written the row of `worker-3`, collapsed.
fn staged_with_a_new_row() -> Scene {
    let mut scene = staged();
    scene.join(1, NEW_WORKER);
    scene
}

fn opens(cmds: &[Cmd]) -> Vec<&Cmd> {
    cmds.iter()
        .filter(|cmd| matches!(cmd, Cmd::OpenEmbedded { .. }))
        .collect()
}

fn hang_ups(cmds: &[Cmd]) -> Vec<SessionKey> {
    cmds.iter()
        .filter_map(|cmd| match cmd {
            Cmd::HangUpPty { key } => Some(key.clone()),
            _ => None,
        })
        .collect()
}

fn kills(cmds: &[Cmd]) -> Vec<SessionKey> {
    cmds.iter()
        .filter_map(|cmd| match cmd {
            Cmd::KillPty { key } => Some(key.clone()),
            _ => None,
        })
        .collect()
}

/// The operator's `b` has been answered for `worker-3`: the store numbered it and
/// the core opened it under the placeholder key. Not landed.
fn operator_adds(scene: &mut Scene) -> Vec<Cmd> {
    scene.feed(Event::WorkerAdded {
        brigade_id: 1,
        cwd: PathBuf::from("/work/alpha"),
        worker_agent: AgentKind::ClaudeCode,
        worker_model: String::new(),
        worker_effort: String::new(),
        result: Ok(THIRD.to_string()),
    })
}

fn launch_of(cmds: &[Cmd]) -> (Option<String>, Option<String>, AgentKind) {
    let [
        Cmd::OpenEmbedded {
            model,
            effort,
            target,
            ..
        },
    ] = opens(cmds)[..]
    else {
        panic!("one open expected: {cmds:?}");
    };
    (model.clone(), effort.clone(), target.agent)
}

// --- creation -------------------------------------------------------------------

#[test]
fn a_row_a_tool_wrote_is_created_with_its_own_values_and_enters_collapsed_at_the_bottom() {
    let mut scene = staged_with_a_new_row();
    let rows = rows_with(tool_made());
    let cmds = observe_as(&mut scene, rows, true, Some(collapsed(THIRD)));

    let opened = opens(&cmds);
    assert_eq!(opened.len(), 1, "{cmds:?}");
    let Cmd::OpenEmbedded {
        key,
        target,
        brigade,
        model,
        effort,
        ..
    } = opened[0]
    else {
        unreachable!()
    };
    assert_eq!(key, &SessionKey::new_worker(1, THIRD));
    assert!(target.id.is_empty() && target.agent == AgentKind::ClaudeCode);
    assert_eq!(brigade, &Some((1, THIRD.to_string(), BrigadeRole::Worker)));
    assert_eq!(model.as_deref(), Some("sonnet"));
    assert_eq!(effort.as_deref(), Some("high"));
    assert_eq!(
        scene.state.status.as_deref(),
        Some("the Director added worker-3")
    );
    assert!(
        scene.state.brigade_layouts[&1].minimized.contains(THIRD),
        "the bench row exists before the pane does"
    );

    scene.settle(cmds, Arrival::InOrder);
    assert_eq!(
        scene.order(),
        ["director", "worker-1", "worker-2", "worker-3"],
        "{:?}",
        scene.trace
    );
}

#[test]
fn a_tool_made_row_leaves_the_layout_the_operator_arranged_alone() {
    let mut scene = staged();
    scene.state.brigade_layouts.entry(1).or_default().minimized =
        ["worker-1".to_string()].into_iter().collect();
    scene.join(1, NEW_WORKER);
    let rows = rows_with(tool_made());
    observe_as(&mut scene, rows, true, Some(collapsed(THIRD)));

    let minimized = &scene.state.brigade_layouts[&1].minimized;
    assert!(minimized.contains("worker-1") && minimized.contains(THIRD));
}

#[test]
fn a_row_the_store_does_not_hold_as_collapsed_is_not_collapsed_by_the_tick() {
    let mut scene = staged_with_a_new_row();
    let rows = rows_with(tool_made());
    observe_as(&mut scene, rows, true, None);
    assert!(
        scene
            .state
            .brigade_layouts
            .get(&1)
            .is_none_or(|layout| !layout.minimized.contains(THIRD))
    );
}

#[test]
fn a_row_that_records_nothing_is_created_with_the_configured_defaults() {
    let mut scene = staged_with_a_new_row();
    scene.brigade.claude.worker_model = Some("opus".to_string());
    scene.brigade.claude.worker_effort = Some("low".to_string());
    let cmds = observe(&mut scene, rows_with(fact(THIRD, false)));
    assert_eq!(
        launch_of(&cmds),
        (
            Some("opus".to_string()),
            Some("low".to_string()),
            AgentKind::ClaudeCode
        )
    );
}

#[test]
fn an_empty_value_in_a_row_passes_no_flag_and_is_not_the_configured_default() {
    // A tool writes `""` for "pass no flag"; only a NULL means "not recorded".
    let mut scene = staged_with_a_new_row();
    scene.brigade.claude.worker_model = Some("opus".to_string());
    scene.brigade.claude.worker_effort = Some("low".to_string());
    let row = WorkerRowFact {
        model: Some(String::new()),
        effort: Some(String::new()),
        ..tool_made()
    };
    let cmds = observe(&mut scene, rows_with(row));
    assert_eq!(launch_of(&cmds), (None, None, AgentKind::ClaudeCode));
}

#[test]
fn staging_a_worker_whose_row_records_an_empty_value_passes_no_flag_either() {
    let mut scene = Scene::two_brigades(true);
    scene.join(1, NEW_WORKER);
    scene.brigade.claude.worker_model = Some("opus".to_string());
    scene.brigade.claude.worker_effort = Some("medium".to_string());
    let row = WorkerRowFact {
        model: Some(String::new()),
        effort: Some(String::new()),
        ..tool_made()
    };
    let cmds = scene.stage_with_rows(1, "dir", Arrival::InOrder, rows_with(row));
    let (model, effort, _) = launch_of_token(&cmds, THIRD);
    assert_eq!((model, effort), (None, None));
}

#[test]
fn a_second_reading_of_the_same_rows_creates_nothing() {
    let mut scene = staged_with_a_new_row();
    let rows = rows_with(tool_made());
    let first = observe(&mut scene, rows.clone());
    assert_eq!(opens(&first).len(), 1);
    let second = observe(&mut scene, rows.clone());
    assert!(opens(&second).is_empty(), "{second:?}");
    assert_eq!(
        scene.state.workers_due(1, true, &rows),
        WorkersDue::Nothing,
        "nothing is sent for it either"
    );
}

#[test]
fn a_launch_that_failed_is_not_tried_again_by_the_tick() {
    let mut scene = staged_with_a_new_row();
    let rows = rows_with(tool_made());
    let first = observe(&mut scene, rows.clone());
    assert_eq!(opens(&first).len(), 1);
    scene.feed(Event::SpawnFailed {
        key: SessionKey::new_worker(1, THIRD),
        error: "no such file".to_string(),
        refusal: SpawnRefusal::default(),
        os_error: None,
    });
    for _ in 0..3 {
        let again = observe(&mut scene, rows.clone());
        assert!(opens(&again).is_empty(), "{again:?}");
    }
    assert_ne!(
        scene.state.workers_due(1, true, &rows),
        WorkersDue::Creation,
        "the shell is not asked to read the layout for it every tick"
    );
}

/// Each condition that must stop the tick from creating a row, one at a time,
/// against the same row; and the row with none of them, which does create.
#[test]
fn nothing_but_an_unclaimed_row_under_a_hosted_director_is_created() {
    type Setup = fn(&mut Scene);
    let blocked: [(&str, Setup, bool, bool); 11] = [
        ("the row has a session", |_| {}, true, true),
        ("the Director is not hosted", |_| {}, false, false),
        (
            "the brigade is closing",
            |scene| {
                let since = scene.now;
                scene.state.closing.insert(1, Closing::from(since));
            },
            true,
            false,
        ),
        (
            "the brigade is being disbanded",
            |scene| {
                scene.state.disbanding.insert(1);
            },
            true,
            false,
        ),
        (
            "a launch was already attempted",
            |scene| {
                scene.state.launched_workers.insert((1, THIRD.to_string()));
            },
            true,
            false,
        ),
        (
            "the Director's tool removed it",
            |scene| {
                scene.state.removed_workers.insert((1, THIRD.to_string()));
            },
            true,
            false,
        ),
        (
            "its exit is being removed",
            |scene| {
                scene.state.removing_exited.insert((1, THIRD.to_string()));
            },
            true,
            false,
        ),
        (
            "the operator's dismissal of it is in flight",
            |scene| {
                scene.state.pending_dismiss_member = Some((1, THIRD.to_string()));
            },
            true,
            false,
        ),
        (
            "a relaunch of it is held",
            |scene| {
                scene.state.held_relaunches.push(HeldRelaunch {
                    key: SessionKey::new_worker(1, THIRD),
                    brigade_id: 1,
                    token: THIRD.to_string(),
                    shell_refused: false,
                    printed: None,
                });
            },
            true,
            false,
        ),
        (
            "the operator's `b` opened it and the pane is on its way",
            |scene| {
                operator_adds(scene);
            },
            true,
            false,
        ),
        (
            "the operator's `b` opened it and the pane has landed",
            |scene| {
                let cmds = operator_adds(scene);
                scene.settle(cmds, Arrival::InOrder);
            },
            true,
            false,
        ),
    ];
    for (why, setup, hosted, has_session) in blocked {
        let mut scene = staged_with_a_new_row();
        setup(&mut scene);
        let mut rows = rows_with(tool_made());
        rows[2].has_session = has_session;
        let cmds = observe_as(&mut scene, rows, hosted, None);
        assert!(opens(&cmds).is_empty(), "{why}: {cmds:?}");
    }

    let mut scene = staged_with_a_new_row();
    let cmds = observe(&mut scene, rows_with(tool_made()));
    assert_eq!(opens(&cmds).len(), 1, "{cmds:?}");
}

#[test]
fn the_tick_asks_for_a_reading_only_for_a_change_or_a_creation() {
    let mut state = EmporiumState::new(PrefixKey::default());
    let rows = existing();
    assert_eq!(state.workers_due(1, true, &rows), WorkersDue::Reading);
    state.worker_reads.insert(1, rows.clone());
    assert_eq!(state.workers_due(1, true, &rows), WorkersDue::Nothing);

    let mut more = rows.clone();
    more.push(fact("worker-3", true));
    assert_eq!(state.workers_due(1, true, &more), WorkersDue::Reading);

    let mut waiting = rows.clone();
    waiting.push(fact("worker-3", false));
    assert_eq!(state.workers_due(1, true, &waiting), WorkersDue::Creation);
    assert_eq!(
        state.workers_due(1, false, &waiting),
        WorkersDue::Reading,
        "an unhosted Director has nothing created"
    );

    state.launched_workers.insert((1, "worker-3".to_string()));
    assert_eq!(state.workers_due(1, true, &waiting), WorkersDue::Reading);
}

// --- removal --------------------------------------------------------------------

#[test]
fn a_row_that_vanished_is_asked_to_hang_up_first_and_killed_once_when_it_does_not() {
    let mut scene = staged();
    let key = scene.key_of("worker-1");
    let cmds = observe(&mut scene, vec![fact("worker-2", true)]);

    assert_eq!(hang_ups(&cmds), std::slice::from_ref(&key), "{cmds:?}");
    assert!(kills(&cmds).is_empty(), "never killed outright: {cmds:?}");
    assert!(cmds.contains(&Cmd::Reload), "{cmds:?}");
    assert_eq!(
        scene.state.status.as_deref(),
        Some("the Director removed worker-1")
    );
    assert_eq!(scene.order(), ["director", "worker-2"]);

    // The same reading again changes nothing.
    let again = observe(&mut scene, vec![fact("worker-2", true)]);
    assert!(
        hang_ups(&again).is_empty() && kills(&again).is_empty(),
        "{again:?}"
    );

    // The pane does not leave: the grace runs out and it is killed, once.
    scene.now += PANE_END_GRACE;
    let due = scene.tick();
    assert_eq!(kills(&due), std::slice::from_ref(&key), "{due:?}");
    scene.now += PANE_END_GRACE * 3;
    let later = scene.tick();
    assert!(
        kills(&later).is_empty() && hang_ups(&later).is_empty(),
        "{later:?}"
    );

    // Its exit is the one that was asked for: nothing is removed from the store
    // again, and nothing opens in its place.
    let exited = scene.feed(Event::PtyExited { key, reason: None });
    assert!(opens(&exited).is_empty(), "{exited:?}");
    assert!(
        !exited
            .iter()
            .any(|cmd| matches!(cmd, Cmd::Store(StoreIntent::DismissExitedWorker { .. }))),
        "{exited:?}"
    );
}

#[test]
fn a_worker_the_operator_just_added_is_not_taken_for_one_the_director_removed() {
    // The previous reading did not list `worker-3`; the core's own record of its
    // members already does (`b` was answered), and the reading that follows may
    // still not show the row. Neither is a removal.
    let mut scene = staged();
    scene.join(1, NEW_WORKER);
    let added = operator_adds(&mut scene);
    assert_eq!(opens(&added).len(), 1, "{added:?}");

    let before_the_row = observe(&mut scene, existing());
    assert!(
        hang_ups(&before_the_row).is_empty() && kills(&before_the_row).is_empty(),
        "{before_the_row:?}"
    );
    assert_ne!(
        scene.state.status.as_deref(),
        Some("the Director removed worker-3")
    );

    // Then the row shows, with no session yet: not removed, and not created again.
    let with_the_row = observe(&mut scene, rows_with(fact(THIRD, false)));
    assert!(
        opens(&with_the_row).is_empty()
            && hang_ups(&with_the_row).is_empty()
            && kills(&with_the_row).is_empty(),
        "{with_the_row:?}"
    );

    // The pane lands and is identified; still the same.
    scene.settle(added, Arrival::InOrder);
    scene.discover(1, ("worker-3", BrigadeRole::Worker, Some("w3")));
    let identified = observe(&mut scene, rows_with(fact(THIRD, true)));
    assert!(identified.is_empty(), "{identified:?}");
    assert_eq!(
        scene.order(),
        ["director", "worker-1", "worker-2", "worker-3"]
    );
}

#[test]
fn a_worker_the_core_is_dismissing_itself_is_not_ended_a_second_time() {
    // The operator pressed Prefix+x on `worker-1`: its pane is asked to hang up
    // and its row is deleted by the store. The next reading no longer lists it,
    // before or after the answer comes back.
    let mut scene = staged();
    let key = scene.key_of("worker-1");
    scene.state.pending_dismiss = Some(key.clone());
    scene.state.pending_dismiss_member = Some((1, "worker-1".to_string()));
    let own = kill_pane(&mut scene.state, key.clone());
    assert!(matches!(own, Some(Cmd::HangUpPty { .. })));

    let cmds = observe(&mut scene, vec![fact("worker-2", true)]);
    assert!(
        hang_ups(&cmds).is_empty() && kills(&cmds).is_empty(),
        "no second end: {cmds:?}"
    );
    assert!(!cmds.contains(&Cmd::Reload), "{cmds:?}");
    assert_ne!(
        scene.state.status.as_deref(),
        Some("the Director removed worker-1")
    );
}

#[test]
fn a_worker_the_operator_dismissed_is_not_ended_again_between_the_answer_and_its_exit() {
    // The answer to the dismissal forgets the member and leaves the pane hanging
    // up; the next reading no longer lists the row. Nothing of the core's own
    // record says the dismissal is still going, but the pane is ending.
    let mut scene = staged();
    let key = scene.key_of("worker-1");
    scene.state.pending_dismiss = Some(key.clone());
    scene.state.pending_dismiss_member = Some((1, "worker-1".to_string()));
    scene.feed(Event::WorkerDismissed {
        brigade_id: 1,
        result: Ok((HashSet::new(), HashSet::new())),
    });
    assert!(scene.state.pending_dismiss.is_none());
    assert!(
        scene.state.hangups.contains_key(&key),
        "the pane is hanging up"
    );
    let said = scene.state.status.clone();

    let cmds = observe(&mut scene, vec![fact("worker-2", true)]);
    assert!(cmds.is_empty(), "{cmds:?}");
    assert_eq!(
        scene.state.status, said,
        "the operator's line is not replaced"
    );
    assert!(
        !scene
            .state
            .removed_workers
            .contains(&(1, "worker-1".to_string()))
    );
}

#[test]
fn a_pane_that_is_hanging_up_for_a_member_nobody_lists_any_more_is_not_a_removal() {
    // The real dismissal clears the pane's ownership with its answer, so that
    // `live_panes_of` is empty by the next reading. This is the other way to the
    // same state, and the rule that holds for it: a member the core no longer
    // lists, whose every pane is already ending, is not the Director's doing.
    let mut scene = staged();
    let key = scene.key_of("worker-1");
    assert!(kill_pane(&mut scene.state, key.clone()).is_some());
    forget_dismissed_member(&mut scene.state, 1, "worker-1");
    assert!(!live_panes_of(&scene.state, 1, "worker-1").is_empty());
    let said = scene.state.status.clone();

    let cmds = observe(&mut scene, vec![fact("worker-2", true)]);
    assert!(
        hang_ups(&cmds).is_empty() && kills(&cmds).is_empty() && !cmds.contains(&Cmd::Reload),
        "{cmds:?}"
    );
    assert_eq!(scene.state.status, said);
    assert!(
        !scene
            .state
            .removed_workers
            .contains(&(1, "worker-1".to_string()))
    );
}

#[test]
fn the_dismissal_waiting_on_the_membership_round_trip_is_not_ended_either() {
    // `pending_dismiss` is set one round trip before `pending_dismiss_member`.
    let mut scene = staged();
    let key = scene.key_of("worker-1");
    scene.state.pending_dismiss = Some(key);
    let cmds = observe(&mut scene, vec![fact("worker-2", true)]);
    assert!(
        hang_ups(&cmds).is_empty() && kills(&cmds).is_empty(),
        "{cmds:?}"
    );
}

#[test]
fn a_worker_whose_exit_is_being_removed_is_not_ended_by_a_vanished_row() {
    let mut scene = staged();
    scene
        .state
        .removing_exited
        .insert((1, "worker-1".to_string()));
    let cmds = observe(&mut scene, vec![fact("worker-2", true)]);
    assert!(
        hang_ups(&cmds).is_empty() && kills(&cmds).is_empty(),
        "{cmds:?}"
    );
}

#[test]
fn a_pane_already_ending_is_not_asked_to_hang_up_again() {
    let mut scene = staged();
    let key = scene.key_of("worker-1");
    // Something else ended it first (the pane is in `hangups`), and then the
    // Director's tool took the row too.
    assert!(kill_pane(&mut scene.state, key).is_some());
    let cmds = observe(&mut scene, vec![fact("worker-2", true)]);
    assert!(
        hang_ups(&cmds).is_empty() && kills(&cmds).is_empty(),
        "{cmds:?}"
    );
}

#[test]
fn a_brigade_being_closed_or_disbanded_is_left_to_that() {
    for closing in [true, false] {
        let mut scene = staged();
        if closing {
            let since = scene.now;
            scene.state.closing.insert(1, Closing::from(since));
        } else {
            scene.state.disbanding.insert(1);
        }
        let cmds = observe(&mut scene, vec![fact("worker-2", true)]);
        assert!(cmds.is_empty(), "closing={closing}: {cmds:?}");
    }
}

#[test]
fn a_row_nobody_ever_read_is_not_a_removal() {
    // The first reading of a brigade has nothing to be compared with, so a Worker
    // that has a pane and no row there is not ended: the core cannot tell that
    // from a reading made before the store caught up.
    let mut scene = Scene::two_brigades(true);
    scene.stage_one();
    let cmds = observe(&mut scene, vec![fact("worker-2", true)]);
    assert!(
        hang_ups(&cmds).is_empty() && kills(&cmds).is_empty(),
        "{cmds:?}"
    );
}

#[test]
fn a_row_removed_while_its_open_is_in_flight_ends_the_pane_when_it_lands() {
    let mut scene = staged_with_a_new_row();
    let rows = rows_with(tool_made());
    let created = observe(&mut scene, rows);
    assert_eq!(opens(&created).len(), 1);

    // The Director takes it away again before the pane has landed.
    let removed = observe(&mut scene, existing());
    assert!(hang_ups(&removed).is_empty(), "no pane yet: {removed:?}");
    assert!(removed.contains(&Cmd::Reload), "{removed:?}");

    let key = SessionKey::new_worker(1, THIRD);
    let landed = scene.feed(Event::Spawned {
        key: key.clone(),
        agent: None,
    });
    assert!(
        hang_ups(&landed).is_empty(),
        "a pane that has just landed is held to its minimum age: {landed:?}"
    );
    assert!(
        !scene.order().iter().any(|token| token == THIRD),
        "{:?}",
        scene.order()
    );
    scene.run_a_while();
    let later = observe(&mut scene, existing());
    assert_eq!(hang_ups(&later), [key], "{later:?}");
}

#[test]
fn a_creation_held_for_the_catalog_is_dropped_when_its_row_vanishes() {
    let mut scene = staged_with_a_new_row();
    let held_row = WorkerRowFact {
        token: THIRD.to_string(),
        has_session: false,
        agent: Some(AgentKind::Codex),
        model: Some("gpt-5.6-terra".to_string()),
        effort: Some("xhigh".to_string()),
    };
    let created = observe(&mut scene, rows_with(held_row));
    assert!(
        created
            .iter()
            .any(|cmd| matches!(cmd, Cmd::ReadCodexCatalog { .. })),
        "{created:?}"
    );
    assert!(opens(&created).is_empty(), "{created:?}");
    assert_eq!(
        scene.state.status.as_deref(),
        Some("the Director added worker-3")
    );

    let removed = observe(&mut scene, existing());
    assert!(removed.contains(&Cmd::Reload), "{removed:?}");
    let answered = super::launch_choice_tests::answer_catalog(
        &mut scene.state,
        &mut scene.app,
        &scene.brigade,
        created,
        &Err("no catalog".to_string()),
    );
    assert!(opens(&answered).is_empty(), "{answered:?}");
}

#[test]
fn one_reading_that_adds_and_removes_says_both_on_one_line() {
    let mut scene = staged_with_a_new_row();
    let mut rows = vec![fact("worker-2", true)];
    rows.push(tool_made());
    let cmds = observe_as(&mut scene, rows, true, Some(collapsed(THIRD)));
    assert_eq!(opens(&cmds).len(), 1, "{cmds:?}");
    assert_eq!(
        scene.state.status.as_deref(),
        Some("the Director added worker-3; removed worker-1")
    );
}

#[test]
fn many_workers_in_one_line_are_counted_and_not_listed() {
    let names = |from: usize, to: usize| -> Vec<String> {
        (from..to).map(|n| format!("worker-{n}")).collect()
    };
    assert_eq!(what_the_director_did(&[], &[]), None);
    assert_eq!(
        what_the_director_did(&names(5, 8), &[]).as_deref(),
        Some("the Director added worker-5, worker-6, worker-7")
    );
    assert_eq!(
        what_the_director_did(&names(1, 17), &names(20, 22)).as_deref(),
        Some("the Director added 16 Workers; removed worker-20, worker-21")
    );
    assert_eq!(
        what_the_director_did(&[], &names(1, 6)).as_deref(),
        Some("the Director removed 5 Workers")
    );
}

// --- staging --------------------------------------------------------------------

#[test]
fn staging_collapses_a_tool_made_worker_even_when_the_brigade_already_has_an_arrangement() {
    // The in-memory arrangement wins over the store's once a brigade has one, so
    // the stored flag of a Worker created afterwards has to be put there.
    let mut scene = staged();
    // The operator has arranged the brigade in this run, say by dragging a border.
    scene
        .state
        .brigade_layouts
        .insert(1, BrigadeLayout::default());
    scene.join(1, NEW_WORKER);
    scene.saved.insert(1, collapsed(THIRD));
    let cmds = scene.stage_with_rows(1, "dir", Arrival::InOrder, rows_with(tool_made()));
    assert_eq!(launch_of_token(&cmds, THIRD).2, AgentKind::ClaudeCode);
    assert!(
        scene.state.brigade_layouts[&1].minimized.contains(THIRD),
        "{:?}",
        scene.state.brigade_layouts[&1]
    );
}

#[test]
fn staging_does_not_collapse_a_worker_the_store_does_not_hold_as_collapsed() {
    let mut scene = staged();
    scene
        .state
        .brigade_layouts
        .insert(1, BrigadeLayout::default());
    scene.join(1, NEW_WORKER);
    let cmds = scene.stage_with_rows(1, "dir", Arrival::InOrder, rows_with(fact(THIRD, false)));
    launch_of_token(&cmds, THIRD);
    assert!(!scene.state.brigade_layouts[&1].minimized.contains(THIRD));
}

#[test]
fn staging_a_worker_without_a_session_uses_the_values_its_row_records() {
    let mut scene = Scene::two_brigades(true);
    scene.join(1, NEW_WORKER);
    let row = WorkerRowFact {
        token: THIRD.to_string(),
        has_session: false,
        agent: Some(AgentKind::ClaudeCode),
        model: Some("haiku".to_string()),
        effort: Some("low".to_string()),
    };
    // No tick has read the row: staging has only what its own read carries.
    assert!(scene.state.worker_reads.is_empty());
    let cmds = scene.stage_with_rows(1, "dir", Arrival::InOrder, rows_with(row));
    let (model, effort, _) = launch_of_token(&cmds, THIRD);
    assert_eq!(
        (model.as_deref(), effort.as_deref()),
        (Some("haiku"), Some("low"))
    );
}

#[test]
fn staging_a_worker_whose_row_records_nothing_uses_the_configured_defaults() {
    let mut scene = Scene::two_brigades(true);
    scene.join(1, NEW_WORKER);
    scene.brigade.claude.worker_model = Some("opus".to_string());
    scene.brigade.claude.worker_effort = Some("medium".to_string());
    let cmds = scene.stage(1, "dir", Arrival::InOrder);
    let (model, effort, _) = launch_of_token(&cmds, THIRD);
    assert_eq!(
        (model.as_deref(), effort.as_deref()),
        (Some("opus"), Some("medium"))
    );
}

fn launch_of_token(cmds: &[Cmd], token: &str) -> (Option<String>, Option<String>, AgentKind) {
    let key = SessionKey::new_worker(1, token);
    cmds.iter()
        .find_map(|cmd| match cmd {
            Cmd::OpenEmbedded {
                key: open_key,
                model,
                effort,
                target,
                ..
            } if *open_key == key => Some((model.clone(), effort.clone(), target.agent)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{token} is opened: {cmds:?}"))
}
