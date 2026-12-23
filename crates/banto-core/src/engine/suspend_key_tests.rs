//! The suspend byte, on a host whose panes cannot resume what it suspends and on
//! one where it suspends nothing. Both are values, so both run on every OS.

use super::*;

const BOTH_CTRL_SHIFT: Modifiers = Modifiers {
    ctrl: true,
    alt: false,
    shift: true,
};
const BOTH_CTRL_ALT: Modifiers = Modifiers {
    ctrl: true,
    alt: true,
    shift: false,
};

/// Every chord that encodes to the suspend byte.
fn suspend_chords() -> [KeyEvent; 3] {
    [
        KeyEvent::new(KeyCode::Char('z'), Modifiers::CONTROL),
        KeyEvent::new(KeyCode::Char('Z'), BOTH_CTRL_SHIFT),
        KeyEvent::new(KeyCode::Char('z'), BOTH_CTRL_ALT),
    ]
}

fn pane(suspend_key: SuspendKey, prefix: PrefixKey) -> (EmporiumState, App, SessionKey) {
    let key = SessionKey::from_id("synthetic");
    let mut state = EmporiumState::new(prefix);
    state.set_suspend_key(suspend_key);
    state
        .screens
        .insert(key.clone(), crate::screen::Screen::new(24, 80));
    state.stage = Stage::Solo(key.clone());
    state.focus = Focus::Pane;
    (state, App::new(Vec::new()), key)
}

#[allow(clippy::disallowed_methods)]
fn send(state: &mut EmporiumState, app: &mut App, event: InputEvent) -> Vec<Cmd> {
    update(
        state,
        app,
        &BrigadeConfig::default(),
        Event::Input(event),
        Instant::now(),
    )
}

fn written(cmds: &[Cmd]) -> Vec<Vec<u8>> {
    cmds.iter()
        .filter_map(|cmd| match cmd {
            Cmd::WritePty { bytes, .. } => Some(bytes.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_suspend_nothing_could_resume_is_not_written_and_is_no_work() {
    for chord in suspend_chords() {
        let (mut state, mut app, key) = pane(SuspendKey::Unresumable, PrefixKey::default());
        let cmds = send(&mut state, &mut app, InputEvent::Key(chord));
        assert!(written(&cmds).is_empty(), "{chord:?}: {cmds:?}");
        assert!(!state.last_given_input.contains_key(&key), "{chord:?}");
        assert_eq!(state.status.as_deref(), Some(SUSPEND_WITHHELD), "{chord:?}");
    }
}

#[test]
fn the_prefix_sent_through_is_withheld_when_it_is_the_suspend_byte() {
    let prefix = PrefixKey::parse("C-z");
    let (mut state, mut app, key) = pane(SuspendKey::Unresumable, prefix);
    let ctrl_z = suspend_chords()[0];
    send(&mut state, &mut app, InputEvent::Key(ctrl_z));
    assert!(state.status.is_none(), "the first press only arms");
    let cmds = send(&mut state, &mut app, InputEvent::Key(ctrl_z));
    assert!(written(&cmds).is_empty(), "{cmds:?}");
    assert!(!state.last_given_input.contains_key(&key));
    assert_eq!(state.status.as_deref(), Some(SUSPEND_WITHHELD));
}

#[test]
fn where_the_byte_suspends_nothing_it_is_forwarded() {
    for chord in suspend_chords() {
        let (mut state, mut app, key) = pane(SuspendKey::Forwarded, PrefixKey::default());
        let cmds = send(&mut state, &mut app, InputEvent::Key(chord));
        assert_eq!(written(&cmds), [vec![SUSPEND_BYTE]], "{chord:?}");
        assert!(state.last_given_input.contains_key(&key), "{chord:?}");
        assert!(state.status.is_none(), "{chord:?}");
    }
}

#[test]
fn other_control_letters_and_a_paste_are_left_alone() {
    let (mut state, mut app, _) = pane(SuspendKey::Unresumable, PrefixKey::default());
    for (letter, byte) in [('c', 0x03), ('d', 0x04), ('y', 0x19)] {
        let key = KeyEvent::new(KeyCode::Char(letter), Modifiers::CONTROL);
        let cmds = send(&mut state, &mut app, InputEvent::Key(key));
        assert_eq!(written(&cmds), [vec![byte]], "Ctrl+{letter}");
    }
    let cmds = send(&mut state, &mut app, InputEvent::Paste("a\u{1a}b".into()));
    assert_eq!(written(&cmds).concat(), b"a\x1ab");
    assert!(state.status.is_none());
}
