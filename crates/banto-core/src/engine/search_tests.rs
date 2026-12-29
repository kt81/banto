//! The list's search (`/`) as the engine drives it: what each key does in the
//! box, how a search ends, and where the keys go afterwards. Driven through real
//! `Event`s, as `reading_tests` is.

use std::time::{Duration, Instant};

use crate::app::App;
use crate::config::BrigadeConfig;
use crate::input::{KeyCode, KeyEvent, Modifiers, MouseButton, MouseEvent, MouseEventKind};
use crate::model::{Activity, AgentKind, SessionRow};
use crate::screen::Screen;

use super::*;

fn row(id: &str, title: &str) -> SessionRow {
    SessionRow {
        id: id.to_string(),
        agent: AgentKind::ClaudeCode,
        title: Some(title.to_string()),
        cwd: None,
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

/// The list focused on an empty stage, with the first row selected.
struct Rig {
    state: EmporiumState,
    app: App,
    at: Instant,
}

impl Rig {
    fn with(prefix: PrefixKey, rows: Vec<SessionRow>) -> Self {
        let mut state = EmporiumState::new(prefix);
        state.size = (100, 30);
        state.focus = Focus::Sidebar;
        let mut app = App::new(rows);
        app.set_viewport_height(20);
        Self {
            state,
            app,
            at: now(),
        }
    }

    fn new() -> Self {
        Self::with(
            PrefixKey::default(),
            vec![
                row("a", "alpha"),
                row("b", "beta"),
                row("g", "gamma"),
                row("d", "delta"),
            ],
        )
    }

    fn send(&mut self, event: Event) -> Vec<Cmd> {
        self.at += Duration::from_secs(1);
        update(
            &mut self.state,
            &mut self.app,
            &BrigadeConfig::default(),
            event,
            self.at,
        )
    }

    fn press_with(&mut self, code: KeyCode, mods: Modifiers) -> Vec<Cmd> {
        self.send(Event::Input(InputEvent::Key(KeyEvent::new(code, mods))))
    }

    fn press(&mut self, code: KeyCode) -> Vec<Cmd> {
        self.press_with(code, Modifiers::NONE)
    }

    fn type_text(&mut self, text: &str) -> Vec<Cmd> {
        text.chars()
            .flat_map(|c| self.press(KeyCode::Char(c)))
            .collect()
    }

    fn selected(&self) -> Option<&str> {
        self.app.selected_row().map(|row| row.id.as_str())
    }

    /// The box is gone and nothing is filtered.
    #[track_caller]
    fn assert_search_over(&self) {
        assert!(!self.app.is_searching(), "the box is closed");
        assert_eq!(self.app.query(), "");
        assert_eq!(
            self.app.filtered_len(),
            self.app.total_len(),
            "no filter left"
        );
    }

    /// A pane for a session nobody searches for, with the focus still on the list.
    fn staged_pane(&mut self) -> SessionKey {
        let key = SessionKey::from_id("p");
        self.state.screens.insert(key.clone(), Screen::new(24, 80));
        self.state.stage = Stage::Solo(key.clone());
        key
    }

    /// The shell's answers to an open of `id`, which is in no brigade.
    fn answer_the_open(&mut self, id: &str) {
        let cmds = self.send(Event::MembershipResolved {
            session_id: id.to_string(),
            membership: None,
            members: None,
            worker_rows: Vec::new(),
            layout: None,
            names: Vec::new(),
        });
        let key = SessionKey::from_id(id);
        assert!(
            cmds.iter()
                .any(|cmd| matches!(cmd, Cmd::OpenEmbedded { key: opened, .. } if *opened == key)),
            "{cmds:?}"
        );
        self.send(Event::Spawned {
            key,
            agent: Some(AgentKind::ClaudeCode),
        });
    }

    /// A left press on the list's first line.
    fn click_first_line(&mut self) -> Vec<Cmd> {
        let geometry = self.state.geometry(Rect::new(0, 0, 100, 30));
        let sidebar = geometry.areas.sidebar;
        self.send(Event::Input(InputEvent::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: sidebar.x + 2,
            row: sidebar.y + 1,
        })))
    }
}

fn resolves(cmds: &[Cmd]) -> Vec<&str> {
    cmds.iter()
        .filter_map(|cmd| match cmd {
            Cmd::Store(StoreIntent::ResolveMembership { session_id }) => Some(session_id.as_str()),
            _ => None,
        })
        .collect()
}

fn written(cmds: &[Cmd]) -> Vec<(&SessionKey, &[u8])> {
    cmds.iter()
        .filter_map(|cmd| match cmd {
            Cmd::WritePty { key, bytes } => Some((key, bytes.as_slice())),
            _ => None,
        })
        .collect()
}

#[test]
fn slash_opens_an_empty_box_that_filters_nothing_and_moves_nothing() {
    let mut rig = Rig::new();
    rig.press(KeyCode::Down);
    rig.press(KeyCode::Char('/'));
    assert!(rig.app.is_searching());
    assert_eq!(rig.app.query(), "");
    assert_eq!(rig.app.filtered_len(), 4);
    assert_eq!(rig.selected(), Some("b"));
}

#[test]
fn the_box_edits_its_query_and_each_edit_selects_the_best_hit() {
    let mut rig = Rig::new();
    rig.press(KeyCode::Char('/'));
    rig.type_text("gmma");
    assert_eq!(rig.selected(), Some("g"));
    rig.press(KeyCode::Home);
    rig.press(KeyCode::Right);
    rig.press(KeyCode::Char('a'));
    assert_eq!(rig.app.query(), "gamma");
    rig.press(KeyCode::Delete);
    assert_eq!(rig.app.query(), "gama");
    rig.press(KeyCode::End);
    rig.press(KeyCode::Left);
    rig.press(KeyCode::Backspace);
    assert_eq!(rig.app.query(), "gaa");
    assert_eq!(rig.selected(), Some("g"));
}

#[test]
fn the_arrows_and_pages_move_among_the_hits_with_the_box_open() {
    let mut rig = Rig::new();
    rig.press(KeyCode::Char('/'));
    rig.type_text("ta");
    let first = rig.selected().map(str::to_string);
    assert_eq!(rig.app.filtered_len(), 2, "beta and delta");
    for (code, back) in [
        (KeyCode::Down, KeyCode::Up),
        (KeyCode::PageDown, KeyCode::PageUp),
    ] {
        rig.press(code);
        assert_ne!(rig.selected().map(str::to_string), first, "{code:?}");
        rig.press(back);
        assert_eq!(rig.selected().map(str::to_string), first, "{back:?}");
    }
    assert!(rig.app.is_searching());
    assert_eq!(rig.app.query(), "ta");
}

#[test]
fn a_chord_is_not_typed_into_the_box_and_altgr_is() {
    let mut rig = Rig::new();
    rig.press(KeyCode::Char('/'));
    rig.press_with(KeyCode::Char('u'), Modifiers::CONTROL);
    rig.press_with(KeyCode::Char('u'), Modifiers::ALT);
    assert_eq!(rig.app.query(), "");
    let altgr = Modifiers {
        ctrl: true,
        alt: true,
        shift: false,
    };
    rig.press_with(KeyCode::Char('@'), altgr);
    assert_eq!(rig.app.query(), "@");
}

#[test]
fn enter_opens_the_hit_at_once_and_ends_the_search() {
    let mut rig = Rig::new();
    rig.press(KeyCode::Char('/'));
    rig.type_text("gam");
    let cmds = rig.press(KeyCode::Enter);
    assert_eq!(resolves(&cmds), ["g"]);
    rig.assert_search_over();
    assert_eq!(rig.selected(), Some("g"));
}

#[test]
fn a_refused_open_does_not_bring_the_box_back() {
    let mut rig = Rig::new();
    rig.press(KeyCode::Char('/'));
    rig.type_text("gam");
    rig.press(KeyCode::Enter);
    // Before the answer: the pane taking the focus would close the box anyway.
    rig.assert_search_over();
    rig.answer_the_open("g");
    rig.send(Event::SpawnFailed {
        key: SessionKey::from_id("g"),
        error: "refused".to_string(),
        refusal: SpawnRefusal::default(),
        os_error: None,
    });
    rig.assert_search_over();
}

#[test]
fn enter_with_no_hit_does_nothing_and_the_box_stays() {
    let mut rig = Rig::new();
    rig.press(KeyCode::Char('/'));
    rig.type_text("zzz");
    let cmds = rig.press(KeyCode::Enter);
    assert!(resolves(&cmds).is_empty(), "{cmds:?}");
    assert!(rig.app.is_searching());
    assert_eq!(rig.app.query(), "zzz");
}

#[test]
fn esc_leaves_the_selection_on_the_hit_in_the_whole_list() {
    let mut rig = Rig::new();
    rig.press(KeyCode::Char('/'));
    rig.type_text("gam");
    rig.press(KeyCode::Esc);
    rig.assert_search_over();
    assert_eq!(rig.selected(), Some("g"));
}

#[test]
fn esc_with_no_hit_goes_back_to_the_row_the_search_started_from() {
    let mut rig = Rig::new();
    rig.press(KeyCode::Down);
    rig.press(KeyCode::Down);
    rig.press(KeyCode::Char('/'));
    rig.type_text("zzz");
    rig.press(KeyCode::Esc);
    rig.assert_search_over();
    assert_eq!(rig.selected(), Some("g"));
}

/// The row the search starts from in these three, and a query that hits another.
fn typed_and_erased() -> Rig {
    let mut rig = Rig::new();
    rig.press(KeyCode::Down);
    rig.press(KeyCode::Down);
    rig.press(KeyCode::Char('/'));
    rig.type_text("del");
    assert_eq!(rig.selected(), Some("d"));
    for _ in 0..3 {
        rig.press(KeyCode::Backspace);
    }
    rig
}

#[test]
fn a_query_erased_again_selects_the_row_the_search_started_from() {
    let mut rig = typed_and_erased();
    assert!(rig.app.is_searching());
    assert_eq!(rig.selected(), Some("g"));
    rig.press(KeyCode::Esc);
    rig.assert_search_over();
    assert_eq!(rig.selected(), Some("g"));
}

#[test]
fn enter_on_an_erased_query_opens_the_row_the_search_started_from() {
    let mut rig = typed_and_erased();
    let cmds = rig.press(KeyCode::Enter);
    assert_eq!(resolves(&cmds), ["g"]);
}

#[test]
fn delete_and_a_space_that_leave_the_query_blank_go_back_too() {
    for code in [KeyCode::Delete, KeyCode::Char(' ')] {
        let mut rig = Rig::new();
        rig.press(KeyCode::Down);
        rig.press(KeyCode::Char('/'));
        if code == KeyCode::Delete {
            rig.type_text("d");
            rig.press(KeyCode::Home);
        } else {
            rig.press(KeyCode::Down);
        }
        assert_ne!(rig.selected(), Some("b"), "{code:?}");
        rig.press(code);
        assert_eq!(rig.selected(), Some("b"), "{code:?}");
    }
}

#[test]
fn a_selection_moved_under_a_blank_query_stays_where_it_was_moved() {
    let mut rig = Rig::new();
    rig.press(KeyCode::Char('/'));
    rig.press(KeyCode::Down);
    rig.press(KeyCode::Esc);
    rig.assert_search_over();
    assert_eq!(rig.selected(), Some("b"));
}

#[test]
fn the_row_an_erased_query_returns_to_is_scrolled_into_view() {
    let rows = (0..100)
        .map(|n| row(&format!("s{n}"), &format!("title {n:03}")))
        .collect();
    let mut rig = Rig::with(PrefixKey::default(), rows);
    rig.app.set_viewport_height(10);
    for _ in 0..50 {
        rig.press(KeyCode::Down);
    }
    rig.press(KeyCode::Char('/'));
    rig.type_text("090");
    for _ in 0..3 {
        rig.press(KeyCode::Backspace);
    }
    assert_eq!(rig.selected(), Some("s50"));
    assert!(rig.app.selected_in_viewport().is_some());
}

#[test]
fn esc_in_the_box_never_quits_and_asks_nothing() {
    let mut rig = Rig::new();
    // A pane nothing has sampled: a quit from the list would ask first.
    rig.staged_pane();
    rig.press(KeyCode::Char('/'));
    rig.press(KeyCode::Esc);
    assert!(!rig.app.should_quit());
    assert!(rig.state.pending_quit.is_none());

    let mut rig = Rig::new();
    rig.press(KeyCode::Char('/'));
    rig.press(KeyCode::Esc);
    assert!(!rig.app.should_quit());
}

#[test]
fn the_row_a_search_ends_on_is_scrolled_into_view() {
    let rows = (0..100)
        .map(|n| row(&format!("s{n}"), &format!("title {n:03}")))
        .collect();
    let mut rig = Rig::with(PrefixKey::default(), rows);
    rig.app.set_viewport_height(10);
    rig.press(KeyCode::Char('/'));
    rig.type_text("090");
    rig.press(KeyCode::Esc);
    assert_eq!(rig.selected(), Some("s90"));
    assert!(rig.app.selected_in_viewport().is_some());
}

#[test]
fn a_double_click_on_a_hit_opens_it_and_what_is_typed_next_reaches_the_pane() {
    let mut rig = Rig::new();
    rig.press(KeyCode::Char('/'));
    rig.type_text("gam");
    let first = rig.click_first_line();
    assert!(resolves(&first).is_empty());
    assert!(rig.app.is_searching(), "one click only selects");
    // Inside the double-click interval.
    rig.at -= Duration::from_millis(900);
    let second = rig.click_first_line();
    assert_eq!(resolves(&second), ["g"]);
    rig.assert_search_over();

    rig.answer_the_open("g");
    let cmds = rig.type_text("q");
    let pane = SessionKey::from_id("g");
    assert_eq!(written(&cmds), [(&pane, &b"q"[..])]);
}

#[test]
fn an_open_that_lands_while_a_new_search_is_open_ends_it() {
    let mut rig = Rig::new();
    rig.press(KeyCode::Char('/'));
    rig.type_text("gam");
    rig.press(KeyCode::Enter);
    rig.press(KeyCode::Char('/'));
    rig.type_text("bet");

    rig.answer_the_open("g");
    rig.assert_search_over();
    let cmds = rig.type_text("q");
    let pane = SessionKey::from_id("g");
    assert_eq!(written(&cmds), [(&pane, &b"q"[..])]);
}

/// The second complaint the search was changed for: a hit is found, the operator
/// goes back to a pane without opening it, and what they type must be the pane's.
#[test]
fn leaving_the_list_for_a_pane_ends_the_search_and_the_keys_are_the_panes() {
    type Leave = fn(&mut Rig);
    let leave: [(&str, Leave); 3] = [
        ("F2", |rig| {
            rig.press(KeyCode::F(2));
        }),
        ("the chord", |rig| {
            rig.press_with(KeyCode::Char('b'), Modifiers::CONTROL);
            rig.press(KeyCode::Char('o'));
        }),
        ("a click", |rig| {
            let geometry = rig.state.geometry(Rect::new(0, 0, 100, 30));
            let pane = geometry.areas.pane;
            rig.send(Event::Input(InputEvent::Mouse(MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: pane.x + 5,
                row: pane.y + 5,
            })));
        }),
    ];
    for (how, leave) in leave {
        let mut rig = Rig::new();
        let pane = rig.staged_pane();
        rig.press(KeyCode::Char('/'));
        rig.type_text("gam");
        leave(&mut rig);
        assert_eq!(rig.state.focus, Focus::Pane, "{how}");
        rig.assert_search_over();
        assert_eq!(rig.selected(), Some("g"), "{how}");
        let cmds = rig.type_text("x");
        assert_eq!(written(&cmds), [(&pane, &b"x"[..])], "{how}");
    }
}

#[test]
fn a_dialog_ends_the_search_and_takes_the_keys() {
    let mut rig = Rig::new();
    rig.press(KeyCode::Char('/'));
    rig.type_text("gam");
    rig.app.open_confirm_archive_modal();
    rig.send(Event::WindowFocusChanged { focused: true });
    rig.assert_search_over();
    rig.press(KeyCode::Esc);
    assert!(rig.app.modal().is_none());
    assert!(!rig.app.should_quit());
}

#[test]
fn the_terminal_losing_focus_keeps_the_search() {
    let mut rig = Rig::new();
    rig.press(KeyCode::Char('/'));
    rig.type_text("gam");
    rig.send(Event::WindowFocusChanged { focused: false });
    assert!(rig.app.is_searching());
    assert_eq!(rig.app.query(), "gam");
}

#[test]
fn the_keys_that_keep_the_focus_on_the_list_keep_the_box() {
    let mut rig = Rig::new();
    rig.press(KeyCode::Char('/'));
    // No pane to go to, so F2 stays on the list.
    rig.press(KeyCode::F(2));
    rig.press(KeyCode::F(3));
    rig.press(KeyCode::F(4));
    assert!(rig.app.is_searching());
    assert!(rig.state.bell_when_focused());
}

#[test]
fn a_prefix_that_is_a_bare_character_is_typed_into_the_box() {
    let mut rig = Rig::with(PrefixKey::parse("`"), vec![row("a", "alpha")]);
    rig.press(KeyCode::Char('/'));
    rig.press(KeyCode::Char('`'));
    assert_eq!(rig.app.query(), "`");
    assert_eq!(rig.state.prefix_armed, None);

    rig.press(KeyCode::Esc);
    rig.press(KeyCode::Char('`'));
    assert!(rig.state.prefix_armed.is_some(), "on the list it arms");
}

#[test]
fn a_control_chord_prefix_arms_from_the_box() {
    let mut rig = Rig::new();
    rig.press(KeyCode::Char('/'));
    rig.press_with(KeyCode::Char('b'), Modifiers::CONTROL);
    assert!(rig.state.prefix_armed.is_some());
    assert_eq!(rig.app.query(), "");
}

#[test]
fn a_paste_goes_to_the_box_only_while_the_list_has_the_keys() {
    let mut rig = Rig::new();
    let pane = rig.staged_pane();
    rig.press(KeyCode::Char('/'));
    rig.send(Event::Input(InputEvent::Paste("gam\nrest".to_string())));
    assert_eq!(rig.app.query(), "gam");
    assert!(rig.app.is_searching());

    rig.press(KeyCode::F(2));
    let cmds = rig.send(Event::Input(InputEvent::Paste("word".to_string())));
    assert_eq!(written(&cmds), [(&pane, &b"word"[..])]);
}
