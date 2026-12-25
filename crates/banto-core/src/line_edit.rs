//! One line typed at a prompt: the text so far, and what a key does to it and to
//! the screen. Editing is at the end only, with no arrows and no history.
//!
//! banto does this itself under Unix because a terminal that was not told its input
//! is UTF-8 (no `iutf8`) takes one byte of a character back on a Backspace, and leaves bytes
//! that are no text.

use unicode_width::UnicodeWidthChar;

use crate::input::{KeyCode, KeyEvent};

/// What one key did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Nothing,
    /// Write this at the cursor.
    Echo(char),
    /// Blank this many columns before the cursor and move back over them.
    Erase(usize),
    /// Enter: the line, without its end. The buffer is empty again.
    Finished(String),
    Cancelled,
}

#[derive(Debug, Default)]
pub struct LineBuffer {
    text: String,
}

impl LineBuffer {
    pub fn key(&mut self, key: KeyEvent) -> Step {
        // Both at once is how Windows reports AltGr, which types `\` and `@` on
        // some layouts.
        let control = key.modifiers.ctrl && !key.modifiers.alt;
        let alt = key.modifiers.alt && !key.modifiers.ctrl;
        match key.code {
            KeyCode::Enter => self.finish(),
            KeyCode::Backspace => self.backspace(),
            // Raw mode reports the byte 0x0A as Ctrl+J and 0x08 as Ctrl+H.
            KeyCode::Char('j') if control => self.finish(),
            KeyCode::Char('h') if control => self.backspace(),
            KeyCode::Char('u') if control => {
                let columns = self.text.chars().map(width).sum();
                self.text.clear();
                erase(columns)
            }
            KeyCode::Char('c') if control => Step::Cancelled,
            KeyCode::Char('d') if control && self.text.is_empty() => Step::Cancelled,
            KeyCode::Char(c) if !control && !alt && !c.is_control() => {
                self.text.push(c);
                Step::Echo(c)
            }
            _ => Step::Nothing,
        }
    }

    fn finish(&mut self) -> Step {
        Step::Finished(std::mem::take(&mut self.text))
    }

    /// Takes characters off the end until one that fills a column has gone, so
    /// that a combining mark goes with its base.
    fn backspace(&mut self) -> Step {
        while let Some(c) = self.text.pop() {
            if width(c) > 0 {
                return erase(width(c));
            }
        }
        Step::Nothing
    }
}

fn erase(columns: usize) -> Step {
    if columns == 0 {
        Step::Nothing
    } else {
        Step::Erase(columns)
    }
}

fn width(c: char) -> usize {
    c.width().unwrap_or(0)
}

#[cfg(test)]
mod tests;
