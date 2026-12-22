//! What `banto memory list` and `banto memory search` say, as text for a person
//! at a terminal. Pure: the memories and where their files are arrive as
//! arguments, and every function returns the whole text of one answer.
//!
//! The files are written by hand as often as by banto, so nothing taken from one
//! reaches the terminal as it is: a control character, an escape sequence among
//! them, and a bidirectional control are replaced ([`plain`]).

use std::path::{Path, PathBuf};

use super::project::Exclusion;
use super::time::{format_utc_millis, parse_rfc3339_utc};
use super::tools::{MemorySummary, SearchHit};

/// A character that reorders what a terminal shows, though it is not a control
/// character: the Arabic letter mark, the left-to-right and right-to-left marks, the embeddings and
/// overrides, and the isolates. The zero-width joiner is not one of them and stays,
/// since emoji sequences are made with it.
fn reorders(c: char) -> bool {
    matches!(
        c,
        '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

/// `text` with every control character and bidirectional control replaced: a space
/// for the ones that separate (a tab or a line break) and `?` for the rest, so that
/// what a file holds never moves the cursor, recolours the screen, ends the line
/// early or turns the order of what follows.
pub fn plain(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            c if reorders(c) => '?',
            c if !c.is_control() => c,
            c if c.is_whitespace() => ' ',
            _ => '?',
        })
        .collect()
}

/// The minute an `updated_at` names, in UTC, or the text itself where it does not
/// read as a time (a hand-written file may hold anything).
fn when(updated_at: &str) -> String {
    let instant = parse_rfc3339_utc(updated_at)
        .and_then(|(nanos, _)| u64::try_from(nanos / 1_000_000).ok())
        .map(format_utc_millis);
    match instant {
        Some(text) => format!("{} {} UTC", &text[..10], &text[11..16]),
        None => plain(updated_at),
    }
}

fn entry(
    memory: &MemorySummary,
    excerpt: Option<&str>,
    path_of: &impl Fn(&str) -> PathBuf,
) -> String {
    let mark = if memory.local_only {
        "  [local_only]"
    } else {
        ""
    };
    let mut text = format!(
        "{}  {}{mark}\n",
        when(&memory.updated_at),
        plain(&memory.title)
    );
    let description = plain(&memory.description);
    if !description.is_empty() {
        text.push_str(&format!("  {description}\n"));
    }
    if !memory.tags.is_empty() {
        let tags: Vec<String> = memory.tags.iter().map(|tag| plain(tag)).collect();
        text.push_str(&format!("  tags: {}\n", tags.join(", ")));
    }
    // The snippet ends where a line break was, which `plain` has made a space.
    let excerpt = excerpt.map(|excerpt| plain(excerpt).trim_end().to_string());
    if let Some(excerpt) = excerpt.filter(|excerpt| !excerpt.is_empty()) {
        text.push_str(&format!("  excerpt: {excerpt}\n"));
    }
    let path = path_of(&memory.id);
    text.push_str(&format!("  {}\n", plain(&path.display().to_string())));
    text
}

fn count(n: usize) -> String {
    format!("{n} {}", if n == 1 { "memory" } else { "memories" })
}

/// The project has an id and its memories have been read: there are none.
pub fn no_memories(root: &str) -> String {
    let root = plain(root);
    format!("The project at {root} has no memories.\n")
}

/// The project has never been given an id, so nothing was saved for it.
pub fn not_registered(root: &str) -> String {
    let root = plain(root);
    format!(
        "The project at {root} has no shared memory: banto has not registered it, \
         so nothing was saved for it.\n"
    )
}

/// `banto memory list`: every memory, newest first, each with the file it is in.
pub fn list_text(
    root: &str,
    memories: &[MemorySummary],
    path_of: impl Fn(&str) -> PathBuf,
) -> String {
    if memories.is_empty() {
        return no_memories(root);
    }
    let root = plain(root);
    let entries: Vec<String> = memories
        .iter()
        .map(|memory| entry(memory, None, &path_of))
        .collect();
    format!(
        "{} in the project at {root}, newest first:\n\n{}",
        count(memories.len()),
        entries.join("\n")
    )
}

/// `banto memory search`: every hit, best first, with an excerpt and the file.
/// `total` is how many memories there were to search.
pub fn search_text(
    root: &str,
    query: &str,
    total: usize,
    hits: &[SearchHit],
    path_of: impl Fn(&str) -> PathBuf,
) -> String {
    if total == 0 {
        return no_memories(root);
    }
    let root = plain(root);
    let query = plain(query.trim());
    if hits.is_empty() {
        return format!(
            "No memory of the project at {root} matches \"{query}\" ({} searched).\n",
            count(total)
        );
    }
    let entries: Vec<String> = hits
        .iter()
        .map(|hit| entry(&hit.memory, Some(&hit.snippet), &path_of))
        .collect();
    format!(
        "{} of {total} match \"{query}\" in the project at {root}, best first:\n\n{}",
        hits.len(),
        entries.join("\n")
    )
}

/// Why a directory has no memory, for standard error. `command` is what the
/// operator typed.
pub fn refuse_excluded(command: &str, why: Exclusion) -> String {
    let what = match why {
        Exclusion::FilesystemRoot => "the filesystem root",
        Exclusion::HomeWithoutGit => "the home directory, which is not a git repository",
    };
    format!(
        "{command}: this directory is {what}, and such a directory never has a shared memory \
         because everything below it would share one. Run it from inside a project."
    )
}

/// The working directory is gone or is not a directory.
pub fn refuse_not_a_directory(command: &str) -> String {
    format!("{command}: the working directory is not there or is not a directory.")
}

/// Standard error when some files in the project's memory directory were not
/// memories, after everything readable was printed.
pub fn unreadable_notice(command: &str, dir: &Path, skipped: usize) -> String {
    let files = if skipped == 1 {
        "1 file".to_string()
    } else {
        format!("{skipped} files")
    };
    format!(
        "{command}: {files} in {} could not be read as a memory (broken front matter, an id that \
         is not the file's name, a symbolic link or a read error) and {} left out. Every other \
         memory is printed.",
        plain(&dir.display().to_string()),
        if skipped == 1 { "was" } else { "were" }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(id: &str, title: &str, updated_at: &str) -> MemorySummary {
        MemorySummary {
            id: id.to_string(),
            title: title.to_string(),
            description: "what to know".to_string(),
            tags: vec!["build".to_string(), "ci".to_string()],
            updated_at: updated_at.to_string(),
            revision: "r".to_string(),
            local_only: false,
        }
    }

    fn at(id: &str) -> PathBuf {
        PathBuf::from("/data/memories/projects/P").join(format!("{id}.md"))
    }

    #[test]
    fn every_control_character_is_replaced_and_ordinary_text_is_not() {
        assert_eq!(plain("a\x1b[31mred\x07\u{9b}x"), "a?[31mred??x");
        assert_eq!(plain("one\ttwo\r\nthree\u{85}"), "one two  three ");
        // A zero-width joiner makes an emoji sequence and stays.
        assert_eq!(plain("👨\u{200D}👩"), "👨\u{200D}👩");
        let text = "日本語 title – “quoted” ✓";
        assert_eq!(plain(text), text);
    }

    #[test]
    fn a_bidirectional_control_is_replaced_wherever_text_from_a_file_is_shown() {
        let controls = [
            '\u{061C}', '\u{200E}', '\u{200F}', '\u{202A}', '\u{202B}', '\u{202C}', '\u{202D}',
            '\u{202E}', '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}',
        ];
        for c in controls {
            assert_eq!(plain(&format!("a{c}b")), "a?b", "U+{:04X}", c as u32);
        }
        let marked = format!("x{}y", controls.iter().collect::<String>());
        let hit = SearchHit {
            memory: summary("01A", &marked, "2026-12-22T10:00:00Z"),
            snippet: marked.clone(),
        };
        let mut shown = vec![
            list_text(&marked, &[summary("01A", &marked, &marked)], |_| {
                PathBuf::from(&marked)
            }),
            search_text(&marked, &marked, 1, &[hit], |_| PathBuf::from(&marked)),
            no_memories(&marked),
            not_registered(&marked),
        ];
        shown.push(unreadable_notice("c", Path::new(&marked), 1));
        for text in shown {
            assert!(!text.chars().any(reorders), "{text:?}");
        }
    }

    #[test]
    fn the_project_root_and_the_file_path_are_shown_plain() {
        let text = list_text(
            "/r\x1b[2J",
            &[summary("01A", "T", "2026-12-22T10:00:00Z")],
            |_| PathBuf::from("/d\x1b]0;x\x07/01A.md"),
        );
        assert!(text.contains("project at /r?[2J, newest"), "{text}");
        assert!(text.contains("  /d?]0;x?/01A.md\n"), "{text}");
    }

    #[test]
    fn the_excerpt_line_has_no_trailing_space_where_the_snippet_ended_in_a_line_break() {
        let hit = SearchHit {
            memory: summary("01A", "T", "2026-12-22T10:00:00Z"),
            snippet: "…the build\n".to_string(),
        };
        let text = search_text("/r", "build", 1, &[hit], at);
        assert!(text.contains("  excerpt: …the build\n"), "{text:?}");
    }

    #[test]
    fn an_entry_shows_when_what_which_tags_and_where() {
        let mut one = summary("01A", "Build notes", "2026-12-22T18:30:45.123+09:00");
        one.local_only = true;
        let text = list_text("/code/app", &[one], at);
        assert_eq!(
            text,
            format!(
                "1 memory in the project at /code/app, newest first:\n\n\
                 2026-12-22 09:30 UTC  Build notes  [local_only]\n  \
                 what to know\n  \
                 tags: build, ci\n  \
                 {}\n",
                // Joined, so the separator is the platform's.
                at("01A").display()
            )
        );
    }

    #[test]
    fn entries_are_separated_by_a_blank_line_and_plural_is_spelled() {
        let both = [
            summary("01A", "First", "2026-12-22T10:00:00Z"),
            summary("01B", "Second", "2026-12-21T10:00:00Z"),
        ];
        let text = list_text("/r", &both, at);
        assert!(text.starts_with("2 memories in the project at /r, newest first:\n\n"));
        assert!(
            text.contains("01A.md\n\n2026-12-21 10:00 UTC  Second\n"),
            "{text}"
        );
        assert!(text.ends_with("01B.md\n"));
    }

    #[test]
    fn an_unreadable_time_is_shown_as_written_and_a_missing_part_is_left_out() {
        let mut one = summary("01A", "T", "yesterday\x1b[2J");
        one.description = String::new();
        one.tags.clear();
        let text = list_text("/r", &[one], at);
        assert!(text.contains("yesterday?[2J  T\n  /data"), "{text}");
        assert!(!text.contains("tags:"), "{text}");
    }

    #[test]
    fn nothing_from_a_file_reaches_the_terminal_as_a_control_character() {
        let mut one = summary("01A", "ti\x1b]0;owned\x07tle", "2026-12-22T10:00:00Z");
        one.description = "line one\nline two\x1b[2J".to_string();
        one.tags = vec!["t\x08ag".to_string()];
        let hit = SearchHit {
            memory: one.clone(),
            snippet: "ex\x1bcerpt".to_string(),
        };
        for text in [
            list_text("/r", &[one], at),
            search_text("/r", "q\x1b", 1, &[hit], at),
        ] {
            assert!(
                !text.chars().any(|c| c.is_control() && c != '\n'),
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_search_says_how_many_matched_and_shows_the_excerpt() {
        let hit = SearchHit {
            memory: summary("01A", "Build notes", "2026-12-22T10:00:00Z"),
            snippet: "…the build breaks…".to_string(),
        };
        let text = search_text("/r", "  Build  ", 5, &[hit], at);
        assert!(
            text.starts_with("1 of 5 match \"Build\" in the project at /r, best first:\n\n"),
            "{text}"
        );
        assert!(text.contains("  excerpt: …the build breaks…\n"), "{text}");
    }

    #[test]
    fn each_empty_answer_gives_its_own_reason() {
        let none: Vec<SearchHit> = Vec::new();
        let empty_project = no_memories("/r");
        assert_eq!(list_text("/r", &[], at), empty_project);
        assert_eq!(search_text("/r", "x", 0, &none, at), empty_project);
        assert_eq!(
            search_text("/r", "x", 3, &none, at),
            "No memory of the project at /r matches \"x\" (3 memories searched).\n"
        );
        let unregistered = not_registered("/r");
        assert!(unregistered.contains("not registered"), "{unregistered}");
        assert_ne!(unregistered, empty_project);
    }

    #[test]
    fn the_refusals_and_the_notice_name_the_command_and_the_cause() {
        let root = refuse_excluded("banto memory list", Exclusion::FilesystemRoot);
        assert!(root.starts_with("banto memory list: "), "{root}");
        assert!(root.contains("filesystem root"), "{root}");
        let home = refuse_excluded("banto memory search", Exclusion::HomeWithoutGit);
        assert!(home.contains("home directory"), "{home}");
        assert!(refuse_not_a_directory("banto memory list").contains("working directory"));
        let one = unreadable_notice("banto memory list", Path::new("/d"), 1);
        assert!(
            one.contains("1 file in /d") && one.contains("was left out"),
            "{one}"
        );
        let two = unreadable_notice("banto memory list", Path::new("/d"), 2);
        assert!(
            two.contains("2 files in /d") && two.contains("were left out"),
            "{two}"
        );
    }
}
