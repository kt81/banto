//! The help pages of `banto`, `banto list`, `banto archive`, `banto unarchive`,
//! `banto memory list`, `banto memory search` and `banto memory sync`,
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

const PAGES: [&[&str]; 7] = [
    &[],
    &["list"],
    &["archive"],
    &["unarchive"],
    &["memory", "list"],
    &["memory", "search"],
    &["memory", "sync"],
];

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
fn the_memory_pages_say_which_project_what_is_printed_and_every_exit_code() {
    for verb in ["list", "search"] {
        let text = page(&["memory", verb], "--help");
        exit_code_lines(&text, &["0", "1", "2", "5"]);
        for needed in [
            "Which project",
            "git repository",
            "linked worktree",
            "Where it reads",
            "--data-dir",
            "creates no file or directory",
            "registers no project",
            "[memory] enabled = false",
            "agent's home",
            "[local_only]",
            "lock file is opened for writing",
            "standard error says how many",
            "not registered",
            "no limit",
        ] {
            assert!(
                text.contains(needed),
                "banto memory {verb} --help lacks {needed:?}:\n{text}"
            );
        }
    }
    assert!(page(&["memory", "list"], "--help").contains("newest first"));
    for flag in ["-h", "--help"] {
        let text = page(&["memory"], flag);
        assert!(text.contains("paste what it prints"), "{flag}:\n{text}");
    }
    let search = page(&["memory", "search"], "--help");
    assert!(search.contains("best first") && search.contains("memory_search"));
    assert!(search.contains("at least one") || search.contains("no word in it"));
    // `banto memory` alone is a usage error that shows what it takes.
    let output = isolated_command().arg("memory").output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.contains("list") && stderr.contains("search"),
        "{stderr}"
    );
}

#[test]
fn the_sync_page_says_what_is_sent_how_to_agree_and_every_exit_code() {
    let text = page(&["memory", "sync"], "--help");
    exit_code_lines(&text, &["0", "1", "2", "3", "5", "6"]);
    for needed in [
        "sync_repository",
        "private",
        "[y/N]",
        "--yes",
        "only after they agree",
        "local_only",
        "looks like it holds a secret",
        "history keeps what is removed",
        "remote_namespace",
        "[memory] enabled = false",
        "memories/sync/",
        "offers to send it back",
        "user.name",
        "On a new machine",
    ] {
        assert!(
            text.contains(needed),
            "banto memory sync --help lacks {needed:?}:\n{text}"
        );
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
            "banto memory list --help",
            "banto memory import",
            "memory import` says how",
            "banto memory search --help",
            "banto memory sync --help",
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
    for verb in [
        "list",
        "archive",
        "unarchive",
        "memory list",
        "memory search",
        "memory sync",
    ] {
        let words: Vec<&str> = verb.split(' ').collect();
        let short = page(&words, "-h");
        assert!(
            short.contains(&format!("banto {verb} --help")),
            "banto {verb} -h:\n{short}"
        );
        assert!(
            !short.contains("banto --help"),
            "banto {verb} -h points at the top page for what is on its own"
        );
        let long = page(&words, "--help");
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
    // The long `--config` text is in `docs/configuration.md`; here it is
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

/// What `banto <args>` prints on standard output, which must have exited 0 and left
/// standard error empty.
fn printed(mut cmd: std::process::Command, what: &str) -> String {
    let output = cmd.output().unwrap();
    assert!(output.status.success(), "{what}: {:?}", output.status);
    assert!(output.stderr.is_empty(), "{what}");
    String::from_utf8(output.stdout)
        .unwrap()
        .replace("\r\n", "\n")
}

/// `banto memory import` is one page, however it is asked for, and it is a page of
/// instructions: it names no option, as the others do, because it takes none.
#[test]
fn the_memory_import_page_is_one_page_and_fits_a_narrow_ascii_terminal() {
    let asked = |args: &[&str]| {
        let mut cmd = isolated_command();
        cmd.args(args);
        printed(cmd, &args.join(" "))
    };
    let text = asked(&["memory", "import"]);
    for other in [
        &["memory", "import", "--help"][..],
        &["memory", "import", "-h"],
        &["memory", "help", "import"],
    ] {
        assert_eq!(asked(other), text, "banto {}", other.join(" "));
    }
    for line in text.lines() {
        assert!(line.is_ascii(), "{line:?}");
        assert!(
            line.chars().count() <= 100,
            "{} columns: {line}",
            line.len()
        );
    }
    let first = text.lines().next().unwrap();
    assert!(
        first.contains("moves nothing") && first.contains("instructions for an AI agent"),
        "{first}"
    );
    // The six steps of the plan, in order, and what a session that has never heard of
    // banto needs to start: which tool, and what to do without it.
    let mut at = 0;
    for step in [
        "\n1. Start",
        "\n2. Find the record",
        "\n3. Sort",
        "\n4. One OK, then the record",
        "\n5. Move a few at a time",
        "\n6. Report",
    ] {
        let found = text[at..]
            .find(step)
            .unwrap_or_else(|| panic!("no {step:?}"));
        at += found + step.len();
    }
    for needed in [
        "memory_save",
        "[memory]",
        "enabled = true",
        "banto agy install",
        "Director",
        "banto memory list",
    ] {
        assert!(text.contains(needed), "the page lacks {needed:?}");
    }
}

/// The page is chosen before the config is read, so a `config.toml` that cannot be
/// parsed or is not there changes nothing, and nothing is created.
#[test]
fn the_memory_import_page_does_not_read_the_config_or_write_anything() {
    let dir = tempfile::tempdir().unwrap();
    let broken = dir.path().join("config.toml");
    std::fs::write(&broken, "this is = not toml [").unwrap();
    let data = dir.path().join("data");
    let page = {
        let mut cmd = isolated_command();
        cmd.args(["memory", "import"]);
        printed(cmd, "no config")
    };
    let runs: [(&str, Vec<&std::ffi::OsStr>, Option<&Path>); 3] = [
        (
            "--config",
            vec!["--config".as_ref(), broken.as_os_str()],
            None,
        ),
        ("BANTO_CONFIG", vec![], Some(&broken)),
        (
            "a missing --config",
            vec!["--config".as_ref(), "does-not-exist.toml".as_ref()],
            None,
        ),
    ];
    for (what, flags, env_config) in runs {
        let mut cmd = isolated_command();
        cmd.args(flags)
            .arg("--data-dir")
            .arg(&data)
            .args(["memory", "import"])
            .current_dir(dir.path());
        if let Some(config) = env_config {
            cmd.env("BANTO_CONFIG", config);
        }
        assert_eq!(printed(cmd, what), page, "{what}");
    }
    assert!(!data.exists(), "the page created the data directory");
    assert_eq!(
        std::fs::read_to_string(&broken).unwrap(),
        "this is = not toml ["
    );
    // The same broken file stops a command that does read the config.
    let output = isolated_command()
        .arg("--config")
        .arg(&broken)
        .arg("list")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
}

/// `import` takes no argument, and the usage error is clap's, not the page.
#[test]
fn memory_import_with_an_argument_is_a_usage_error() {
    let output = isolated_command()
        .args(["memory", "import", "somewhere"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
}
