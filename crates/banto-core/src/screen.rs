//! The emporium's per-pane `vt100` terminal model — pure state, no I/O (see
//! `docs/DISCIPLINE.md` §2). Fed by output chunks the shell reads from a PTY
//! (`banto_io::pty` / `banto::embedded::session::PtyHandle`), which is what
//! actually touches a process; this only interprets the bytes it's handed.

use crate::program_state::{Report, ReportedState, StateReport, parse_osc};

/// Lines of scrollback kept per pane, beyond the live screen — how far back
/// [`Screen::scroll`] can go. 2000: tmux's own long-standing default, a
/// number anyone coming from a terminal multiplexer already has an
/// intuition for. `vt100::Cell` is statically asserted at 32 bytes in the
/// crate (`src/cell.rs`: `assert!(core::mem::size_of::<Cell>() == 32)`), and a
/// scrollback row is a `Vec<Cell>` with negligible extra overhead, so at 200
/// columns (four brigade panes side by side is a realistic width split) this
/// is `2000 * 200 * 32 = 12,800,000` bytes (~12.2 MiB) per pane, ~49 MiB for
/// four — comfortable for a resident background process to hold indefinitely.
const SCROLLBACK_LEN: usize = 2000;

/// The fewest rows a screen, and so its PTY, is ever given.
///
/// The parser banto used before moving to doy's `vt100` (the psmux fork)
/// panicked when text wrapped on a one-row screen, in a release build too.
/// The sweep that found it (27 classes of input: wrapping text, wide glyphs,
/// scroll sequences, region and alternate-screen changes; sizes 1 to 6 on each
/// axis, fresh, shrunk from 24x80 and grown to it, in both profiles) finds no
/// panic at any size on the current parser, so the floor is a margin kept, not
/// a measured need: lower it only with the layout (the prompt and footer rows
/// a pane is drawn with) in view, not on this sweep alone.
/// `floor_tests` re-runs it.
pub const MIN_ROWS: u16 = 2;
/// The fewest columns, a margin like [`MIN_ROWS`]: two columns hold a wide
/// glyph. The old parser panicked on one, in a debug build, for such a glyph.
pub const MIN_COLS: u16 = 2;

/// What a freshly spawned pane's screen and PTY start at, until the first layout
/// pass sizes them: shared so that the two cannot start out different.
pub const SPAWN_ROWS: u16 = 24;
pub const SPAWN_COLS: u16 = 80;

/// `rows` x `cols` raised to the floor: the size a screen actually takes.
fn floored(rows: u16, cols: u16) -> (u16, u16) {
    (rows.max(MIN_ROWS), cols.max(MIN_COLS))
}

/// A floored size as the `NonZeroU16`s `vt100` takes. The floor is what makes
/// the `expect` unreachable, and this is the one place the type shows: nothing
/// outside [`Screen::new`] and [`Screen::resize`] sees it.
fn non_zero(rows: u16, cols: u16) -> (std::num::NonZeroU16, std::num::NonZeroU16) {
    (
        std::num::NonZeroU16::new(rows).expect("floored to MIN_ROWS"),
        std::num::NonZeroU16::new(cols).expect("floored to MIN_COLS"),
    )
}

/// The `vt100` terminal model for one hosted session: pure state, driven by
/// output chunks ([`Self::process`]) and resized in step with its PTY handle
/// ([`Self::resize`] reports whether the size actually changed, so the
/// caller knows whether to also resize the PTY itself — an I/O action this
/// type never performs).
pub struct Screen {
    parser: vt100::Parser<PaneModes>,
    size: (u16, u16),
}

/// The two private modes banto acts on that `vt100` does not model itself, and
/// the program's own state report. `vt100` hands anything it does not implement
/// to `unhandled_csi` / `unhandled_osc`, and distinguishes that from modes it
/// *does* implement (DECSET 2004 never arrives here), so this sees exactly the
/// sequences nobody else consumed.
///
/// Both children banto hosts drive these: Codex wraps every `Tui::draw` in
/// crossterm's `SynchronizedUpdate`, and Claude Code enables synchronized
/// output whenever `WT_SESSION` is set — which banto's PTY passes through,
/// since it inherits the environment it was launched from.
#[derive(Default)]
pub struct PaneModes {
    synchronized_update: bool,
    wants_focus_events: bool,
    win32_input_enabled: bool,
    /// What the program last reported about its own state (OSC 7501, see
    /// [`crate::program_state`]); `None` before any report and after `clear`.
    reported: Option<ReportedState>,
    /// A report that a prompt was taken (see [`crate::agy_bind::prompt_was_taken`])
    /// arrived since this was last taken. `reported` keeps only the last report of
    /// a chunk, so a pane that said `working` and `idle` in one read shows `idle`
    /// and nothing of the first.
    prompt_taken: bool,
    /// A `done` report arrived since this was last taken, latched for the same
    /// reason as [`Self::prompt_taken`].
    turn_done: bool,
    /// An OSC 52 copy the child staged, as `(selection, base64)`, until taken.
    /// A later copy replaces one nobody took.
    clipboard: Option<(Vec<u8>, Vec<u8>)>,
    /// The child rang BEL since this was last taken. A flag, not a count: any
    /// number of bells in a read is the one fact a pane latch needs.
    audible_bell: bool,
}

impl vt100::Callbacks for PaneModes {
    fn audible_bell(&mut self, _: &mut vt100::Screen) {
        self.audible_bell = true;
    }

    fn copy_to_clipboard(&mut self, _: &mut vt100::Screen, selection: &[u8], data: &[u8]) {
        self.clipboard = Some((selection.to_vec(), data.to_vec()));
    }

    /// The parser calls this for every OSC it does not implement, once the
    /// sequence is complete, whichever chunks it arrived in. The only one read is
    /// the program's own state report, and only its root record: one naming a
    /// sub-record (`id=`) says nothing about the pane's own state, so it must
    /// neither replace nor clear it. A report that may have been cut short with
    /// its state lost ends what the pane reported, like `clear`.
    fn unhandled_osc(&mut self, _: &mut vt100::Screen, params: &[&[u8]]) {
        match parse_osc(params) {
            Some(Report {
                id: None,
                report: StateReport::State(state),
            }) => {
                self.prompt_taken |= crate::agy_bind::prompt_was_taken(state);
                self.turn_done |= state == ReportedState::Done;
                self.reported = Some(state);
            }
            Some(Report {
                id: None,
                report: StateReport::Clear | StateReport::Cut,
            }) => {
                self.reported = None;
            }
            Some(Report { id: Some(_), .. }) | None => {}
        }
    }

    fn unhandled_csi(
        &mut self,
        _: &mut vt100::Screen,
        intermediate: Option<u8>,
        _: Option<u8>,
        params: &[&[u16]],
        final_byte: char,
    ) {
        if intermediate != Some(b'?') {
            return;
        }
        let enabled = match final_byte {
            'h' => true,
            'l' => false,
            _ => return,
        };
        // A DECSET may carry several modes at once (Claude Code sets the four
        // mouse modes in one sequence), so every parameter is inspected.
        for mode in params.iter().filter_map(|p| p.first().copied()) {
            match mode {
                2026 => self.synchronized_update = enabled,
                1004 => self.wants_focus_events = enabled,
                9001 => self.win32_input_enabled = enabled,
                _ => {}
            }
        }
    }
}

/// How many non-empty lines of a pane's last screen are kept, and how many of
/// them go into the line of a status sentence ([`LastWords::excerpt`]).
const WORDS_LINES: usize = 12;
const EXCERPT_LINES: usize = 3;
/// The most characters, the ellipsis included, that one kept line or one excerpt
/// may have. One limit for both: a line that fits the excerpt alone is never
/// shortened on the way in, and a longer one is cut at the same place wherever it
/// is read.
const WORDS_CHARS: usize = 200;

/// `text` as it is when it has at most [`WORDS_CHARS`] characters, else its first
/// `WORDS_CHARS - 1` and an ellipsis.
fn cut_to_words_chars(text: &str) -> String {
    match text.char_indices().nth(WORDS_CHARS) {
        Some(_) => {
            let keep = text
                .char_indices()
                .nth(WORDS_CHARS - 1)
                .map_or(text.len(), |(at, _)| at);
            format!("{}\u{2026}", &text[..keep])
        }
        None => text.to_string(),
    }
}

/// What a pane's process left on its screen as it ended: the lines of the main
/// grid with text on them, taken once, at the exit, and held as a value. The
/// screen itself goes with the pane, and an agent that fails at once (a flag it
/// refuses, a login it wants, a config it cannot read) writes its reason there and
/// nowhere else.
///
/// Not taken from the alternate screen: the last frame of a full-screen UI is a
/// footer and a box, not a message. A program that left its full-screen UI before
/// it died has its message in the main grid, which is taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastWords {
    /// The lines with text, trimmed, each cut at [`WORDS_CHARS`]. A wrapped
    /// screen row is joined to the one it continues, so a line is the program's
    /// own and not a row of this pane's width. At most [`WORDS_LINES`]: when there
    /// were more, the first and the last half.
    lines: Vec<String>,
    /// Some of what the program wrote is no longer on the screen: rows scrolled
    /// off its top, so that the lines kept begin part-way through the output.
    scrolled_off: bool,
    /// Lines with text were left out of the middle of `lines`.
    cut: bool,
}

impl LastWords {
    /// The lines, in order.
    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// Whether the output began above what the screen holds.
    pub fn scrolled_off(&self) -> bool {
        self.scrolled_off
    }

    /// Whether lines were left out between the first and the last of [`Self::lines`].
    pub fn cut(&self) -> bool {
        self.cut
    }

    /// Three lines on one, for the end of a status sentence: the first three when
    /// nothing scrolled off, since a program names what is wrong first and adds
    /// a pointer to its help after (`codex --no-such-flag` ends on "For more
    /// information, try '--help'"); the last three when the beginning is gone, which
    /// is the nearest to it that is left. Joined with ` / `, and at most
    /// [`WORDS_CHARS`] characters long, the ellipsis that marks a cut included.
    pub fn excerpt(&self) -> String {
        let take = self.lines.len().min(EXCERPT_LINES);
        let chosen = if self.scrolled_off {
            &self.lines[self.lines.len() - take..]
        } else {
            &self.lines[..take]
        };
        cut_to_words_chars(&chosen.join(" / "))
    }
}

impl Screen {
    pub fn new(rows: u16, cols: u16) -> Self {
        let (rows, cols) = floored(rows, cols);
        let (nz_rows, nz_cols) = non_zero(rows, cols);
        Self {
            parser: vt100::Parser::new_with_callbacks(
                nz_rows,
                nz_cols,
                SCROLLBACK_LEN,
                PaneModes::default(),
            ),
            size: (rows, cols),
        }
    }

    /// What the program running in this pane last reported about its own state
    /// (OSC 7501), if it has since it started: this model is made new with each
    /// process. `None` before the first report and after a `clear`.
    pub fn reported_state(&self) -> Option<ReportedState> {
        self.parser.callbacks().reported
    }

    /// Take whether a report that a prompt was taken (`working`, `blocked` or
    /// `done`) arrived since the previous call, one-shot like the bell. Only the
    /// binding of a new agy pane reads it; [`Self::reported_state`] stays what
    /// the pane's state is judged by.
    pub fn take_prompt_taken(&mut self) -> bool {
        std::mem::take(&mut self.parser.callbacks_mut().prompt_taken)
    }

    /// Take whether a `done` report arrived since the previous call, one-shot
    /// like [`Self::take_prompt_taken`] and read by the same binding.
    pub fn take_turn_done(&mut self) -> bool {
        std::mem::take(&mut self.parser.callbacks_mut().turn_done)
    }

    /// Whether the child is part-way through a frame it asked not to be shown
    /// mid-flight (DECSET 2026). The caller decides how long to honour that —
    /// this type has no clock, and a child that dies between the open and the
    /// close would otherwise freeze its pane forever.
    pub fn in_synchronized_update(&self) -> bool {
        self.parser.callbacks().synchronized_update
    }

    /// Whether the child asked to be told when it gains or loses focus
    /// (DECSET 1004), which it answers with `CSI I` / `CSI O`.
    pub fn wants_focus_events(&self) -> bool {
        self.parser.callbacks().wants_focus_events
    }

    /// Whether the pane has enabled the Win32 input protocol (DECSET 9001).
    pub fn win32_input_enabled(&self) -> bool {
        self.parser.callbacks().win32_input_enabled
    }

    /// Take any clipboard payload the child staged with OSC 52, as
    /// `(selection, base64)`. Draining is what makes it a one-shot: the same
    /// copy must not be forwarded to the host terminal on every later poll.
    pub fn take_clipboard(&mut self) -> Option<(Vec<u8>, Vec<u8>)> {
        self.parser.callbacks_mut().clipboard.take()
    }

    /// Take whether the child rang BEL since the previous call: however many
    /// BEL bytes arrived, one one-shot fact, which is what a pane latch needs.
    pub fn take_audible_bell(&mut self) -> bool {
        std::mem::take(&mut self.parser.callbacks_mut().audible_bell)
    }

    /// Feed one chunk of the child's output into the model.
    pub fn process(&mut self, bytes: &[u8]) {
        self.parser.process(bytes);
    }

    /// Resize the model. Returns whether the size actually changed (a no-op
    /// resize is not worth forwarding to the PTY).
    pub fn resize(&mut self, rows: u16, cols: u16) -> bool {
        let (rows, cols) = floored(rows, cols);
        if self.size == (rows, cols) {
            return false;
        }
        let (nz_rows, nz_cols) = non_zero(rows, cols);
        // `vt100` puts the view back at the live bottom on a resize; a pane
        // someone is reading history in must stay where it was, as far as
        // the history still reaches (`set_scrollback` clamps).
        let reading = self.parser.screen().scrollback();
        self.parser.set_size(nz_rows, nz_cols);
        self.parser.screen_mut().set_scrollback(reading);
        self.size = (rows, cols);
        true
    }

    /// The size the screen actually has, `(rows, cols)`: what was asked for,
    /// raised to [`MIN_ROWS`] x [`MIN_COLS`]. The size the PTY must be given too.
    pub fn size(&self) -> (u16, u16) {
        self.size
    }

    /// The current terminal screen, for rendering.
    pub fn screen(&self) -> &vt100::Screen {
        self.parser.screen()
    }

    /// How many lines back into scrollback the view currently sits — `0` is
    /// the live bottom. Reads back exactly what [`Self::scroll`] last
    /// clamped it to (see that method's own doc); exposed so a renderer can
    /// tell a "reading history" pane from a live one (a blinking cursor
    /// drawn at [`vt100::Screen::cursor_position`] while scrolled back would
    /// sit on top of unrelated historical text — that position is always
    /// the *live* cursor, never adjusted for scrollback).
    pub fn scrollback(&self) -> usize {
        self.screen().scrollback()
    }

    /// Move the view `delta` lines further back into scrollback (negative
    /// moves toward the live bottom). Clamped at both ends by `vt100`
    /// itself: `Screen::set_scrollback` clamps upward to how much history
    /// actually exists, and [`usize::saturating_add_signed`] here clamps
    /// downward at the live bottom rather than wrapping.
    ///
    /// A no-op while the child's alternate screen is active: `vt100` builds
    /// the alternate grid with scrollback disabled whatever this parser was
    /// created with (`Screen::new`'s `alternate_grid: Grid::new(size,
    /// Scrollback::Disabled)`, checked in v0.18.1), and `Grid::set_scrollback`
    /// returns early on a grid without scrollback, so the offset stays `0`
    /// no matter what's asked. That's the right
    /// behavior on its own, not a case this method needs to special-case:
    /// alternate-screen content has no history behind it worth scrolling
    /// into — what would be "back" is whatever was on screen before the app
    /// took over, which is exactly what the alternate screen exists to hide.
    ///
    /// Which children this applies to has changed with the child's version.
    /// Raw PTY captures of older Codex found no `\x1b[?1049h` at cold start
    /// or through a full turn, before and after the ConPTY crate swap
    /// (`banto_io::pty::PortablePtyHost`'s doc): it scrolled in the normal
    /// buffer like a shell does, the case this scrollback exists to serve.
    /// Codex 0.169.0 enters the alternate screen at start-up, so for it this
    /// is a no-op, as for any full-screen TUI.
    pub fn scroll(&mut self, delta: isize) {
        let target = self.screen().scrollback().saturating_add_signed(delta);
        self.parser.screen_mut().set_scrollback(target);
    }

    /// What this pane's process has written on the main grid, for the moment it
    /// ends ([`LastWords`]); `None` while the alternate screen is up, or when
    /// there is no text. The view is put back to where the operator left it, so
    /// that a pane read in history is read as the live screen is (`contents`
    /// follows the offset).
    ///
    /// `scrolled_off` is `scrollback_len() > 0`: a row has left the top of the
    /// grid. It cannot see text a program erased (`CSI 2J`) or painted over, so
    /// "nothing scrolled off" is not "this is all it wrote".
    pub fn last_words(&mut self) -> Option<LastWords> {
        let reading = self.parser.screen().scrollback();
        self.parser.screen_mut().set_scrollback(0);
        let screen = self.parser.screen();
        let words = if screen.alternate_screen() {
            None
        } else {
            let all: Vec<String> = screen
                .contents()
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(cut_to_words_chars)
                .collect();
            let cut = all.len() > WORDS_LINES;
            let lines = if cut {
                let half = WORDS_LINES / 2;
                let mut kept = all[..half].to_vec();
                kept.extend_from_slice(&all[all.len() - half..]);
                kept
            } else {
                all
            };
            (!lines.is_empty()).then(|| LastWords {
                lines,
                scrolled_off: screen.scrollback_len() > 0,
                cut,
            })
        };
        self.parser.screen_mut().set_scrollback(reading);
        words
    }

    /// Whether this pane's child currently wants mouse events forwarded to
    /// it, in the one encoding banto speaks (SGR) — see `engine::update_mouse`'s
    /// doc for how this drives what gets forwarded vs. consumed: a child
    /// that wants mouse gets every event forwarded, including the wheel; a
    /// child that doesn't has its wheel consumed by banto itself instead,
    /// to scroll this pane's own [`Self::scroll`]. A child that enabled
    /// mouse reporting in a different encoding
    /// (`vt100::MouseProtocolEncoding::Default`/`Utf8` — legacy schemes
    /// that predate SGR, the one every modern full-screen TUI this codebase
    /// has seen asks for) is treated the same as one that never asked at
    /// all: banto has no encoder for those, and forwarding SGR bytes to a
    /// child expecting a different format would be worse than forwarding
    /// nothing — its wheel is consumed for scrollback too, same as a child
    /// with no mouse mode at all.
    pub fn wants_sgr_mouse(&self) -> bool {
        let screen = self.screen();
        screen.mouse_protocol_mode() != vt100::MouseProtocolMode::None
            && screen.mouse_protocol_encoding() == vt100::MouseProtocolEncoding::Sgr
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn win32_input_negotiation_is_per_screen_and_streaming() {
        let mut a = super::Screen::new(24, 80);
        let mut b = super::Screen::new(24, 80);
        assert!(!a.win32_input_enabled());
        let sequence = b"\x1b[?1004;9001h";
        for &byte in &sequence[..sequence.len() - 1] {
            a.process(&[byte]);
            assert!(!a.win32_input_enabled());
        }
        a.process(&sequence[sequence.len() - 1..]);
        assert!(a.win32_input_enabled());
        assert!(a.wants_focus_events());
        assert!(!b.win32_input_enabled());
        a.resize(30, 90);
        assert!(a.win32_input_enabled());
        b.process(b"\x1b[?9001h");
        b.process(b"\x1bc");
        assert!(b.win32_input_enabled());
        b.process(b"\x1b[?9001h");
        assert!(b.win32_input_enabled());
        a.process(b"\x1b[?9001l");
        assert!(!a.win32_input_enabled());
        assert!(b.win32_input_enabled());
        b.process(b"\x1b[?9001l");
        assert!(!b.win32_input_enabled());
        assert!(!super::Screen::new(24, 80).win32_input_enabled());
    }
    use super::*;

    #[test]
    fn synchronized_update_opens_and_closes_with_decset_2026() {
        let mut screen = Screen::new(4, 20);
        assert!(!screen.in_synchronized_update());
        screen.process(b"\x1b[?2026h");
        assert!(screen.in_synchronized_update());
        screen.process(b"\x1b[?2026l");
        assert!(!screen.in_synchronized_update());
    }

    #[test]
    fn focus_reporting_is_tracked_separately_from_synchronized_update() {
        let mut screen = Screen::new(4, 20);
        screen.process(b"\x1b[?1004h");
        assert!(screen.wants_focus_events());
        assert!(!screen.in_synchronized_update());
        screen.process(b"\x1b[?1004l");
        assert!(!screen.wants_focus_events());
    }

    #[test]
    fn a_decset_carrying_several_modes_sets_every_one_it_names() {
        // Claude Code enables its four mouse modes in a single sequence, so a
        // reader that only inspected the first parameter would miss the rest.
        let mut screen = Screen::new(4, 20);
        screen.process(b"\x1b[?1004;2026h");
        assert!(screen.wants_focus_events());
        assert!(screen.in_synchronized_update());
    }

    #[test]
    fn modes_vt100_implements_itself_never_reach_the_callback() {
        // DECSET 2004 is handled inside vt100, so it is not reported as
        // unhandled — the same discrimination that makes 2026 and 1004
        // observable here at all. If this ever fails, the callback is being
        // fed modes it must not interpret.
        let mut screen = Screen::new(4, 20);
        screen.process(b"\x1b[?2004h");
        assert!(!screen.in_synchronized_update());
        assert!(!screen.wants_focus_events());
    }

    #[test]
    fn a_clipboard_payload_is_handed_over_once() {
        let mut screen = Screen::new(4, 20);
        screen.process(b"\x1b]52;c;aGVsbG8=\x07");
        let (selection, data) = screen.take_clipboard().expect("staged by OSC 52");
        assert_eq!(selection, b"c");
        assert_eq!(data, b"aGVsbG8=");
        assert!(
            screen.take_clipboard().is_none(),
            "a drained copy must not be forwarded to the host again"
        );
    }

    #[test]
    fn the_words_of_a_short_output_are_its_lines_and_nothing_scrolled_off() {
        let mut screen = Screen::new(24, 80);
        screen.process(b"error: bad flag\r\n\r\n   usage: x   \r\nhelp\r\n");
        let words = screen.last_words().expect("there is text");
        assert_eq!(words.lines(), ["error: bad flag", "usage: x", "help"]);
        assert!(!words.scrolled_off());
        assert!(!words.cut());
        assert_eq!(words.excerpt(), "error: bad flag / usage: x / help");
    }

    #[test]
    fn a_line_wrapped_by_the_pane_is_one_line_of_the_programs() {
        // Twenty columns: the program's one line takes three rows. `rows()` would
        // hand back three; the excerpt must say it as the program did.
        let mut screen = Screen::new(10, 20);
        screen.process(b"Error: could not read the config file\r\nsecond\r\n");
        let words = screen.last_words().expect("there is text");
        assert_eq!(
            words.lines(),
            ["Error: could not read the config file", "second"]
        );
    }

    #[test]
    fn once_rows_scrolled_off_the_excerpt_is_the_last_three_lines() {
        let mut screen = Screen::new(5, 40);
        for n in 1..=9 {
            screen.process(format!("line {n}\r\n").as_bytes());
        }
        let words = screen.last_words().expect("there is text");
        assert!(words.scrolled_off());
        assert_eq!(words.excerpt(), "line 7 / line 8 / line 9");
    }

    #[test]
    fn a_long_output_keeps_the_first_and_the_last_halves_of_its_lines() {
        let mut screen = Screen::new(40, 40);
        for n in 1..=20 {
            screen.process(format!("line {n}\r\n").as_bytes());
        }
        let words = screen.last_words().expect("there is text");
        assert!(words.cut());
        assert!(
            !words.scrolled_off(),
            "all twenty are still on a 40-row screen"
        );
        assert_eq!(words.lines().len(), WORDS_LINES);
        assert_eq!(words.lines()[0], "line 1");
        assert_eq!(words.lines()[5], "line 6");
        assert_eq!(words.lines()[6], "line 15");
        assert_eq!(words.lines()[11], "line 20");
        assert_eq!(words.excerpt(), "line 1 / line 2 / line 3");
    }

    #[test]
    fn an_excerpt_and_its_lines_are_at_most_the_limit_ellipsis_included() {
        let mut screen = Screen::new(10, 300);
        let long = "x".repeat(250);
        screen.process(format!("{long}\r\n{long}\r\n{long}\r\n").as_bytes());
        let words = screen.last_words().expect("there is text");
        assert!(
            words
                .lines()
                .iter()
                .all(|line| line.chars().count() == WORDS_CHARS && line.ends_with('\u{2026}'))
        );
        let excerpt = words.excerpt();
        assert_eq!(excerpt.chars().count(), WORDS_CHARS);
        assert!(excerpt.ends_with('\u{2026}'));
    }

    #[test]
    fn a_line_that_fits_is_never_shortened_on_the_way_in() {
        let mut screen = Screen::new(10, 300);
        let line = "y".repeat(170);
        screen.process(format!("{line}\r\n").as_bytes());
        let words = screen.last_words().expect("there is text");
        assert_eq!(words.lines(), [line.as_str()]);
        assert_eq!(words.excerpt(), line);
        let exactly = "z".repeat(WORDS_CHARS);
        let mut screen = Screen::new(10, 300);
        screen.process(format!("{exactly}\r\n").as_bytes());
        let words = screen.last_words().expect("there is text");
        assert_eq!(words.excerpt(), exactly, "the limit itself is not a cut");
    }

    #[test]
    fn the_cut_counts_characters_not_bytes() {
        let mut screen = Screen::new(10, 300);
        let wide = "\u{3042}".repeat(250);
        screen.process(format!("{wide}\r\n").as_bytes());
        let words = screen.last_words().expect("there is text");
        let excerpt = words.excerpt();
        assert_eq!(excerpt.chars().count(), WORDS_CHARS);
        assert!(excerpt.ends_with('\u{2026}'));
    }

    #[test]
    fn the_alternate_screen_has_no_words_and_the_main_grid_after_it_does() {
        let mut screen = Screen::new(10, 40);
        screen.process(b"\x1b[?1049hfooter of a full-screen UI");
        assert_eq!(screen.last_words(), None);
        screen.process(b"\x1b[?1049l");
        screen.process(b"died after leaving it\r\n");
        let words = screen.last_words().expect("the main grid has text");
        assert_eq!(words.lines(), ["died after leaving it"]);
    }

    #[test]
    fn a_blank_screen_has_no_words() {
        assert_eq!(Screen::new(10, 40).last_words(), None);
    }

    #[test]
    fn taking_the_words_leaves_the_view_where_the_operator_put_it() {
        let mut screen = Screen::new(5, 40);
        for n in 1..=30 {
            screen.process(format!("line {n}\r\n").as_bytes());
        }
        screen.scroll(4);
        assert_eq!(screen.scrollback(), 4);
        let words = screen.last_words().expect("there is text");
        assert_eq!(screen.scrollback(), 4);
        assert!(
            words.excerpt().ends_with("line 30"),
            "read from the live screen, not from where the view was: {}",
            words.excerpt()
        );
    }

    #[test]
    fn wants_sgr_mouse_is_false_before_any_child_output() {
        let screen = Screen::new(24, 80);
        assert!(!screen.wants_sgr_mouse());
    }

    #[test]
    fn wants_sgr_mouse_is_true_once_the_child_enables_any_motion_mode_and_sgr_encoding() {
        let mut screen = Screen::new(24, 80);
        // `\x1b[?1003h` (any-motion mode) + `\x1b[?1006h` (SGR encoding) —
        // the pair a modern full-screen TUI enables together.
        screen.process(b"\x1b[?1003h\x1b[?1006h");
        assert!(screen.wants_sgr_mouse());
    }

    #[test]
    fn wants_sgr_mouse_is_false_when_the_encoding_is_not_sgr() {
        let mut screen = Screen::new(24, 80);
        // `\x1b[?1000h` (press-release mode) + `\x1b[?1005h` (UTF-8
        // encoding, not SGR) — a legacy child banto has no encoder for.
        screen.process(b"\x1b[?1000h\x1b[?1005h");
        assert!(!screen.wants_sgr_mouse());
    }

    #[test]
    fn wants_sgr_mouse_is_false_once_the_child_disables_mouse_mode_again() {
        let mut screen = Screen::new(24, 80);
        screen.process(b"\x1b[?1003h\x1b[?1006h");
        assert!(screen.wants_sgr_mouse());
        screen.process(b"\x1b[?1003l");
        assert!(!screen.wants_sgr_mouse());
    }

    /// Writes `n` numbered, newline-terminated lines (`"line0\r\n"`,
    /// `"line1\r\n"`, ...) — enough of them, against `screen`'s small test
    /// size, to push several off the top into scrollback.
    fn write_numbered_lines(screen: &mut Screen, n: u32) {
        for i in 0..n {
            screen.process(format!("line{i}\r\n").as_bytes());
        }
    }

    #[test]
    fn scrolling_back_reveals_a_line_that_scrolled_off_the_top() {
        let mut screen = Screen::new(4, 20);
        write_numbered_lines(&mut screen, 10);
        assert!(!screen.screen().contents().contains("line0"));

        screen.scroll(1_000_000); // clamps to however much scrollback exists
        assert!(screen.screen().contents().contains("line0"));
    }

    #[test]
    fn staying_at_the_bottom_keeps_following_new_output() {
        let mut screen = Screen::new(4, 20);
        write_numbered_lines(&mut screen, 10);
        assert_eq!(screen.scrollback(), 0);

        screen.process(b"line10\r\n");
        assert_eq!(
            screen.scrollback(),
            0,
            "a pane at the live bottom must keep following new output"
        );
    }

    #[test]
    fn scrolled_back_view_does_not_move_when_new_output_arrives() {
        // Windows-Terminal-style "don't yank" behavior: reading history must
        // not get dragged around by output the operator isn't watching.
        let mut screen = Screen::new(4, 20);
        write_numbered_lines(&mut screen, 10);
        screen.scroll(1_000_000); // clamp to the very oldest lines
        let before = screen.screen().contents();

        screen.process(b"line10\r\n"); // pushes one more old line into scrollback
        let after = screen.screen().contents();

        assert_eq!(
            before, after,
            "new output must not move what a scrolled-back pane is showing"
        );
    }

    #[test]
    fn scroll_is_clamped_at_the_live_bottom() {
        let mut screen = Screen::new(4, 20);
        screen.process(b"one line\r\n");
        screen.scroll(-5); // already at the bottom — must not underflow
        assert_eq!(screen.scrollback(), 0);
    }

    #[test]
    fn scroll_is_clamped_to_however_much_scrollback_actually_exists() {
        let mut screen = Screen::new(4, 20);
        write_numbered_lines(&mut screen, 10);

        screen.scroll(1_000_000);
        assert!(screen.screen().contents().contains("line0"));
        let clamped = screen.scrollback();
        screen.scroll(1); // one more step past the true max is still a no-op
        assert_eq!(screen.scrollback(), clamped);
    }

    #[test]
    fn scroll_is_a_no_op_while_the_child_uses_the_alternate_screen() {
        let mut screen = Screen::new(4, 20);
        write_numbered_lines(&mut screen, 10);
        screen.process(b"\x1b[?1049h"); // enter alternate screen, as a full-screen TUI would
        assert!(screen.screen().alternate_screen());

        screen.scroll(1_000_000);
        assert_eq!(
            screen.scrollback(),
            0,
            "vt100's alternate grid has zero scrollback capacity, so this always clamps to 0"
        );
    }

    /// The live screen's rows, trimmed on the right.
    fn live_rows(screen: &Screen) -> Vec<String> {
        let (_, cols) = screen.size();
        screen
            .screen()
            .rows(0, cols)
            .map(|row| row.trim_end().to_string())
            .collect()
    }

    /// Every line the pane holds, oldest first: the scrollback and then the
    /// live screen. Leaves the view at the live bottom.
    fn every_line(screen: &mut Screen) -> Vec<String> {
        let back = screen.screen().scrollback_len();
        let mut lines = Vec::new();
        for offset in (1..=back).rev() {
            screen.scroll(-1_000_000);
            screen.scroll(isize::try_from(offset).unwrap());
            lines.push(live_rows(screen).remove(0));
        }
        screen.scroll(-1_000_000);
        lines.extend(live_rows(screen));
        lines
    }

    // --- What a resize does to the rows: xterm's, not the old fork's ---
    //
    // The old fork kept the top of the screen fixed: shrinking cut rows off
    // the bottom, growing added blank rows, and the scrollback was left
    // alone. `vt100` 0.18.1 does what xterm does (`Grid::set_size`): shrinking
    // pushes the top rows into the scrollback just far enough to keep the
    // cursor's row on the screen, and growing pulls rows back out of it, the
    // cursor going with its row. Under ConPTY, which redraws the whole screen
    // from the top after a resize, that moves where rows are lost (see "A
    // resize loses rows under ConPTY" in the emporium document). These tests
    // pin the rows, not only the size, so that a `vt100` which went back to
    // either old behaviour is noticed.

    #[test]
    fn shrinking_pushes_the_top_rows_into_the_scrollback_and_keeps_the_cursor_row() {
        let mut screen = Screen::new(6, 20);
        write_numbered_lines(&mut screen, 10); // the cursor is left on the empty last row
        assert_eq!(
            live_rows(&screen),
            ["line5", "line6", "line7", "line8", "line9", ""]
        );

        assert!(screen.resize(3, 20));

        assert_eq!(live_rows(&screen), ["line8", "line9", ""]);
        assert_eq!(
            screen.screen().cursor_position(),
            (2, 0),
            "the cursor stays on its own row"
        );
        let lines = every_line(&mut screen);
        let expected: Vec<String> = (0..10)
            .map(|i| format!("line{i}"))
            .chain(std::iter::once(String::new()))
            .collect();
        assert_eq!(lines, expected, "no row was lost: the scrollback has them");
    }

    #[test]
    fn growing_pulls_rows_back_out_of_the_scrollback_and_the_cursor_goes_with_its_row() {
        let mut screen = Screen::new(4, 20);
        write_numbered_lines(&mut screen, 10);
        assert_eq!(live_rows(&screen), ["line7", "line8", "line9", ""]);
        assert_eq!(screen.screen().cursor_position(), (3, 0));

        assert!(screen.resize(6, 20));

        // A `vt100` that did not pull rows back would show the old four rows
        // and two blank ones under them, the cursor still on row 3: this test
        // flips then, and so does what ConPTY loses (the emporium document).
        assert_eq!(
            live_rows(&screen),
            ["line5", "line6", "line7", "line8", "line9", ""]
        );
        assert_eq!(screen.screen().cursor_position(), (5, 0));
    }

    #[test]
    fn a_resize_puts_the_scroll_region_back_to_the_whole_screen() {
        let mut screen = Screen::new(6, 20);
        // A region of rows 2 to 3, then the row that a whole-screen scroll
        // would push into the scrollback.
        screen.process(b"T\x1b[2;3r");
        assert!(screen.resize(8, 20));

        // A line feed on the last row scrolls the screen if the region is the
        // whole screen again; it would not if the old region survived, as the
        // row is outside it.
        screen.process(b"\x1b[8;1H\n");

        assert_eq!(
            screen.screen().scrollback_len(),
            1,
            "the top row was scrolled off: the region is the whole screen"
        );
    }

    #[test]
    fn resize_does_not_reset_the_scrollback_position() {
        let mut screen = Screen::new(4, 20);
        write_numbered_lines(&mut screen, 10);
        screen.scroll(3);
        assert_eq!(live_rows(&screen), ["line4", "line5", "line6", "line7"]);

        screen.resize(6, 20);

        assert_eq!(
            screen.scrollback(),
            3,
            "a resize must not yank a scrolled-back pane down to the live bottom"
        );
        // The offset counts rows from the live screen as the resize left it,
        // which pulled two rows (line5, line6) into it: the view is the three
        // rows above the live screen and the first three of it.
        assert_eq!(
            live_rows(&screen),
            ["line2", "line3", "line4", "line5", "line6", "line7"],
            "and it shows the rows that are there after the resize"
        );
    }

    #[test]
    fn audible_bell_is_handed_over_once() {
        let mut screen = Screen::new(4, 20);
        screen.process(b"\x07\x07");
        assert!(screen.take_audible_bell());
        assert!(!screen.take_audible_bell());
    }

    // --- OSC 8 hyperlink close forms: does the pen state actually clear? ---
    //
    // Hand-made synthetic bytes only (repo invariant 2) — no captured session
    // data. Probes which `OSC 8` close spellings `vt100` recognises as "close
    // the current hyperlink": `perform.rs`'s `osc_dispatch` takes an `OSC 8`
    // with a parameter field and a URI field, the URI empty for a close. A
    // form it does not match (a bare `OSC 8`, no semicolons) falls through to
    // `unhandled_osc`, and the link, which `vt100` holds apart from the SGR
    // attributes, stays open, so every later cell inherits it. Column 0 is
    // always the link's own first character ("L"); the id checked afterward
    // ("P") is one cell past whatever close form was sent.
    //
    // The "leaves the link stuck" tests (the bare `OSC 8`, and `OSC 8` with one
    // semicolon) assert a gap that is not closed and is not a contract this
    // crate protects. The operator chose to close
    // it in the frame (an OSC 8 close at each frame's end in
    // `banto/src/embedded/emporium.rs`, aimed at a separate mechanism: the
    // cell diff can transmit an open with its paired close skipped), not by
    // patching the parser. If the parser ever closes on one of these forms,
    // those assertions flip to `None`. They are a record of what `vt100`
    // does, not a choice, and not a defect found only here: tmux's
    // `input_osc_8` (input.c) does not close on either form. `input_exec_osc`
    // has already taken the `8` and the `;` after it off the string, so
    // `input_osc_8` sees an empty string for both `OSC 8 ST` and `OSC 8 ; ST`,
    // finds no `;` in it, logs "bad OSC 8" and leaves the link as it was. It
    // closes only when a `;` is left in what it sees and nothing follows
    // that, which is `OSC 8 ; ; ST`.

    fn hyperlink_id_at(screen: &Screen, col: u16) -> Option<u16> {
        screen
            .screen()
            .cell(0, col)
            .expect("cell in bounds")
            .hyperlink_id()
            .map(std::num::NonZeroU16::get)
    }

    #[test]
    fn standard_two_semicolon_close_terminated_by_st_clears_the_link() {
        let mut screen = Screen::new(1, 20);
        screen.process(b"\x1b]8;;http://example.com\x1b\\L\x1b]8;;\x1b\\P");
        assert!(hyperlink_id_at(&screen, 0).is_some(), "L must be linked");
        assert_eq!(
            hyperlink_id_at(&screen, 1),
            None,
            "P after a standard ';;' ST-terminated close must not be linked"
        );
    }

    #[test]
    fn standard_two_semicolon_close_terminated_by_bel_clears_the_link() {
        let mut screen = Screen::new(1, 20);
        screen.process(b"\x1b]8;;http://example.com\x1b\\L\x1b]8;;\x07P");
        assert!(hyperlink_id_at(&screen, 0).is_some(), "L must be linked");
        assert_eq!(
            hyperlink_id_at(&screen, 1),
            None,
            "P after a standard ';;' BEL-terminated close must not be linked"
        );
    }

    #[test]
    fn bare_close_with_no_semicolons_terminated_by_st_leaves_the_link_stuck() {
        let mut screen = Screen::new(1, 20);
        screen.process(b"\x1b]8;;http://example.com\x1b\\L\x1b]8\x1b\\P");
        assert!(hyperlink_id_at(&screen, 0).is_some(), "L must be linked");
        // `osc_dispatch`'s `OSC 8` arm needs a parameter field and a URI
        // field, so a one-param `OSC 8` falls to `unhandled_osc` and never
        // reaches `set_hyperlink`. If this ever starts failing, the gap has
        // closed: see the comment above the test group.
        assert!(
            hyperlink_id_at(&screen, 1).is_some(),
            "a bare 'OSC 8 ST' close (no semicolons) does not match the `OSC 8` arm \
             and never reaches set_hyperlink — P stays linked"
        );
    }

    #[test]
    fn bare_close_with_no_semicolons_terminated_by_bel_leaves_the_link_stuck() {
        let mut screen = Screen::new(1, 20);
        screen.process(b"\x1b]8;;http://example.com\x1b\\L\x1b]8\x07P");
        assert!(hyperlink_id_at(&screen, 0).is_some(), "L must be linked");
        assert!(
            hyperlink_id_at(&screen, 1).is_some(),
            "a bare 'OSC 8 BEL' close (no semicolons) does not match the `OSC 8` arm \
             and never reaches set_hyperlink — P stays linked"
        );
    }

    #[test]
    fn a_close_with_one_semicolon_leaves_the_link_stuck_for_either_terminator() {
        // `OSC 8 ; ST` and `OSC 8 ; BEL`: the parameter field is there and
        // the URI field is not. `vt100`'s `osc_dispatch` needs both
        // fields, so neither reaches `set_hyperlink`. (The model this crate
        // used before treated the ST form as a close. See the comment above
        // the test group for why this is recorded and not fixed.)
        for (name, close) in [("ST", &b"\x1b]8;\x1b\\"[..]), ("BEL", &b"\x1b]8;\x07"[..])] {
            let mut screen = Screen::new(1, 20);
            screen.process(b"\x1b]8;;http://example.com\x1b\\L");
            screen.process(close);
            screen.process(b"P");
            assert!(hyperlink_id_at(&screen, 0).is_some(), "L must be linked");
            assert!(
                hyperlink_id_at(&screen, 1).is_some(),
                "'OSC 8 ; {name}' does not close: P stays linked"
            );
        }
    }

    #[test]
    fn the_same_uri_under_two_ids_is_two_links_and_without_an_id_it_is_one_more() {
        // The table is keyed on the URI and the id together. A program that
        // opens one address under two ids gets two numbers, and so does the
        // one that gives it no id: a renderer that merges cells by number
        // (`link_merge`) does not join them.
        let mut screen = Screen::new(1, 20);
        screen.process(b"\x1b]8;id=a;http://example.com\x1b\\A");
        screen.process(b"\x1b]8;id=b;http://example.com\x1b\\B");
        screen.process(b"\x1b]8;;http://example.com\x1b\\C");
        screen.process(b"\x1b]8;id=a;http://example.com\x1b\\D");
        let ids: Vec<_> = (0..4).map(|c| hyperlink_id_at(&screen, c)).collect();
        assert!(ids.iter().all(Option::is_some));
        assert_eq!(ids[0], ids[3], "the same URI and id is the same link");
        assert_ne!(ids[0], ids[1], "another id is another link");
        assert_ne!(ids[0], ids[2], "no id is another link again");
        assert_ne!(ids[1], ids[2]);
    }

    #[test]
    fn saving_and_restoring_the_cursor_does_not_save_or_restore_the_link() {
        // DECSC / DECRC (`ESC 7` / `ESC 8`) restore the cursor and the
        // attributes; `vt100` keeps the link apart from the attributes and
        // does not restore it. tmux does the other thing: `input_save_state`
        // copies the whole pen cell, link included, and `input_restore_state`
        // puts it back. A program that saves the cursor inside a link,
        // closes the link and restores would find its text linked again
        // under tmux, and not here. A record, not a contract.
        let mut screen = Screen::new(1, 20);
        screen.process(b"\x1b]8;;http://example.com\x1b\\L\x1b7");
        screen.process(b"\x1b]8;;\x1b\\");
        screen.process(b"\x1b8P");
        assert!(hyperlink_id_at(&screen, 0).is_some(), "L must be linked");
        assert_eq!(
            hyperlink_id_at(&screen, 1),
            None,
            "the restore moved the cursor back but did not open the link again"
        );
    }

    #[test]
    fn a_close_with_a_populated_id_param_and_empty_uri_still_clears() {
        // OSC 8 ; id=foo ; ST — parameters non-empty, URI empty. An empty URI
        // is what closes, whatever the parameters say.
        let mut screen = Screen::new(1, 20);
        screen.process(b"\x1b]8;;http://example.com\x1b\\L\x1b]8;id=foo;\x1b\\P");
        assert!(hyperlink_id_at(&screen, 0).is_some(), "L must be linked");
        assert_eq!(
            hyperlink_id_at(&screen, 1),
            None,
            "a populated id_params field must not by itself prevent an empty-uri close"
        );
    }

    #[test]
    fn a_close_split_across_two_process_calls_at_an_awkward_byte_boundary_still_clears() {
        // The close's own bytes (`\x1b]8;;\x1b\\`) are split mid-sequence,
        // as an OS-buffered PTY read could split it. `vte`'s own state
        // machine is what has to reassemble this, not banto or the fork —
        // this documents that the reassembly does happen, not that this
        // repo built it.
        let mut screen = Screen::new(1, 20);
        screen.process(b"\x1b]8;;http://example.com\x1b\\L");
        screen.process(b"\x1b]8;"); // split mid-OSC-8, before the second ';'
        screen.process(b";\x1b\\P");
        assert!(hyperlink_id_at(&screen, 0).is_some(), "L must be linked");
        assert_eq!(
            hyperlink_id_at(&screen, 1),
            None,
            "a close split across two process() calls must still clear the link"
        );
    }

    #[test]
    fn an_sgr_reset_does_not_end_a_link_only_an_osc_8_close_does() {
        // No OSC 8 close is sent here, only a plain SGR reset (`ESC[0m`).
        // `vt100` keeps the link apart from the SGR attributes, as tmux does
        // (`input_csi_dispatch_sgr`, `case 0` in input.c, resets the pen to
        // the default cell and puts its `link` back), so P is still
        // under L's link. The model this replaced held the link in its
        // attributes and cleared it here; this is the behaviour that changed.
        let mut screen = Screen::new(1, 20);
        screen.process(b"\x1b]8;;http://example.com\x1b\\L\x1b[0mP");
        let linked = hyperlink_id_at(&screen, 0);
        assert!(linked.is_some(), "L must be linked");
        assert_eq!(
            hyperlink_id_at(&screen, 1),
            linked,
            "a plain SGR reset must not end the link"
        );
    }
}

#[cfg(test)]
mod state_report_tests {
    use super::*;
    use crate::program_state::BlockedKind;

    const WORKING: &[u8] = b"\x1b]7501;state=working:app=codex\x1b\\";

    fn fed(chunks: &[&[u8]]) -> Screen {
        let mut screen = Screen::new(4, 40);
        for chunk in chunks {
            screen.process(chunk);
        }
        screen
    }

    #[test]
    fn a_whole_report_is_taken_in_with_either_terminator() {
        assert_eq!(
            fed(&[WORKING]).reported_state(),
            Some(ReportedState::Working)
        );
        assert_eq!(
            fed(&[b"\x1b]7501;state=idle:app=codex\x07"]).reported_state(),
            Some(ReportedState::Idle)
        );
    }

    #[test]
    fn a_report_split_anywhere_across_two_or_three_chunks_is_still_one_report() {
        let text: &[u8] = b"\x1b]7501;state=blocked:app=codex:kind=permission\x1b\\";
        let expected = Some(ReportedState::Blocked(Some(BlockedKind::Permission)));
        for cut in 1..text.len() {
            let screen = fed(&[&text[..cut], &text[cut..]]);
            assert_eq!(screen.reported_state(), expected, "cut at {cut}");
        }
        for first in 1..text.len() - 1 {
            for second in first + 1..text.len() {
                let screen = fed(&[&text[..first], &text[first..second], &text[second..]]);
                assert_eq!(screen.reported_state(), expected, "cuts {first},{second}");
            }
        }
        // One byte at a time is the extreme.
        let bytes: Vec<&[u8]> = text.chunks(1).collect();
        assert_eq!(fed(&bytes).reported_state(), expected);
    }

    #[test]
    fn fields_in_either_order_and_clear_and_the_claude_query() {
        assert_eq!(
            fed(&[b"\x1b]7501;kind=question:app=codex:state=blocked\x07"]).reported_state(),
            Some(ReportedState::Blocked(Some(BlockedKind::Question)))
        );
        let mut screen = fed(&[WORKING]);
        screen.process(b"\x1b]7501;state=clear\x1b\\");
        assert_eq!(screen.reported_state(), None, "clear");

        // Claude Code's query-shaped sequence and an unknown state change nothing.
        let mut screen = fed(&[WORKING]);
        screen.process(b"\x1b]7501;?\x07");
        screen.process(b"\x1b]7501;state=sleeping:app=codex\x1b\\");
        assert_eq!(screen.reported_state(), Some(ReportedState::Working));
        assert_eq!(fed(&[b"\x1b]7501;?\x07"]).reported_state(), None);
    }

    #[test]
    fn an_over_long_payload_is_not_a_report_and_the_next_one_still_is() {
        let mut screen = Screen::new(4, 40);
        let mut long = b"\x1b]7501;state=idle:app=codex:".to_vec();
        long.extend(std::iter::repeat_n(b'x', 5000));
        long.extend_from_slice(b"\x1b\\");
        screen.process(&long);
        assert_eq!(screen.reported_state(), None);
        screen.process(WORKING);
        assert_eq!(screen.reported_state(), Some(ReportedState::Working));
    }

    #[test]
    fn a_query_and_a_report_in_either_order_leave_the_report() {
        let query = b"\x1b]7501;?\x07".as_slice();
        let query_with_lists = b"\x1b]7501;?:states=idle,working:kinds=question\x1b\\".as_slice();
        for query in [query, query_with_lists] {
            assert_eq!(
                fed(&[query, WORKING]).reported_state(),
                Some(ReportedState::Working),
                "query first"
            );
            assert_eq!(
                fed(&[WORKING, query]).reported_state(),
                Some(ReportedState::Working),
                "report first"
            );
            // Fed as one chunk, with nothing between them.
            let mut joined = query.to_vec();
            joined.extend_from_slice(WORKING);
            assert_eq!(
                fed(&[&joined]).reported_state(),
                Some(ReportedState::Working)
            );
        }
    }

    /// What the parser (vte under `vt100`) does with a report that touches
    /// another escape sequence. Each row is the behaviour of the pinned parser
    /// today, not something this code decides; a parser upgrade that changes one
    /// should be looked at, not silently followed.
    #[test]
    fn a_report_next_to_other_escape_sequences_is_read_as_the_parser_reads_them() {
        use ReportedState::{Idle, Working};
        let cases: &[(&str, &[u8], Option<ReportedState>)] = &[
            (
                "straight after a CSI",
                b"\x1b[31m\x1b[1;1H\x1b]7501;state=working\x07",
                Some(Working),
            ),
            (
                "straight before one",
                b"\x1b]7501;state=working\x07\x1b[31m",
                Some(Working),
            ),
            (
                "after an OSC 0 title ended by BEL",
                b"\x1b]0;a title\x07\x1b]7501;state=working\x07",
                Some(Working),
            ),
            (
                "after an OSC 0 title ended by ST",
                b"\x1b]0;a title\x1b\\\x1b]7501;state=idle\x1b\\",
                Some(Idle),
            ),
            (
                "inside the title's own text it is just text",
                b"\x1b]0;7501;state=working\x07",
                None,
            ),
            (
                "after an OSC 0 title left open: the ESC ends it and the next starts",
                b"\x1b]0;a titl\x1b]7501;state=working\x07",
                Some(Working),
            ),
            (
                "cut short by a CSI: the ESC ends it, with what it had so far",
                b"\x1b]7501;state=work\x1b[31m",
                None,
            ),
            (
                "cut short by a CSI after a whole state: the ESC ends it and it counts",
                b"\x1b]7501;state=working\x1b[31m",
                Some(Working),
            ),
            (
                "cancelled by CAN after a whole state: the parser still dispatches it",
                b"]7501;state=working",
                Some(Working),
            ),
            (
                "cancelled by SUB part-way through the state",
                b"]7501;state=working",
                None,
            ),
            (
                "in a DCS, as its data (no ESC, so the DCS does not end)",
                b"\x1bPq]7501;state=working\x07\x1b\\",
                None,
            ),
            (
                "right after a DCS ended by ST",
                b"\x1bPqdata\x1b\\\x1b]7501;state=working\x07",
                Some(Working),
            ),
            (
                "right after a DCS that an ESC cut short",
                b"\x1bPqdata\x1b]7501;state=working\x07",
                Some(Working),
            ),
            (
                "in an APC, as its data",
                b"\x1b_]7501;state=working\x07\x1b\\",
                None,
            ),
            (
                "right after an APC that an ESC cut short",
                b"\x1b_x\x1b]7501;state=working\x07",
                Some(Working),
            ),
        ];
        for (what, bytes, expected) in cases {
            assert_eq!(fed(&[bytes]).reported_state(), *expected, "{what}");
        }
    }

    /// A report whose `state` field comes after `semicolons` `;` in the payload.
    fn after_semicolons(semicolons: usize, tail: &str) -> Vec<u8> {
        format!("\x1b]7501;x{}{tail}\x07", ";".repeat(semicolons)).into_bytes()
    }

    const IDLE: &[u8] = b"\x1b]7501;state=idle\x07";

    #[test]
    fn the_parsers_parameter_limit_loses_a_state_after_the_fifteenth_semicolon_and_no_earlier() {
        // vte keeps the number and fifteen more parameters: the text after the
        // sixteenth `;` of the whole sequence, which is the fifteenth of the
        // payload, never arrives. The state field in the sixteenth parameter
        // does; in the seventeenth it does not, and the report is taken as cut
        // short, which ends what the pane reported before.
        let state = ":state=working";
        let mut at_the_edge = fed(&[IDLE]);
        at_the_edge.process(&after_semicolons(14, state));
        assert_eq!(at_the_edge.reported_state(), Some(ReportedState::Working));

        let mut past_it = fed(&[IDLE]);
        assert_eq!(past_it.reported_state(), Some(ReportedState::Idle));
        past_it.process(&after_semicolons(15, state));
        assert_eq!(past_it.reported_state(), None, "cut: nothing is believed");
        past_it.process(&after_semicolons(40, state));
        assert_eq!(past_it.reported_state(), None);
        // And the next whole report is taken as usual.
        past_it.process(WORKING);
        assert_eq!(past_it.reported_state(), Some(ReportedState::Working));
    }

    #[test]
    fn a_cut_report_that_still_carries_its_state_is_applied() {
        let mut screen = fed(&[IDLE]);
        let early = format!("\x1b]7501;state=working:title=t{}\x07", ";x".repeat(30));
        screen.process(early.as_bytes());
        assert_eq!(screen.reported_state(), Some(ReportedState::Working));
        let early_clear = format!("\x1b]7501;title=t:state=clear:y{}\x07", ";x".repeat(30));
        screen.process(early_clear.as_bytes());
        assert_eq!(screen.reported_state(), None);
    }

    #[test]
    fn a_query_and_a_short_unknown_payload_change_nothing_however_many_separators() {
        let mut screen = fed(&[WORKING]);
        screen.process(b"\x1b]7501;?\x07");
        screen.process(b"\x1b]7501;future=thing\x07");
        screen.process(b"\x1b]7501;progress=40:msg=aGk=\x07");
        // A query is never a report, cut short or not.
        let long_query = format!("\x1b]7501;?:states=idle{}\x07", ";working".repeat(30));
        screen.process(long_query.as_bytes());
        assert_eq!(screen.reported_state(), Some(ReportedState::Working));
    }

    #[test]
    fn a_stateless_payload_is_a_cut_only_once_it_fills_every_parameter_the_parser_keeps() {
        // Fifteen parameters in all (the number and fourteen more) lost nothing
        // and says nothing; sixteen may have lost something, and cannot say.
        let payload =
            |parameters: usize| format!("]7501;x{}", ";x".repeat(parameters - 1)).into_bytes();
        let mut screen = fed(&[WORKING]);
        screen.process(&payload(14));
        assert_eq!(screen.reported_state(), Some(ReportedState::Working));
        screen.process(&payload(15));
        assert_eq!(screen.reported_state(), None);
    }

    #[test]
    fn a_cut_report_that_names_a_sub_record_leaves_the_root_state_alone() {
        // `id=` arrived, so the report was about a sub-record, whatever else
        // was lost.
        let mut screen = fed(&[WORKING]);
        screen.process(&after_semicolons(20, ":state=idle"));
        assert_eq!(screen.reported_state(), None, "no id arrived: the root");

        let mut screen = fed(&[WORKING]);
        let named = format!("\x1b]7501;id=build:x{}:state=idle\x07", ";".repeat(20));
        screen.process(named.as_bytes());
        assert_eq!(screen.reported_state(), Some(ReportedState::Working));
    }

    #[test]
    fn a_report_about_a_sub_record_leaves_the_root_state_alone() {
        let mut screen = fed(&[WORKING]);
        screen.process(b"\x1b]7501;state=blocked:id=build/tests:kind=permission\x1b\\");
        screen.process(b"\x1b]7501;state=idle:id=lint\x07");
        assert_eq!(screen.reported_state(), Some(ReportedState::Working));
        // Clearing a sub-record is not clearing the pane.
        screen.process(b"\x1b]7501;state=clear:id=build/tests\x1b\\");
        screen.process(b"\x1b]7501;id=lint:state=clear\x1b\\");
        assert_eq!(screen.reported_state(), Some(ReportedState::Working));
        // The root record still answers to a report without an id.
        screen.process(b"\x1b]7501;state=done:app=codex\x1b\\");
        assert_eq!(screen.reported_state(), Some(ReportedState::Done));
    }

    #[test]
    fn the_feature_detection_form_with_its_lists_is_not_a_report() {
        let mut screen = fed(&[WORKING]);
        screen.process(b"\x1b]7501;?:states=idle,working,blocked:kinds=permission\x07");
        assert_eq!(screen.reported_state(), Some(ReportedState::Working));
    }

    #[test]
    fn the_protocols_four_thousand_ninety_six_bytes_are_read_and_one_more_is_not() {
        let report = |payload_len: usize| {
            let head = "state=idle:x=";
            let mut bytes = b"\x1b]7501;".to_vec();
            bytes.extend_from_slice(head.as_bytes());
            bytes.extend(std::iter::repeat_n(b'y', payload_len - head.len()));
            bytes.extend_from_slice(b"\x1b\\");
            bytes
        };
        assert_eq!(
            fed(&[&report(4096)]).reported_state(),
            Some(ReportedState::Idle)
        );
        assert_eq!(fed(&[&report(4097)]).reported_state(), None);
    }

    #[test]
    fn sequences_back_to_back_end_with_the_last_and_each_counts() {
        let mut both = Vec::new();
        both.extend_from_slice(b"\x1b]7501;state=working:app=codex\x1b\\");
        both.extend_from_slice(b"\x1b]7501;state=done:app=codex\x1b\\");
        let screen = fed(&[&both]);
        assert_eq!(screen.reported_state(), Some(ReportedState::Done));
    }

    #[test]
    fn the_bytes_still_reach_the_terminal_model_untouched() {
        // Text around the sequence is drawn exactly as it would be without it.
        let mut with = Screen::new(4, 40);
        with.process(b"ab\x1b]7501;state=idle:app=codex\x1b\\cd\r\n\x1b[31mred");
        let mut without = Screen::new(4, 40);
        without.process(b"abcd\r\n\x1b[31mred");
        assert_eq!(
            with.screen().contents(),
            without.screen().contents(),
            "contents"
        );
        assert_eq!(with.screen().contents(), "abcd\nred");
        assert_eq!(
            with.screen().cursor_position(),
            without.screen().cursor_position()
        );
    }

    #[test]
    fn a_new_screen_has_reported_nothing() {
        let screen = Screen::new(4, 40);
        assert_eq!(screen.reported_state(), None);
    }
}

#[cfg(test)]
mod floor_tests {
    use super::*;
    use std::panic::{AssertUnwindSafe, catch_unwind};

    /// Classes of child output that have made a terminal model panic or could:
    /// text that wraps, double-width glyphs (also at the last column), scrolling,
    /// insert and delete, regions of one and two rows, reverse index, absolute
    /// moves far off the grid, tabs, erase, the alternate screen, origin mode.
    const INPUTS: &[(&str, &str)] = &[
        ("wrap", "abcdefghijklmnopqrstuvwxyz0123456789"),
        ("newlines", "a\r\nb\r\nc\r\nd\r\ne\r\nf\r\ng\r\nh\r\n"),
        ("bare LF", "a\nb\nc\nd\ne\nf\n"),
        (
            "wide",
            "\u{3042}\u{3044}\u{3046}\u{3048}\u{304a}\u{304b}\u{304d}",
        ),
        ("text then wide", "ab\u{3042}cd\u{3044}"),
        ("emoji", "\u{1F600}\u{1F600}\u{1F600}\u{1F600}"),
        ("combining", "e\u{301}e\u{301}e\u{301}xyz"),
        ("vs16", "\u{2764}\u{fe0f}\u{2764}\u{fe0f}\u{2764}\u{fe0f}"),
        ("scroll up", "abc\x1b[3Sdef"),
        ("scroll down", "abc\x1b[3Tdef"),
        ("insert lines", "a\r\nb\x1b[2Lc"),
        ("delete lines", "a\r\nb\x1b[2Mc"),
        ("region 1;1", "\x1b[1;1rabcdef\r\nxyz"),
        ("region 2;2", "\x1b[2;2rabcdef\r\nxyz"),
        ("region 1;2", "\x1b[1;2rabcdef\r\nxyz\r\nuvw"),
        ("reverse index", "\x1bMabc\x1bM\x1bM"),
        ("clear and home", "abc\x1b[2J\x1b[Hdef"),
        ("move far", "\x1b[999;999Habcdef"),
        ("tabs", "\t\t\t\tabc\t\t"),
        ("ich dch ech", "abcdef\x1b[3@\x1b[3P\x1b[3X"),
        ("alternate screen", "\x1b[?1049habcdef\r\nxyz\x1b[?1049l"),
        ("save restore", "abc\x1b7def\x1b8ghi"),
        ("backspace", "\x08\x08\x08abc\x08\x08\x08\x08"),
        ("erase", "abc\x1b[2K\x1b[1J\x1b[0J\x1b[1K"),
        ("sgr", "\x1b[31mabcdef\x1b[0m\r\nghijkl"),
        ("no autowrap", "\x1b[?7labcdefghij"),
        ("origin mode", "\x1b[?6h\x1b[1;1Habc\r\ndef"),
    ];

    /// Which inputs panic a bare `vt100` parser of `rows` x `cols`, built that
    /// size, shrunk to it from 24x80 after some output, or grown from it to
    /// 24x80 mid-stream. The `vt100` parser itself, not `Screen`, which floors.
    /// Neither axis can be 0: `vt100` takes a `NonZeroU16`, so the size a
    /// pre-0.17 parser panicked on at creation cannot be asked for.
    fn panicking(rows: u16, cols: u16) -> Vec<&'static str> {
        let nz = |n| std::num::NonZeroU16::new(n).expect("a size with no rows or columns");
        let (nz_rows, nz_cols) = (nz(rows), nz(cols));
        let panics = |run: &dyn Fn()| catch_unwind(AssertUnwindSafe(run)).is_err();
        let mut failed = Vec::new();
        for (name, input) in INPUTS {
            let bytes = input.as_bytes();
            let fresh = || {
                let mut p = vt100::Parser::new(nz_rows, nz_cols, SCROLLBACK_LEN);
                p.process(bytes);
                p.process(bytes);
            };
            let shrunk = || {
                let mut p = vt100::Parser::new(nz(24), nz(80), SCROLLBACK_LEN);
                p.process(b"hello\r\nworld\r\n");
                p.set_size(nz_rows, nz_cols);
                p.process(bytes);
                p.process(bytes);
            };
            let grown = || {
                let mut p = vt100::Parser::new(nz_rows, nz_cols, SCROLLBACK_LEN);
                p.process(bytes);
                p.set_size(nz(24), nz(80));
                p.process(bytes);
            };
            if panics(&fresh) || panics(&shrunk) || panics(&grown) {
                failed.push(*name);
            }
        }
        failed
    }

    /// The floor, against the parser the product ships: nothing panics at or
    /// above it, on either axis, up to sizes well past it.
    #[test]
    fn a_screen_at_or_above_the_floor_never_panics_in_the_real_parser() {
        for rows in MIN_ROWS..=6 {
            for cols in MIN_COLS..=6 {
                assert_eq!(
                    panicking(rows, cols),
                    Vec::<&str>::new(),
                    "{rows}x{cols} is at or above the floor"
                );
            }
        }
    }

    /// What breaks below the floor today: nothing, which this records so that
    /// a parser change that brings a panic back is noticed (and the floor then
    /// reconsidered) rather than followed. It holds in both build profiles
    /// (measured in each). The parser before 0.17 panicked on wrapping text in
    /// one row, on a double-width glyph in one column (debug only), and at
    /// creation with no rows or columns; the last cannot be asked for, since
    /// `vt100` takes `NonZeroU16`s. A VS16 sequence in one column panicked in
    /// doy's v0.18.1 and no longer does (PR #56, which banto's branch carries).
    #[test]
    fn nothing_panics_below_the_floor_either_so_the_floor_is_a_margin_not_a_need() {
        for rows in 1..=6 {
            for cols in 1..=6 {
                assert_eq!(panicking(rows, cols), Vec::<&str>::new(), "{rows}x{cols}");
            }
        }
    }

    fn nz_size((rows, cols): (u16, u16)) -> (std::num::NonZeroU16, std::num::NonZeroU16) {
        non_zero(rows, cols)
    }

    #[test]
    fn a_screen_never_takes_a_size_below_the_floor() {
        for (rows, cols) in [(0, 0), (1, 1), (1, 80), (24, 1), (0, 80), (24, 0)] {
            let screen = Screen::new(rows, cols);
            assert_eq!(
                screen.size(),
                (rows.max(MIN_ROWS), cols.max(MIN_COLS)),
                "new {rows}x{cols}"
            );
            assert_eq!(screen.screen().size(), nz_size(screen.size()));
        }
        let mut screen = Screen::new(24, 80);
        assert!(screen.resize(1, 1), "24x80 to the floor is a change");
        assert_eq!(screen.size(), (MIN_ROWS, MIN_COLS));
        assert_eq!(screen.screen().size(), nz_size((MIN_ROWS, MIN_COLS)));
        assert!(!screen.resize(0, 0), "asking for less than the floor again");
        assert!(
            !screen.resize(1, 2),
            "is no change to a screen already there"
        );
        assert!(screen.resize(30, 100));
        assert_eq!(screen.size(), (30, 100));
    }

    #[test]
    fn a_prompt_report_is_latched_until_taken_whatever_follows_it() {
        let mut screen = Screen::new(24, 80);
        assert!(!screen.take_prompt_taken());
        screen.process(b"\x1b]7501;state=idle:app=antigravity\x07");
        assert!(!screen.take_prompt_taken(), "idle is no prompt");
        screen.process(
            b"\x1b]7501;state=working:app=antigravity\x07\x1b]7501;state=idle:app=antigravity\x07",
        );
        assert_eq!(screen.reported_state(), Some(ReportedState::Idle));
        assert!(screen.take_prompt_taken());
        assert!(!screen.take_prompt_taken(), "one-shot");
        for state in ["blocked", "done"] {
            screen.process(format!("\x1b]7501;state={state}:app=antigravity\x07").as_bytes());
            assert!(screen.take_prompt_taken(), "{state}");
        }
        // A sub-record's report says nothing of the pane's own.
        screen.process(b"\x1b]7501;id=sub:state=working:app=antigravity\x07");
        assert!(!screen.take_prompt_taken());
    }

    #[test]
    fn a_done_report_is_latched_until_taken_whatever_follows_it() {
        let mut screen = Screen::new(24, 80);
        for state in ["idle", "working", "blocked", "error"] {
            screen.process(format!("\x1b]7501;state={state}:app=antigravity\x07").as_bytes());
            assert!(!screen.take_turn_done(), "{state}");
        }
        screen.process(
            b"\x1b]7501;state=done:app=antigravity\x07\x1b]7501;state=idle:app=antigravity\x07",
        );
        assert!(screen.take_turn_done());
        assert!(!screen.take_turn_done(), "one-shot");
        screen.process(b"\x1b]7501;id=sub:state=done:app=antigravity\x07");
        assert!(
            !screen.take_turn_done(),
            "a sub-record's done is not the pane's"
        );
    }
}

/// What the emulator does with the cursor-movement and repeat sequences that
/// agents drive their redraws with. These pin behaviour, not an implementation:
/// whichever `vt100` backs [`Screen`] has to pass them. The bytes are made
/// up; none is an agent's own output.
#[cfg(test)]
mod escape_sequence_tests {
    use super::*;

    fn fed(rows: u16, cols: u16, chunks: &[&[u8]]) -> Screen {
        let mut screen = Screen::new(rows, cols);
        for chunk in chunks {
            screen.process(chunk);
        }
        screen
    }

    fn row(screen: &Screen, row: usize) -> String {
        let (_, cols) = screen.size();
        screen
            .screen()
            .rows(0, cols)
            .nth(row)
            .unwrap_or_default()
            .trim_end()
            .to_string()
    }

    fn cursor(screen: &Screen) -> (u16, u16) {
        screen.screen().cursor_position()
    }

    // REP (CSI Ps b). `vt100` follows xterm: it repeats the last character
    // printed and remembers it across controls and other sequences, and the
    // repeat wraps like printed text. tmux forgets the character after
    // anything that is not a printed one and stops at the line end; the
    // fork this model ran on before copied that. Those two differences are
    // pinned below as `vt100` has them, not as tmux does. agy's start-up
    // banner, the one measured user of REP, sends it straight after the
    // character, which both rules read the same way: of 554 REPs in its
    // recordings of 2026-12-13 every one followed a printed character.

    #[test]
    fn rep_prints_the_previous_character_n_more_times() {
        let screen = fed(2, 20, &[b"X\x1b[3b"]);
        assert_eq!(row(&screen, 0), "XXXX");
        assert_eq!(cursor(&screen), (0, 4));
    }

    #[test]
    fn rep_without_a_count_or_with_zero_prints_once() {
        assert_eq!(row(&fed(2, 20, &[b"X\x1b[b"]), 0), "XX");
        assert_eq!(row(&fed(2, 20, &[b"X\x1b[0b"]), 0), "XX");
    }

    #[test]
    fn rep_split_across_chunks_anywhere_is_still_one_rep() {
        let text: &[u8] = b"ab\x1b[3b";
        for cut in 1..text.len() {
            let screen = fed(2, 20, &[&text[..cut], &text[cut..]]);
            assert_eq!(row(&screen, 0), "abbbb", "cut at {cut}");
        }
        let bytes: Vec<&[u8]> = text.chunks(1).collect();
        assert_eq!(row(&fed(2, 20, &bytes), 0), "abbbb");
    }

    #[test]
    fn rep_repeats_a_double_width_character_as_a_whole() {
        let screen = fed(2, 20, &[b"\xe3\x81\x82\x1b[2b"]);
        assert_eq!(row(&screen, 0), "\u{3042}\u{3042}\u{3042}");
        assert_eq!(cursor(&screen), (0, 6));
    }

    #[test]
    fn rep_draws_with_the_attributes_in_force_when_it_arrives() {
        let screen = fed(2, 20, &[b"\x1b[1mX\x1b[2b"]);
        for col in 0..3 {
            let bold = screen.screen().cell(0, col).unwrap().bold();
            assert!(bold, "column {col}");
        }
        assert!(!screen.screen().cell(0, 3).unwrap().bold());
    }

    /// What `vt100` repeats after something other than a printed character:
    /// still the last one, as xterm does (tmux repeats nothing). Each case is
    /// `(what came between, bytes, row 0 after, row 1 after)`.
    #[test]
    fn rep_repeats_the_last_printed_character_across_other_sequences() {
        let cases: &[(&str, &[u8], &str, &str)] = &[
            ("nothing printed yet", b"\x1b[3b", "", ""),
            ("a carriage return", b"X\r\x1b[3b", "XXX", ""),
            ("a line feed", b"X\n\x1b[3b", "X", " XXX"),
            ("an escape", b"X\x1b7\x1b[3b", "XXXX", ""),
            ("a cursor move", b"X\x1b[2C\x1b[3b", "X  XXX", ""),
            ("an SGR", b"X\x1b[31m\x1b[3b", "XXXX", ""),
            ("an OSC", b"X\x1b]0;title\x07\x1b[3b", "XXXX", ""),
            ("another REP", b"X\x1b[1b\x1b[3b", "XXXXX", ""),
        ];
        for (what, bytes, first_row, second_row) in cases {
            let screen = fed(3, 20, &[bytes]);
            assert_eq!(row(&screen, 0), *first_row, "row 0 after {what}");
            assert_eq!(row(&screen, 1), *second_row, "row 1 after {what}");
            assert_eq!(row(&screen, 2), "", "row 2 after {what}");
        }
    }

    /// A repeat that runs past the line end wraps like printed text (tmux
    /// stops at the line end). Recorded so a change either way is noticed.
    #[test]
    fn rep_wraps_at_the_end_of_the_line_like_printed_text() {
        let screen = fed(3, 5, &[b"ab\x1b[9b"]);
        assert_eq!(row(&screen, 0), "abbbb");
        assert_eq!(row(&screen, 1), "bbbbb");
        assert_eq!(row(&screen, 2), "b", "ab and nine more is eleven cells");
    }

    // CBT (CSI Ps Z). Tab stops are every eight columns; a program cannot
    // move them here.

    fn cbt_from(col_one_based: u16, count: &str) -> u16 {
        let bytes = format!("\x1b[1;{col_one_based}H\x1b[{count}Z");
        cursor(&fed(2, 80, &[bytes.as_bytes()])).1
    }

    #[test]
    fn cbt_goes_back_to_the_previous_multiple_of_eight() {
        assert_eq!(cbt_from(13, ""), 8, "from column 12");
        assert_eq!(cbt_from(13, "1"), 8);
        assert_eq!(
            cbt_from(9, ""),
            0,
            "a stop itself is not 'the previous one'"
        );
        assert_eq!(cbt_from(8, ""), 0, "from column 7");
        assert_eq!(cbt_from(80, ""), 72, "from the last column");
    }

    #[test]
    fn cbt_counts_stops_and_halts_at_the_left_edge() {
        assert_eq!(
            cbt_from(30, "2"),
            16,
            "from column 29, two stops: 24 then 16"
        );
        assert_eq!(cbt_from(30, "4"), 0);
        assert_eq!(cbt_from(30, "99"), 0);
        assert_eq!(cbt_from(1, ""), 0);
    }

    #[test]
    fn cbt_split_across_chunks_still_moves() {
        let screen = fed(2, 80, &[b"\x1b[1;13H\x1b", b"[", b"Z"]);
        assert_eq!(cursor(&screen), (0, 8));
    }

    #[test]
    fn cbt_from_a_cursor_waiting_to_wrap_counts_from_the_last_column() {
        // 17 columns, filled: the cursor waits past the last column. Counting
        // from there would stop at 16, the stop under the wait; the last
        // column is 16, whose previous stop is 8.
        let screen = fed(2, 17, &[b"abcdefghijklmnopq\x1b[Z"]);
        assert_eq!(cursor(&screen), (0, 8));
    }

    // HPA, HPR and VPR (CSI Ps `, a, e).

    #[test]
    fn hpa_is_an_absolute_column_like_cha() {
        for params in ["", "0", "1", "8", "40", "999"] {
            let hpa = fed(3, 40, &[format!("abcdefghij\x1b[{params}`").as_bytes()]);
            let cha = fed(3, 40, &[format!("abcdefghij\x1b[{params}G").as_bytes()]);
            assert_eq!(cursor(&hpa), cursor(&cha), "params {params:?}");
        }
        assert_eq!(cursor(&fed(3, 40, &[b"abcdefghij\x1b[6`"])), (0, 5));
    }

    #[test]
    fn hpr_moves_right_and_stops_where_cuf_stops() {
        for params in ["", "0", "1", "3", "30", "999"] {
            let hpr = fed(3, 40, &[format!("ab\x1b[{params}a").as_bytes()]);
            let cuf = fed(3, 40, &[format!("ab\x1b[{params}C").as_bytes()]);
            assert_eq!(cursor(&hpr), cursor(&cuf), "params {params:?}");
        }
        assert_eq!(cursor(&fed(3, 40, &[b"ab\x1b[3a"])), (0, 5));
        assert_eq!(cursor(&fed(3, 40, &[b"ab\x1b[999a"])), (0, 39));
    }

    #[test]
    fn vpr_moves_down_and_stops_where_cud_stops() {
        for params in ["", "0", "1", "2", "999"] {
            let vpr = fed(4, 40, &[format!("ab\x1b[{params}e").as_bytes()]);
            let cud = fed(4, 40, &[format!("ab\x1b[{params}B").as_bytes()]);
            assert_eq!(cursor(&vpr), cursor(&cud), "params {params:?}");
        }
        assert_eq!(cursor(&fed(4, 40, &[b"ab\x1b[2e"])), (2, 2));
        assert_eq!(cursor(&fed(4, 40, &[b"ab\x1b[999e"])), (3, 2));
    }

    /// A VS16 sequence that widens a character in the last column wraps it to
    /// the next row. On a screen that scrolls with the wrap (the cursor on the
    /// last row) `vt100` v0.18.1 copied the cell from where it had been, which
    /// was by then the new blank row: the emoji was lost, the row that
    /// scrolled up kept a wide cell with no continuation, and the next write
    /// to that cell panicked in `text_cleanup` (doy/vt100-rust PR #56).
    #[test]
    fn a_vs16_emoji_widened_in_the_last_column_of_the_last_row_does_not_panic() {
        let screen = fed(
            3,
            4,
            &[b"\x1b[3;4H", "\u{2764}\u{fe0f}".as_bytes(), b"\x1b[2;4Hx"],
        );
        assert_eq!(
            row(&screen, 1),
            "   x",
            "x lands in the last column of the row that scrolled up"
        );
        assert_eq!(
            row(&screen, 2),
            "\u{2764}\u{fe0f}",
            "the emoji, on the new row"
        );
    }

    /// A narrow character in the last column that a VS16 then widens to two
    /// cells does not fit there: it moves to the next row, the cell it left
    /// stays blank. A record of what `vt100` does, from the same change as the
    /// test above (doy/vt100-rust PR #56).
    #[test]
    fn a_vs16_emoji_widened_in_the_last_column_moves_to_the_next_row() {
        let screen = fed(3, 4, &[b"\x1b[1;4H", "\u{2764}\u{fe0f}".as_bytes()]);
        assert_eq!(row(&screen, 0), "", "nothing is left in the last column");
        assert_eq!(
            row(&screen, 1),
            "\u{2764}\u{fe0f}",
            "the emoji, on the next row"
        );
        assert_eq!(cursor(&screen), (1, 2), "two cells wide");
    }

    // Behaviour a change of `vt100` could alter without notice: widths and the
    // cursor save that a program's redraw relies on.

    #[test]
    fn a_thumbs_up_with_a_skin_tone_takes_four_cells() {
        let screen = fed(2, 20, &[b"\xf0\x9f\x91\x8d\xf0\x9f\x8f\xbdz"]);
        assert_eq!(cursor(&screen), (0, 5), "four cells, then the 'z'");
    }

    #[test]
    fn a_flag_takes_two_cells() {
        let screen = fed(2, 20, &[b"\xf0\x9f\x87\xaf\xf0\x9f\x87\xb5z"]);
        assert_eq!(cursor(&screen), (0, 3), "two cells, then the 'z'");
    }

    #[test]
    fn csi_s_and_csi_u_save_and_restore_the_cursor() {
        let screen = fed(3, 20, &[b"ab\x1b[scd\r\nef\x1b[uX"]);
        assert_eq!(row(&screen, 0), "abXd");
        assert_eq!(cursor(&screen), (0, 3));
    }
}
