//! The F5 reading screen as the engine drives it: which brigade it opens on, the
//! round trip that fills it, what makes it read again, and what Enter, Esc and
//! the scroll keys do on it. Driven through real `Event`s, as `close_brigade_tests`
//! is.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::app::{App, Modal};
use crate::config::{BrigadeConfig, PlanReviewerSetting};
use crate::crit::{CritComments, CritExit, Listened, ReviewDelivery, Verdict};
use crate::input::{KeyCode, KeyEvent, Modifiers, MouseButton, MouseEvent, MouseEventKind};
use crate::model::{Activity, AgentKind, SessionRow};
use crate::plan::{
    Approval, Plan, PlanApprovalReport, PlanGlance, PlanReading, PlanResult, PlanState,
    PlanVersion, PlanView, VersionKind,
};
use crate::progress::{
    BrigadeReading, DecisionReading, Progress, ProgressGlance, ProgressReading, ProgressTask,
    TaskState,
};
use crate::reading::{ReadingBody, ReadingTrigger};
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

fn host(state: &mut EmporiumState, id: &str, token: &str, brigade_id: BrigadeId) -> SessionKey {
    let key = key(id);
    state.screens.insert(key.clone(), Screen::new(24, 80));
    state.member_tokens.insert(key.clone(), token.to_string());
    state.member_brigades.insert(key.clone(), brigade_id);
    key
}

fn facts(brigade_id: BrigadeId, director: &str, progress_seq: Option<i64>) -> BrigadeNameFacts {
    BrigadeNameFacts {
        brigade_id,
        name: format!("brigade-{brigade_id}"),
        director_session: Some(director.to_string()),
        member_names: Vec::new(),
        request: None,
        interrupts: None,
        roster: Vec::new(),
        progress: progress_seq.map(|seq| ProgressGlance {
            seq,
            stage: format!("stage {seq}"),
            updated_at_ms: 0,
        }),
        plan: None,
        plan_unreadable: false,
    }
}

/// Brigade 1 staged with the Director `dir` and one Worker, the focus on the
/// Director's pane; the list has rows for `dir` and for `other`, the Director of
/// brigade 2, which nothing hosts.
fn staged() -> (EmporiumState, App) {
    let mut state = EmporiumState::new(PrefixKey::default());
    let panes: Vec<SessionKey> = [("dir", DIRECTOR_TOKEN), ("w1", "worker-1")]
        .into_iter()
        .map(|(id, token)| host(&mut state, id, token, 1))
        .collect();
    state.stage = Stage::Brigade {
        id: 1,
        director: Some(key("dir")),
        panes,
        focused: 0,
    };
    state.focus = Focus::Pane;
    state.size = (100, 30);
    state.brigade_names.insert(1, facts(1, "dir", None));
    state.brigade_names.insert(2, facts(2, "other", None));
    let mut app = App::new(vec![row("dir"), row("other"), row("plain")]);
    app.set_viewport_height(20);
    (state, app)
}

fn send(state: &mut EmporiumState, app: &mut App, event: Event, at: Instant) -> Vec<Cmd> {
    update(state, app, &BrigadeConfig::default(), event, at)
}

fn press(state: &mut EmporiumState, app: &mut App, code: KeyCode, at: Instant) -> Vec<Cmd> {
    press_with(state, app, code, Modifiers::NONE, at)
}

fn press_with(
    state: &mut EmporiumState,
    app: &mut App,
    code: KeyCode,
    mods: Modifiers,
    at: Instant,
) -> Vec<Cmd> {
    send(
        state,
        app,
        Event::Input(InputEvent::Key(KeyEvent::new(code, mods))),
        at,
    )
}

fn read_cmds(cmds: &[Cmd]) -> Vec<BrigadeId> {
    cmds.iter()
        .filter_map(|cmd| match cmd {
            Cmd::Store(StoreIntent::ReadBrigadeReading { brigade_id }) => Some(*brigade_id),
            _ => None,
        })
        .collect()
}

fn wrote_to_a_pane(cmds: &[Cmd]) -> bool {
    cmds.iter().any(|cmd| matches!(cmd, Cmd::WritePty { .. }))
}

fn open_on(app: &App) -> Option<i64> {
    app.reading().map(|reading| reading.brigade_id())
}

fn decision(seq: i64, question: Option<&str>) -> DecisionReading {
    DecisionReading {
        seq,
        question: question.map(str::to_string),
        age_ms: Some(2_000),
    }
}

fn progress_reading(seq: i64, tasks: usize) -> ProgressReading {
    ProgressReading {
        progress: Progress {
            stage: "working".to_string(),
            tasks: (0..tasks)
                .map(|i| ProgressTask {
                    id: format!("t{i}"),
                    state: TaskState::Todo,
                    note: format!("task number {i}"),
                    outside_plan: false,
                })
                .collect(),
        },
        seq,
        age_ms: 5_000,
    }
}

fn loaded(
    state: &mut EmporiumState,
    app: &mut App,
    brigade_id: BrigadeId,
    reading: BrigadeReading,
    at: Instant,
) {
    send(
        state,
        app,
        Event::BrigadeReadingRead {
            brigade_id,
            result: Ok(reading),
        },
        at,
    );
}

fn with_decision(question: Option<&str>) -> BrigadeReading {
    BrigadeReading {
        plan: None,
        decision: Some(decision(4, question)),
        progress: Some(progress_reading(2, 1)),
    }
}

// --- opening ------------------------------------------------------------------------

#[test]
fn f5_in_a_pane_opens_the_staged_brigade_asks_the_store_and_reaches_no_pane() {
    let (mut state, mut app) = staged();
    let cmds = press(&mut state, &mut app, KeyCode::F(5), now());
    assert_eq!(open_on(&app), Some(1));
    assert_eq!(read_cmds(&cmds), vec![1]);
    assert!(!wrote_to_a_pane(&cmds), "{cmds:?}");
    assert_eq!(app.reading().unwrap().body(), &ReadingBody::Loading);
    // The name the rest of the UI calls the brigade by: the Director's row title.
    assert_eq!(app.reading().unwrap().name(), state.brigade_name(&app, 1));
}

#[test]
fn f5_works_whatever_modifiers_are_held() {
    for mods in [Modifiers::SHIFT, Modifiers::CONTROL] {
        let (mut state, mut app) = staged();
        let cmds = press_with(&mut state, &mut app, KeyCode::F(5), mods, now());
        assert_eq!(open_on(&app), Some(1), "{mods:?}");
        assert!(!wrote_to_a_pane(&cmds), "{mods:?}");
    }
}

#[test]
fn f5_from_the_list_reads_the_selected_directors_brigade_without_staging_anything() {
    let (mut state, mut app) = staged();
    state.focus = Focus::Sidebar;
    app.select_next();
    assert_eq!(app.selected_row().unwrap().id, "other");
    let stage_before = format!("{:?}", state.stage);
    let cmds = press(&mut state, &mut app, KeyCode::F(5), now());
    assert_eq!(open_on(&app), Some(2));
    assert_eq!(read_cmds(&cmds), vec![2]);
    assert_eq!(format!("{:?}", state.stage), stage_before, "nothing staged");
    assert!(
        !cmds.iter().any(|cmd| matches!(
            cmd,
            Cmd::OpenEmbedded { .. } | Cmd::Store(StoreIntent::ResolveMembership { .. })
        )),
        "nobody is resumed: {cmds:?}"
    );
}

#[test]
fn f5_from_the_list_on_a_row_outside_any_brigade_falls_back_to_the_staged_one() {
    let (mut state, mut app) = staged();
    state.focus = Focus::Sidebar;
    app.select_next();
    app.select_next();
    assert_eq!(app.selected_row().unwrap().id, "plain");
    press(&mut state, &mut app, KeyCode::F(5), now());
    assert_eq!(open_on(&app), Some(1));
}

#[test]
fn f5_from_the_list_on_a_hosted_members_row_reads_that_members_brigade() {
    let (mut state, _) = staged();
    state.focus = Focus::Sidebar;
    // `w1` is hosted in brigade 1 and has a row (members are normally hidden, which
    // is the moment before a reload hides one).
    let mut app = App::new(vec![row("w1"), row("other")]);
    app.set_viewport_height(20);
    press(&mut state, &mut app, KeyCode::F(5), now());
    assert_eq!(open_on(&app), Some(1));
}

#[test]
fn with_nothing_to_read_f5_says_so_and_opens_no_screen() {
    let mut state = EmporiumState::new(PrefixKey::default());
    let mut app = App::new(vec![row("plain")]);
    state.focus = Focus::Sidebar;
    let cmds = press(&mut state, &mut app, KeyCode::F(5), now());
    assert!(app.modal().is_none());
    assert!(read_cmds(&cmds).is_empty());
    assert!(
        state
            .displayed_status()
            .is_some_and(|status| status.contains("no brigade to read")),
        "{:?}",
        state.displayed_status()
    );
}

#[test]
fn a_solo_pane_has_no_brigade_so_f5_there_is_the_same_notice() {
    let mut state = EmporiumState::new(PrefixKey::default());
    let mut app = App::new(vec![row("plain")]);
    let solo = host(&mut state, "plain", "x", 9);
    state.member_brigades.remove(&solo);
    state.stage = Stage::Solo(solo);
    state.focus = Focus::Pane;
    let cmds = press(&mut state, &mut app, KeyCode::F(5), now());
    assert!(app.modal().is_none());
    assert!(!wrote_to_a_pane(&cmds), "F5 is never the child's");
}

#[test]
fn a_dialog_that_is_open_keeps_f5_and_the_search_box_does_not() {
    let (mut state, mut app) = staged();
    state.focus = Focus::Sidebar;
    app.open_confirm_archive_modal();
    assert!(app.modal().is_some());
    press(&mut state, &mut app, KeyCode::F(5), now());
    assert!(app.reading().is_none(), "the dialog took the key");

    let (mut state, mut app) = staged();
    state.focus = Focus::Sidebar;
    app.enter_search();
    press(&mut state, &mut app, KeyCode::F(5), now());
    assert!(app.reading().is_some(), "read from the search box");
    assert!(!app.is_searching(), "and the search is over");
}

#[test]
fn f5_from_the_search_box_reads_the_hits_brigade() {
    let (mut state, mut app) = staged();
    state.focus = Focus::Sidebar;
    for c in "/oth".chars() {
        press(&mut state, &mut app, KeyCode::Char(c), now());
    }
    let cmds = press(&mut state, &mut app, KeyCode::F(5), now());
    assert_eq!(read_cmds(&cmds), vec![2]);
    assert!(!app.is_searching());
    assert_eq!(app.selected_row().map(|row| row.id.as_str()), Some("other"));
}

// --- the body and its refresh --------------------------------------------------------

#[test]
fn the_answer_fills_the_screen_and_one_for_another_brigade_or_a_closed_screen_is_dropped() {
    let (mut state, mut app) = staged();
    let t = now();
    // No screen open: dropped.
    loaded(&mut state, &mut app, 1, with_decision(Some("q?")), t);
    assert!(app.modal().is_none());

    press(&mut state, &mut app, KeyCode::F(5), t);
    loaded(&mut state, &mut app, 2, with_decision(Some("wrong")), t);
    assert_eq!(app.reading().unwrap().body(), &ReadingBody::Loading);

    loaded(&mut state, &mut app, 1, with_decision(Some("q?")), t);
    assert!(app.reading().unwrap().decision_open());

    send(
        &mut state,
        &mut app,
        Event::BrigadeReadingRead {
            brigade_id: 1,
            result: Err("database is locked".to_string()),
        },
        t,
    );
    assert_eq!(
        app.reading().unwrap().body(),
        &ReadingBody::Unreadable("database is locked".to_string())
    );
    assert!(!app.reading().unwrap().decision_open());
}

#[test]
fn it_reads_again_only_while_open_and_only_when_a_counter_moved() {
    let (mut state, mut app) = staged();
    let t = now();

    // Closed: ticks that move the counters cost nothing.
    let mut cmds = send(
        &mut state,
        &mut app,
        Event::Tick {
            relay: Vec::new(),
            brigades: vec![facts(1, "dir", Some(1))],
        },
        t,
    );
    assert!(read_cmds(&cmds).is_empty());

    press(&mut state, &mut app, KeyCode::F(5), t);
    assert_eq!(
        *app.reading().unwrap().asked(),
        ReadingTrigger {
            request: None,
            progress: Some(1),
            plan: None
        }
    );

    // The same counters: nothing.
    cmds = send(
        &mut state,
        &mut app,
        Event::Tick {
            relay: Vec::new(),
            brigades: vec![facts(1, "dir", Some(1))],
        },
        t + Duration::from_secs(1),
    );
    assert!(read_cmds(&cmds).is_empty());

    // A Progress write: one read.
    cmds = send(
        &mut state,
        &mut app,
        Event::Tick {
            relay: Vec::new(),
            brigades: vec![facts(1, "dir", Some(2))],
        },
        t + Duration::from_secs(2),
    );
    assert_eq!(read_cmds(&cmds), vec![1]);

    // Another brigade's write is not this screen's business.
    cmds = send(
        &mut state,
        &mut app,
        Event::Tick {
            relay: Vec::new(),
            brigades: vec![facts(1, "dir", Some(2)), facts(2, "other", Some(9))],
        },
        t + Duration::from_secs(3),
    );
    assert!(read_cmds(&cmds).is_empty());

    // A new request: one read; the request going away (answered): one more.
    let mut with_request = facts(1, "dir", Some(2));
    with_request.request = Some(RequestFact { seq: 7 });
    cmds = send(
        &mut state,
        &mut app,
        Event::Tick {
            relay: Vec::new(),
            brigades: vec![with_request],
        },
        t + Duration::from_secs(4),
    );
    assert_eq!(read_cmds(&cmds), vec![1]);
    assert_eq!(
        *app.reading().unwrap().asked(),
        ReadingTrigger {
            request: Some(7),
            progress: Some(2),
            plan: None
        }
    );

    // Closed again: back to costing nothing.
    press(
        &mut state,
        &mut app,
        KeyCode::Esc,
        t + Duration::from_secs(5),
    );
    cmds = send(
        &mut state,
        &mut app,
        Event::Tick {
            relay: Vec::new(),
            brigades: vec![facts(1, "dir", Some(3))],
        },
        t + Duration::from_secs(6),
    );
    assert!(read_cmds(&cmds).is_empty());
}

#[test]
fn a_read_that_lands_after_the_operator_answered_does_not_show_that_decision() {
    let (mut state, mut app) = staged();
    let t = now();
    press(&mut state, &mut app, KeyCode::F(5), t);
    state.request_answered.insert(1, 4);
    loaded(&mut state, &mut app, 1, with_decision(Some("old")), t);
    assert!(!app.reading().unwrap().decision_open());
    // A newer request than the answered one is still shown.
    let newer = BrigadeReading {
        plan: None,
        decision: Some(decision(5, Some("new"))),
        progress: None,
    };
    loaded(&mut state, &mut app, 1, newer, t);
    assert!(app.reading().unwrap().decision_open());
}

// --- keys ------------------------------------------------------------------------------

#[test]
fn esc_closes_and_nothing_else_closes_it_or_reaches_a_pane() {
    let (mut state, mut app) = staged();
    let t = now();
    press(&mut state, &mut app, KeyCode::F(5), t);
    for code in [
        KeyCode::Char('x'),
        KeyCode::Char('q'),
        KeyCode::Tab,
        KeyCode::Backspace,
        KeyCode::F(5),
        KeyCode::F(2),
    ] {
        let cmds = press(&mut state, &mut app, code, t);
        assert!(app.reading().is_some(), "{code:?} closed it");
        assert!(!wrote_to_a_pane(&cmds), "{code:?}: {cmds:?}");
    }
    // A Ctrl chord that would swap a dialog in does nothing here.
    press_with(
        &mut state,
        &mut app,
        KeyCode::Char('r'),
        Modifiers::CONTROL,
        t,
    );
    assert!(app.reading().is_some());
    press(&mut state, &mut app, KeyCode::Esc, t);
    assert!(app.modal().is_none());
}

#[test]
fn enter_with_a_decision_open_closes_the_screen_and_goes_where_enter_on_the_directors_row_goes() {
    let (mut state, mut app) = staged();
    let t = now();
    press(&mut state, &mut app, KeyCode::F(5), t);
    loaded(&mut state, &mut app, 1, with_decision(Some("ship?")), t);
    let cmds = press(&mut state, &mut app, KeyCode::Enter, t);
    assert!(app.modal().is_none());
    assert_eq!(
        cmds.iter()
            .filter_map(|cmd| match cmd {
                Cmd::Store(StoreIntent::ResolveMembership { session_id }) => {
                    Some(session_id.as_str())
                }
                _ => None,
            })
            .collect::<Vec<_>>(),
        vec!["dir"]
    );
    assert!(!wrote_to_a_pane(&cmds), "Enter is not typed into the pane");
}

#[test]
fn enter_goes_to_an_unstaged_brigades_director_by_the_session_the_roster_names() {
    let (mut state, mut app) = staged();
    state.focus = Focus::Sidebar;
    app.select_next();
    let t = now();
    press(&mut state, &mut app, KeyCode::F(5), t);
    loaded(&mut state, &mut app, 2, with_decision(None), t);
    let cmds = press(&mut state, &mut app, KeyCode::Enter, t);
    assert!(cmds.iter().any(|cmd| matches!(
        cmd,
        Cmd::Store(StoreIntent::ResolveMembership { session_id }) if session_id == "other"
    )));
}

#[test]
fn enter_with_no_decision_open_does_nothing() {
    let (mut state, mut app) = staged();
    let t = now();
    press(&mut state, &mut app, KeyCode::F(5), t);
    // Still loading.
    assert!(press(&mut state, &mut app, KeyCode::Enter, t).is_empty());
    assert!(app.reading().is_some());
    // Loaded with Progress only.
    loaded(
        &mut state,
        &mut app,
        1,
        BrigadeReading {
            plan: None,
            decision: None,
            progress: Some(progress_reading(1, 1)),
        },
        t,
    );
    assert!(press(&mut state, &mut app, KeyCode::Enter, t).is_empty());
    assert!(app.reading().is_some());
}

#[test]
fn enter_says_so_when_the_directors_row_is_not_in_the_list() {
    let (mut state, _) = staged();
    state.focus = Focus::Sidebar;
    state.stage = Stage::Empty;
    state.brigade_names.insert(2, facts(2, "gone", None));
    let mut app = App::new(vec![row("plain")]);
    app.open_reading_modal(crate::reading::ReadingState::new(
        2,
        "b".to_string(),
        ReadingTrigger::default(),
    ));
    let t = now();
    loaded(&mut state, &mut app, 2, with_decision(None), t);
    let cmds = press(&mut state, &mut app, KeyCode::Enter, t);
    assert!(cmds.is_empty());
    assert!(
        state
            .displayed_status()
            .is_some_and(|status| status.contains("not in the list")),
        "{:?}",
        state.displayed_status()
    );
}

#[test]
fn the_scroll_keys_stay_inside_the_text() {
    let (mut state, mut app) = staged();
    // A short terminal and a long Progress.
    state.size = (80, 14);
    let t = now();
    press(&mut state, &mut app, KeyCode::F(5), t);
    loaded(
        &mut state,
        &mut app,
        1,
        BrigadeReading {
            plan: None,
            decision: None,
            progress: Some(progress_reading(1, 30)),
        },
        t,
    );
    let max = crate::reading::reading_max_scroll(app.reading().unwrap(), t, state.size);
    assert!(max > 10, "the text must overflow for this test: {max}");

    press(&mut state, &mut app, KeyCode::Up, t);
    assert_eq!(app.reading().unwrap().scroll(), 0, "not above the top");
    press(&mut state, &mut app, KeyCode::Down, t);
    press(&mut state, &mut app, KeyCode::Char('j'), t);
    assert_eq!(app.reading().unwrap().scroll(), 2);
    press(&mut state, &mut app, KeyCode::Char('k'), t);
    assert_eq!(app.reading().unwrap().scroll(), 1);
    press(&mut state, &mut app, KeyCode::PageDown, t);
    assert!(app.reading().unwrap().scroll() > 2);
    press(&mut state, &mut app, KeyCode::End, t);
    assert_eq!(app.reading().unwrap().scroll(), max);
    press(&mut state, &mut app, KeyCode::Down, t);
    assert_eq!(app.reading().unwrap().scroll(), max, "not below the end");
    // One press up from the end moves at once: no overshoot to undo.
    press(&mut state, &mut app, KeyCode::Up, t);
    assert_eq!(app.reading().unwrap().scroll(), max - 1);
    press(&mut state, &mut app, KeyCode::Home, t);
    assert_eq!(app.reading().unwrap().scroll(), 0);
    press(&mut state, &mut app, KeyCode::PageUp, t);
    assert_eq!(app.reading().unwrap().scroll(), 0);
}

fn wheel(
    state: &mut EmporiumState,
    app: &mut App,
    kind: MouseEventKind,
    column: u16,
    row: u16,
    at: Instant,
) -> Vec<Cmd> {
    send(
        state,
        app,
        Event::Input(InputEvent::Mouse(MouseEvent { kind, column, row })),
        at,
    )
}

/// The reading screen open on a Progress too long for a short terminal.
fn long_reading() -> (EmporiumState, App, Instant, usize) {
    let (mut state, mut app) = staged();
    state.size = (80, 14);
    let t = now();
    press(&mut state, &mut app, KeyCode::F(5), t);
    loaded(
        &mut state,
        &mut app,
        1,
        BrigadeReading {
            plan: None,
            decision: None,
            progress: Some(progress_reading(1, 30)),
        },
        t,
    );
    let max = crate::reading::reading_max_scroll(app.reading().unwrap(), t, state.size);
    assert!(max > 10, "the text must overflow for this test: {max}");
    (state, app, t, max)
}

#[test]
fn the_wheel_scrolls_the_reading_screen_the_way_the_keys_do_and_stays_inside_the_text() {
    let (mut state, mut app, t, max) = long_reading();
    let scroll = |app: &App| app.reading().unwrap().scroll();

    // Up at the top: nothing above it.
    wheel(&mut state, &mut app, MouseEventKind::ScrollUp, 40, 7, t);
    assert_eq!(scroll(&app), 0);

    // Down is the direction the Down key goes, three lines a notch like a pane's
    // scrollback.
    let cmds = wheel(&mut state, &mut app, MouseEventKind::ScrollDown, 40, 7, t);
    assert!(cmds.is_empty());
    assert_eq!(scroll(&app), SCROLL_NOTCH_LINES as usize);
    wheel(&mut state, &mut app, MouseEventKind::ScrollDown, 40, 7, t);
    assert_eq!(scroll(&app), 2 * SCROLL_NOTCH_LINES as usize);
    wheel(&mut state, &mut app, MouseEventKind::ScrollUp, 40, 7, t);
    assert_eq!(scroll(&app), SCROLL_NOTCH_LINES as usize);

    // Not past the end, and a notch up from the end moves at once.
    press(&mut state, &mut app, KeyCode::End, t);
    wheel(&mut state, &mut app, MouseEventKind::ScrollDown, 40, 7, t);
    assert_eq!(scroll(&app), max);
    wheel(&mut state, &mut app, MouseEventKind::ScrollUp, 40, 7, t);
    assert_eq!(scroll(&app), max - SCROLL_NOTCH_LINES as usize);

    // Not above the top from a position nearer it than a notch.
    press(&mut state, &mut app, KeyCode::Down, t);
    press(&mut state, &mut app, KeyCode::Home, t);
    press(&mut state, &mut app, KeyCode::Down, t);
    wheel(&mut state, &mut app, MouseEventKind::ScrollUp, 40, 7, t);
    assert_eq!(scroll(&app), 0);
}

#[test]
fn the_wheel_scrolls_the_reading_screen_wherever_the_pointer_is() {
    // The sidebar and the panes are behind it; a notch over where they would be
    // moves the screen and neither of them.
    let (mut state, mut app, t, _) = long_reading();
    let cursor = app.selected_row().map(|row| row.id.clone());
    for (column, row) in [(1, 3), (50, 3), (79, 13), (0, 0)] {
        wheel(
            &mut state,
            &mut app,
            MouseEventKind::ScrollDown,
            column,
            row,
            t,
        );
    }
    assert_eq!(
        app.reading().unwrap().scroll(),
        4 * SCROLL_NOTCH_LINES as usize
    );
    assert_eq!(app.selected_row().map(|row| row.id.clone()), cursor);
}

#[test]
fn a_click_or_a_drag_on_the_reading_screen_does_nothing_and_a_wheel_reaches_no_pane() {
    let (mut state, mut app, t, _) = long_reading();
    for kind in [
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Drag(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
        MouseEventKind::Moved,
    ] {
        let cmds = wheel(&mut state, &mut app, kind, 40, 7, t);
        assert!(cmds.is_empty(), "{kind:?}");
    }
    assert_eq!(app.reading().unwrap().scroll(), 0);
    let cmds = wheel(&mut state, &mut app, MouseEventKind::ScrollDown, 40, 7, t);
    assert!(!wrote_to_a_pane(&cmds));
    assert!(app.reading().is_some(), "the screen is still open");
}

#[test]
fn a_wheel_over_a_screen_that_has_nothing_to_scroll_does_nothing() {
    let (mut state, mut app) = staged();
    let t = now();
    // Still loading, then a body that fits.
    press(&mut state, &mut app, KeyCode::F(5), t);
    wheel(&mut state, &mut app, MouseEventKind::ScrollDown, 40, 7, t);
    assert_eq!(app.reading().unwrap().scroll(), 0);
    loaded(&mut state, &mut app, 1, with_decision(None), t);
    wheel(&mut state, &mut app, MouseEventKind::ScrollDown, 40, 7, t);
    assert_eq!(app.reading().unwrap().scroll(), 0);
}

#[test]
fn a_wheel_over_another_dialog_does_nothing() {
    let (mut state, mut app) = staged();
    app.open_confirm_close_planner_modal(1, "alpha".to_string());
    // The first event of any kind settles the staged panes' sizes, which says
    // nothing about the wheel; take it out of the way.
    wheel(&mut state, &mut app, MouseEventKind::Moved, 40, 7, now());
    let cmds = wheel(
        &mut state,
        &mut app,
        MouseEventKind::ScrollDown,
        40,
        7,
        now(),
    );
    assert!(cmds.is_empty(), "{cmds:?}");
    assert!(matches!(
        app.modal(),
        Some(Modal::ConfirmClosePlanner { .. })
    ));
}

#[test]
fn a_refresh_that_shortens_the_text_pulls_the_scroll_back_inside_it() {
    let (mut state, mut app) = staged();
    state.size = (80, 14);
    let t = now();
    press(&mut state, &mut app, KeyCode::F(5), t);
    loaded(
        &mut state,
        &mut app,
        1,
        BrigadeReading {
            plan: None,
            decision: None,
            progress: Some(progress_reading(1, 30)),
        },
        t,
    );
    press(&mut state, &mut app, KeyCode::End, t);
    loaded(
        &mut state,
        &mut app,
        1,
        BrigadeReading {
            plan: None,
            decision: None,
            progress: Some(progress_reading(2, 2)),
        },
        t,
    );
    let max = crate::reading::reading_max_scroll(app.reading().unwrap(), t, state.size);
    assert_eq!(app.reading().unwrap().scroll(), max);
}

#[test]
fn a_recording_that_predates_progress_still_parses() {
    let old = r#"{"brigade_id":1,"name":"alpha","director_session":null}"#;
    let facts: BrigadeNameFacts = serde_json::from_str(old).unwrap();
    assert_eq!(facts.progress, None);
}

// ---- the Plan on the reading screen, and the approval key ----

fn plan_version(version: i64, kind: VersionKind, body: &str) -> PlanVersion {
    PlanVersion {
        version,
        body: body.to_string(),
        summary: format!("summary {version}"),
        kind,
        created_at_ms: 1_000,
        approved_at_ms: (kind == VersionKind::OperatorApproved).then_some(2_000),
        approval: (kind == VersionKind::OperatorApproved).then_some(Approval::Key),
    }
}

fn plan_reading(pending: Option<PlanVersion>, in_force: Option<PlanVersion>) -> PlanReading {
    PlanReading {
        view: PlanView {
            release_history: None,
            plan: Plan {
                number: 3,
                title: "Split the store".to_string(),
                request: "split it".to_string(),
                state: if in_force.is_some() {
                    PlanState::Approved
                } else {
                    PlanState::Drafting
                },
                result: None,
                closed_by: None,
                opened_at_ms: 500,
                closed_at_ms: None,
            },
            in_force,
            pending,
        },
        read_at_ms: 10_000,
    }
}

fn glance(latest: i64, pending: bool) -> PlanGlance {
    PlanGlance {
        number: 3,
        latest_version: latest,
        state: PlanState::Drafting,
        pending,
    }
}

fn approvals(cmds: &[Cmd]) -> Vec<(BrigadeId, i64, i64)> {
    cmds.iter()
        .filter_map(|cmd| match cmd {
            Cmd::Store(StoreIntent::ApprovePlan {
                brigade_id,
                number,
                version,
                approval: Approval::Key,
            }) => Some((*brigade_id, *number, *version)),
            _ => None,
        })
        .collect()
}

fn open_with_plan(plan: Option<PlanReading>) -> (EmporiumState, App) {
    let plan = plan.map(Box::new);
    let (mut state, mut app) = staged();
    let t = now();
    press(&mut state, &mut app, KeyCode::F(5), t);
    loaded(
        &mut state,
        &mut app,
        1,
        BrigadeReading {
            decision: None,
            progress: None,
            plan,
        },
        t,
    );
    (state, app)
}

fn press_capital_a(state: &mut EmporiumState, app: &mut App) -> Vec<Cmd> {
    press_with(state, app, KeyCode::Char('A'), Modifiers::SHIFT, now())
}

#[test]
fn end_reaches_the_last_line_of_a_plan_body_drawn_as_markdown() {
    // The lines drawn are not the lines written: a heading loses its marks, a long
    // item wraps under its marker, a fence breaks by character. The key counts the
    // drawn ones.
    let items: String = (0..8)
        .map(|i| {
            format!("- item {i} with **strong** and `code` and a good deal more text to wrap\n")
        })
        .collect();
    let body = format!(
        "# Title\n\n{items}\n```\n{}\n```\n\n| a | b |\n|---|---|\n| the last row | x |",
        "long code ".repeat(12)
    );
    let draft = plan_version(2, VersionKind::Draft, &body);
    let (mut state, mut app) = open_with_plan(Some(plan_reading(Some(draft), None)));
    state.size = (80, 14);
    let t = now();
    press(&mut state, &mut app, KeyCode::End, t);
    let (width, height) =
        crate::reading::reading_text_size(ratatui_core::layout::Rect::new(0, 0, 80, 14));
    let lines = crate::reading::reading_lines(app.reading().unwrap(), t, width);
    let scroll = app.reading().unwrap().scroll();
    assert!(
        lines.len() > body.lines().count(),
        "the body must wrap here"
    );
    assert_eq!(
        scroll + height,
        lines.len(),
        "the last line is the bottom one"
    );
    assert!(lines.last().unwrap().plain().contains("the last row"));
    // And one more line down goes nowhere.
    press(&mut state, &mut app, KeyCode::Down, t);
    assert_eq!(app.reading().unwrap().scroll(), scroll);
}

#[test]
fn capital_a_approves_exactly_the_version_the_screen_shows() {
    let draft = plan_version(2, VersionKind::Draft, "the second draft");
    let (mut state, mut app) = open_with_plan(Some(plan_reading(Some(draft), None)));
    let cmds = press_capital_a(&mut state, &mut app);
    assert_eq!(approvals(&cmds), vec![(1, 3, 2)]);
    assert!(!wrote_to_a_pane(&cmds));
    assert_eq!(open_on(&app), Some(1), "the screen stays open");
}

#[test]
fn lowercase_a_does_nothing_and_reaches_no_pane() {
    let draft = plan_version(2, VersionKind::Draft, "the second draft");
    let (mut state, mut app) = open_with_plan(Some(plan_reading(Some(draft), None)));
    let cmds = press(&mut state, &mut app, KeyCode::Char('a'), now());
    assert!(approvals(&cmds).is_empty());
    assert!(!wrote_to_a_pane(&cmds));
}

#[test]
fn a_with_nothing_drafted_says_so_and_asks_nothing() {
    for plan in [
        None,
        Some(plan_reading(
            None,
            Some(plan_version(1, VersionKind::OperatorApproved, "in force")),
        )),
    ] {
        let (mut state, mut app) = open_with_plan(plan);
        let cmds = press_capital_a(&mut state, &mut app);
        assert!(approvals(&cmds).is_empty());
        assert!(
            state
                .displayed_status()
                .is_some_and(|status| status.contains("Nothing to approve")),
            "{:?}",
            state.displayed_status()
        );
    }
}

#[test]
fn a_does_not_approve_while_the_screen_is_still_loading() {
    let (mut state, mut app) = staged();
    press(&mut state, &mut app, KeyCode::F(5), now());
    let cmds = press_capital_a(&mut state, &mut app);
    assert!(approvals(&cmds).is_empty());
}

#[test]
fn a_new_draft_changes_the_glance_and_the_open_screen_reads_again() {
    let draft = plan_version(2, VersionKind::Draft, "the second draft");
    let (mut state, mut app) = open_with_plan(Some(plan_reading(Some(draft), None)));
    let t = now();
    let mut tick_with = |plan: Option<PlanGlance>| {
        let mut brigade = facts(1, "dir", None);
        brigade.plan = plan;
        let cmds = send(
            &mut state,
            &mut app,
            Event::Tick {
                relay: Vec::new(),
                brigades: vec![brigade],
            },
            t,
        );
        read_cmds(&cmds)
    };
    assert_eq!(tick_with(Some(glance(2, true))), vec![1], "first sight");
    assert!(tick_with(Some(glance(2, true))).is_empty(), "nothing moved");
    assert_eq!(
        tick_with(Some(glance(3, true))),
        vec![1],
        "version 3 arrived"
    );
}

#[test]
fn every_answer_to_an_approval_sets_the_status_and_reads_the_screen_again() {
    let reports = [
        (
            Ok(PlanApprovalReport::Approved {
                number: 3,
                version: 2,
                export: Ok("/data/plans/1-3.md".to_string()),
            }),
            "Plan 3 version 2 approved",
        ),
        (
            Ok(PlanApprovalReport::Approved {
                number: 3,
                version: 2,
                export: Err("disk full".to_string()),
            }),
            "its export failed: disk full",
        ),
        (
            Ok(PlanApprovalReport::Stale { latest: 4 }),
            "version 4 since this was read",
        ),
        (
            Ok(PlanApprovalReport::NothingToApprove),
            "Nothing to approve",
        ),
        (Ok(PlanApprovalReport::NoOpenPlan), "no longer open"),
        (Err("database is locked".to_string()), "database is locked"),
    ];
    for (result, wanted) in reports {
        let draft = plan_version(2, VersionKind::Draft, "x");
        let (mut state, mut app) = open_with_plan(Some(plan_reading(Some(draft), None)));
        let cmds = send(
            &mut state,
            &mut app,
            Event::PlanApprovalAnswered {
                brigade_id: 1,
                result,
            },
            now(),
        );
        assert_eq!(read_cmds(&cmds), vec![1], "{wanted}");
        assert!(
            state
                .displayed_status()
                .is_some_and(|status| status.contains(wanted)),
            "{wanted}: {:?}",
            state.displayed_status()
        );
    }
}

#[test]
fn an_answer_after_the_screen_closed_sets_the_status_and_reads_nothing() {
    let (mut state, mut app) = staged();
    let cmds = send(
        &mut state,
        &mut app,
        Event::PlanApprovalAnswered {
            brigade_id: 1,
            result: Ok(PlanApprovalReport::NoOpenPlan),
        },
        now(),
    );
    assert!(read_cmds(&cmds).is_empty());
    assert!(state.displayed_status().is_some());
}

#[test]
fn a_recording_that_predates_plans_still_parses() {
    let old = r#"{"brigade_id":1,"name":"alpha","director_session":null}"#;
    let facts: BrigadeNameFacts = serde_json::from_str(old).unwrap();
    assert_eq!(facts.plan, None);
    let reading: BrigadeReading =
        serde_json::from_str(r#"{"decision":null,"progress":null}"#).unwrap();
    assert_eq!(reading.plan, None);
}

// ---- crit as the reader and approver of a Plan version ----

fn crit_config() -> BrigadeConfig {
    BrigadeConfig {
        plan_reviewer: PlanReviewerSetting::Crit,
        ..BrigadeConfig::default()
    }
}

fn crit_send(state: &mut EmporiumState, app: &mut App, event: Event) -> Vec<Cmd> {
    update(state, app, &crit_config(), event, now())
}

fn press_o(state: &mut EmporiumState, app: &mut App, config: &BrigadeConfig) -> Vec<Cmd> {
    update(
        state,
        app,
        config,
        Event::Input(InputEvent::Key(KeyEvent::new(
            KeyCode::Char('o'),
            Modifiers::NONE,
        ))),
        now(),
    )
}

/// The reading screen on a draft, version 2, of Plan 3, with the reviewer on.
fn crit_open() -> (EmporiumState, App) {
    let draft = plan_version(2, VersionKind::Draft, "the second draft");
    let (mut state, mut app) = open_with_plan(Some(plan_reading(Some(draft), None)));
    // Any event carries the config to the state; the screen is told by the sync.
    crit_send(
        &mut state,
        &mut app,
        Event::Tick {
            relay: Vec::new(),
            brigades: Vec::new(),
        },
    );
    (state, app)
}

fn starts(cmds: &[Cmd]) -> Vec<(i64, i64, u64, String)> {
    cmds.iter()
        .filter_map(|cmd| match cmd {
            Cmd::StartCrit {
                number,
                version,
                generation,
                body,
                ..
            } => Some((*number, *version, *generation, body.clone())),
            _ => None,
        })
        .collect()
}

fn stops(cmds: &[Cmd]) -> Vec<(BrigadeId, i64)> {
    cmds.iter()
        .filter_map(|cmd| match cmd {
            Cmd::StopCrit {
                brigade_id, number, ..
            } => Some((*brigade_id, *number)),
            _ => None,
        })
        .collect()
}

fn client_ended(generation: u64, code: Option<i32>, stderr: &str) -> Event {
    Event::CritClientEnded {
        brigade_id: 1,
        generation,
        result: Ok(CritExit {
            code,
            stderr: stderr.to_string(),
        }),
    }
}

fn crit_view(app: &App) -> crate::crit::CritView {
    app.reading().unwrap().crit().clone()
}

#[test]
fn o_does_nothing_unless_the_config_names_crit() {
    let draft = plan_version(2, VersionKind::Draft, "x");
    let (mut state, mut app) = open_with_plan(Some(plan_reading(Some(draft), None)));
    let cmds = press_o(&mut state, &mut app, &BrigadeConfig::default());
    assert!(
        matches!(
            cmds.as_slice(),
            [Cmd::NoteCritKeyIgnored {
                reason: crate::crit::CritKeyIgnored::NotConfigured
            }]
        ),
        "{cmds:?}"
    );
    assert!(!app.reading().unwrap().review_offered());
}

#[test]
fn o_opens_the_version_on_screen_in_crit_and_the_screen_says_it_waits() {
    let (mut state, mut app) = crit_open();
    assert!(app.reading().unwrap().review_offered());
    let cmds = press_o(&mut state, &mut app, &crit_config());
    assert_eq!(
        starts(&cmds),
        vec![(3, 2, 1, "the second draft".to_string())]
    );
    assert!(stops(&cmds).is_empty());
    assert_eq!(crit_view(&app).waiting_on, Some(2));
    assert!(
        state
            .displayed_status()
            .is_some_and(|s| s.contains("Starting crit for version 2")),
        "the press is answered at once"
    );
    // Pressed again on the same version while its client waits: crit is not
    // started again (that would add the text as a version of its own and a round),
    // the browser is only opened on the review that is there.
    let cmds = press_o(&mut state, &mut app, &crit_config());
    assert!(starts(&cmds).is_empty(), "{cmds:?}");
    assert!(stops(&cmds).is_empty(), "{cmds:?}");
    assert!(matches!(
        cmds.as_slice(),
        [Cmd::OpenCritBrowser {
            brigade_id: 1,
            number: 3
        }]
    ));
    assert_eq!(crit_view(&app).waiting_on, Some(2));
    // The client is still the first one, so its verdict still counts.
    let cmds = crit_send(
        &mut state,
        &mut app,
        client_ended(1, Some(0), "approved: true\n"),
    );
    assert!(matches!(
        cmds.as_slice(),
        [Cmd::Store(StoreIntent::ApprovePlan {
            number: 3,
            version: 2,
            ..
        })]
    ));
}

#[test]
fn o_starts_crit_again_when_the_client_is_on_another_version_or_has_ended() {
    // Another version of the same Plan is open in crit: the screen's version
    // replaces it.
    let (mut state, mut app) = crit_open();
    state.crit.start(1, 3, 1, true, now());
    let cmds = press_o(&mut state, &mut app, &crit_config());
    assert_eq!(starts(&cmds).len(), 1, "{cmds:?}");
    assert!(
        !cmds
            .iter()
            .any(|cmd| matches!(cmd, Cmd::OpenCritBrowser { .. }))
    );

    // A client that ended with no verdict is gone: `o` starts one, as the first
    // press did, and a version is added again.
    let (mut state, mut app) = crit_open();
    press_o(&mut state, &mut app, &crit_config());
    crit_send(&mut state, &mut app, client_ended(1, Some(1), "Error: x\n"));
    let cmds = press_o(&mut state, &mut app, &crit_config());
    assert_eq!(starts(&cmds).len(), 1, "{cmds:?}");
    assert_eq!(starts(&cmds)[0].2, 2);
}

#[test]
fn a_browser_that_could_not_be_opened_says_so_in_the_status_line() {
    let (mut state, mut app) = crit_open();
    press_o(&mut state, &mut app, &crit_config());
    let cmds = press_o(&mut state, &mut app, &crit_config());
    assert!(matches!(cmds.as_slice(), [Cmd::OpenCritBrowser { .. }]));
    assert!(
        state
            .displayed_status()
            .is_some_and(|s| s.contains("Opening version 2"))
    );
    crit_send(
        &mut state,
        &mut app,
        Event::CritBrowserOpened {
            brigade_id: 1,
            result: Err("no opener".to_string()),
        },
    );
    assert!(
        state
            .displayed_status()
            .is_some_and(|s| s.contains("could not open the review: no opener"))
    );
    assert_eq!(
        crit_view(&app).waiting_on,
        Some(2),
        "the client is untouched"
    );
}

#[test]
fn o_with_no_version_on_screen_says_so_and_starts_nothing() {
    let (mut state, mut app) = open_with_plan(None);
    crit_send(
        &mut state,
        &mut app,
        Event::Tick {
            relay: Vec::new(),
            brigades: Vec::new(),
        },
    );
    let cmds = press_o(&mut state, &mut app, &crit_config());
    assert!(
        matches!(
            cmds.as_slice(),
            [Cmd::NoteCritKeyIgnored {
                reason: crate::crit::CritKeyIgnored::NothingToRead
            }]
        ),
        "{cmds:?}"
    );
    assert!(
        state
            .displayed_status()
            .is_some_and(|s| s.contains("Nothing to read in crit"))
    );
    assert!(!app.reading().unwrap().review_offered());
}

#[test]
fn an_approved_verdict_approves_the_launched_version_as_crits() {
    let (mut state, mut app) = crit_open();
    press_o(&mut state, &mut app, &crit_config());
    let cmds = crit_send(
        &mut state,
        &mut app,
        client_ended(1, Some(0), "saved\napproved: true\n"),
    );
    assert_eq!(
        cmds,
        vec![Cmd::Store(StoreIntent::ApprovePlan {
            brigade_id: 1,
            number: 3,
            version: 2,
            approval: Approval::Crit,
        })]
    );
    assert_eq!(crit_view(&app).waiting_on, None);
}

fn listens(cmds: &[Cmd]) -> Vec<(i64, i64, u64)> {
    cmds.iter()
        .filter_map(|cmd| match cmd {
            Cmd::ListenCrit {
                number,
                version,
                generation,
                ..
            } => Some((*number, *version, *generation)),
            _ => None,
        })
        .collect()
}

fn listened(generation: u64, heard: Listened) -> Event {
    Event::CritListened {
        brigade_id: 1,
        generation,
        heard,
    }
}

fn comments_read(generation: u64, count: usize) -> Event {
    Event::CritCommentsRead {
        brigade_id: 1,
        generation,
        result: Ok(CritComments {
            count,
            path: (count > 0).then(|| PathBuf::from("/data/plans/1-3/comments-v2.json")),
        }),
    }
}

fn stop_reasons(cmds: &[Cmd]) -> Vec<&'static str> {
    cmds.iter()
        .filter_map(|cmd| match cmd {
            Cmd::StopCrit { reason, .. } => Some(reason.as_word()),
            _ => None,
        })
        .collect()
}

/// `o` on the draft, a rejection, and the listener attached: the review is past its
/// first Finish and the daemon is heard by generation 2 (the client was 1).
fn crit_listening() -> (EmporiumState, App) {
    let (mut state, mut app) = crit_open();
    press_o(&mut state, &mut app, &crit_config());
    crit_send(
        &mut state,
        &mut app,
        client_ended(1, Some(0), "approved: false\n"),
    );
    crit_send(&mut state, &mut app, listened(2, Listened::Attached));
    (state, app)
}

#[test]
fn a_rejected_verdict_attaches_the_listener_before_anything_is_read() {
    let (mut state, mut app) = crit_open();
    press_o(&mut state, &mut app, &crit_config());
    let cmds = crit_send(
        &mut state,
        &mut app,
        client_ended(1, Some(0), "approved: false\n"),
    );
    assert_eq!(listens(&cmds), vec![(3, 2, 2)], "{cmds:?}");
    assert_eq!(cmds.len(), 1, "nothing is read or sent yet: {cmds:?}");
    assert_eq!(
        crit_view(&app).waiting_on,
        Some(2),
        "the daemon is heard: the screen still says crit is open on version 2"
    );
}

#[test]
fn a_listening_daemon_hands_its_comments_to_the_planner_by_file_name() {
    let (mut state, mut app) = crit_open();
    press_o(&mut state, &mut app, &crit_config());
    crit_send(
        &mut state,
        &mut app,
        client_ended(1, Some(0), "approved: false\n"),
    );
    let cmds = crit_send(&mut state, &mut app, listened(2, Listened::Attached));
    assert_eq!(
        cmds,
        vec![Cmd::ReadCritComments {
            brigade_id: 1,
            number: 3,
            version: 2,
            generation: 2,
        }]
    );
    let cmds = crit_send(&mut state, &mut app, comments_read(2, 2));
    let [
        Cmd::Store(StoreIntent::SendPlanReview {
            brigade_id: 1,
            number: 3,
            body,
        }),
    ] = cmds.as_slice()
    else {
        panic!("{cmds:?}");
    };
    assert!(body.contains("comments-v2.json") && body.contains("version 2"));
    assert!(
        stops(&cmds).is_empty(),
        "the daemon stays: the next round opens in the same tab"
    );
    // A delivery that failed is shown, and does not pretend to have told anyone.
    crit_send(
        &mut state,
        &mut app,
        Event::PlanReviewSent {
            brigade_id: 1,
            result: Ok(ReviewDelivery::NoPlanner),
        },
    );
    assert!(
        crit_view(&app)
            .note
            .is_some_and(|note| note.contains("no Planner"))
    );
}

#[test]
fn a_rejection_with_no_comments_sends_nothing_and_says_why() {
    let (mut state, mut app) = crit_listening();
    let cmds = crit_send(&mut state, &mut app, comments_read(2, 0));
    assert!(cmds.is_empty());
    assert!(
        crit_view(&app)
            .note
            .is_some_and(|note| note.contains("no comments"))
    );
}

#[test]
fn a_rejection_when_no_daemon_runs_is_an_outside_stop_and_reads_and_sends_nothing() {
    let (mut state, mut app) = crit_open();
    press_o(&mut state, &mut app, &crit_config());
    crit_send(
        &mut state,
        &mut app,
        client_ended(1, Some(0), "approved: false\n"),
    );
    let cmds = crit_send(&mut state, &mut app, listened(2, Listened::Gone));
    assert!(cmds.is_empty(), "{cmds:?}");
    assert_eq!(crit_view(&app).waiting_on, None);
    assert!(
        crit_view(&app)
            .note
            .is_some_and(|note| note.contains("stopped before a verdict")),
        "{:?}",
        crit_view(&app).note
    );
    // The late answer of the comments read that never started is not taken.
    assert!(crit_send(&mut state, &mut app, comments_read(2, 1)).is_empty());
    // `o` then starts a client again.
    let cmds = press_o(&mut state, &mut app, &crit_config());
    assert_eq!(starts(&cmds).len(), 1, "{cmds:?}");
    assert!(stops(&cmds).is_empty(), "{cmds:?}");
}

#[test]
fn a_rejection_that_cannot_be_listened_to_sends_its_comments_and_then_stops_crit() {
    let (mut state, mut app) = crit_open();
    press_o(&mut state, &mut app, &crit_config());
    crit_send(
        &mut state,
        &mut app,
        client_ended(1, Some(0), "approved: false\n"),
    );
    let cmds = crit_send(
        &mut state,
        &mut app,
        listened(2, Listened::CannotListen("api_version_2".to_string())),
    );
    assert!(
        matches!(
            cmds.as_slice(),
            [Cmd::ReadCritComments { generation: 2, .. }]
        ),
        "the rejection was real: {cmds:?}"
    );
    assert!(stops(&cmds).is_empty(), "stopped only after the comments");
    let cmds = crit_send(&mut state, &mut app, comments_read(2, 1));
    assert!(
        matches!(
            cmds.as_slice(),
            [
                Cmd::Store(StoreIntent::SendPlanReview { .. }),
                Cmd::StopCrit {
                    brigade_id: 1,
                    number: 3,
                    reason: crate::crit::CritStopReason::CannotListen,
                },
            ]
        ),
        "{cmds:?}"
    );
    assert_eq!(crit_view(&app).waiting_on, None);
    assert!(
        crit_view(&app)
            .note
            .is_some_and(|note| note.contains("api_version_2")),
        "the version is in the note"
    );
}

#[test]
fn a_daemon_that_says_nothing_proves_no_rejection_so_nothing_is_read_or_sent() {
    // `status` says it runs and it never answers: not a rejection, not a stop.
    let (mut state, mut app) = crit_open();
    press_o(&mut state, &mut app, &crit_config());
    crit_send(
        &mut state,
        &mut app,
        client_ended(1, Some(0), "approved: false\n"),
    );
    let cmds = crit_send(
        &mut state,
        &mut app,
        listened(2, Listened::Silent("no_answer".to_string())),
    );
    assert!(
        matches!(
            cmds.as_slice(),
            [Cmd::StopCrit {
                brigade_id: 1,
                number: 3,
                reason: crate::crit::CritStopReason::CannotListen,
            }]
        ),
        "crit is stopped and nothing is read: {cmds:?}"
    );
    assert_eq!(crit_view(&app).waiting_on, None);
    let note = crit_view(&app).note.expect("the screen says why");
    assert!(
        note.contains("did not answer") && note.contains("next o"),
        "{note}"
    );
    // The late answer of a read that never started is not taken.
    assert!(crit_send(&mut state, &mut app, comments_read(2, 1)).is_empty());

    // Heard first and silent afterwards: the same end, and nothing is sent twice.
    let (mut state, mut app) = crit_listening();
    let cmds = crit_send(
        &mut state,
        &mut app,
        listened(2, Listened::Silent("status_unreadable".to_string())),
    );
    assert_eq!(stops(&cmds), vec![(1, 3)]);
    assert!(
        !cmds
            .iter()
            .any(|cmd| matches!(cmd, Cmd::Store(_) | Cmd::ReadCritComments { .. })),
        "{cmds:?}"
    );
    assert_eq!(crit_view(&app).waiting_on, None);
}

#[test]
fn a_finish_the_listener_hears_is_handled_as_the_clients_would_have_been() {
    // Rejected again, in the tab that was kept: the comments are read and sent.
    let (mut state, mut app) = crit_listening();
    crit_send(&mut state, &mut app, comments_read(2, 1));
    let cmds = crit_send(
        &mut state,
        &mut app,
        listened(2, Listened::Heard(Verdict::Rejected)),
    );
    assert!(
        matches!(
            cmds.as_slice(),
            [Cmd::ReadCritComments {
                generation: 2,
                version: 2,
                ..
            }]
        ),
        "{cmds:?}"
    );

    // Approved: for the version banto last gave the daemon, as crit's own approval;
    // then the daemon is stopped, as when the client approves.
    let (mut state, mut app) = crit_listening();
    let cmds = crit_send(
        &mut state,
        &mut app,
        listened(2, Listened::Heard(Verdict::Approved)),
    );
    assert_eq!(
        cmds,
        vec![Cmd::Store(StoreIntent::ApprovePlan {
            brigade_id: 1,
            number: 3,
            version: 2,
            approval: Approval::Crit,
        })]
    );
    let cmds = crit_send(
        &mut state,
        &mut app,
        Event::PlanApprovalAnswered {
            brigade_id: 1,
            result: Ok(PlanApprovalReport::Approved {
                number: 3,
                version: 2,
                export: Ok("/data/plans/1-3.md".to_string()),
            }),
        },
    );
    assert_eq!(stops(&cmds), vec![(1, 3)]);
    assert_eq!(stop_reasons(&cmds), vec!["approved"]);
    assert_eq!(crit_view(&app).waiting_on, None);
}

#[test]
fn an_approval_heard_while_a_newer_draft_is_on_screen_is_for_the_version_the_daemon_shows() {
    let (mut state, mut app) = crit_listening();
    // Version 3 is written while crit shows version 2.
    loaded(
        &mut state,
        &mut app,
        1,
        BrigadeReading {
            decision: None,
            progress: None,
            plan: Some(Box::new(plan_reading(
                Some(plan_version(3, VersionKind::Draft, "the third draft")),
                None,
            ))),
        },
        now(),
    );
    let cmds = crit_send(
        &mut state,
        &mut app,
        listened(2, Listened::Heard(Verdict::Approved)),
    );
    assert_eq!(
        cmds,
        vec![Cmd::Store(StoreIntent::ApprovePlan {
            brigade_id: 1,
            number: 3,
            version: 2,
            approval: Approval::Crit,
        })],
        "version 2, which was shown, not version 3, which was the newest"
    );
    // The store answers that version 3 is the draft now: the note says where it is,
    // and the daemon and its listener stay.
    let cmds = crit_send(
        &mut state,
        &mut app,
        Event::PlanApprovalAnswered {
            brigade_id: 1,
            result: Ok(PlanApprovalReport::Stale { latest: 3 }),
        },
    );
    assert!(stops(&cmds).is_empty(), "{cmds:?}");
    let note = crit_view(&app).note.expect("the refusal is on the screen");
    assert!(
        note.contains("version 3 is the draft now") && note.contains("same tab"),
        "{note}"
    );
    assert_eq!(crit_view(&app).waiting_on, Some(2), "still listening");
    // `o` then shows version 3 in the same tab: a new client on a new generation, no
    // stop (the daemon is joined as the next round, not replaced).
    let cmds = press_o(&mut state, &mut app, &crit_config());
    assert_eq!(
        starts(&cmds),
        vec![(3, 3, 3, "the third draft".to_string())]
    );
    assert!(stops(&cmds).is_empty(), "{cmds:?}");
    assert_eq!(crit_view(&app).waiting_on, Some(3));
    // The listener of the old generation is cancelled by the start; what it still
    // reports is dropped.
    assert!(
        crit_send(
            &mut state,
            &mut app,
            listened(2, Listened::Heard(Verdict::Approved))
        )
        .is_empty()
    );
}

#[test]
fn o_on_the_version_the_daemon_shows_only_opens_the_browser_while_it_is_listened_to() {
    let (mut state, mut app) = crit_listening();
    let cmds = press_o(&mut state, &mut app, &crit_config());
    assert!(
        matches!(
            cmds.as_slice(),
            [Cmd::OpenCritBrowser {
                brigade_id: 1,
                number: 3
            }]
        ),
        "{cmds:?}"
    );
}

#[test]
fn a_report_of_an_old_generation_is_dropped() {
    let (mut state, mut app) = crit_listening();
    for heard in [
        Listened::Heard(Verdict::Approved),
        Listened::Heard(Verdict::Rejected),
        Listened::Gone,
        Listened::CannotListen("x".to_string()),
        Listened::Attached,
    ] {
        for generation in [1, 3] {
            assert!(
                crit_send(&mut state, &mut app, listened(generation, heard.clone())).is_empty(),
                "{heard:?} of generation {generation}"
            );
        }
    }
    assert_eq!(crit_view(&app).waiting_on, Some(2));
}

#[test]
fn a_listener_that_loses_the_daemon_ends_the_review_and_one_that_cannot_go_on_stops_it() {
    let (mut state, mut app) = crit_listening();
    let cmds = crit_send(&mut state, &mut app, listened(2, Listened::Gone));
    assert!(cmds.is_empty(), "nothing to stop: {cmds:?}");
    assert_eq!(crit_view(&app).waiting_on, None);

    let (mut state, mut app) = crit_listening();
    let cmds = crit_send(
        &mut state,
        &mut app,
        listened(2, Listened::CannotListen("unreadable_reply".to_string())),
    );
    assert_eq!(stops(&cmds), vec![(1, 3)]);
    assert_eq!(stop_reasons(&cmds), vec!["cannot_listen"]);
    assert_eq!(crit_view(&app).waiting_on, None);
}

#[test]
fn every_way_a_review_stops_stops_a_listened_daemon_as_well() {
    // Another route approves the version (the key, approve_plan).
    let (mut state, mut app) = crit_listening();
    let cmds = crit_send(
        &mut state,
        &mut app,
        Event::PlanApprovalAnswered {
            brigade_id: 1,
            result: Ok(PlanApprovalReport::Approved {
                number: 3,
                version: 2,
                export: Ok("/data/plans/1-3.md".to_string()),
            }),
        },
    );
    assert_eq!(stops(&cmds), vec![(1, 3)]);
    // The Plan closes elsewhere.
    let (mut state, mut app) = crit_listening();
    let cmds = crit_send(
        &mut state,
        &mut app,
        Event::PlannerClosed {
            brigade_id: 1,
            result: Ok(None),
        },
    );
    assert_eq!(stops(&cmds), vec![(1, 3)]);
    // The brigade is disbanded.
    let (mut state, mut app) = crit_listening();
    let cmds = crit_send(
        &mut state,
        &mut app,
        Event::Disbanded {
            brigade_id: 1,
            result: Ok((HashSet::new(), HashSet::new())),
        },
    );
    assert_eq!(stops(&cmds), vec![(1, 3)]);
    // The glance shows the draft decided another way.
    let (mut state, mut app) = crit_listening();
    let mut brigade = facts(1, "dir", None);
    brigade.plan = Some(glance(2, false));
    let cmds = crit_send(
        &mut state,
        &mut app,
        Event::Tick {
            relay: Vec::new(),
            brigades: vec![brigade],
        },
    );
    assert_eq!(stops(&cmds), vec![(1, 3)]);
    assert_eq!(crit_view(&app).waiting_on, None);
}

#[test]
fn a_second_version_before_the_first_finish_replaces_the_daemon_instead_of_joining_it() {
    // Version 1 is open in a client that has not ended: a client for version 2 in
    // the same daemon would be shown the old text. The daemon is stopped first.
    let (mut state, mut app) = crit_open();
    state.crit.start(1, 3, 1, true, now());
    let cmds = press_o(&mut state, &mut app, &crit_config());
    assert_eq!(
        stop_reasons(&cmds),
        vec!["replaced_before_finish"],
        "{cmds:?}"
    );
    let stop_at = cmds
        .iter()
        .position(|cmd| matches!(cmd, Cmd::StopCrit { .. }))
        .unwrap();
    let start_at = cmds
        .iter()
        .position(|cmd| matches!(cmd, Cmd::StartCrit { .. }))
        .unwrap();
    assert!(stop_at < start_at, "the stop comes first: {cmds:?}");
}

#[test]
fn an_exit_with_no_verdict_approves_and_sends_nothing_and_stops_the_directory() {
    let (mut state, mut app) = crit_open();
    press_o(&mut state, &mut app, &crit_config());
    let cmds = crit_send(
        &mut state,
        &mut app,
        client_ended(1, Some(1), "Error: Review file\n"),
    );
    assert_eq!(stops(&cmds), vec![(1, 3)]);
    assert!(!cmds.iter().any(|cmd| matches!(cmd, Cmd::Store(_))));
    assert!(crit_view(&app).note.is_some());
    // A client that could not run at all is the same.
    press_o(&mut state, &mut app, &crit_config());
    let cmds = crit_send(
        &mut state,
        &mut app,
        Event::CritClientEnded {
            brigade_id: 1,
            generation: 2,
            result: Err("could not run crit".to_string()),
        },
    );
    assert!(!cmds.iter().any(|cmd| matches!(cmd, Cmd::Store(_))));
}

#[test]
fn a_version_approved_by_any_route_stops_the_client() {
    let (mut state, mut app) = crit_open();
    press_o(&mut state, &mut app, &crit_config());
    let cmds = crit_send(
        &mut state,
        &mut app,
        Event::PlanApprovalAnswered {
            brigade_id: 1,
            result: Ok(PlanApprovalReport::Approved {
                number: 3,
                version: 2,
                export: Ok("/data/plans/1-3.md".to_string()),
            }),
        },
    );
    assert_eq!(stops(&cmds), vec![(1, 3)]);
    assert_eq!(crit_view(&app).waiting_on, None);
}

#[test]
fn a_plan_that_closes_or_a_brigade_with_no_plan_and_no_planner_stops_the_client() {
    let (mut state, mut app) = crit_open();
    press_o(&mut state, &mut app, &crit_config());
    let cmds = crit_send(
        &mut state,
        &mut app,
        Event::PlannerClosed {
            brigade_id: 1,
            result: Ok(Some(PlanCloseReport {
                cause: PlanCloseCause::Operator,
                number: 3,
                result: PlanResult::Completed,
                export: Ok("/data/plans/1-3.md".to_string()),
            })),
        },
    );
    assert_eq!(stops(&cmds), vec![(1, 3)]);
    press_o(&mut state, &mut app, &crit_config());
    let cmds = crit_send(
        &mut state,
        &mut app,
        Event::PlannerObserved {
            observation: PlannerObservation::NoPlanner { brigade_id: 1 },
        },
    );
    assert_eq!(stops(&cmds), vec![(1, 3)]);
}

#[test]
fn an_open_plan_without_a_planner_keeps_its_review_until_the_plan_is_gone() {
    let (mut state, mut app) = crit_open();
    press_o(&mut state, &mut app, &crit_config());
    let tick = |state: &mut EmporiumState, app: &mut App, plan: Option<PlanGlance>| {
        let mut brigade = facts(1, "dir", None);
        brigade.plan = plan;
        crit_send(
            state,
            app,
            Event::Tick {
                relay: Vec::new(),
                brigades: vec![brigade],
            },
        )
    };
    let no_planner = |state: &mut EmporiumState, app: &mut App| {
        crit_send(
            state,
            app,
            Event::PlannerObserved {
                observation: PlannerObservation::NoPlanner { brigade_id: 1 },
            },
        )
    };
    // Tick after tick: the Plan is open, the Planner row is not there.
    for _ in 0..3 {
        assert!(stops(&tick(&mut state, &mut app, Some(glance(2, true)))).is_empty());
        let cmds = no_planner(&mut state, &mut app);
        assert!(stops(&cmds).is_empty(), "{cmds:?}");
    }
    assert_eq!(
        state.crit.waiting_on(1),
        Some(2),
        "the client is still waited on"
    );
    // The operator can still read and approve in crit: a second `o` on the same
    // version only shows the browser.
    let cmds = press_o(&mut state, &mut app, &crit_config());
    assert!(starts(&cmds).is_empty(), "{cmds:?}");
    // A Plan the tick could not read is not one that is gone, with or without a
    // Planner row.
    let mut unread = facts(1, "dir", None);
    unread.plan_unreadable = true;
    let cmds = crit_send(
        &mut state,
        &mut app,
        Event::Tick {
            relay: Vec::new(),
            brigades: vec![unread],
        },
    );
    assert!(stops(&cmds).is_empty(), "{cmds:?}");
    assert!(stops(&no_planner(&mut state, &mut app)).is_empty());
    // The Plan closed by another process takes its Planner row with it: the tick
    // that reads it as gone stops the review, whatever the roster says yet.
    assert_eq!(stops(&tick(&mut state, &mut app, None)), vec![(1, 3)]);
    assert_eq!(
        state.status.as_deref(),
        Some("crit was closed: the Plan is no longer open")
    );
    assert_eq!(
        crit_view(&app).note.as_deref(),
        Some("the Plan is no longer open")
    );
}

#[test]
fn the_note_of_a_review_that_ended_with_its_plan_survives_the_ticks_and_planner_observations_after_it()
 {
    let (mut state, mut app) = crit_open();
    press_o(&mut state, &mut app, &crit_config());
    let tick = |state: &mut EmporiumState, app: &mut App| {
        crit_send(
            state,
            app,
            Event::Tick {
                relay: Vec::new(),
                brigades: vec![facts(1, "dir", None)],
            },
        )
    };
    let no_planner = |state: &mut EmporiumState, app: &mut App| {
        crit_send(
            state,
            app,
            Event::PlannerObserved {
                observation: PlannerObservation::NoPlanner { brigade_id: 1 },
            },
        )
    };
    assert_eq!(stops(&tick(&mut state, &mut app)), vec![(1, 3)]);
    // The same drain, then the seconds after it: the brigade has no Plan, no
    // Planner and no client, and every one of these asks to stop what is not there.
    for _ in 0..3 {
        assert!(stops(&no_planner(&mut state, &mut app)).is_empty());
        assert!(stops(&tick(&mut state, &mut app)).is_empty());
    }
    assert_eq!(
        crit_view(&app).note.as_deref(),
        Some("the Plan is no longer open")
    );
}

#[test]
fn a_plan_read_as_gone_between_the_glance_and_the_roster_stops_the_review_without_a_planner_observation()
 {
    let (mut state, mut app) = crit_open();
    press_o(&mut state, &mut app, &crit_config());
    // The roster of this tick still listed a Planner (no `NoPlanner` is ever
    // observed), and the glance read no Plan.
    let cmds = crit_send(
        &mut state,
        &mut app,
        Event::Tick {
            relay: Vec::new(),
            brigades: vec![facts(1, "dir", None)],
        },
    );
    assert_eq!(stops(&cmds), vec![(1, 3)]);
    // Said once: the client is forgotten, and a second tick has nothing to stop.
    state.status = None;
    let cmds = crit_send(
        &mut state,
        &mut app,
        Event::Tick {
            relay: Vec::new(),
            brigades: vec![facts(1, "dir", None)],
        },
    );
    assert!(stops(&cmds).is_empty());
    assert_eq!(state.status, None);
}

#[test]
fn a_review_that_banto_stops_for_the_operator_says_nothing_extra() {
    let (mut state, mut app) = crit_open();
    press_o(&mut state, &mut app, &crit_config());
    crit_send(
        &mut state,
        &mut app,
        Event::PlannerClosed {
            brigade_id: 1,
            result: Ok(Some(PlanCloseReport {
                cause: PlanCloseCause::Operator,
                number: 3,
                result: PlanResult::Completed,
                export: Ok("/data/plans/1-3.md".to_string()),
            })),
        },
    );
    assert_eq!(crit_view(&app).note, None);
}

#[test]
fn a_glance_that_shows_the_draft_gone_or_another_plan_stops_the_client_and_an_unread_one_does_not()
{
    let (mut state, mut app) = crit_open();
    press_o(&mut state, &mut app, &crit_config());
    let tick = |state: &mut EmporiumState, app: &mut App, plan: Option<PlanGlance>| {
        let mut brigade = facts(1, "dir", None);
        brigade.plan = plan;
        crit_send(
            state,
            app,
            Event::Tick {
                relay: Vec::new(),
                brigades: vec![brigade],
            },
        )
    };
    let mut unread = facts(1, "dir", None);
    unread.plan_unreadable = true;
    let cmds = crit_send(
        &mut state,
        &mut app,
        Event::Tick {
            relay: Vec::new(),
            brigades: vec![unread],
        },
    );
    assert!(stops(&cmds).is_empty(), "unreadable says nothing");
    assert!(stops(&tick(&mut state, &mut app, Some(glance(2, true)))).is_empty());
    assert_eq!(
        stops(&tick(&mut state, &mut app, Some(glance(2, false)))),
        vec![(1, 3)]
    );
    assert_eq!(
        state.status.as_deref(),
        Some("crit was closed: the Plan was decided another way or replaced, so its review ended")
    );
    assert!(crit_view(&app).note.is_some());
}

#[test]
fn a_newer_draft_that_another_route_approves_stops_the_client_opened_on_the_older_one() {
    let (mut state, mut app) = crit_open();
    press_o(&mut state, &mut app, &crit_config());
    let tick = |state: &mut EmporiumState, app: &mut App, plan: PlanGlance| {
        let mut brigade = facts(1, "dir", None);
        brigade.plan = Some(plan);
        crit_send(
            state,
            app,
            Event::Tick {
                relay: Vec::new(),
                brigades: vec![brigade],
            },
        )
    };
    // Version 3 is written while the client waits on version 2: it stays.
    assert!(stops(&tick(&mut state, &mut app, glance(3, true))).is_empty());
    assert_eq!(crit_view(&app).waiting_on, Some(2));
    // Later, on another tick, version 3 is approved elsewhere.
    assert_eq!(
        stops(&tick(&mut state, &mut app, glance(3, false))),
        vec![(1, 3)]
    );
    assert_eq!(crit_view(&app).waiting_on, None);
}

#[test]
fn an_approval_crit_gave_that_banto_refused_stays_on_the_screen_as_a_note() {
    let refused = [
        (
            Ok(PlanApprovalReport::Stale { latest: 3 }),
            "version 3 is newer",
        ),
        (Ok(PlanApprovalReport::NothingToApprove), "not a draft"),
        (Ok(PlanApprovalReport::NoOpenPlan), "no longer open"),
        (Err("disk full".to_string()), "disk full"),
    ];
    for (result, reason) in refused {
        let (mut state, mut app) = crit_open();
        press_o(&mut state, &mut app, &crit_config());
        crit_send(
            &mut state,
            &mut app,
            client_ended(1, Some(0), "approved: true\n"),
        );
        crit_send(
            &mut state,
            &mut app,
            Event::PlanApprovalAnswered {
                brigade_id: 1,
                result,
            },
        );
        let note = crit_view(&app).note.expect("the refusal is on the screen");
        assert!(
            note.contains("approved version 2 in crit") && note.contains(reason),
            "{note}"
        );
    }
}

#[test]
fn a_refusal_of_the_keys_own_approval_leaves_no_crit_note() {
    let (mut state, mut app) = crit_open();
    crit_send(
        &mut state,
        &mut app,
        Event::PlanApprovalAnswered {
            brigade_id: 1,
            result: Ok(PlanApprovalReport::Stale { latest: 3 }),
        },
    );
    assert_eq!(crit_view(&app).note, None);
}

#[test]
fn disbanding_or_a_plan_closed_by_another_process_stops_the_client() {
    let (mut state, mut app) = crit_open();
    press_o(&mut state, &mut app, &crit_config());
    let cmds = crit_send(
        &mut state,
        &mut app,
        Event::PlannerClosed {
            brigade_id: 1,
            result: Ok(None),
        },
    );
    assert_eq!(stops(&cmds), vec![(1, 3)], "closed by someone else");

    let (mut state, mut app) = crit_open();
    press_o(&mut state, &mut app, &crit_config());
    let cmds = crit_send(
        &mut state,
        &mut app,
        Event::Disbanded {
            brigade_id: 1,
            result: Ok((HashSet::new(), HashSet::new())),
        },
    );
    assert_eq!(stops(&cmds), vec![(1, 3)], "disbanded");
}

#[test]
fn the_screen_says_what_o_does_by_whether_it_shows_the_version_crit_is_open_on() {
    let text = |app: &App| -> String {
        crate::reading::reading_lines(app.reading().unwrap(), now(), 100)
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|(s, _)| s.as_str())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    // A client on version 1 of Plan 3 while the screen shows the draft, version 2:
    // `o` replaces that review with this one and adds a version.
    let (mut state, mut app) = crit_open();
    state.crit.start(1, 3, 1, true, now());
    crit_send(
        &mut state,
        &mut app,
        Event::Tick {
            relay: Vec::new(),
            brigades: Vec::new(),
        },
    );
    let other = text(&app);
    assert!(other.contains("crit is open on version 1"), "{other}");
    assert!(other.contains("This screen shows version 2"), "{other}");
    assert!(!other.contains("adds no version"), "{other}");
    // The same version of another Plan is no more the one that is open.
    let (mut state, mut app) = crit_open();
    state.crit.start(1, 9, 2, true, now());
    crit_send(
        &mut state,
        &mut app,
        Event::Tick {
            relay: Vec::new(),
            brigades: Vec::new(),
        },
    );
    assert!(text(&app).contains("This screen shows version 2"));
    // The version the screen shows: `o` only shows the review again.
    let (mut state, mut app) = crit_open();
    press_o(&mut state, &mut app, &crit_config());
    let same = text(&app);
    assert!(same.contains("adds no version"), "{same}");
    assert!(!same.contains("This screen shows"), "{same}");
}

#[test]
fn the_screen_draws_the_wait_and_the_note_only_when_crit_is_configured() {
    let text = |app: &App| -> String {
        crate::reading::reading_lines(app.reading().unwrap(), now(), 100)
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|(s, _)| s.as_str())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let (mut state, mut app) = crit_open();
    assert!(!text(&app).contains("crit is open"));
    press_o(&mut state, &mut app, &crit_config());
    let waiting = text(&app);
    assert!(waiting.contains("crit is open on version 2"), "{waiting}");
    assert!(waiting.contains("adds no version"), "{waiting}");
    crit_send(&mut state, &mut app, client_ended(1, Some(1), "Error: x\n"));
    let after = text(&app);
    assert!(!after.contains("crit is open"), "{after}");
    assert!(after.contains("crit: exited with code 1"), "{after}");
    // The same state under a config with no reviewer draws none of it.
    update(
        &mut state,
        &mut app,
        &BrigadeConfig::default(),
        Event::Tick {
            relay: Vec::new(),
            brigades: Vec::new(),
        },
        now(),
    );
    assert!(!text(&app).contains("crit:"));
}

// ---- the review follows the Planner's newer draft -------------------------------

/// A tick that reads the open Plan of brigade 1 as `glance(latest, pending)`.
fn plan_tick(
    state: &mut EmporiumState,
    app: &mut App,
    latest: i64,
    pending: bool,
    at: Instant,
) -> Vec<Cmd> {
    let mut brigade = facts(1, "dir", Some(1));
    brigade.plan = Some(glance(latest, pending));
    update(
        state,
        app,
        &crit_config(),
        Event::Tick {
            relay: Vec::new(),
            brigades: vec![brigade],
        },
        at,
    )
}

fn draft_read(generation: u64, version: i64) -> Event {
    Event::CritDraftRead {
        brigade_id: 1,
        generation,
        result: Ok(Some(crate::crit::CritDraft {
            number: 3,
            version,
            body: format!("the draft {version}"),
        })),
    }
}

/// What a tick asked for about crit: the reading screen's own re-read is not it.
fn crit_cmds(cmds: Vec<Cmd>) -> Vec<Cmd> {
    cmds.into_iter()
        .filter(|cmd| !matches!(cmd, Cmd::Store(StoreIntent::ReadBrigadeReading { .. })))
        .collect()
}

fn draft_reads(cmds: &[Cmd]) -> Vec<u64> {
    cmds.iter()
        .filter_map(|cmd| match cmd {
            Cmd::Store(StoreIntent::ReadCritDraft { generation, .. }) => Some(*generation),
            _ => None,
        })
        .collect()
}

fn follow_starts(cmds: &[Cmd]) -> Vec<(i64, i64, u64, bool)> {
    cmds.iter()
        .filter_map(|cmd| match cmd {
            Cmd::StartCrit {
                number,
                version,
                generation,
                no_open,
                ..
            } => Some((*number, *version, *generation, *no_open)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_newer_draft_is_followed_in_the_open_tab_with_no_key_and_no_stop() {
    let (mut state, mut app) = crit_listening();
    crit_send(&mut state, &mut app, comments_read(2, 1));
    let cmds = plan_tick(&mut state, &mut app, 3, true, now());
    assert_eq!(draft_reads(&cmds), vec![2], "{cmds:?}");
    assert!(follow_starts(&cmds).is_empty(), "the body is read first");
    // The same glance again, with the read out: nothing more is asked.
    let cmds = plan_tick(&mut state, &mut app, 3, true, now());
    assert!(draft_reads(&cmds).is_empty(), "{cmds:?}");
    let cmds = crit_send(&mut state, &mut app, draft_read(2, 3));
    assert_eq!(follow_starts(&cmds), vec![(3, 3, 3, true)], "{cmds:?}");
    assert_eq!(
        cmds.len(),
        1,
        "no stop comes first, nothing else is sent: {cmds:?}"
    );
    assert_eq!(crit_view(&app).waiting_on, Some(3));
    assert!(
        starts(&cmds)[0].3.contains("the draft 3"),
        "the body is the one read with the version"
    );
}

#[test]
fn a_newer_draft_waits_while_the_comments_of_a_rejection_are_being_read() {
    // Rejected again: the comments are read and sent before the round starts.
    let (mut state, mut app) = crit_listening();
    crit_send(&mut state, &mut app, comments_read(2, 1));
    crit_send(
        &mut state,
        &mut app,
        listened(2, Listened::Heard(Verdict::Rejected)),
    );
    let cmds = plan_tick(&mut state, &mut app, 3, true, now());
    assert!(draft_reads(&cmds).is_empty(), "{cmds:?}");
    let cmds = crit_send(&mut state, &mut app, comments_read(2, 2));
    assert!(
        matches!(
            cmds.as_slice(),
            [Cmd::Store(StoreIntent::SendPlanReview { .. })]
        ),
        "{cmds:?}"
    );
    let cmds = plan_tick(&mut state, &mut app, 3, true, now());
    assert_eq!(draft_reads(&cmds), vec![2], "{cmds:?}");
}

#[test]
fn an_answer_that_came_after_a_rejection_is_dropped() {
    let (mut state, mut app) = crit_listening();
    crit_send(&mut state, &mut app, comments_read(2, 1));
    let cmds = plan_tick(&mut state, &mut app, 3, true, now());
    assert_eq!(draft_reads(&cmds), vec![2]);
    crit_send(
        &mut state,
        &mut app,
        listened(2, Listened::Heard(Verdict::Rejected)),
    );
    let cmds = crit_send(&mut state, &mut app, draft_read(2, 3));
    assert!(cmds.is_empty(), "{cmds:?}");
    assert_eq!(crit_view(&app).waiting_on, Some(2));
}

#[test]
fn a_round_that_waits_for_its_finish_is_not_moved_and_the_screen_says_what_a_finish_does() {
    let (mut state, mut app) = crit_open();
    press_o(&mut state, &mut app, &crit_config());
    let cmds = crit_cmds(plan_tick(&mut state, &mut app, 3, true, now()));
    assert!(
        matches!(
            cmds.as_slice(),
            [Cmd::NoteCritSuperseded {
                brigade_id: 1,
                number: 3,
                shown: 2,
                draft: 3
            }]
        ),
        "{cmds:?}"
    );
    // Said once.
    let cmds = crit_cmds(plan_tick(&mut state, &mut app, 3, true, now()));
    assert!(cmds.is_empty(), "{cmds:?}");
    assert_eq!(crit_view(&app).newer_draft, Some(3));
    assert_eq!(crit_view(&app).waiting_on, Some(2));

    // A rejection: the comments are read, sent with a note that they are the
    // older version's, and the same tab moves on.
    let cmds = crit_send(
        &mut state,
        &mut app,
        client_ended(1, Some(0), "approved: false\n"),
    );
    assert_eq!(listens(&cmds), vec![(3, 2, 2)]);
    let cmds = crit_send(&mut state, &mut app, listened(2, Listened::Attached));
    assert!(matches!(cmds.as_slice(), [Cmd::ReadCritComments { .. }]));
    let cmds = crit_send(&mut state, &mut app, comments_read(2, 2));
    let [Cmd::Store(StoreIntent::SendPlanReview { body, .. })] = cmds.as_slice() else {
        panic!("{cmds:?}");
    };
    assert!(
        body.contains("written on version 2") && body.contains("newest draft is already version 3"),
        "{body}"
    );
    let cmds = plan_tick(&mut state, &mut app, 3, true, now());
    assert_eq!(draft_reads(&cmds), vec![2]);
    let cmds = crit_send(&mut state, &mut app, draft_read(2, 3));
    assert_eq!(follow_starts(&cmds), vec![(3, 3, 3, true)]);
    assert!(stops(&cmds).is_empty());
}

#[test]
fn the_reading_screen_says_what_crit_and_the_draft_are_and_what_a_finish_does() {
    let text = |app: &App| -> String {
        crate::reading::reading_lines(app.reading().unwrap(), now(), 160)
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|(s, _)| s.as_str())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    let (mut state, mut app) = crit_open();
    press_o(&mut state, &mut app, &crit_config());
    plan_tick(&mut state, &mut app, 3, true, now());
    let line = text(&app);
    assert!(
        line.contains("crit is version 2, the draft is version 3")
            && line.contains("moves crit to version 3 in the same tab")
            && line.contains("o then opens version 3 in a new tab"),
        "{line}"
    );
    // Once the round ends, the line is gone with the round.
    crit_send(&mut state, &mut app, client_ended(1, Some(1), "Error: x\n"));
    assert!(!text(&app).contains("the draft is version 3"));
}

#[test]
fn an_approval_of_the_round_that_a_newer_draft_overtook_is_refused_not_followed() {
    let (mut state, mut app) = crit_open();
    press_o(&mut state, &mut app, &crit_config());
    plan_tick(&mut state, &mut app, 3, true, now());
    let cmds = crit_send(
        &mut state,
        &mut app,
        client_ended(1, Some(0), "approved: true\n"),
    );
    assert_eq!(
        cmds,
        vec![Cmd::Store(StoreIntent::ApprovePlan {
            brigade_id: 1,
            number: 3,
            version: 2,
            approval: Approval::Crit,
        })],
        "for the version it showed: the store refuses it as stale"
    );
    assert!(follow_starts(&cmds).is_empty());
    let cmds = crit_send(
        &mut state,
        &mut app,
        Event::PlanApprovalAnswered {
            brigade_id: 1,
            result: Ok(PlanApprovalReport::Stale { latest: 3 }),
        },
    );
    assert!(follow_starts(&cmds).is_empty() && draft_reads(&cmds).is_empty());
    assert!(crit_view(&app).note.is_some());
}

#[test]
fn nothing_follows_where_crit_is_not_open() {
    // No review at all.
    let (mut state, mut app) = crit_open();
    let cmds = plan_tick(&mut state, &mut app, 3, true, now());
    assert!(draft_reads(&cmds).is_empty() && follow_starts(&cmds).is_empty());
    // A review that cannot be listened to: it ended when its comments were in.
    let (mut state, mut app) = crit_open();
    press_o(&mut state, &mut app, &crit_config());
    crit_send(
        &mut state,
        &mut app,
        client_ended(1, Some(0), "approved: false\n"),
    );
    crit_send(
        &mut state,
        &mut app,
        listened(2, Listened::CannotListen("api_version_2".to_string())),
    );
    crit_send(&mut state, &mut app, comments_read(2, 1));
    let cmds = plan_tick(&mut state, &mut app, 3, true, now());
    assert!(draft_reads(&cmds).is_empty() && follow_starts(&cmds).is_empty());
}

#[test]
fn an_approval_just_after_a_followed_round_started_is_not_taken() {
    let t = now();
    let (mut state, mut app) = crit_listening();
    crit_send(&mut state, &mut app, comments_read(2, 1));
    plan_tick(&mut state, &mut app, 3, true, t);
    let cmds = update(
        &mut state,
        &mut app,
        &crit_config(),
        draft_read(2, 3),
        t + Duration::from_secs(5),
    );
    assert_eq!(follow_starts(&cmds), vec![(3, 3, 3, true)]);
    let cmds = update(
        &mut state,
        &mut app,
        &crit_config(),
        client_ended(3, Some(0), "approved: true\n"),
        t + Duration::from_secs(5) + Duration::from_millis(900),
    );
    assert!(
        !cmds
            .iter()
            .any(|cmd| matches!(cmd, Cmd::Store(StoreIntent::ApprovePlan { .. }))),
        "{cmds:?}"
    );
    assert_eq!(stop_reasons(&cmds), vec!["client_ended"]);
    assert!(
        state
            .displayed_status()
            .is_some_and(|status| status.contains("nothing was approved"))
    );
}
