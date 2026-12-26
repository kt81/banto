//! What a staged tile says about its pane, drawn from a plain data struct the
//! shell assembles. Pure `(buffer, area, data)` like the other widgets here — it
//! reads nothing from the engine, so what it can show is exactly what
//! [`StripData`] carries.
//!
//! The status — agent, activity word — is one row for every member, an open
//! tile's TITLE ([`title_status_parts`], [`render_title_status`]) or a collapsed
//! member's row of the bench, which adds the time since the session was last
//! written ([`bench_status_parts`], [`render_bench_status`]).
//! The colours are the session list's own (`view::activity_color`,
//! `view::agent_label_color`), shared rather than copied, so a tile and the
//! sidebar dot cannot drift apart.

use std::time::{Duration, SystemTime};

use banto_core::display_text::{display_name, shorten_to_columns};
use banto_core::model::{Activity, AgentKind, humanize_age_compact};
use banto_core::progress::ProgressGlance;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use unicode_width::UnicodeWidthStr;

use crate::view::{activity_color, activity_word, agent_label_color};

/// What a staged tile shows about its pane. Every field is optional: a member
/// with no session row yet may have no agent or activity.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StripData {
    pub agent: Option<AgentKind>,
    pub activity: Option<Activity>,
    /// The Director's brigade has an open request for the operator's decision:
    /// the fixed tag ([`REQUEST_TAG`]) is drawn on the title row after the status
    /// ([`title_request_parts`]). Only a Director's tile has one.
    pub request: bool,
    /// The activity is idle only for want of a turn: a background command of the
    /// session is still running. Drawn as the mark [`BACKGROUND_MARK`] beside the
    /// word, and only beside a word.
    pub background: bool,
    /// An agy Worker whose pane has no turn open: nothing from outside starts it,
    /// and what is sent to it waits until a line is typed there. Drawn as
    /// [`NO_TURN_MARK`] beside the word, and only beside a word.
    pub no_turn: bool,
    /// The member has mail that nothing is going to make it read
    /// (`banto_core::unread_mail`). Drawn as [`UNREAD_MAIL_MARK`] where
    /// [`NO_TURN_MARK`] goes; the two are never both set.
    pub unread_mail: bool,
}

const SEPARATOR: &str = " \u{b7} ";

/// The mark a tile draws after `idle` while a background command of the session is
/// still running.
pub const BACKGROUND_MARK: &str = "bg";

/// The mark a tile draws after the word of an agy Worker that has no turn open.
/// Yellow, not gray: unlike a background command, it is something the operator
/// may have to act on.
pub const NO_TURN_MARK: &str = "no turn";

/// The mark a tile draws after the word of a member whose unread mail nothing is
/// delivering. Yellow like [`NO_TURN_MARK`], and for the same reason.
pub const UNREAD_MAIL_MARK: &str = "unread mail";

impl StripData {
    /// The yellow mark beside the word, if the tile has one.
    fn warning(&self) -> Option<&'static str> {
        if self.no_turn {
            Some(NO_TURN_MARK)
        } else {
            self.unread_mail.then_some(UNREAD_MAIL_MARK)
        }
    }
}

/// One coloured piece of the title status.
type Part = Option<(String, Color)>;

/// The status an open tile's title row carries: agent label, then activity
/// word, in the list's own words and colours (busy, waiting, idle), from the
/// same [`StripData`] as a bench row's ([`bench_status_parts`]), so the product
/// and the word are decided once whatever the tile's state. A session whose
/// turn has ended with a background command still running reads `idle · bg`
/// ([`BACKGROUND_MARK`]) where the word is.
///
/// As `room` cells run out the agent label goes first (`idle`), then everything:
/// never half a word, and never the word without its `bg`. A warning (`no turn`,
/// `unread mail`) is kept beside the word while both fit, then alone, and where
/// only the word fits the word is shown without it. A pane with no
/// activity known shows the agent alone, and nothing once that does not fit; a
/// pane with neither shows nothing.
pub fn title_status_parts(data: &StripData, room: usize) -> Vec<(String, Color)> {
    status_ladder(data)
        .into_iter()
        .find(|parts| parts_width(parts) <= room)
        .unwrap_or_default()
}

/// Every step of the title status, widest first, each as its coloured parts with
/// the separators in place: with the agent, then without it. A step that keeps
/// nothing, or that the wider step already is (no agent to shed), is not there.
/// The one place the steps are built, so the status alone ([`title_status_parts`])
/// and the status beside a request ([`title_request_parts`]) shed the same way.
/// The background mark is never a step of its own: it is kept exactly when the word
/// is. A warning is: a tile too narrow for both says the warning, and one too narrow
/// for that says what a healthy tile would.
///
/// There is no age here, on purpose: a tile's title row says what the pane is
/// doing now, and how long ago the session was last written is what a bench row
/// adds ([`bench_status_parts`]). What was removed from the title row on
/// 2026-11-22 was the age of the pane's *output*, which was kept for Codex as its
/// only liveness signal until a Codex tile got a word from the pane's own report;
/// do not add that one back (item 11 of
/// `docs/requirements/decision-2026-11-13-quitting-asks-about-what-could-be-lost-a-quiet-brigade-rings.md`).
fn status_ladder(data: &StripData) -> Vec<Vec<(String, Color)>> {
    let agent: Part = data
        .agent
        .map(|agent| (agent.label().to_string(), agent_label_color(agent)));
    let word: Part = data.activity.map(|activity| {
        (
            activity_word(activity).to_string(),
            activity_color(activity),
        )
    });
    // Grey, not busy's or waiting's colour: the word says the turn has ended, and
    // the mark says only that something is still running behind it.
    let mark: Part =
        (data.background && word.is_some()).then(|| (BACKGROUND_MARK.to_string(), Color::Gray));
    let warning: Part = data
        .warning()
        .filter(|_| word.is_some())
        .map(|mark| (mark.to_string(), Color::Yellow));
    let mut ladder: Vec<Vec<(String, Color)>> = Vec::new();
    for with_agent in [true, false] {
        let mut parts: Vec<(String, Color)> = Vec::new();
        for part in [
            if with_agent { &agent } else { &None },
            &word,
            &warning,
            &mark,
        ]
        .into_iter()
        .flatten()
        {
            if !parts.is_empty() {
                parts.push((SEPARATOR.to_string(), Color::DarkGray));
            }
            parts.push(part.clone());
        }
        if !parts.is_empty() && ladder.last() != Some(&parts) {
            ladder.push(parts);
        }
    }
    if let (Some(warning), Some(word)) = (warning, word) {
        ladder.push(vec![warning]);
        let mut healthy = vec![word];
        if let Some(mark) = mark {
            healthy.push((SEPARATOR.to_string(), Color::DarkGray));
            healthy.push(mark);
        }
        ladder.push(healthy);
    }
    ladder
}

fn parts_width(parts: &[(String, Color)]) -> usize {
    parts.iter().map(|(text, _)| text.width()).sum()
}

/// What a bench row's status can lose as the column narrows, in the order it is
/// lost: the product first, then the time, then the state word. The name is not
/// here because it is never lost. The one place the order is written, so a
/// change of it is one line.
const BENCH_DROP_ORDER: [BenchPiece; 3] = [BenchPiece::Product, BenchPiece::Age, BenchPiece::State];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BenchPiece {
    Product,
    Age,
    State,
}

/// The width the time counts for when a row decides what fits, whatever it reads
/// now (`now`, `5m`, `12m` are 3, 2 and 3 cells). Without it the time would come
/// and go as the clock moved from `9m` to `10m`, and the product beside it with
/// it. A time wider than this (`104w`) counts for its own width.
const AGE_FIT_WIDTH: usize = 3;

/// One piece of a bench row's status: what is drawn and the cells it counts for
/// when deciding whether it fits, which is not always the same.
#[derive(Debug, Clone, PartialEq, Eq)]
struct BenchText {
    text: String,
    color: Color,
    fit: usize,
}

/// Every step of a bench row's status, widest first: `12m · Claude · waiting`,
/// then without the product, then without the time too, then nothing — each
/// step keeping what [`BENCH_DROP_ORDER`] has not yet dropped. A step that keeps
/// nothing, or that the wider step already is (no time to shed), is not there.
/// The background mark goes with the state word, as on a title row.
///
/// A bench row has no request tag: only a Director has one, and a Director is
/// never on the bench.
fn bench_ladder(data: &StripData, age: Option<&str>) -> Vec<Vec<BenchText>> {
    let mut ladder: Vec<Vec<BenchText>> = Vec::new();
    for dropped in 0..=BENCH_DROP_ORDER.len() {
        let gone = &BENCH_DROP_ORDER[..dropped];
        let mut pieces: Vec<BenchText> = Vec::new();
        let mut push = |piece: BenchPiece, text: String, color: Color, fit: usize| {
            if gone.contains(&piece) {
                return;
            }
            if !pieces.is_empty() {
                pieces.push(BenchText {
                    text: SEPARATOR.to_string(),
                    color: Color::DarkGray,
                    fit: SEPARATOR.width(),
                });
            }
            pieces.push(BenchText { text, color, fit });
        };
        if let Some(age) = age {
            let fit = age.width().max(AGE_FIT_WIDTH);
            push(BenchPiece::Age, age.to_string(), Color::DarkGray, fit);
        }
        if let Some(agent) = data.agent {
            let label = agent.label().to_string();
            let fit = label.width();
            push(BenchPiece::Product, label, agent_label_color(agent), fit);
        }
        if let Some(activity) = data.activity {
            let word = activity_word(activity).to_string();
            let fit = word.width();
            push(BenchPiece::State, word, activity_color(activity), fit);
            if let Some(mark) = data.warning() {
                push(
                    BenchPiece::State,
                    mark.to_string(),
                    Color::Yellow,
                    mark.width(),
                );
            }
            if data.background {
                push(
                    BenchPiece::State,
                    BACKGROUND_MARK.to_string(),
                    Color::Gray,
                    BACKGROUND_MARK.width(),
                );
            }
        }
        if !pieces.is_empty() && ladder.last() != Some(&pieces) {
            ladder.push(pieces);
        }
    }
    // The title row's last two steps: the warning alone, then what a healthy row says.
    if let (Some(warning), Some(activity)) = (data.warning(), data.activity) {
        let piece = |text: &str, color| BenchText {
            text: text.to_string(),
            color,
            fit: text.width(),
        };
        ladder.push(vec![piece(warning, Color::Yellow)]);
        let mut healthy = vec![piece(activity_word(activity), activity_color(activity))];
        if data.background {
            healthy.push(piece(SEPARATOR, Color::DarkGray));
            healthy.push(piece(BACKGROUND_MARK, Color::Gray));
        }
        ladder.push(healthy);
    }
    ladder
}

/// The status a collapsed member's row of the bench carries, right-aligned
/// against its buttons: `12m · Claude · waiting`, the time since the session was
/// last written (`age`, as the list row writes it, none when there is no row),
/// the product, the state word. The first step of [`bench_ladder`] that fits in
/// `room` cells, with the time counted as at least [`AGE_FIT_WIDTH`] wide; what is
/// returned is the real text, with no padding.
pub fn bench_status_parts(
    data: &StripData,
    age: Option<&str>,
    room: usize,
) -> Vec<(String, Color)> {
    bench_ladder(data, age)
        .into_iter()
        .find(|pieces| pieces.iter().map(|piece| piece.fit).sum::<usize>() <= room)
        .map(|pieces| {
            pieces
                .into_iter()
                .map(|piece| (piece.text, piece.color))
                .collect()
        })
        .unwrap_or_default()
}

/// Draw [`bench_status_parts`] on row `y` into the cells `from..to`, set off by a
/// space on each side and ending at `to` like [`render_title_status`]. With
/// `flat` every piece, separators included, takes that one style instead of its
/// own colour: a selected or dragged row is one colour end to end. Returns the
/// number of cells used.
pub fn render_bench_status(
    buffer: &mut Buffer,
    y: u16,
    (from, to): (u16, u16),
    data: &StripData,
    age: Option<&str>,
    flat: Option<Style>,
) -> u16 {
    let room = usize::from(to.saturating_sub(from)).saturating_sub(2);
    let parts = bench_status_parts(data, age, room);
    if parts.is_empty() {
        return 0;
    }
    let used = parts_width(&parts) as u16 + 2;
    let mut x = to - used;
    buffer.set_string(x, y, " ", flat.unwrap_or_default());
    x += 1;
    for (text, color) in &parts {
        buffer.set_string(
            x,
            y,
            text,
            flat.unwrap_or_else(|| Style::default().fg(*color)),
        );
        x += text.width() as u16;
    }
    buffer.set_string(x, y, " ", flat.unwrap_or_default());
    used
}

/// The fixed tag a Director's tile and list row carry while its brigade waits on
/// the operator's decision. A constant: the question does not reach the title row
/// or the list row (it is drawn only on the reading screen), so the tag is the
/// same on every row, is never cut and has no ellipsis.
pub const REQUEST_TAG: &str = "\u{25b8} decision";

/// The title row's status with the request tag after it: `Claude · busy ·
/// ▸ decision`. The tag is whole or absent. As the room shrinks the status sheds
/// as it always does (the agent) with the tag kept, then the word goes and the tag
/// stands alone (`▸ decision`); and when the tag itself does not fit the status is
/// drawn as if there were no request, so the word is not lost to a tag that cannot
/// be drawn. The tag is in the waiting colour. With no request this is
/// [`title_status_parts`].
pub fn title_request_parts(data: &StripData, room: usize) -> Vec<(String, Color)> {
    if !data.request {
        return title_status_parts(data, room);
    }
    let tag = (REQUEST_TAG.to_string(), activity_color(Activity::Waiting));
    let tag_width = REQUEST_TAG.width();
    for mut status in status_ladder(data) {
        if parts_width(&status) + SEPARATOR.width() + tag_width <= room {
            status.push((SEPARATOR.to_string(), Color::DarkGray));
            status.push(tag);
            return status;
        }
    }
    if tag_width <= room {
        return vec![tag];
    }
    title_status_parts(data, room)
}

/// Draw [`title_request_parts`] on row `y` into the cells `from..to` (a free
/// stretch of a tile's top border), set off by a space on each side the way the
/// title's own text is, and ending at `to`: the status is anchored on the right,
/// so on every tile of a stack the word ends in the same column whatever the
/// label's width, and the spare border lies between the label and the status.
/// Draws nothing when there is no room for even the word. Returns the number of
/// cells it used.
pub fn render_title_status(
    buffer: &mut Buffer,
    y: u16,
    from: u16,
    to: u16,
    data: &StripData,
) -> u16 {
    let room = usize::from(to.saturating_sub(from)).saturating_sub(2);
    let parts = title_request_parts(data, room);
    if parts.is_empty() {
        return 0;
    }
    let used = parts_width(&parts) as u16 + 2;
    let mut x = to - used;
    buffer.set_string(x, y, " ", Style::default());
    x += 1;
    for (text, color) in &parts {
        buffer.set_string(x, y, text, Style::default().fg(*color));
        x += text.width() as u16;
    }
    buffer.set_string(x, y, " ", Style::default());
    used
}

/// Cells of line between the left corner and the chip.
const STAGE_LINE_INDENT: u16 = 1;

/// Columns of the bottom row the stage line never uses: the two corners, the
/// indent, and eight cells of line at the right end, so the row still reads as a
/// border.
const STAGE_LINE_RESERVE: u16 = 2 + STAGE_LINE_INDENT + 8;

/// Draw `└─` + ` ▸ <age> <stage> ` + `─…─┘` into the bottom border row of a
/// Director's `tile`: one cell of line after the corner, then the chip, and the
/// rest of the row as the border drew it. Flush against the corner the chip's
/// `▸` fell in the column of the `⏵⏵` that opens Claude's own statusline just
/// above, and the row still read as one more line of it; one cell of line is
/// enough to move it off that column, and two was more margin than the operator
/// wanted (his second and third live checks, 2026-11-26). The age is the stage's write time against `now`, the
/// frame's own clock (the one the list's age column uses), so this reads no clock.
///
/// The segment is a chip: one space of padding each side, all of it on the
/// `DarkGray` background. Without one the line sat directly under a busy Claude
/// statusline and read as part of it (operator's live check, 2026-11-26). Named
/// colours only, for the reason `pane_title` gives; on that background the marker
/// and the age are `Gray`, since `DarkGray` there would vanish, and the stage keeps
/// the terminal's own text colour. The padding is inside the width: the chip,
/// padding included, is at most the tile's width less [`STAGE_LINE_RESERVE`].
///
/// The stage is cut by display width with a `…`, by grapheme and not by
/// character, so a wide character or a flag is kept or cut whole. It is folded to
/// one line again here, because a row hand-edited into the store never passed
/// the write's check. Draws nothing on a tile under three rows (no content row
/// above the border), when the stage has nothing visible, or when too little
/// room is left for more than the cut mark.
pub fn render_stage_line(
    buffer: &mut Buffer,
    tile: Rect,
    glance: &ProgressGlance,
    now: SystemTime,
) {
    if tile.height < 3 {
        return;
    }
    let Some(stage) = display_name(&glance.stage) else {
        return;
    };
    let written = SystemTime::UNIX_EPOCH
        + Duration::from_millis(u64::try_from(glance.updated_at_ms).unwrap_or(0));
    let lead = format!("\u{25b8} {} ", humanize_age_compact(written, now));
    // What the chip may take, then what is left of it for the stage once the two
    // padding spaces and the lead are in.
    let chip_room = usize::from(tile.width.saturating_sub(STAGE_LINE_RESERVE));
    let Some(stage_room) = chip_room
        .checked_sub(lead.width() + 2)
        .filter(|room| *room >= 2)
    else {
        return;
    };
    let stage = shorten_to_columns(&stage, stage_room);
    let y = tile.bottom() - 1;
    // Reset, not the default: a cell that already holds the border's colour keeps
    // it when a style names none.
    let chip = Style::default().bg(Color::DarkGray);
    let plain = chip.fg(Color::Reset);
    let dim = chip.fg(Color::Gray);
    let mut x = tile.x.saturating_add(1 + STAGE_LINE_INDENT);
    buffer.set_string(x, y, " ", plain);
    x += 1;
    buffer.set_string(x, y, &lead, dim);
    x += lead.width() as u16;
    buffer.set_string(x, y, &stage, plain);
    x += stage.width() as u16;
    buffer.set_string(x, y, " ", plain);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row_text(buffer: &Buffer, y: u16, width: u16) -> String {
        (0..width).map(|x| buffer[(x, y)].symbol()).collect()
    }

    fn texts(parts: &[(String, Color)]) -> String {
        parts.iter().map(|(text, _)| text.as_str()).collect()
    }

    fn pane(agent: AgentKind, activity: Activity) -> StripData {
        StripData {
            agent: Some(agent),
            activity: Some(activity),
            ..StripData::default()
        }
    }

    #[test]
    fn the_title_status_is_the_lists_words_and_colours() {
        let data = pane(AgentKind::Codex, Activity::Busy);
        let parts = title_status_parts(&data, 80);
        assert_eq!(texts(&parts), "Codex \u{b7} busy");
        assert_eq!(parts[0].1, agent_label_color(AgentKind::Codex));
        assert_eq!(parts[2].1, activity_color(Activity::Busy));
        // Never an output age, however the pane is doing: it left the title row.
        for activity in [Activity::Busy, Activity::Waiting, Activity::Alive] {
            let drawn = texts(&title_status_parts(&pane(AgentKind::Codex, activity), 80));
            assert!(
                !drawn.contains("output") && !drawn.contains("ago"),
                "{drawn}"
            );
        }
    }

    /// The widths at which each step of the status is taken, for one pane, as
    /// `(room, what is shown)` pairs from the widest boundary down.
    #[test]
    fn the_title_status_sheds_the_agent_and_then_everything_and_never_cuts_the_word() {
        let data = pane(AgentKind::ClaudeCode, Activity::Waiting);
        let full = "Claude \u{b7} waiting";
        assert_eq!(full.width(), 16);
        for (room, expected) in [
            (200, full),
            (16, full),
            (15, "waiting"),
            (7, "waiting"),
            (6, ""),
            (0, ""),
        ] {
            assert_eq!(
                texts(&title_status_parts(&data, room)),
                expected,
                "room {room}"
            );
        }
    }

    fn in_the_background() -> StripData {
        StripData {
            background: true,
            ..pane(AgentKind::ClaudeCode, Activity::Alive)
        }
    }

    #[test]
    fn a_background_mark_follows_the_word_and_sheds_only_with_it() {
        assert_eq!(BACKGROUND_MARK, "bg");
        let data = in_the_background();
        let full = "Claude \u{b7} idle \u{b7} bg";
        assert_eq!(full.width(), 18);
        for (room, expected) in [
            (200, full),
            (18, full),
            (17, "idle \u{b7} bg"),
            (9, "idle \u{b7} bg"),
            // Never the word without its mark, and never the mark alone.
            (8, ""),
            (0, ""),
        ] {
            assert_eq!(
                texts(&title_status_parts(&data, room)),
                expected,
                "room {room}"
            );
        }
    }

    #[test]
    fn a_no_turn_mark_follows_the_word_in_yellow_and_outlasts_it_alone() {
        assert_eq!(NO_TURN_MARK, "no turn");
        let data = StripData {
            no_turn: true,
            ..pane(AgentKind::Agy, Activity::Alive)
        };
        let full = "agy \u{b7} idle \u{b7} no turn";
        for (room, expected) in [
            (200, full),
            (full.width(), full),
            (full.width() - 1, "idle \u{b7} no turn"),
            ("idle \u{b7} no turn".width(), "idle \u{b7} no turn"),
            ("idle \u{b7} no turn".width() - 1, "no turn"),
            ("no turn".width(), "no turn"),
            // Too narrow for the warning: what a healthy tile says.
            ("no turn".width() - 1, "idle"),
            ("idle".width(), "idle"),
            ("idle".width() - 1, ""),
            (0, ""),
        ] {
            assert_eq!(
                texts(&title_status_parts(&data, room)),
                expected,
                "room {room}"
            );
        }
        let parts = title_status_parts(&data, 80);
        let mark = parts.iter().find(|(text, _)| text == NO_TURN_MARK).unwrap();
        assert_eq!(mark.1, Color::Yellow);
        // A pane that has a turn carries no mark.
        let plain = pane(AgentKind::Agy, Activity::Alive);
        assert!(!texts(&title_status_parts(&plain, 80)).contains("no turn"));
        // And nothing to stand beside means nothing drawn.
        let wordless = StripData {
            activity: None,
            ..data
        };
        assert!(!texts(&title_status_parts(&wordless, 80)).contains("no turn"));
    }

    #[test]
    fn unread_mail_takes_the_same_place_and_sheds_the_same_way() {
        assert_eq!(UNREAD_MAIL_MARK, "unread mail");
        let data = StripData {
            unread_mail: true,
            ..pane(AgentKind::ClaudeCode, Activity::Alive)
        };
        let wide = texts(&title_status_parts(&data, 80));
        assert!(wide.ends_with("idle \u{b7} unread mail"), "{wide}");
        let narrow = "idle \u{b7} unread mail";
        assert_eq!(texts(&title_status_parts(&data, narrow.width())), narrow);
        for (room, expected) in [
            (narrow.width() - 1, UNREAD_MAIL_MARK),
            (UNREAD_MAIL_MARK.width() - 1, "idle"),
        ] {
            assert_eq!(texts(&title_status_parts(&data, room)), expected);
        }
        let bench = bench_status_parts(&data, None, 80);
        assert!(bench.iter().any(|(text, _)| text == UNREAD_MAIL_MARK));
    }

    #[test]
    fn a_narrowing_bench_row_keeps_the_warning_then_says_what_a_healthy_one_does() {
        let data = StripData {
            no_turn: true,
            ..pane(AgentKind::Agy, Activity::Alive)
        };
        let wide = texts(&bench_status_parts(&data, None, 200));
        assert!(wide.contains("idle") && wide.contains("no turn"), "{wide}");
        for (room, expected) in [
            ("idle \u{b7} no turn".width() - 1, "no turn"),
            ("no turn".width() - 1, "idle"),
            ("idle".width() - 1, ""),
        ] {
            assert_eq!(
                texts(&bench_status_parts(&data, None, room)),
                expected,
                "room {room}"
            );
        }
    }

    #[test]
    fn the_background_mark_is_grey_not_busys_or_waitings_colour() {
        let parts = title_status_parts(&in_the_background(), 80);
        let mark = parts.iter().find(|(text, _)| text == "bg").unwrap();
        assert_eq!(mark.1, Color::Gray);
        let word = parts.iter().find(|(text, _)| text == "idle").unwrap();
        assert_eq!(word.1, activity_color(Activity::Alive));
        assert_ne!(mark.1, activity_color(Activity::Busy));
        assert_ne!(mark.1, activity_color(Activity::Waiting));
    }

    #[test]
    fn a_mark_with_no_word_to_stand_beside_is_not_drawn() {
        let data = StripData {
            activity: None,
            ..in_the_background()
        };
        for room in [80, 30, 20, 12, 9, 6, 4] {
            let drawn = texts(&title_status_parts(&data, room));
            assert!(!drawn.contains("bg"), "room {room}: {drawn:?}");
        }
        // And a pane that is not in the background never draws it.
        let plain = pane(AgentKind::ClaudeCode, Activity::Alive);
        for room in [80, 30, 20, 12, 9, 4] {
            let drawn = texts(&title_status_parts(&plain, room));
            assert!(!drawn.contains("bg"), "room {room}: {drawn:?}");
        }
        assert_eq!(texts(&title_status_parts(&plain, 80)), "Claude \u{b7} idle");
    }

    #[test]
    fn with_a_request_the_mark_stays_with_the_word_through_every_step() {
        let data = StripData {
            request: true,
            ..in_the_background()
        };
        let at = |room| texts(&title_request_parts(&data, room));
        let tag = "\u{25b8} decision";
        assert_eq!(at(80), format!("Claude \u{b7} idle \u{b7} bg \u{b7} {tag}"));
        assert_eq!(at(31), format!("Claude \u{b7} idle \u{b7} bg \u{b7} {tag}"));
        assert_eq!(at(30), format!("idle \u{b7} bg \u{b7} {tag}"));
        assert_eq!(at(22), format!("idle \u{b7} bg \u{b7} {tag}"));
        // The word and its mark go together, the tag standing alone ...
        assert_eq!(at(21), tag);
        assert_eq!(at(10), tag);
        // ... and a tag that does not fit leaves the status as if no request.
        assert_eq!(at(9), "idle \u{b7} bg");
        assert_eq!(at(8), "");
        for room in 0..120 {
            let drawn = at(room);
            assert!(drawn.width() <= room, "room {room}: {drawn:?}");
            assert_eq!(
                drawn.contains("bg"),
                drawn.contains("idle"),
                "room {room}: the word and its mark go together: {drawn:?}"
            );
        }
    }

    // --- a Director's request tag on its title row -------------------------------

    fn director(request: bool) -> StripData {
        StripData {
            agent: Some(AgentKind::ClaudeCode),
            activity: Some(Activity::Busy),
            request,
            ..StripData::default()
        }
    }

    #[test]
    fn without_a_request_the_title_status_is_what_it_always_was() {
        for room in [60, 30, 20, 9, 4, 3] {
            assert_eq!(
                title_status_parts(&director(false), room),
                title_request_parts(&director(false), room),
                "{room}"
            );
        }
    }

    #[test]
    fn the_tag_is_a_fixed_word_and_the_status_sheds_around_it_agent_first() {
        assert_eq!(REQUEST_TAG, "\u{25b8} decision");
        let data = director(true);
        let at = |room| texts(&title_request_parts(&data, room));
        // The whole status, then the tag.
        assert_eq!(at(80), "Claude \u{b7} busy \u{b7} \u{25b8} decision");
        assert_eq!(at(26), "Claude \u{b7} busy \u{b7} \u{25b8} decision");
        // The agent goes, with the tag kept ...
        assert_eq!(at(25), "busy \u{b7} \u{25b8} decision");
        assert_eq!(at(17), "busy \u{b7} \u{25b8} decision");
        // ... then the word goes and the tag stands alone ...
        assert_eq!(at(16), "\u{25b8} decision");
        assert_eq!(at(10), "\u{25b8} decision");
        // ... and when the tag does not fit the status is drawn as if there were no
        // request, so the word is not lost to a tag that cannot be drawn.
        assert_eq!(at(9), texts(&title_status_parts(&data, 9)));
        assert_eq!(at(9), "busy");
        assert_eq!(at(4), "busy");
        assert_eq!(at(3), "");
    }

    #[test]
    fn the_tag_is_never_cut_and_never_has_an_ellipsis_at_any_width() {
        let data = director(true);
        for room in 0..120 {
            let drawn = texts(&title_request_parts(&data, room));
            assert!(drawn.width() <= room, "room {room}: {drawn:?}");
            assert!(!drawn.contains('\u{2026}'), "room {room}: {drawn:?}");
            // Whole or absent: never a piece of it.
            let marker = drawn.contains('\u{25b8}');
            assert_eq!(
                marker,
                drawn.contains(REQUEST_TAG),
                "room {room}: {drawn:?}"
            );
        }
    }

    #[test]
    fn the_tag_is_in_the_waiting_colour_and_a_pane_with_no_word_still_shows_it() {
        let parts = title_request_parts(&director(true), 60);
        let tag = parts.iter().find(|(text, _)| text == REQUEST_TAG).unwrap();
        assert_eq!(tag.1, activity_color(Activity::Waiting));
        let no_word = StripData {
            activity: None,
            ..director(true)
        };
        // The agent, then the tag; and the tag alone when the agent will not fit.
        assert_eq!(
            texts(&title_request_parts(&no_word, 60)),
            "Claude \u{b7} \u{25b8} decision"
        );
        assert_eq!(texts(&title_request_parts(&no_word, 18)), REQUEST_TAG);
    }

    #[test]
    fn a_pane_with_no_activity_known_shows_its_agent_and_then_nothing() {
        let no_activity = StripData {
            agent: Some(AgentKind::Codex),
            activity: None,
            ..StripData::default()
        };
        for (room, expected) in [(80, "Codex"), (5, "Codex"), (4, ""), (0, "")] {
            assert_eq!(
                texts(&title_status_parts(&no_activity, room)),
                expected,
                "room {room}"
            );
        }
    }

    #[test]
    fn a_pane_with_neither_agent_nor_word_shows_nothing() {
        for room in [0, 5, 80] {
            assert!(title_status_parts(&StripData::default(), room).is_empty());
        }
        // A word with no agent known is still a word.
        let no_agent = StripData {
            activity: Some(Activity::Busy),
            ..StripData::default()
        };
        assert_eq!(texts(&title_status_parts(&no_agent, 80)), "busy");
    }

    #[test]
    fn render_title_status_is_anchored_on_the_right_with_a_space_each_side() {
        let mut buffer = Buffer::empty(Rect::new(0, 0, 40, 1));
        let used = render_title_status(
            &mut buffer,
            0,
            3,
            30,
            &pane(AgentKind::Codex, Activity::Busy),
        );
        let drawn: String = (0..40).map(|x| buffer[(x, 0)].symbol()).collect();
        // `Codex · busy` is 12 cells; with its two spaces it ends at column 30
        // (exclusive), whatever the room to its left.
        assert_eq!(used, " Codex \u{b7} busy ".width() as u16);
        assert_eq!(
            drawn.trim_end(),
            format!("{}Codex \u{b7} busy", " ".repeat(17))
        );
        assert_eq!(buffer[(29, 0)].symbol(), " ");
        assert_eq!(buffer[(16, 0)].symbol(), " ");
        assert_eq!(buffer[(17, 0)].symbol(), "C");
        // The same status in a wider stretch ends in the same column.
        let mut wider = Buffer::empty(Rect::new(0, 0, 40, 1));
        render_title_status(
            &mut wider,
            0,
            3,
            30,
            &pane(AgentKind::Codex, Activity::Busy),
        );
        assert_eq!(wider, buffer);
        let mut other_from = Buffer::empty(Rect::new(0, 0, 40, 1));
        render_title_status(
            &mut other_from,
            0,
            12,
            30,
            &pane(AgentKind::Codex, Activity::Busy),
        );
        assert_eq!(
            other_from, buffer,
            "the word does not depend on where the label ends"
        );
        // No room: nothing drawn.
        let mut buffer = Buffer::empty(Rect::new(0, 0, 40, 1));
        assert_eq!(
            render_title_status(
                &mut buffer,
                0,
                3,
                8,
                &pane(AgentKind::Codex, Activity::Busy)
            ),
            0
        );
        assert_eq!(buffer, Buffer::empty(Rect::new(0, 0, 40, 1)));
    }

    fn glance(stage: &str, updated_at_ms: i64) -> ProgressGlance {
        ProgressGlance {
            seq: 1,
            stage: stage.to_string(),
            updated_at_ms,
        }
    }

    fn stage_row(buffer: &Buffer, y: u16, width: u16) -> String {
        row_text(buffer, y, width)
    }

    #[test]
    fn the_stage_line_is_age_then_stage_one_cell_after_the_corner() {
        let tile = Rect::new(0, 0, 40, 5);
        let mut buffer = Buffer::empty(tile);
        // Written 90 minutes before the clock.
        render_stage_line(
            &mut buffer,
            tile,
            &glance("coding", 10_000_000 - 90 * 60_000),
            clock_at(10_000),
        );
        // The corner is cell 0 and the cell of line after it is 1, so the padding
        // is cell 2 and the marker cell 3.
        assert_eq!(
            stage_row(&buffer, 4, 40).trim_end(),
            "   \u{25b8} 1h coding"
        );
        // A chip: padding, marker, age, stage, padding, all on the one background
        // and nothing beyond it. The marker and the age are Gray on it, the stage
        // the terminal's own colour.
        assert!(
            (2..=14).all(|x| buffer[(x, 4)].bg == Color::DarkGray),
            "{buffer:?}"
        );
        assert!((0..=1).all(|x| buffer[(x, 4)].bg == Color::Reset));
        assert_eq!(buffer[(15, 4)].bg, Color::Reset);
        assert_eq!(buffer[(14, 4)].symbol(), " ", "the closing padding");
        for x in 3..=7 {
            assert_eq!(buffer[(x, 4)].fg, Color::Gray, "{x}");
        }
        assert_eq!(buffer[(8, 4)].fg, Color::Reset);
        // Only the bottom row is touched.
        assert!((0..4).all(|y| stage_row(&buffer, y, 40).trim().is_empty()));
    }

    fn clock_at(secs: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
    }

    #[test]
    fn the_stage_line_needs_three_rows() {
        for height in [0u16, 1, 2] {
            let tile = Rect::new(0, 0, 40, height);
            let mut buffer = Buffer::empty(Rect::new(0, 0, 40, 3));
            render_stage_line(&mut buffer, tile, &glance("coding", 0), clock_at(10));
            assert!(
                (0..3).all(|y| stage_row(&buffer, y, 40).trim().is_empty()),
                "{height}"
            );
        }
        let tile = Rect::new(0, 0, 40, 3);
        let mut buffer = Buffer::empty(tile);
        render_stage_line(&mut buffer, tile, &glance("coding", 0), clock_at(10));
        assert!(stage_row(&buffer, 2, 40).contains("coding"));
    }

    #[test]
    fn the_stage_line_is_cut_by_width_and_leaves_the_right_end_alone() {
        let tile = Rect::new(3, 0, 30, 4);
        let mut buffer = Buffer::empty(Rect::new(0, 0, 40, 4));
        render_stage_line(
            &mut buffer,
            tile,
            &glance(&"\u{3042}".repeat(60), 0),
            clock_at(10),
        );
        // 30 columns, less the 11 the line leaves: a chip of 19, of which the two
        // padding spaces and `▸ now ` take 8, leaving 11 for the stage: five wide
        // characters and the cut mark, and no more because a sixth would not fit
        // beside the mark.
        for column in [12, 14, 16, 18, 20] {
            assert_eq!(buffer[(column, 3)].symbol(), "\u{3042}", "{column}");
        }
        assert_eq!(buffer[(22, 3)].symbol(), "\u{2026}");
        assert_eq!(buffer[(23, 3)].symbol(), " ", "the closing padding");
        // The corner is cell 3 and the cell after it is not the line's; the chip
        // is cells 5 to 23 and nothing is drawn after it. The blank cell behind a
        // wide character belongs to that character, whose own cell carries the
        // background.
        assert!(
            (5..=23)
                .filter(|x| !(13..=21).step_by(2).any(|wide| wide == *x))
                .all(|x| buffer[(x, 3)].bg == Color::DarkGray)
        );
        assert!(
            (24..40).all(|x| buffer[(x, 3)].symbol() == " " && buffer[(x, 3)].bg == Color::Reset)
        );
        assert!((3..=4).all(|x| buffer[(x, 3)].bg == Color::Reset));
    }

    #[test]
    fn a_stage_with_nothing_visible_or_no_room_draws_nothing() {
        let tile = Rect::new(0, 0, 40, 4);
        for stage in ["", " \u{200b}\t"] {
            let mut buffer = Buffer::empty(tile);
            render_stage_line(&mut buffer, tile, &glance(stage, 0), clock_at(10));
            assert!(stage_row(&buffer, 3, 40).trim().is_empty(), "{stage:?}");
        }
        let narrow = Rect::new(0, 0, 16, 4);
        let mut buffer = Buffer::empty(narrow);
        render_stage_line(&mut buffer, narrow, &glance("coding", 0), clock_at(10));
        assert!(stage_row(&buffer, 3, 16).trim().is_empty());
        // The edge of the room: the least that draws is the first letter and the
        // cut mark, which takes 11 reserved columns, `▸ now ` and two paddings.
        for (width, drawn) in [(20u16, false), (21, true)] {
            let tile = Rect::new(0, 0, width, 4);
            let mut buffer = Buffer::empty(tile);
            render_stage_line(&mut buffer, tile, &glance("coding", 0), clock_at(10));
            assert_eq!(
                stage_row(&buffer, 3, width).contains("\u{25b8} now c\u{2026}"),
                drawn,
                "{width}"
            );
        }
    }

    #[test]
    fn a_stored_stage_with_a_line_break_in_it_is_one_line() {
        let tile = Rect::new(0, 0, 60, 4);
        let mut buffer = Buffer::empty(tile);
        render_stage_line(
            &mut buffer,
            tile,
            &glance("one\ntwo\u{1b}[31m", 0),
            clock_at(10),
        );
        let row = stage_row(&buffer, 3, 60);
        assert!(row.contains("now one two[31m"), "{row:?}");
        assert!(!row.contains('\u{1b}'));
    }

    // --- a bench row's status -------------------------------------------------

    fn bench_at(data: &StripData, age: Option<&str>, room: usize) -> String {
        texts(&bench_status_parts(data, age, room))
    }

    #[test]
    fn a_bench_status_is_the_time_the_product_and_the_word_in_the_lists_colours() {
        let data = pane(AgentKind::ClaudeCode, Activity::Waiting);
        let parts = bench_status_parts(&data, Some("12m"), 80);
        assert_eq!(texts(&parts), "12m \u{b7} Claude \u{b7} waiting");
        assert_eq!(
            parts[0].1,
            Color::DarkGray,
            "the time is grey like the list's"
        );
        assert_eq!(parts[2].1, agent_label_color(AgentKind::ClaudeCode));
        assert_eq!(parts[4].1, activity_color(Activity::Waiting));
        // No row, no time; the title row's own status never has one.
        assert_eq!(bench_at(&data, None, 80), "Claude \u{b7} waiting");
        assert_eq!(
            texts(&title_status_parts(&data, 80)),
            "Claude \u{b7} waiting"
        );
    }

    #[test]
    fn a_bench_status_drops_the_product_then_the_time_then_the_word() {
        let data = pane(AgentKind::ClaudeCode, Activity::Waiting);
        // `12m · Claude · waiting` is 22 cells, with the time counted as 3.
        for (room, expected) in [
            (22, "12m \u{b7} Claude \u{b7} waiting"),
            (21, "12m \u{b7} waiting"),
            (13, "12m \u{b7} waiting"),
            (12, "waiting"),
            (7, "waiting"),
            (6, ""),
        ] {
            assert_eq!(bench_at(&data, Some("12m"), room), expected, "{room}");
        }
        // The mark goes with the word, and the product still goes first.
        let background = StripData {
            background: true,
            ..pane(AgentKind::Codex, Activity::Alive)
        };
        assert_eq!(
            bench_at(&background, Some("5m"), 40),
            "5m \u{b7} Codex \u{b7} idle \u{b7} bg"
        );
        assert_eq!(
            bench_at(&background, Some("5m"), 17),
            "5m \u{b7} idle \u{b7} bg"
        );
        assert_eq!(bench_at(&background, Some("5m"), 9), "idle \u{b7} bg");
        assert_eq!(bench_at(&background, Some("5m"), 8), "");
    }

    #[test]
    fn the_time_counts_for_three_cells_so_a_clock_that_ticks_does_not_move_the_product() {
        let data = pane(AgentKind::ClaudeCode, Activity::Alive);
        // Whatever the digits, `now` `9m` `10m` `3h` take the same step at the same
        // room, and what is drawn is the real text, not padded.
        for room in 15..=30 {
            let shown: Vec<bool> = ["now", "9m", "10m", "3h", "2d"]
                .iter()
                .map(|age| bench_at(&data, Some(age), room).contains("Claude"))
                .collect();
            assert!(shown.iter().all(|&s| s == shown[0]), "{room}: {shown:?}");
        }
        assert_eq!(
            bench_at(&data, Some("9m"), 40),
            "9m \u{b7} Claude \u{b7} idle"
        );
        // A time wider than three counts for what it is.
        let wide = "12m \u{b7} Claude \u{b7} idle".width();
        assert_eq!(
            bench_at(&data, Some("12m"), wide),
            "12m \u{b7} Claude \u{b7} idle"
        );
        assert_eq!(bench_at(&data, Some("104w"), wide), "104w \u{b7} idle");
        assert_eq!(
            bench_at(&data, Some("104w"), wide + 1),
            "104w \u{b7} Claude \u{b7} idle"
        );
    }

    #[test]
    fn a_bench_status_with_less_to_say_keeps_what_it_has() {
        // No word known: the time and the product, and the time alone.
        let no_word = StripData {
            agent: Some(AgentKind::Codex),
            ..StripData::default()
        };
        assert_eq!(bench_at(&no_word, Some("2d"), 40), "2d \u{b7} Codex");
        assert_eq!(bench_at(&no_word, Some("2d"), 5), "2d");
        assert_eq!(bench_at(&no_word, Some("2d"), 2), "");
        // Nothing but a row: the time on its own is the second step to go, and
        // with no word to keep there is nothing left.
        let nothing = StripData::default();
        assert_eq!(bench_at(&nothing, Some("2d"), 40), "2d");
        assert_eq!(bench_at(&nothing, None, 40), "");
    }

    #[test]
    fn a_bench_status_is_drawn_against_the_right_edge_and_flat_when_asked() {
        let data = pane(AgentKind::ClaudeCode, Activity::Waiting);
        let mut buffer = Buffer::empty(Rect::new(0, 0, 40, 1));
        let used = render_bench_status(&mut buffer, 0, (4, 40), &data, Some("5m"), None);
        assert_eq!(used, "5m \u{b7} Claude \u{b7} waiting".width() as u16 + 2);
        assert_eq!(buffer[(40 - used + 1, 0)].symbol(), "5");
        assert_eq!(buffer[(40 - used + 1, 0)].fg, Color::DarkGray);
        // Flat: every piece, separators included, is the one style.
        let flat = Style::default().add_modifier(ratatui::style::Modifier::REVERSED);
        let mut buffer = Buffer::empty(Rect::new(0, 0, 40, 1));
        render_bench_status(&mut buffer, 0, (4, 40), &data, Some("5m"), Some(flat));
        for x in 40 - used..40 {
            assert_eq!(
                (buffer[(x, 0)].fg, buffer[(x, 0)].modifier),
                (Color::Reset, ratatui::style::Modifier::REVERSED),
                "{x}"
            );
        }
        // Too narrow for even the word: nothing, and nothing is touched.
        let mut buffer = Buffer::empty(Rect::new(0, 0, 40, 1));
        assert_eq!(
            render_bench_status(&mut buffer, 0, (30, 38), &data, Some("5m"), None),
            0
        );
        assert!(row_text(&buffer, 0, 40).trim().is_empty());
    }
}
