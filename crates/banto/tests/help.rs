//! The help pages of `banto`, `banto list`, `banto archive` and `banto unarchive`,
//! rendered by the real binary. In-process rendering from `Cli::command()` was not
//! used: whether it shows the global flags on a subcommand's page the way the binary
//! does is not something this file relies on.

mod common;

use std::collections::BTreeSet;
use std::path::Path;

use banto_core::archiving;
use banto_core::listing::ListedRow;
use banto_core::model::{Activity, AgeBucket};

use common::isolated_command;

const PAGES: [&[&str]; 4] = [&[], &["list"], &["archive"], &["unarchive"]];

/// What `banto <args> <flag>` prints, the flag being `-h` or `--help`.
fn page(args: &[&str], flag: &str) -> String {
    let output = isolated_command().args(args).arg(flag).output().unwrap();
    assert!(output.status.success(), "{args:?} {flag}");
    assert!(output.stderr.is_empty(), "{args:?} {flag}");
    String::from_utf8(output.stdout)
        .unwrap()
        .replace("\r\n", "\n")
}

fn every_page() -> Vec<(String, String)> {
    let mut pages = Vec::new();
    for args in PAGES {
        for flag in ["-h", "--help"] {
            pages.push((format!("banto {} {flag}", args.join(" ")), page(args, flag)));
        }
    }
    pages
}

/// The keys of the JSON a row is printed as, from the real struct.
fn row_keys() -> BTreeSet<String> {
    let row = ListedRow {
        id: String::new(),
        agent: "claude",
        cwd: None,
        archived: false,
        spawned: false,
        title: None,
        activity: "older",
        mtime: 0,
        pinned: false,
        group: None,
        role: None,
    };
    let value = serde_json::to_value(row).unwrap();
    value.as_object().unwrap().keys().cloned().collect()
}

fn outcome_keys() -> BTreeSet<String> {
    let json = archiving::outcome_json(Path::new("db"), &["a".to_string()], &[true]);
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    value.as_object().unwrap().keys().cloned().collect()
}

fn names(text: &str, keys: &BTreeSet<String>) {
    for key in keys {
        assert!(
            text.contains(&format!("\"{key}\"")),
            "the page does not name \"{key}\":\n{text}"
        );
    }
}

fn exit_code_lines(text: &str, codes: &[&str]) {
    for code in codes {
        assert!(
            text.lines().any(|l| l.starts_with(&format!("  {code}  "))),
            "no exit code {code} line:\n{text}"
        );
    }
}

#[test]
fn the_list_page_names_every_row_key_activity_word_and_exit_code() {
    let text = page(&["list"], "--help");
    names(&text, &row_keys());
    names(
        &text,
        &BTreeSet::from(["db_path".into(), "sessions".into()]),
    );
    for activity in [
        Activity::Busy,
        Activity::Waiting,
        Activity::Alive,
        Activity::Idle(AgeBucket::Today),
        Activity::Idle(AgeBucket::ThisWeek),
        Activity::Idle(AgeBucket::Older),
    ] {
        assert!(
            text.contains(&format!("\"{}\"", activity.tag())),
            "the list page does not say what \"{}\" means",
            activity.tag()
        );
    }
    exit_code_lines(&text, &["0", "1", "3", "5"]);
    // The values of "agent" are the products, agy among them, and 5 is the answer that is
    // short because a product could not be read.
    for product in ["\"claude\"", "\"codex\"", "\"agy\""] {
        assert!(text.contains(product), "the list page lacks {product}");
    }
    assert!(text.contains("could not be read"));
    for term in ["brigade", "Director", "Worker", "Goinkyo", "Planner"] {
        assert!(text.contains(term), "the list page does not explain {term}");
    }
    assert!(text.contains("db_path"), "which database was used");
    // Only Claude Code reports busy and waiting: "alive" must not read as idle, and a
    // thread Codex archived is in the plain list and not in the JSON one.
    assert!(text.contains("any live Codex session"));
    assert!(text.contains("`codex archive`"));
    assert!(text.contains("plain `banto list`") || text.contains("Without --json"));
}

#[test]
fn the_archive_pages_name_the_output_the_exit_codes_and_what_they_refuse() {
    for (verb, opposite) in [("archive", "unarchive"), ("unarchive", "archive")] {
        let text = page(&[verb], "--help");
        names(&text, &outcome_keys());
        exit_code_lines(&text, &["0", "1", "2", "3", "4"]);
        assert!(
            text.contains(&format!("banto {opposite}")),
            "{verb}: the undo"
        );
        for needed in [
            "standard input",
            "byte-order mark",
            "CRLF",
            "blank lines",
            "Director",
            "brigade",
            "role \"director\"",
            "busy",
        ] {
            assert!(
                text.contains(needed),
                "banto {verb} --help lacks {needed:?}"
            );
        }
        assert!(text.contains("When the UI shows it"), "{verb}");
        assert!(text.contains("Which database"), "{verb}");
        assert!(
            text.contains("explicitly selected"),
            "{verb}: pane locations"
        );
        assert!(
            text.contains("relative path inside a config"),
            "{verb}: relative config paths"
        );
        // The terms a reader of this page does not need are not on it.
        for term in ["Goinkyo", "Planner"] {
            assert!(!text.contains(term), "banto {verb} --help explains {term}");
        }
    }
}

#[test]
fn the_top_page_is_short_and_complete_for_the_job_in_its_example() {
    for flag in ["-h", "--help"] {
        let text = page(&[], flag);
        assert!(
            text.lines().count() <= 40,
            "{flag}: {} lines",
            text.lines().count()
        );
        for needed in [
            "banto list --help",
            "banto archive --help",
            "banto unarchive --help",
            "banto archive -",
            "banto list --json",
            "\"changed\"",
            "banto unarchive",
            "Director",
            "another shell",
        ] {
            assert!(
                text.contains(needed),
                "banto {flag} lacks {needed:?}:
{text}"
            );
        }
        assert!(
            !text.lines().any(|l| l.trim_start().starts_with("1.")),
            "the example is one pipeline, not numbered steps"
        );
    }
}

/// The example is the one of the OS the binary was built for: a PowerShell reader on
/// Windows has no use for jq, and nobody on macOS or Linux for `ConvertFrom-Json`.
#[test]
fn the_top_page_shows_only_the_example_of_the_os_it_was_built_for() {
    for flag in ["-h", "--help"] {
        let text = page(&[], flag);
        if cfg!(windows) {
            assert!(
                text.contains("PowerShell:"),
                "{flag}:
{text}"
            );
            assert!(text.contains("ConvertFrom-Json"), "{flag}");
            assert!(text.contains("-eq 'older'"), "{flag}");
            assert!(
                !text.contains("jq"),
                "{flag}:
{text}"
            );
            assert!(!text.contains("bash"), "{flag}");
        } else {
            assert!(
                text.contains("bash with jq:"),
                "{flag}:
{text}"
            );
            assert!(text.contains("== \"older\""), "{flag}");
            assert!(
                !text.contains("ConvertFrom-Json"),
                "{flag}:
{text}"
            );
            assert!(!text.contains("PowerShell"), "{flag}");
        }
    }
}

#[test]
fn each_short_page_names_its_own_long_page() {
    for verb in ["list", "archive", "unarchive"] {
        let short = page(&[verb], "-h");
        assert!(
            short.contains(&format!("banto {verb} --help")),
            "banto {verb} -h:\n{short}"
        );
        assert!(
            !short.contains("banto --help"),
            "banto {verb} -h points at the top page for what is on its own"
        );
        let long = page(&[verb], "--help");
        assert!(
            long.len() > short.len(),
            "banto {verb} --help is the long page"
        );
    }
}

#[test]
fn every_page_fits_in_a_narrow_ascii_terminal() {
    for (name, text) in every_page() {
        for line in text.lines() {
            assert!(line.is_ascii(), "{name}: {line:?}");
            assert!(
                line.chars().count() <= 100,
                "{name}: {} columns: {line}",
                line.len()
            );
        }
    }
    assert!(
        page(&[], "-h").starts_with("Resident TUI that lists Claude Code and Codex sessions"),
        "the first line says what banto is"
    );
}

#[test]
fn the_flags_that_matter_are_on_every_page_and_the_internal_ones_are_on_none() {
    for (name, text) in every_page() {
        for shown in ["--config", "--data-dir"] {
            assert!(text.contains(shown), "{name} lacks {shown}");
        }
        for hidden in [
            "--db-path",
            "--parent-config",
            "--parent-no-config",
            "--claude-home",
            "--codex-home",
            "--gemini-home",
            "_mcp",
            "_hook",
        ] {
            assert!(!text.contains(hidden), "{name} shows {hidden}");
        }
        let flag_lines = text
            .lines()
            .filter(|l| l.trim_start().starts_with("--data-dir"))
            .count();
        assert_eq!(flag_lines, 1, "{name}");
        assert!(
            text.contains("db_path"),
            "{name}: --data-dir says which database it decides"
        );
    }
}

#[test]
fn an_option_is_described_on_one_line_in_the_short_pages() {
    // The long `--config` text is in the README's Configuration section; here it is
    // one line, and clap does not wrap (no `wrap_help`), so a long doc comment would
    // print as one long line and the width test above would catch it too.
    for (name, text) in every_page() {
        if !name.ends_with("-h") {
            continue;
        }
        for flag in ["--config", "--data-dir"] {
            let line = text
                .lines()
                .find(|l| l.trim_start().starts_with(flag))
                .unwrap_or_else(|| panic!("{name}: no {flag}"));
            assert!(
                line.contains("  "),
                "{name}: {flag} has its description on its line"
            );
        }
    }
}
