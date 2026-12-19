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
use unicode_width::UnicodeWidthStr;

use banto_core::display_text::{display_safe, shorten_to_columns};
use banto_core::engine::EndedPanel;
use banto_core::reading::wrap_to_width;

/// What the panel tells the operator to do, one line each.
const HINTS: [&str; 2] = [
    "Select a session and press Enter.",
    "B brigade/disband \u{b7} q/Esc quit.",
];

/// Columns the words are indented under their heading, when the panel is wide
/// enough to leave the words [`NARROWEST`] of their own.
const INDENT: usize = 2;

/// The least width the words are drawn in: a wide character is two columns, and a
/// row narrower than that could only hold a cluster wider than itself.
const NARROWEST: usize = 2;

/// The panel's rows as text, for a panel `width` columns wide and `height` rows
/// tall: the heading (one row, its name cut with `…` where it is long), the words,
/// a blank row and the hints. The words take what is left of the height after the
/// heading and the hints, and end in `…` where they do not all fit, so that they do
/// not read as complete; where nothing is left for them, or the panel is too
/// narrow for any, the hints stand alone.
pub fn empty_stage_lines(ended: Option<&EndedPanel>, width: u16, height: u16) -> Vec<String> {
    layout(ended, width, height).1
}

/// [`empty_stage_lines`] with the number of rows at the top that are the heading.
fn layout(ended: Option<&EndedPanel>, width: u16, height: u16) -> (usize, Vec<String>) {
    let hints = || HINTS.iter().map(|hint| hint.to_string());
    let Some(ended) = ended else {
        return (0, hints().collect());
    };
    let width = usize::from(width);
    // The blank row between the words and the hints, the hints, and the heading.
    let room = usize::from(height).saturating_sub(1 + HINTS.len() + 1);
    if width < NARROWEST || room == 0 {
        return (0, hints().collect());
    }
    // Under an indent the words keep at least NARROWEST columns; below that the
    // indent is what goes.
    let indent = if width >= INDENT + NARROWEST {
        INDENT
    } else {
        0
    };
    let words: Vec<String> = ended
        .lines
        .iter()
        .map(|line| display_safe(line))
        .flat_map(|line| wrap_to_width(&line, width - indent))
        .filter(|row| !row.trim().is_empty())
        .map(|row| format!("{}{row}", " ".repeat(indent)))
        .collect();
    if words.is_empty() {
        return (0, hints().collect());
    }

    let mut rows = vec![heading(ended, width)];
    if words.len() <= room {
        rows.extend(words);
    } else {
        rows.extend(words.into_iter().take(room - 1));
        rows.push(format!("{}\u{2026}", " ".repeat(indent)));
    }
    rows.push(String::new());
    rows.extend(hints());
    (1, rows)
}

/// `<name> <said>. It printed:` in one row of `width` columns: what is cut, when it
/// does not fit, is the name (which a title can make as long as it likes) and not
/// how the pane ended.
fn heading(ended: &EndedPanel, width: usize) -> String {
    let name = display_safe(&ended.name);
    let rest = format!(" {}. It printed:", ended.said);
    let room = width.saturating_sub(rest.width());
    if name.width() <= room {
        format!("{name}{rest}")
    } else if room >= 2 {
        format!("{}{rest}", shorten_to_columns(&name, room))
    } else {
        shorten_to_columns(rest.trim_start(), width)
    }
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

    /// What a terminal of `width` x `height` shows of the panel, row by row: the
    /// symbols of the cells drawn, a wide character's second cell not counted.
    fn drawn(ended: &EndedPanel, width: u16, height: u16) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("a test terminal");
        terminal
            .draw(|frame| render_empty_stage(frame, Some(ended), frame.area()))
            .expect("draw");
        let buffer = terminal.backend().buffer();
        (0..height)
            .map(|y| {
                let mut row = String::new();
                let mut x = 0;
                while x < width {
                    let symbol = buffer[(x, y)].symbol();
                    row.push_str(symbol);
                    x += u16::try_from(symbol.width().max(1)).unwrap_or(1);
                }
                row.trim_end().to_string()
            })
            .collect()
    }

    fn columns(row: &str) -> usize {
        row.width()
    }

    const HINT_ROWS: [&str; 2] = [
        "Select a session and press Enter.",
        "B brigade/disband \u{b7} q/Esc quit.",
    ];

    #[test]
    fn with_nothing_ended_the_panel_is_the_hints() {
        assert_eq!(empty_stage_lines(None, 80, 20), HINT_ROWS);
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
        let rows = drawn(&ended, 12, 30);
        let words: String = rows[1..]
            .iter()
            .take_while(|row| !row.is_empty())
            .map(|row| row.trim_start())
            .collect();
        assert_eq!(words, "abcdefghijklmnopqrstuvwxyz");
        assert!(rows.iter().all(|row| columns(row) <= 12), "{rows:?}");
    }

    #[test]
    fn a_long_name_is_cut_in_the_heading_and_the_words_still_get_their_rows() {
        let mut ended = ended(&["error: login required", "run `agent login` first"]);
        ended.name = "a title that the operator wrote and that goes on and on ".repeat(3);
        let rows = drawn(&ended, 50, 8);
        assert!(
            rows[0].ends_with("\u{2026} exited with code 1. It printed:"),
            "the name is cut and the rest of the sentence is whole: {:?}",
            rows[0]
        );
        assert_eq!(columns(&rows[0]), 50, "{:?}", rows[0]);
        assert_eq!(rows[1], "  error: login required");
        assert_eq!(rows[2], "  run `agent login` first");
        assert_eq!(rows[4], "Select a session and press Enter.");

        // Where not even the end of the sentence fits, it is the sentence that is
        // cut, and the words still have their rows.
        let rows = drawn(&ended, 30, 8);
        assert!(
            columns(&rows[0]) <= 30 && rows[0].ends_with('\u{2026}'),
            "{:?}",
            rows[0]
        );
        assert_eq!(rows[1], "  error: login required");
    }

    #[test]
    fn a_heading_that_is_longer_than_the_width_is_cut_to_it() {
        let ended = ended(&["words"]);
        for width in 2..=40u16 {
            let rows = drawn(&ended, width, 8);
            assert!(
                columns(&rows[0]) <= usize::from(width),
                "width {width}: {:?}",
                rows[0]
            );
        }
    }

    #[test]
    fn wide_characters_are_drawn_whole_at_a_narrow_width() {
        let ended = ended(&["\u{3042}\u{3044}\u{3046}\u{3048}\u{304a}"]);
        // Room for two of them in a row, then for one: with the indent gone.
        let rows = drawn(&ended, 6, 12);
        assert_eq!(
            &rows[1..4],
            ["  \u{3042}\u{3044}", "  \u{3046}\u{3048}", "  \u{304a}"]
        );
        let rows = drawn(&ended, 3, 12);
        let shown: String = rows
            .iter()
            .filter(|row| row.chars().any(|c| ('\u{3041}'..='\u{3093}').contains(&c)))
            .cloned()
            .collect();
        assert_eq!(
            shown, "\u{3042}\u{3044}\u{3046}\u{3048}\u{304a}",
            "{rows:?}"
        );
        assert!(rows.iter().all(|row| columns(row) <= 3), "{rows:?}");
    }

    #[test]
    fn under_two_columns_no_words_are_drawn() {
        let ended = ended(&["\u{3042}"]);
        let rows = drawn(&ended, 1, 12);
        assert!(rows.iter().all(|row| !row.contains('\u{3042}')), "{rows:?}");
    }

    #[test]
    fn a_combining_mark_and_a_flag_are_never_split_from_what_they_belong_to() {
        let marks = "e\u{301}".repeat(5);
        let rows = drawn(&ended(&[&marks]), 6, 12);
        // The indent leaves four columns: four letters with their accents, then one.
        assert_eq!(
            &rows[1..3],
            ["  e\u{301}e\u{301}e\u{301}e\u{301}", "  e\u{301}"]
        );

        let flags = "\u{1f1ef}\u{1f1f5}".repeat(3);
        let rows = drawn(&ended(&[&flags]), 5, 12);
        // Three columns of room: one flag (two columns) to a row, each whole.
        let flag_rows: Vec<&String> = rows
            .iter()
            .filter(|row| row.contains('\u{1f1ef}'))
            .collect();
        assert_eq!(flag_rows.len(), 3, "{rows:?}");
        assert!(
            flag_rows.iter().all(|row| row
                .chars()
                .filter(|c| ('\u{1f1e6}'..='\u{1f1ff}').contains(c))
                .count()
                == 2),
            "{rows:?}"
        );
    }

    #[test]
    fn what_does_not_fit_is_marked_and_the_hints_stay() {
        let ended = ended(&["one", "two", "three", "four", "five", "six"]);
        // 1 heading + 2 words + `\u{2026}` + blank + 2 hints.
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
                HINT_ROWS,
                "height {height}"
            );
        }
        // And one row more is the heading and the first line.
        assert_eq!(empty_stage_lines(Some(&ended), 80, 5).len(), 5);
        assert_eq!(empty_stage_lines(Some(&ended), 80, 5)[1], "  one");
    }

    #[test]
    fn control_characters_in_what_a_process_printed_are_not_drawn() {
        let ended = ended(&["red \u{1b}[31mtext\u{7} here"]);
        let rows = empty_stage_lines(Some(&ended), 80, 20);
        assert_eq!(rows[1], "  red [31mtext here");
    }

    #[test]
    fn no_size_makes_it_panic_and_no_row_is_wider_than_the_panel() {
        let ended = ended(&[
            "a rather long line of words that will have to wrap in a narrow panel",
            "\u{3042}\u{3044}\u{3046}\u{3048}\u{304a}",
            "e\u{301}\u{1f1ef}\u{1f1f5}",
            "",
        ]);
        for width in 1..=40u16 {
            for height in 1..=14u16 {
                let rows = drawn(&ended, width, height);
                // The words and the heading, which are the panel's own to fit: the
                // hints are the old fixed text and the area clips them.
                for row in rows.iter().take_while(|row| !row.is_empty()) {
                    assert!(
                        columns(row) <= usize::from(width),
                        "{width}x{height}: {row:?}"
                    );
                }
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
