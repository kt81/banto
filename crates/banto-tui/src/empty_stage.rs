//! The panel that stands where a pane would be while the stage is empty: the
//! hints for what to do next, and above them, when the pane that last left the
//! stage failed, what it printed as it ended.
//!
//! The words are the process's own, kept as a value when it ended and drawn here
//! as plain text: wrapped at the panel's width and never longer than the panel is
//! tall, because the hints under them are what the operator needs next and must
//! not be pushed out of the panel by a long error.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthChar;

use banto_core::display_text::cap_zero_width_runs;
use banto_core::engine::EndedPanel;

/// What the panel tells the operator to do, one line each.
const HINTS: [&str; 2] = [
    "Select a session and press Enter.",
    "B brigade/disband \u{b7} q/Esc quit.",
];

/// Columns the words are indented under their heading.
const INDENT: usize = 2;

/// The panel's rows as text, for a panel `width` columns wide and `height` rows
/// tall: the heading and the words when there is something to say and room for it
/// with the hints, then a blank row and the hints. Where the words do not all
/// fit, the last row that does is `…` so that they do not read as complete; where
/// not even the heading and one row fit above the hints, the hints stand alone.
pub fn empty_stage_lines(ended: Option<&EndedPanel>, width: u16, height: u16) -> Vec<String> {
    layout(ended, width, height).1
}

/// [`empty_stage_lines`] with the number of rows at the top that are the heading.
fn layout(ended: Option<&EndedPanel>, width: u16, height: u16) -> (usize, Vec<String>) {
    let hints = HINTS.iter().map(|hint| hint.to_string());
    let Some(ended) = ended else {
        return (0, hints.collect());
    };
    let width = usize::from(width).max(1);
    let heading = wrap(
        &format!("{} {}. It printed:", ended.name, ended.said),
        width,
    );
    let indented = width.saturating_sub(INDENT).max(1);
    let words: Vec<String> = ended
        .lines
        .iter()
        .flat_map(|line| wrap(line, indented))
        .map(|row| format!("{}{row}", " ".repeat(INDENT.min(width - 1))))
        .collect();

    // The blank row between the words and the hints, and the hints themselves.
    let reserved = 1 + HINTS.len();
    let room = usize::from(height).saturating_sub(heading.len() + reserved);
    if room == 0 || words.is_empty() {
        return (0, hints.collect());
    }
    let heading_rows = heading.len();
    let mut rows = heading;
    if words.len() <= room {
        rows.extend(words);
    } else {
        rows.extend(words.into_iter().take(room - 1));
        rows.push(format!("{}\u{2026}", " ".repeat(INDENT.min(width - 1))));
    }
    rows.push(String::new());
    rows.extend(hints);
    (heading_rows, rows)
}

/// `text` cut into rows of at most `width` display columns, at a column and not
/// at a word: what a program printed is shown as it came. Control characters,
/// which no terminal draws as text, are left out, and a run of zero-width ones is
/// capped as everywhere else the child's text is drawn.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let text = cap_zero_width_runs(text);
    let mut rows = Vec::new();
    let mut row = String::new();
    let mut used = 0;
    for c in text.chars().filter(|c| !c.is_control()) {
        let columns = c.width().unwrap_or(0);
        if used + columns > width && !row.is_empty() {
            rows.push(std::mem::take(&mut row));
            used = 0;
        }
        row.push(c);
        used += columns;
    }
    if !row.is_empty() || rows.is_empty() {
        rows.push(row);
    }
    rows
}

/// Draws the panel into `area`: the heading in bold, the words as they were
/// printed, the hints as they always were.
pub fn render_empty_stage(frame: &mut Frame, ended: Option<&EndedPanel>, area: Rect) {
    let (heading_rows, rows) = layout(ended, area.width, area.height);
    let lines: Vec<Line> = rows
        .into_iter()
        .enumerate()
        .map(|(index, row)| {
            if index < heading_rows {
                Line::styled(row, Style::default().add_modifier(Modifier::BOLD))
            } else {
                Line::raw(row)
            }
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), area);
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;

    fn ended(lines: &[&str]) -> EndedPanel {
        EndedPanel {
            name: "my session".to_string(),
            said: "exited with code 1".to_string(),
            lines: lines.iter().map(|line| line.to_string()).collect(),
        }
    }

    #[test]
    fn with_nothing_ended_the_panel_is_the_hints() {
        assert_eq!(
            empty_stage_lines(None, 80, 20),
            [
                "Select a session and press Enter.",
                "B brigade/disband \u{b7} q/Esc quit."
            ]
        );
    }

    #[test]
    fn the_words_stand_above_the_hints_under_their_heading() {
        let ended = ended(&["error: unexpected argument", "Usage: codex [OPTIONS]"]);
        assert_eq!(
            empty_stage_lines(Some(&ended), 80, 20),
            [
                "my session exited with code 1. It printed:",
                "  error: unexpected argument",
                "  Usage: codex [OPTIONS]",
                "",
                "Select a session and press Enter.",
                "B brigade/disband \u{b7} q/Esc quit.",
            ]
        );
    }

    #[test]
    fn a_long_line_wraps_at_the_width_and_loses_nothing() {
        let ended = ended(&["abcdefghijklmnopqrstuvwxyz"]);
        let rows = empty_stage_lines(Some(&ended), 12, 30);
        let words: String = rows
            .iter()
            .skip(4)
            .take_while(|row| !row.is_empty())
            .map(|row| row.trim_start())
            .collect();
        assert_eq!(words, "abcdefghijklmnopqrstuvwxyz");
        // The hints are not wrapped (they never were): the area clips them.
        assert!(
            rows.iter()
                .take_while(|row| !row.is_empty())
                .all(|row| row.chars().count() <= 12),
            "{rows:?}"
        );
    }

    #[test]
    fn wide_characters_are_counted_in_columns() {
        let ended = ended(&["\u{3042}\u{3044}\u{3046}\u{3048}\u{304a}\u{304b}"]);
        let rows = empty_stage_lines(Some(&ended), 8, 30);
        for row in rows.iter().take_while(|row| !row.is_empty()) {
            let columns: usize = row.chars().map(|c| c.width().unwrap_or(0)).sum();
            assert!(columns <= 8, "{row:?} is {columns} columns");
        }
    }

    #[test]
    fn what_does_not_fit_is_marked_and_the_hints_stay() {
        let ended = ended(&["one", "two", "three", "four", "five", "six"]);
        // 1 heading + 2 words + `…` + blank + 2 hints.
        let rows = empty_stage_lines(Some(&ended), 80, 7);
        assert_eq!(
            rows,
            [
                "my session exited with code 1. It printed:",
                "  one",
                "  two",
                "  \u{2026}",
                "",
                "Select a session and press Enter.",
                "B brigade/disband \u{b7} q/Esc quit.",
            ]
        );
    }

    #[test]
    fn a_panel_too_small_for_the_words_shows_the_hints_alone() {
        let ended = ended(&["one"]);
        for height in 0..=4 {
            assert_eq!(
                empty_stage_lines(Some(&ended), 80, height),
                empty_stage_lines(None, 80, height),
                "height {height}"
            );
        }
    }

    #[test]
    fn control_characters_in_what_a_process_printed_are_not_drawn() {
        let ended = ended(&["red \u{1b}[31mtext\u{7} here"]);
        let rows = empty_stage_lines(Some(&ended), 80, 20);
        assert_eq!(rows[1], "  red [31mtext here");
    }

    #[test]
    fn no_size_makes_it_panic_and_the_drawn_rows_never_leave_the_area() {
        let ended = ended(&[
            "a rather long line of words that will have to wrap in a narrow panel",
            "\u{3042}\u{3044}\u{3046}\u{3048}\u{304a}",
            "",
        ]);
        for width in 0..=40u16 {
            for height in 0..=14u16 {
                let mut terminal = Terminal::new(TestBackend::new(width.max(1), height.max(1)))
                    .expect("a test terminal");
                terminal
                    .draw(|frame| {
                        let area = Rect::new(0, 0, width, height);
                        render_empty_stage(frame, Some(&ended), area);
                    })
                    .expect("draw");
            }
        }
    }

    #[test]
    fn the_heading_is_bold_and_the_words_are_not() {
        let ended = ended(&["boom"]);
        let mut terminal = Terminal::new(TestBackend::new(60, 8)).expect("a test terminal");
        terminal
            .draw(|frame| render_empty_stage(frame, Some(&ended), frame.area()))
            .expect("draw");
        let buffer = terminal.backend().buffer();
        assert!(buffer[(0, 0)].modifier.contains(Modifier::BOLD));
        assert!(!buffer[(2, 1)].modifier.contains(Modifier::BOLD));
        assert_eq!(buffer[(2, 1)].symbol(), "b");
    }
}
