//! Lines read at a prompt of a command (`banto setup`, `banto memory sync`).
//!
//! There are two readers. Under a Unix tty banto edits the line itself
//! ([`banto_core::line_edit`]): a tty that was not told its input is UTF-8 takes one
//! byte of a character back on a Backspace and hands over bytes that are no text. On
//! Windows the console's own line reading is kept: it has no such fault, and under
//! ConPTY a raw reader here lost `\u{30fb}`, `\u{d7}` and `\u{2717}` written as UTF-8,
//! as a paste gives them, and left the upper row on screen at a Backspace across a
//! wrap, where the console goes back up to it.

use std::io::{self, Write};

/// Where a command's answers come from.
pub(crate) trait LineInput {
    /// Drops what was typed and not yet read.
    fn discard_typed(&mut self);

    /// One line without its end; `None` when it was cancelled. Either way the cursor
    /// is left at the start of the next row, what was typed having been echoed.
    fn read_line(&mut self, out: &mut dyn Write) -> io::Result<Option<String>>;
}

/// The terminal banto was started on.
pub(crate) struct Console;

/// Raw mode only while a line is read, so that all else is printed as usual.
#[cfg(not(windows))]
impl LineInput for Console {
    fn discard_typed(&mut self) {
        banto_io::terminal_input::discard_typed_ahead();
        // crossterm reads up to 1,024 bytes at once and keeps what it has not yet
        // handed out, where the flush above does not reach: the rest of a paste
        // would answer the next question.
        while matches!(crossterm::event::poll(std::time::Duration::ZERO), Ok(true)) {
            if crossterm::event::read().is_err() {
                break;
            }
        }
    }

    fn read_line(&mut self, out: &mut dyn Write) -> io::Result<Option<String>> {
        let _raw = RawMode::enter()?;
        raw::edit(&mut crossterm::event::read, out)
    }
}

#[cfg(windows)]
impl LineInput for Console {
    fn discard_typed(&mut self) {
        banto_io::terminal_input::discard_typed_ahead();
    }

    fn read_line(&mut self, out: &mut dyn Write) -> io::Result<Option<String>> {
        cooked_line(&mut io::stdin().lock(), out)
    }
}

/// The next line of `lines`, which the terminal has edited and echoed; `None` at the
/// end of the input.
#[cfg(any(windows, test))]
fn cooked_line(lines: &mut dyn io::BufRead, out: &mut dyn Write) -> io::Result<Option<String>> {
    let mut line = String::new();
    lines.read_line(&mut line)?;
    if let Some(text) = line.strip_suffix('\n') {
        return Ok(Some(text.strip_suffix('\r').unwrap_or(text).to_string()));
    }
    // No Enter was echoed, so the cursor is still on the question's row.
    out.write_all(b"\n")?;
    Ok(None)
}

#[cfg(not(windows))]
struct RawMode;

#[cfg(not(windows))]
impl RawMode {
    fn enter() -> io::Result<Self> {
        crossterm::terminal::enable_raw_mode()?;
        Ok(Self)
    }
}

#[cfg(not(windows))]
impl Drop for RawMode {
    fn drop(&mut self) {
        let _ = crossterm::terminal::disable_raw_mode();
    }
}

/// The Unix reader's editing, built for the tests on Windows too.
#[cfg(any(not(windows), test))]
mod raw {
    use std::io::{self, Write};

    use banto_core::input::InputEvent;
    use banto_core::line_edit::{LineBuffer, Step};
    use crossterm::event::Event;

    use crate::embedded::from_crossterm;

    /// The line the events from `next` make. The screen is only written to at the
    /// cursor, so a Backspace over a wrapped line leaves the upper row as it was, as
    /// the terminal's own editing does.
    pub(super) fn edit(
        next: &mut dyn FnMut() -> io::Result<Event>,
        out: &mut dyn Write,
    ) -> io::Result<Option<String>> {
        let mut line = LineBuffer::default();
        loop {
            // Key releases, which Windows sends for every key, are dropped there.
            let Some(InputEvent::Key(key)) = from_crossterm(next()?) else {
                continue;
            };
            let answer = match line.key(key) {
                Step::Nothing => continue,
                Step::Echo(c) => {
                    write!(out, "{c}")?;
                    out.flush()?;
                    continue;
                }
                Step::Erase(columns) => {
                    let back = "\u{8}".repeat(columns);
                    write!(out, "{back}{}{back}", " ".repeat(columns))?;
                    out.flush()?;
                    continue;
                }
                Step::Finished(text) => Some(text),
                Step::Cancelled => None,
            };
            // Raw mode: a newline alone does not go back to the first column.
            out.write_all(b"\r\n")?;
            out.flush()?;
            return Ok(answer);
        }
    }
}

/// Lines from a reader, for tests.
#[cfg(test)]
pub(crate) struct Scripted<'a> {
    pub lines: &'a mut dyn io::BufRead,
    pub discard: &'a mut dyn FnMut(),
}

#[cfg(test)]
impl LineInput for Scripted<'_> {
    fn discard_typed(&mut self) {
        (self.discard)();
    }

    fn read_line(&mut self, out: &mut dyn Write) -> io::Result<Option<String>> {
        cooked_line(self.lines, out)
    }
}

#[cfg(test)]
mod tests {
    use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

    use super::raw::edit;
    use super::*;

    fn run(events: Vec<Event>) -> (Option<String>, String) {
        let mut events = events.into_iter();
        let mut out = Vec::new();
        let line = edit(&mut || Ok(events.next().expect("an event")), &mut out).unwrap();
        (line, String::from_utf8(out).unwrap())
    }

    fn key(code: KeyCode, kind: KeyEventKind) -> Event {
        Event::Key(KeyEvent::new_with_kind(code, KeyModifiers::NONE, kind))
    }

    #[test]
    fn a_line_the_terminal_edited_loses_its_end_and_the_end_of_input_cancels() {
        let mut lines = "a\u{d7}\r\nb\nc".as_bytes();
        let mut out = Vec::new();
        for expected in [Some("a\u{d7}"), Some("b"), None] {
            assert_eq!(
                cooked_line(&mut lines, &mut out).unwrap().as_deref(),
                expected
            );
        }
        assert_eq!(out, b"\n");
    }

    #[test]
    fn a_release_and_a_resize_add_nothing() {
        let mut events = Vec::new();
        for code in [
            KeyCode::Char('\u{3042}'),
            KeyCode::Backspace,
            KeyCode::Char('y'),
            KeyCode::Enter,
        ] {
            events.push(key(code, KeyEventKind::Press));
            events.push(Event::Resize(80, 24));
            events.push(key(code, KeyEventKind::Release));
        }

        let (line, shown) = run(events);

        assert_eq!(line.as_deref(), Some("y"));
        assert_eq!(shown, "\u{3042}\u{8}\u{8}  \u{8}\u{8}y\r\n");
    }

    #[test]
    fn a_cancelled_line_still_ends_its_row() {
        let cancel = Event::Key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));

        let (line, shown) = run(vec![key(KeyCode::Char('y'), KeyEventKind::Press), cancel]);

        assert_eq!(line, None);
        assert_eq!(shown, "y\r\n");
    }
}
