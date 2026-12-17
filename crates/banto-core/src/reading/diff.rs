//! The line diff the reading screen draws between a Plan's version in force and
//! the draft awaiting approval.
//!
//! Hand-written, no crate: `Cargo.lock` holds no diff library. The lines compared
//! are the stored text's, not the drawn Markdown's, so a change the operator cannot
//! see on the drawn screen (a table's spacing, a space at the end of a line) still
//! shows here, and what it shows is what the Planner wrote. A line that differs only
//! by its trailing space is therefore drawn as a removed and an added line that look
//! alike; the screen does not mark the space, because it cannot tell the operator
//! which of the two a Planner meant.
//!
//! The comparison is made once, when the screen takes the store's answer
//! (`ReadingState::set_loaded`), and kept with it: the screen's lines are rebuilt on
//! every frame and every scroll key, and a diff computed there would be paid for
//! twenty times a second while the operator reads.
//!
//! Myers' algorithm, whose cost is the length of the two bodies times the number of
//! lines that differ ([`MAX_DIFFERING`] at most), not the stretch between the first
//! and the last change: two lines changed at the two ends of a 30,000-character Plan
//! are as cheap as two changed side by side. The common head and tail are cut first
//! only to keep the working set small. Past the limit there is no diff and the draft
//! is shown whole, which is all the operator had before.

/// The most lines that may differ (removed and added, together) for a diff to be
/// made. The trace Myers keeps to walk back from the end holds about the square of
/// it in numbers: at 1,500 that is 2.25 million `isize` entries, 18 MB on a 64-bit
/// build, for the moment of the comparison. A 30,000-character Plan is some 1,700
/// lines of Markdown, so the limit takes a Plan in which 750 lines are replaced by
/// 750 others. Measured on a 1,700-line Plan, once per comparison: 749 lines
/// replaced took 15 ms in a release build and 74 ms in a debug one; two lines
/// changed took under 1 ms in both
/// (`the_limit_is_on_the_lines_that_differ_not_on_the_stretch_between_them`).
pub const MAX_DIFFERING: usize = 1_500;

/// Unchanged lines kept on each side of a change.
const CONTEXT: usize = 2;

/// One line of the diff, as the text of the line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    Same(String),
    Removed(String),
    Added(String),
    /// This many unchanged lines, not shown.
    Folded(usize),
}

/// What comparing two bodies came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Comparison {
    /// Every line is the same.
    Identical,
    /// Changed lines with [`CONTEXT`] unchanged lines around them, the rest folded.
    Changed(Vec<Row>),
    /// More than [`MAX_DIFFERING`] lines differ.
    TooLarge,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Edit {
    Same,
    Removed,
    Added,
}

/// `old` against `new`, by line.
pub fn compare(old: &str, new: &str) -> Comparison {
    let old: Vec<&str> = old.lines().collect();
    let new: Vec<&str> = new.lines().collect();
    let head = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    if head == old.len() && head == new.len() {
        return Comparison::Identical;
    }
    let tail = old[head..]
        .iter()
        .rev()
        .zip(new[head..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let old_mid = &old[head..old.len() - tail];
    let new_mid = &new[head..new.len() - tail];
    let Some(edits) = myers(old_mid, new_mid) else {
        return Comparison::TooLarge;
    };
    let mut rows: Vec<Row> = old[..head]
        .iter()
        .map(|l| Row::Same((*l).to_string()))
        .collect();
    let (mut i, mut j) = (0, 0);
    // Within a stretch of changes the removed lines come first and the added ones
    // after, whichever way the walk found them, so a changed line reads old, new.
    let mut added: Vec<Row> = Vec::new();
    for edit in edits {
        match edit {
            Edit::Same => {
                rows.append(&mut added);
                rows.push(Row::Same(old_mid[i].to_string()));
                i += 1;
                j += 1;
            }
            Edit::Removed => {
                rows.push(Row::Removed(old_mid[i].to_string()));
                i += 1;
            }
            Edit::Added => {
                added.push(Row::Added(new_mid[j].to_string()));
                j += 1;
            }
        }
    }
    rows.append(&mut added);
    rows.extend(
        old[old.len() - tail..]
            .iter()
            .map(|l| Row::Same((*l).to_string())),
    );
    Comparison::Changed(fold(rows))
}

/// The edits that turn `old` into `new`, fewest first, in order; `None` when more
/// than [`MAX_DIFFERING`] are needed. Myers, "An O(ND) Difference Algorithm and Its
/// Variations" (1986), with the trace kept to walk back from the end.
fn myers(old: &[&str], new: &[&str]) -> Option<Vec<Edit>> {
    let (n, m) = (old.len(), new.len());
    if n == 0 || m == 0 {
        if n + m > MAX_DIFFERING {
            return None;
        }
        let mut edits = vec![Edit::Removed; n];
        edits.extend(vec![Edit::Added; m]);
        return Some(edits);
    }
    let limit = MAX_DIFFERING.min(n + m);
    let to_i = |value: usize| isize::try_from(value).unwrap_or(isize::MAX);
    let (n_i, m_i) = (to_i(n), to_i(m));
    // `furthest[offset + k]` is the furthest `x` reached on diagonal `k = x - y`.
    let offset = to_i(limit) + 1;
    let at = |k: isize| usize::try_from(offset + k).unwrap_or(0);
    let mut furthest = vec![0isize; at(to_i(limit) + 1) + 1];
    // After step `d`, the diagonals `-d..=d` of `furthest`.
    let mut trace: Vec<Vec<isize>> = Vec::new();
    let mut found = None;
    'steps: for d in 0..=to_i(limit) {
        let mut k = -d;
        while k <= d {
            let mut x = if k == -d || (k != d && furthest[at(k - 1)] < furthest[at(k + 1)]) {
                furthest[at(k + 1)]
            } else {
                furthest[at(k - 1)] + 1
            };
            let mut y = x - k;
            while x < n_i && y < m_i && old[x as usize] == new[y as usize] {
                x += 1;
                y += 1;
            }
            furthest[at(k)] = x;
            if x >= n_i && y >= m_i {
                found = Some(d);
                trace.push(furthest[at(-d)..=at(d)].to_vec());
                break 'steps;
            }
            k += 2;
        }
        trace.push(furthest[at(-d)..=at(d)].to_vec());
    }
    let found = found?;
    // Walk back from (n, m); `trace[d][k + d]` is diagonal `k` after step `d`.
    let mut edits = Vec::new();
    let (mut x, mut y) = (n_i, m_i);
    for d in (1..=found).rev() {
        let previous = &trace[usize::try_from(d - 1).unwrap_or(0)];
        let from = |k: isize| previous[usize::try_from(k + d - 1).unwrap_or(0)];
        let k = x - y;
        let previous_k = if k == -d || (k != d && from(k - 1) < from(k + 1)) {
            k + 1
        } else {
            k - 1
        };
        let previous_x = from(previous_k);
        let previous_y = previous_x - previous_k;
        // The shared lines after the edit, then the edit itself.
        let (after_x, after_y) = if previous_k == k + 1 {
            (previous_x, previous_y + 1)
        } else {
            (previous_x + 1, previous_y)
        };
        while x > after_x && y > after_y {
            edits.push(Edit::Same);
            x -= 1;
            y -= 1;
        }
        edits.push(if previous_k == k + 1 {
            Edit::Added
        } else {
            Edit::Removed
        });
        x = previous_x;
        y = previous_y;
    }
    for _ in 0..x {
        edits.push(Edit::Same);
    }
    edits.reverse();
    Some(edits)
}

/// Keeps [`CONTEXT`] unchanged lines on each side of a change and folds the rest of
/// a run into one row. A run that would fold a single line is kept: "1 line
/// unchanged" is no shorter than the line.
fn fold(rows: Vec<Row>) -> Vec<Row> {
    let changed = |row: &Row| !matches!(row, Row::Same(_));
    let mut out = Vec::new();
    let mut at = 0;
    while at < rows.len() {
        if changed(&rows[at]) {
            out.push(rows[at].clone());
            at += 1;
            continue;
        }
        let end = rows[at..]
            .iter()
            .position(changed)
            .map_or(rows.len(), |n| at + n);
        let run = &rows[at..end];
        let before = if at == 0 { 0 } else { CONTEXT };
        let after = if end == rows.len() { 0 } else { CONTEXT };
        let hidden = run.len().saturating_sub(before + after);
        if hidden < 2 {
            out.extend(run.iter().cloned());
        } else {
            out.extend(run[..before].iter().cloned());
            out.push(Row::Folded(hidden));
            out.extend(run[run.len() - after..].iter().cloned());
        }
        at = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same(text: &str) -> Row {
        Row::Same(text.to_string())
    }

    fn removed(text: &str) -> Row {
        Row::Removed(text.to_string())
    }

    fn added(text: &str) -> Row {
        Row::Added(text.to_string())
    }

    fn numbered(count: usize) -> String {
        (1..=count)
            .map(|n| format!("line {n}\n"))
            .collect::<String>()
    }

    fn rows(old: &str, new: &str) -> Vec<Row> {
        match compare(old, new) {
            Comparison::Changed(rows) => rows,
            other => panic!("expected a change, got {other:?}"),
        }
    }

    #[test]
    fn the_same_text_is_identical_even_when_empty() {
        assert_eq!(compare("a\nb\n", "a\nb\n"), Comparison::Identical);
        assert_eq!(compare("", ""), Comparison::Identical);
        // A different line ending or a missing last newline is no change of lines.
        assert_eq!(compare("a\r\nb\r\n", "a\nb"), Comparison::Identical);
    }

    #[test]
    fn an_added_a_removed_and_a_changed_line_each_show_as_such() {
        assert_eq!(
            rows("a\nb\n", "a\nb\nc\n"),
            [same("a"), same("b"), added("c")]
        );
        assert_eq!(
            rows("a\nb\nc\n", "a\nc\n"),
            [same("a"), removed("b"), same("c")]
        );
        // A changed line is the old one removed and the new one added, the old first.
        assert_eq!(
            rows("a\nb\nc\n", "a\nB\nc\n"),
            [same("a"), removed("b"), added("B"), same("c")]
        );
    }

    #[test]
    fn a_change_at_the_first_and_at_the_last_line_has_context_on_one_side_only() {
        let old = numbered(10);
        assert_eq!(
            rows(&old, &old.replace("line 1\n", "first\n")),
            [
                removed("line 1"),
                added("first"),
                same("line 2"),
                same("line 3"),
                Row::Folded(7),
            ]
        );
        assert_eq!(
            rows(&old, &old.replace("line 10\n", "last\n")),
            [
                Row::Folded(7),
                same("line 8"),
                same("line 9"),
                removed("line 10"),
                added("last"),
            ]
        );
    }

    #[test]
    fn an_empty_side_is_all_added_or_all_removed() {
        assert_eq!(rows("", "a\nb\n"), [added("a"), added("b")]);
        assert_eq!(rows("a\nb\n", ""), [removed("a"), removed("b")]);
    }

    #[test]
    fn a_long_unchanged_run_is_folded_to_one_row_with_two_lines_of_context() {
        let old = numbered(30);
        let new = old.replace("line 15\n", "line fifteen\n");
        let got = rows(&old, &new);
        assert_eq!(
            got,
            [
                Row::Folded(12),
                same("line 13"),
                same("line 14"),
                removed("line 15"),
                added("line fifteen"),
                same("line 16"),
                same("line 17"),
                Row::Folded(13),
            ]
        );
    }

    #[test]
    fn a_run_of_one_hidden_line_is_shown_and_not_folded() {
        // Five unchanged lines between two changes: two of context on each side
        // leave one, which is kept.
        let old = "a\n1\n2\n3\n4\n5\nb\n";
        let new = "A\n1\n2\n3\n4\n5\nB\n";
        assert!(
            !rows(old, new).iter().any(|r| matches!(r, Row::Folded(_))),
            "{:?}",
            rows(old, new)
        );
    }

    #[test]
    fn japanese_lines_are_compared_as_lines() {
        let got = rows(
            "\u{4e00}\u{884c}\n\u{4e8c}\u{884c}\n",
            "\u{4e00}\u{884c}\n\u{4e09}\u{884c}\n",
        );
        assert_eq!(
            got,
            [
                same("\u{4e00}\u{884c}"),
                removed("\u{4e8c}\u{884c}"),
                added("\u{4e09}\u{884c}")
            ]
        );
    }

    #[test]
    fn a_shifted_block_is_one_insertion_and_not_a_rewrite() {
        let old = numbered(10);
        let new = format!("new first\n{old}");
        let got = rows(&old, &new);
        assert_eq!(got[0], added("new first"));
        assert_eq!(
            got.iter().filter(|r| matches!(r, Row::Removed(_))).count(),
            0
        );
    }

    #[test]
    fn two_bodies_that_share_nothing_and_fit_are_compared() {
        let old = numbered(700);
        let new: String = (1..=700).map(|n| format!("other {n}\n")).collect();
        match compare(&old, &new) {
            Comparison::Changed(rows) => assert_eq!(rows.len(), 1400),
            other => panic!("{other:?}"),
        }
    }

    /// A Plan of 1,700 lines of Markdown and 19,840 characters: as many lines as a
    /// 30,000-character Plan of the Planner's usual Markdown comes to.
    fn longest_plan() -> String {
        let mut text = String::new();
        for n in 0..340 {
            text.push_str(&format!(
                "## Step {n}\n\n- task {n} of the stage\n- another task of it\n\n"
            ));
        }
        text
    }

    #[test]
    fn two_lines_changed_at_the_two_ends_of_the_longest_plan_are_a_diff() {
        let old = longest_plan();
        assert!(
            old.lines().count() > 1_600 && old.len() < 30_000,
            "{}",
            old.len()
        );
        let mut lines: Vec<String> = old.lines().map(str::to_string).collect();
        let last = lines.len() - 2;
        lines[0] = "# changed first".to_string();
        lines[last] = "- changed last".to_string();
        let new = lines.join("\n") + "\n";
        match compare(&old, &new) {
            Comparison::Changed(rows) => {
                let changed = rows
                    .iter()
                    .filter(|r| matches!(r, Row::Removed(_) | Row::Added(_)))
                    .count();
                assert_eq!(changed, 4, "{rows:?}");
                assert!(
                    rows.iter()
                        .any(|r| matches!(r, Row::Folded(n) if *n > 1_000))
                );
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_limit_is_on_the_lines_that_differ_not_on_the_stretch_between_them() {
        let old = longest_plan();
        // 700 lines of the middle replaced: 1,400 differing lines, inside the limit.
        let lines: Vec<&str> = old.lines().collect();
        let swap = |count: usize| {
            let mut changed: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
            for line in changed.iter_mut().skip(300).take(count) {
                line.push_str(" (rewritten)");
            }
            changed.join("\n")
        };
        assert!(matches!(compare(&old, &swap(700)), Comparison::Changed(_)));
        // 800 replaced by 800 others: 1,600, past it.
        assert_eq!(compare(&old, &swap(800)), Comparison::TooLarge);
    }

    #[test]
    fn past_the_limit_there_is_no_diff() {
        let old = numbered(1100);
        let new: String = (1..=1100).map(|n| format!("other {n}\n")).collect();
        assert_eq!(compare(&old, &new), Comparison::TooLarge);
        // A one-line edit of the same long text is cheap.
        let edited = old.replace("line 550\n", "line 550 edited\n");
        assert!(matches!(compare(&old, &edited), Comparison::Changed(_)));
    }

    #[test]
    fn a_body_of_thousands_of_short_lines_with_one_edit_is_compared() {
        // 4,000 short lines in 22,890 characters.
        let old: String = (0..4000).map(|n| format!("l{n}\n")).collect();
        let new = old.replace("l2000\n", "l2000 changed\nextra\n");
        assert!(matches!(compare(&old, &new), Comparison::Changed(_)));
    }

    #[test]
    fn what_myers_finds_rebuilds_both_texts_with_the_fewest_edits() {
        // A deterministic mix of insertions, deletions and repeats, over a small
        // alphabet so that many lines are equal and the choice among matches matters.
        for seed in 0..40usize {
            let old: Vec<String> = (0..60).map(|n| format!("x{}", (n * 7) % 23)).collect();
            let new: Vec<String> = (0..60 + seed % 7)
                .map(|n| format!("x{}", (n * (3 + seed % 5) + seed) % 23))
                .collect();
            let (a, b): (Vec<&str>, Vec<&str>) = (
                old.iter().map(String::as_str).collect(),
                new.iter().map(String::as_str).collect(),
            );
            let edits = myers(&a, &b).unwrap_or_else(|| panic!("seed {seed}"));
            let (mut i, mut j) = (0, 0);
            for edit in &edits {
                match edit {
                    Edit::Same => {
                        assert_eq!(a[i], b[j], "seed {seed}");
                        i += 1;
                        j += 1;
                    }
                    Edit::Removed => i += 1,
                    Edit::Added => j += 1,
                }
            }
            assert_eq!((i, j), (a.len(), b.len()), "seed {seed}");
            // The fewest edits: the two lengths less twice the longest common
            // subsequence, found here by the plain table.
            let mut table = vec![vec![0usize; b.len() + 1]; a.len() + 1];
            for x in (0..a.len()).rev() {
                for y in (0..b.len()).rev() {
                    table[x][y] = if a[x] == b[y] {
                        table[x + 1][y + 1] + 1
                    } else {
                        table[x + 1][y].max(table[x][y + 1])
                    };
                }
            }
            let differing = edits.iter().filter(|e| **e != Edit::Same).count();
            assert_eq!(
                differing,
                a.len() + b.len() - 2 * table[0][0],
                "seed {seed}"
            );
        }
    }
}
