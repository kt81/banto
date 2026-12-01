//! `~` in the paths banto reads: which inputs expand it, which are left alone,
//! what a guard sees once it is expanded, and what happens with no home known.
//! Every location is inside a temp dir.

use super::resolution_tests::{Machine, resolved};
use super::*;

fn refusal(inputs: &Inputs) -> String {
    format!("{:#}", resolve(inputs, Strictness::Strict).unwrap_err())
}

#[test]
fn a_tilde_in_each_path_key_of_the_config_is_the_home() {
    let m = Machine::new();
    m.write(
        "cwd/conf.toml",
        "claude_home = \"~/claude work\"\ncodex_home = \"~/codex work\"\n\
         db_path = \"~/db/banto.db\"\ndata_dir = \"~/data\"\n\
         [agent_binaries]\nclaude = \"~/bin/claude\"\ncodex = \"codex\"\n",
    );
    let mut inputs = m.inputs();
    inputs.cli_config = Some(PathBuf::from("conf.toml"));
    let (config, r) = resolve(&inputs, Strictness::Strict).unwrap();
    let home = m.path("home");
    assert_eq!(r.claude_home, Some(home.join("claude work")));
    assert_eq!(r.codex_home, Some(home.join("codex work")));
    assert_eq!(r.db_path, Some(home.join("db/banto.db")));
    assert_eq!(r.data_dir, Some(home.join("data")));
    assert_eq!(config.agent_binaries.claude, Some(home.join("bin/claude")));
    // A bare name is a `PATH` lookup and has to stay one.
    assert_eq!(config.agent_binaries.codex, Some(PathBuf::from("codex")));
}

#[test]
fn a_tilde_in_each_path_flag_and_banto_variable_is_the_home() {
    let m = Machine::new();
    let home = m.path("home");
    m.write("home/c.toml", "");

    let mut inputs = m.inputs();
    inputs.cli_claude_home = Some(PathBuf::from("~/ch"));
    inputs.cli_codex_home = Some(PathBuf::from("~/xh"));
    inputs.cli_db_path = Some(PathBuf::from("~/db.sqlite"));
    inputs.cli_data_dir = Some(PathBuf::from("~/dd"));
    let r = resolved(&inputs);
    assert_eq!(r.claude_home, Some(home.join("ch")));
    assert_eq!(r.codex_home, Some(home.join("xh")));
    assert_eq!(r.db_path, Some(home.join("db.sqlite")));
    assert_eq!(r.data_dir, Some(home.join("dd")));

    let mut inputs = m.inputs();
    inputs.cli_config = Some(PathBuf::from("~/c.toml"));
    assert_eq!(
        resolved(&inputs).config_file,
        ConfigFile::File(home.join("c.toml"))
    );

    let mut inputs = m.inputs();
    inputs.env.banto_config = Some(PathBuf::from("~/c.toml"));
    assert_eq!(
        resolved(&inputs).config_file,
        ConfigFile::File(home.join("c.toml"))
    );

    let mut inputs = m.inputs();
    inputs.env.banto_data_dir = Some(PathBuf::from("~/dd"));
    assert_eq!(resolved(&inputs).data_dir, Some(home.join("dd")));
}

/// `\` is a separator where Windows reads one, and an ordinary character in a
/// name everywhere else, as for the new-session dialog.
#[test]
fn a_backslash_after_the_tilde_is_a_separator_only_where_it_is_one() {
    let m = Machine::new();
    let mut inputs = m.inputs();
    inputs.cli_data_dir = Some(PathBuf::from("~\\x"));
    let expected = if cfg!(windows) {
        m.path("home").join("x")
    } else {
        m.path("cwd").join("~\\x")
    };
    assert_eq!(resolved(&inputs).data_dir, Some(expected));
}

#[test]
fn what_is_not_a_home_spelling_stays_as_written_and_is_made_absolute_as_before() {
    let m = Machine::new();
    let mut inputs = m.inputs();
    inputs.cli_data_dir = Some(PathBuf::from("~me/x"));
    assert_eq!(resolved(&inputs).data_dir, Some(m.path("cwd/~me/x")));
    // The escape for a directory really named `~`.
    inputs.cli_data_dir = Some(PathBuf::from("./~/x"));
    assert_eq!(resolved(&inputs).data_dir, Some(m.path("cwd/~/x")));
    inputs.cli_data_dir = Some(PathBuf::from("a/~/x"));
    assert_eq!(resolved(&inputs).data_dir, Some(m.path("cwd/a/~/x")));
}

/// The agents read `CLAUDE_CONFIG_DIR` as it is, and banto has to see the home
/// the agent sees; `XDG_CONFIG_HOME` is the platform's.
#[test]
fn the_agents_variables_and_xdg_config_home_are_not_expanded() {
    let m = Machine::new();
    let mut inputs = m.inputs();
    inputs.env.claude_config_dir = Some("~/agent".to_string());
    inputs.env.codex_home = Some("~/agent-codex".to_string());
    let r = resolved(&inputs);
    assert_eq!(r.claude_home, Some(m.path("cwd/~/agent")));
    assert_eq!(r.codex_home, Some(m.path("cwd/~/agent-codex")));

    m.write("cwd/~/xdg/banto/config.toml", "");
    let mut inputs = m.inputs();
    inputs.env.xdg_config_home = Some(PathBuf::from("~/xdg"));
    assert_eq!(
        resolved(&inputs).config_file,
        ConfigFile::File(m.path("cwd/~/xdg/banto/config.toml"))
    );
}

/// Before expansion `claude_home = "~/.claude-work"` was the directory `~` under
/// the working directory, so the guard compared a data directory in the real
/// Claude home against the wrong place and let it through.
#[test]
fn a_claude_home_written_with_a_tilde_is_the_one_the_guard_protects() {
    let m = Machine::new();
    m.write("cwd/conf.toml", "claude_home = \"~/.claude-work\"\n");
    let mut inputs = m.inputs();
    inputs.cli_config = Some(PathBuf::from("conf.toml"));
    inputs.cli_data_dir = Some(m.path("home/.claude-work/banto"));
    let message = refusal(&inputs);
    assert!(message.contains("inside the Claude home"), "{message}");
}

/// Before expansion `data_dir = "~/.claude/banto"` was `<cwd>/~/.claude/banto`
/// and nothing was inside the default Claude home but the operator's meaning.
#[test]
fn a_data_dir_written_with_a_tilde_into_an_agent_home_is_refused() {
    let m = Machine::new();
    m.write("cwd/conf.toml", "data_dir = \"~/.claude/banto\"\n");
    let mut inputs = m.inputs();
    inputs.cli_config = Some(PathBuf::from("conf.toml"));
    let message = refusal(&inputs);
    assert!(message.contains("the config key `data_dir`"), "{message}");
    assert!(message.contains("inside the Claude home"), "{message}");

    // Through the variable and the flag too.
    let mut inputs = m.inputs();
    inputs.env.banto_data_dir = Some(PathBuf::from("~/.codex/banto"));
    let message = refusal(&inputs);
    assert!(message.contains("`BANTO_DATA_DIR`"), "{message}");
    assert!(message.contains("inside the Codex home"), "{message}");
}

#[test]
fn with_no_home_known_a_strict_resolution_refuses_a_tilde_and_says_where_it_was_written() {
    let m = Machine::new();
    let mut inputs = m.inputs();
    inputs.env.home = None;

    inputs.cli_data_dir = Some(PathBuf::from("~/x"));
    let message = refusal(&inputs);
    assert!(message.contains("`--data-dir`"), "{message}");
    assert!(message.contains("`./~/x`"), "{message}");

    inputs.cli_data_dir = None;
    inputs.env.banto_data_dir = Some(PathBuf::from("~/x"));
    let message = refusal(&inputs);
    assert!(message.contains("`BANTO_DATA_DIR`"), "{message}");

    inputs.env.banto_data_dir = None;
    m.write("cwd/conf.toml", "data_dir = \"~/x\"\n");
    inputs.cli_config = Some(PathBuf::from("conf.toml"));
    let message = refusal(&inputs);
    assert!(message.contains("the config key `data_dir`"), "{message}");
    assert!(message.contains("conf.toml"), "{message}");

    // The escape works without a home, since it is no home spelling.
    m.write("cwd/conf.toml", "data_dir = \"./~/x\"\n");
    assert_eq!(resolved(&inputs).data_dir, Some(m.path("cwd/~/x")));
}

/// The hook must never fail the operator's own agent: a `~` it cannot read is a
/// key or variable that was not set, and never `<cwd>/~/x`.
#[test]
fn with_no_home_known_a_lenient_resolution_takes_a_tilde_as_absent() {
    let m = Machine::new();
    let mut inputs = m.inputs();
    inputs.env.home = None;

    m.write(
        "cwd/conf.toml",
        "data_dir = \"~/x\"\ndb_path = \"~/y.db\"\n[agent_binaries]\ncodex = \"~/codex\"\n",
    );
    inputs.cli_config = Some(PathBuf::from("conf.toml"));
    let (config, r) = resolve(&inputs, Strictness::Lenient).unwrap();
    assert_eq!(r.data_dir, Some(m.path("platform")));
    assert_eq!(r.db_path, Some(m.path("platform/banto.db")));
    assert_eq!(config.agent_binaries.codex, None);

    inputs.cli_config = None;
    inputs.env.banto_data_dir = Some(PathBuf::from("~/x"));
    let (_, r) = resolve(&inputs, Strictness::Lenient).unwrap();
    assert_eq!(r.data_dir, Some(m.path("platform")));
}

/// A path that is not text is not read as a `~` spelling.
#[cfg(unix)]
#[test]
fn a_path_that_is_not_utf8_is_left_as_written() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    let m = Machine::new();
    let raw = PathBuf::from(OsString::from_vec(b"~/\xff".to_vec()));
    let mut inputs = m.inputs();
    inputs.cli_data_dir = Some(raw.clone());
    assert_eq!(resolved(&inputs).data_dir, Some(m.path("cwd").join(raw)));
}
