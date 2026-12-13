//! The sending half of OSC 8 hyperlinks.
//!
//! `banto_tui::paint` gives every linked cell its own open and close, so no
//! diff or overdraw can leave a link half-sent. Sent as they are, though, a
//! run of `n` cells repeats the URI `n` times, and for a long URL that is
//! quadratic in the URL. This backend sits between the timing wrapper and
//! the crossterm backend and folds each run of neighbours that were opened
//! with the same sequence back into one open and one close.
//!
//! It merges only where ratatui's crossterm backend moves no cursor: the
//! next cell on the same row, one column on (`ratatui-crossterm`'s `draw`
//! emits a `MoveTo` unless the previous cell was at `x - 1`). Then no
//! correctness rests on a link surviving a cursor move, which is unverified
//! across terminals. A gap in the diff or another row ends the run, and so
//! does a double-width glyph: the cell after it is two columns on, and the
//! backend moves the cursor there. Each such glyph keeps its own open and
//! close.
//!
//! The last cell of a draw call always keeps its close: the draw ends
//! with no link open however the diff fell.

use std::borrow::Cow;

use banto_tui::paint::{LinkCell, split_link_cell};
use ratatui::backend::{Backend, ClearType, WindowSize};
use ratatui::buffer::Cell;
use ratatui::layout::{Position, Size};

pub struct LinkMergeBackend<B> {
    inner: B,
}

impl<B> LinkMergeBackend<B> {
    pub fn new(inner: B) -> Self {
        Self { inner }
    }
}

/// Fold each run of adjacent same-link cells into one open and one close.
///
/// Borrows every cell it does not change, so a frame without links costs one
/// scan and no copy.
fn merge_link_runs<'a>(cells: &[(u16, u16, &'a Cell)]) -> Vec<(u16, u16, Cow<'a, Cell>)> {
    let parts: Vec<Option<LinkCell<'a>>> = cells
        .iter()
        .map(|(_, _, cell)| split_link_cell(cell.symbol()))
        .collect();
    // Whether cell `i` continues the run cell `i - 1` is in.
    let continues = |i: usize| -> bool {
        let (Some(prev), Some(this)) = (i.checked_sub(1).and_then(|p| parts[p]), parts[i]) else {
            return false;
        };
        let (px, py, _) = cells[i - 1];
        let (x, y, _) = cells[i];
        // The condition under which the crossterm backend prints without a
        // `MoveTo`. After a wide glyph the next cell is at `px + 2`, so it
        // never joins.
        y == py && u32::from(x) == u32::from(px) + 1 && prev.open == this.open
    };

    cells
        .iter()
        .enumerate()
        .map(|(i, &(x, y, cell))| {
            let Some(link) = parts[i] else {
                return (x, y, Cow::Borrowed(cell));
            };
            let keep_open = !continues(i);
            let keep_close = i + 1 >= cells.len() || !continues(i + 1);
            if keep_open && keep_close {
                return (x, y, Cow::Borrowed(cell));
            }
            let mut merged = cell.clone();
            merged.set_symbol(&link.compose(keep_open, keep_close));
            (x, y, Cow::Owned(merged))
        })
        .collect()
}

impl<B: Backend> Backend for LinkMergeBackend<B> {
    type Error = B::Error;

    fn draw<'a, I>(&mut self, content: I) -> Result<(), Self::Error>
    where
        I: Iterator<Item = (u16, u16, &'a Cell)>,
    {
        let cells: Vec<_> = content.collect();
        // The symbols are `ESC`-led only for a link. Without one the call goes
        // down unchanged, so a frame with no link is byte-for-byte what it
        // was before this backend existed.
        if !cells
            .iter()
            .any(|(_, _, cell)| cell.symbol().starts_with('\u{1b}'))
        {
            return self.inner.draw(cells.into_iter());
        }
        let merged = merge_link_runs(&cells);
        self.inner
            .draw(merged.iter().map(|(x, y, cell)| (*x, *y, cell.as_ref())))
    }

    fn append_lines(&mut self, n: u16) -> Result<(), Self::Error> {
        self.inner.append_lines(n)
    }

    fn hide_cursor(&mut self) -> Result<(), Self::Error> {
        self.inner.hide_cursor()
    }

    fn show_cursor(&mut self) -> Result<(), Self::Error> {
        self.inner.show_cursor()
    }

    fn get_cursor_position(&mut self) -> Result<Position, Self::Error> {
        self.inner.get_cursor_position()
    }

    fn set_cursor_position<P: Into<Position>>(&mut self, position: P) -> Result<(), Self::Error> {
        self.inner.set_cursor_position(position)
    }

    fn clear(&mut self) -> Result<(), Self::Error> {
        self.inner.clear()
    }

    fn clear_region(&mut self, clear_type: ClearType) -> Result<(), Self::Error> {
        self.inner.clear_region(clear_type)
    }

    fn size(&self) -> Result<Size, Self::Error> {
        self.inner.size()
    }

    fn window_size(&mut self) -> Result<WindowSize, Self::Error> {
        self.inner.window_size()
    }

    fn flush(&mut self) -> Result<(), Self::Error> {
        self.inner.flush()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::io::{self, Write};
    use std::rc::Rc;
    use std::time::Instant;

    use banto_core::app::Modal;
    use banto_tui::paint::{LINK_CLOSE, paint_screen, split_link_cell};
    use banto_tui::render_modal::{modal_area, modal_clear_area, render_modal};
    use ratatui::backend::CrosstermBackend;
    use ratatui::buffer::Buffer;
    use ratatui::layout::{Position, Rect};
    use ratatui::{Terminal, TerminalOptions, Viewport};
    use unicode_width::UnicodeWidthChar;

    use super::*;

    const W: u16 = 120;
    const H: u16 = 40;

    fn nz(n: u16) -> std::num::NonZeroU16 {
        std::num::NonZeroU16::new(n).unwrap()
    }

    #[derive(Clone)]
    struct Shared(Rc<RefCell<Vec<u8>>>);

    impl Write for Shared {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.borrow_mut().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// A terminal that keeps an OSC 8 link open across SGR, as Windows
    /// Terminal does (it does not end a link on `SGR 0`, and ratatui sends one
    /// after every draw). banto's `vt100` keeps the link apart from the SGR
    /// attributes too, so the model is not a stricter terminal than the pane's
    /// own emulator, only the host's. It follows only what ratatui-crossterm emits
    /// (absolute cursor moves, printed text, OSC 8) and remembers, per screen
    /// cell, the character last printed there and the link that was open.
    struct Model {
        cells: Vec<(char, Option<String>)>,
        row: usize,
        col: usize,
        link: Option<String>,
    }

    impl Model {
        fn new() -> Self {
            Self {
                cells: vec![(' ', None); usize::from(W) * usize::from(H)],
                row: 0,
                col: 0,
                link: None,
            }
        }

        fn feed(&mut self, bytes: &[u8]) {
            let text = String::from_utf8_lossy(bytes);
            let chars: Vec<char> = text.chars().collect();
            let mut i = 0;
            while i < chars.len() {
                match (chars[i], chars.get(i + 1)) {
                    ('\u{1b}', Some('[')) => {
                        let mut j = i + 2;
                        while j < chars.len() && !('@'..='~').contains(&chars[j]) {
                            j += 1;
                        }
                        if chars.get(j) == Some(&'H') {
                            let params: String = chars[i + 2..j].iter().collect();
                            let mut it = params.split(';').map(|v| v.parse::<usize>().ok());
                            self.row = it.next().flatten().unwrap_or(1) - 1;
                            self.col = it.next().flatten().unwrap_or(1) - 1;
                        }
                        i = j + 1;
                    }
                    ('\u{1b}', Some(']')) => {
                        let mut j = i + 2;
                        let mut body = String::new();
                        while j < chars.len() {
                            if chars[j] == '\u{1b}' && chars.get(j + 1) == Some(&'\u{5c}') {
                                j += 2;
                                break;
                            }
                            if chars[j] == '\u{7}' {
                                j += 1;
                                break;
                            }
                            body.push(chars[j]);
                            j += 1;
                        }
                        if let Some(rest) = body.strip_prefix("8;") {
                            let uri = rest.split_once(';').map_or("", |(_, uri)| uri);
                            self.link = (!uri.is_empty()).then(|| uri.to_string());
                        }
                        i = j;
                    }
                    ('\u{1b}', _) => i += 2,
                    (c, _) => {
                        let width = c.width().unwrap_or(0);
                        if width > 0 && self.row < usize::from(H) && self.col < usize::from(W) {
                            let at = self.row * usize::from(W) + self.col;
                            self.cells[at] = (c, self.link.clone());
                            if width == 2 && self.col + 1 < usize::from(W) {
                                self.cells[at + 1] = ('\0', self.link.clone());
                            }
                            self.col += width;
                        }
                        i += 1;
                    }
                }
            }
        }
    }

    /// A pane's text goes through `paint_screen` and (optionally) a modal on
    /// top of it, into a ratatui terminal whose bytes feed [`Model`].
    struct Rig<B: Backend<Error = io::Error>> {
        term: Terminal<B>,
        out: Shared,
        model: Model,
        pane: vt100::Parser,
        sidebar: u16,
    }

    fn merged_rig(sidebar: u16) -> Rig<LinkMergeBackend<CrosstermBackend<Shared>>> {
        Rig::new(sidebar, |out| {
            LinkMergeBackend::new(CrosstermBackend::new(out))
        })
    }

    fn plain_rig(sidebar: u16) -> Rig<CrosstermBackend<Shared>> {
        Rig::new(sidebar, CrosstermBackend::new)
    }

    impl<B: Backend<Error = io::Error>> Rig<B> {
        fn new(sidebar: u16, backend: impl FnOnce(Shared) -> B) -> Self {
            let out = Shared(Rc::new(RefCell::new(Vec::new())));
            let term = Terminal::with_options(
                backend(out.clone()),
                TerminalOptions {
                    viewport: Viewport::Fixed(Rect::new(0, 0, W, H)),
                },
            )
            .unwrap();
            Self {
                term,
                out,
                model: Model::new(),
                pane: vt100::Parser::new(nz(H), nz(W - sidebar), 0),
                sidebar,
            }
        }

        /// `text` at (`row`, `col`) of the pane, 0-based.
        fn put(&mut self, row: u16, col: u16, text: &str) {
            let at = format!("\u{1b}[{};{}H", row + 1, col + 1);
            self.pane.process(at.as_bytes());
            self.pane.process(text.as_bytes());
        }

        /// Draw one frame and return the bytes it sent, checking what the
        /// terminal now shows against what the pane and the modal say.
        ///
        /// No frame-end close is appended, on purpose: the property is that a
        /// draw closes its own links. The close `event_loop` adds after it is
        /// insurance, and would hide exactly the failure this looks for.
        fn frame(&mut self, modal: Option<&Modal>) -> Vec<u8> {
            let area = Rect::new(self.sidebar, 0, W - self.sidebar, H);
            let screen = self.pane.screen().clone();
            let now = Instant::now();
            self.term
                .draw(|f| {
                    paint_screen(&screen, area, f.buffer_mut());
                    if let Some(modal) = modal {
                        render_modal(f, modal, f.area(), None, now);
                    }
                })
                .unwrap();
            let bytes = std::mem::take(&mut *self.out.0.borrow_mut());
            self.model.feed(&bytes);
            let problems = self.problems(modal);
            assert!(
                problems.is_empty(),
                "{} problem(s), first few: {:?}",
                problems.len(),
                &problems[..problems.len().min(6)]
            );
            bytes
        }

        /// Cells where the terminal disagrees with the pane (or, under the
        /// modal's cleared box, with "no link"), and an open link left at the
        /// end of the draw.
        fn problems(&self, modal: Option<&Modal>) -> Vec<String> {
            let full = Rect::new(0, 0, W, H);
            let covered = modal.map(|modal| match modal {
                Modal::Reading(_) => {
                    // The reading box and the column the clear adds on each side.
                    let area = banto_core::reading::reading_area(full);
                    let x = area.x.saturating_sub(1);
                    Rect::new(x, area.y, area.width + (area.x - x) + 1, area.height)
                }
                _ => modal_clear_area(full),
            });
            let screen = self.pane.screen();
            let mut problems = Vec::new();
            for y in 0..H {
                for x in 0..W {
                    let at = usize::from(y) * usize::from(W) + usize::from(x);
                    let (shown, shown_link) = &self.model.cells[at];
                    let under = covered.is_some_and(|rect| rect.contains(Position::new(x, y)));
                    let (want_text, want_link) = if under || x < self.sidebar {
                        (None, None)
                    } else {
                        let cell = screen.cell(y, x - self.sidebar).expect("in range");
                        // The right half of a wide glyph is as linked as the left.
                        let owner = if cell.is_wide_continuation() {
                            screen.cell(y, x - self.sidebar - 1).expect("its left half")
                        } else {
                            cell
                        };
                        let link = owner
                            .hyperlink_id()
                            .and_then(|id| screen.hyperlink(id))
                            .map(|link| link.uri.clone());
                        let text = if cell.is_wide_continuation() {
                            '\0'
                        } else {
                            cell.contents().chars().next().unwrap_or(' ')
                        };
                        (Some(text), link)
                    };
                    if *shown_link != want_link {
                        problems.push(format!("({x},{y}) link {shown_link:?}, want {want_link:?}"));
                    }
                    if let Some(want) = want_text
                        && *shown != want
                    {
                        problems.push(format!("({x},{y}) shows {shown:?}, want {want:?}"));
                    }
                }
            }
            if let Some(link) = &self.model.link {
                problems.push(format!("the draw ended with {link:?} still open"));
            }
            problems
        }
    }

    fn link(uri: &str, text: &str) -> String {
        format!("\u{1b}]8;;{uri}\u{1b}\u{5c}{text}\u{1b}]8;;\u{1b}\u{5c}")
    }

    fn count(bytes: &[u8], needle: &str) -> usize {
        String::from_utf8_lossy(bytes).matches(needle).count()
    }

    fn reading() -> Modal {
        use banto_core::progress::{
            BrigadeReading, DecisionReading, Progress, ProgressReading, ProgressTask, TaskState,
        };
        use banto_core::reading::{ReadingState, ReadingTrigger};
        let mut state = ReadingState::new(1, "\"Alpha\"".to_string(), ReadingTrigger::default());
        state.set_loaded(
            BrigadeReading {
                plan: None,
                decision: Some(DecisionReading {
                    seq: 1,
                    question: Some("Ship the migration today?".to_string()),
                    age_ms: Some(0),
                }),
                progress: Some(ProgressReading {
                    progress: Progress {
                        stage: "migrating".to_string(),
                        tasks: (0..4)
                            .map(|i| ProgressTask {
                                id: format!("t{i}"),
                                state: TaskState::Doing,
                                note: format!("note {i}"),
                                outside_plan: false,
                            })
                            .collect(),
                    },
                    seq: 1,
                    age_ms: 0,
                }),
            },
            Instant::now(),
        );
        Modal::Reading(state)
    }

    fn confirm() -> Modal {
        Modal::ConfirmArchive {
            session_id: "s".into(),
            title: "t".into(),
        }
    }

    /// The incident: closing the reading screen redraws everything it covered,
    /// and a link whose first cell was under it and last cell was not used to
    /// leave every cell after the first in that frame linked.
    #[test]
    fn closing_the_reading_screen_links_nothing_but_the_link() {
        let mut rig = merged_rig(30);
        let uri = "https://example.test/a";
        rig.put(8, 0, &format!("plain text {}", "x".repeat(60)));
        rig.put(8, 71, &link(uri, &"L".repeat(15)));
        for row in 9..31 {
            rig.put(
                row,
                0,
                &format!("row {row} plain pane text {}", "y".repeat(40)),
            );
        }
        rig.frame(None);
        rig.frame(Some(&reading()));
        rig.frame(None);
    }

    /// The path before the diff: a modal clears a box and writes over it, so
    /// the pane's cells are not what reaches the diff. A link whose head sits
    /// left of the box and whose tail is under it, with the pane changing
    /// behind the open modal, used to send the head's open alone.
    #[test]
    fn a_pane_changing_behind_a_modal_does_not_link_what_follows() {
        let mut rig = merged_rig(10);
        let box_area = modal_area(Rect::new(0, 0, W, H));
        let (row, head) = (box_area.y + 2, box_area.x - 2);
        let uri = "https://example.test/overlay";
        rig.put(row, head - 10, &link(uri, &"L".repeat(8)));
        rig.frame(None);
        rig.frame(Some(&confirm()));
        // The head changes; the rows under it change as well.
        rig.put(row, head - 10, &link(uri, "M"));
        for below in row + 1..row + 6 {
            rig.put(below, 0, &format!("changed row {below} {}", "z".repeat(60)));
        }
        rig.frame(Some(&confirm()));
    }

    /// A character in the middle of a link changing alone, then the same text
    /// under a different URI, then the link given up.
    #[test]
    fn a_single_cell_of_a_link_changing_is_sent_as_a_whole_link() {
        let mut rig = merged_rig(10);
        let (a, b) = ("https://example.test/a", "https://example.test/b");
        rig.put(3, 5, &link(a, "LLLLLLLL"));
        rig.put(3, 20, "tail");
        rig.frame(None);

        rig.put(3, 9, &link(a, "M"));
        let one = rig.frame(None);
        assert_eq!(count(&one, "\u{1b}]8;"), 2, "one open and one close");
        assert_eq!(count(&one, "M"), 1);

        rig.put(3, 5, &link(b, "LLLLMLLL"));
        rig.frame(None);
        rig.put(3, 5, "LLLLMLLL");
        rig.frame(None);
    }

    #[test]
    fn a_wide_link_keeps_both_its_columns_linked() {
        let mut rig = merged_rig(10);
        let uri = "https://example.test/w";
        rig.put(4, 2, &format!("ab{}cd", link(uri, "a\u{958B}\u{767A}b")));
        let bytes = rig.frame(None);
        // Only `a` and the wide glyph after it are neighbours to the cursor;
        // the second wide glyph and `b` each come after a cursor move.
        assert_eq!(count(&bytes, "\u{1b}]8;id="), 3, "opens");
        assert_eq!(count(&bytes, "\u{1b}]8;;\u{1b}\u{5c}"), 3, "closes");
        rig.put(4, 4, &link(uri, "A"));
        rig.frame(None);
        rig.put(4, 5, &link(uri, "\u{9589}"));
        rig.frame(None);
        rig.put(4, 5, &link("https://example.test/other", "\u{9589}"));
        rig.frame(None);
    }

    #[test]
    fn two_links_side_by_side_stay_two_links() {
        let mut rig = merged_rig(10);
        rig.put(
            2,
            0,
            &format!(
                "{}{}",
                link("https://example.test/one", "11111"),
                link("https://example.test/two", "22222")
            ),
        );
        let bytes = rig.frame(None);
        assert_eq!(count(&bytes, "\u{1b}]8;id="), 2, "one open per link");
    }

    /// With no link anywhere the backend must add nothing: the same frames,
    /// modal in and out included, produce the same bytes as ratatui's own.
    #[test]
    fn without_links_the_bytes_are_those_of_the_plain_backend() {
        let mut merged = merged_rig(10);
        let mut plain = plain_rig(10);
        merged.put(5, 0, "plain text only");
        merged.put(6, 3, "\u{958B}\u{767A} wide");
        plain.put(5, 0, "plain text only");
        plain.put(6, 3, "\u{958B}\u{767A} wide");
        let modal = reading();
        assert_eq!(merged.frame(None), plain.frame(None));
        assert_eq!(merged.frame(Some(&modal)), plain.frame(Some(&modal)));
        merged.put(5, 0, "changed");
        plain.put(5, 0, "changed");
        assert_eq!(merged.frame(Some(&modal)), plain.frame(Some(&modal)));
        assert_eq!(merged.frame(None), plain.frame(None));
    }

    /// The point of merging: a run of cells costs one open and one close, not
    /// one pair per cell. Measured against the same row painted without the
    /// link, so only the link's own bytes are left.
    #[test]
    fn a_run_costs_one_open_and_one_close_whatever_its_length() {
        let uri = format!("https://example.test/{}", "p/".repeat(60));
        let text = "L".repeat(40);

        let mut bare = merged_rig(10);
        bare.put(2, 0, &text);
        let bare_bytes = bare.frame(None).len();

        let mut merged = merged_rig(10);
        merged.put(2, 0, &link(&uri, &text));
        let merged_bytes = merged.frame(None).len();

        let mut unmerged = plain_rig(10);
        unmerged.put(2, 0, &link(&uri, &text));
        let unmerged_bytes = unmerged.frame(None).len();

        // What the open was before the `id`: `ESC ] 8 ; ; <uri> ESC \`.
        let before_id = format!("\u{1b}]8;;{uri}\u{1b}\u{5c}").len();
        let overhead = merged_bytes - bare_bytes;
        eprintln!(
            "link overhead, {}-cell run of a {}-byte URI: before this change {} bytes, merged {} \
             bytes, every cell self-contained and unmerged {} bytes",
            text.len(),
            uri.len(),
            before_id + LINK_CLOSE.len(),
            overhead,
            unmerged_bytes - bare_bytes
        );
        assert_eq!(
            overhead,
            before_id + "id=".len() + 8 + LINK_CLOSE.len(),
            "one open (with its 8-digit id) and one close"
        );
        assert!(unmerged_bytes - bare_bytes > 30 * overhead);
    }

    /// Cells taken out of a painted row by hand, to see what merges.
    fn painted_row(text: &str) -> Buffer {
        let mut parser = vt100::Parser::new(nz(2), nz(20), 0);
        parser.process(text.as_bytes());
        let area = Rect::new(0, 0, 20, 2);
        let mut buf = Buffer::empty(area);
        paint_screen(parser.screen(), area, &mut buf);
        buf
    }

    fn merged_symbols(buf: &Buffer, picks: &[(u16, u16)]) -> Vec<String> {
        let cells: Vec<_> = picks.iter().map(|&(x, y)| (x, y, &buf[(x, y)])).collect();
        merge_link_runs(&cells)
            .iter()
            .map(|(_, _, cell)| cell.symbol().to_string())
            .collect()
    }

    fn open_of(buf: &Buffer, at: (u16, u16)) -> String {
        split_link_cell(buf[at].symbol()).unwrap().open.to_string()
    }

    #[test]
    fn only_neighbours_on_a_row_with_the_same_open_merge() {
        let uri = "https://example.test/a";
        let buf = painted_row(&format!(
            "{}\r\n{}",
            link(uri, "abcd"),
            link("https://example.test/b", "efgh")
        ));
        let open = open_of(&buf, (0, 0));
        let other = open_of(&buf, (0, 1));

        let out = merged_symbols(&buf, &[(0, 0), (1, 0), (2, 0)]);
        assert_eq!(
            out,
            [
                format!("{open}a"),
                "b".to_string(),
                format!("c{LINK_CLOSE}")
            ]
        );

        // A gap in the diff ends the run; each side keeps its own pair.
        let out = merged_symbols(&buf, &[(0, 0), (2, 0)]);
        assert_eq!(out[0], format!("{open}a{LINK_CLOSE}"));
        assert_eq!(out[1], format!("{open}c{LINK_CLOSE}"));

        // The next row does too, even with the same open.
        let out = merged_symbols(&buf, &[(3, 0), (0, 1)]);
        assert_eq!(out[0], format!("{open}d{LINK_CLOSE}"));
        assert_eq!(out[1], format!("{other}e{LINK_CLOSE}"));

        // A different link next door is not folded in.
        let buf = painted_row(&format!(
            "{}{}",
            link(uri, "ab"),
            link("https://example.test/b", "cd")
        ));
        let out = merged_symbols(&buf, &[(0, 0), (1, 0), (2, 0), (3, 0)]);
        assert!(out[0].starts_with(&open) && !out[0].ends_with(LINK_CLOSE));
        assert!(out[1].ends_with(LINK_CLOSE), "the first run closes");
        assert!(out[2].starts_with("\u{1b}]8;id="), "the second opens");
        assert!(out[3].ends_with(LINK_CLOSE));
    }

    #[test]
    fn a_wide_glyph_never_merges_with_the_cell_after_it() {
        // The cursor moves after a wide glyph, so each side keeps its pair.
        let buf = painted_row(&link("https://example.test/a", "\u{958B}b\u{767A}"));
        let open = open_of(&buf, (0, 0));
        let out = merged_symbols(&buf, &[(0, 0), (2, 0), (3, 0)]);
        assert_eq!(out[0], format!("{open}\u{958B}{LINK_CLOSE}"));
        assert_eq!(out[1], format!("{open}b"), "a narrow cell may open a run");
        assert_eq!(
            out[2],
            format!("\u{767A}{LINK_CLOSE}"),
            "and a wide one may join it"
        );
    }

    #[test]
    fn a_plain_cell_between_two_runs_of_one_link_ends_the_first() {
        let buf = painted_row(&format!(
            "{}x{}",
            link("https://example.test/a", "a"),
            link("https://example.test/a", "b")
        ));
        let out = merged_symbols(&buf, &[(0, 0), (1, 0), (2, 0)]);
        assert!(out[0].ends_with(LINK_CLOSE));
        assert_eq!(out[1], "x");
        assert!(out[2].starts_with("\u{1b}]8;id="));
    }
}
