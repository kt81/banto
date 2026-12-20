//! The reading screen (nicknamed the "ezu", 絵図, "the plan drawing"): what a
//! brigade's Director has asked the operator and how far its work is, drawn
//! full-size and read-only on F5.
//!
//! The geometry and the wrapped lines live here, in the core, and not in the
//! widget that draws them: a scroll position is only meaningful against the
//! number of lines the text wraps to, so the key handler has to know that
//! number to stop at the end, and the one place that can compute it for both is
//! a pure function of (state, width). The widget (`banto-tui`'s `render_modal`)
//! only maps a [`Tone`] to a colour.
//!
//! A Plan's body is stored and handed to tools as the Planner wrote it; this
//! screen alone draws it, as the Markdown subset in [`markdown`]. The lines it
//! scrolls through are therefore the drawn ones, not the written ones.
//!
//! Nothing here reads a clock or the store. The body arrives as an `Event`
//! answering `StoreIntent::ReadBrigadeReading`, with ages as the shell that read
//! the rows computed them; the age shown while the screen stays open is that age
//! plus the time since the read.

use std::time::{Duration, Instant, SystemTime};

use ratatui_core::buffer::CellWidth;
use ratatui_core::layout::Rect;
use unicode_segmentation::UnicodeSegmentation;
#[cfg(test)]
use unicode_width::UnicodeWidthStr;

use crate::crit::CritView;
use crate::display_text::display_lines;
use crate::model::{BrigadeId, humanize_age};
use crate::plan::{Approval, PlanGlance, PlanReading, PlanState, PlanVersion, VersionKind};
use crate::progress::{BrigadeReading, ProgressTask, TaskState};

mod diff;
mod markdown;

/// The screen never grows past this many columns: a line of prose longer than
/// this is harder to read, not easier, and a Director's one-line fields are
/// bounded well below it.
const MAX_WIDTH: u16 = 100;
/// Margin kept around the screen, rows and columns.
const MARGIN: u16 = 2;

/// Where the screen sits in `full`: nearly all of it, capped in width. Larger
/// than the dialogs' box on purpose: its content is prose that scrolls, and a
/// full list of tasks should not need paging on a tall terminal.
pub fn reading_area(full: Rect) -> Rect {
    let width = full
        .width
        .saturating_sub(MARGIN * 2)
        .clamp(1, MAX_WIDTH.max(1));
    let height = full.height.saturating_sub(MARGIN * 2).max(1);
    let x = full.x + full.width.saturating_sub(width) / 2;
    let y = full.y + full.height.saturating_sub(height) / 2;
    Rect::new(x, y, width, height)
}

/// The columns and rows of text inside [`reading_area`]: the border takes one
/// cell on every side and the text is padded by one more column on the left and
/// right, as every dialog's content is.
pub fn reading_text_size(full: Rect) -> (usize, usize) {
    let area = reading_area(full);
    (
        usize::from(area.width).saturating_sub(4).max(1),
        usize::from(area.height).saturating_sub(2).max(1),
    )
}

/// What the body of the screen holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadingBody {
    /// Asked for, not answered yet.
    Loading,
    /// The store's answer, and when this process got it.
    Loaded {
        reading: BrigadeReading,
        read_at: Instant,
        /// The draft against the version in force, compared once when the answer
        /// arrived (`set_loaded`); `None` when the Plan has no draft over a version in
        /// force. The lines are rebuilt on every frame, so the comparison is not.
        plan_diff: Option<diff::Comparison>,
    },
    /// The store could not be read; the text is the reason, as the shell gave it.
    Unreadable(String),
}

/// What the tick last read about a brigade that makes the body stale when it
/// changes: the open request's sequence number, the Progress write count, and the
/// open Plan's glance (its newest version, its state, whether that version is a
/// draft). A change of any of them is a new read of the body, and only while the
/// screen is open.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReadingTrigger {
    pub request: Option<i64>,
    pub progress: Option<i64>,
    pub plan: Option<PlanGlance>,
}

/// The open reading screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadingState {
    brigade_id: BrigadeId,
    name: String,
    scroll: usize,
    body: ReadingBody,
    /// What the body was last asked for: when the tick sees a different pair, the
    /// body is asked for again. A new section of the screen (a Plan) adds a
    /// member here.
    asked: ReadingTrigger,
    /// What the reviewer (crit) is doing for this brigade's Plan, set by the
    /// engine each time it changes; the screen only draws it.
    crit: CritView,
}

/// The Plan version the reviewer key opens: the one the screen shows whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reviewable {
    pub number: i64,
    pub version: i64,
    pub body: String,
    /// Whether it is the draft awaiting approval, as opposed to the version in
    /// force.
    pub draft: bool,
}

impl ReadingState {
    pub fn new(brigade_id: BrigadeId, name: String, asked: ReadingTrigger) -> Self {
        Self {
            brigade_id,
            name,
            scroll: 0,
            body: ReadingBody::Loading,
            asked,
            crit: CritView::default(),
        }
    }

    pub fn crit(&self) -> &CritView {
        &self.crit
    }

    pub fn set_crit(&mut self, crit: CritView) {
        self.crit = crit;
    }

    /// The version the body on screen shows whole, which the reviewer key opens:
    /// the draft awaiting approval when there is one, else the version in force.
    /// Read from the body, like [`Self::approvable`], so the key opens exactly what
    /// is displayed.
    pub fn reviewable(&self) -> Option<Reviewable> {
        let ReadingBody::Loaded { reading, .. } = &self.body else {
            return None;
        };
        let view = &reading.plan.as_ref()?.view;
        let (version, draft) = match (&view.pending, &view.in_force) {
            (Some(pending), _) => (pending, true),
            (None, Some(in_force)) => (in_force, false),
            (None, None) => return None,
        };
        Some(Reviewable {
            number: view.plan.number,
            version: version.version,
            body: version.body.clone(),
            draft,
        })
    }

    /// Whether the screen offers the reviewer key.
    pub fn review_offered(&self) -> bool {
        self.crit.configured && self.reviewable().is_some()
    }

    pub fn brigade_id(&self) -> BrigadeId {
        self.brigade_id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn scroll(&self) -> usize {
        self.scroll
    }

    pub fn body(&self) -> &ReadingBody {
        &self.body
    }

    pub fn asked(&self) -> &ReadingTrigger {
        &self.asked
    }

    pub fn set_asked(&mut self, asked: ReadingTrigger) {
        self.asked = asked;
    }

    pub fn set_scroll(&mut self, scroll: usize) {
        self.scroll = scroll;
    }

    /// Replace the body with the store's answer. The scroll position stays: a
    /// refresh while the operator is reading must not throw them to the top.
    pub fn set_loaded(&mut self, reading: BrigadeReading, read_at: Instant) {
        let plan_diff = reading.plan.as_ref().and_then(|plan| {
            let view = &plan.view;
            Some(diff::compare(
                &view.in_force.as_ref()?.body,
                &view.pending.as_ref()?.body,
            ))
        });
        self.body = ReadingBody::Loaded {
            reading,
            read_at,
            plan_diff,
        };
    }

    pub fn set_unreadable(&mut self, reason: String) {
        self.body = ReadingBody::Unreadable(reason);
    }

    /// The Plan's number and the version the approval key approves, when the body
    /// on screen shows a draft: the key approves exactly what is displayed, so it
    /// is read from the body and never from the tick.
    pub fn approvable(&self) -> Option<(i64, i64)> {
        match &self.body {
            ReadingBody::Loaded { reading, .. } => {
                reading.plan.as_ref().and_then(|plan| plan.approvable())
            }
            _ => None,
        }
    }

    /// Whether the body says a decision is open, which is what Enter on the
    /// screen acts on.
    pub fn decision_open(&self) -> bool {
        matches!(
            &self.body,
            ReadingBody::Loaded { reading, .. } if reading.decision.is_some()
        )
    }
}

/// How a run of text is drawn. The widget maps it to a colour; the core names
/// the meaning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Plain,
    /// A section's title.
    Heading,
    /// Something said about the text, not the text.
    Dim,
    /// A read that went wrong.
    Warn,
    /// A task's state word.
    Task(TaskState),
    /// A Plan body's inline code and fenced code. Not [`Tone::Dim`], which is
    /// something said about the text.
    Code,
    /// A Plan body's `**strong**` text, and a table's header cells.
    Strong,
    /// A heading inside a Plan body, with its level (1 to 6). Not [`Tone::Heading`]:
    /// that is the screen's own section titles ("Plan", "Draft, version N"), and a
    /// body's headings drawn alike would blur into them.
    BodyHeading(u8),
    /// A line of the draft that the version in force does not have.
    Added,
    /// A line of the version in force that the draft no longer has.
    Removed,
}

/// One line of the screen, as runs of text with the tone each is drawn in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadingLine {
    pub spans: Vec<(String, Tone)>,
}

impl ReadingLine {
    fn blank() -> Self {
        Self { spans: Vec::new() }
    }

    fn one(text: impl Into<String>, tone: Tone) -> Self {
        Self {
            spans: vec![(text.into(), tone)],
        }
    }

    /// The line's text without its tones, for the tests.
    pub fn plain(&self) -> String {
        self.spans.iter().map(|(text, _)| text.as_str()).collect()
    }
}

/// One run of text and the tone it is drawn in.
type Span = (String, Tone);

/// The columns one grapheme cluster takes on screen, counted as the buffer that
/// draws it counts (`Buffer::set_stringn`): a cluster holding a control character is
/// dropped, the rest take `CellWidth`'s width. Measured, not assumed: "\u{2764}\u{fe0f}"
/// is two characters of width 1 and 0 but one cluster of width 2, and the buffer
/// lays it into two cells. Summing characters says 1 and every line that holds one
/// comes out a column too wide, so every width here is a sum of clusters.
///
/// What a terminal does with it is the terminal's: one that draws the emoji in a
/// single column would be out of step with the buffer whatever is counted here.
/// That was not measured.
pub(crate) fn cluster_width(cluster: &str) -> usize {
    if cluster.chars().any(char::is_control) {
        0
    } else {
        usize::from(cluster.cell_width())
    }
}

/// The columns `text` takes on screen: its clusters' widths added up. Per run of
/// text, not per line, as the buffer draws each span on its own.
pub(crate) fn text_width(text: &str) -> usize {
    text.graphemes(true).map(cluster_width).sum()
}

/// Break `text` into lines no wider than `width` columns, by display width (a
/// Japanese character is two). Existing line breaks are kept; within a line the
/// break goes at the last space that fits, else inside the word. A space that
/// would leave nothing before the break (an indent) is not a break, and no line
/// is wider than `width` unless a single grapheme cluster is (see [`cluster_width`]
/// for what a width is). A cluster wider than the room still gets a line to itself
/// rather than none.
pub fn wrap_to_width(text: &str, width: usize) -> Vec<String> {
    wrap_toned(&[(text.to_string(), Tone::Plain)], width)
        .into_iter()
        .map(|line| line.into_iter().map(|(text, _)| text).collect())
        .collect()
}

/// One grapheme cluster of a text being wrapped, with the tone it is drawn in and
/// the columns it takes.
#[derive(Clone, Copy)]
struct Cell<'a> {
    text: &'a str,
    tone: Tone,
    width: usize,
}

impl Cell<'_> {
    fn is_whitespace(&self) -> bool {
        self.text.chars().all(char::is_whitespace)
    }
}

/// `spans` with empty runs dropped and neighbours of one tone made one run. Every
/// width is counted over these, never over the runs as they were written: the
/// buffer draws a run on its own, but a line that is made of two neighbours of one
/// tone is later drawn as one, and a cluster split across them (a heart, then its
/// variation selector) is two columns once joined and one each while apart.
pub(crate) fn coalesced(spans: &[Span]) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    for (text, tone) in spans.iter().filter(|(text, _)| !text.is_empty()) {
        match out.last_mut() {
            Some((run, run_tone)) if run_tone == tone => run.push_str(text),
            _ => out.push((text.clone(), *tone)),
        }
    }
    out
}

/// [`wrap_to_width`] over runs that each carry a tone: every character keeps the tone
/// of the run it came from. A line that came out empty is an empty list of runs.
/// `wrap_to_width` is this with one plain run, so the two break a text the same way.
///
/// It wraps by grapheme cluster, as the buffer draws them, counted by
/// [`cluster_width`]: a break never falls inside one, and the columns a line is
/// counted to have are the columns the buffer gives it. That is not what an earlier
/// wrap by character did everywhere: a space carrying a combining mark, a CR, and an
/// emoji or ZWJ sequence are one cluster and are no longer cut apart. Neighbouring
/// runs of one tone are joined first ([`coalesced`]), so the clusters counted are
/// the ones drawn.
fn wrap_toned(text: &[Span], width: usize) -> Vec<Vec<Span>> {
    let width = width.max(1);
    let text = &coalesced(text);
    let mut out = Vec::new();
    let mut line: Vec<Cell> = Vec::new();
    let mut line_width = 0usize;
    // Index in `line` of the last space, where a break reads best.
    let mut last_space: Option<usize> = None;
    for (run, tone) in text {
        for (n, piece) in run.split('\n').enumerate() {
            if n > 0 {
                out.push(runs_of(&line));
                line.clear();
                line_width = 0;
                last_space = None;
            }
            for cluster in piece.graphemes(true) {
                let cell = Cell {
                    text: cluster,
                    tone: *tone,
                    width: cluster_width(cluster),
                };
                let is_space = cluster == " ";
                let mut at_break = false;
                // A loop, not an `if`: the tail kept after a break at a space can itself
                // be too wide for the cell to join (a wide character after an odd
                // remainder).
                while line_width + cell.width > width && !line.is_empty() {
                    match last_space {
                        Some(at)
                            if !is_space && line[..at].iter().any(|cell| !cell.is_whitespace()) =>
                        {
                            let tail = line.split_off(at + 1);
                            line.truncate(at);
                            while line.last().is_some_and(Cell::is_whitespace) {
                                line.pop();
                            }
                            out.push(runs_of(&line));
                            line = tail;
                        }
                        _ => {
                            out.push(runs_of(&line));
                            line.clear();
                        }
                    }
                    line_width = line.iter().map(|cell| cell.width).sum();
                    last_space = None;
                    if is_space {
                        // A space that lands at a break is the break.
                        at_break = true;
                        break;
                    }
                }
                if at_break {
                    continue;
                }
                if is_space {
                    last_space = Some(line.len());
                }
                line_width += cell.width;
                line.push(cell);
            }
        }
    }
    out.push(runs_of(&line));
    out
}

/// A line of toned clusters as runs: neighbours of one tone are one run.
fn runs_of(cells: &[Cell]) -> Vec<Span> {
    let mut runs: Vec<Span> = Vec::new();
    for cell in cells {
        match runs.last_mut() {
            Some((run, run_tone)) if *run_tone == cell.tone => run.push_str(cell.text),
            _ => runs.push((cell.text.to_string(), cell.tone)),
        }
    }
    runs
}

/// The least room worth hanging a text beside its lead. Below it the lead gets its
/// own line and the text follows indented: a hanging indent as wide as the window
/// would push every character of the text past the edge, where the renderer clips
/// it and no scrolling can bring it back.
const MIN_HANG_ROOM: usize = 12;

/// How far a text is indented under a lead that has a line to itself.
const STACKED_INDENT: usize = 2;

/// `spans` broken into lines no wider than `width` by display width, each piece
/// keeping its tone. The break is by grapheme cluster, anywhere: a lead is an id and
/// a state word, or a table's column name, not prose. A gap that would start a line
/// of its own is dropped, since nothing follows it once the lead has lines to itself.
fn wrap_spans(spans: Vec<(String, Tone)>, width: usize) -> Vec<Vec<(String, Tone)>> {
    let width = width.max(1);
    let spans = coalesced(&spans);
    let mut lines: Vec<Vec<(String, Tone)>> = vec![Vec::new()];
    let mut line_width = 0usize;
    for (text, tone) in spans {
        for cluster in text.graphemes(true) {
            let cluster_columns = cluster_width(cluster);
            if line_width + cluster_columns > width && line_width > 0 {
                lines.push(Vec::new());
                line_width = 0;
            }
            let line = lines.last_mut().expect("a line is always open");
            match line.last_mut() {
                Some((run, run_tone)) if *run_tone == tone => run.push_str(cluster),
                _ => line.push((cluster.to_string(), tone)),
            }
            line_width += cluster_columns;
        }
    }
    if let Some(last) = lines.last_mut() {
        while let Some((run, _)) = last.last_mut() {
            let kept = run.trim_end().len();
            run.truncate(kept);
            if run.is_empty() {
                last.pop();
            } else {
                break;
            }
        }
    }
    if lines.len() > 1 && lines.last().is_some_and(Vec::is_empty) {
        lines.pop();
    }
    lines
}

/// `lead` (drawn once, in its tones) followed by `text` wrapped into the room
/// the lead leaves, the continuation lines indented under the text. When the lead
/// leaves less than [`MIN_HANG_ROOM`], the lead is a line of its own and the text
/// is wrapped beneath it.
fn hanging(
    lines: &mut Vec<ReadingLine>,
    lead: Vec<(String, Tone)>,
    text: &str,
    tone: Tone,
    width: usize,
) {
    hanging_toned(lines, lead, &[(text.to_string(), tone)], width);
}

/// [`hanging`] for a text whose runs carry tones of their own.
fn hanging_toned(lines: &mut Vec<ReadingLine>, lead: Vec<Span>, text: &[Span], width: usize) {
    let lead = coalesced(&lead);
    let lead_width: usize = lead.iter().map(|(t, _)| text_width(t)).sum();
    if !lead.is_empty() && width.saturating_sub(lead_width) < MIN_HANG_ROOM {
        for spans in wrap_spans(lead, width) {
            lines.push(ReadingLine { spans });
        }
        if text.iter().all(|(run, _)| run.is_empty()) {
            return;
        }
        // The indent gives way before a wide character does: a note that starts at
        // the indent with less than two columns left would be clipped whole.
        let indent = STACKED_INDENT.min(width.saturating_sub(2));
        for piece in wrap_toned(text, width.saturating_sub(indent).max(1)) {
            let mut spans = vec![(" ".repeat(indent), Tone::Plain)];
            spans.extend(piece);
            lines.push(ReadingLine { spans });
        }
        return;
    }
    let room = width.saturating_sub(lead_width).max(1);
    for (i, piece) in wrap_toned(text, room).into_iter().enumerate() {
        let mut spans = if i == 0 {
            lead.clone()
        } else {
            vec![(" ".repeat(lead_width), Tone::Plain)]
        };
        spans.extend(piece);
        lines.push(ReadingLine { spans });
    }
}

/// `ms` as "5m ago", counted from a moment that is `elapsed` old.
fn age_phrase(age_ms: i64, elapsed: Duration) -> String {
    let total = Duration::from_millis(u64::try_from(age_ms.max(0)).unwrap_or(0)) + elapsed;
    humanize_age(SystemTime::UNIX_EPOCH, SystemTime::UNIX_EPOCH + total)
}

/// A group of tasks, one hanging-indented line each: the state word padded to the
/// longest one so the ids line up in a column.
fn task_lines(lines: &mut Vec<ReadingLine>, tasks: &[&ProgressTask], width: usize) {
    for task in tasks {
        let word = format!("{:<7}", task.state.as_token());
        hanging(
            lines,
            vec![
                ("  ".to_string(), Tone::Plain),
                (word, Tone::Task(task.state)),
                (" ".to_string(), Tone::Plain),
                (format!("{}  ", task.id), Tone::Dim),
            ],
            &task.note,
            Tone::Plain,
            width,
        );
    }
}

/// Every line of the screen at `width` columns, `now` being the moment the ages
/// are told as of.
pub fn reading_lines(state: &ReadingState, now: Instant, width: usize) -> Vec<ReadingLine> {
    let mut lines = Vec::new();
    match &state.body {
        ReadingBody::Loading => lines.push(ReadingLine::one("Reading\u{2026}", Tone::Dim)),
        ReadingBody::Unreadable(reason) => {
            hanging(
                &mut lines,
                vec![("Could not read this brigade: ".to_string(), Tone::Warn)],
                &display_lines(reason),
                Tone::Warn,
                width,
            );
        }
        ReadingBody::Loaded {
            reading,
            read_at,
            plan_diff,
        } => {
            let elapsed = now.saturating_duration_since(*read_at);
            lines.push(ReadingLine::one("Decision", Tone::Heading));
            match &reading.decision {
                None => lines.push(ReadingLine::one("No decision is open.", Tone::Dim)),
                Some(decision) => {
                    if let Some(age_ms) = decision.age_ms {
                        lines.push(ReadingLine::one(
                            format!("asked {}", age_phrase(age_ms, elapsed)),
                            Tone::Dim,
                        ));
                    }
                    match &decision.question {
                        Some(question) => {
                            hanging(&mut lines, Vec::new(), question, Tone::Plain, width)
                        }
                        None => hanging(
                            &mut lines,
                            Vec::new(),
                            "The Director did not send its question here; it is in the \
                             Director's own pane.",
                            Tone::Dim,
                            width,
                        ),
                    }
                }
            }
            lines.push(ReadingLine::blank());
            lines.push(ReadingLine::one("Progress", Tone::Heading));
            match &reading.progress {
                None => lines.push(ReadingLine::one("None written yet.", Tone::Dim)),
                Some(record) => {
                    lines.push(ReadingLine::one(
                        format!("written {}", age_phrase(record.age_ms, elapsed)),
                        Tone::Dim,
                    ));
                    hanging(
                        &mut lines,
                        vec![("Stage  ".to_string(), Tone::Dim)],
                        &record.progress.stage,
                        Tone::Plain,
                        width,
                    );
                    // Two groups only while a version is in force: before one is,
                    // nothing is "the Plan's" for a task to be outside of, and the
                    // mark is not drawn.
                    let in_force = reading
                        .plan
                        .as_deref()
                        .is_some_and(|plan| plan.view.in_force.is_some());
                    let (plans_own, outside): (Vec<&ProgressTask>, Vec<&ProgressTask>) = if in_force
                    {
                        record
                            .progress
                            .tasks
                            .iter()
                            .partition(|task| !task.outside_plan)
                    } else {
                        (record.progress.tasks.iter().collect(), Vec::new())
                    };
                    if !plans_own.is_empty() {
                        lines.push(ReadingLine::blank());
                        lines.push(ReadingLine::one("Tasks", Tone::Heading));
                        task_lines(&mut lines, &plans_own, width);
                    }
                    if !outside.is_empty() {
                        lines.push(ReadingLine::blank());
                        lines.push(ReadingLine::one("Outside the Plan", Tone::Heading));
                        task_lines(&mut lines, &outside, width);
                    }
                }
            }
            lines.push(ReadingLine::blank());
            lines.push(ReadingLine::one("Plan", Tone::Heading));
            plan_lines(
                &mut lines,
                reading.plan.as_deref(),
                plan_diff.as_ref(),
                elapsed,
                width,
            );
            crit_lines(&mut lines, &state.crit, state.reviewable().as_ref(), width);
        }
    }
    lines
}

/// What the reviewer is doing, under the Plan section: that crit is open and on
/// which version, what `o` does from this screen (it opens the review again only
/// when the screen shows the very version crit is open on; any other version it
/// opens as a review of its own, replacing the one that waits), and why the last
/// client ended in nothing the operator decided. Nothing while there is nothing
/// to say.
fn crit_lines(
    lines: &mut Vec<ReadingLine>,
    crit: &CritView,
    shown: Option<&Reviewable>,
    width: usize,
) {
    if !crit.configured {
        return;
    }
    if let Some(version) = crit.waiting_on {
        let same = shown.is_none_or(|shown| {
            crit.waiting_plan == Some(shown.number) && shown.version == version
        });
        let text = match shown {
            // A round waits for its Finish and the Planner has written a newer draft:
            // the page stays on the text the operator is reading, and what the
            // Finish does is said before they press it.
            _ if crit.newer_draft.is_some() => {
                let draft = crit.newer_draft.unwrap_or_default();
                format!(
                    "crit is version {version}, the draft is version {draft}: finish the review \
                     there. Rejecting it sends your comments to the Planner and moves crit to \
                     version {draft} in the same tab. Approving version {version} is refused, \
                     since a newer draft exists: o then opens version {draft} in a new tab."
                )
            }
            // Past the first Finish the daemon waits with no client: `o` on a newer
            // version adds it to this tab as the next round, and stops nothing.
            Some(shown) if !same && crit.listening => format!(
                "crit shows version {version}; o shows version {} in the same tab, as the \
                 next round.",
                shown.version
            ),
            Some(shown) if !same => format!(
                "crit is open on version {version}: finish the review there. This screen shows \
                 version {}: o closes that review and opens this one in crit, which adds it \
                 as a version of its own.",
                shown.version
            ),
            _ => format!(
                "crit is open on version {version}: finish the review there. o shows that \
                 review in the browser again; it adds no version."
            ),
        };
        lines.push(ReadingLine::blank());
        hanging(lines, Vec::new(), &text, Tone::Dim, width);
    }
    if let Some(note) = &crit.note {
        lines.push(ReadingLine::blank());
        hanging(
            lines,
            vec![("crit: ".to_string(), Tone::Warn)],
            &display_lines(note),
            Tone::Warn,
            width,
        );
    }
}

/// The Plan section: which Plan and where it stands, then the version in force,
/// then the draft awaiting the operator. While a draft exists the version in force
/// is a short block (header, whole summary, a line saying its body is not shown)
/// and the draft, which is what the approval key approves, is the one that shows its
/// body. The short block goes first because the draft is hundreds of lines: after
/// it, the block would be seen only by scrolling to the end, and above it the two
/// summaries share the first screen with the draft following whole. With no draft
/// the version in force is shown whole. A body is drawn by [`version_lines`], as
/// the Markdown subset and not as written. When the Planner has released versions
/// since the operator last approved one (by any route), they are listed under the version
/// in force, each with its summary, and that version's own summary is not drawn
/// again after the list.
fn plan_lines(
    lines: &mut Vec<ReadingLine>,
    plan: Option<&PlanReading>,
    plan_diff: Option<&diff::Comparison>,
    elapsed: Duration,
    width: usize,
) {
    let Some(plan) = plan else {
        lines.push(ReadingLine::one("No Plan is open.", Tone::Dim));
        return;
    };
    let view = &plan.view;
    let state = match view.plan.state {
        PlanState::Drafting => "drafting, nothing approved yet",
        PlanState::Approved => "approved",
        PlanState::Closed => "closed",
    };
    hanging(
        lines,
        Vec::new(),
        &format!("Plan {} \u{b7} {state}", view.plan.number),
        Tone::Dim,
        width,
    );
    hanging(lines, Vec::new(), &view.plan.title, Tone::Plain, width);
    let age_of = |at_ms: i64| age_phrase((plan.read_at_ms - at_ms).max(0), elapsed);
    if let Some(version) = &view.in_force {
        lines.push(ReadingLine::blank());
        hanging(
            lines,
            Vec::new(),
            &format!("In force, version {}", version.version),
            Tone::Heading,
            width,
        );
        let how = match (version.kind, version.approved_at_ms) {
            (VersionKind::PlannerReleased, _) => {
                format!("released by the Planner {}", age_of(version.created_at_ms))
            }
            (_, Some(at)) => {
                // The route as the other places that show an approval tell it, from
                // the operator's side of the screen: the key is theirs and needs no
                // saying, and a Director's report is their words as it gave them.
                let route = match &version.approval {
                    Some(Approval::Crit) => " in crit".to_string(),
                    Some(Approval::Director { words }) => {
                        format!(" by the Director, reporting your words: \u{ab}{words}\u{bb}")
                    }
                    Some(Approval::Key) | None => String::new(),
                };
                format!("approved {}{route}", age_of(at))
            }
            (_, None) => format!("written {}", age_of(version.created_at_ms)),
        };
        hanging(lines, Vec::new(), &how, Tone::Dim, width);
        // The list ends with the version in force, so its summary is the list's last
        // line and is not drawn a second time below it. An empty list (the store
        // cannot make one) draws nothing and leaves the summary where it was.
        let listed = view
            .release_history
            .as_ref()
            .is_some_and(|history| !history.releases.is_empty());
        if let Some(history) = view.release_history.as_ref().filter(|_| listed) {
            // Each summary hangs under its own "vN \u{2014}" lead and is drawn Plain:
            // it opens with the operator's own words and the pane they were said in,
            // and it can run to several lines.
            hanging(
                lines,
                Vec::new(),
                &format!(
                    "Released by the Planner since you approved version {}:",
                    history.approved_version
                ),
                Tone::Dim,
                width,
            );
            for release in &history.releases {
                hanging(
                    lines,
                    vec![(format!("v{} \u{2014} ", release.version), Tone::Dim)],
                    &release.summary,
                    Tone::Plain,
                    width,
                );
            }
        }
        if view.pending.is_some() {
            // The summary is wrapped, not cut: it is up to 200 characters, which is
            // several lines of Japanese, and it is all the operator has of this
            // version while the draft is up.
            if !listed {
                hanging(lines, Vec::new(), &version.summary, Tone::Dim, width);
            }
            hanging(lines, Vec::new(), BODY_NOT_SHOWN, Tone::Dim, width);
        } else if listed {
            body_lines(lines, version, width);
        } else {
            version_lines(lines, version, width);
        }
    }
    if let Some(draft) = &view.pending {
        lines.push(ReadingLine::blank());
        hanging(
            lines,
            Vec::new(),
            &format!(
                "Draft, version {} \u{2014} awaits your approval",
                draft.version
            ),
            Tone::Heading,
            width,
        );
        hanging(
            lines,
            Vec::new(),
            &format!("written {}", age_of(draft.created_at_ms)),
            Tone::Dim,
            width,
        );
        match view.in_force.as_ref() {
            Some(in_force) => {
                hanging(lines, Vec::new(), &draft.summary, Tone::Dim, width);
                if diff_lines(lines, in_force, plan_diff, width) {
                    lines.push(ReadingLine::blank());
                    hanging(
                        lines,
                        Vec::new(),
                        &format!("Version {} in full:", draft.version),
                        Tone::Dim,
                        width,
                    );
                }
                body_lines(lines, draft, width);
            }
            None => version_lines(lines, draft, width),
        }
    }
}

/// What the draft changes in the version in force, by line, drawn ahead of the
/// draft's whole body. The operator's key approves the draft as it stands on the
/// screen, so the body stays; this is how to see which of its lines are new. It sits
/// under the draft's own heading and tells what approving would change, where the
/// list of releases sits under the version in force and tells what already took
/// effect. Returns whether the body that follows needs a line of its own to be told
/// from the changes, which it does only when changes were drawn.
fn diff_lines(
    lines: &mut Vec<ReadingLine>,
    in_force: &PlanVersion,
    comparison: Option<&diff::Comparison>,
    width: usize,
) -> bool {
    let Some(comparison) = comparison else {
        return false;
    };
    lines.push(ReadingLine::blank());
    match comparison {
        diff::Comparison::Identical => {
            hanging(
                lines,
                Vec::new(),
                &format!("Body is the same as version {} in force.", in_force.version),
                Tone::Dim,
                width,
            );
            false
        }
        diff::Comparison::TooLarge => {
            hanging(
                lines,
                Vec::new(),
                &format!(
                    "More than {} lines differ from version {} in force: the changes are not listed.",
                    diff::MAX_DIFFERING,
                    in_force.version
                ),
                Tone::Dim,
                width,
            );
            false
        }
        diff::Comparison::Changed(rows) => {
            hanging(
                lines,
                Vec::new(),
                &format!("Changes from version {} in force:", in_force.version),
                Tone::Dim,
                width,
            );
            for row in rows {
                match row {
                    diff::Row::Same(text) => {
                        hanging(
                            lines,
                            vec![("  ".to_string(), Tone::Plain)],
                            text,
                            Tone::Plain,
                            width,
                        );
                    }
                    diff::Row::Added(text) => {
                        hanging(
                            lines,
                            vec![("+ ".to_string(), Tone::Added)],
                            text,
                            Tone::Added,
                            width,
                        );
                    }
                    diff::Row::Removed(text) => {
                        hanging(
                            lines,
                            vec![("- ".to_string(), Tone::Removed)],
                            text,
                            Tone::Removed,
                            width,
                        );
                    }
                    diff::Row::Folded(count) => {
                        let noun = if *count == 1 { "line" } else { "lines" };
                        hanging(
                            lines,
                            Vec::new(),
                            &format!("\u{2026} {count} {noun} unchanged"),
                            Tone::Dim,
                            width,
                        );
                    }
                }
            }
            true
        }
    }
}

/// Said under the version in force while a draft awaits approval.
const BODY_NOT_SHOWN: &str = "Body not shown while a draft awaits approval.";

/// A version's summary, then its body drawn as the Markdown subset
/// [`markdown`] knows. The summary is shown as written: it is one short sentence
/// the Planner wrote for the list, not a document.
fn version_lines(lines: &mut Vec<ReadingLine>, version: &PlanVersion, width: usize) {
    hanging(lines, Vec::new(), &version.summary, Tone::Dim, width);
    body_lines(lines, version, width);
}

/// A blank line and then the body alone, for a version whose summary has been
/// drawn already.
fn body_lines(lines: &mut Vec<ReadingLine>, version: &PlanVersion, width: usize) {
    lines.push(ReadingLine::blank());
    lines.extend(markdown::lay_out(&markdown::parse(&version.body), width));
}

/// The furthest the screen can scroll in a terminal of `size`: the number of
/// lines past the ones that fit.
pub fn reading_max_scroll(state: &ReadingState, now: Instant, size: (u16, u16)) -> usize {
    let (width, height) = reading_text_size(Rect::new(0, 0, size.0, size.1));
    reading_lines(state, now, width)
        .len()
        .saturating_sub(height)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::progress::{DecisionReading, Progress, ProgressReading, ProgressTask};

    /// The one clock read the tests need: time is an argument everywhere else
    /// (`docs/DISCIPLINE.md` section 3), and these only need some instant to pass in.
    #[allow(clippy::disallowed_methods)]
    fn now() -> Instant {
        Instant::now()
    }

    fn loaded(reading: BrigadeReading) -> ReadingState {
        let mut state = ReadingState::new(1, "alpha".to_string(), ReadingTrigger::default());
        state.set_loaded(reading, now());
        state
    }

    fn texts(lines: &[ReadingLine]) -> Vec<String> {
        lines.iter().map(ReadingLine::plain).collect()
    }

    fn sample() -> BrigadeReading {
        BrigadeReading {
            plan: None,
            decision: Some(DecisionReading {
                seq: 3,
                question: Some("Ship it now?\nOr wait for the review.".to_string()),
                age_ms: Some(5 * 60 * 1000),
            }),
            progress: Some(ProgressReading {
                progress: Progress {
                    stage: "implementing the store".to_string(),
                    tasks: vec![
                        ProgressTask {
                            id: "t1".to_string(),
                            state: TaskState::Doing,
                            note: "migration".to_string(),
                            outside_plan: false,
                        },
                        ProgressTask {
                            id: "t2".to_string(),
                            state: TaskState::Blocked,
                            note: String::new(),
                            outside_plan: false,
                        },
                    ],
                },
                seq: 2,
                age_ms: 90 * 1000,
            }),
        }
    }

    fn plan_version(
        version: i64,
        kind: crate::plan::VersionKind,
        body: &str,
    ) -> crate::plan::PlanVersion {
        crate::plan::PlanVersion {
            version,
            body: body.to_string(),
            summary: format!("summary {version}"),
            kind,
            created_at_ms: 1_000,
            approved_at_ms: (kind == crate::plan::VersionKind::OperatorApproved).then_some(4_000),
            approval: (kind == crate::plan::VersionKind::OperatorApproved)
                .then_some(crate::plan::Approval::Key),
        }
    }

    fn with_plan(
        pending: Option<crate::plan::PlanVersion>,
        in_force: Option<crate::plan::PlanVersion>,
    ) -> BrigadeReading {
        BrigadeReading {
            decision: None,
            progress: None,
            plan: Some(Box::new(PlanReading {
                view: crate::plan::PlanView {
                    release_history: None,
                    plan: crate::plan::Plan {
                        number: 3,
                        title: "Split the store".to_string(),
                        request: "split it".to_string(),
                        state: if in_force.is_some() {
                            PlanState::Approved
                        } else {
                            PlanState::Drafting
                        },
                        result: None,
                        closed_by: None,
                        opened_at_ms: 500,
                        closed_at_ms: None,
                    },
                    in_force,
                    pending,
                },
                read_at_ms: 7_201_000,
            })),
        }
    }

    const RELEASED_HEADING: &str = "Released by the Planner since you approved version 1:";

    /// A Plan whose version in force is the last of `releases` (a Planner release,
    /// carrying that summary), listed after a key approval of version 1.
    fn after_releases(
        pending: Option<crate::plan::PlanVersion>,
        releases: &[(i64, &str)],
    ) -> BrigadeReading {
        use crate::plan::{ReleaseHistory, ReleaseSummary, VersionKind::PlannerReleased};
        let (last, summary) = releases.last().copied().unwrap_or((2, "none"));
        let mut in_force = plan_version(last, PlannerReleased, "the new body");
        in_force.summary = summary.to_string();
        let mut reading = with_plan(pending, Some(in_force));
        reading.plan.as_mut().unwrap().view.release_history = Some(ReleaseHistory {
            approved_version: 1,
            releases: releases
                .iter()
                .map(|(version, summary)| ReleaseSummary {
                    version: *version,
                    summary: summary.to_string(),
                })
                .collect(),
        });
        reading
    }

    fn occurrences(lines: &[String], needle: &str) -> usize {
        lines.iter().filter(|l| l.contains(needle)).count()
    }

    #[test]
    fn releases_after_the_keys_approval_are_listed_each_under_its_own_version() {
        let reading = after_releases(
            None,
            &[
                (2, "short"),
                (
                    3,
                    "\"drop step two\" (the operator, in the Planner pane) and a tail that wraps",
                ),
            ],
        );
        let lines = reading_lines(&loaded(reading), now(), 40);
        let text = texts(&lines);
        let at = |needle: &str| {
            text.iter()
                .position(|l| l.contains(needle))
                .unwrap_or_else(|| panic!("{needle}: {text:?}"))
        };
        assert!(at("In force, version 3") < at("Released by the Planner"));
        assert!(at("Released by the Planner") < at("v2 \u{2014} short"));
        assert!(at("v2 \u{2014} short") < at("v3 \u{2014} \"drop step two\""));
        // The body of the version in force follows the list, whole.
        assert!(at("v3 \u{2014}") < at("the new body"));
        // A wrapped summary hangs under its own text, not under its "v3".
        assert!(text[at("v3 \u{2014}") + 1].starts_with("     "), "{text:?}");
        // The summaries are the operator's words and what took effect on them: Plain,
        // under a Dim lead.
        let tones = |needle: &str| -> Vec<Tone> {
            lines[at(needle)]
                .spans
                .iter()
                .map(|(_, tone)| *tone)
                .collect()
        };
        assert_eq!(tones("v2 \u{2014} short"), [Tone::Dim, Tone::Plain]);
    }

    #[test]
    fn the_last_releases_summary_is_drawn_once_with_or_without_a_draft() {
        let releases = [(2, "first change"), (3, "second change")];
        let plain = texts(&reading_lines(
            &loaded(after_releases(None, &releases)),
            now(),
            60,
        ));
        assert_eq!(occurrences(&plain, "second change"), 1, "{plain:?}");
        assert_eq!(occurrences(&plain, RELEASED_HEADING), 1, "{plain:?}");
        let draft = crate::plan::VersionKind::Draft;
        let pending = texts(&reading_lines(
            &loaded(after_releases(
                Some(plan_version(4, draft, "draft body")),
                &releases,
            )),
            now(),
            60,
        ));
        assert_eq!(occurrences(&pending, "second change"), 1, "{pending:?}");
        let last = pending
            .iter()
            .rposition(|l| l.contains("second change"))
            .unwrap();
        let body_not_shown = pending.iter().position(|l| l == BODY_NOT_SHOWN).unwrap();
        assert!(last < body_not_shown, "{pending:?}");
    }

    #[test]
    fn a_long_japanese_summary_is_whole_and_fits_at_narrow_widths() {
        let summary: String = "\u{65e5}\u{672c}\u{8a9e}"
            .chars()
            .cycle()
            .take(200)
            .collect();
        let releases = [(2, "first"), (3, summary.as_str())];
        for width in [24, 8] {
            let text = texts(&reading_lines(
                &loaded(after_releases(None, &releases)),
                now(),
                width,
            ));
            // The Plan section only: the lines above it are other sections' one-liners,
            // which the widget clips and which this change did not touch.
            let plan_at = text.iter().position(|l| l == "Plan").unwrap();
            for line in &text[plan_at..] {
                assert!(text_width(line) <= width, "{width}: {line:?}");
            }
            let flat: String = text.concat().split_whitespace().collect();
            assert!(flat.contains(summary.as_str()), "{width}: {text:?}");
            assert_eq!(flat.matches(summary.as_str()).count(), 1, "{width}");
        }
    }

    #[test]
    fn an_empty_release_list_draws_no_heading_and_keeps_the_summary() {
        let mut reading = after_releases(None, &[(3, "kept summary")]);
        reading
            .plan
            .as_mut()
            .unwrap()
            .view
            .release_history
            .as_mut()
            .unwrap()
            .releases
            .clear();
        let text = texts(&reading_lines(&loaded(reading), now(), 60));
        assert_eq!(
            occurrences(&text, "Released by the Planner since"),
            0,
            "{text:?}"
        );
        assert_eq!(occurrences(&text, "kept summary"), 1, "{text:?}");
    }

    #[test]
    fn a_version_in_force_the_key_approved_lists_no_releases() {
        use crate::plan::VersionKind::OperatorApproved;
        let reading = with_plan(None, Some(plan_version(1, OperatorApproved, "the body")));
        let text = texts(&reading_lines(&loaded(reading), now(), 60));
        assert_eq!(occurrences(&text, "since you approved"), 0, "{text:?}");
    }

    fn draft_over(in_force_body: &str, draft_body: &str) -> BrigadeReading {
        use crate::plan::VersionKind::{Draft, OperatorApproved};
        with_plan(
            Some(plan_version(2, Draft, draft_body)),
            Some(plan_version(1, OperatorApproved, in_force_body)),
        )
    }

    fn drawn(reading: BrigadeReading, width: usize) -> Vec<String> {
        texts(&reading_lines(&loaded(reading), now(), width))
    }

    fn position(lines: &[String], needle: &str) -> usize {
        lines
            .iter()
            .position(|l| l.contains(needle))
            .unwrap_or_else(|| panic!("{needle}: {lines:?}"))
    }

    #[test]
    fn a_draft_over_a_version_in_force_shows_its_changes_before_its_whole_body() {
        let old = "keep one\nkeep two\nold line\nkeep three\n";
        let new = "keep one\nkeep two\nnew line\nkeep three\n";
        let lines = drawn(draft_over(old, new), 60);
        let heading = position(&lines, "Draft, version 2");
        let changes = position(&lines, "Changes from version 1 in force:");
        let removed = position(&lines, "- old line");
        let added = position(&lines, "+ new line");
        let full = position(&lines, "Version 2 in full:");
        assert!(
            heading < changes && changes < removed && removed < added,
            "{lines:?}"
        );
        assert!(added < full, "{lines:?}");
        // The whole draft follows the changes, so the key's version is all on screen.
        assert!(lines[full..].iter().any(|l| l == "new line"), "{lines:?}");
        assert!(lines[full..].iter().any(|l| l == "keep three"), "{lines:?}");
        // The summary of the draft comes before the changes, as it did before them.
        assert!(position(&lines, "summary 2") < changes, "{lines:?}");
    }

    #[test]
    fn the_changes_are_told_by_their_lead_and_tone() {
        let reading = draft_over("a\nold\nb\n", "a\nnew\nb\n");
        let lines = reading_lines(&loaded(reading), now(), 60);
        // The lead and the text of a line carry one tone, so a wrapped line keeps it.
        let tone_of = |lead: &str| -> Tone {
            let line = lines
                .iter()
                .find(|l| l.plain().starts_with(lead))
                .unwrap_or_else(|| panic!("{lead}"));
            assert!(line.spans.iter().all(|(_, tone)| *tone == line.spans[0].1));
            line.spans[0].1
        };
        assert_eq!(tone_of("- old"), Tone::Removed);
        assert_eq!(tone_of("+ new"), Tone::Added);
        assert_eq!(tone_of("  a"), Tone::Plain);
    }

    #[test]
    fn an_unchanged_stretch_is_one_line_saying_how_many() {
        let old: String = (1..=30).map(|n| format!("line {n}\n")).collect();
        let new = old.replace("line 15\n", "line fifteen\n");
        let lines = drawn(draft_over(&old, &new), 60);
        assert_eq!(
            occurrences(&lines, "\u{2026} 12 lines unchanged"),
            1,
            "{lines:?}"
        );
        assert_eq!(
            occurrences(&lines, "\u{2026} 13 lines unchanged"),
            1,
            "{lines:?}"
        );
        assert_eq!(occurrences(&lines, "  line 14"), 1, "{lines:?}");
    }

    #[test]
    fn a_draft_with_the_same_body_says_so_and_still_shows_the_body() {
        let lines = drawn(draft_over("the body\n", "the body\n"), 60);
        assert_eq!(
            occurrences(&lines, "Body is the same as version 1 in force."),
            1,
            "{lines:?}"
        );
        assert_eq!(occurrences(&lines, "Changes from"), 0, "{lines:?}");
        assert!(lines.iter().any(|l| l == "the body"), "{lines:?}");
    }

    #[test]
    fn before_the_first_approval_there_is_no_diff() {
        use crate::plan::VersionKind::Draft;
        let lines = drawn(
            with_plan(Some(plan_version(1, Draft, "first body")), None),
            60,
        );
        for absent in ["Changes from", "Body is the same", "in full:", "More than"] {
            assert_eq!(occurrences(&lines, absent), 0, "{absent}: {lines:?}");
        }
        assert!(lines.iter().any(|l| l == "first body"), "{lines:?}");
    }

    #[test]
    fn without_a_draft_there_is_no_diff() {
        use crate::plan::VersionKind::OperatorApproved;
        let lines = drawn(
            with_plan(None, Some(plan_version(1, OperatorApproved, "b"))),
            60,
        );
        assert_eq!(occurrences(&lines, "Changes from"), 0, "{lines:?}");
    }

    #[test]
    fn a_long_plan_with_its_first_and_last_lines_changed_shows_the_diff() {
        let old: String = (0..340)
            .map(|n| format!("## Step {n}\n\n- task {n}\n- another task\n\n"))
            .collect();
        let mut changed: Vec<String> = old.lines().map(str::to_string).collect();
        let last = changed.len() - 2;
        changed[0] = "# renamed".to_string();
        changed[last] = "- last task changed".to_string();
        let new = changed.join("\n") + "\n";
        let lines = drawn(draft_over(&old, &new), 60);
        for expected in [
            "- ## Step 0",
            "+ # renamed",
            "- - another task",
            "+ - last task changed",
        ] {
            assert!(lines.iter().any(|l| l == expected), "{expected}: {lines:?}");
        }
        assert_eq!(occurrences(&lines, "More than"), 0, "{lines:?}");
    }

    #[test]
    fn the_comparison_is_made_when_the_answer_arrives_and_not_when_the_lines_are_built() {
        let state = loaded(draft_over("a\n", "b\n"));
        match state.body() {
            ReadingBody::Loaded { plan_diff, .. } => {
                assert!(matches!(plan_diff, Some(diff::Comparison::Changed(_))))
            }
            other => panic!("{other:?}"),
        }
        // No draft over a version in force, nothing to compare.
        use crate::plan::VersionKind::OperatorApproved;
        let state = loaded(with_plan(
            None,
            Some(plan_version(1, OperatorApproved, "a")),
        ));
        assert!(matches!(
            state.body(),
            ReadingBody::Loaded {
                plan_diff: None,
                ..
            }
        ));
    }

    #[test]
    fn bodies_too_different_to_compare_show_the_draft_whole_with_a_line_saying_so() {
        let old: String = (1..=1100).map(|n| format!("old {n}\n")).collect();
        let new: String = (1..=1100).map(|n| format!("new {n}\n")).collect();
        let lines = drawn(draft_over(&old, &new), 60);
        assert_eq!(
            occurrences(
                &lines,
                "More than 1500 lines differ from version 1 in force"
            ),
            1,
            "{lines:?}"
        );
        assert!(lines.iter().any(|l| l == "new 1100"), "{lines:?}");
        assert_eq!(occurrences(&lines, "old 1"), 0, "{lines:?}");
    }

    #[test]
    fn the_diff_goes_below_the_release_list_and_under_the_drafts_own_heading() {
        use crate::plan::VersionKind::Draft;
        let reading = after_releases(
            Some(plan_version(4, Draft, "the new body\nmore")),
            &[(2, "one"), (3, "two")],
        );
        let lines = drawn(reading, 60);
        let at = |needle: &str| position(&lines, needle);
        assert!(at("In force, version 3") < at("Released by the Planner since"));
        assert!(at("v3 \u{2014} two") < at("Draft, version 4"));
        assert!(at("Draft, version 4") < at("Changes from version 3 in force:"));
        assert!(at("Changes from version 3") < at("+ more"));
        assert!(at("+ more") < at("Version 4 in full:"));
    }

    #[test]
    fn japanese_changes_fit_narrow_widths_and_lose_no_text() {
        let long_old: String = "\u{65e7}\u{884c}".chars().cycle().take(60).collect();
        let long_new: String = "\u{65b0}\u{884c}".chars().cycle().take(60).collect();
        let old = format!("\u{5909}\u{3048}\u{306a}\u{3044}\n{long_old}\n");
        let new = format!("\u{5909}\u{3048}\u{306a}\u{3044}\n{long_new}\n");
        for width in [24, 8] {
            let lines = drawn(draft_over(&old, &new), width);
            let plan_at = lines.iter().position(|l| l == "Plan").unwrap();
            for line in &lines[plan_at..] {
                assert!(text_width(line) <= width, "{width}: {line:?}");
            }
            let flat: String = lines[plan_at..].concat().split_whitespace().collect();
            assert!(flat.contains(&format!("-{long_old}")), "{width}: {lines:?}");
            assert!(flat.contains(&format!("+{long_new}")), "{width}: {lines:?}");
            // The wrapped changed line hangs under its text, not under its mark.
            if width == 24 {
                let at = lines.iter().position(|l| l.starts_with("- ")).unwrap();
                assert!(lines[at + 1].starts_with("  "), "{lines:?}");
            }
        }
    }

    #[test]
    fn a_blank_changed_line_keeps_its_mark() {
        let lines = drawn(draft_over("a\n\nb\n", "a\nb\n"), 60);
        assert!(lines.iter().any(|l| l.trim_end() == "-"), "{lines:?}");
    }

    #[test]
    fn the_plan_comes_after_progress_and_says_none_is_open_when_there_is_none() {
        let lines = texts(&reading_lines(&loaded(sample()), now(), 60));
        let progress = lines.iter().position(|l| l == "Progress").unwrap();
        let plan = lines.iter().position(|l| l == "Plan").unwrap();
        assert!(progress < plan, "{lines:?}");
        assert_eq!(lines.last().map(String::as_str), Some("No Plan is open."));
    }

    #[test]
    fn the_version_in_force_is_a_short_block_above_a_draft_that_shows_all_of_its_body() {
        use crate::plan::VersionKind::{Draft, OperatorApproved};
        let reading = with_plan(
            Some(plan_version(2, Draft, "the new body\nsecond line")),
            Some(plan_version(1, OperatorApproved, "the old body")),
        );
        let state = loaded(reading);
        assert_eq!(state.approvable(), Some((3, 2)));
        let lines = texts(&reading_lines(&state, now(), 60));
        let at = |needle: &str| {
            lines
                .iter()
                .position(|l| l.contains(needle))
                .unwrap_or_else(|| panic!("{needle}: {lines:?}"))
        };
        assert!(at("Plan 3") < at("In force, version 1"));
        assert!(at("In force, version 1") < at("summary 1"));
        assert!(at("summary 1") < at(BODY_NOT_SHOWN));
        assert!(at(BODY_NOT_SHOWN) < at("Draft, version 2"));
        assert!(at("Draft, version 2") < at("summary 2"));
        assert!(at("summary 2") < at("the new body"));
        assert!(at("the new body") < at("second line"));
        // The old body is not drawn as a body: its one line is there only as what the
        // draft removes.
        assert_eq!(
            lines.iter().filter(|l| l.contains("the old body")).count(),
            1,
            "{lines:?}"
        );
        assert!(lines.contains(&"- the old body".to_string()), "{lines:?}");
        assert!(lines[at("Draft, version 2")].contains("awaits your approval"));
        // Ages are the shell's read time minus the stored time: two hours for the
        // draft, an hour and fifty-nine minutes for the approval.
        assert!(
            lines[at("Draft, version 2") + 1].contains("written 2h ago"),
            "{lines:?}"
        );
        assert!(
            lines[at("In force, version 1") + 1].contains("approved 1h ago"),
            "{lines:?}"
        );
    }

    #[test]
    fn the_approved_line_names_a_route_only_when_it_was_not_the_key() {
        use crate::plan::{Approval, VersionKind::OperatorApproved};
        for (approval, expect, absent) in [
            (Approval::Key, "approved 1h ago", "in crit"),
            (Approval::Crit, "approved 1h ago in crit", "Director"),
            (
                Approval::Director {
                    words: "Go, my words".to_string(),
                },
                "approved 1h ago by the Director, reporting your words: \u{ab}Go, my words\u{bb}",
                "in crit",
            ),
        ] {
            let mut in_force = plan_version(1, OperatorApproved, "the old body");
            in_force.approval = Some(approval.clone());
            let state = loaded(with_plan(None, Some(in_force)));
            let lines = texts(&reading_lines(&state, now(), 100));
            assert!(
                lines.iter().any(|l| l.contains(expect)),
                "{approval:?}: {lines:?}"
            );
            assert!(
                !lines.iter().any(|l| l.contains(absent)),
                "{approval:?}: {lines:?}"
            );
        }
    }

    #[test]
    fn a_version_in_force_beside_a_draft_shows_its_whole_summary() {
        use crate::plan::VersionKind::{Draft, OperatorApproved};
        // Two hundred two-column characters at width 40 are ten lines.
        let long = "あいうえおかきくけこ".repeat(20);
        let mut in_force = plan_version(1, OperatorApproved, "the old body");
        in_force.summary = long.clone();
        let state = loaded(with_plan(
            Some(plan_version(2, Draft, "the new body")),
            Some(in_force),
        ));
        let lines = texts(&reading_lines(&state, now(), 40));
        let from = lines
            .iter()
            .position(|l| l.contains("In force, version 1"))
            .unwrap();
        let shown: String = lines[from + 2..]
            .iter()
            .take_while(|l| !l.starts_with("Body not shown"))
            .map(|l| l.trim())
            .collect();
        assert_eq!(shown, long, "{lines:?}");
        // At this width the note itself wraps; its first words are still there.
        assert!(lines.iter().any(|l| l.starts_with("Body not shown")));
    }

    #[test]
    fn with_no_draft_the_version_in_force_shows_its_body_in_full() {
        use crate::plan::VersionKind::OperatorApproved;
        let state = loaded(with_plan(
            None,
            Some(plan_version(
                1,
                OperatorApproved,
                "the old body\nsecond line",
            )),
        ));
        let lines = texts(&reading_lines(&state, now(), 60));
        assert!(lines.iter().any(|l| l == "the old body"), "{lines:?}");
        assert!(lines.iter().any(|l| l == "second line"), "{lines:?}");
        assert!(!lines.iter().any(|l| l.contains(BODY_NOT_SHOWN)));
    }

    #[test]
    fn with_nothing_drafted_there_is_nothing_to_approve() {
        use crate::plan::VersionKind::OperatorApproved;
        let state = loaded(with_plan(
            None,
            Some(plan_version(1, OperatorApproved, "in force")),
        ));
        assert_eq!(state.approvable(), None);
        assert_eq!(loaded(sample()).approvable(), None);
        let lines = texts(&reading_lines(&state, now(), 60));
        assert!(!lines.iter().any(|l| l.contains("awaits your approval")));
    }

    #[test]
    fn nothing_is_approvable_until_the_body_has_loaded() {
        let state = ReadingState::new(1, "alpha".to_string(), ReadingTrigger::default());
        assert_eq!(state.approvable(), None);
    }

    #[test]
    fn a_plan_body_is_wrapped_by_display_width() {
        use crate::plan::VersionKind::Draft;
        let body = "あいうえおかきくけこ";
        let state = loaded(with_plan(Some(plan_version(1, Draft, body)), None));
        let lines = texts(&reading_lines(&state, now(), 9));
        assert!(lines.contains(&"あいうえ".to_string()), "{lines:?}");
        assert!(lines.contains(&"おかきく".to_string()), "{lines:?}");
        // The Plan section is wrapped throughout; the sections above it have short
        // fixed texts of their own.
        let plan = lines.iter().position(|l| l == "Plan").unwrap();
        assert!(lines[plan..].iter().all(|l| l.width() <= 9), "{lines:?}");
    }

    #[test]
    fn wrapping_counts_display_width_so_a_japanese_line_breaks_at_half_the_characters() {
        // Ten two-column characters in nine columns: four to a line, never five.
        let lines = wrap_to_width("あいうえおかきくけこ", 9);
        assert_eq!(lines, ["あいうえ", "おかきく", "けこ"]);
        assert!(lines.iter().all(|line| line.width() <= 9));
    }

    #[test]
    fn wrapping_breaks_at_a_space_when_one_fits_and_keeps_line_breaks() {
        assert_eq!(
            wrap_to_width("one two three\nfour", 9),
            ["one two", "three", "four"]
        );
        // A word longer than the room is broken inside.
        assert_eq!(wrap_to_width("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        // Nothing fits one column but a character still gets its line.
        assert_eq!(wrap_to_width("あい", 1), ["あ", "い"]);
        assert_eq!(wrap_to_width("", 5), [""]);
    }

    #[test]
    fn a_break_at_a_space_never_leaves_a_line_wider_than_the_room() {
        // The kept tail plus the character that did not fit was appended unchecked:
        // " あいう" in five columns came out as ["", "あいう"], six columns wide.
        assert_eq!(wrap_to_width(" あいう", 5), [" あい", "う"]);
        for text in [
            " あいう",
            "  あいうえお かきくけこ",
            "ab あいうえお",
            "a あ い う",
        ] {
            for width in 2..14 {
                for line in wrap_to_width(text, width) {
                    assert!(
                        line.width() <= width,
                        "{text:?} at {width}: {line:?} is {} wide",
                        line.width()
                    );
                }
            }
        }
        // An indent is not a place to break: nothing is left before it.
        assert_eq!(wrap_to_width("  abcdef", 4), ["  ab", "cdef"]);
    }

    #[test]
    fn a_lead_as_wide_as_the_window_gets_its_own_line_and_the_note_stays_readable() {
        // A valid sixteen-character Japanese id is thirty-two columns; with the state
        // word and the gaps the lead is forty-four, wider than a forty-column text. The
        // note used to start at column forty-four and be clipped away.
        let id: String = "あ".repeat(16);
        let mut state = ReadingState::new(1, "alpha".to_string(), ReadingTrigger::default());
        state.set_loaded(
            BrigadeReading {
                plan: None,
                decision: None,
                progress: Some(ProgressReading {
                    progress: Progress {
                        stage: "s".to_string(),
                        tasks: vec![ProgressTask {
                            id: id.clone(),
                            state: TaskState::Doing,
                            note: "the note that has to be read in full".to_string(),
                            outside_plan: false,
                        }],
                    },
                    seq: 1,
                    age_ms: 0,
                }),
            },
            now(),
        );
        let full = format!("doing{id}thenotethathastobereadinfull");
        for width in [40, 20, 8, 3, 2, 1] {
            let lines = reading_lines(&state, now(), width);
            let task: Vec<String> = lines
                .iter()
                .map(ReadingLine::plain)
                .skip_while(|text| text.trim() != "Tasks")
                .skip(1)
                .take_while(|text| !text.is_empty())
                .collect();
            // Nothing of the task is lost to the edge, the id included: the lead is
            // wrapped like the note, and the note's indent gives way to a wide
            // character.
            assert_eq!(
                task.join("").replace(' ', ""),
                full,
                "width {width}: {task:?}"
            );
            for text in &task {
                assert!(text.width() <= width.max(2), "width {width}: {text:?}");
            }
        }
        // The ordinary case still hangs: the note starts beside the id.
        let wide = reading_lines(&state, now(), 100);
        assert!(
            wide.iter().any(|line| {
                let text = line.plain();
                text.contains(&id) && text.ends_with("the note that has to be read in full")
            }),
            "{wide:?}"
        );
    }

    #[test]
    fn wrapping_keeps_the_tone_of_each_character_and_breaks_where_the_plain_wrap_does() {
        let runs = [
            ("ab cd".to_string(), Tone::Plain),
            (" ef".to_string(), Tone::Strong),
        ];
        let flat = |width| -> Vec<Vec<(String, Tone)>> { wrap_toned(&runs, width) };
        // A run boundary inside a line is kept.
        assert_eq!(flat(20), [runs.to_vec()]);
        // The spaces at a break go whichever tone they carry.
        assert_eq!(
            flat(4),
            [
                vec![("ab".to_string(), Tone::Plain)],
                vec![("cd".to_string(), Tone::Plain)],
                vec![("ef".to_string(), Tone::Strong)],
            ]
        );
        for width in 1..8 {
            let plain: Vec<String> = flat(width)
                .into_iter()
                .map(|line| line.into_iter().map(|(text, _)| text).collect())
                .collect();
            assert_eq!(plain, wrap_to_width("ab cd ef", width), "{width}");
        }
    }

    #[test]
    fn a_stacked_note_gives_up_its_indent_before_a_wide_character_is_clipped() {
        let mut lines = Vec::new();
        let lead = vec![("  doing  t  ".to_string(), Tone::Plain)];
        for width in [2usize, 3, 4] {
            lines.clear();
            hanging(&mut lines, lead.clone(), "あい", Tone::Plain, width);
            let note: Vec<String> = lines
                .iter()
                .map(ReadingLine::plain)
                .filter(|text| text.contains('あ') || text.contains('い'))
                .collect();
            assert_eq!(note.join("").trim().replace(' ', ""), "あい", "{width}");
            for text in &note {
                assert!(text.width() <= width, "width {width}: {text:?}");
            }
        }
    }

    #[test]
    fn a_wrapped_lead_keeps_the_tone_of_each_piece() {
        let pieces = wrap_spans(
            vec![
                ("ab".to_string(), Tone::Heading),
                ("cde  ".to_string(), Tone::Dim),
            ],
            3,
        );
        let flat: Vec<Vec<(&str, Tone)>> = pieces
            .iter()
            .map(|line| line.iter().map(|(t, tone)| (t.as_str(), *tone)).collect())
            .collect();
        assert_eq!(
            flat,
            [
                vec![("ab", Tone::Heading), ("c", Tone::Dim)],
                vec![("de ", Tone::Dim)],
            ]
        );
    }

    #[test]
    fn the_screen_says_so_when_there_is_nothing_to_read() {
        let state = loaded(BrigadeReading {
            plan: None,
            decision: None,
            progress: None,
        });
        let lines = texts(&reading_lines(&state, now(), 40));
        assert!(lines.contains(&"No decision is open.".to_string()));
        assert!(lines.contains(&"None written yet.".to_string()));
    }

    #[test]
    fn a_decision_without_a_question_points_at_the_directors_pane() {
        let state = loaded(BrigadeReading {
            plan: None,
            decision: Some(DecisionReading {
                seq: 1,
                question: None,
                age_ms: None,
            }),
            progress: None,
        });
        let joined = texts(&reading_lines(&state, now(), 80)).join("\n");
        assert!(joined.contains("in the Director's own pane"));
        assert!(!joined.contains("asked "), "no time, no age line");
    }

    #[test]
    fn the_question_progress_and_ages_are_laid_out_and_the_ages_advance_while_open() {
        let state = loaded(sample());
        let read_at = match state.body() {
            ReadingBody::Loaded { read_at, .. } => *read_at,
            _ => unreachable!(),
        };
        let at_read = texts(&reading_lines(&state, read_at, 60));
        assert!(at_read.contains(&"asked 5m ago".to_string()));
        assert!(at_read.contains(&"Ship it now?".to_string()));
        assert!(at_read.contains(&"Or wait for the review.".to_string()));
        assert!(at_read.contains(&"written 1m ago".to_string()));
        assert!(at_read.contains(&"Stage  implementing the store".to_string()));
        assert!(at_read.contains(&"  doing   t1  migration".to_string()));
        assert!(at_read.contains(&"  blocked t2  ".to_string()));
        let later = texts(&reading_lines(
            &state,
            read_at + Duration::from_secs(10 * 60),
            60,
        ));
        assert!(later.contains(&"asked 15m ago".to_string()));
    }

    /// `sample()` with a version in force (or not), and its second task marked
    /// as not the Plan's.
    fn sample_with_a_marked_task(in_force: bool) -> BrigadeReading {
        use crate::plan::VersionKind::OperatorApproved;
        let mut reading = sample();
        reading.progress.as_mut().unwrap().progress.tasks[1].outside_plan = true;
        if in_force {
            reading.plan = with_plan(None, Some(plan_version(1, OperatorApproved, "body"))).plan;
        } else {
            reading.plan = with_plan(
                Some(plan_version(1, crate::plan::VersionKind::Draft, "b")),
                None,
            )
            .plan;
        }
        reading
    }

    #[test]
    fn with_a_version_in_force_the_plans_tasks_come_first_and_the_marked_ones_follow_under_a_heading()
     {
        let lines = texts(&reading_lines(
            &loaded(sample_with_a_marked_task(true)),
            now(),
            60,
        ));
        let at = |needle: &str| {
            lines
                .iter()
                .position(|l| l == needle)
                .unwrap_or_else(|| panic!("{needle}: {lines:?}"))
        };
        assert!(at("Tasks") < at("  doing   t1  migration"), "{lines:?}");
        assert!(
            at("  doing   t1  migration") < at("Outside the Plan"),
            "{lines:?}"
        );
        // Same line format, state included.
        assert!(at("Outside the Plan") < at("  blocked t2  "), "{lines:?}");
        assert!(at("  blocked t2  ") < at("Plan"), "{lines:?}");
        // The old section is gone.
        assert!(!lines.iter().any(|l| l == "Off plan"), "{lines:?}");
    }

    #[test]
    fn the_outside_group_is_absent_when_no_task_is_marked_and_when_it_would_be_the_only_one() {
        use crate::plan::VersionKind::OperatorApproved;
        let mut reading = sample();
        reading.plan = with_plan(None, Some(plan_version(1, OperatorApproved, "body"))).plan;
        let lines = texts(&reading_lines(&loaded(reading.clone()), now(), 60));
        assert!(!lines.iter().any(|l| l == "Outside the Plan"), "{lines:?}");
        // Every task marked: no empty "Tasks" heading above an empty list.
        for task in &mut reading.progress.as_mut().unwrap().progress.tasks {
            task.outside_plan = true;
        }
        let lines = texts(&reading_lines(&loaded(reading), now(), 60));
        assert!(!lines.iter().any(|l| l == "Tasks"), "{lines:?}");
        assert!(lines.iter().any(|l| l == "Outside the Plan"), "{lines:?}");
    }

    #[test]
    fn without_a_plan_or_while_one_is_only_a_draft_there_is_one_list_and_the_mark_is_not_drawn() {
        // Only a draft: the task is marked but nothing is in force to be outside of.
        let lines = texts(&reading_lines(
            &loaded(sample_with_a_marked_task(false)),
            now(),
            60,
        ));
        assert!(!lines.iter().any(|l| l == "Outside the Plan"), "{lines:?}");
        let t1 = lines
            .iter()
            .position(|l| l == "  doing   t1  migration")
            .unwrap();
        assert_eq!(lines[t1 + 1], "  blocked t2  ", "{lines:?}");
        // No Plan at all.
        let mut reading = sample();
        reading.progress.as_mut().unwrap().progress.tasks[1].outside_plan = true;
        let lines = texts(&reading_lines(&loaded(reading), now(), 60));
        assert!(!lines.iter().any(|l| l == "Outside the Plan"), "{lines:?}");
        assert!(lines.iter().any(|l| l == "  blocked t2  "), "{lines:?}");
    }

    #[test]
    fn a_long_note_hangs_under_its_text_not_under_its_state_word() {
        let mut reading = sample();
        reading.progress.as_mut().unwrap().progress.tasks[0].note =
            "alpha beta gamma delta epsilon".to_string();
        let state = loaded(reading);
        let lines = texts(&reading_lines(&state, now(), 26));
        let first = lines
            .iter()
            .position(|l| l.starts_with("  doing   t1  alpha"))
            .expect("the task's first line");
        // "  doing   t1  " is 14 columns, so the continuation is indented by 14.
        assert!(lines[first + 1].starts_with(&" ".repeat(14)));
        assert!(lines[first + 1].trim_start().starts_with("gamma"));
    }

    #[test]
    fn the_scroll_limit_is_the_lines_that_do_not_fit() {
        let state = loaded(sample());
        let tall = reading_max_scroll(&state, now(), (120, 60));
        assert_eq!(tall, 0, "everything fits");
        let short = reading_max_scroll(&state, now(), (120, 12));
        let total =
            reading_lines(&state, now(), reading_text_size(Rect::new(0, 0, 120, 12)).0).len();
        assert_eq!(short, total - (12 - 4 - 2));
    }

    #[test]
    fn the_area_keeps_a_margin_and_a_cap_and_never_collapses_to_nothing() {
        let wide = reading_area(Rect::new(0, 0, 200, 50));
        assert_eq!((wide.width, wide.height), (MAX_WIDTH, 46));
        assert_eq!(wide.x, 50);
        let narrow = reading_area(Rect::new(0, 0, 3, 3));
        assert!(narrow.width >= 1 && narrow.height >= 1);
        let (w, h) = reading_text_size(Rect::new(0, 0, 3, 3));
        assert!(w >= 1 && h >= 1);
    }

    #[test]
    fn a_failed_read_is_said_with_its_reason() {
        let mut state = ReadingState::new(1, "a".to_string(), ReadingTrigger::default());
        state.set_unreadable("database is locked".to_string());
        let joined = texts(&reading_lines(&state, now(), 80)).join("\n");
        assert!(joined.contains("Could not read this brigade: database is locked"));
        assert!(!state.decision_open());
    }

    #[test]
    fn a_refresh_keeps_the_scroll_position() {
        let mut state = loaded(sample());
        state.set_scroll(4);
        state.set_loaded(sample(), now());
        assert_eq!(state.scroll(), 4);
        assert!(state.decision_open());
    }
}
