//! Rendering [`Modal`] as a centered overlay — pure `(frame, modal, area)`
//! rendering for the emporium (`banto::embedded::emporium`).
//! [`windowed_view`]/[`modal_area`] (and [`crate::text`]'s truncation helpers)
//! are also reused by its own non-modal rendering (a search box, a splash
//! screen), so they're `pub` here too rather than only exposed via
//! `render_modal`.

use std::time::Instant;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Margin, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use banto_core::app::{
    GroupJoinRowView, GroupJoinState, GroupRenameState, LEAVE_GROUP_LABEL, Modal, NewSessionState,
    WorkerAgentPickerState, WorkerPickerField, WorkerPickerFor,
};
use banto_core::engine::CloseReading;
use banto_core::reading::{ReadingState, Tone, reading_area, reading_lines, reading_text_size};

use crate::text::truncate_to_width;

/// Minimum margin (columns/rows) kept around a modal, even in a narrow pane.
const MODAL_MIN_MARGIN: u16 = 2;
/// Below this width, the pane counts as "narrow" (the user mostly runs
/// banto in a tall, narrow pane): the modal fills nearly the whole width
/// instead of leaving a percentage-based margin.
const MODAL_NARROW_THRESHOLD: u16 = 90;
/// In a pane at or above [`MODAL_NARROW_THRESHOLD`], the modal uses this
/// percentage of the width, before the [`MODAL_MAX_WIDTH`] cap.
const MODAL_WIDE_WIDTH_PERCENT: u32 = 60;
/// A modal's width never exceeds this even in a very wide pane, so it still
/// gets a comfortable margin instead of stretching edge to edge.
const MODAL_MAX_WIDTH: u16 = 80;
const MODAL_MAX_HEIGHT: u16 = 20;

/// Center a modal box within `area`. Width: below [`MODAL_NARROW_THRESHOLD`]
/// the modal fills nearly the whole pane (just [`MODAL_MIN_MARGIN`] on each
/// side); at or above it, the modal uses [`MODAL_WIDE_WIDTH_PERCENT`] of the
/// width, capped at [`MODAL_MAX_WIDTH`] so a very wide pane still gets a
/// generous margin instead of an edge-to-edge dialog. Height uses the same
/// minimal-margin/capped-max shape as the narrow-width case, since the
/// user's typical pane is already tall.
pub fn modal_area(area: Rect) -> Rect {
    let width = if area.width < MODAL_NARROW_THRESHOLD {
        area.width.saturating_sub(MODAL_MIN_MARGIN * 2)
    } else {
        let wide_width = area.width as u32 * MODAL_WIDE_WIDTH_PERCENT / 100;
        wide_width.min(MODAL_MAX_WIDTH as u32) as u16
    }
    .max(1);
    let height = area
        .height
        .saturating_sub(MODAL_MIN_MARGIN * 2)
        .clamp(1, MODAL_MAX_HEIGHT);
    let x = area.x + (area.width.saturating_sub(width)) / 2;
    let y = area.y + (area.height.saturating_sub(height)) / 2;
    Rect::new(x, y, width, height)
}

/// The area [`render_modal`] should pass to [`Clear`] for a modal box that
/// itself occupies [`modal_area`]`(full_area)`: [`modal_area`]'s box widened
/// by one column on each side, clamped to `full_area`'s own bounds.
///
/// This is one column wider than the box on purpose. A background row's
/// full-width character (e.g. Japanese) can, by coincidence, have its glyph
/// cell sit one column to the *left* of the box while its blank
/// "continuation" cell (see `ratatui_core::buffer::Buffer::set_string`)
/// lands exactly on the box's own left border column. If that glyph cell is
/// left untouched by `Clear` (i.e. only [`modal_area`] is cleared) and
/// therefore unchanged from the previous frame, `ratatui`'s buffer-diffing
/// (`ratatui_core::buffer::diff`) treats it as an unmodified double-width
/// cell and — assuming the terminal's own rendering of it already covers
/// the next column — skips diffing that next column at all. Any different
/// content the border widget then writes into that "continuation" cell
/// (e.g. the box's own left border) is silently dropped rather than sent to
/// the backend, so the border never actually gets (re)drawn there
/// (dogfooding report; confirmed by inspecting the drawn `TestBackend`
/// buffer directly). Widening the cleared area by one column blanks that
/// glyph cell too, which makes it match the previous frame's already-blank
/// state and stops the diff from skipping the border's own cell.
pub fn modal_clear_area(full_area: Rect) -> Rect {
    widened_clear_area(modal_area(full_area), full_area)
}

/// `modal` widened by one column on each side and clamped to `full_area`: the
/// reason is [`modal_clear_area`]'s, and holds for any box drawn over the list.
fn widened_clear_area(modal: Rect, full_area: Rect) -> Rect {
    let x = modal.x.saturating_sub(1).max(full_area.x);
    let right = (modal.x + modal.width + 1).min(full_area.x + full_area.width);
    Rect::new(x, modal.y, right.saturating_sub(x), modal.height)
}

/// Inset `area` by one column on the left and right, leaving its vertical
/// extent untouched — modal content (input text, candidate lists, the
/// archive-confirm prompt) was rendered flush against the box's left/right
/// border with no breathing room (dogfooding report).
fn pad_horizontal(area: Rect) -> Rect {
    area.inner(Margin::new(1, 0))
}

/// Compute the slice of `s` to display in a `max_width`-column single-line
/// input box so the cursor (`cursor`, a char index into `s`) stays visible,
/// plus the cursor's on-screen column relative to that slice (which the
/// caller still needs to clamp to `max_width - 1`, same as any other
/// in-box column, since a cursor at the very end of a maxed-out field sits
/// one column past the last visible character). Used by every editable
/// text input (the search box, the cwd/group-name modal inputs), now that
/// the cursor can sit anywhere in the string rather than always at the end.
///
/// Never splits a full-width character (see [`truncate_to_width`]): a
/// character whose column span crosses the window's edge is left out
/// entirely rather than half-drawn. Reduces to showing the tail of the
/// string when the cursor is at or near the end (matching a normal
/// terminal input box scrolling as you type), and the head when the cursor
/// is at or near the start.
pub fn windowed_view(s: &str, cursor: usize, max_width: u16) -> (String, u16) {
    let max_width = max_width as usize;
    if max_width == 0 {
        return (String::new(), 0);
    }
    let cursor_byte = s
        .char_indices()
        .nth(cursor)
        .map(|(i, _)| i)
        .unwrap_or(s.len());
    let prefix_width = s[..cursor_byte].width();
    let total_width = s.width();
    if total_width <= max_width {
        return (s.to_string(), prefix_width as u16);
    }

    // Choose the window's start column so the cursor stays inside it,
    // clamped so the window never scrolls further right than the string's
    // own end (i.e. it shows the tail exactly, rather than trailing blank
    // space, once the cursor is near the end).
    let max_start = total_width - max_width;
    let start_col = prefix_width
        .saturating_sub(max_width.saturating_sub(1))
        .min(max_start);

    let mut visible = String::new();
    let mut col = 0usize;
    // Where the text shown begins: a column past `start_col` when that falls
    // inside a double-width character, which is then left out.
    let mut first_col = None;
    for c in s.chars() {
        let w = c.width().unwrap_or(0);
        if col >= start_col {
            if col + w > start_col + max_width {
                break;
            }
            first_col.get_or_insert(col);
            visible.push(c);
        }
        col += w;
    }
    let cursor_col = prefix_width.saturating_sub(first_col.unwrap_or(prefix_width)) as u16;
    (visible, cursor_col)
}

/// Render whichever modal is open as a centered overlay on top of the rest
/// of the UI: [`Clear`] blanks only the modal's own box (widened by one
/// column each side — see [`modal_clear_area`]), leaving the background list
/// visible in the margin around it — that's a modal's virtue, not a bug, and
/// worth keeping. A background row with a long full-width title (the common
/// case for this modal, since the archive/group-join prompts echo that very
/// session's own title) never actually overflows *into* the box: the box's
/// own content is always truncated to fit (see [`truncate_to_width`]), so
/// there is nothing to blank behind it — the one-column widen is solely to
/// neutralize a background full-width character straddling the border
/// itself (see [`modal_clear_area`]).
///
/// `close` is what closing the brigade would end *now*
/// ([`banto_core::engine::EmporiumState::close_reading`]); only
/// [`Modal::ConfirmCloseBrigade`] reads it. It is passed in rather than kept in
/// the modal because the dialog stays open while panes end and start, and what
/// it says must be what Enter would end at the moment it is read.
///
/// `now` is the moment the reading screen's ages are told as of
/// ([`Modal::Reading`]); no other modal reads it.
pub fn render_modal(
    frame: &mut Frame,
    modal: &Modal,
    full_area: Rect,
    close: Option<&CloseReading>,
    now: Instant,
) {
    // Its own box, larger than a dialog's: its text scrolls.
    if let Modal::Reading(state) = modal {
        frame.render_widget(
            Clear,
            widened_clear_area(reading_area(full_area), full_area),
        );
        render_reading_modal(frame, state, full_area, now);
        return;
    }
    let area = modal_area(full_area);
    frame.render_widget(Clear, modal_clear_area(full_area));
    match modal {
        Modal::NewSession(state) => render_new_session_modal(frame, state, area),
        Modal::ConfirmArchive { title, .. } => render_confirm_archive_modal(frame, title, area),
        Modal::GroupJoin(state) => render_group_join_modal(frame, state, area),
        Modal::GroupRename(state) => render_group_rename_modal(frame, state, area),
        Modal::ConfirmGroupDelete { name, .. } => {
            render_confirm_group_delete_modal(frame, name, area)
        }
        Modal::ConfirmDisband { name, .. } => render_confirm_disband_modal(frame, name, area),
        Modal::ConfirmCloseBrigade { name, .. } => {
            render_confirm_close_brigade_modal(frame, name, close, area)
        }
        Modal::ConfirmClosePlanner { name, .. } => {
            render_confirm_close_planner_modal(frame, name, area)
        }
        Modal::ConfirmKill {
            title, dismisses, ..
        } => render_confirm_kill_modal(frame, title, dismisses.as_deref(), area),
        Modal::WorkerAgentPicker(state) => render_worker_agent_picker_modal(frame, state, area),
        Modal::ConfirmCodexTrust => render_confirm_codex_trust_modal(frame, area),
        Modal::ConfirmDirectorReopen { name, .. } => {
            render_confirm_director_reopen_modal(frame, name, area)
        }
        // Drawn above, in its own box.
        Modal::Reading(_) => {}
    }
}

/// How a [`Tone`] is drawn. Not the waiting magenta, which means "wants the
/// operator" everywhere else, and a task state is not that.
fn tone_style(tone: Tone) -> Style {
    use banto_core::progress::TaskState;
    match tone {
        Tone::Plain => Style::default(),
        Tone::Heading => Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
        Tone::Dim => Style::default().fg(Color::DarkGray),
        Tone::Warn => Style::default().fg(Color::Red),
        Tone::Task(TaskState::Todo) => Style::default().fg(Color::Gray),
        Tone::Task(TaskState::Doing) => Style::default().fg(Color::Yellow),
        Tone::Task(TaskState::Blocked) => Style::default().fg(Color::Red),
        Tone::Task(TaskState::Done) => Style::default().fg(Color::Green),
        Tone::Task(TaskState::Dropped) => Style::default().fg(Color::DarkGray),
        // A Plan body's own marks. None of them is yellow, green, red or magenta,
        // which mean a state here, and none is the section titles' cyan: a body's
        // heading is told from them by its weight, not by being another colour of
        // the same kind of line.
        Tone::Code => Style::default().fg(Color::LightBlue),
        Tone::Strong => Style::default().add_modifier(Modifier::BOLD),
        Tone::BodyHeading(1) => Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
        Tone::BodyHeading(2) => Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::BOLD),
        Tone::BodyHeading(_) => Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::UNDERLINED),
        // A diff's own colours, the ones every diff is read in. Green and red are
        // states above, but a changed line is told from a task's state by its
        // `+`/`-` lead, which a task never has.
        Tone::Added => Style::default().fg(Color::Green),
        Tone::Removed => Style::default().fg(Color::Red),
    }
}

/// The F5 reading screen: the brigade's open decision and its Progress, read-only,
/// scrolled by the state's own offset (kept inside the text here too, since the
/// terminal may have shrunk since the key that set it).
fn render_reading_modal(frame: &mut Frame, state: &ReadingState, full_area: Rect, now: Instant) {
    let area = reading_area(full_area);
    let (width, height) = reading_text_size(full_area);
    let lines = reading_lines(state, now, width);
    let scroll = state.scroll().min(lines.len().saturating_sub(height));

    let mut hint = String::from(" \u{2191}\u{2193} scroll ");
    if state.decision_open() {
        hint.push_str(" Enter go to the Director ");
    }
    // The key is named only while it would do something: a hint for a key that
    // answers "nothing to approve" teaches the operator to press it for nothing.
    if state.approvable().is_some() {
        hint.push_str(" A approve the draft ");
    }
    // Named only when the config has a reviewer and a version is on screen to open.
    if state.review_offered() {
        hint.push_str(" o review in crit ");
    }
    hint.push_str(" Esc close ");
    let mut block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan))
        .title(format!(" {} \u{2014} reading ", state.name()))
        .title_bottom(hint);
    if lines.len() > height {
        let last = (scroll + height).min(lines.len());
        block = block.title_top(
            Line::from(format!(" {}-{} of {} ", scroll + 1, last, lines.len())).right_aligned(),
        );
    }
    let inner = pad_horizontal(block.inner(area));
    frame.render_widget(block, area);

    let visible: Vec<Line> = lines
        .iter()
        .skip(scroll)
        .take(height)
        .map(|line| {
            Line::from(
                line.spans
                    .iter()
                    .map(|(text, tone)| Span::styled(text.clone(), tone_style(*tone)))
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    frame.render_widget(Paragraph::new(visible), inner);
}

/// Render the `n` new-session dialog: a one-line cwd input (with a blinking
/// cursor, same convention as the search box), an inline validation error
/// when the last confirm attempt failed (see `App::modal_set_error`), and
/// a list to pick from instead of typing a full path: the directories Tab
/// found on disk for the last component, if it was asked, above the
/// substring-filtered cwds seen before. Tab fills in the highlighted row, or
/// with none highlighted completes the typed path from disk; when nothing is
/// highlighted Enter launches what was typed.
/// The title always names the agent it would launch (`NewSessionState::agent`
/// defaults to Claude; Shift-Tab changes it).
fn render_new_session_modal(frame: &mut Frame, state: &NewSessionState, area: Rect) {
    let hint = " Enter launch  Tab complete  Shift-Tab agent  Esc cancel ";
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan))
        .title(format!(
            " New Session \u{2014} cwd \u{2014} {} ",
            state.agent().label()
        ))
        .title_bottom(hint);
    let inner = pad_horizontal(block.inner(area));
    frame.render_widget(block, area);

    let [input_area, error_area, list_area] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(0),
    ])
    .areas(inner);

    let (visible_input, cursor_col) =
        windowed_view(state.input(), state.cursor(), input_area.width);
    frame.render_widget(Paragraph::new(visible_input.as_str()), input_area);
    if input_area.width > 0 {
        let cursor_x = (input_area.x + cursor_col).min(input_area.x + input_area.width - 1);
        frame.set_cursor_position(Position::new(cursor_x, input_area.y));
    }

    if let Some(error) = state.error() {
        frame.render_widget(
            Paragraph::new(truncate_to_width(error, error_area.width))
                .style(Style::default().fg(Color::Red)),
            error_area,
        );
    }

    let candidates = state.candidates();
    if candidates.is_empty() {
        frame.render_widget(
            Paragraph::new("No matching directories \u{2014} Enter uses the typed path.")
                .style(Style::default().fg(Color::DarkGray)),
            list_area,
        );
        return;
    }

    let items: Vec<ListItem> = candidates
        .iter()
        .map(|candidate| ListItem::new(truncate_to_width(candidate, list_area.width)))
        .collect();
    let list = List::new(items).highlight_style(Style::default().add_modifier(Modifier::REVERSED));
    let mut list_state = ListState::default();
    list_state.select(state.selected());
    frame.render_stateful_widget(list, list_area, &mut list_state);
}

/// The Worker picker's title and hint, by the operation it belongs to. The two
/// dialogs used to read the same, and the one that forms a brigade was taken for
/// the one that adds a Worker, so each names its own operation and the verb
/// Enter carries out.
fn worker_picker_words(purpose: WorkerPickerFor, agent: &str) -> (String, &'static str) {
    match purpose {
        WorkerPickerFor::FormBrigade => (
            format!(" New Brigade \u{2014} Workers \u{2014} {agent} "),
            " Enter form  Tab field  Shift-Tab agent  Esc cancel ",
        ),
        WorkerPickerFor::AddWorker => (
            format!(" Add Worker \u{2014} {agent} "),
            " Enter add  Tab field  Shift-Tab agent  Esc cancel ",
        ),
    }
}

/// Render the emporium's Worker picker (`[brigade] worker_agent = "select"`),
/// shown when a brigade is formed and when a Worker is added: a title naming the
/// operation and the currently selected product (same convention as the
/// new-session modal's own title), then two editable one-line fields, the model
/// and the reasoning effort, seeded from that product's configured defaults.
/// What is shown is what was written: a Codex family word such as `terra` stays
/// as typed here and is resolved to a slug only when the session is created.
/// No candidate list — a model name isn't drawn from a set of previously seen
/// values the way a cwd is. The field with the cursor has its label lit.
fn render_worker_agent_picker_modal(frame: &mut Frame, state: &WorkerAgentPickerState, area: Rect) {
    let (title, hint) = worker_picker_words(state.purpose(), state.agent().label());
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan))
        .title(title)
        .title_bottom(hint);
    let inner = pad_horizontal(block.inner(area));
    frame.render_widget(block, area);

    let [model_label, model_input, effort_label, effort_input] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(inner);

    let fields = [
        (
            WorkerPickerField::Model,
            "Model (blank passes no model flag):",
            state.model_input(),
            model_label,
            model_input,
        ),
        (
            WorkerPickerField::Effort,
            "Effort (blank passes no effort flag):",
            state.effort_input(),
            effort_label,
            effort_input,
        ),
    ];
    for (field, label, text, label_area, input_area) in fields {
        let active = state.field() == field;
        let style = if active {
            Style::default().add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::DarkGray)
        };
        frame.render_widget(Paragraph::new(label).style(style), label_area);
        if active {
            let (visible, cursor_col) = windowed_view(text, state.cursor(), input_area.width);
            frame.render_widget(Paragraph::new(visible.as_str()), input_area);
            if input_area.width > 0 {
                let cursor_x = (input_area.x + cursor_col).min(input_area.x + input_area.width - 1);
                frame.set_cursor_position(Position::new(cursor_x, input_area.y));
            }
        } else {
            let (visible, _) = windowed_view(text, 0, input_area.width);
            frame.render_widget(Paragraph::new(visible.as_str()), input_area);
        }
    }
}

/// Render the `d` archive confirm dialog: a one-line yes/no prompt naming
/// the session. Archiving only soft-hides it (`Store::archive_session`) —
/// the real jsonl file is never touched, and unarchiving isn't exposed in
/// the UI yet, so the prompt says as much to set expectations.
fn render_confirm_archive_modal(frame: &mut Frame, title: &str, area: Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Yellow))
        .title(" Archive Session \u{2014} confirm ")
        .title_bottom(" Enter archive  Esc cancel ");
    let inner = pad_horizontal(block.inner(area));
    frame.render_widget(block, area);

    let prompt = truncate_to_width(&format!("Archive \"{title}\"?"), inner.width);
    let lines = vec![
        Line::from(prompt),
        Line::from(Span::styled(
            "Hides it from the list; the session file itself is untouched.",
            Style::default().fg(Color::DarkGray),
        )),
    ];
    frame.render_widget(Paragraph::new(lines), inner);
}

/// Render the emporium's `B`-on-a-Director disband confirm dialog: a
/// one-line yes/no prompt naming the brigade's Director. A disband ends the
/// Workers' and the Goinkyo's processes and leaves the Director's pane open on
/// its own, so the prompt says so to set expectations.
fn render_confirm_disband_modal(frame: &mut Frame, name: &str, area: Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Yellow))
        .title(" Disband Brigade \u{2014} confirm ")
        .title_bottom(" Enter disband  Esc cancel ");
    let inner = pad_horizontal(block.inner(area));
    frame.render_widget(block, area);

    let prompt = truncate_to_width(
        &format!("Disband the brigade led by \"{name}\"?"),
        inner.width,
    );
    let lines = vec![
        Line::from(prompt),
        Line::from(Span::styled(
            "Workers and Goinkyo end; a Director that is open stays open on its own.",
            Style::default().fg(Color::DarkGray),
        )),
    ];
    frame.render_widget(Paragraph::new(lines), inner);
}

/// Render the emporium's close-a-brigade confirm dialog: how many sessions end,
/// which of them are not idle and why, and what is kept. A close still ends turns
/// in flight (the agent is hung up, and killed if it does not leave), so the
/// operator is told who would lose one, by the same
/// classification and wording as the quit question; and told that nothing is
/// deleted, since "close" next to "disband" must not read as the same
/// thing. With no reading (the caller had none) the count and the names are
/// left out rather than guessed.
fn render_confirm_close_brigade_modal(
    frame: &mut Frame,
    name: &str,
    reading: Option<&CloseReading>,
    area: Rect,
) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Yellow))
        .title(" Close Brigade \u{2014} confirm ")
        .title_bottom(" Enter close  Esc cancel ");
    let inner = pad_horizontal(block.inner(area));
    frame.render_widget(block, area);

    let prompt = truncate_to_width(&format!("Close the brigade \"{name}\"?"), inner.width);
    let mut lines = vec![Line::from(prompt)];
    if let Some(reading) = reading {
        lines.push(Line::from(match reading.ending {
            0 => "Nothing of it is running any more.".to_string(),
            1 => "Ends its 1 open session now.".to_string(),
            n => format!("Ends its {n} open sessions now."),
        }));
        if !reading.not_idle.is_empty() {
            lines.push(Line::from(Span::styled(
                format!("Not idle: {}.", reading.not_idle.join(", ")),
                Style::default().fg(Color::Yellow),
            )));
        }
        if !reading.background.is_empty() {
            lines.push(Line::from(Span::styled(
                format!(
                    "Running a background command: {}.",
                    reading.background.join(", ")
                ),
                Style::default().fg(Color::Yellow),
            )));
        }
    }
    lines.push(Line::from(Span::styled(
        "The brigade, its members, sessions and mail are kept. \
         Enter on its Director's row opens it again.",
        Style::default().fg(Color::DarkGray),
    )));
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);
}

/// Render the close-the-Plan dialog. It names what leaves and what is kept, as the
/// dismissal dialog does for a Worker, because the Planner's own tile is the one
/// place the operator can end a Plan from.
fn render_confirm_close_planner_modal(frame: &mut Frame, name: &str, area: Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Yellow))
        .title(" Close the Plan \u{2014} confirm ")
        .title_bottom(" Enter close  Esc cancel ");
    let inner = pad_horizontal(block.inner(area));
    frame.render_widget(block, area);

    let prompt = truncate_to_width(
        &format!("Close the open Plan of the brigade \"{name}\"?"),
        inner.width,
    );
    let lines = vec![
        Line::from(prompt),
        Line::from(Span::styled(
            "The Planner ends with it and its session is archived. The Plan is written out \
             to a file and the Director is told. Nothing can be written to it afterwards.",
            Style::default().fg(Color::DarkGray),
        )),
    ];
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);
}

/// Render the emporium's Codex-hook-trust confirm dialog — shown instead of
/// forming a brigade whose Director or resolved Worker product is Codex, when banto's
/// `SessionStart` hook doesn't look trusted yet. Static text throughout: the
/// modal carries no data of its own (see `Modal::ConfirmCodexTrust`'s doc).
fn render_confirm_codex_trust_modal(frame: &mut Frame, area: Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Yellow))
        .title(" Codex Hook Trust \u{2014} confirm ")
        .title_bottom(" Enter open pane  Esc cancel ");
    let inner = pad_horizontal(block.inner(area));
    frame.render_widget(block, area);

    let lines = vec![
        Line::from("Open a pane to review and trust Codex's SessionStart hook now?"),
        Line::from(Span::styled(
            "Without it, a Codex brigade member starts unbriefed, without saying so.",
            Style::default().fg(Color::DarkGray),
        )),
        Line::from(Span::styled(
            "This brigade won't form yet either way — press B again once you're done.",
            Style::default().fg(Color::DarkGray),
        )),
    ];
    frame.render_widget(Paragraph::new(lines), inner);
}

/// Render the emporium's Director-reopen confirm dialog — shown instead of
/// forming a brigade when the session about to become Director already has
/// a pane open (brigade wiring only ever travels through a launch's own
/// argv, so an already-running pane can't carry it).
fn render_confirm_director_reopen_modal(frame: &mut Frame, name: &str, area: Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Yellow))
        .title(" Reopen Director \u{2014} confirm ")
        .title_bottom(" Enter reopen  Esc cancel ");
    let inner = pad_horizontal(block.inner(area));
    frame.render_widget(block, area);

    let prompt = truncate_to_width(
        &format!("\"{name}\" is already open — close and reopen it to form the brigade?"),
        inner.width,
    );
    let lines = vec![
        Line::from(prompt),
        Line::from(Span::styled(
            "Any work in progress in that pane is lost — reopening is the only way to \
             give it banto's brigade tools.",
            Style::default().fg(Color::DarkGray),
        )),
        Line::from(Span::styled(
            "Esc cancels — nothing forms and the pane stays as it is.",
            Style::default().fg(Color::DarkGray),
        )),
    ];
    frame.render_widget(Paragraph::new(lines), inner);
}

/// Render the emporium's prefix-`x` confirm dialog. For a brigade member other
/// than the Director (`dismisses: Some(who)`) confirming dismisses it, and the
/// dialog says exactly that — who, that it leaves the brigade for good, and that
/// its session itself is not deleted. A solo pane (`dismisses: None`) keeps the
/// plain end prompt: ending the process is all it does. (A Director's pane has
/// a dialog of its own, [`render_confirm_close_brigade_modal`].)
fn render_confirm_kill_modal(frame: &mut Frame, title: &str, dismisses: Option<&str>, area: Rect) {
    let Some(who) = dismisses else {
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::Yellow))
            .title(" End Session \u{2014} confirm ")
            .title_bottom(" Enter end  Esc cancel ");
        let inner = pad_horizontal(block.inner(area));
        frame.render_widget(block, area);

        let prompt = truncate_to_width(&format!("End \"{title}\"?"), inner.width);
        let lines = vec![
            Line::from(prompt),
            Line::from(Span::styled(
                "Closes its terminal and ends the process. The session itself is untouched.",
                Style::default().fg(Color::DarkGray),
            )),
        ];
        frame.render_widget(Paragraph::new(lines), inner);
        return;
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Yellow))
        .title(" Dismiss from the brigade \u{2014} confirm ")
        .title_bottom(" Enter dismiss  Esc cancel ");
    let inner = pad_horizontal(block.inner(area));
    frame.render_widget(block, area);

    let prompt = truncate_to_width(&format!("Dismiss {who} from the brigade?"), inner.width);
    let lines = vec![
        Line::from(prompt),
        Line::from(Span::styled(
            "It leaves for good \u{2014} membership, read cursor and the mail \
             addressed to it. Its session is not deleted: it can still be \
             resumed on its own.",
            Style::default().fg(Color::DarkGray),
        )),
    ];
    frame.render_widget(
        Paragraph::new(lines).wrap(ratatui::widgets::Wrap { trim: true }),
        inner,
    );
}

/// Render the `g` group-join dialog: a one-line new-group-name input (same
/// input/cursor convention as the search box and the new-session modal)
/// above a row that creates the typed name, when no group has exactly that name,
/// and a substring-filtered list of existing groups to pick from instead.
/// Ctrl+R/Ctrl+X (rename/delete the highlighted group — `App::open_group_
/// rename_modal`/`open_confirm_group_delete_modal`) are named in the bottom
/// hint even though they only do something on an existing-group row: a chord
/// nobody knows exists is a chord nobody uses.
fn render_group_join_modal(frame: &mut Frame, state: &GroupJoinState, area: Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Magenta))
        .title(" Join Group ")
        .title_bottom(" Enter join/create  Ctrl+R rename  Ctrl+X delete  Esc cancel ");
    let inner = pad_horizontal(block.inner(area));
    frame.render_widget(block, area);

    let [hint_area, input_area, list_area] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(0),
    ])
    .areas(inner);

    frame.render_widget(
        Paragraph::new(truncate_to_width(
            "Type a new group name, or pick an existing one below:",
            hint_area.width,
        ))
        .style(Style::default().fg(Color::DarkGray)),
        hint_area,
    );

    let (visible_input, cursor_col) =
        windowed_view(state.input(), state.cursor(), input_area.width);
    frame.render_widget(Paragraph::new(visible_input.as_str()), input_area);
    if input_area.width > 0 {
        let cursor_x = (input_area.x + cursor_col).min(input_area.x + input_area.width - 1);
        frame.set_cursor_position(Position::new(cursor_x, input_area.y));
    }

    let rows = state.rows();
    if rows.is_empty() {
        frame.render_widget(
            Paragraph::new("No groups yet \u{2014} type a name to create one.")
                .style(Style::default().fg(Color::DarkGray)),
            list_area,
        );
        return;
    }

    let items: Vec<ListItem> = rows
        .iter()
        .map(|row| match row {
            GroupJoinRowView::Group(name) => {
                ListItem::new(truncate_to_width(name, list_area.width))
            }
            GroupJoinRowView::Leave => {
                ListItem::new(truncate_to_width(LEAVE_GROUP_LABEL, list_area.width))
            }
            // Drawn so that it cannot be taken for a group, whatever the group
            // is called: the action first, in its own colour.
            GroupJoinRowView::Create(name) => ListItem::new(truncate_to_width(
                &format!("+ new group \"{name}\""),
                list_area.width,
            ))
            .style(Style::default().fg(Color::Green)),
        })
        .collect();
    let list = List::new(items).highlight_style(Style::default().add_modifier(Modifier::REVERSED));
    let mut list_state = ListState::default();
    list_state.select(state.selected());
    frame.render_stateful_widget(list, list_area, &mut list_state);
}

/// Render the group-rename sub-modal (Ctrl+R from the `g` dialog): the old
/// name as a label, a one-line free-text input for the new one (same
/// input/cursor convention as [`render_group_join_modal`]'s own).
fn render_group_rename_modal(frame: &mut Frame, state: &GroupRenameState, area: Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Magenta))
        .title(" Rename Group ")
        .title_bottom(" Enter rename  Esc cancel ");
    let inner = pad_horizontal(block.inner(area));
    frame.render_widget(block, area);

    let [hint_area, input_area] =
        Layout::vertical([Constraint::Length(1), Constraint::Length(1)]).areas(inner);

    frame.render_widget(
        Paragraph::new(truncate_to_width(
            &format!("rename \"{}\" ->", state.old_name()),
            hint_area.width,
        ))
        .style(Style::default().fg(Color::DarkGray)),
        hint_area,
    );

    let (visible_input, cursor_col) =
        windowed_view(state.input(), state.cursor(), input_area.width);
    frame.render_widget(Paragraph::new(visible_input.as_str()), input_area);
    if input_area.width > 0 {
        let cursor_x = (input_area.x + cursor_col).min(input_area.x + input_area.width - 1);
        frame.set_cursor_position(Position::new(cursor_x, input_area.y));
    }
}

/// Render the group delete-confirm sub-modal (Ctrl+X from the `g` dialog):
/// a one-line yes/no prompt plus the consequence — `Store::delete_group`
/// only removes membership rows, so the sessions that were in the group
/// keep existing, just ungrouped.
fn render_confirm_group_delete_modal(frame: &mut Frame, name: &str, area: Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Yellow))
        .title(" Delete Group \u{2014} confirm ")
        .title_bottom(" Enter delete  Esc cancel ");
    let inner = pad_horizontal(block.inner(area));
    frame.render_widget(block, area);

    let prompt = truncate_to_width(&format!("Delete group \"{name}\"?"), inner.width);
    let lines = vec![
        Line::from(prompt),
        Line::from(Span::styled(
            "Its members return to Ungrouped; the sessions themselves aren't deleted.",
            Style::default().fg(Color::DarkGray),
        )),
    ];
    frame.render_widget(Paragraph::new(lines), inner);
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    /// The one clock read the tests need: time is an argument everywhere else
    /// (`docs/DISCIPLINE.md` section 3), and these only need some instant to pass in.
    #[allow(clippy::disallowed_methods)]
    fn now() -> Instant {
        Instant::now()
    }

    use banto_core::app::App;
    use banto_core::model::AgentKind;
    use banto_core::reading::ReadingTrigger;

    use super::*;

    #[test]
    fn modal_area_shrinks_margin_in_a_narrow_pane_scales_by_percentage_in_a_mid_one_and_caps_in_a_wide_one()
     {
        // Narrow: minimal margin, modal fills almost the whole width.
        let narrow = modal_area(Rect::new(0, 0, 30, 20));
        assert_eq!(narrow.width, 26); // 30 - 2*MODAL_MIN_MARGIN
        assert_eq!(narrow.x, 2);

        // Mid: at/above the narrow threshold but under the cap, the modal
        // uses MODAL_WIDE_WIDTH_PERCENT of the width.
        let mid = modal_area(Rect::new(0, 0, 100, 30));
        assert_eq!(mid.width, 60); // 100 * 60 / 100
        assert_eq!(mid.x, 20); // centered: (100 - 60) / 2

        // Wide: capped at MODAL_MAX_WIDTH, leaving a large margin.
        let wide = modal_area(Rect::new(0, 0, 200, 50));
        assert_eq!(wide.width, 80); // MODAL_MAX_WIDTH
        assert_eq!(wide.x, 60); // centered: (200 - 80) / 2
    }

    #[test]
    fn modal_clear_area_widens_the_modal_box_by_one_column_on_each_side() {
        let full = Rect::new(0, 0, 40, 15);
        let modal = modal_area(full);

        let clear = modal_clear_area(full);

        assert_eq!(clear.x, modal.x - 1);
        assert_eq!(clear.width, modal.width + 2);
        assert_eq!(clear.y, modal.y);
        assert_eq!(clear.height, modal.height);
    }

    #[test]
    fn modal_clear_area_clamps_at_the_frame_edges_in_a_maximally_narrow_pane() {
        // A pane so narrow that modal_area is flush against x=0 (its own
        // saturating-sub clamp already kicks in); the widened clear area
        // must not underflow past the frame's own left edge, nor extend
        // past its right edge.
        let full = Rect::new(0, 0, 1, 10);
        assert_eq!(modal_area(full).x, 0);

        let clear = modal_clear_area(full);

        assert!(clear.x >= full.x);
        assert!(clear.x + clear.width <= full.x + full.width);
    }

    #[test]
    fn a_long_title_in_the_archive_modal_is_truncated_with_an_ellipsis() {
        let long_title = "あ".repeat(60);
        let area = Rect::new(2, 2, 20, 6);
        let mut terminal = Terminal::new(TestBackend::new(40, 15)).unwrap();
        terminal
            .draw(|frame| render_confirm_archive_modal(frame, &long_title, area))
            .unwrap();
        let buf = terminal.backend().buffer();

        let title_row = area.y + 1;
        let right_border_x = area.x + area.width - 1;
        assert_eq!(
            buf.cell((right_border_x, title_row)).unwrap().symbol(),
            "\u{2502}",
            "the block's own right border must survive"
        );
        assert_eq!(
            buf.cell((right_border_x - 1, title_row)).unwrap().symbol(),
            " ",
            "the 1-column right padding must stay blank"
        );
        let row_text: String = (area.x..=right_border_x)
            .map(|x| buf.cell((x, title_row)).unwrap().symbol().to_string())
            .collect();
        assert!(
            row_text.contains('\u{2026}'),
            "long content should end in a visible ellipsis, not a silent cutoff:\n{row_text}"
        );
    }

    /// Flatten a rendered buffer into one string, row breaks included, for
    /// content assertions.
    fn buffer_text(buf: &ratatui::buffer::Buffer) -> String {
        let mut text = String::new();
        for y in 0..buf.area.height {
            for x in 0..buf.area.width {
                if let Some(cell) = buf.cell((x, y)) {
                    text.push_str(cell.symbol());
                }
            }
            text.push('\n');
        }
        text
    }

    #[test]
    fn member_kill_modal_says_who_is_dismissed_and_what_that_means() {
        let area = Rect::new(2, 2, 60, 10);
        let mut terminal = Terminal::new(TestBackend::new(70, 15)).unwrap();
        terminal
            .draw(|frame| render_confirm_kill_modal(frame, "worker-1", Some("\"impl\""), area))
            .unwrap();
        let text = buffer_text(terminal.backend().buffer());

        assert!(
            text.contains("Dismiss \"impl\" from the brigade?"),
            "missing who:\n{text}"
        );
        for part in [
            "for good",
            "membership",
            "read cursor",
            "mail",
            "not deleted",
            "resumed",
        ] {
            assert!(text.contains(part), "missing {part:?}:\n{text}");
        }
        assert!(text.contains("Enter dismiss"), "missing the hint:\n{text}");
        assert!(text.contains("Esc cancel"), "missing the hint:\n{text}");
        assert!(
            !text.contains("Close pane"),
            "there is no close-only choice any more:\n{text}"
        );
    }

    #[test]
    fn director_or_solo_kill_modal_is_the_plain_end_prompt() {
        let area = Rect::new(2, 2, 50, 10);
        let mut terminal = Terminal::new(TestBackend::new(60, 15)).unwrap();
        terminal
            .draw(|frame| render_confirm_kill_modal(frame, "sess-1", None, area))
            .unwrap();
        let text = buffer_text(terminal.backend().buffer());

        assert!(
            text.contains("End \"sess-1\"?"),
            "missing plain prompt:\n{text}"
        );
        assert!(text.contains("Enter end"), "missing the hint:\n{text}");
        assert!(
            !text.contains("Dismiss"),
            "a Director/solo pane must not offer to dismiss:\n{text}"
        );
    }

    fn reading_text(
        state: &ReadingState,
        width: u16,
        height: u16,
        now: Instant,
    ) -> (String, ratatui::buffer::Buffer) {
        let modal = Modal::Reading(state.clone());
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| render_modal(frame, &modal, frame.area(), None, now))
            .unwrap();
        let buffer = terminal.backend().buffer().clone();
        (buffer_text(&buffer), buffer)
    }

    fn open_reading(question: Option<&str>, tasks: usize, read_at: Instant) -> ReadingState {
        use banto_core::progress::{
            BrigadeReading, DecisionReading, Progress, ProgressReading, ProgressTask, TaskState,
        };
        let mut state = ReadingState::new(1, "\"Alpha\"".to_string(), ReadingTrigger::default());
        state.set_loaded(
            BrigadeReading {
                plan: None,
                decision: Some(DecisionReading {
                    seq: 1,
                    question: question.map(str::to_string),
                    age_ms: Some(0),
                }),
                progress: Some(ProgressReading {
                    progress: Progress {
                        stage: "migrating".to_string(),
                        tasks: (0..tasks)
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
            read_at,
        );
        state
    }

    #[test]
    fn the_reading_screen_shows_the_question_the_progress_and_its_keys() {
        let t = now();
        let state = open_reading(Some("Ship the migration today?"), 2, t);
        let (text, _) = reading_text(&state, 100, 30, t);
        for expected in [
            "\"Alpha\"",
            "Ship the migration today?",
            "migrating",
            "t0",
            "note 1",
            "Enter go to the Director",
            "Esc close",
        ] {
            assert!(text.contains(expected), "missing {expected:?}:\n{text}");
        }
        // No decision open: Enter is not offered, because it does nothing.
        let mut idle = open_reading(None, 1, t);
        idle.set_loaded(
            banto_core::progress::BrigadeReading {
                plan: None,
                decision: None,
                progress: None,
            },
            t,
        );
        let (text, _) = reading_text(&idle, 100, 30, t);
        assert!(!text.contains("Enter go to"), "{text}");
        assert!(text.contains("Esc close"), "{text}");
    }

    #[test]
    fn reading_screen_draws_the_changes_of_a_draft_in_red_and_green() {
        use banto_core::plan::{Plan, PlanReading, PlanState, PlanVersion, PlanView, VersionKind};
        let t = now();
        let version = |version, kind, body: &str| PlanVersion {
            version,
            body: body.to_string(),
            summary: format!("summary {version}"),
            kind,
            created_at_ms: 0,
            approved_at_ms: None,
            approval: None,
        };
        let mut state = open_reading(None, 1, t);
        state.set_loaded(
            banto_core::progress::BrigadeReading {
                decision: None,
                progress: None,
                plan: Some(Box::new(PlanReading {
                    view: PlanView {
                        plan: Plan {
                            number: 1,
                            title: "A plan".into(),
                            request: "r".into(),
                            state: PlanState::Approved,
                            result: None,
                            closed_by: None,
                            opened_at_ms: 0,
                            closed_at_ms: None,
                        },
                        in_force: Some(version(1, VersionKind::OperatorApproved, "same\nwas\n")),
                        pending: Some(version(2, VersionKind::Draft, "same\nnow\n")),
                        release_history: None,
                    },
                    read_at_ms: 0,
                })),
            },
            t,
        );
        let (text, buffer) = reading_text(&state, 100, 40, t);
        for expected in ["Changes from version 1 in force:", "- was", "+ now"] {
            assert!(text.contains(expected), "missing {expected:?}:\n{text}");
        }
        let colour_of = |needle: &str| {
            let area = buffer.area;
            (area.top()..area.bottom())
                .find_map(|y| {
                    let row: String = (area.left()..area.right())
                        .map(|x| buffer[(x, y)].symbol().to_string())
                        .collect();
                    let at = row.find(needle)?;
                    let column = area.left() + u16::try_from(row[..at].chars().count()).ok()?;
                    Some(buffer[(column, y)].fg)
                })
                .unwrap_or_else(|| panic!("{needle}:\n{text}"))
        };
        assert_eq!(colour_of("- was"), Color::Red);
        assert_eq!(colour_of("+ now"), Color::Green);
    }

    #[test]
    fn reading_screen_lists_releases_after_key_approval() {
        use banto_core::plan::{
            Plan, PlanReading, PlanState, PlanVersion, PlanView, ReleaseHistory, ReleaseSummary,
            VersionKind,
        };
        let t = now();
        let mut state = open_reading(None, 1, t);
        state.set_loaded(
            banto_core::progress::BrigadeReading {
                decision: None,
                progress: None,
                plan: Some(Box::new(PlanReading {
                    view: PlanView {
                        plan: Plan {
                            number: 1,
                            title: "A plan".into(),
                            request: "r".into(),
                            state: PlanState::Approved,
                            result: None,
                            closed_by: None,
                            opened_at_ms: 0,
                            closed_at_ms: None,
                        },
                        in_force: Some(PlanVersion {
                            version: 3,
                            body: "the current plan".into(),
                            summary: "third".into(),
                            kind: VersionKind::PlannerReleased,
                            created_at_ms: 0,
                            approved_at_ms: None,
                            approval: None,
                        }),
                        pending: None,
                        release_history: Some(ReleaseHistory {
                            approved_version: 1,
                            releases: vec![
                                ReleaseSummary {
                                    version: 2,
                                    summary: "change two".into(),
                                },
                                ReleaseSummary {
                                    version: 3,
                                    summary: "change three".into(),
                                },
                            ],
                        }),
                    },
                    read_at_ms: 0,
                })),
            },
            t,
        );
        let (text, _) = reading_text(&state, 100, 30, t);
        for expected in [
            "Released by the Planner since you approved version 1:",
            "v2 — change two",
            "v3 — change three",
            "the current plan",
        ] {
            assert!(text.contains(expected), "missing {expected:?}:\n{text}");
        }
    }

    #[test]
    fn the_approval_key_is_named_only_while_there_is_a_draft_to_approve() {
        use banto_core::plan::{Plan, PlanReading, PlanState, PlanVersion, PlanView, VersionKind};
        let t = now();
        let plan_with = |pending: bool| PlanReading {
            view: PlanView {
                release_history: None,
                plan: Plan {
                    number: 1,
                    title: "A plan".to_string(),
                    request: "r".to_string(),
                    state: PlanState::Drafting,
                    result: None,
                    closed_by: None,
                    opened_at_ms: 0,
                    closed_at_ms: None,
                },
                in_force: None,
                pending: pending.then(|| PlanVersion {
                    version: 1,
                    body: "the draft body".to_string(),
                    summary: "s".to_string(),
                    kind: VersionKind::Draft,
                    created_at_ms: 0,
                    approved_at_ms: None,
                    approval: None,
                }),
            },
            read_at_ms: 0,
        };
        for (pending, hinted) in [(true, true), (false, false)] {
            let mut state = open_reading(None, 1, t);
            state.set_loaded(
                banto_core::progress::BrigadeReading {
                    decision: None,
                    progress: None,
                    plan: Some(Box::new(plan_with(pending))),
                },
                t,
            );
            let (text, _) = reading_text(&state, 100, 30, t);
            assert_eq!(text.contains("A approve the draft"), hinted, "{text}");
            assert!(text.contains("Esc close"), "{text}");
        }
        let (text, _) = reading_text(&open_reading(None, 1, t), 100, 30, t);
        assert!(!text.contains("A approve"), "{text}");
    }

    #[test]
    fn the_reviewer_key_is_named_only_with_a_reviewer_and_a_version_on_screen() {
        use banto_core::crit::CritView;
        use banto_core::plan::{Plan, PlanReading, PlanState, PlanVersion, PlanView, VersionKind};
        let t = now();
        let reading = |with_version: bool| PlanReading {
            view: PlanView {
                release_history: None,
                plan: Plan {
                    number: 1,
                    title: "A plan".to_string(),
                    request: "r".to_string(),
                    state: PlanState::Drafting,
                    result: None,
                    closed_by: None,
                    opened_at_ms: 0,
                    closed_at_ms: None,
                },
                in_force: None,
                pending: with_version.then(|| PlanVersion {
                    version: 1,
                    body: "the draft body".to_string(),
                    summary: "s".to_string(),
                    kind: VersionKind::Draft,
                    created_at_ms: 0,
                    approved_at_ms: None,
                    approval: None,
                }),
            },
            read_at_ms: 0,
        };
        for (configured, with_version, hinted) in [
            (true, true, true),
            (false, true, false),
            (true, false, false),
        ] {
            let mut state = open_reading(None, 1, t);
            state.set_loaded(
                banto_core::progress::BrigadeReading {
                    decision: None,
                    progress: None,
                    plan: Some(Box::new(reading(with_version))),
                },
                t,
            );
            state.set_crit(CritView {
                configured,
                ..CritView::default()
            });
            let (text, _) = reading_text(&state, 100, 30, t);
            assert_eq!(text.contains("o review in crit"), hinted, "{text}");
        }
    }

    #[test]
    fn a_long_reading_scrolls_and_says_which_lines_it_shows() {
        let t = now();
        let mut state = open_reading(Some("q?"), 40, t);
        let (top, _) = reading_text(&state, 100, 16, t);
        assert!(top.contains("t0") && !top.contains("t39"), "{top}");
        assert!(top.contains(" 1-"), "{top}");
        // A scroll past the end is drawn at the end, not blank.
        state.set_scroll(10_000);
        let (end, _) = reading_text(&state, 100, 16, t);
        assert!(end.contains("t39") && !end.contains("t0 "), "{end}");
    }

    #[test]
    fn the_reading_screen_keeps_its_margin_and_survives_a_tiny_terminal() {
        let t = now();
        let state = open_reading(Some("q?"), 1, t);
        let (_, buffer) = reading_text(&state, 100, 30, t);
        // The corner is outside its box.
        assert_eq!(buffer.cell((0, 0)).unwrap().symbol(), " ");
        for (w, h) in [(1, 1), (5, 3), (12, 4)] {
            reading_text(&state, w, h, t);
        }
    }

    fn close_dialog_text(reading: Option<&CloseReading>) -> String {
        let modal = Modal::ConfirmCloseBrigade {
            brigade_id: 1,
            name: "Alpha".to_string(),
        };
        let mut terminal = Terminal::new(TestBackend::new(70, 16)).unwrap();
        terminal
            .draw(|frame| render_modal(frame, &modal, frame.area(), reading, now()))
            .unwrap();
        buffer_text(terminal.backend().buffer())
    }

    #[test]
    fn the_close_dialog_says_how_many_end_who_is_not_idle_and_that_nothing_is_deleted() {
        let reading = CloseReading {
            ending: 4,
            not_idle: vec!["worker-1 (busy)".to_string(), "dir (input)".to_string()],
            background: vec!["worker-2".to_string()],
        };
        let text = close_dialog_text(Some(&reading));
        for expected in [
            "Close the brigade \"Alpha\"?",
            "Ends its 4 open sessions now.",
            "Not idle: worker-1 (busy), dir (input).",
            "worker-2",
            "are kept",
            "opens it again",
            "Enter close",
            "Esc cancel",
        ] {
            assert!(
                text.contains(expected),
                "missing {expected:?}:
{text}"
            );
        }
    }

    #[test]
    fn the_close_dialog_leaves_out_what_it_has_no_reading_of_and_says_when_nothing_is_left() {
        let idle = close_dialog_text(Some(&CloseReading {
            ending: 1,
            ..CloseReading::default()
        }));
        assert!(idle.contains("Ends its 1 open session now."), "{idle}");
        assert!(!idle.contains("Not idle"), "{idle}");

        let gone = close_dialog_text(Some(&CloseReading::default()));
        assert!(
            gone.contains("Nothing of it is running any more."),
            "{gone}"
        );

        let unread = close_dialog_text(None);
        assert!(unread.contains("Close the brigade"), "{unread}");
        assert!(!unread.contains("Ends its"), "{unread}");
    }

    #[test]
    fn render_modal_neutralizes_a_background_full_width_char_straddling_the_left_border() {
        let modal = Modal::ConfirmArchive {
            session_id: "a".to_string(),
            title: "Alpha".to_string(),
        };
        let mut terminal = Terminal::new(TestBackend::new(40, 15)).unwrap();
        terminal
            .draw(|frame| {
                let area = frame.area();
                // Simulate a background full-width character whose glyph
                // cell sits exactly 1 column left of the modal's own left
                // border (x=2, see
                // `modal_area_shrinks_margin_in_a_narrow_pane_...`), with its
                // blank "continuation" cell (see
                // `ratatui_core::buffer::Buffer::set_string`) landing
                // exactly on the border column — the scenario that used to
                // leave a dangling half-glyph once the border overwrote
                // only the continuation cell.
                frame.render_widget(Span::raw("あ"), Rect::new(1, 5, 2, 1));
                render_modal(frame, &modal, area, None, now());
            })
            .unwrap();
        let buf = terminal.backend().buffer();

        // The border survived intact...
        assert_eq!(buf.cell((2, 5)).unwrap().symbol(), "\u{2502}");
        // ...and the dangling glyph was neutralized (blanked) instead of
        // being left half-erased.
        assert_eq!(buf.cell((1, 5)).unwrap().symbol(), " ");
    }

    #[test]
    fn render_modal_neutralizes_a_background_full_width_char_straddling_the_right_border() {
        let modal = Modal::ConfirmArchive {
            session_id: "a".to_string(),
            title: "Alpha".to_string(),
        };
        let mut terminal = Terminal::new(TestBackend::new(40, 15)).unwrap();
        terminal
            .draw(|frame| {
                let area = frame.area();
                // Mirror of the left-border case: glyph at column 38, just
                // past the box's own right border at column 37 (see
                // `modal_area_shrinks_margin_in_a_narrow_pane_...`:
                // width 36 starting at x=2 ends at column 37).
                frame.render_widget(Span::raw("あ"), Rect::new(38, 5, 2, 1));
                render_modal(frame, &modal, area, None, now());
            })
            .unwrap();
        let buf = terminal.backend().buffer();

        // The right border survived intact...
        assert_eq!(buf.cell((37, 5)).unwrap().symbol(), "\u{2502}");
        // ...and the adjacent glyph was neutralized rather than left
        // dangling at the very edge of the frame.
        assert_eq!(buf.cell((38, 5)).unwrap().symbol(), " ");
    }

    #[test]
    fn new_session_modal_title_names_the_current_agent() {
        let mut app = App::new(Vec::new());
        app.open_new_session_modal();
        let Some(Modal::NewSession(state)) = app.modal() else {
            panic!("expected an open new-session modal");
        };

        let area = Rect::new(2, 2, 50, 10);
        let mut terminal = Terminal::new(TestBackend::new(60, 15)).unwrap();
        terminal
            .draw(|frame| render_new_session_modal(frame, state, area))
            .unwrap();
        let text = buffer_text(terminal.backend().buffer());

        assert!(
            text.contains("Claude"),
            "expected the default agent named in the title:\n{text}"
        );
    }

    #[test]
    fn new_session_modal_lists_what_tab_found_and_scrolls_to_the_highlight() {
        use std::path::Path;

        let mut app = App::new(Vec::new());
        app.open_new_session_modal();
        for c in "/work/".chars() {
            app.modal_push_char(c);
        }
        let dir = app
            .modal_complete_candidate()
            .expect("Tab asks for a listing");
        let names: Vec<String> = (0..30).map(|i| format!("dir{i:02}")).collect();
        app.modal_new_session_dirs_listed(Path::new(&dir), names);

        let area = Rect::new(0, 0, 40, 8);
        let draw = |app: &App| {
            let Some(Modal::NewSession(state)) = app.modal() else {
                panic!("expected an open new-session modal");
            };
            let mut terminal = Terminal::new(TestBackend::new(40, 8)).unwrap();
            terminal
                .draw(|frame| render_new_session_modal(frame, state, area))
                .unwrap();
            let buffer = terminal.backend().buffer().clone();
            let reversed = buffer
                .content()
                .iter()
                .filter(|cell| cell.modifier.contains(Modifier::REVERSED))
                .count();
            (buffer_text(&buffer), reversed)
        };

        // Rows Tab brought up are shown, and none of them is highlighted.
        let (text, reversed) = draw(&app);
        assert!(text.contains("/work/dir00"), "{text}");
        assert!(!text.contains("/work/dir29"), "{text}");
        assert_eq!(reversed, 0, "nothing is highlighted until Down:\n{text}");

        // Walking down to the last row scrolls the list to it.
        for _ in 0..30 {
            app.modal_select_next();
        }
        let (text, reversed) = draw(&app);
        assert!(text.contains("/work/dir29"), "{text}");
        assert!(reversed > 0, "{text}");
    }

    fn picker_defaults() -> banto_core::app::WorkerDefaults {
        banto_core::app::WorkerDefaults {
            claude_model: "sonnet".to_string(),
            claude_effort: "high".to_string(),
            codex_model: "terra".to_string(),
            codex_effort: "high".to_string(),
            agy_model: String::new(),
            agy_effort: String::new(),
        }
    }

    /// The picker as drawn, one line of text per row with the trailing blanks
    /// and the border columns kept, in a 60x8 box.
    fn drawn_picker(purpose: WorkerPickerFor, agent: AgentKind) -> String {
        let mut app = App::new(Vec::new());
        app.open_worker_agent_modal(purpose, agent, picker_defaults());
        let Some(Modal::WorkerAgentPicker(state)) = app.modal() else {
            panic!("expected an open worker picker");
        };
        let mut terminal = Terminal::new(TestBackend::new(60, 8)).unwrap();
        terminal
            .draw(|frame| render_worker_agent_picker_modal(frame, state, Rect::new(0, 0, 60, 8)))
            .unwrap();
        buffer_text(terminal.backend().buffer())
            .lines()
            .take(8)
            .map(|line| line.trim_end().to_string())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn the_picker_for_forming_a_brigade_says_so_and_shows_both_fields() {
        let text = drawn_picker(WorkerPickerFor::FormBrigade, AgentKind::Codex);
        println!("{text}");
        assert!(
            text.contains(" New Brigade \u{2014} Workers \u{2014} Codex "),
            "{text}"
        );
        assert!(
            text.contains(" Enter form  Tab field  Shift-Tab agent  Esc cancel "),
            "{text}"
        );
        assert!(
            text.contains("Model (blank passes no model flag):"),
            "{text}"
        );
        assert!(
            text.contains("Effort (blank passes no effort flag):"),
            "{text}"
        );
        // The Codex model is the family word as written, not a slug.
        assert!(text.contains(" terra"), "{text}");
        assert!(text.contains(" high"), "{text}");
    }

    #[test]
    fn the_picker_for_adding_a_worker_says_so_and_does_not_read_like_the_other_one() {
        let adding = drawn_picker(WorkerPickerFor::AddWorker, AgentKind::ClaudeCode);
        let forming = drawn_picker(WorkerPickerFor::FormBrigade, AgentKind::ClaudeCode);
        println!("{adding}");
        assert!(adding.contains(" Add Worker \u{2014} Claude "), "{adding}");
        assert!(
            adding.contains(" Enter add  Tab field  Shift-Tab agent  Esc cancel "),
            "{adding}"
        );
        assert!(adding.contains(" sonnet"), "{adding}");
        assert!(
            !adding.contains("Brigade") && !adding.contains("Enter form"),
            "{adding}"
        );
        assert!(
            !forming.contains("Add Worker") && !forming.contains("Enter add"),
            "{forming}"
        );
        assert_ne!(adding, forming);
    }

    #[test]
    fn the_picker_shows_empty_fields_as_empty_and_the_cursor_in_the_active_one() {
        let mut app = App::new(Vec::new());
        app.open_worker_agent_modal(
            WorkerPickerFor::AddWorker,
            AgentKind::Codex,
            banto_core::app::WorkerDefaults {
                codex_model: String::new(),
                codex_effort: "xhigh".to_string(),
                ..picker_defaults()
            },
        );
        let Some(Modal::WorkerAgentPicker(state)) = app.modal() else {
            panic!("expected an open worker picker");
        };
        let mut terminal = Terminal::new(TestBackend::new(60, 8)).unwrap();
        terminal
            .draw(|frame| render_worker_agent_picker_modal(frame, state, Rect::new(0, 0, 60, 8)))
            .unwrap();
        let text = buffer_text(terminal.backend().buffer());
        assert!(text.contains("xhigh"), "{text}");
        // The model field has the cursor and is empty: it sits at the start of
        // the input row, one row below the model label.
        terminal
            .backend_mut()
            .assert_cursor_position(Position::new(2, 2));
    }

    #[test]
    fn new_session_modal_hint_advertises_the_agent_toggle() {
        let mut app = App::new(Vec::new());
        app.open_new_session_modal();
        let Some(Modal::NewSession(state)) = app.modal() else {
            panic!("expected an open new-session modal");
        };

        let area = Rect::new(2, 2, 60, 10);
        let mut terminal = Terminal::new(TestBackend::new(70, 15)).unwrap();

        terminal
            .draw(|frame| render_new_session_modal(frame, state, area))
            .unwrap();
        let text = buffer_text(terminal.backend().buffer());
        assert!(
            text.contains("Shift-Tab"),
            "the emporium binds the toggle, so its hint should advertise it:\n{text}"
        );
    }

    #[test]
    fn windowed_view_shows_the_tail_when_the_cursor_is_at_the_end() {
        let (visible, cursor_col) = windowed_view("hello world", 11, 5);
        assert_eq!(visible, "world");
        // One past the last visible column; the caller clamps this into the
        // box, same as any other cursor position.
        assert_eq!(cursor_col, 5);
    }

    #[test]
    fn windowed_view_shows_the_head_when_the_cursor_is_at_the_start() {
        let (visible, cursor_col) = windowed_view("hello world", 0, 5);
        assert_eq!(visible, "hello");
        assert_eq!(cursor_col, 0);
    }

    #[test]
    fn windowed_view_keeps_the_cursor_visible_when_editing_mid_string() {
        // cursor at char-index 8 ("hello wo|rld"), a 6-column window.
        let (visible, cursor_col) = windowed_view("hello world", 8, 6);
        assert_eq!(visible, "lo wor");
        assert_eq!(cursor_col, 5);
    }

    #[test]
    fn windowed_view_never_splits_a_full_width_character() {
        let (visible, cursor_col) = windowed_view(&"あ".repeat(3), 3, 3);
        assert_eq!(visible, "あ");
        assert_eq!(cursor_col, 2);
    }

    #[test]
    fn windowed_view_cursor_column_accounts_for_a_full_width_character_before_it() {
        // "aあb": cursor after char-index 2 (past 'a' and 'あ'). Width-wise
        // that's column 3 (1 + 2), not char-count 2 — this is what a
        // width-aware cursor column must get right that a naive
        // `chars().count()` one would not.
        let (visible, cursor_col) = windowed_view("aあb", 2, 10);
        assert_eq!(visible, "aあb");
        assert_eq!(cursor_col, 3);
    }

    #[test]
    fn windowed_view_cursor_is_as_far_in_as_the_text_shown_before_it() {
        // Every character differs, so the first one shown says where the
        // window starts.
        let text = "aあbいうcdえおfgかき";
        let chars: Vec<char> = text.chars().collect();
        for width in 1..=16u16 {
            for cursor in 0..=chars.len() {
                let (visible, cursor_col) = windowed_view(text, cursor, width);
                let shown_before: String = visible.chars().next().map_or_else(String::new, |c| {
                    let first = chars.iter().position(|&other| other == c).unwrap();
                    chars[first..cursor].iter().collect()
                });
                assert_eq!(
                    usize::from(cursor_col),
                    shown_before.width(),
                    "width {width}, cursor {cursor}, {visible:?}"
                );
                assert!(cursor_col <= width, "width {width}, cursor {cursor}");
            }
        }
    }

    /// The `g` dialog for one session over groups with these names, `text` typed,
    /// drawn into a 50x10 box: its text, and the style of the create row's `+`.
    fn draw_group_dialog(groups: &[&str], text: &str) -> (String, Option<(Color, Modifier)>) {
        use banto_core::model::{Activity, AgeBucket, SessionRow};

        let session = SessionRow {
            id: "a".to_string(),
            agent: AgentKind::ClaudeCode,
            title: Some("Alpha".to_string()),
            cwd: None,
            dialog_open: false,
            activity: Activity::Idle(AgeBucket::Older),
            is_agent: false,
            preview: None,
            mtime: std::time::SystemTime::UNIX_EPOCH,
            size: 0,
            source_archived: false,
            archived: false,
        };
        let groups = groups
            .iter()
            .enumerate()
            .map(|(i, name)| (i as i64 + 1, name.to_string()))
            .collect();
        let mut app = App::new(vec![session]).with_groups(groups, Default::default());
        app.set_viewport_height(10);
        app.open_group_join_modal();
        for c in text.chars() {
            app.modal_push_char(c);
        }
        let Some(Modal::GroupJoin(state)) = app.modal() else {
            panic!("expected an open group-join modal");
        };
        let area = Rect::new(0, 0, 50, 10);
        let mut terminal = Terminal::new(TestBackend::new(50, 10)).unwrap();
        terminal
            .draw(|frame| render_group_join_modal(frame, state, area))
            .unwrap();
        let buffer = terminal.backend().buffer().clone();
        let text = buffer_text(&buffer);
        // Every glyph here is one cell wide, so a char index is a column.
        let create_style = text.lines().enumerate().find_map(|(y, line)| {
            let x = line[..line.find("+ new group")?].chars().count();
            let cell = buffer.cell((x as u16, y as u16))?;
            Some((cell.fg, cell.modifier))
        });
        (text, create_style)
    }

    #[test]
    fn group_dialog_draws_the_create_row_as_an_action_above_the_group_that_contains_the_name() {
        let (text, create_style) = draw_group_dialog(&["banto-dev"], "banto");

        let create = text.find("+ new group \"banto\"").expect(&text);
        let group = text.find("banto-dev").expect(&text);
        assert!(create < group, "the create row is above the group:\n{text}");
        // Green, so it is not read as one more group name; not the highlighted
        // row (that is the group), so not reversed.
        let (color, modifier) = create_style.expect(&text);
        assert_eq!(color, Color::Green);
        assert!(!modifier.contains(Modifier::REVERSED));
    }

    #[test]
    fn group_dialog_with_nothing_to_choose_says_to_type_a_name() {
        let (text, _) = draw_group_dialog(&[], "");

        assert!(
            text.contains("No groups yet \u{2014} type a name to create one."),
            "{text}"
        );
        assert!(!text.contains("Enter creates a new one"), "{text}");
    }
}
