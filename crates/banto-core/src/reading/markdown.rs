//! The subset of Markdown the reading screen draws a Plan body with: headings,
//! lists, `**strong**`, code spans, fenced code and tables. Everything else is shown
//! as the characters it was written with.
//!
//! Hand-written, no crate, and deliberately not CommonMark. A parser that follows
//! the spec decides what is emphasis by flanking rules written for English: a
//! Japanese 「…。**次の文」 is not emphasis under it, which is the opposite of what
//! the Planner meant. And a parser that knows the whole language can turn text the
//! operator has to read into something else; this one only ever recognises the
//! things above, so what it does not recognise survives by construction.
//!
//! Two stages. [`parse`] reads lines into [`Block`]s and does not know the width;
//! [`lay_out`] turns blocks into the screen's lines at a width. The split is the
//! reading screen's own (see the module comment in `reading`): the key handler
//! counts lines to find the end of the scroll, so the lines are built in the core.
//!
//! What is removed, and nothing else: a heading's `#`s and the space after them;
//! paired `**`; a code span's backticks; a code fence's lines with the language name;
//! and a table's cell `|`, its delimiter row and the spaces around its cells. A list
//! marker, a backslash, an unpaired `**`, a `**` that opens on one line and closes on
//! the next, and `*italic*` stay as written. A table adds characters of its own, the
//! rules and gaps it is ruled with, and a table drawn as blocks says a column's name
//! once for every row that has a cell under it (a name no row has a cell under is
//! said once, after the rows): it is the one thing whose text is not in the order it
//! was written. A table of nothing but empty cells too wide for the room draws
//! nothing: it has no character to keep.
//!
//! No line is wider than the room unless a single grapheme cluster is. Widths are the
//! buffer's own (`reading::cluster_width`), the same count for wrapping, code and
//! table cells, because the screen is drawn into that buffer.

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use super::{
    MIN_HANG_ROOM, ReadingLine, Span, Tone, cluster_width, coalesced, hanging_toned, text_width,
    wrap_toned,
};

/// How many `#` make a heading.
const MAX_HEADING_LEVEL: usize = 6;
/// The longest run of digits that makes a numbered list's marker.
const MAX_MARKER_DIGITS: usize = 9;

/// One piece of a body, in source order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Block {
    /// A line with nothing on it but whitespace.
    Blank,
    /// A heading, its text with every mark inside it removed and all of it in the
    /// heading's tone.
    Heading { level: u8, text: String },
    /// A line of text: a list item (the marker is kept) or a plain line, under
    /// `indent` columns of leading whitespace. A line is not joined to the one
    /// after it: the Planner's line breaks are the layout.
    Line {
        indent: usize,
        marker: String,
        text: Vec<Span>,
    },
    /// The lines of a closed code fence, as written.
    Code(Vec<String>),
    /// A table: the header row and the rows under it. A row may have fewer cells than
    /// another; the table is as many columns wide as its widest row.
    Table { header: Row, rows: Vec<Row> },
}

/// A table row's cells, each as runs of text.
type Row = Vec<Vec<Span>>;

/// `body` as blocks.
pub(super) fn parse(body: &str) -> Vec<Block> {
    let lines: Vec<&str> = body.split('\n').collect();
    let mut blocks = Vec::new();
    let mut unclosed = [usize::MAX; 2];
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if line.trim().is_empty() {
            blocks.push(Block::Blank);
            i += 1;
        } else if let Some((end, code)) = fence_at(&lines, i, &mut unclosed) {
            blocks.push(Block::Code(code));
            i = end + 1;
        } else if let Some(end) = table_end(&lines, i) {
            blocks.push(Block::Table {
                // A header cell is strong unless something in it already has a tone.
                header: cells_of(lines[i])
                    .into_iter()
                    .map(|cell| {
                        cell.into_iter()
                            .map(|(text, tone)| match tone {
                                Tone::Plain => (text, Tone::Strong),
                                tone => (text, tone),
                            })
                            .collect()
                    })
                    .collect(),
                rows: lines[i + 2..=end]
                    .iter()
                    .map(|line| cells_of(line))
                    .collect(),
            });
            i = end + 1;
        } else if let Some((level, rest)) = heading_of(line) {
            blocks.push(Block::Heading {
                level,
                text: inline(rest).into_iter().map(|(text, _)| text).collect(),
            });
            i += 1;
        } else {
            let (indent, marker, rest) = split_head(line);
            blocks.push(Block::Line {
                indent,
                marker,
                text: inline(rest),
            });
            i += 1;
        }
    }
    blocks
}

/// A code fence that opens on `lines[at]` and closes later: the index of its
/// closing line and the lines between. A fence counts only when it closes: one
/// forgotten closing fence would otherwise turn the rest of the body into code.
///
/// `unclosed` holds, per fence character, the shortest opening known to have no
/// closing fence after it. The body is read front to back, so what had none after an
/// earlier line has none after a later one: a run of openers that never close would
/// otherwise each scan the rest of the body.
fn fence_at(lines: &[&str], at: usize, unclosed: &mut [usize; 2]) -> Option<(usize, Vec<String>)> {
    let opening = lines[at].trim();
    let mark = opening.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let len = opening.chars().take_while(|&c| c == mark).count();
    // Backticks in a backtick fence's info string make it a code span on a line of
    // its own, not a fence.
    if len < 3 || (mark == '`' && opening[len..].contains('`')) {
        return None;
    }
    let known = &mut unclosed[usize::from(mark == '~')];
    if len >= *known {
        return None;
    }
    let Some(end) = (at + 1..lines.len()).find(|&j| {
        let closing = lines[j].trim();
        closing.chars().count() >= len && closing.chars().all(|c| c == mark)
    }) else {
        *known = len;
        return None;
    };
    Some((
        end,
        lines[at + 1..end]
            .iter()
            .map(|line| line.to_string())
            .collect(),
    ))
}

/// The index of the last line of a table that starts on `lines[at]`: a header row
/// directly followed by a delimiter row, then every line after them that has a `|`
/// in it. `None` when `lines[at]` does not start one.
fn table_end(lines: &[&str], at: usize) -> Option<usize> {
    if !lines[at].contains('|') || !is_delimiter_row(lines.get(at + 1)?) {
        return None;
    }
    let mut end = at + 1;
    while lines
        .get(end + 1)
        .is_some_and(|line| !line.trim().is_empty() && line.contains('|'))
    {
        end += 1;
    }
    Some(end)
}

/// A table's delimiter row: only `|`, `-`, `:` and spaces, at least one `|`, and every
/// cell hyphens with an optional colon at either end.
fn is_delimiter_row(line: &str) -> bool {
    if !line.contains('|') {
        return false;
    }
    let cells = split_cells(line);
    !cells.is_empty()
        && cells.iter().all(|cell| {
            let hyphens = cell.trim_matches(':');
            !hyphens.is_empty()
                && hyphens.chars().all(|c| c == '-')
                && cell.len() - hyphens.len() <= 2
        })
}

/// A table row's cells, trimmed, with the one `|` at either edge not making an empty
/// cell. A `|` ends a cell wherever it stands, a code span included, except after a
/// backslash: `\|` stays in its cell, backslash and all, since a backslash is never
/// removed.
fn split_cells(line: &str) -> Vec<String> {
    let line = line.trim();
    let mut cells = vec![String::new()];
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                cells.last_mut().unwrap().push_str("\\|");
                chars.next();
            }
            '|' => cells.push(String::new()),
            c => cells.last_mut().unwrap().push(c),
        }
    }
    if line.starts_with('|') {
        cells.remove(0);
    }
    // After the first is gone, an empty last cell is the edge `|` of "| a |", whether
    // or not a first one was there to remove.
    if cells.len() > 1 && cells.last().is_some_and(|cell| cell.is_empty()) {
        cells.pop();
    }
    cells.iter().map(|cell| cell.trim().to_string()).collect()
}

/// A table row's cells as runs of text, code spans and strong marks read inside each.
fn cells_of(line: &str) -> Row {
    split_cells(line).iter().map(|cell| inline(cell)).collect()
}

/// A heading's level and text: one to six `#` at the very start of the line and a
/// space. `#tag` and `#123` are not headings, nor is an indented `#`.
fn heading_of(line: &str) -> Option<(u8, &str)> {
    let level = line.chars().take_while(|&c| c == '#').count();
    if level == 0 || level > MAX_HEADING_LEVEL {
        return None;
    }
    let rest = line[level..].strip_prefix(' ')?;
    Some((u8::try_from(level).ok()?, rest))
}

/// A line's leading whitespace as columns, its list marker with the spaces after it
/// (empty for a plain line), and the text that follows.
fn split_head(line: &str) -> (usize, String, &str) {
    let text = line.trim_start();
    let indent = line[..line.len() - text.len()].width();
    let marker_len = match text.as_bytes() {
        [b'-' | b'*' | b'+', b' ', ..] => 1,
        bytes => {
            let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
            match bytes.get(digits..digits + 2) {
                Some([b'.' | b')', b' ']) if (1..=MAX_MARKER_DIGITS).contains(&digits) => {
                    digits + 1
                }
                _ => return (indent, String::new(), text),
            }
        }
    };
    let after = &text[marker_len..];
    let rest = after.trim_start_matches(' ');
    let marker = format!(
        "{}{}",
        &text[..marker_len],
        &after[..after.len() - rest.len()]
    );
    (indent, marker, rest)
}

/// What one line of text holds before the strong marks are paired.
enum Piece {
    Text(String),
    Code(String),
}

/// `text` as runs: code spans cut out first, then the `**` outside them paired two by
/// two. A code span keeps its tone wherever it stands, so code inside strong is code.
fn inline(text: &str) -> Vec<Span> {
    let pieces = cut_code_spans(text);
    // Where every `**` outside a code span stands, as (piece, char index). They pair
    // first with second, third with fourth; an odd one out stays as written.
    let mut marks = Vec::new();
    for (p, piece) in pieces.iter().enumerate() {
        if let Piece::Text(text) = piece {
            let chars: Vec<char> = text.chars().collect();
            let mut k = 0;
            while k + 1 < chars.len() {
                if chars[k] == '*' && chars[k + 1] == '*' {
                    marks.push((p, k));
                    k += 2;
                } else {
                    k += 1;
                }
            }
        }
    }
    marks.truncate(marks.len() / 2 * 2);

    let mut runs: Vec<Span> = Vec::new();
    let mut push = |text: String, tone: Tone| {
        if text.is_empty() {
            return;
        }
        match runs.last_mut() {
            Some((run, run_tone)) if *run_tone == tone => run.push_str(&text),
            _ => runs.push((text, tone)),
        }
    };
    let mut strong = false;
    let mut next_mark = 0;
    for (p, piece) in pieces.into_iter().enumerate() {
        match piece {
            Piece::Code(code) => push(code, Tone::Code),
            Piece::Text(text) => {
                let tone = |strong: bool| if strong { Tone::Strong } else { Tone::Plain };
                let mut run = String::new();
                let mut skip = 0;
                for (k, c) in text.chars().enumerate() {
                    if skip > 0 {
                        skip -= 1;
                        continue;
                    }
                    if marks.get(next_mark) == Some(&(p, k)) {
                        push(std::mem::take(&mut run), tone(strong));
                        strong = !strong;
                        next_mark += 1;
                        skip = 1;
                    } else {
                        run.push(c);
                    }
                }
                push(run, tone(strong));
            }
        }
    }
    runs
}

/// `text` split into code spans and what is between them. A span opened by N
/// backticks closes only at a run of exactly N, so a backtick can be written inside
/// one by opening it with two. An opening run that never closes is text.
fn cut_code_spans(text: &str) -> Vec<Piece> {
    let chars: Vec<char> = text.chars().collect();
    let run_at = |from: usize| chars[from..].iter().take_while(|&&c| c == '`').count();
    let mut pieces = Vec::new();
    let mut plain = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '`' {
            plain.push(chars[i]);
            i += 1;
            continue;
        }
        let open = run_at(i);
        let mut j = i + open;
        let close = loop {
            if j >= chars.len() {
                break None;
            }
            if chars[j] == '`' {
                let run = run_at(j);
                if run == open {
                    break Some(j);
                }
                j += run;
            } else {
                j += 1;
            }
        };
        match close {
            Some(close) => {
                if !plain.is_empty() {
                    pieces.push(Piece::Text(std::mem::take(&mut plain)));
                }
                let mut code: String = chars[i + open..close].iter().collect();
                // One space either side keeps a span from being fused to its
                // backticks, as in `` `x` ``; a span of nothing but spaces keeps them.
                if code.starts_with(' ') && code.ends_with(' ') && !code.trim().is_empty() {
                    code = code[1..code.len() - 1].to_string();
                }
                pieces.push(Piece::Code(code));
                i = close + open;
            }
            None => {
                plain.extend(std::iter::repeat_n('`', open));
                i += open;
            }
        }
    }
    if !plain.is_empty() {
        pieces.push(Piece::Text(plain));
    }
    pieces
}

/// `blocks` as the screen's lines, none wider than `width` columns (but for a
/// character wider than the room, which gets its line anyway).
pub(super) fn lay_out(blocks: &[Block], width: usize) -> Vec<ReadingLine> {
    let mut lines = Vec::new();
    for block in blocks {
        match block {
            Block::Blank => lines.push(ReadingLine::blank()),
            Block::Heading { level, text } => hanging_toned(
                &mut lines,
                Vec::new(),
                &[(text.clone(), Tone::BodyHeading(*level))],
                width,
            ),
            Block::Line {
                indent,
                marker,
                text,
            } => {
                // An indent deeper than the room leaves would push the text into the
                // stacked layout, or off the edge: it gives way first.
                let indent = (*indent).min(width.saturating_sub(MIN_HANG_ROOM + marker.width()));
                let head = format!("{}{marker}", " ".repeat(indent));
                let lead = if head.is_empty() {
                    Vec::new()
                } else {
                    vec![(head, Tone::Plain)]
                };
                hanging_toned(&mut lines, lead, text, width);
            }
            Block::Code(code) => {
                for line in code {
                    code_lines(&mut lines, line, width);
                }
            }
            Block::Table { header, rows } => table_lines(&mut lines, header, rows, width),
        }
    }
    lines
}

/// The least a column is worth being drawn at when its text is longer than that:
/// below it a cell is a few characters to a line, and each row reads better as a
/// block of `name: value` lines.
const MIN_CELL: usize = 8;
/// Between two columns of a table: drawn Dim.
const COLUMN_GAP: &str = " \u{2502} ";
/// Under the header, and between rows when a cell wraps: the rule's stretch and the
/// crossing where it meets a column gap.
const RULE: char = '\u{2500}';
const RULE_CROSSING: &str = "\u{2500}\u{253c}\u{2500}";

/// The display width of `spans` together, by the same count the wrapper breaks lines
/// with ([`text_width`]). The one measure for a cell's natural width and for the
/// padding that fills it up to its column, so the three cannot disagree.
fn spans_width(spans: &[Span]) -> usize {
    coalesced(spans)
        .iter()
        .map(|(text, _)| text_width(text))
        .sum()
}

/// `spans` followed by the spaces that make them `to` columns wide.
fn padded(mut spans: Vec<Span>, to: usize) -> Vec<Span> {
    let fill = to.saturating_sub(spans_width(&spans));
    if fill > 0 {
        spans.push((" ".repeat(fill), Tone::Plain));
    }
    spans
}

/// How wide each column is drawn in `room` columns, given the width its widest cell
/// has on one line. The narrowest column is settled first, at the lesser of its
/// natural width and an even share of what is left, so a short column is never cut
/// to make a long one fit and the long ones divide what the short ones leave.
fn column_widths(natural: &[usize], room: usize) -> Vec<usize> {
    let mut by_width: Vec<usize> = (0..natural.len()).collect();
    by_width.sort_by_key(|&column| natural[column]);
    let mut left = room;
    let mut widths = vec![0; natural.len()];
    for (settled, &column) in by_width.iter().enumerate() {
        widths[column] = natural[column].min(left / (natural.len() - settled));
        left -= widths[column];
    }
    widths
}

/// A table as columns aligned by display width. A cell that does not fit wraps
/// inside its column, and rows are told apart by a rule once any of them does. When a
/// column would be left narrower than [`MIN_CELL`] (or than its own text, if that is
/// shorter), or the gaps between the columns are wider than the room, the columns are
/// given up and each row is drawn as a block of `name: value` lines.
///
/// Rows may be ragged, and every pass below visits the cells that exist, not
/// rows times columns: one wide row among thousands of short ones would make the
/// product the square of the table's size.
fn table_lines(lines: &mut Vec<ReadingLine>, header: &Row, rows: &[Row], width: usize) {
    let columns = rows.iter().map(Vec::len).fold(header.len(), usize::max);
    let mut natural = vec![0; columns];
    for row in std::iter::once(header).chain(rows) {
        for (column, cell) in row.iter().enumerate() {
            natural[column] = natural[column].max(spans_width(cell));
        }
    }
    let gaps = text_width(COLUMN_GAP) * columns.saturating_sub(1);
    let widths = column_widths(&natural, width.saturating_sub(gaps));
    // The gaps are counted apart: columns of nothing (`| | |`) keep no width of their
    // own and would pass the test below however many of them there were.
    let squeezed = gaps > width
        || widths
            .iter()
            .zip(&natural)
            .any(|(&drawn, &wanted)| drawn < wanted.min(MIN_CELL));
    if squeezed {
        for (i, row) in rows.iter().enumerate() {
            if i > 0 {
                lines.push(ReadingLine::blank());
            }
            for (column, value) in row.iter().enumerate() {
                // The name is said again under every row, however long it is: a row
                // read alone has to say what its cells are. A long first header over
                // many one-cell rows therefore makes output as many times its length
                // as there are rows. Kept as it is: a Plan's headers are short, and
                // the per-row label is the layout's whole point.
                let mut lead = coalesced(header.get(column).map_or(&[][..], Vec::as_slice));
                let value = coalesced(value);
                // Nothing to say under no name: a line of nothing would only look like
                // the gap between rows.
                if lead.is_empty() && value.is_empty() {
                    continue;
                }
                if !lead.is_empty() {
                    lead.push((": ".to_string(), Tone::Dim));
                }
                hanging_toned(lines, lead, &value, width);
            }
        }
        // A name no row has a cell under would never be said: a table of a header
        // alone, or a header wider than every row.
        let deepest = rows.iter().map(Vec::len).max().unwrap_or(0);
        let unsaid: Vec<&Vec<Span>> = header
            .iter()
            .skip(deepest)
            .filter(|name| !name.is_empty())
            .collect();
        if !unsaid.is_empty() && !rows.is_empty() {
            lines.push(ReadingLine::blank());
        }
        for name in unsaid {
            hanging_toned(lines, Vec::new(), name, width);
        }
        return;
    }

    // Each row as its cells' wrapped lines, column by column. Not squeezed means the
    // gaps fit in the room, which bounds the columns by it.
    let no_cell: Vec<Span> = Vec::new();
    let drawn_rows: Vec<Vec<Vec<Vec<Span>>>> = std::iter::once(header)
        .chain(rows)
        .map(|row| {
            (0..columns)
                .map(|column| wrap_toned(row.get(column).unwrap_or(&no_cell), widths[column]))
                .collect()
        })
        .collect();
    let any_wrapped = drawn_rows
        .iter()
        .flatten()
        .any(|cell_lines| cell_lines.len() > 1);
    let rule = {
        let stretches: Vec<String> = widths.iter().map(|&w| RULE.to_string().repeat(w)).collect();
        ReadingLine::one(stretches.join(RULE_CROSSING), Tone::Dim)
    };
    for (i, row) in drawn_rows.iter().enumerate() {
        match i {
            1 => lines.push(rule.clone()),
            2.. if any_wrapped => lines.push(rule.clone()),
            _ => {}
        }
        let height = row.iter().map(Vec::len).max().unwrap_or(1).max(1);
        for k in 0..height {
            let mut spans = Vec::new();
            for (column, cell_lines) in row.iter().enumerate() {
                let piece = cell_lines.get(k).cloned().unwrap_or_default();
                if column > 0 {
                    spans.push((COLUMN_GAP.to_string(), Tone::Dim));
                }
                // The last column is not filled: nothing follows it to keep aligned.
                if column + 1 < columns {
                    spans.extend(padded(piece, widths[column]));
                } else {
                    spans.extend(piece);
                }
            }
            lines.push(ReadingLine { spans });
        }
    }
}

/// One line of code as lines of the screen, broken between grapheme clusters
/// ([`text_width`] counts them): the spaces of code are its indentation, and wrapping
/// at one would drop it.
fn code_lines(lines: &mut Vec<ReadingLine>, code: &str, width: usize) {
    let width = width.max(1);
    let mut piece = String::new();
    let mut piece_width = 0;
    for cluster in code.graphemes(true) {
        let columns = cluster_width(cluster);
        if piece_width + columns > width && !piece.is_empty() {
            lines.push(ReadingLine::one(std::mem::take(&mut piece), Tone::Code));
            piece_width = 0;
        }
        piece.push_str(cluster);
        piece_width += columns;
    }
    if piece.is_empty() {
        lines.push(ReadingLine::blank());
    } else {
        lines.push(ReadingLine::one(piece, Tone::Code));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(body: &str, width: usize) -> Vec<ReadingLine> {
        lay_out(&parse(body), width)
    }

    fn texts(body: &str, width: usize) -> Vec<String> {
        drawn(body, width).iter().map(ReadingLine::plain).collect()
    }

    /// The runs of the one line `body` draws as, with their tones.
    fn runs(body: &str) -> Vec<(String, Tone)> {
        let lines = drawn(body, 80);
        assert_eq!(lines.len(), 1, "{lines:?}");
        lines[0]
            .spans
            .iter()
            .filter(|(text, _)| !text.is_empty())
            .cloned()
            .collect()
    }

    fn run(text: &str, tone: Tone) -> (String, Tone) {
        (text.to_string(), tone)
    }

    #[test]
    fn a_heading_loses_its_hashes_and_is_drawn_in_its_level() {
        assert_eq!(runs("# One"), [run("One", Tone::BodyHeading(1))]);
        assert_eq!(runs("###### Six"), [run("Six", Tone::BodyHeading(6))]);
        // Everything inside a heading is the heading's tone, the marks removed.
        assert_eq!(
            runs("## The `code` and **bold**"),
            [run("The code and bold", Tone::BodyHeading(2))]
        );
    }

    #[test]
    fn what_is_not_a_heading_is_shown_as_written() {
        for text in [
            "#tag",
            "#123",
            "#",
            "####### seven",
            "  # indented",
            "not # a heading",
        ] {
            // An indent is its own run, so the text is compared whole.
            let line = &drawn(text, 80)[0];
            assert_eq!(line.plain(), text);
            assert!(line.spans.iter().all(|(_, tone)| *tone == Tone::Plain));
        }
    }

    #[test]
    fn a_list_item_keeps_its_marker_and_wraps_under_its_text() {
        assert_eq!(
            texts("- aaaa bbbb cccc dddd eeee ffff gggg", 20),
            ["- aaaa bbbb cccc", "  dddd eeee ffff", "  gggg"]
        );
        for item in ["- dash", "* star", "+ plus", "1. one", "12) twelve"] {
            assert_eq!(texts(item, 40), [item], "{item}");
        }
        // Nesting is the indent; a paragraph under a numbered item is a plain line
        // under its own indent.
        assert_eq!(
            texts("1. first\n   under it\n  - nested", 40),
            ["1. first", "   under it", "  - nested"]
        );
        // Not a marker: no space after it, `**` opening a strong, too many digits.
        assert_eq!(texts("-dash", 40), ["-dash"]);
        assert_eq!(texts("1234567890. long", 40), ["1234567890. long"]);
        assert_eq!(texts("1.5 half", 40), ["1.5 half"]);
        assert_eq!(
            runs("**strong** x"),
            [run("strong", Tone::Strong), run(" x", Tone::Plain)]
        );
    }

    #[test]
    fn a_long_line_of_a_nested_item_hangs_under_the_marker_it_follows() {
        assert_eq!(
            texts("  - aaaa bbbb cccc dddd eeee ffff gggg", 24),
            ["  - aaaa bbbb cccc dddd", "    eeee ffff gggg"]
        );
    }

    #[test]
    fn an_indent_deeper_than_the_room_gives_way_so_the_text_stays_beside_it() {
        let body = format!("{}text", " ".repeat(40));
        let lines = texts(&body, 30);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(
            lines[0].ends_with("text") && lines[0].len() <= 30,
            "{lines:?}"
        );
    }

    #[test]
    fn a_code_span_loses_its_backticks_and_is_drawn_as_code() {
        assert_eq!(
            runs("use `a**b` and ``x ` y`` end"),
            [
                run("use ", Tone::Plain),
                run("a**b", Tone::Code),
                run(" and ", Tone::Plain),
                run("x ` y", Tone::Code),
                run(" end", Tone::Plain),
            ]
        );
    }

    #[test]
    fn a_span_closes_only_at_a_run_of_as_many_backticks_as_opened_it() {
        // Two opened it and a single backtick is not its end; nothing closes it.
        assert_eq!(runs("a ``b ` c"), [run("a ``b ` c", Tone::Plain)]);
        assert_eq!(runs("a `b"), [run("a `b", Tone::Plain)]);
        assert_eq!(runs("``"), [run("``", Tone::Plain)]);
    }

    #[test]
    fn strong_text_loses_its_stars_and_is_drawn_strong() {
        assert_eq!(
            runs("a **b** c"),
            [
                run("a ", Tone::Plain),
                run("b", Tone::Strong),
                run(" c", Tone::Plain)
            ]
        );
        // Japanese: no flanking rule decides, so 。**…** is strong.
        assert_eq!(
            runs("これは。**次の文**です"),
            [
                run("これは。", Tone::Plain),
                run("次の文", Tone::Strong),
                run("です", Tone::Plain)
            ]
        );
    }

    #[test]
    fn code_inside_strong_is_code_and_a_code_spans_stars_pair_with_nothing() {
        assert_eq!(
            runs("**bold `code` bold**"),
            [
                run("bold ", Tone::Strong),
                run("code", Tone::Code),
                run(" bold", Tone::Strong)
            ]
        );
        assert_eq!(
            runs("`**` x **y**"),
            [
                run("**", Tone::Code),
                run(" x ", Tone::Plain),
                run("y", Tone::Strong)
            ]
        );
        assert_eq!(
            runs("`**` **"),
            [run("**", Tone::Code), run(" **", Tone::Plain)]
        );
    }

    #[test]
    fn stars_that_do_not_pair_stay_as_written() {
        // The odd one out is the last; one on each of two lines pair with nothing.
        assert_eq!(
            runs("**a** and **b"),
            [run("a", Tone::Strong), run(" and **b", Tone::Plain)]
        );
        assert_eq!(texts("**one\ntwo**", 40), ["**one", "two**"]);
        // Only a double star counts: a glob, a name, an emphasis.
        for text in ["*.rs and snake_case", "*italic* and _also_", "a * b"] {
            assert_eq!(runs(text), [run(text, Tone::Plain)], "{text}");
        }
    }

    #[test]
    fn a_closed_fence_is_code_that_is_not_reflowed_and_breaks_by_character() {
        let body = "before\n```rust\nfn  main() {}\n    x\n```\nafter";
        let lines = drawn(body, 80);
        let shown: Vec<(String, Tone)> = lines
            .iter()
            .map(|line| {
                (
                    line.plain(),
                    line.spans.first().map_or(Tone::Plain, |span| span.1),
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                run("before", Tone::Plain),
                run("fn  main() {}", Tone::Code),
                run("    x", Tone::Code),
                run("after", Tone::Plain),
            ]
        );
        // By character: the spaces at a break are code, not a gap to drop.
        assert_eq!(
            texts("```\nfn  main() {}\n    x\n```", 5),
            ["fn  m", "ain()", " {}", "    x"]
        );
        assert_eq!(texts("```\n    x\n```", 3), ["   ", " x"]);
        // A blank line inside is a blank line.
        assert_eq!(texts("~~~\na\n\nb\n~~~~", 5), ["a", "", "b"]);
    }

    #[test]
    fn a_fence_that_never_closes_is_text_and_the_rest_is_read_as_usual() {
        let lines = drawn("```rust\nfoo\n# Head\n- item", 40);
        let shown: Vec<String> = lines.iter().map(ReadingLine::plain).collect();
        assert_eq!(shown, ["```rust", "foo", "Head", "- item"]);
        assert_eq!(lines[2].spans[0].1, Tone::BodyHeading(1));
        // Backticks after an opening run make it a span on one line, not a fence.
        assert_eq!(
            runs("```code``` x"),
            [run("code", Tone::Code), run(" x", Tone::Plain)]
        );
    }

    #[test]
    fn a_header_row_and_a_delimiter_row_make_a_table() {
        let blocks = parse("| a | b |\n|---|:--:|\n| 1 | 2 |\n| 3 |");
        let [Block::Table { header, rows }] = blocks.as_slice() else {
            panic!("{blocks:?}");
        };
        assert_eq!(header.len(), 2);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].len(), 1, "a short row keeps the cells it has");
        // The header's cells are strong; a body cell is as written.
        assert_eq!(header[0], [run("a", Tone::Strong)]);
        assert_eq!(rows[0][0], [run("1", Tone::Plain)]);
        // No edge pipes, and a table ends at the first line without one.
        assert!(matches!(
            parse("a | b\n--- | ---\nc | d\n\nafter").as_slice(),
            [Block::Table { rows, .. }, Block::Blank, Block::Line { .. }] if rows.len() == 1
        ));
    }

    #[test]
    fn an_escaped_pipe_does_not_end_a_cell_and_keeps_its_backslash() {
        assert_eq!(split_cells(r"| a \| b | c |"), [r"a \| b", "c"]);
        assert_eq!(split_cells("| a | |"), ["a", ""]);
        assert_eq!(split_cells("a | b |"), ["a", "b"]);
        assert_eq!(split_cells("| a"), ["a"]);
        assert_eq!(split_cells("|"), [""]);
    }

    #[test]
    fn a_cell_reads_code_spans_and_strong_marks() {
        let blocks = parse("| `x` | **y** z |\n|---|---|\n| a | b |");
        let [Block::Table { header, .. }] = blocks.as_slice() else {
            panic!("{blocks:?}");
        };
        assert_eq!(header[0], [run("x", Tone::Code)]);
        assert_eq!(header[1], [run("y", Tone::Strong), run(" z", Tone::Strong)]);
    }

    #[test]
    fn lines_with_pipes_and_no_delimiter_row_are_not_a_table() {
        for body in [
            "a | b\nc | d",
            "| a | b |\n| 1 | 2 |",
            "| a |\n---",
            "a | b\n|--x--|",
            "| a | b |\n\n|---|---|",
        ] {
            assert!(
                parse(body)
                    .iter()
                    .all(|block| !matches!(block, Block::Table { .. })),
                "{body}"
            );
        }
    }

    /// What the parser may remove, as characters: both sides lose them before they
    /// are compared, so what this checks is that no other character goes, and that
    /// none is reordered.
    fn visible(text: &str) -> String {
        text.chars()
            // The last three are what a table draws between its cells.
            .filter(|c| !c.is_whitespace() && !"#*`|:-~\u{2502}\u{2500}\u{253c}".contains(*c))
            .collect()
    }

    #[test]
    fn no_character_is_lost_and_no_line_is_too_wide_at_any_width() {
        // Each input with the language names its fences carry, which are removed
        // with them.
        let inputs: &[(&str, &[&str])] = &[
            (
                "# 見出し\n本文 **強調** と `コード` です。\n- 項目 **一つ目** の `説明`\n  - 入れ子の項目です\n1. 手順その一\n   手順の続きを書く\n",
                &[],
            ),
            (
                "```rust\nfn あいう() {}\n    let x = 1;\n```\n後の行",
                &["rust"],
            ),
            ("```\nunclosed あいう\n# not code\n- item", &[]),
            ("a ** b と c", &[]),
            ("**x\ny**", &[]),
            ("`**` と **強調** `` a ` b `` ", &[]),
            (
                "| 列一 | 列二 | 列三 |\n|---|:--:|--:|\n| あ | い |\n| う | え | お | か |\n",
                &[],
            ),
            (
                "| a | b | c | d | e | f | g | h | i | j |\n|---|---|---|---|---|---|---|---|---|---|\n| 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 |",
                &[],
            ),
            ("a | b\nc | d\n| e |", &[]),
            (SPEC, &[]),
            (
                "前の行\n| 名前 | `a\\|b` と **強調** |\n|:--|--:|\n| x | |\n| | y | z |\n後の行",
                &[],
            ),
            // A header alone, a header over empty rows, columns of nothing, and
            // wider-than-the-room runs of empty cells.
            ("| Header | Value |\n|---|---|", &[]),
            ("| a | b | c |\n|---|---|---|\n| 1 |", &[]),
            ("| | | |\n|-|-|-|\n| | | |", &[]),
            ("| | |\n|-|-|\n| | |", &[]),
            // Emoji that a variation selector makes two columns wide, in prose, in
            // code, in a cell and in a list lead.
            (
                "\u{2764}\u{fe0f}\u{2764}\u{fe0f} 本文 \u{2764}\u{fe0f}x",
                &[],
            ),
            (
                "- \u{2764}\u{fe0f} 項目 \u{2764}\u{fe0f}\u{2764}\u{fe0f}",
                &[],
            ),
            (
                "```\n\u{2764}\u{fe0f}x\n\u{2764}\u{fe0f}\u{2764}\u{fe0f}\n```",
                &[],
            ),
            (
                "| h | q |\n|---|---|\n| \u{2764}\u{fe0f}\u{2764}\u{fe0f}\u{2764}\u{fe0f}\u{2764}\u{fe0f}\u{2764}\u{fe0f} | x |",
                &[],
            ),
            (
                "| \u{2764}\u{fe0f} | \u{2764}\u{fe0f} |\n|-|-|\n| \u{2764}\u{fe0f}a | b |",
                &[],
            ),
            // A cluster split across two runs of one tone.
            ("| **\u{2764}**\u{fe0f}x |\n|-|", &[]),
            ("| h |\n|-|\n| **\u{2764}**\u{fe0f}x |", &[]),
            ("#tag #123 ####### seven", &[]),
            (
                "                                    deep indent あいうえお\n         - deeper item の本文",
                &[],
            ),
            ("", &[]),
            ("   \n\n  ", &[]),
            ("- \n1. \n# ", &[]),
            (
                "日本語の長い一行。その中に **強調** と `コード` があって、折り返しされるはずです。",
                &[],
            ),
        ];
        for (input, languages) in inputs {
            let mut source = input.to_string();
            for language in *languages {
                source = source.replacen(language, "", 1);
            }
            let source = visible(&source);
            let has_table = parse(input)
                .iter()
                .any(|block| matches!(block, Block::Table { .. }));
            for width in (1..=40).chain([96]) {
                let lines = texts(input, width);
                let shown = visible(&lines.join("\n"));
                if has_table {
                    // A table is read down its columns, and drawn as blocks it says each
                    // column's name once per row, so the text is not in order and not
                    // once: what must hold is that no character is missing. The
                    // columns, cell by cell, are the tests above.
                    for c in source.chars().collect::<std::collections::HashSet<_>>() {
                        let count = |text: &str| text.chars().filter(|&x| x == c).count();
                        assert!(
                            count(&shown) >= count(&source),
                            "{input:?} at {width}: {c:?} lost"
                        );
                    }
                } else {
                    assert_eq!(shown, source, "{input:?} at {width}");
                }
                // Counted the way the buffer lays a line out, span by span and
                // cluster by cluster, not as one string of characters.
                for line in &drawn(input, width) {
                    assert!(
                        on_screen(line) <= width.max(2),
                        "{input:?} at {width}: {line:?} is {} wide",
                        on_screen(line)
                    );
                }
            }
        }
    }

    // ---- tables

    const SPEC: &str = "| 項目 | 内容 | 担当 | 期限 |\n|---|---|---|---|\n| 設計 | 保存の仕組みを二つに分ける作業をまとめる | 番頭 | 来週 |\n| 実装 | 読み取り画面にマークダウンを描く | 助手 | 今週中 |";

    /// The cells `SPEC` was written with, row by row.
    const SPEC_ROWS: [[&str; 4]; 3] = [
        ["項目", "内容", "担当", "期限"],
        [
            "設計",
            "保存の仕組みを二つに分ける作業をまとめる",
            "番頭",
            "来週",
        ],
        ["実装", "読み取り画面にマークダウンを描く", "助手", "今週中"],
    ];

    fn is_rule(line: &str) -> bool {
        !line.is_empty() && line.chars().all(|c| "\u{2500}\u{253c} ".contains(c))
    }

    /// The lines that are not rules, split at the gaps between columns.
    fn segments(lines: &[String]) -> Vec<Vec<String>> {
        lines
            .iter()
            .filter(|line| !is_rule(line))
            .map(|line| line.split(COLUMN_GAP).map(str::to_string).collect())
            .collect()
    }

    fn compact(text: &str) -> String {
        text.chars().filter(|c| !c.is_whitespace()).collect()
    }

    /// What a drawn table has to be, whatever the width: every column the same width on
    /// every line, and each column's text, read down it, the cells it was written with.
    fn assert_aligned_and_whole(lines: &[String], rows: &[[&str; 4]], width: usize) {
        let grid = segments(lines);
        let first = &grid[0];
        for line in &grid {
            assert_eq!(line.len(), 4, "{lines:?}");
            for column in 0..3 {
                assert_eq!(
                    line[column].width(),
                    first[column].width(),
                    "column {column} of {lines:?}"
                );
            }
        }
        for column in 0..4 {
            let drawn: String = grid.iter().map(|line| compact(&line[column])).collect();
            let written: String = rows.iter().map(|row| compact(row[column])).collect();
            assert_eq!(drawn, written, "column {column} of {lines:?}");
        }
        for line in lines {
            assert!(line.width() <= width, "{line:?} is wider than {width}");
        }
    }

    #[test]
    fn a_table_is_drawn_in_columns_aligned_by_display_width() {
        let lines = texts(SPEC, 96);
        // Nothing wraps, so there is no rule but the one under the header.
        assert_eq!(lines.len(), 4, "{lines:?}");
        assert!(is_rule(&lines[1]), "{lines:?}");
        assert_aligned_and_whole(&lines, &SPEC_ROWS, 96);
        // The header is strong, the rule and the gaps dim, the cells plain.
        let drawn = drawn(SPEC, 96);
        assert_eq!(drawn[0].spans[0], run("項目", Tone::Strong));
        assert!(drawn[1].spans.iter().all(|(_, tone)| *tone == Tone::Dim));
        assert!(drawn[2].spans.contains(&run(COLUMN_GAP, Tone::Dim)));
        assert!(drawn[2].spans.contains(&run("設計", Tone::Plain)));
    }

    #[test]
    fn a_cell_that_does_not_fit_wraps_inside_its_column_and_rows_are_ruled_apart() {
        let lines = texts(SPEC, 40);
        assert_aligned_and_whole(&lines, &SPEC_ROWS, 40);
        // A rule under the header and one between the two rows.
        let rules = lines.iter().filter(|line| is_rule(line)).count();
        assert_eq!(rules, 2, "{lines:?}");
        assert!(
            lines.len() > 6,
            "the content column should run to several lines: {lines:?}"
        );
        // The narrow columns kept their whole text on the first line of the row.
        let row = lines.iter().find(|line| line.starts_with("設計")).unwrap();
        assert!(row.contains("番頭") && row.contains("来週"), "{row:?}");
    }

    #[test]
    fn columns_are_cut_narrowest_first() {
        // Room 31 for naturals 4, 40, 4, 6: the short ones keep their width and the
        // long one gets what is left.
        assert_eq!(column_widths(&[4, 40, 4, 6], 31), [4, 17, 4, 6]);
        assert_eq!(column_widths(&[4, 40, 4, 6], 96), [4, 40, 4, 6]);
        assert_eq!(column_widths(&[30, 30], 20), [10, 10]);
        assert_eq!(column_widths(&[5, 30, 30], 40), [5, 17, 18]);
        assert_eq!(column_widths(&[], 10), Vec::<usize>::new());
    }

    #[test]
    fn a_table_too_narrow_for_its_columns_is_drawn_as_a_block_of_name_value_lines_per_row() {
        let lines = texts(SPEC, 24);
        assert_eq!(
            lines[..6],
            [
                "項目: 設計",
                "内容: 保存の仕組みを二つ",
                "      に分ける作業をまと",
                "      める",
                "担当: 番頭",
                "期限: 来週",
            ]
        );
        assert_eq!(lines[6], "", "a blank line between rows");
        assert_eq!(lines[7], "項目: 実装");
        for line in &lines {
            assert!(line.width() <= 24, "{line:?}");
        }
        // The names are drawn strong and their colon dim; the value plain.
        let drawn = drawn(SPEC, 24);
        assert_eq!(drawn[0].spans[0], run("項目", Tone::Strong));
        assert_eq!(drawn[0].spans[1], run(": ", Tone::Dim));
    }

    #[test]
    fn a_table_with_more_columns_than_fit_is_never_wider_than_the_room() {
        let wide = "| a | b | c | d | e | f | g | h | i | j |\n|---|---|---|---|---|---|---|---|---|---|\n| 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 |";
        for width in [10, 20, 30, 38, 39, 40, 60] {
            for line in texts(wide, width) {
                assert!(line.width() <= width, "{line:?} at {width}");
            }
        }
        assert_eq!(texts(wide, 20)[..3], ["a: 1", "b: 2", "c: 3"]);
    }

    #[test]
    fn ragged_rows_have_empty_cells_and_a_nameless_column_has_no_lead() {
        let table = "| a | b |\n|---|---|\n| 1 |\n| 2 | 3 | 4 |";
        let lines = texts(table, 40);
        assert_eq!(lines.iter().filter(|line| is_rule(line)).count(), 1);
        assert_eq!(lines[0].split(COLUMN_GAP).count(), 3, "{lines:?}");
        // Squeezed: only the cells a row has are said, and the third column has no
        // name, so its value has no lead. (The room is too small to hang a value
        // beside its name, so it goes under.)
        assert_eq!(
            texts(table, 4),
            ["a:", "  1", "", "a:", "  2", "b:", "  3", "4"]
        );
    }

    /// The width a line has on screen, taken from the buffer the renderer draws into
    /// and not from this crate's own count: the line is written span by span and the
    /// column the last span ends at is its width. Counting with `text_width` here
    /// would only check the count against itself.
    fn on_screen(line: &ReadingLine) -> usize {
        use ratatui_core::{buffer::Buffer, layout::Rect, style::Style};
        let mut buffer = Buffer::empty(Rect::new(0, 0, 1000, 1));
        let mut x = 0;
        for (text, _) in &line.spans {
            (x, _) = buffer.set_stringn(x, 0, text, 1000, Style::default());
        }
        usize::from(x)
    }

    #[test]
    fn a_table_with_one_wide_row_among_many_short_ones_is_laid_out_cell_by_cell() {
        // 30,000 characters: a row of 4,998 cells, then as many one-cell rows. Every
        // cell that exists is said once, in either layout.
        let n = 4998;
        let body = format!("| h |\n|-|\n{}|\n{}", "|x".repeat(n), "|y|\n".repeat(n));
        assert_eq!(body.chars().count(), 30_000);
        let lines = texts(&body, 80);
        assert!(lines.len() >= n, "{} lines", lines.len());
        assert_eq!(
            lines
                .iter()
                .flat_map(|line| line.chars())
                .filter(|&c| c == 'y')
                .count(),
            n
        );
        assert_eq!(
            lines
                .iter()
                .flat_map(|line| line.chars())
                .filter(|&c| c == 'x')
                .count(),
            n
        );
    }

    #[test]
    fn a_run_of_fences_that_never_close_is_text_and_each_is_still_a_line() {
        // 30,000 characters of openers; none closes, so each is shown as written.
        let body = "```rust\n".repeat(3750);
        assert_eq!(body.chars().count(), 30_000);
        assert!(
            parse(&body)
                .iter()
                .all(|block| !matches!(block, Block::Code(_)))
        );
        let lines = texts(&body, 80);
        assert_eq!(lines.len(), 3751);
        assert!(lines[..3750].iter().all(|line| line == "```rust"));
        // An opener with no closer after it does not hide a shorter one that has
        // one: the remembered failure is per length.
        assert!(matches!(
            parse("````\n```\nc\n```").as_slice(),
            [Block::Line { .. }, Block::Code(code)] if code == &["c"]
        ));
    }

    #[test]
    fn a_table_of_a_header_alone_keeps_its_header_cells() {
        // At width 4 and at a width where the columns would not each keep eight.
        assert_eq!(
            texts("| Header | Value |\n|---|---|", 4),
            ["Head", "er", "Valu", "e"]
        );
        let wide = format!("{}|\n{}|", "| ColumnName ".repeat(10), "|---".repeat(10));
        let lines = texts(&wide, 80);
        let said: String = lines.concat();
        assert_eq!(said.matches("ColumnName").count(), 10, "{lines:?}");
        for line in &lines {
            assert!(line.width() <= 80, "{line:?}");
        }
        // And where it fits, the header is a line of columns, with no rows to rule
        // it from.
        assert_eq!(
            texts("| a | b |\n|---|---|", 40),
            [format!("a{COLUMN_GAP}b")]
        );
    }

    #[test]
    fn a_cluster_split_across_runs_of_one_tone_is_counted_as_it_is_drawn() {
        // The header's runs are (heart, strong) and (selector and x, plain, made
        // strong): apart they are 1 and 1 columns, joined they are a two-column heart
        // and an x. The line is drawn from the joined run, so it is what is counted.
        let body = "| **\u{2764}**\u{fe0f}x |\n|-|";
        for width in 1..=6 {
            let lines = drawn(body, width);
            assert!(!lines.is_empty());
            for line in &lines {
                assert!(
                    on_screen(line) <= width.max(2),
                    "at {width}: {line:?} is {} wide",
                    on_screen(line)
                );
            }
            let shown: String = lines.iter().map(ReadingLine::plain).collect();
            assert_eq!(shown, "\u{2764}\u{fe0f}x", "at {width}");
        }
        // The same split in a cell that is not the header.
        let cell = "| h |\n|-|\n| **\u{2764}**\u{fe0f}x |";
        for width in 1..=6 {
            for line in &drawn(cell, width) {
                assert!(on_screen(line) <= width.max(2), "at {width}: {line:?}");
            }
        }
    }

    #[test]
    fn a_header_wider_than_every_row_says_its_unanswered_names_after_the_rows() {
        assert_eq!(
            texts("| a | b | c |\n|---|---|---|\n| 1 |", 4),
            ["a:", "  1", "", "b", "c"]
        );
    }

    #[test]
    fn columns_of_nothing_fall_back_when_their_gaps_alone_overflow() {
        for (body, width) in [
            ("| | | |\n|-|-|-|\n| | | |".to_string(), 2),
            (
                format!(
                    "{}|\n{}|\n{}|",
                    "| ".repeat(30),
                    "|-".repeat(30),
                    "| ".repeat(30)
                ),
                80,
            ),
        ] {
            let lines = drawn(&body, width);
            assert!(
                lines.iter().all(|line| on_screen(line) <= width),
                "{body:?} at {width}: {lines:?}"
            );
        }
        // Where the gaps fit, columns of nothing are still drawn as columns.
        let lines = texts("| | |\n|-|-|\n| | |", 40);
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert!(lines[0].contains(COLUMN_GAP.trim()));
    }

    #[test]
    fn an_emoji_with_a_variation_selector_is_counted_as_the_buffer_draws_it() {
        // U+2764 U+FE0F is one cluster of two columns: summing its characters says
        // one and every line holding it came out a column too wide.
        assert_eq!(text_width("\u{2764}\u{fe0f}"), 2);
        assert_eq!(
            on_screen(&ReadingLine::one("\u{2764}\u{fe0f}", Tone::Plain)),
            2
        );
        let code = drawn("```\n\u{2764}\u{fe0f}x\n```", 2);
        assert_eq!(
            code.iter().map(ReadingLine::plain).collect::<Vec<_>>(),
            ["\u{2764}\u{fe0f}", "x"]
        );
        assert!(code.iter().all(|line| on_screen(line) <= 2), "{code:?}");
        let hearts = "\u{2764}\u{fe0f}".repeat(5);
        let table = format!("| h | q |\n|---|---|\n| {hearts} | x |");
        let lines = drawn(&table, 12);
        assert!(lines.iter().all(|line| on_screen(line) <= 12), "{lines:?}");
        // Padding uses the same count: the second column starts at the same place on
        // the header line and on the line of hearts.
        let at = |line: &ReadingLine| {
            let mut columns = 0;
            for (text, _) in &line.spans {
                if text == COLUMN_GAP {
                    return columns;
                }
                columns += text_width(text);
            }
            columns
        };
        let rows: Vec<&ReadingLine> = lines
            .iter()
            .filter(|line| line.spans.iter().any(|(text, _)| text == COLUMN_GAP))
            .collect();
        assert!(rows.len() >= 2, "{lines:?}");
        assert!(rows.iter().all(|row| at(row) == at(rows[0])), "{lines:?}");
    }
}
