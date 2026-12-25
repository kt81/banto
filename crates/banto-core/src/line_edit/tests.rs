use super::*;
use crate::input::Modifiers;

fn plain(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, Modifiers::NONE)
}

fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), Modifiers::CONTROL)
}

fn typed(text: &str) -> LineBuffer {
    let mut line = LineBuffer::default();
    for c in text.chars() {
        assert_eq!(line.key(plain(KeyCode::Char(c))), Step::Echo(c));
    }
    line
}

fn entered(line: &mut LineBuffer) -> String {
    match line.key(plain(KeyCode::Enter)) {
        Step::Finished(text) => text,
        step => panic!("{step:?}"),
    }
}

#[test]
fn a_backspace_takes_one_character_and_its_columns() {
    for (text, columns, left) in [
        ("ab", 1, "a"),
        ("a\u{3042}", 2, "a"),
        // A combining mark goes with its base.
        ("ae\u{301}", 1, "a"),
        ("a\u{1F600}", 2, "a"),
    ] {
        let mut line = typed(text);
        assert_eq!(
            line.key(plain(KeyCode::Backspace)),
            Step::Erase(columns),
            "{text:?}"
        );
        assert_eq!(entered(&mut line), left, "{text:?}");
    }
    assert_eq!(
        LineBuffer::default().key(plain(KeyCode::Backspace)),
        Step::Nothing
    );
    assert_eq!(
        typed("\u{301}").key(plain(KeyCode::Backspace)),
        Step::Nothing
    );
}

#[test]
fn control_h_is_backspace_and_control_j_is_enter() {
    let mut line = typed("a\u{3042}");
    assert_eq!(line.key(ctrl('h')), Step::Erase(2));
    assert_eq!(line.key(ctrl('j')), Step::Finished("a".to_string()));
    assert_eq!(entered(&mut line), "");
}

#[test]
fn control_u_clears_the_line() {
    let mut line = typed("a\u{3042}e\u{301}");
    assert_eq!(line.key(ctrl('u')), Step::Erase(4));
    assert_eq!(line.key(ctrl('u')), Step::Nothing);
    assert_eq!(entered(&mut line), "");
}

#[test]
fn control_c_cancels_and_control_d_only_on_an_empty_line() {
    assert_eq!(typed("y").key(ctrl('c')), Step::Cancelled);
    assert_eq!(LineBuffer::default().key(ctrl('d')), Step::Cancelled);
    let mut line = typed("y");
    assert_eq!(line.key(ctrl('d')), Step::Nothing);
    assert_eq!(entered(&mut line), "y");
}

#[test]
fn what_is_no_text_is_not_put_in_the_line() {
    let mut line = typed("a");
    let alt = KeyEvent::new(KeyCode::Char('b'), Modifiers::ALT);
    for key in [
        ctrl('z'),
        ctrl('a'),
        alt,
        plain(KeyCode::Tab),
        plain(KeyCode::Left),
        plain(KeyCode::Esc),
        plain(KeyCode::Char('\u{1b}')),
    ] {
        assert_eq!(line.key(key), Step::Nothing, "{key:?}");
    }
    assert_eq!(entered(&mut line), "a");
}

#[test]
fn a_character_typed_with_alt_gr_is_text() {
    let both = Modifiers {
        ctrl: true,
        alt: true,
        shift: false,
    };
    let mut line = LineBuffer::default();
    assert_eq!(
        line.key(KeyEvent::new(KeyCode::Char('\\'), both)),
        Step::Echo('\\')
    );
}
