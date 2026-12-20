//! A new agy conversation: the pane is started under a placeholder key and is
//! moved onto the conversation it made once [`crate::agy_bind`] finds it
//! ([`Event::AgyIndexRead`], or the pane's own prompt or done report decided on
//! the last read). The rule itself is tested where it is
//! ([`crate::agy_bind`]); this is what the engine does with it: when a pane starts
//! waiting, when it is fixed, which key it ends under, and what it leaves behind.

use std::path::Path;
use std::time::Instant;

use crate::agy_bind::AgySeen;
use crate::app::App;
use crate::config::BrigadeConfig;
use crate::model::AgentKind;
use crate::screen::Screen;

use super::*;

const WORKING: &[u8] = b"\x1b]7501;state=working:app=antigravity\x07";
const IDLE: &[u8] = b"\x1b]7501;state=idle:app=antigravity\x07";
const DONE: &[u8] = b"\x1b]7501;state=done:app=antigravity\x07";
/// What agy 1.5.28 on macOS says at every start, 0.13 to 0.47 s after launch, with
/// `IDLE` after it (usually 50 ms later, twice 1.5 and 2.5 s) and no prompt taken.
const BLOCKED_AUTH: &[u8] = b"\x1b]7501;state=blocked:app=antigravity:kind=auth\x07";
const BLOCKED_PERMISSION: &[u8] = b"\x1b]7501;state=blocked:app=antigravity:kind=permission\x07";
const BLOCKED_QUESTION: &[u8] = b"\x1b]7501;state=blocked:app=antigravity:kind=question\x07";

#[allow(clippy::disallowed_methods)]
fn now() -> Instant {
    Instant::now()
}

fn feed(state: &mut EmporiumState, app: &mut App, event: Event, at: Instant) -> Vec<Cmd> {
    update(state, app, &BrigadeConfig::default(), event, at)
}

/// What the `n` flow leaves behind for a new pane of `agent` in `folder`, and the
/// spawn being reported.
fn new_pane(
    state: &mut EmporiumState,
    app: &mut App,
    agent: AgentKind,
    folder: &str,
    at: Instant,
) -> SessionKey {
    let pane = state.mint_plain_key(Path::new(folder));
    state.pending_opens.insert(pane.clone(), PendingOpen::Solo);
    feed(
        state,
        app,
        Event::Spawned {
            key: pane.clone(),
            agent: Some(agent),
        },
        at,
    );
    assert!(state.screens.contains_key(&pane));
    pane
}

fn said(
    state: &mut EmporiumState,
    app: &mut App,
    pane: &SessionKey,
    bytes: &[u8],
    at: Instant,
) -> Vec<Cmd> {
    feed(
        state,
        app,
        Event::PtyOutput {
            key: pane.clone(),
            chunk: bytes.to_vec(),
        },
        at,
    )
}

fn seen(id: &str, open: bool, panes: &[&SessionKey]) -> AgySeen {
    AgySeen {
        id: id.to_string(),
        open,
        panes: panes.iter().map(|pane| (*pane).clone()).collect(),
    }
}

/// A read whose index holds exactly the rows sent.
fn read(
    state: &mut EmporiumState,
    app: &mut App,
    panes: &[&SessionKey],
    rows: Vec<AgySeen>,
    at: Instant,
) -> Vec<Cmd> {
    let ids = rows.iter().map(|row| row.id.clone()).collect();
    read_ids(state, app, panes, rows, ids, at)
}

/// A read whose index also holds `ids` that lie in no waiting pane's folder.
fn read_ids(
    state: &mut EmporiumState,
    app: &mut App,
    panes: &[&SessionKey],
    rows: Vec<AgySeen>,
    ids: Vec<String>,
    at: Instant,
) -> Vec<Cmd> {
    feed(
        state,
        app,
        Event::AgyIndexRead {
            panes: panes.iter().map(|pane| (*pane).clone()).collect(),
            rows,
            ids,
        },
        at,
    )
}

fn unreadable(state: &mut EmporiumState, app: &mut App, panes: &[&SessionKey], at: Instant) {
    feed(
        state,
        app,
        Event::AgyIndexUnreadable {
            panes: panes.iter().map(|pane| (*pane).clone()).collect(),
            failure: None,
        },
        at,
    );
}

/// The operator types a key into `pane`.
fn typed(state: &mut EmporiumState, pane: &SessionKey, at: Instant) {
    state.last_given_input.insert(pane.clone(), at);
}

/// The operator presses `code` with the keys on `pane`, through the engine.
fn pressed(
    state: &mut EmporiumState,
    app: &mut App,
    pane: &SessionKey,
    code: KeyCode,
    at: Instant,
) {
    state.stage = Stage::Solo(pane.clone());
    state.focus = Focus::Pane;
    let key = KeyEvent::new(code, Modifiers::NONE);
    let cmds = feed(state, app, Event::Input(InputEvent::Key(key)), at);
    assert!(
        cmds.iter()
            .any(|cmd| matches!(cmd, Cmd::WritePty { key, .. } if key == pane)),
        "{cmds:?}"
    );
}

fn rekeys(cmds: &[Cmd]) -> Vec<(String, String)> {
    cmds.iter()
        .filter_map(|cmd| match cmd {
            Cmd::RekeyPty { from, to } => {
                Some((from.as_str().to_string(), to.as_str().to_string()))
            }
            _ => None,
        })
        .collect()
}

fn fixture() -> (EmporiumState, App, Instant) {
    let mut state = EmporiumState::new(PrefixKey::default());
    let mut app = App::new(Vec::new());
    let at = now();
    feed(
        &mut state,
        &mut app,
        Event::Resized {
            width: 120,
            height: 40,
        },
        at,
    );
    (state, app, at)
}

#[test]
fn a_new_agy_pane_ends_under_the_conversation_it_made_by_the_move_a_codex_session_makes() {
    let (mut state, mut app, at) = fixture();
    let pane = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/a", at);
    // The index before the prompt has an older conversation, which is not its own.
    read(
        &mut state,
        &mut app,
        &[&pane],
        vec![seen("older", false, &[&pane])],
        at,
    );
    said(&mut state, &mut app, &pane, IDLE, at);
    said(&mut state, &mut app, &pane, WORKING, at);

    let cmds = read(
        &mut state,
        &mut app,
        &[&pane],
        vec![seen("older", false, &[&pane]), seen("made", true, &[&pane])],
        at,
    );
    assert_eq!(
        rekeys(&cmds),
        [(pane.as_str().to_string(), "made".to_string())]
    );
    let made = SessionKey::from_id("made");
    assert!(state.screens.contains_key(&made));
    assert!(!state.screens.contains_key(&pane));
    assert_eq!(state.launch_agents.get(&made), Some(&AgentKind::Agy));
    assert!(state.agy_binders.is_empty());
    assert!(
        matches!(&state.stage, Stage::Solo(key) if *key == made),
        "{:?}",
        state.stage
    );
}

#[test]
fn nothing_is_bound_while_the_pane_has_only_said_it_is_idle() {
    let (mut state, mut app, at) = fixture();
    let pane = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/a", at);
    read(&mut state, &mut app, &[&pane], Vec::new(), at);
    said(&mut state, &mut app, &pane, IDLE, at);
    let cmds = read(
        &mut state,
        &mut app,
        &[&pane],
        vec![seen("made", true, &[&pane])],
        at,
    );
    assert!(rekeys(&cmds).is_empty());
    assert!(state.screens.contains_key(&pane));
}

#[test]
fn a_row_first_seen_before_the_prompt_is_never_taken_for_its_conversation() {
    let (mut state, mut app, at) = fixture();
    let pane = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/a", at);
    // Read just before the report reaches the core: the row is already there.
    read(
        &mut state,
        &mut app,
        &[&pane],
        vec![seen("made", true, &[&pane])],
        at,
    );
    said(&mut state, &mut app, &pane, WORKING, at);
    let cmds = read(
        &mut state,
        &mut app,
        &[&pane],
        vec![seen("made", true, &[&pane])],
        at,
    );
    assert!(rekeys(&cmds).is_empty());
    assert!(
        state.screens.contains_key(&pane),
        "it keeps its placeholder"
    );
}

#[test]
fn a_pane_that_took_its_prompt_before_any_read_binds_nothing() {
    let (mut state, mut app, at) = fixture();
    let pane = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/a", at);
    said(&mut state, &mut app, &pane, WORKING, at);
    let cmds = read(
        &mut state,
        &mut app,
        &[&pane],
        vec![seen("made", true, &[&pane])],
        at,
    );
    assert!(rekeys(&cmds).is_empty());
}

#[test]
fn two_panes_that_took_prompts_in_one_folder_bind_nothing() {
    let (mut state, mut app, at) = fixture();
    let first = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/a", at);
    let second = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/a", at);
    read(&mut state, &mut app, &[&first, &second], Vec::new(), at);
    said(&mut state, &mut app, &first, WORKING, at);
    said(&mut state, &mut app, &second, WORKING, at);
    let cmds = read(
        &mut state,
        &mut app,
        &[&first, &second],
        vec![seen("one", true, &[&first, &second])],
        at,
    );
    assert!(rekeys(&cmds).is_empty());
    let cmds = read(
        &mut state,
        &mut app,
        &[&first, &second],
        vec![
            seen("one", true, &[&first, &second]),
            seen("two", true, &[&first, &second]),
        ],
        at,
    );
    assert!(rekeys(&cmds).is_empty());
    assert!(state.screens.contains_key(&first) && state.screens.contains_key(&second));
}

#[test]
fn a_row_another_pane_already_hosts_is_not_taken() {
    let (mut state, mut app, at) = fixture();
    let pane = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/a", at);
    read(&mut state, &mut app, &[&pane], Vec::new(), at);
    said(&mut state, &mut app, &pane, WORKING, at);
    // A resumed pane of that conversation, hosted under its id.
    state
        .screens
        .insert(SessionKey::from_id("made"), Screen::new(6, 20));
    let cmds = read(
        &mut state,
        &mut app,
        &[&pane],
        vec![seen("made", true, &[&pane])],
        at,
    );
    assert!(rekeys(&cmds).is_empty());
}

#[test]
fn a_row_that_is_not_open_waits_until_it_is() {
    let (mut state, mut app, at) = fixture();
    let pane = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/a", at);
    read(&mut state, &mut app, &[&pane], Vec::new(), at);
    said(&mut state, &mut app, &pane, WORKING, at);
    let cmds = read(
        &mut state,
        &mut app,
        &[&pane],
        vec![seen("made", false, &[&pane])],
        at,
    );
    assert!(rekeys(&cmds).is_empty());
    let cmds = read(
        &mut state,
        &mut app,
        &[&pane],
        vec![seen("made", true, &[&pane])],
        at,
    );
    assert_eq!(rekeys(&cmds).len(), 1);
}

#[test]
fn the_panes_in_different_folders_are_bound_each_to_its_own() {
    let (mut state, mut app, at) = fixture();
    let a = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/a", at);
    let b = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/b", at);
    read(&mut state, &mut app, &[&a, &b], Vec::new(), at);
    said(&mut state, &mut app, &a, WORKING, at);
    said(&mut state, &mut app, &b, WORKING, at);
    let cmds = read(
        &mut state,
        &mut app,
        &[&a, &b],
        vec![seen("in-a", true, &[&a]), seen("in-b", true, &[&b])],
        at,
    );
    let mut moved = rekeys(&cmds);
    moved.sort();
    let mut expected = [
        (a.as_str().to_string(), "in-a".to_string()),
        (b.as_str().to_string(), "in-b".to_string()),
    ];
    expected.sort();
    assert_eq!(moved, expected);
}

#[test]
fn only_a_new_agy_pane_waits_to_be_found() {
    let (mut state, mut app, at) = fixture();
    // Another product under a placeholder, and an agy resume under its own id.
    new_pane(&mut state, &mut app, AgentKind::Codex, "/work/a", at);
    new_pane(&mut state, &mut app, AgentKind::ClaudeCode, "/work/b", at);
    feed(
        &mut state,
        &mut app,
        Event::Spawned {
            key: SessionKey::from_id("conv-1"),
            agent: Some(AgentKind::Agy),
        },
        at,
    );
    assert!(state.agy_binders.is_empty());
    new_pane(&mut state, &mut app, AgentKind::Agy, "/work/c", at);
    assert_eq!(state.agy_binders.len(), 1);
}

#[test]
fn the_shell_is_told_to_ask_for_presence_only_of_rows_the_pane_has_not_seen() {
    let (mut state, mut app, at) = fixture();
    let pane = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/a", at);
    assert!(
        !state.agy_wants_presence(&pane, "new"),
        "nothing can bind yet"
    );
    read(
        &mut state,
        &mut app,
        &[&pane],
        vec![seen("old", false, &[&pane])],
        at,
    );
    assert!(
        !state.agy_wants_presence(&pane, "new"),
        "still before the prompt"
    );
    said(&mut state, &mut app, &pane, WORKING, at);
    assert!(state.agy_wants_presence(&pane, "new"));
    assert!(
        !state.agy_wants_presence(&pane, "old"),
        "seen before the prompt"
    );
    assert!(!state.agy_wants_presence(&SessionKey::from_id("elsewhere"), "new"));
}

#[test]
fn a_pane_that_is_gone_stops_waiting() {
    let (mut state, mut app, at) = fixture();
    let pane = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/a", at);
    assert_eq!(state.agy_binders.len(), 1);
    feed(
        &mut state,
        &mut app,
        Event::PtyExited {
            key: pane.clone(),
            reason: Some(crate::model::PtyExitReason::Code(0)),
        },
        at,
    );
    assert!(state.agy_binders.is_empty());
    // A read that still names it does nothing.
    let cmds = read(&mut state, &mut app, &[&pane], Vec::new(), at);
    assert!(cmds.is_empty());
}

#[test]
fn the_auth_agy_reports_at_every_start_on_macos_does_not_fix_the_pane() {
    let (mut state, mut app, at) = fixture();
    let pane = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/a", at);
    read(&mut state, &mut app, &[&pane], Vec::new(), at);
    said(&mut state, &mut app, &pane, BLOCKED_AUTH, at);
    said(&mut state, &mut app, &pane, IDLE, at);
    assert!(!state.agy_binders[&pane].is_fixed());
    // Another agy's conversation that opens in the folder before the operator has
    // typed is still collected into `known`, and is never this pane's.
    read(
        &mut state,
        &mut app,
        &[&pane],
        vec![seen("other", true, &[&pane])],
        at,
    );
    // The first prompt fixes it, and its own row, made after it, is taken.
    said(&mut state, &mut app, &pane, WORKING, at);
    assert!(state.agy_binders[&pane].is_fixed());
    let cmds = read(
        &mut state,
        &mut app,
        &[&pane],
        vec![seen("other", true, &[&pane]), seen("made", true, &[&pane])],
        at,
    );
    assert_eq!(rekeys(&cmds).len(), 1);
    assert_eq!(rekeys(&cmds)[0].1, "made");
}

#[test]
fn a_permission_or_a_question_asked_of_a_turn_still_fixes_the_pane() {
    for report in [BLOCKED_PERMISSION, BLOCKED_QUESTION] {
        let (mut state, mut app, at) = fixture();
        let pane = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/a", at);
        read(&mut state, &mut app, &[&pane], Vec::new(), at);
        said(&mut state, &mut app, &pane, report, at);
        assert!(state.agy_binders[&pane].is_fixed());
    }
}

#[test]
fn a_prompt_report_that_is_followed_by_idle_in_the_same_chunk_still_fixes_the_pane() {
    let (mut state, mut app, at) = fixture();
    let pane = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/a", at);
    read(&mut state, &mut app, &[&pane], Vec::new(), at);
    let one_chunk = [WORKING, IDLE].concat();
    said(&mut state, &mut app, &pane, &one_chunk, at);
    assert_eq!(
        state.screens[&pane].reported_state(),
        Some(crate::program_state::ReportedState::Idle),
        "what the pane shows is the last report"
    );
    assert!(state.agy_binders[&pane].is_fixed());
    let cmds = read(
        &mut state,
        &mut app,
        &[&pane],
        vec![seen("made", true, &[&pane])],
        at,
    );
    assert_eq!(rekeys(&cmds).len(), 1);
}

#[test]
fn a_conversation_seen_in_another_folder_before_the_prompt_is_not_taken_when_it_moves_here() {
    let (mut state, mut app, at) = fixture();
    let pane = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/a", at);
    // `x` is in the index but in no waiting pane's folder: the shell sends its id
    // and no row.
    read_ids(
        &mut state,
        &mut app,
        &[&pane],
        Vec::new(),
        vec!["x".to_string()],
        at,
    );
    said(&mut state, &mut app, &pane, WORKING, at);
    // Its workspace is now this folder, and some agy holds it open.
    let cmds = read(
        &mut state,
        &mut app,
        &[&pane],
        vec![seen("x", true, &[&pane])],
        at,
    );
    assert!(rekeys(&cmds).is_empty());
    assert!(state.screens.contains_key(&pane));
}

#[test]
fn an_index_that_could_not_be_read_before_the_prompt_leaves_the_pane_unbound() {
    let (mut state, mut app, at) = fixture();
    let pane = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/a", at);
    read(&mut state, &mut app, &[&pane], Vec::new(), at);
    // Another agy makes `x` here while the index cannot be read.
    unreadable(&mut state, &mut app, &[&pane], at);
    said(&mut state, &mut app, &pane, WORKING, at);
    for _ in 0..2 {
        let cmds = read(
            &mut state,
            &mut app,
            &[&pane],
            vec![seen("x", true, &[&pane])],
            at,
        );
        assert!(rekeys(&cmds).is_empty());
    }
    assert!(state.screens.contains_key(&pane));
    assert!(!state.agy_wants_presence(&pane, "x"));
}

#[test]
fn an_index_that_could_not_be_read_once_and_was_read_before_the_prompt_binds() {
    // What a new world's first agy did on a runner: the index read as absent, then
    // failed once, then was read, before the operator's first prompt.
    let (mut state, mut app, at) = fixture();
    let pane = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/a", at);
    read(&mut state, &mut app, &[&pane], Vec::new(), at);
    unreadable(&mut state, &mut app, &[&pane], at);
    read(&mut state, &mut app, &[&pane], Vec::new(), at);
    pressed(&mut state, &mut app, &pane, KeyCode::Enter, at);
    said(&mut state, &mut app, &pane, WORKING, at);
    let cmds = read(
        &mut state,
        &mut app,
        &[&pane],
        vec![seen("made", true, &[&pane])],
        at,
    );
    assert_eq!(
        rekeys(&cmds),
        [(pane.as_str().to_string(), "made".to_string())]
    );
}

#[test]
fn an_index_that_could_not_be_read_after_the_prompt_changes_nothing() {
    let (mut state, mut app, at) = fixture();
    let pane = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/a", at);
    read(&mut state, &mut app, &[&pane], Vec::new(), at);
    said(&mut state, &mut app, &pane, WORKING, at);
    unreadable(&mut state, &mut app, &[&pane], at);
    let cmds = read(
        &mut state,
        &mut app,
        &[&pane],
        vec![seen("made", true, &[&pane])],
        at,
    );
    assert_eq!(rekeys(&cmds).len(), 1);
}

#[test]
fn a_pane_the_operator_typed_into_keeps_the_one_beside_it_from_taking_its_row() {
    let (mut state, mut app, at) = fixture();
    let a = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/a", at);
    let b = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/a", at);
    read(&mut state, &mut app, &[&a, &b], Vec::new(), at);
    typed(&mut state, &a, at);
    typed(&mut state, &b, at);
    // A's prompt is processed, its own row is not in the index yet. B's row is,
    // and B's prompt has not been processed.
    said(&mut state, &mut app, &a, WORKING, at);
    let b_row = vec![seen("b-made", true, &[&a, &b])];
    let cmds = read(&mut state, &mut app, &[&a, &b], b_row, at);
    assert!(rekeys(&cmds).is_empty(), "A must not take B's row");
    // B's prompt is processed: B is fixed on a known set that did not hold the
    // row, and nothing says whose it is. Neither binds.
    said(&mut state, &mut app, &b, WORKING, at);
    let both = vec![
        seen("b-made", true, &[&a, &b]),
        seen("a-made", true, &[&a, &b]),
    ];
    let cmds = read(&mut state, &mut app, &[&a, &b], both, at);
    assert!(rekeys(&cmds).is_empty());
    assert!(state.screens.contains_key(&a) && state.screens.contains_key(&b));
}

#[test]
fn a_pane_nobody_typed_into_does_not_keep_the_one_beside_it_from_its_row() {
    let (mut state, mut app, at) = fixture();
    let a = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/a", at);
    let b = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/a", at);
    read(&mut state, &mut app, &[&a, &b], Vec::new(), at);
    typed(&mut state, &a, at);
    said(&mut state, &mut app, &a, WORKING, at);
    let cmds = read(
        &mut state,
        &mut app,
        &[&a, &b],
        vec![seen("made", true, &[&a, &b])],
        at,
    );
    assert_eq!(rekeys(&cmds).len(), 1);
}

#[test]
fn a_conversation_renamed_first_whose_row_reads_open_only_after_its_done_is_bound_by_that_read() {
    let (mut state, mut app, at) = fixture();
    let pane = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/a", at);
    let older = || seen("older", false, &[&pane]);
    read(&mut state, &mut app, &[&pane], vec![older()], at);
    // `/rename` sent: agy writes the conversation's row at once, with no step.
    pressed(&mut state, &mut app, &pane, KeyCode::Char('/'), at);
    pressed(&mut state, &mut app, &pane, KeyCode::Enter, at);
    let renamed = vec![older(), seen("mine", false, &[&pane])];
    read(&mut state, &mut app, &[&pane], renamed, at);
    pressed(&mut state, &mut app, &pane, KeyCode::Enter, at);
    said(&mut state, &mut app, &pane, WORKING, at);
    let cmds = said(&mut state, &mut app, &pane, DONE, at);
    assert!(rekeys(&cmds).is_empty(), "the row does not read open yet");
    let open = vec![older(), seen("mine", true, &[&pane])];
    let cmds = read(&mut state, &mut app, &[&pane], open, at);
    assert_eq!(
        rekeys(&cmds),
        [(pane.as_str().to_string(), "mine".to_string())]
    );
}

// The shell sends a read only when it differs from the one before (`agy_watch`).
// A read that finds the row open while the turn runs is the last one: the turn's
// end changes nothing in the index, so no read follows the done.
#[test]
fn a_conversation_renamed_first_is_bound_by_its_done_with_no_read_after_it() {
    let (mut state, mut app, at) = fixture();
    let pane = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/a", at);
    let older = || seen("older", false, &[&pane]);
    read(&mut state, &mut app, &[&pane], vec![older()], at);
    pressed(&mut state, &mut app, &pane, KeyCode::Char('/'), at);
    pressed(&mut state, &mut app, &pane, KeyCode::Enter, at);
    read(
        &mut state,
        &mut app,
        &[&pane],
        vec![older(), seen("mine", false, &[&pane])],
        at,
    );
    pressed(&mut state, &mut app, &pane, KeyCode::Enter, at);
    said(&mut state, &mut app, &pane, WORKING, at);
    let cmds = read(
        &mut state,
        &mut app,
        &[&pane],
        vec![older(), seen("mine", true, &[&pane])],
        at,
    );
    assert!(rekeys(&cmds).is_empty(), "the turn has not reported done");
    let cmds = said(&mut state, &mut app, &pane, DONE, at);
    assert_eq!(
        rekeys(&cmds),
        [(pane.as_str().to_string(), "mine".to_string())]
    );
}

// The same for a pane beside it: once its prompt is taken, a row it saw before
// sending its line is not its own, and nothing in the index changes when that
// becomes so.
#[test]
fn a_neighbour_taking_its_prompt_frees_the_row_beside_it_with_no_read_after_it() {
    let (mut state, mut app, at) = fixture();
    let a = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/a", at);
    let b = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/a", at);
    read(&mut state, &mut app, &[&a, &b], Vec::new(), at);
    typed(&mut state, &a, at);
    typed(&mut state, &b, at);
    said(&mut state, &mut app, &a, WORKING, at);
    let cmds = read(
        &mut state,
        &mut app,
        &[&a, &b],
        vec![seen("a-made", true, &[&a, &b])],
        at,
    );
    assert!(
        rekeys(&cmds).is_empty(),
        "B, typed into, could have made it"
    );
    pressed(&mut state, &mut app, &b, KeyCode::Enter, at);
    let cmds = said(&mut state, &mut app, &b, WORKING, at);
    assert_eq!(
        rekeys(&cmds),
        [(a.as_str().to_string(), "a-made".to_string())]
    );
}

// What the index holds is not known after a read that failed: a done then waits
// for the next read, which the shell sends since it differs from the failure.
#[test]
fn a_done_after_an_index_that_could_not_be_read_waits_for_the_next_read() {
    let (mut state, mut app, at) = fixture();
    let pane = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/a", at);
    read(&mut state, &mut app, &[&pane], Vec::new(), at);
    pressed(&mut state, &mut app, &pane, KeyCode::Enter, at);
    read(
        &mut state,
        &mut app,
        &[&pane],
        vec![seen("mine", false, &[&pane])],
        at,
    );
    said(&mut state, &mut app, &pane, WORKING, at);
    let open = || vec![seen("mine", true, &[&pane])];
    read(&mut state, &mut app, &[&pane], open(), at);
    unreadable(&mut state, &mut app, &[&pane], at);
    let cmds = said(&mut state, &mut app, &pane, DONE, at);
    assert!(rekeys(&cmds).is_empty(), "{cmds:?}");
    let cmds = read(&mut state, &mut app, &[&pane], open(), at);
    assert_eq!(
        rekeys(&cmds),
        [(pane.as_str().to_string(), "mine".to_string())]
    );
}

#[test]
fn keys_that_send_no_line_leave_a_row_seen_before_the_prompt_untaken() {
    let (mut state, mut app, at) = fixture();
    let pane = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/a", at);
    read(&mut state, &mut app, &[&pane], Vec::new(), at);
    pressed(&mut state, &mut app, &pane, KeyCode::Char('/'), at);
    read(
        &mut state,
        &mut app,
        &[&pane],
        vec![seen("made", false, &[&pane])],
        at,
    );
    said(&mut state, &mut app, &pane, WORKING, at);
    said(&mut state, &mut app, &pane, DONE, at);
    let cmds = read(
        &mut state,
        &mut app,
        &[&pane],
        vec![seen("made", true, &[&pane])],
        at,
    );
    assert!(rekeys(&cmds).is_empty());
}

#[test]
fn a_paste_counts_as_a_sent_line() {
    let (mut state, mut app, at) = fixture();
    let pane = new_pane(&mut state, &mut app, AgentKind::Agy, "/work/a", at);
    read(&mut state, &mut app, &[&pane], Vec::new(), at);
    state.stage = Stage::Solo(pane.clone());
    state.focus = Focus::Pane;
    feed(
        &mut state,
        &mut app,
        Event::Input(InputEvent::Paste("/rename mine\n".to_string())),
        at,
    );
    read(
        &mut state,
        &mut app,
        &[&pane],
        vec![seen("mine", false, &[&pane])],
        at,
    );
    said(&mut state, &mut app, &pane, DONE, at);
    let cmds = read(
        &mut state,
        &mut app,
        &[&pane],
        vec![seen("mine", true, &[&pane])],
        at,
    );
    assert_eq!(rekeys(&cmds).len(), 1);
}
