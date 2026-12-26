//! Convert crossterm's terminal events into `banto_core::input`'s pure
//! event types — the one place in the emporium's shell that touches
//! crossterm's `Event`/`KeyEvent`/`MouseEvent` (see `docs/DISCIPLINE.md` §2
//! and `super::engine`'s module doc: the core must never depend on
//! crossterm). Everything from here down (`super::emporium`'s event loop,
//! `super::engine`'s `update`) sees only `banto_core::input::InputEvent`.

use banto_core::input::{
    InputEvent, KeyCode, KeyEvent, Modifiers, MouseButton, MouseEvent, MouseEventKind,
};

/// Convert one crossterm event, or `None` for a kind banto never acts on: a
/// key *release* (only ever reported at all if a terminal opts into
/// keyboard-enhancement event-type reporting, which banto never requests,
/// but dropped defensively in case one arrives anyway), terminal focus
/// change, and horizontal scroll (no binding uses it).
pub(crate) fn from_crossterm(event: crossterm::event::Event) -> Option<InputEvent> {
    match event {
        crossterm::event::Event::Key(key) => {
            if matches!(
                key.kind,
                crossterm::event::KeyEventKind::Press | crossterm::event::KeyEventKind::Repeat
            ) {
                convert_key(key).map(InputEvent::Key)
            } else {
                None
            }
        }
        crossterm::event::Event::Mouse(mouse) => convert_mouse(mouse).map(InputEvent::Mouse),
        crossterm::event::Event::Paste(text) => Some(InputEvent::Paste(text)),
        crossterm::event::Event::Resize(width, height) => {
            Some(InputEvent::Resize { width, height })
        }
        crossterm::event::Event::FocusGained | crossterm::event::Event::FocusLost => None,
    }
}

/// What `key`, read while banto holds the kitty keyboard protocol's flags 5, is
/// to everything that was written for a legacy terminal: the [`KeyEvent`]
/// crossterm's legacy parser makes of the byte Windows Terminal sends without the
/// protocol. `None` for a key that must not reach a pane.
///
/// Only for a terminal banto asked: elsewhere these chords already arrive as
/// legacy bytes, and a shifted Enter is the only chord this leaves apart from
/// them.
pub(crate) fn legacy_chord(key: KeyEvent) -> Option<KeyEvent> {
    let Modifiers { ctrl, alt, shift } = key.modifiers;
    let chord = |code, ctrl, shift| Some(KeyEvent::new(code, Modifiers { ctrl, alt, shift }));
    match key.code {
        // The legacy byte of Ctrl+Enter is LF. It stays a newline here, as it was
        // before banto asked, though native Windows submits on it.
        KeyCode::Enter if ctrl => chord(KeyCode::Char('j'), true, false),
        KeyCode::Enter => chord(KeyCode::Enter, false, shift && !alt),
        KeyCode::Backspace if ctrl => chord(KeyCode::Char('h'), true, false),
        KeyCode::Backspace | KeyCode::Esc | KeyCode::Tab => chord(key.code, false, false),
        KeyCode::BackTab => chord(KeyCode::BackTab, false, true),
        // The block the protocol takes its codes for keys with no character
        // from. crossterm hands one it does not know over as a character.
        KeyCode::Char('\u{e000}'..='\u{e06e}') => None,
        KeyCode::Char(c) if c.is_control() => None,
        // `ctrl_byte` sends 1f for Ctrl+-, and Windows Terminal keeps the chord to
        // itself unless its bindings are changed.
        KeyCode::Char('-') => Some(key),
        KeyCode::Char(c) if ctrl => match control_byte(c) {
            // A character with no control byte is sent bare.
            None => chord(KeyCode::Char(c), false, false),
            Some(0x00) => chord(KeyCode::Char(' '), true, false),
            Some(0x09) => chord(KeyCode::Tab, false, false),
            Some(0x0d) => chord(KeyCode::Enter, false, false),
            Some(0x1b) => chord(KeyCode::Esc, false, false),
            Some(0x7f) => chord(KeyCode::Backspace, false, false),
            Some(byte @ 0x01..=0x1a) => {
                chord(KeyCode::Char((b'a' + byte - 1) as char), true, false)
            }
            Some(byte) => chord(KeyCode::Char((b'4' + byte - 0x1c) as char), true, false),
        },
        // The protocol takes SHIFT off a shifted character; the legacy parser puts
        // it on an upper-case one.
        KeyCode::Char(c) => chord(key.code, false, c.is_uppercase()),
        _ => Some(key),
    }
}

/// The byte Windows Terminal sends for Ctrl with `c`, where it sends a control
/// byte (`_makeCtrlChar` in its `terminalInput.cpp`, 1.25).
fn control_byte(c: char) -> Option<u8> {
    Some(match c {
        '@'..='~' => c as u8 & 0x1f,
        ' ' | '2' => 0x00,
        '3'..='7' => 0x1b + (c as u8 - b'3'),
        '8' | '?' => 0x7f,
        '/' => 0x1f,
        _ => return None,
    })
}

/// Convert one crossterm key press/repeat, or `None` if its `KeyCode` isn't
/// one banto recognizes (see [`convert_key_code`]).
fn convert_key(key: crossterm::event::KeyEvent) -> Option<KeyEvent> {
    Some(KeyEvent::new(
        convert_key_code(key.code)?,
        convert_modifiers(key.modifiers),
    ))
}

/// `None` for a crossterm `KeyCode` banto has no binding for (Null,
/// CapsLock, media keys, ...) — dropped here rather than threaded through
/// as some placeholder, since every one of those would just reach `update`'s
/// per-key matches and fall through to their unbound arm anyway.
fn convert_key_code(code: crossterm::event::KeyCode) -> Option<KeyCode> {
    Some(match code {
        crossterm::event::KeyCode::Char(c) => KeyCode::Char(c),
        crossterm::event::KeyCode::Enter => KeyCode::Enter,
        crossterm::event::KeyCode::Esc => KeyCode::Esc,
        crossterm::event::KeyCode::Tab => KeyCode::Tab,
        crossterm::event::KeyCode::BackTab => KeyCode::BackTab,
        crossterm::event::KeyCode::Backspace => KeyCode::Backspace,
        crossterm::event::KeyCode::Delete => KeyCode::Delete,
        crossterm::event::KeyCode::Insert => KeyCode::Insert,
        crossterm::event::KeyCode::Left => KeyCode::Left,
        crossterm::event::KeyCode::Right => KeyCode::Right,
        crossterm::event::KeyCode::Up => KeyCode::Up,
        crossterm::event::KeyCode::Down => KeyCode::Down,
        crossterm::event::KeyCode::Home => KeyCode::Home,
        crossterm::event::KeyCode::End => KeyCode::End,
        crossterm::event::KeyCode::PageUp => KeyCode::PageUp,
        crossterm::event::KeyCode::PageDown => KeyCode::PageDown,
        crossterm::event::KeyCode::F(n) => KeyCode::F(n),
        _ => return None,
    })
}

/// Only `SHIFT`/`CONTROL`/`ALT` are tracked — `SUPER`/`HYPER`/`META` have no
/// binding anywhere in banto.
fn convert_modifiers(mods: crossterm::event::KeyModifiers) -> Modifiers {
    Modifiers {
        ctrl: mods.contains(crossterm::event::KeyModifiers::CONTROL),
        alt: mods.contains(crossterm::event::KeyModifiers::ALT),
        shift: mods.contains(crossterm::event::KeyModifiers::SHIFT),
    }
}

fn convert_mouse(mouse: crossterm::event::MouseEvent) -> Option<MouseEvent> {
    let kind = match mouse.kind {
        crossterm::event::MouseEventKind::Down(b) => MouseEventKind::Down(convert_mouse_button(b)),
        crossterm::event::MouseEventKind::Up(b) => MouseEventKind::Up(convert_mouse_button(b)),
        crossterm::event::MouseEventKind::Drag(b) => MouseEventKind::Drag(convert_mouse_button(b)),
        crossterm::event::MouseEventKind::Moved => MouseEventKind::Moved,
        crossterm::event::MouseEventKind::ScrollUp => MouseEventKind::ScrollUp,
        crossterm::event::MouseEventKind::ScrollDown => MouseEventKind::ScrollDown,
        crossterm::event::MouseEventKind::ScrollLeft
        | crossterm::event::MouseEventKind::ScrollRight => return None,
    };
    Some(MouseEvent {
        kind,
        column: mouse.column,
        row: mouse.row,
    })
}

fn convert_mouse_button(button: crossterm::event::MouseButton) -> MouseButton {
    match button {
        crossterm::event::MouseButton::Left => MouseButton::Left,
        crossterm::event::MouseButton::Middle => MouseButton::Middle,
        crossterm::event::MouseButton::Right => MouseButton::Right,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ct_key(
        code: crossterm::event::KeyCode,
        modifiers: crossterm::event::KeyModifiers,
    ) -> crossterm::event::Event {
        crossterm::event::Event::Key(crossterm::event::KeyEvent::new(code, modifiers))
    }

    #[test]
    fn plain_char_has_no_modifiers() {
        let ev = from_crossterm(ct_key(
            crossterm::event::KeyCode::Char('a'),
            crossterm::event::KeyModifiers::NONE,
        ));
        assert_eq!(
            ev,
            Some(InputEvent::Key(KeyEvent::new(
                KeyCode::Char('a'),
                Modifiers::NONE
            )))
        );
    }

    #[test]
    fn ctrl_char_sets_ctrl_only() {
        let ev = from_crossterm(ct_key(
            crossterm::event::KeyCode::Char('b'),
            crossterm::event::KeyModifiers::CONTROL,
        ));
        assert_eq!(
            ev,
            Some(InputEvent::Key(KeyEvent::new(
                KeyCode::Char('b'),
                Modifiers::CONTROL
            )))
        );
    }

    #[test]
    fn alt_char_sets_alt_only() {
        let ev = from_crossterm(ct_key(
            crossterm::event::KeyCode::Char('x'),
            crossterm::event::KeyModifiers::ALT,
        ));
        assert_eq!(
            ev,
            Some(InputEvent::Key(KeyEvent::new(
                KeyCode::Char('x'),
                Modifiers::ALT
            )))
        );
    }

    #[test]
    fn shifted_uppercase_char_preserves_both_the_uppercase_code_and_shift() {
        // crossterm reports a shifted letter as the already-uppercased
        // `Char` *plus* `SHIFT` set, not a bare `Char('b')` — the shape
        // `engine::update_key`'s `'B'` binding relies on must survive
        // conversion unchanged.
        let ev = from_crossterm(ct_key(
            crossterm::event::KeyCode::Char('B'),
            crossterm::event::KeyModifiers::SHIFT,
        ));
        assert_eq!(
            ev,
            Some(InputEvent::Key(KeyEvent::new(
                KeyCode::Char('B'),
                Modifiers::SHIFT
            )))
        );
    }

    #[test]
    fn arrows_convert() {
        for (ct, core) in [
            (crossterm::event::KeyCode::Left, KeyCode::Left),
            (crossterm::event::KeyCode::Right, KeyCode::Right),
            (crossterm::event::KeyCode::Up, KeyCode::Up),
            (crossterm::event::KeyCode::Down, KeyCode::Down),
        ] {
            let ev = from_crossterm(ct_key(ct, crossterm::event::KeyModifiers::NONE));
            assert_eq!(
                ev,
                Some(InputEvent::Key(KeyEvent::new(core, Modifiers::NONE)))
            );
        }
    }

    #[test]
    fn f_keys_carry_their_number_through() {
        let ev = from_crossterm(ct_key(
            crossterm::event::KeyCode::F(3),
            crossterm::event::KeyModifiers::NONE,
        ));
        assert_eq!(
            ev,
            Some(InputEvent::Key(KeyEvent::new(
                KeyCode::F(3),
                Modifiers::NONE
            )))
        );
    }

    #[test]
    fn tab_and_back_tab_are_distinct() {
        let tab = from_crossterm(ct_key(
            crossterm::event::KeyCode::Tab,
            crossterm::event::KeyModifiers::NONE,
        ));
        let back_tab = from_crossterm(ct_key(
            crossterm::event::KeyCode::BackTab,
            crossterm::event::KeyModifiers::NONE,
        ));
        assert_eq!(
            tab,
            Some(InputEvent::Key(KeyEvent::new(
                KeyCode::Tab,
                Modifiers::NONE
            )))
        );
        assert_eq!(
            back_tab,
            Some(InputEvent::Key(KeyEvent::new(
                KeyCode::BackTab,
                Modifiers::NONE
            )))
        );
        assert_ne!(tab, back_tab);
    }

    #[test]
    fn a_key_release_is_dropped() {
        let mut key = crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Char('a'),
            crossterm::event::KeyModifiers::NONE,
        );
        key.kind = crossterm::event::KeyEventKind::Release;
        assert_eq!(from_crossterm(crossterm::event::Event::Key(key)), None);
    }

    #[test]
    fn a_key_repeat_still_converts() {
        let mut key = crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Char('a'),
            crossterm::event::KeyModifiers::NONE,
        );
        key.kind = crossterm::event::KeyEventKind::Repeat;
        assert_eq!(
            from_crossterm(crossterm::event::Event::Key(key)),
            Some(InputEvent::Key(KeyEvent::new(
                KeyCode::Char('a'),
                Modifiers::NONE
            )))
        );
    }

    #[test]
    fn an_unrecognized_key_code_is_dropped() {
        let ev = from_crossterm(ct_key(
            crossterm::event::KeyCode::CapsLock,
            crossterm::event::KeyModifiers::NONE,
        ));
        assert_eq!(ev, None);
    }

    fn key(code: KeyCode, ctrl: bool, alt: bool, shift: bool) -> KeyEvent {
        KeyEvent::new(code, Modifiers { ctrl, alt, shift })
    }

    /// The expectations are what crossterm's `parse.rs` makes of the legacy byte
    /// named on each row, read from that file. The scenario `scenarios::kitty_keys`
    /// sends a few of them both ways through the real parser.
    #[test]
    fn a_kitty_chord_reads_as_its_legacy_byte_does() {
        use KeyCode::{BackTab, Backspace, Char, Enter, Esc, Tab};
        let ctrl = |code| key(code, true, false, false);
        let bare = |code| key(code, false, false, false);
        let shift = |code| key(code, false, false, true);
        let ctrl_shift = |code| key(code, true, false, true);
        for (reported, legacy, byte) in [
            (ctrl(Enter), ctrl(Char('j')), "0a"),
            (ctrl_shift(Enter), ctrl(Char('j')), "0a"),
            (ctrl(Backspace), ctrl(Char('h')), "08"),
            (ctrl_shift(Backspace), ctrl(Char('h')), "08"),
            (shift(Backspace), bare(Backspace), "7f"),
            (shift(Esc), bare(Esc), "1b"),
            (ctrl(Tab), bare(Tab), "09"),
            (ctrl_shift(BackTab), shift(BackTab), "1b 5b 5a"),
            (ctrl(Char('/')), ctrl(Char('7')), "1f"),
            (ctrl(Char('?')), bare(Backspace), "7f"),
            (ctrl(Char('2')), ctrl(Char(' ')), "00"),
            (ctrl(Char('@')), ctrl(Char(' ')), "00"),
            (ctrl(Char('`')), ctrl(Char(' ')), "00"),
            (ctrl(Char(' ')), ctrl(Char(' ')), "00"),
            (ctrl(Char('~')), ctrl(Char('6')), "1e"),
            (ctrl(Char('^')), ctrl(Char('6')), "1e"),
            (ctrl(Char('_')), ctrl(Char('7')), "1f"),
            (ctrl(Char('3')), bare(Esc), "1b"),
            (ctrl(Char('[')), bare(Esc), "1b"),
            (ctrl(Char('{')), bare(Esc), "1b"),
            (ctrl(Char('4')), ctrl(Char('4')), "1c"),
            (ctrl(Char('\\')), ctrl(Char('4')), "1c"),
            (ctrl(Char('|')), ctrl(Char('4')), "1c"),
            (ctrl(Char(']')), ctrl(Char('5')), "1d"),
            (ctrl(Char('}')), ctrl(Char('5')), "1d"),
            (ctrl(Char('7')), ctrl(Char('7')), "1f"),
            (ctrl(Char('8')), bare(Backspace), "7f"),
            (ctrl(Char('i')), bare(Tab), "09"),
            (ctrl(Char('m')), bare(Enter), "0d"),
            (ctrl(Char('h')), ctrl(Char('h')), "08"),
            (ctrl(Char('b')), ctrl(Char('b')), "02"),
            (ctrl(Char('A')), ctrl(Char('a')), "01"),
            (ctrl(Char('=')), bare(Char('=')), "3d"),
            (ctrl(Char('1')), bare(Char('1')), "31"),
        ] {
            assert_eq!(
                legacy_chord(reported),
                Some(legacy),
                "{reported:?}, byte {byte}"
            );
        }
    }

    #[test]
    fn a_kitty_chord_keeps_alt_and_the_shift_only_a_legacy_key_can_carry() {
        use KeyCode::{Backspace, Char, Enter, Left};
        let alt = |code| key(code, false, true, false);
        for (reported, legacy) in [
            (
                key(Enter, false, false, true),
                key(Enter, false, false, true),
            ),
            (key(Enter, false, true, true), alt(Enter)),
            (
                key(Enter, true, true, false),
                key(Char('j'), true, true, false),
            ),
            (key(Backspace, false, true, true), alt(Backspace)),
            (alt(Char('A')), key(Char('A'), false, true, true)),
            (alt(Char('>')), alt(Char('>'))),
            (key(Left, true, false, true), key(Left, true, false, true)),
            (
                key(Char('-'), true, false, false),
                key(Char('-'), true, false, false),
            ),
        ] {
            assert_eq!(legacy_chord(reported), Some(legacy), "{reported:?}");
        }
    }

    #[test]
    fn a_kitty_key_with_no_character_reaches_no_pane() {
        for c in ['\u{e000}', '\u{e06e}', '\u{1}', '\u{85}'] {
            assert_eq!(
                legacy_chord(key(KeyCode::Char(c), false, false, false)),
                None,
                "{c:?}"
            );
        }
        // A character of the private use area past the protocol's codes is text.
        let apple = key(KeyCode::Char('\u{f8ff}'), false, false, false);
        assert_eq!(legacy_chord(apple), Some(apple));
    }

    #[test]
    fn mouse_down_carries_the_button_and_coordinates() {
        let ev = from_crossterm(crossterm::event::Event::Mouse(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                column: 12,
                row: 5,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
        ));
        assert_eq!(
            ev,
            Some(InputEvent::Mouse(MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: 12,
                row: 5,
            }))
        );
    }

    #[test]
    fn mouse_drag_carries_the_button() {
        let ev = from_crossterm(crossterm::event::Event::Mouse(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Drag(crossterm::event::MouseButton::Right),
                column: 1,
                row: 2,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
        ));
        assert_eq!(
            ev,
            Some(InputEvent::Mouse(MouseEvent {
                kind: MouseEventKind::Drag(MouseButton::Right),
                column: 1,
                row: 2,
            }))
        );
    }

    #[test]
    fn mouse_scroll_up_and_down_convert() {
        for (ct, core) in [
            (
                crossterm::event::MouseEventKind::ScrollUp,
                MouseEventKind::ScrollUp,
            ),
            (
                crossterm::event::MouseEventKind::ScrollDown,
                MouseEventKind::ScrollDown,
            ),
        ] {
            let ev = from_crossterm(crossterm::event::Event::Mouse(
                crossterm::event::MouseEvent {
                    kind: ct,
                    column: 0,
                    row: 0,
                    modifiers: crossterm::event::KeyModifiers::NONE,
                },
            ));
            assert_eq!(
                ev,
                Some(InputEvent::Mouse(MouseEvent {
                    kind: core,
                    column: 0,
                    row: 0,
                }))
            );
        }
    }

    #[test]
    fn mouse_horizontal_scroll_is_dropped() {
        let ev = from_crossterm(crossterm::event::Event::Mouse(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollLeft,
                column: 0,
                row: 0,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
        ));
        assert_eq!(ev, None);
    }

    #[test]
    fn paste_carries_the_text() {
        let ev = from_crossterm(crossterm::event::Event::Paste("hi\nthere".to_string()));
        assert_eq!(ev, Some(InputEvent::Paste("hi\nthere".to_string())));
    }

    #[test]
    fn resize_carries_width_and_height() {
        let ev = from_crossterm(crossterm::event::Event::Resize(120, 40));
        assert_eq!(
            ev,
            Some(InputEvent::Resize {
                width: 120,
                height: 40
            })
        );
    }

    #[test]
    fn focus_change_is_dropped() {
        assert_eq!(from_crossterm(crossterm::event::Event::FocusGained), None);
        assert_eq!(from_crossterm(crossterm::event::Event::FocusLost), None);
    }
}
