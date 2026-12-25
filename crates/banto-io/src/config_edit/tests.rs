use banto_core::config::{PlanReviewerSetting, WorkerAgentSetting};

use super::*;
use crate::config::load;

fn text(table: &[&'static str], key: &'static str, value: &str) -> Setting {
    Setting {
        table: table.to_vec(),
        key,
        value: SettingValue::Text(value.to_string()),
    }
}

fn flag(table: &[&'static str], key: &'static str, value: bool) -> Setting {
    Setting {
        table: table.to_vec(),
        key,
        value: SettingValue::Flag(value),
    }
}

/// One setting of each place a key can go: top level, a table, a product's
/// table, another product's, and a second section.
fn all_five() -> Vec<Setting> {
    vec![
        text(&[], "agents", "codex"),
        text(&["brigade"], "worker_agent", "select"),
        text(&["brigade", "claude"], "worker_model", "opus"),
        text(&["brigade", "codex"], "worker_effort", "high"),
        flag(&["memory"], "enabled", true),
    ]
}

/// What a caller does to the config it loaded, for the keys used here.
fn applied(mut config: Config, settings: &[Setting]) -> Config {
    for setting in settings {
        let said = match &setting.value {
            SettingValue::Text(text) => text.clone(),
            SettingValue::Flag(flag) => flag.to_string(),
        };
        match (setting.table.join(".").as_str(), setting.key) {
            ("", "agents") => config.agents = said,
            ("", "default_agent") => {
                assert_eq!(said, "codex");
                config.default_agent = Some(banto_core::model::AgentKind::Codex);
            }
            ("brigade", "worker_agent") => {
                assert_eq!(said, "select");
                config.brigade.worker_agent = WorkerAgentSetting::Select;
            }
            ("brigade", "plan_reviewer") => {
                config.brigade.plan_reviewer = PlanReviewerSetting::Crit;
            }
            ("brigade.claude", "worker_model") => config.brigade.claude.worker_model = Some(said),
            ("brigade.codex", "worker_effort") => config.brigade.codex.worker_effort = Some(said),
            ("memory", "enabled") => config.memory.enabled = said == "true",
            ("memory", "sync_repository") => config.memory.sync_repository = Some(said),
            other => panic!("no such key in this test: {other:?}"),
        }
    }
    config
}

struct File {
    _dir: tempfile::TempDir,
    path: PathBuf,
}

fn file(content: Option<&str>) -> File {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    if let Some(content) = content {
        fs::write(&path, content).unwrap();
    }
    File { _dir: dir, path }
}

fn prepared(path: &Path, settings: &[Setting]) -> Result<Prepared, PrepareError> {
    let expected = applied(load(path).unwrap_or_default(), settings);
    prepare(path, settings, &expected, "made by a test\n\nsecond part")
}

/// The text written for `content` and `settings`, taken from the file.
fn written(content: Option<&str>, settings: &[Setting]) -> String {
    let file = file(content);
    let Prepared::Write(edit) = prepared(&file.path, settings).unwrap() else {
        panic!("nothing to write");
    };
    edit.write().unwrap();
    let written = fs::read_to_string(&file.path).unwrap();
    assert_eq!(written, edit.text());
    written
}

fn by_hand(content: &str, settings: &[Setting]) -> ByHand {
    let file = file(Some(content));
    let error = prepared(&file.path, settings).unwrap_err();
    assert_eq!(fs::read_to_string(&file.path).unwrap(), content);
    match error {
        PrepareError::ByHand(by_hand) => by_hand,
        other => panic!("{other}"),
    }
}

const FIVE: &str = "agents = \"codex\"

[brigade]
worker_agent = \"select\"

[brigade.claude]
worker_model = \"opus\"

[brigade.codex]
worker_effort = \"high\"

[memory]
enabled = true
";

const HEADER: &str = "# made by a test\n#\n# second part\n\n";

#[test]
fn a_missing_file_gets_the_header_and_every_setting() {
    assert_eq!(written(None, &all_five()), format!("{HEADER}{FIVE}"));
}

#[test]
fn a_missing_file_in_a_missing_directory_is_made() {
    let file = file(None);
    let path = file.path.with_file_name("new").join("config.toml");
    let Prepared::Write(edit) = prepared(&path, &all_five()).unwrap() else {
        panic!("nothing to write");
    };
    assert!(edit.is_new());
    edit.write().unwrap();
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        format!("{HEADER}{FIVE}")
    );
}

#[test]
fn an_empty_file_is_filled_without_the_header() {
    assert_eq!(written(Some(""), &all_five()), FIVE);
}

#[test]
fn top_level_keys_go_below_a_file_of_comments_alone() {
    assert_eq!(
        written(Some("# mine\n# still mine\n"), &all_five()),
        "# mine
# still mine

agents = \"codex\"

[brigade]
worker_agent = \"select\"

[brigade.claude]
worker_model = \"opus\"

[brigade.codex]
worker_effort = \"high\"

[memory]
enabled = true
"
    );
}

#[test]
fn a_last_line_without_a_newline_is_kept() {
    assert_eq!(
        written(
            Some("[memory]\nenabled = true"),
            &[text(&["memory"], "sync_repository", "url")]
        ),
        "[memory]\nenabled = true\nsync_repository = \"url\"\n"
    );
}

#[test]
fn a_crlf_file_stays_crlf() {
    assert_eq!(
        written(
            Some("# h\r\n[memory]\r\nenabled = false # off\r\n"),
            &[
                flag(&["memory"], "enabled", true),
                text(&["brigade", "claude"], "worker_model", "opus"),
            ]
        ),
        "# h\r\n[memory]\r\nenabled = true # off\r\n\r\n[brigade.claude]\r\nworker_model = \"opus\"\r\n"
    );
}

#[test]
fn a_byte_order_mark_stays() {
    assert_eq!(
        written(
            Some("\u{feff}[memory]\nenabled = false\n"),
            &[flag(&["memory"], "enabled", true)]
        ),
        "\u{feff}[memory]\nenabled = true\n"
    );
}

#[test]
fn a_top_level_key_goes_below_the_header_comment() {
    assert_eq!(
        written(
            Some("# head\n# more\n\n[brigade]\nworkers = 2 # two\n"),
            &[text(&[], "agents", "codex")]
        ),
        "# head\n# more\n\nagents = \"codex\"\n\n[brigade]\nworkers = 2 # two\n"
    );
}

#[test]
fn a_comment_directly_above_a_table_stays_with_it() {
    let setting = [text(&[], "agents", "codex")];
    assert_eq!(
        written(Some("# the brigade\n[brigade]\nworkers = 2\n"), &setting),
        "agents = \"codex\"\n\n# the brigade\n[brigade]\nworkers = 2\n"
    );
    assert_eq!(
        written(
            Some("# head\n\n# the brigade\n[brigade]\nworkers = 2\n"),
            &setting
        ),
        "# head\n\nagents = \"codex\"\n\n# the brigade\n[brigade]\nworkers = 2\n"
    );
}

#[test]
fn a_top_level_key_is_added_to_a_file_with_a_byte_order_mark_and_none() {
    let setting = [text(&[], "agents", "codex")];
    assert_eq!(
        written(Some("\u{feff}[brigade]\nworkers = 2\n"), &setting),
        "\u{feff}agents = \"codex\"\n\n[brigade]\nworkers = 2\n"
    );
    assert_eq!(
        written(Some("\u{feff}# head\r\n\r\n[brigade]\r\n"), &setting),
        "\u{feff}# head\r\n\r\nagents = \"codex\"\r\n\r\n[brigade]\r\n"
    );
}

#[test]
fn a_missing_heading_above_a_product_table_is_appended() {
    assert_eq!(
        written(
            Some("[brigade.claude]\nworker_model = \"sonnet\" # cheap\n"),
            &[
                text(&["brigade"], "worker_agent", "select"),
                text(&["brigade", "claude"], "worker_model", "opus"),
            ]
        ),
        "[brigade.claude]\nworker_model = \"opus\" # cheap\n\n[brigade]\nworker_agent = \"select\"\n"
    );
}

#[test]
fn a_missing_table_is_appended() {
    assert_eq!(
        written(
            Some("[keys]\nprefix = \"C-b\"\n"),
            &[flag(&["memory"], "enabled", true)]
        ),
        "[keys]\nprefix = \"C-b\"\n\n[memory]\nenabled = true\n"
    );
}

#[test]
fn a_key_joins_a_table_that_is_followed_by_another() {
    assert_eq!(
        written(
            Some("[memory]\nsync_repository = \"x\"\n\n[keys]\nprefix = \"C-b\"\n"),
            &[flag(&["memory"], "enabled", true)]
        ),
        "[memory]\nsync_repository = \"x\"\nenabled = true\n\n[keys]\nprefix = \"C-b\"\n"
    );
}

#[test]
fn comments_around_tables_stay_where_they_are() {
    let original = "# top

# about brigades
[brigade]
# how many
workers = 2

[brigade.claude]
# worker_model = \"sonnet\"

# about memory
[memory]
# off
enabled = false   # for now

# trailing notes
";
    assert_eq!(
        written(Some(original), &all_five()),
        "# top

agents = \"codex\"

# about brigades
[brigade]
# how many
workers = 2
worker_agent = \"select\"

[brigade.claude]
worker_model = \"opus\"
# worker_model = \"sonnet\"

# about memory
[memory]
# off
enabled = true   # for now

# trailing notes

[brigade.codex]
worker_effort = \"high\"
"
    );
}

#[test]
fn indentation_and_spacing_of_a_changed_line_stay() {
    assert_eq!(
        written(
            Some("  [brigade]\n    workers = 2\n\tworker_agent=\"inherit\"   #  spaced\n"),
            &[text(&["brigade"], "worker_agent", "select")]
        ),
        "  [brigade]\n    workers = 2\n\tworker_agent=\"select\"   #  spaced\n"
    );
}

#[test]
fn old_flat_keys_stay_and_the_product_table_is_added() {
    assert_eq!(
        written(
            Some("[brigade]\nworker_model = \"haiku\"\ngoinkyo_model = \"x\"\n"),
            &[text(&["brigade", "claude"], "worker_model", "opus")]
        ),
        "[brigade]\nworker_model = \"haiku\"\ngoinkyo_model = \"x\"\n\n[brigade.claude]\nworker_model = \"opus\"\n"
    );
}

#[test]
fn dotted_keys_are_edited_and_extended() {
    assert_eq!(
        written(
            Some("memory.enabled = false\nbrigade.claude.worker_model = \"sonnet\"\n"),
            &all_five()
        ),
        "memory.enabled = true
brigade.claude.worker_model = \"opus\"
brigade.worker_agent = \"select\"
agents = \"codex\"

[brigade.codex]
worker_effort = \"high\"
"
    );
}

#[test]
fn a_dotted_key_under_a_heading_is_edited() {
    assert_eq!(
        written(
            Some("[brigade]\nclaude.worker_model = \"sonnet\"\n"),
            &[
                text(&["brigade", "claude"], "worker_model", "opus"),
                text(&["brigade"], "plan_reviewer", "crit"),
            ]
        ),
        "[brigade]\nclaude.worker_model = \"opus\"\nplan_reviewer = \"crit\"\n"
    );
}

#[test]
fn an_inline_table_on_the_way_is_left_to_the_operator() {
    let given = by_hand(
        "memory = { enabled = false }\n",
        &[
            flag(&["memory"], "enabled", true),
            text(&["brigade", "claude"], "worker_model", "opus"),
        ],
    );
    assert_eq!(
        given.why,
        "`memory` is not written as a table with its own lines"
    );
    assert_eq!(
        given.lines,
        "# Where the file has the table already, put the keys in it, not under a
# second heading:
[memory]
enabled = true

[brigade.claude]
worker_model = \"opus\"
"
    );
}

#[test]
fn mixed_line_endings_are_left_to_the_operator() {
    let given = by_hand(
        "[memory]\r\nenabled = false\n# lone\n",
        &[flag(&["memory"], "enabled", true)],
    );
    assert_eq!(
        given.why,
        "editing the file would change lines that are not being set"
    );
}

#[test]
fn a_text_that_would_not_load_as_expected_writes_nothing() {
    let content = "[memory]\nenabled = false\n";
    let file = file(Some(content));
    let settings = [flag(&["memory"], "enabled", true)];
    let error = prepare(&file.path, &settings, &Config::default(), "").unwrap_err();
    assert!(matches!(error, PrepareError::ByHand(_)), "{error}");
    assert_eq!(fs::read_to_string(&file.path).unwrap(), content);
}

#[test]
fn the_line_check_sees_a_lost_or_moved_line() {
    assert!(keeps_lines("a\n# c\nb\n", "a\nnew\n# c\nb\n", &[]));
    assert!(!keeps_lines("a\n# c\nb\n", "a\nb\n", &[]));
    assert!(!keeps_lines("a\n# c\nb\n", "# c\na\nb\n", &[]));
    assert!(!keeps_lines("a\r\n", "a\n", &[]));
    let changed = 1..2;
    assert!(keeps_lines(
        "a\nb\nc\n",
        "a\nB\nc\n",
        std::slice::from_ref(&changed)
    ));
}

#[test]
fn a_broken_file_gives_the_error_startup_gives_and_is_left_alone() {
    let content = "[memory]\nenabled = maybe\n";
    let file = file(Some(content));
    let error = prepared(&file.path, &[flag(&["memory"], "enabled", true)]).unwrap_err();
    let PrepareError::Config(error) = error else {
        panic!("{error}");
    };
    assert_eq!(error.reason(), load(&file.path).unwrap_err().reason());
    assert_eq!(fs::read_to_string(&file.path).unwrap(), content);
}

#[test]
fn a_file_that_already_says_so_is_unchanged() {
    let file = file(Some("[memory]\nenabled = true\n"));
    for settings in [&[flag(&["memory"], "enabled", true)][..], &[]] {
        assert!(matches!(
            prepared(&file.path, settings).unwrap(),
            Prepared::Unchanged
        ));
    }
}

#[test]
fn changes_name_the_value_before_and_after() {
    let file = file(Some(
        "[brigade.claude]\nworker_model = 'sonnet' # cheap\n[memory]\nenabled = true\n",
    ));
    let settings = [
        text(&["brigade", "claude"], "worker_model", "opus"),
        flag(&["memory"], "enabled", true),
        text(&["memory"], "sync_repository", "url"),
    ];
    let Prepared::Write(edit) = prepared(&file.path, &settings).unwrap() else {
        panic!("nothing to write");
    };
    assert_eq!(
        edit.changes(),
        [
            Change {
                table: vec!["brigade", "claude"],
                key: "worker_model",
                before: Some("'sonnet'".to_string()),
                after: "\"opus\"".to_string(),
            },
            Change {
                table: vec!["memory"],
                key: "sync_repository",
                before: None,
                after: "\"url\"".to_string(),
            },
        ]
    );
    assert!(!edit.is_new());
}

#[test]
fn a_file_changed_while_waiting_is_not_written_over() {
    for before in [Some("[memory]\nenabled = false\n"), None] {
        let file = file(before);
        let Prepared::Write(edit) =
            prepared(&file.path, &[flag(&["memory"], "enabled", true)]).unwrap()
        else {
            panic!("nothing to write");
        };
        fs::write(&file.path, "# somebody else\n").unwrap();
        assert!(matches!(edit.write(), Err(WriteError::Changed)));
        assert_eq!(fs::read_to_string(&file.path).unwrap(), "# somebody else\n");
    }
}

/// `false` where the link could not be made: Windows needs a privilege for it.
fn symlink(to: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(to, link);
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_file(to, link);
    made.is_ok()
}

#[test]
fn a_symlink_stays_and_the_file_it_leads_to_is_written() {
    for target_exists in [true, false] {
        let file = file(None);
        let dir = file.path.parent().unwrap();
        fs::create_dir(dir.join("dotfiles")).unwrap();
        let real = dir.join("dotfiles").join("banto.toml");
        if target_exists {
            fs::write(&real, "# mine\n[memory]\nenabled = false\n").unwrap();
        }
        // Relative, and through a second link.
        let middle = dir.join("middle.toml");
        if !symlink(&Path::new("dotfiles").join("banto.toml"), &middle)
            || !symlink(&middle, &file.path)
        {
            return;
        }
        let Prepared::Write(edit) =
            prepared(&file.path, &[flag(&["memory"], "enabled", true)]).unwrap()
        else {
            panic!("nothing to write");
        };
        assert_eq!(edit.path(), file.path);
        assert_eq!(edit.target(), real);
        edit.write().unwrap();
        assert!(fs::symlink_metadata(&file.path).unwrap().is_symlink());
        assert!(fs::symlink_metadata(&middle).unwrap().is_symlink());
        assert_eq!(fs::read_to_string(&real).unwrap(), edit.text());
    }
}

#[cfg(unix)]
#[test]
fn the_files_permissions_stay() {
    use std::os::unix::fs::PermissionsExt;

    for mode in [0o600, 0o640, 0o400] {
        let file = file(Some("[memory]\nenabled = false\n"));
        fs::set_permissions(&file.path, fs::Permissions::from_mode(mode)).unwrap();
        let Prepared::Write(edit) =
            prepared(&file.path, &[flag(&["memory"], "enabled", true)]).unwrap()
        else {
            panic!("nothing to write");
        };
        edit.write().unwrap();
        let after = fs::metadata(&file.path).unwrap().permissions().mode();
        assert_eq!(after & 0o777, mode);
    }
}

#[test]
fn a_top_level_key_to_set_by_hand_is_said_to_go_above_the_tables() {
    let given = by_hand(
        "memory = { enabled = false }\n",
        &[
            text(&[], "default_agent", "codex"),
            flag(&["memory"], "enabled", true),
        ],
    );
    assert!(
        given.lines.starts_with(
            "# Above the first [table] of the file:\ndefault_agent = \"codex\"\n\n# Where"
        ),
        "{}",
        given.lines
    );
}
