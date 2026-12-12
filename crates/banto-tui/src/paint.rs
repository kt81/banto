//! Paint a `vt100` screen into a ratatui buffer, one grid cell to one buffer
//! cell.
//!
//! Building a `Span` per grid cell and letting ratatui measure each one
//! independently put two width authorities in the same path, and they
//! disagreed: an emoji-presentation sequence was one column to `vt100` and two
//! to ratatui, so every column after one drifted and the child's repaints
//! landed on the wrong cells. Here the column count comes from `vt100` and is
//! handed to ratatui as [`CellDiffOption::ForcedWidth`], so there is no second
//! opinion left to disagree with — the width contract is structural here
//! rather than coincidental.
//!
//! Painting cells directly is also the only way to carry OSC 8 hyperlinks.
//! ratatui supports them by placing the escape inside a cell's own symbol
//! (`ratatui-core`'s `merge_diff_link` test), which a `Span` cannot express:
//! its grapheme iteration scatters the sequence, dropping the ESC as
//! zero-width and painting `]8;;http://...` as visible text.
//!
//! Every linked cell carries its own open and close around its glyph. A link
//! split over two cells (open here, close there) cannot survive ratatui: its
//! diff skips an unchanged cell, and a modal that clears part of the pane
//! overwrites cells one by one, so either end can reach the terminal without
//! the other and every cell printed after it is linked until something else
//! closes it. One symbol holding the whole pair cannot be split that way.
//! The cost is the URI repeated per cell, which [`split_link_cell`] lets the
//! sending side merge back into one open and one close per run.

use std::num::NonZeroU16;

use ratatui::buffer::{Buffer, CellDiffOption};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};

/// `ESC ]8;` — what every OSC 8 sequence starts with; the parameters and the
/// URI follow.
const OSC8_PREFIX: &str = "\u{1b}]8;";
/// `ESC \` — the string terminator. BEL also terminates an OSC, but ST is what
/// every terminal accepts and what the children banto hosts emit.
const ST: &str = "\u{1b}\u{5c}";
/// Closes the open hyperlink: an OSC 8 with empty parameters and an empty URI.
/// Public because the frame-end close the emporium appends must be this exact
/// sequence, not a second spelling of it.
pub const LINK_CLOSE: &str = "\u{1b}]8;;\u{1b}\u{5c}";

/// Paint `screen`'s visible grid into `area` of `buf`.
///
/// Rows and columns beyond `area` are dropped rather than wrapped: the caller
/// sized the pane, and a grid that outgrew it is mid-resize.
pub fn paint_screen(screen: &vt100::Screen, area: Rect, buf: &mut Buffer) {
    let (rows, cols) = screen.size();
    let (rows, cols) = (rows.get(), cols.get());
    for row in 0..rows.min(area.height) {
        for col in 0..cols.min(area.width) {
            let Some(cell) = screen.cell(row, col) else {
                continue;
            };
            // The wide glyph to its left already claimed this column, and
            // ratatui requires the trailing cell to be blank (`Buffer::diff`:
            // "no double-width cell is followed by a non-blank cell").
            if cell.is_wide_continuation() {
                let trailing = &mut buf[(area.x + col, area.y + row)];
                trailing.reset();
                // When something overdraws the glyph with narrower text, the
                // diff sends only the glyph's own cell, because this one is
                // blank before and after. ConPTY, measured, then keeps the
                // link on the orphaned half, and Windows Terminal draws a
                // dotted underline on a blank. ratatui re-sends the trailing
                // half itself only when the old glyph's style shows on a
                // blank (background, underline, ...), which a link inside the
                // symbol never does. A different `diff_option` makes the
                // cell differ, so it is re-sent as a plain blank. While the
                // glyph stays, its `ForcedWidth` skips this cell.
                if col > 0
                    && screen
                        .cell(row, col - 1)
                        .is_some_and(|lead| lead.hyperlink_id().is_some())
                {
                    trailing.set_diff_option(CellDiffOption::AlwaysUpdate);
                }
                continue;
            }

            let width = if cell.is_wide() { 2 } else { 1 };
            let glyph = if cell.has_contents() {
                cell.contents()
            } else {
                " "
            };
            let symbol = match cell.hyperlink_id().and_then(|id| screen.hyperlink(id)) {
                Some(link) => format!("{}{glyph}{LINK_CLOSE}", link_open(&link.uri)),
                None => glyph.to_string(),
            };

            let painted = &mut buf[(area.x + col, area.y + row)];
            painted.set_symbol(&symbol);
            painted.set_style(cell_style(cell));
            // Always forced, never inferred: the symbol may carry an escape
            // sequence, whose measured width is meaningless.
            painted.set_diff_option(CellDiffOption::ForcedWidth(
                NonZeroU16::new(width).expect("1 or 2"),
            ));
        }
    }
}

/// The opening OSC 8 for `uri`. The `id` is a hash of the URI alone: a terminal
/// treats cells opened with the same id as one link, which is what lets the
/// sending side drop the close/open between neighbours ([`split_link_cell`])
/// without the link changing. It must not come from a position or a per-frame
/// counter: a cell re-sent in a later frame has to open the same link as the
/// cells around it that were not.
fn link_open(uri: &str) -> String {
    // FNV-1a rather than `DefaultHasher`, whose output is not stable.
    let mut hash = 0x811c_9dc5_u32;
    for byte in uri.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    // Hex, because OSC 8 forbids `:` and `;` in an id.
    format!("{OSC8_PREFIX}id={hash:08x};{uri}{ST}")
}

/// A symbol [`paint_screen`] built for a linked cell, taken apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkCell<'a> {
    /// The opening sequence, `ESC ]8;id=…;<uri> ESC \`.
    pub open: &'a str,
    /// The glyph between the two.
    pub text: &'a str,
}

impl LinkCell<'_> {
    /// The symbol again, with the open and/or the close left out.
    pub fn compose(&self, keep_open: bool, keep_close: bool) -> String {
        format!(
            "{}{}{}",
            if keep_open { self.open } else { "" },
            self.text,
            if keep_close { LINK_CLOSE } else { "" },
        )
    }
}

/// Take a symbol apart if it has the form [`paint_screen`] gives a linked
/// cell; `None` for any other, including a bare open or a bare close, which
/// the painter never produces.
pub fn split_link_cell(symbol: &str) -> Option<LinkCell<'_>> {
    let rest = symbol.strip_prefix(OSC8_PREFIX)?;
    let open_len = OSC8_PREFIX.len() + rest.find(ST)? + ST.len();
    let (open, after) = symbol.split_at(open_len);
    let text = after.strip_suffix(LINK_CLOSE)?;
    Some(LinkCell { open, text })
}

fn cell_style(cell: &vt100::Cell) -> Style {
    let mut style = Style::default()
        .fg(conv_color(cell.fgcolor()))
        .bg(conv_color(cell.bgcolor()));
    if cell.bold() {
        style = style.add_modifier(Modifier::BOLD);
    }
    if cell.dim() {
        style = style.add_modifier(Modifier::DIM);
    }
    if cell.italic() {
        style = style.add_modifier(Modifier::ITALIC);
    }
    if cell.underline() {
        style = style.add_modifier(Modifier::UNDERLINED);
    }
    if cell.inverse() {
        style = style.add_modifier(Modifier::REVERSED);
    }
    style
}

fn conv_color(color: vt100::Color) -> Color {
    match color {
        vt100::Color::Default => Color::Reset,
        vt100::Color::Idx(i) => Color::Indexed(i),
        vt100::Color::Rgb(r, g, b) => Color::Rgb(r, g, b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nz(n: u16) -> NonZeroU16 {
        NonZeroU16::new(n).unwrap()
    }

    fn painted(bytes: &[u8], cols: u16) -> (Buffer, vt100::Parser) {
        let mut parser = vt100::Parser::new(nz(1), nz(cols), 0);
        parser.process(bytes);
        let area = Rect::new(0, 0, cols, 1);
        let mut buf = Buffer::empty(area);
        paint_screen(parser.screen(), area, &mut buf);
        (buf, parser)
    }

    /// The column a marker character lands in is the whole width contract:
    /// it must be the column `vt100` put it in, for every glyph class.
    fn marker_column(text: &str) -> u16 {
        let mut bytes = text.as_bytes().to_vec();
        bytes.push(b'Z');
        let (buf, _) = painted(&bytes, 20);
        (0..20)
            .find(|&c| buf[(c, 0)].symbol() == "Z")
            .expect("marker painted")
    }

    #[test]
    fn every_glyph_class_lands_where_vt100_put_it() {
        assert_eq!(marker_column("ab"), 2, "narrow");
        assert_eq!(marker_column("\u{1F4DB}"), 2, "emoji, wide on its own");
        assert_eq!(marker_column("\u{2733}\u{FE0F}"), 2, "emoji + VS16");
        assert_eq!(marker_column("\u{25B6}\u{FE0F}"), 2, "triangle + VS16");
        assert_eq!(marker_column("\u{2733}"), 1, "same base without VS16");
        assert_eq!(marker_column("\u{E0A0}"), 1, "private use area");
        assert_eq!(marker_column("\u{2591}"), 1, "shade");
        assert_eq!(marker_column("\u{958B}\u{767A}"), 4, "CJK run");
    }

    #[test]
    fn sgr_2_dim_reaches_the_buffer_as_the_dim_modifier() {
        // Claude Code's inline ghost/autosuggest text is rendered with SGR 2
        // (faint) in a naked terminal; vt100 models it on `Cell::dim`, so it
        // must survive into the painted cell rather than being dropped.
        let (buf, _) = painted(b"[2mdim[0mnormal", 10);
        assert!(buf[(0, 0)].style().add_modifier.contains(Modifier::DIM));
        assert!(!buf[(3, 0)].style().add_modifier.contains(Modifier::DIM));
    }

    #[test]
    fn a_wide_glyph_forces_two_columns_and_blanks_its_trailing_cell() {
        let (buf, _) = painted("\u{2733}\u{FE0F}".as_bytes(), 6);
        assert_eq!(
            buf[(0, 0)].diff_option,
            CellDiffOption::ForcedWidth(NonZeroU16::new(2).unwrap())
        );
        assert_eq!(
            buf[(1, 0)],
            ratatui::buffer::Cell::EMPTY,
            "ratatui requires the trailing cell of a wide glyph to be blank"
        );
    }

    #[test]
    fn every_cell_of_a_link_holds_its_own_open_and_close() {
        let (buf, _) = painted(b"\x1b]8;;https://example.com\x07abc\x1b]8;;\x07d", 10);
        let open = link_open("https://example.com");
        for (col, glyph) in ["a", "b", "c"].into_iter().enumerate() {
            assert_eq!(
                buf[(col as u16, 0)].symbol(),
                &format!("{open}{glyph}{LINK_CLOSE}"),
                "col {col}: a pair split across cells is what let a diff or an overdraw \
                 leave the terminal with a link nobody closed"
            );
        }
        assert_eq!(
            buf[(3, 0)].symbol(),
            "d",
            "text after the link carries no escape"
        );
    }

    #[test]
    fn a_link_reaching_the_right_edge_is_closed_on_its_own_cell() {
        let (buf, _) = painted(b"\x1b]8;;https://example.com\x07abc", 3);
        assert!(
            buf[(2, 0)].symbol().ends_with(LINK_CLOSE),
            "got {:?}",
            buf[(2, 0)].symbol()
        );
    }

    #[test]
    fn a_wide_linked_glyph_keeps_its_pair_and_its_two_columns() {
        let (buf, _) = painted(
            "\x1b]8;;https://example.com\x07\u{958B}\x1b]8;;\x07".as_bytes(),
            4,
        );
        assert_eq!(
            buf[(0, 0)].symbol(),
            &format!("{}\u{958B}{LINK_CLOSE}", link_open("https://example.com"))
        );
        assert_eq!(
            buf[(0, 0)].diff_option,
            CellDiffOption::ForcedWidth(NonZeroU16::new(2).unwrap())
        );
        assert_eq!(buf[(1, 0)].symbol(), " ", "the trailing half stays blank");
    }

    /// What the next frame sends over a screen that held `bytes`, once
    /// `overdraw` has been applied to the painted buffer the way a modal's
    /// `Clear` does.
    fn resent_after(bytes: &str, overdraw: impl Fn(&mut Buffer)) -> Vec<(u16, u16, String)> {
        let (before, _) = painted(bytes.as_bytes(), 4);
        let mut after = before.clone();
        overdraw(&mut after);
        before
            .diff(&after)
            .into_iter()
            .map(|(x, y, cell)| (x, y, cell.symbol().to_string()))
            .collect()
    }

    fn clear_both_columns(buf: &mut Buffer) {
        buf[(0, 0)].reset();
        buf[(1, 0)].reset();
    }

    #[test]
    fn overdrawing_a_linked_wide_glyph_resends_its_trailing_half_as_a_blank() {
        // ConPTY keeps the link on the half of a wide glyph that nothing
        // wrote over (measured), and Windows Terminal underlines the blank.
        let resent = resent_after(
            "\x1b]8;;https://example.com\x07\u{958B}\x1b]8;;\x07",
            clear_both_columns,
        );
        assert_eq!(
            resent,
            vec![(0, 0, " ".to_string()), (1, 0, " ".to_string())],
            "the blank over the trailing half has to reach the terminal too"
        );
    }

    #[test]
    fn a_wide_glyph_without_a_link_does_not_resend_its_trailing_half() {
        let resent = resent_after("\u{958B}", clear_both_columns);
        assert_eq!(resent, vec![(0, 0, " ".to_string())]);
    }

    #[test]
    fn a_linked_wide_glyph_left_alone_sends_nothing() {
        let resent = resent_after(
            "\x1b]8;;https://example.com\x07\u{958B}\x1b]8;;\x07",
            |_| {},
        );
        assert_eq!(resent, vec![]);
    }

    #[test]
    fn the_id_follows_the_uri_alone() {
        let a = link_open("https://example.com/a");
        assert_eq!(a, link_open("https://example.com/a"), "stable");
        assert_ne!(a, link_open("https://example.com/b"));
        let id = a
            .strip_prefix(OSC8_PREFIX)
            .and_then(|rest| rest.strip_prefix("id="))
            .and_then(|rest| rest.split(';').next())
            .expect("an id parameter");
        assert_eq!(id.len(), 8);
        assert!(id.chars().all(|c| c.is_ascii_hexdigit()), "got {id:?}");
        // The same link in two places is one link to the terminal.
        let (buf, _) = painted(
            b"\x1b]8;;https://example.com/a\x07x\x1b]8;;\x07 \x1b]8;;https://example.com/a\x07y",
            6,
        );
        assert_eq!(
            split_link_cell(buf[(0, 0)].symbol()).unwrap().open,
            split_link_cell(buf[(2, 0)].symbol()).unwrap().open
        );
    }

    #[test]
    fn split_link_cell_takes_a_painted_symbol_apart_and_puts_it_back() {
        let (buf, _) = painted(b"\x1b]8;;https://example.com\x07a", 2);
        let symbol = buf[(0, 0)].symbol();
        let parts = split_link_cell(symbol).expect("a link cell");
        assert_eq!(parts.text, "a");
        assert_eq!(parts.open, link_open("https://example.com"));
        assert_eq!(parts.compose(true, true), symbol);
        assert_eq!(parts.compose(false, true), format!("a{LINK_CLOSE}"));
        assert_eq!(parts.compose(true, false), format!("{}a", parts.open));
        assert_eq!(parts.compose(false, false), "a");
    }

    #[test]
    fn split_link_cell_refuses_what_the_painter_never_makes() {
        let open = link_open("https://example.com");
        assert_eq!(split_link_cell("a"), None);
        assert_eq!(split_link_cell(" "), None);
        assert_eq!(split_link_cell(&format!("{open}a")), None, "bare open");
        assert_eq!(
            split_link_cell(&format!("a{LINK_CLOSE}")),
            None,
            "bare close"
        );
        assert_eq!(split_link_cell(LINK_CLOSE), None);
    }

    #[test]
    fn unlinked_text_carries_no_escape_at_all() {
        let (buf, _) = painted(b"plain", 8);
        for c in 0..5 {
            assert!(
                !buf[(c, 0)].symbol().contains('\u{1b}'),
                "col {c} should be bare"
            );
        }
    }

    /// A child that opens a link and never closes it. `vt100` keeps the link
    /// apart from the SGR attributes (as tmux does: its `SGR 0` resets the pen but
    /// keeps the link), so `SGR 0` does not end it:
    /// text written after it, on later rows too, stays linked until an OSC 8 close
    /// or a full reset. The link reaches only the cells the child wrote, because
    /// every linked cell closes itself in the painter: nothing is left open for the
    /// terminal, and no cell of the sidebar or the footer is touched.
    #[test]
    fn a_link_the_child_never_closes_runs_on_in_its_own_cells_and_no_further() {
        let area = Rect::new(0, 0, 6, 4);
        let mut parser = vt100::Parser::new(nz(4), nz(6), 0);
        let paint = |parser: &vt100::Parser| {
            let mut buf = Buffer::empty(area);
            paint_screen(parser.screen(), area, &mut buf);
            buf
        };
        let linked = |buf: &Buffer, x: u16, y: u16| buf[(x, y)].symbol().contains('\u{1b}');

        parser.process(b"\x1b]8;;https://example.com\x07ab\x1b[0m\r\ncd");
        let buf = paint(&parser);
        for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            assert!(linked(&buf, x, y), "({x},{y}) was written under the link");
            assert!(
                buf[(x, y)].symbol().ends_with(LINK_CLOSE),
                "({x},{y}) closes itself"
            );
        }
        for (x, y) in [(2, 0), (5, 0), (2, 1), (0, 2), (5, 3)] {
            assert!(!linked(&buf, x, y), "({x},{y}) was never written");
        }

        // Erasing the screen unlinks what was there, not what comes next.
        parser.process(b"\x1b[2J\x1b[Hx");
        let buf = paint(&parser);
        assert!(
            linked(&buf, 0, 0),
            "text after an erase is still under the link"
        );
        assert!(!linked(&buf, 1, 0));
        assert!(!linked(&buf, 0, 1), "the erased cells carry no link");

        // The alternate screen shares the link state: it is not left behind.
        parser.process(b"\x1b[?1049h\x1b[Hy");
        assert!(
            linked(&paint(&parser), 0, 0),
            "the link survives a screen switch"
        );

        // Only an OSC 8 close or a full reset ends it.
        parser.process(b"\x1b]8;;\x07z");
        assert!(!linked(&paint(&parser), 1, 0), "an OSC 8 close ends it");
        parser.process(b"\x1b]8;;https://example.com\x07\x1bcw");
        assert!(!linked(&paint(&parser), 0, 0), "RIS ends it");
    }
}
