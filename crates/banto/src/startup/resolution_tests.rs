//! The resolution itself: what wins over what, what becomes absolute, and what
//! a parent's hand-off does and does not change. Every location is inside a
//! temp dir.

use clap::Parser;

use super::*;
use crate::Cli;

pub(super) struct Machine {
    _tmp: tempfile::TempDir,
    pub(super) root: PathBuf,
}

impl Machine {
    pub(super) fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        Self {
            root: tmp.path().to_path_buf(),
            _tmp: tmp,
        }
    }

    pub(super) fn path(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    pub(super) fn write(&self, relative: &str, text: &str) -> PathBuf {
        let path = self.path(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }

    fn env(&self) -> Env {
        Env {
            home: Some(self.path("home")),
            default_config: Some(self.path("platform/config.toml")),
            data_dir: Some(self.path("platform")),
            ..Env::default()
        }
    }

    pub(super) fn inputs(&self) -> Inputs {
        Inputs {
            env: self.env(),
            cwd: Some(self.path("cwd")),
            ..Inputs::default()
        }
    }
}

pub(super) fn resolved(inputs: &Inputs) -> Resolved {
    resolve(inputs, Strictness::Strict).unwrap().1
}

#[test]
fn the_config_search_order_is_flag_then_environment_then_xdg_then_home_then_the_platform() {
    let m = Machine::new();
    let flag = m.write("flag.toml", "");
    let env = m.write("env.toml", "");
    m.write("xdg/banto/config.toml", "");
    m.write("home/.config/banto/config.toml", "");

    let mut inputs = m.inputs();
    inputs.env.xdg_config_home = Some(m.path("xdg"));
    inputs.env.banto_config = Some(env.clone());
    inputs.cli_config = Some(flag.clone());
    assert_eq!(resolved(&inputs).config_file, ConfigFile::File(flag));

    inputs.cli_config = None;
    assert_eq!(resolved(&inputs).config_file, ConfigFile::File(env));

    inputs.env.banto_config = None;
    assert_eq!(
        resolved(&inputs).config_file,
        ConfigFile::File(m.path("xdg/banto/config.toml"))
    );

    inputs.env.xdg_config_home = None;
    assert_eq!(
        resolved(&inputs).config_file,
        ConfigFile::File(m.path("home/.config/banto/config.toml"))
    );

    std::fs::remove_file(m.path("home/.config/banto/config.toml")).unwrap();
    assert_eq!(
        resolved(&inputs).config_file,
        ConfigFile::File(m.path("platform/config.toml"))
    );

    inputs.env.default_config = None;
    assert_eq!(resolved(&inputs).config_file, ConfigFile::None);
}

#[test]
fn an_explicit_config_that_is_missing_is_an_error_unless_the_resolution_is_lenient() {
    let m = Machine::new();
    let mut inputs = m.inputs();
    inputs.cli_config = Some(PathBuf::from("no/such.toml"));
    assert!(resolve(&inputs, Strictness::Strict).is_err());
    let (config, resolved) = resolve(&inputs, Strictness::Lenient).unwrap();
    assert_eq!(config, Config::default());
    assert_eq!(
        resolved.config_file,
        ConfigFile::File(m.path("cwd/no/such.toml"))
    );
}

#[test]
fn relative_inputs_mean_the_directory_the_process_started_in() {
    let m = Machine::new();
    m.write("cwd/conf.toml", "db_path = \"data/banto.db\"\n");
    let mut inputs = m.inputs();
    inputs.cli_config = Some(PathBuf::from("conf.toml"));
    let r = resolved(&inputs);
    assert_eq!(r.config_file, ConfigFile::File(m.path("cwd/conf.toml")));
    assert_eq!(r.db_path, Some(m.path("cwd/data/banto.db")));
    assert_eq!(r.claude_home, Some(m.path("home/.claude")));
    assert_eq!(r.codex_home, Some(m.path("home/.codex")));

    // An absolute value is left alone.
    inputs.cli_claude_home = Some(m.path("elsewhere"));
    assert_eq!(resolved(&inputs).claude_home, Some(m.path("elsewhere")));
}

#[test]
fn homes_database_and_config_each_keep_their_priority_order() {
    let m = Machine::new();
    m.write("cwd/conf.toml", "db_path = \"from-config.db\"\n");
    let mut inputs = m.inputs();
    inputs.env.claude_config_dir = Some("env-claude".to_string());
    inputs.env.codex_home = Some("env-codex".to_string());

    // Nothing in the config: the environment's variables, then the home's dot-dir.
    let r = resolved(&inputs);
    assert_eq!(r.claude_home, Some(m.path("cwd/env-claude")));
    assert_eq!(r.codex_home, Some(m.path("cwd/env-codex")));
    assert_eq!(r.db_path, Some(m.path("platform/banto.db")));
    inputs.env.claude_config_dir = None;
    inputs.env.codex_home = None;
    let r = resolved(&inputs);
    assert_eq!(r.claude_home, Some(m.path("home/.claude")));
    assert_eq!(r.codex_home, Some(m.path("home/.codex")));

    // The config chooses the database; an internal hand-off chooses both.
    inputs.env.claude_config_dir = Some("env-claude".to_string());
    inputs.cli_config = Some(PathBuf::from("conf.toml"));
    let r = resolved(&inputs);
    assert_eq!(r.claude_home, Some(m.path("cwd/env-claude")));
    assert_eq!(r.db_path, Some(m.path("cwd/from-config.db")));
    inputs.cli_claude_home = Some(m.path("flag-claude"));
    inputs.cli_db_path = Some(m.path("flag.db"));
    let r = resolved(&inputs);
    assert_eq!(r.claude_home, Some(m.path("flag-claude")));
    assert_eq!(r.db_path, Some(m.path("flag.db")));
}

#[test]
fn what_a_parent_handed_over_beats_the_search_and_the_environment() {
    let m = Machine::new();
    let parents = m.write("parent.toml", "db_path = \"parent.db\"\n");
    m.write("env.toml", "db_path = \"env.db\"\n");
    let mut inputs = m.inputs();
    inputs.env.banto_config = Some(m.path("env.toml"));
    inputs.parent_config = Some(parents.clone());
    let r = resolved(&inputs);
    assert_eq!(r.config_file, ConfigFile::File(parents));
    assert_eq!(r.db_path, Some(m.path("cwd/parent.db")));

    // "No config" is as final: the environment's file is not consulted.
    inputs.parent_config = None;
    inputs.parent_no_config = true;
    let (config, r) = resolve(&inputs, Strictness::Strict).unwrap();
    assert_eq!(r.config_file, ConfigFile::None);
    assert_eq!(config, Config::default());
    // A parent passes the database and the data directory it has; one handed over
    // without them had none, so this child finds none for itself.
    assert_eq!(r.db_path, None);
    assert_eq!(r.data_dir, None);
}

#[test]
fn a_child_started_without_the_hand_off_resolves_for_itself_as_before() {
    let m = Machine::new();
    // A hand-run `banto _mcp`, or an MCP config an older banto wrote: no flags.
    let cli =
        Cli::try_parse_from(["banto", "_mcp", "--brigade", "1", "--member", "worker-1"]).unwrap();
    assert!(cli.parent_config.is_none() && !cli.parent_no_config && cli.db_path.is_none());
    let r = resolved(&m.inputs());
    assert_eq!(
        r.config_file,
        ConfigFile::File(m.path("platform/config.toml"))
    );
    assert_eq!(r.db_path, Some(m.path("platform/banto.db")));
}

#[test]
fn a_hook_without_the_variables_resolves_for_itself_and_empty_ones_change_nothing() {
    let m = Machine::new();
    let mut inputs = m.inputs();
    // Only the identity banto always set.
    inputs.apply_parent_env(|key| match key {
        "BANTO_BRIGADE" => Some("7".to_string()),
        "BANTO_MEMBER" => Some("worker-1".to_string()),
        _ => None,
    });
    assert!(
        inputs.parent_config.is_none() && !inputs.parent_no_config && inputs.cli_db_path.is_none()
    );
    let by_itself = resolved(&inputs);
    assert_eq!(
        by_itself.config_file,
        ConfigFile::File(m.path("platform/config.toml"))
    );

    inputs.apply_parent_env(|_| Some(String::new()));
    assert!(
        inputs.parent_config.is_none()
            && !inputs.parent_no_config
            && inputs.cli_db_path.is_none()
            && inputs.cli_data_dir.is_none()
    );
    assert_eq!(resolved(&inputs), by_itself);
}

/// What `Resolved::child_args` says, taken back through the real command line.
fn through_the_command_line(r: &Resolved, cwd: &Path, subcommand: &str) -> Resolved {
    let mut argv = vec!["banto".to_string(), subcommand.to_string()];
    argv.extend(r.child_args());
    let cli = Cli::try_parse_from(&argv).unwrap_or_else(|err| panic!("{err}\n{argv:?}"));
    let m = Machine::new();
    let inputs = Inputs {
        cli_config: cli.config,
        cli_claude_home: cli.claude_home,
        cli_codex_home: cli.codex_home,
        cli_gemini_home: cli.gemini_home,
        cli_db_path: cli.db_path,
        cli_data_dir: cli.data_dir,
        parent_config: cli.parent_config,
        parent_no_config: cli.parent_no_config,
        env: m.env(),
        cwd: Some(cwd.to_path_buf()),
    };
    resolved(&inputs)
}

#[test]
fn child_args_survive_the_command_line_for_paths_with_spaces_backslashes_and_quotes() {
    // Plain strings, not real paths: what matters is that each is exactly one
    // argument and comes back byte for byte, on any platform.
    for tricky in [
        "/home/me/my config/banto.toml",
        r"C:\Users\me\My Config\banto.toml",
        r#"/odd/"quoted" dir/it's here/banto.toml"#,
        "/trailing-space /x.toml",
    ] {
        let r = Resolved {
            config_file: ConfigFile::File(PathBuf::from(tricky)),
            db_path: Some(PathBuf::from(format!("{tricky}.db"))),
            claude_home: Some(PathBuf::from(format!("{tricky}-claude"))),
            codex_home: Some(PathBuf::from(format!("{tricky}-codex"))),
            gemini_home: None,
            data_dir: Some(PathBuf::from(format!("{tricky}-data"))),
        };
        let args = r.child_args();
        assert!(args.contains(&tricky.to_string()), "{args:?}");
        assert!(args.iter().all(|arg| !arg.is_empty()));
        // Absolute only on its own platform, so compare what came back to what
        // went in only where the string is absolute here; elsewhere the point
        // is the single-argument encoding above.
        if Path::new(tricky).is_absolute() {
            let back = through_the_command_line(&r, Path::new("/elsewhere"), "_mcp");
            assert_eq!(back, r, "{tricky}");
        }
    }
}

#[test]
fn child_args_and_env_say_the_same_two_things_about_the_config_and_the_database() {
    let with_file = Resolved {
        config_file: ConfigFile::File(PathBuf::from("/c/banto.toml")),
        db_path: Some(PathBuf::from("/d/banto.db")),
        claude_home: Some(PathBuf::from("/h/claude")),
        codex_home: None,
        gemini_home: None,
        data_dir: None,
    };
    assert_eq!(
        with_file.child_args(),
        [
            "--parent-config",
            "/c/banto.toml",
            "--db-path",
            "/d/banto.db",
            "--claude-home",
            "/h/claude"
        ]
    );
    assert_eq!(
        with_file.child_env(),
        [
            (ENV_PARENT_CONFIG.to_string(), "/c/banto.toml".to_string()),
            (ENV_PARENT_DB.to_string(), "/d/banto.db".to_string()),
            (ENV_PARENT_CLAUDE_HOME.to_string(), "/h/claude".to_string())
        ]
    );

    // A process that takes no argument is handed every home the parent has.
    let with_every_home = Resolved {
        codex_home: Some(PathBuf::from("/h/codex")),
        gemini_home: Some(PathBuf::from("/h/gemini")),
        ..with_file
    };
    assert_eq!(
        with_every_home
            .child_env()
            .into_iter()
            .filter(|(name, _)| name.ends_with("_HOME"))
            .collect::<Vec<_>>(),
        [
            (ENV_PARENT_CLAUDE_HOME.to_string(), "/h/claude".to_string()),
            (ENV_PARENT_CODEX_HOME.to_string(), "/h/codex".to_string()),
            (ENV_PARENT_GEMINI_HOME.to_string(), "/h/gemini".to_string()),
        ]
    );

    let without = Resolved {
        config_file: ConfigFile::None,
        db_path: None,
        claude_home: None,
        codex_home: None,
        gemini_home: None,
        data_dir: None,
    };
    assert_eq!(without.child_args(), ["--parent-no-config"]);
    assert_eq!(
        without.child_env(),
        [(ENV_PARENT_NO_CONFIG.to_string(), "1".to_string())]
    );
}

#[test]
fn the_hand_off_never_touches_an_agents_own_variables() {
    // Where an agent keeps its home is the agent's business, not banto's.
    let r = Resolved {
        config_file: ConfigFile::File(PathBuf::from("/c.toml")),
        db_path: Some(PathBuf::from("/d.db")),
        claude_home: Some(PathBuf::from("/h/claude")),
        codex_home: Some(PathBuf::from("/h/codex")),
        gemini_home: None,
        data_dir: None,
    };
    for (name, _) in r.child_env() {
        assert!(name.starts_with("BANTO_"), "{name}");
        assert!(name != "CLAUDE_CONFIG_DIR" && name != "CODEX_HOME");
    }
}

#[test]
fn the_hidden_flags_are_accepted_anywhere_after_the_subcommand_and_exclude_each_other() {
    let cli = Cli::try_parse_from([
        "banto",
        "_mcp",
        "--parent-config",
        "/c.toml",
        "--session",
        "s",
        "--db-path",
        "/d.db",
    ])
    .unwrap();
    assert_eq!(cli.parent_config, Some(PathBuf::from("/c.toml")));
    assert_eq!(cli.db_path, Some(PathBuf::from("/d.db")));
    assert!(
        Cli::try_parse_from([
            "banto",
            "_mcp",
            "--parent-config",
            "/c.toml",
            "--parent-no-config"
        ])
        .is_err()
    );
}

// --- an empty path is not the working directory ---------------------------------

#[test]
fn an_empty_database_path_stays_empty_as_it_always_reached_the_store() {
    let m = Machine::new();
    m.write("cwd/conf.toml", "db_path = \"\"\n");
    let mut inputs = m.inputs();
    inputs.cli_config = Some(PathBuf::from("conf.toml"));
    assert_eq!(resolved(&inputs).db_path, Some(PathBuf::new()));
    inputs.cli_config = None;
    inputs.cli_db_path = Some(PathBuf::new());
    assert_eq!(resolved(&inputs).db_path, Some(PathBuf::new()));
}

#[test]
fn an_empty_config_path_reaches_the_strict_loader_empty_from_the_flag_and_the_environment() {
    let m = Machine::new();
    for from_flag in [true, false] {
        let mut inputs = m.inputs();
        if from_flag {
            inputs.cli_config = Some(PathBuf::new());
        } else {
            inputs.env.banto_config = Some(PathBuf::new());
        }
        let error = resolve(&inputs, Strictness::Strict).unwrap_err();
        let chain = format!("{error:#}");
        // The loader was handed the empty path itself, not the working directory.
        assert!(
            chain.starts_with("failed to load config file : config file not found"),
            "{chain}"
        );
        // Leniently it is the defaults, still naming the empty path.
        let (config, resolved) = resolve(&inputs, Strictness::Lenient).unwrap();
        assert_eq!(config, Config::default());
        assert_eq!(resolved.config_file, ConfigFile::File(PathBuf::new()));
    }
}

#[test]
fn an_empty_home_stays_empty_too() {
    let m = Machine::new();
    let mut inputs = m.inputs();
    inputs.cli_claude_home = Some(PathBuf::new());
    inputs.cli_codex_home = Some(PathBuf::new());
    let r = resolved(&inputs);
    assert_eq!(r.claude_home, Some(PathBuf::new()));
    assert_eq!(r.codex_home, Some(PathBuf::new()));
}

// --- no working directory --------------------------------------------------------

#[test]
fn with_no_readable_working_directory_nothing_fails_and_relative_paths_stay_as_given() {
    let m = Machine::new();
    let config = m.write("conf.toml", "db_path = \"state/banto.db\"\n");
    let mut inputs = m.inputs();
    inputs.cwd = None;
    inputs.cli_config = Some(config.clone());
    inputs.cli_claude_home = Some(PathBuf::from("rel/claude"));
    let r = resolved(&inputs);
    assert_eq!(r.config_file, ConfigFile::File(config));
    // Relative values are what HEAD used: raw.
    assert_eq!(r.db_path, Some(PathBuf::from("state/banto.db")));
    assert_eq!(r.claude_home, Some(PathBuf::from("rel/claude")));

    // Nothing relative, nothing to fail over.
    let mut plain = m.inputs();
    plain.cwd = None;
    assert!(resolve(&plain, Strictness::Strict).is_ok());
}

#[test]
fn the_hooks_lenient_resolution_also_copes_without_a_working_directory() {
    let m = Machine::new();
    let mut inputs = m.inputs();
    inputs.cwd = None;
    inputs.env.banto_config = Some(PathBuf::from("relative/banto.toml"));
    let (config, r) = resolve(&inputs, Strictness::Lenient).unwrap();
    assert_eq!(config, Config::default());
    assert_eq!(
        r.config_file,
        ConfigFile::File(PathBuf::from("relative/banto.toml"))
    );
    assert_eq!(r.db_path, Some(m.path("platform/banto.db")));
}

// --- what the parent may lack ----------------------------------------------------

#[test]
fn a_child_handed_the_parents_answers_has_no_codex_home_when_the_parent_had_none() {
    let m = Machine::new();
    // The child's own environment could produce a Codex home ...
    let mut inputs = m.inputs();
    inputs.env.codex_home = Some("env-codex".to_string());
    assert!(resolved(&inputs).codex_home.is_some());

    // ... but a child carrying the hand-off, with no `--codex-home`, takes that as
    // "the parent had none" — in either form of the hand-off.
    inputs.parent_no_config = true;
    assert_eq!(resolved(&inputs).codex_home, None);
    inputs.parent_no_config = false;
    inputs.parent_config = Some(m.write("parent.toml", ""));
    assert_eq!(resolved(&inputs).codex_home, None);

    // The parent-provided `--codex-home` is honoured.
    inputs.cli_codex_home = Some(m.path("given"));
    assert_eq!(resolved(&inputs).codex_home, Some(m.path("given")));
}

#[test]
fn agys_home_is_the_gemini_directory_under_the_home_and_a_handed_over_child_takes_only_what_it_was_given()
 {
    let m = Machine::new();
    let mut inputs = m.inputs();
    assert_eq!(resolved(&inputs).gemini_home, Some(m.path("home/.gemini")));

    // No variable moves it: only the flag a parent passes does.
    inputs.parent_no_config = true;
    assert_eq!(resolved(&inputs).gemini_home, None);
    inputs.cli_gemini_home = Some(m.path("given"));
    assert_eq!(resolved(&inputs).gemini_home, Some(m.path("given")));
}

#[test]
fn a_parent_without_a_codex_home_hands_its_child_none_end_to_end() {
    let m = Machine::new();
    let parent = Resolved {
        config_file: ConfigFile::None,
        db_path: Some(m.path("d.db")),
        claude_home: Some(m.path("claude")),
        codex_home: None,
        gemini_home: None,
        data_dir: Some(m.path("data")),
    };
    assert!(!parent.child_args().iter().any(|arg| arg == "--codex-home"));
    // The child's environment would give it one; it does not take it.
    let mut env = m.env();
    env.codex_home = Some("env-codex".to_string());
    let mut argv = vec!["banto".to_string(), "_mcp".to_string()];
    argv.extend(parent.child_args());
    let cli = Cli::try_parse_from(&argv).unwrap();
    let inputs = Inputs {
        cli_config: cli.config,
        cli_claude_home: cli.claude_home,
        cli_codex_home: cli.codex_home,
        cli_gemini_home: cli.gemini_home,
        cli_db_path: cli.db_path,
        cli_data_dir: cli.data_dir,
        parent_config: cli.parent_config,
        parent_no_config: cli.parent_no_config,
        env,
        cwd: Some(m.path("session")),
    };
    assert_eq!(resolved(&inputs), parent);
}

#[test]
fn a_parent_that_starts_children_always_has_a_claude_home_and_a_database() {
    // The one process that starts children opens the store and resolves the
    // Claude home before it can start anything (`main`'s default arm,
    // `embedded::run_emporium`): a parent without either fails first, so no child
    // ever meets their absence. Pinned here as the resolution's own contract: the
    // two are errors, not silent gaps, when missing.
    let m = Machine::new();
    let mut inputs = m.inputs();
    inputs.env.home = None;
    inputs.env.data_dir = None;
    let r = resolved(&inputs);
    assert!(r.claude_home().is_err());
    assert!(r.db_path().is_err());
}

// --- the .claude.json that decides trust is the pane agent's, not the root's ----

/// `claude_home_in` over a synthetic `CLAUDE_CONFIG_DIR`.
fn claude_home_under(r: &Resolved, claude_config_dir: Option<&Path>) -> ClaudeHome {
    let value = claude_config_dir.map(|dir| dir.to_string_lossy().into_owned());
    r.claude_home_in(|key| {
        (key == "CLAUDE_CONFIG_DIR")
            .then(|| value.clone())
            .flatten()
    })
    .unwrap()
}

#[test]
fn a_claude_config_dir_puts_the_trust_registry_inside_that_directory() {
    // `CLAUDE_CONFIG_DIR=<x>/.claude-work` must not read `<x>/.claude.json`,
    // which belongs to the account that lives in `<x>/.claude`.
    let m = Machine::new();
    let work = m.path("acct/.claude-work");
    let mut inputs = m.inputs();
    inputs.env.claude_config_dir = Some(work.to_string_lossy().into_owned());
    let r = resolved(&inputs);
    let home = claude_home_under(&r, Some(&work));
    assert_eq!(home.root(), work);
    assert_eq!(home.trust_registry_path(), work.join(".claude.json"));
}

#[test]
fn claude_home_flag_moves_the_listing_but_not_the_agents_trust_registry() {
    // `--claude-home` is banto's own: the pane's agent never sees it, so with the
    // variable set the agent still reads the variable's file, and with it unset
    // the user's own `.claude.json`.
    let m = Machine::new();
    let listed = m.path("elsewhere/claude");
    let work = m.path("acct/.claude-work");
    let mut inputs = m.inputs();
    inputs.cli_claude_home = Some(listed.clone());
    inputs.env.claude_config_dir = Some(work.to_string_lossy().into_owned());
    let r = resolved(&inputs);

    let home = claude_home_under(&r, Some(&work));
    assert_eq!(home.root(), listed);
    assert_eq!(home.trust_registry_path(), work.join(".claude.json"));

    // Not `<elsewhere>/.claude.json`, the sibling of the listed root.
    let home = claude_home_under(&r, None);
    assert_eq!(home.root(), listed);
    assert_ne!(home.trust_registry_path(), m.path("elsewhere/.claude.json"));
    if let Some(user_home) = dirs::home_dir() {
        assert_eq!(home.trust_registry_path(), user_home.join(".claude.json"));
    }
}

#[test]
fn an_empty_claude_config_dir_is_the_unset_default_for_the_trust_registry() {
    let m = Machine::new();
    let r = resolved(&m.inputs());
    let home = r
        .claude_home_in(|key| (key == "CLAUDE_CONFIG_DIR").then(String::new))
        .unwrap();
    assert!(home.trust_registry_path().ends_with(".claude.json"));
    if let Some(user_home) = dirs::home_dir() {
        assert_eq!(home.trust_registry_path(), user_home.join(".claude.json"));
    }
}

// --- the platform's own locations are made absolute like everything else --------

#[test]
fn the_platform_defaults_and_the_home_derived_ones_are_made_absolute_too() {
    let m = Machine::new();
    m.write("cwd/plat/config.toml", "db_path = \"from-platform.db\"\n");
    let mut inputs = m.inputs();
    inputs.env.default_config = Some(PathBuf::from("plat/config.toml"));
    inputs.env.data_dir = Some(PathBuf::from("plat"));
    inputs.env.home = Some(PathBuf::from("rel home"));
    let r = resolved(&inputs);
    // The relative platform config location is the file that was found and read.
    assert_eq!(
        r.config_file,
        ConfigFile::File(m.path("cwd/plat/config.toml"))
    );
    assert_eq!(r.db_path, Some(m.path("cwd/from-platform.db")));
    assert_eq!(r.claude_home, Some(m.path("cwd/rel home/.claude")));
    assert_eq!(r.codex_home, Some(m.path("cwd/rel home/.codex")));
    inputs.env.default_config = Some(PathBuf::from("plat/none.toml"));
    assert_eq!(resolved(&inputs).db_path, Some(m.path("cwd/plat/banto.db")));
    // Absolute ones come out exactly as they went in.
    let mut absolute_inputs = m.inputs();
    absolute_inputs.env.home = Some(m.path("abs home"));
    assert_eq!(
        resolved(&absolute_inputs).claude_home,
        Some(m.path("abs home/.claude"))
    );
}

// --- flags that must not be combined --------------------------------------------

#[test]
fn a_config_flag_next_to_either_parent_flag_is_rejected_wherever_each_is_placed() {
    for parent_flag in [
        vec!["--parent-config", "/c.toml"],
        vec!["--parent-no-config"],
    ] {
        // Both after the subcommand name: clap itself refuses.
        let mut argv = vec!["banto", "_mcp", "--config", "/mine.toml"];
        argv.extend(parent_flag.clone());
        assert!(Cli::try_parse_from(&argv).is_err(), "{argv:?}");
        // One before and one after: parsed apart by clap, refused by the check
        // `main` runs on the result.
        let mut argv = vec!["banto", "--config", "/mine.toml", "_mcp"];
        argv.extend(parent_flag.clone());
        argv.extend(["--session", "s"]);
        let cli = Cli::try_parse_from(&argv).expect("clap alone does not see it");
        assert!(cli.check_hand_off_flags().is_err(), "{argv:?}");
    }
    // Neither alone is a conflict.
    let cli = Cli::try_parse_from(["banto", "--config", "/mine.toml", "list"]).unwrap();
    assert!(cli.check_hand_off_flags().is_ok());
    let cli = Cli::try_parse_from(["banto", "_mcp", "--parent-no-config"]).unwrap();
    assert!(cli.check_hand_off_flags().is_ok());
}

#[test]
fn a_childs_arguments_never_carry_the_parents_own_config_flag() {
    // The hand-off is built from what was resolved, never copied from the parent's
    // own command line, so `--config` cannot appear beside `--parent-config`.
    for config_file in [ConfigFile::File(PathBuf::from("/c.toml")), ConfigFile::None] {
        let r = Resolved {
            config_file,
            db_path: Some(PathBuf::from("/d.db")),
            claude_home: Some(PathBuf::from("/h")),
            codex_home: Some(PathBuf::from("/x")),
            gemini_home: None,
            data_dir: None,
        };
        assert!(!r.child_args().iter().any(|arg| arg == "--config"));
    }
}

#[test]
fn a_hook_given_both_config_variables_resolves_to_no_config() {
    let m = Machine::new();
    let mut inputs = m.inputs();
    inputs.apply_parent_env(|key| match key {
        ENV_PARENT_CONFIG => Some(m.path("c.toml").display().to_string()),
        ENV_PARENT_NO_CONFIG => Some("1".to_string()),
        _ => None,
    });
    assert_eq!(resolved(&inputs).config_file, ConfigFile::None);
}

#[test]
fn a_hook_resolves_the_data_directory_its_parent_handed_it() {
    let m = Machine::new();
    let parent = Resolved {
        config_file: ConfigFile::None,
        db_path: Some(m.path("db dir/banto.db")),
        data_dir: Some(m.path("a chosen data dir")),
        claude_home: None,
        codex_home: None,
        gemini_home: None,
    };
    let given = parent.child_env();
    let mut inputs = m.inputs();
    inputs.apply_parent_env(|key| {
        given
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.clone())
    });
    let hook = resolved(&inputs);
    assert_eq!(hook.data_dir, parent.data_dir);
    assert_ne!(
        hook.data_dir,
        resolved(&m.inputs()).data_dir,
        "the platform's own directory is not what the hook took"
    );
    // The path a Goinkyo's briefing names is the one the parent wrote the
    // request to.
    assert_eq!(
        hook.data_dir().unwrap().goinkyo_request_path(7),
        parent.data_dir().unwrap().goinkyo_request_path(7)
    );
}

#[test]
fn a_parent_without_a_data_directory_sets_no_variable_for_it() {
    let r = Resolved {
        config_file: ConfigFile::None,
        db_path: None,
        data_dir: None,
        claude_home: None,
        codex_home: None,
        gemini_home: None,
    };
    assert!(
        r.child_env()
            .iter()
            .all(|(name, _)| name != ENV_PARENT_DATA_DIR)
    );
}

// --- an empty database path is a startup error ----------------------------------

fn files_under(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path.clone());
            }
            found.push(path);
        }
    }
    found.sort();
    found
}

#[test]
fn an_empty_db_path_is_refused_naming_the_key_and_the_config_file_and_nothing_is_created() {
    let m = Machine::new();
    m.write("cwd/conf.toml", "db_path = \"\"\n");
    let config = m.path("cwd").join("conf.toml");
    let mut inputs = m.inputs();
    inputs.cli_config = Some(PathBuf::from("conf.toml"));
    let r = resolved(&inputs);
    // Resolution itself is pure and carries on (`list` and `versions` open no store) ...
    assert_eq!(r.db_path, Some(PathBuf::new()));

    let before = files_under(&m.root);
    // ... but every path to the store refuses, before anything is opened.
    let message = format!("{:#}", r.db_path().unwrap_err());
    assert!(message.contains("`db_path`"), "{message}");
    assert!(message.contains(&config.display().to_string()), "{message}");
    assert!(message.contains("remove the key"), "{message}");
    let opened = crate::open_store(&r);
    assert!(opened.is_err());
    assert_eq!(files_under(&m.root), before, "nothing was created");
}

#[test]
fn an_empty_database_path_handed_to_a_child_is_refused_the_same_way() {
    let m = Machine::new();
    let mut inputs = m.inputs();
    inputs.parent_no_config = true;
    inputs.cli_db_path = Some(PathBuf::new());
    let r = resolved(&inputs);
    let message = format!("{:#}", r.db_path().unwrap_err());
    assert!(
        message.contains("`db_path`") && message.contains("empty"),
        "{message}"
    );
    assert!(crate::open_store(&r).is_err());
}

#[test]
fn a_whitespace_only_database_path_is_a_file_name_like_every_other_path_key() {
    // The config loader takes path keys as written (a `PathBuf`, no trimming), so
    // only the empty path is refused.
    let m = Machine::new();
    m.write("cwd/conf.toml", "db_path = \"  \"\n");
    let mut inputs = m.inputs();
    inputs.cli_config = Some(PathBuf::from("conf.toml"));
    let r = resolved(&inputs);
    assert_eq!(r.db_path, Some(m.path("cwd/  ")));
    assert!(r.db_path().is_ok());
}

#[test]
fn a_valid_relative_or_absolute_db_path_is_unaffected() {
    let m = Machine::new();
    m.write("cwd/conf.toml", "db_path = \"state/banto.db\"\n");
    let mut inputs = m.inputs();
    inputs.cli_config = Some(PathBuf::from("conf.toml"));
    let r = resolved(&inputs);
    assert_eq!(r.db_path().unwrap(), m.path("cwd/state/banto.db"));
    inputs.cli_db_path = Some(m.path("elsewhere/x.db"));
    assert_eq!(
        resolved(&inputs).db_path().unwrap(),
        m.path("elsewhere/x.db")
    );
    // And the default location, when nothing names one.
    assert_eq!(
        resolved(&m.inputs()).db_path().unwrap(),
        m.path("platform/banto.db")
    );
}

// --- the data directory -----------------------------------------------------------

#[test]
fn the_data_directory_is_resolved_once_made_absolute_and_the_default_database_hangs_off_it() {
    let m = Machine::new();
    let mut inputs = m.inputs();
    inputs.env.data_dir = Some(PathBuf::from("rel data"));
    let r = resolved(&inputs);
    assert_eq!(r.data_dir, Some(m.path("cwd/rel data")));
    // The default database is `<data dir>/banto.db`: one source, not a second
    // platform lookup.
    assert_eq!(r.db_path, Some(m.path("cwd/rel data/banto.db")));
    // A database named elsewhere does not move the data directory.
    inputs.cli_db_path = Some(m.path("elsewhere/x.db"));
    let r = resolved(&inputs);
    assert_eq!(r.data_dir, Some(m.path("cwd/rel data")));
    assert_eq!(r.db_path, Some(m.path("elsewhere/x.db")));
    // The handed-over one wins over the child's own environment.
    inputs.cli_data_dir = Some(m.path("parents data"));
    assert_eq!(resolved(&inputs).data_dir, Some(m.path("parents data")));
}

#[test]
fn a_handed_child_without_a_data_directory_has_none_whatever_its_own_environment_says() {
    let m = Machine::new();
    // Handed over either way: a config file, or "no config".
    for (parent_config, parent_no_config) in [(Some(m.path("parent.toml")), false), (None, true)] {
        let mut inputs = m.inputs();
        inputs.parent_config = parent_config;
        inputs.parent_no_config = parent_no_config;
        let r = resolved(&inputs);
        assert_eq!(r.data_dir, None);
        assert_eq!(r.data_dir(), None);
        assert_eq!(r.sweepable_data_dir(), None);
        // Given one, it uses it: the hand-off wins, as for every other location.
        inputs.cli_data_dir = Some(m.path("parents data"));
        assert_eq!(resolved(&inputs).data_dir, Some(m.path("parents data")));
    }
}

#[test]
fn only_a_data_directory_whose_own_database_is_open_is_swept() {
    let m = Machine::new();
    let resolved_with = |db: Option<PathBuf>, dir: Option<PathBuf>| Resolved {
        config_file: ConfigFile::None,
        db_path: db,
        data_dir: dir,
        claude_home: None,
        codex_home: None,
        gemini_home: None,
    };
    let dir = m.path("data");
    let own = DataDir::new(dir.clone());
    // Its own database: swept.
    assert_eq!(
        resolved_with(Some(own.db_path()), Some(dir.clone())).sweepable_data_dir(),
        Some(own.clone())
    );
    // Any other database, in or out of the directory: not.
    for db in [
        m.path("data/other.db"),
        m.path("other/banto.db"),
        m.path("banto.db"),
        m.path("data/sub/banto.db"),
        PathBuf::from("banto.db"),
        PathBuf::new(),
    ] {
        assert_eq!(
            resolved_with(Some(db.clone()), Some(dir.clone())).sweepable_data_dir(),
            None,
            "{}",
            db.display()
        );
    }
    // Either location unknown: not.
    assert_eq!(
        resolved_with(None, Some(dir.clone())).sweepable_data_dir(),
        None
    );
    assert_eq!(
        resolved_with(Some(own.db_path()), None).sweepable_data_dir(),
        None
    );
    // And it is what resolution produces for the default: the database named by
    // `db_path` in a config moves out of the directory and stops being swept.
    let mut inputs = m.inputs();
    assert!(resolved(&inputs).sweepable_data_dir().is_some());
    inputs.cli_db_path = Some(m.path("test profile.db"));
    assert_eq!(resolved(&inputs).sweepable_data_dir(), None);
}

#[test]
fn a_child_without_the_hand_off_finds_its_own_data_directory_as_before() {
    let m = Machine::new();
    assert_eq!(resolved(&m.inputs()).data_dir, Some(m.path("platform")));
    let mut none = m.inputs();
    none.env.data_dir = None;
    assert_eq!(resolved(&none).data_dir, None);
}

#[test]
fn the_data_directory_is_an_argument_for_mcp_and_a_variable_for_the_hook() {
    let r = Resolved {
        config_file: ConfigFile::None,
        db_path: Some(PathBuf::from("/d/banto.db")),
        data_dir: Some(PathBuf::from("/my data/banto")),
        claude_home: None,
        codex_home: None,
        gemini_home: None,
    };
    let args = r.child_args();
    let at = args.iter().position(|arg| arg == "--data-dir").unwrap();
    assert_eq!(args[at + 1], "/my data/banto");
    // The hook's command line cannot carry it, so a variable does: the one place
    // the hook needs the directory is a Goinkyo's consultation request.
    assert!(
        r.child_env().contains(&(
            ENV_PARENT_DATA_DIR.to_string(),
            "/my data/banto".to_string()
        )),
        "{:?}",
        r.child_env()
    );
    // The flag is hidden but real.
    let cli = Cli::try_parse_from(["banto", "_mcp", "--data-dir", "/my data/banto"]).unwrap();
    assert_eq!(cli.data_dir, Some(PathBuf::from("/my data/banto")));
}

// --- what the one UI retired -------------------------------------------------------

/// A config file written when `opener` was a setting still starts banto: through
/// an explicit `--config` (strict, where a bad file is a startup error), through
/// the search (lenient), and from a parent's hand-off. The leftover is an unknown
/// key like any other, and the rest of the file is read as written.
#[test]
fn a_config_file_with_a_leftover_opener_section_starts_banto_on_every_path() {
    let m = Machine::new();
    for (name, text) in [
        ("key.toml", "opener = \"psmux\"\ndb_path = \"x.db\"\n"),
        (
            "bad-value.toml",
            "opener = \"no-such-backend\"\ndb_path = \"x.db\"\n",
        ),
        (
            "section.toml",
            "db_path = \"x.db\"\n[opener]\nmode = \"windows-terminal\"\n",
        ),
    ] {
        let file = m.write(name, text);
        let expected_db = Some(m.path("cwd/x.db"));

        // Explicit `--config`: strict.
        let mut inputs = m.inputs();
        inputs.cli_config = Some(file.clone());
        let (config, r) = resolve(&inputs, Strictness::Strict).unwrap();
        assert_eq!(config.db_path, Some(PathBuf::from("x.db")), "{name}");
        assert_eq!(r.db_path, expected_db, "{name}");

        // Found by the search: lenient, as a normal startup reads it.
        let mut inputs = m.inputs();
        inputs.env.banto_config = Some(file.clone());
        let (_, r) = resolve(&inputs, Strictness::Lenient).unwrap();
        assert_eq!(r.db_path, expected_db, "{name}");

        // Handed over by a parent: loaded the same way the parent loaded it.
        let mut inputs = m.inputs();
        inputs.parent_config = Some(file);
        let (_, r) = resolve(&inputs, Strictness::Strict).unwrap();
        assert_eq!(r.db_path, expected_db, "{name}");
    }
}

/// banto has one UI: `banto` alone starts it. `--emporium` and `--oodana` (what
/// used to select it) are unknown arguments now, and the subcommand that
/// supervised an external pane is gone; none of those words is advertised.
#[test]
fn the_one_ui_starts_without_a_flag_and_the_removed_flags_are_refused() {
    use clap::CommandFactory as _;
    use clap::error::ErrorKind;

    assert!(Cli::try_parse_from(["banto"]).unwrap().command.is_none());
    for flag in ["--emporium", "--oodana"] {
        let error = Cli::try_parse_from(["banto", flag]).err().unwrap();
        assert_eq!(error.kind(), ErrorKind::UnknownArgument, "{flag}");
    }
    let help = Cli::command().render_help().to_string();
    for word in ["emporium", "oodana", "_wrap", "opener"] {
        assert!(!help.contains(word), "`{word}` is advertised:\n{help}");
    }
    assert!(Cli::try_parse_from(["banto", "_wrap", "--session", "s", "--", "claude"]).is_err());
}

// A config file that is there but cannot be used stops banto instead of silently
// becoming the defaults. Only the explicit overrides refused before; a file banto
// found for itself must now be just as sound, though a missing one is still
// normal.

fn config_error_of(inputs: &Inputs) -> Option<io_config::ConfigError> {
    let error = resolve(inputs, Strictness::Strict).err()?;
    error.downcast::<io_config::ConfigError>().ok()
}

/// The three places banto looks for itself, each as the one config file there is.
fn each_discovered_place() -> Vec<(&'static str, Machine, Inputs, PathBuf)> {
    let mut places = Vec::new();
    for place in ["xdg", "home", "platform"] {
        let m = Machine::new();
        let mut inputs = m.inputs();
        let path = match place {
            "xdg" => {
                inputs.env.xdg_config_home = Some(m.path("xdg"));
                m.path("xdg/banto/config.toml")
            }
            "home" => m.path("home/.config/banto/config.toml"),
            _ => m.path("platform/config.toml"),
        };
        places.push((place, m, inputs, path));
    }
    places
}

#[test]
fn a_discovered_config_with_a_syntax_error_stops_banto() {
    for (place, m, inputs, path) in each_discovered_place() {
        m.write(
            path.strip_prefix(&m.root).unwrap().to_str().unwrap(),
            "agents = [not toml",
        );
        let error = config_error_of(&inputs);
        assert!(
            matches!(&error, Some(io_config::ConfigError::Parse { path: at, .. }) if *at == path),
            "{place}: {error:?}"
        );
    }
}

#[test]
fn a_discovered_config_with_a_known_key_of_the_wrong_type_stops_banto() {
    for (place, m, inputs, path) in each_discovered_place() {
        m.write(
            path.strip_prefix(&m.root).unwrap().to_str().unwrap(),
            "claude_home = 5\n",
        );
        let error = config_error_of(&inputs);
        assert!(
            matches!(&error, Some(io_config::ConfigError::Parse { .. })),
            "{place}: {error:?}"
        );
    }
}

#[test]
fn a_discovered_config_that_cannot_be_read_stops_banto() {
    // A directory where the file should be, and bytes that are not UTF-8: both
    // exist and neither is "no config".
    for (place, m, inputs, path) in each_discovered_place() {
        std::fs::create_dir_all(&path).unwrap();
        let error = config_error_of(&inputs);
        assert!(
            matches!(&error, Some(io_config::ConfigError::Read { .. })),
            "{place} (a directory): {error:?}"
        );
        std::fs::remove_dir(&path).unwrap();
        std::fs::write(&path, [0xff, 0xfe, 0x00, 0xc3, 0x28]).unwrap();
        let error = config_error_of(&inputs);
        assert!(
            matches!(&error, Some(io_config::ConfigError::Read { .. })),
            "{place} (not UTF-8): {error:?}"
        );
        drop(m);
    }
}

#[test]
fn a_missing_discovered_or_default_config_is_still_the_defaults() {
    for (place, _m, inputs, path) in each_discovered_place() {
        assert!(!path.exists());
        let (config, resolved) = resolve(&inputs, Strictness::Strict).unwrap();
        assert_eq!(config, Config::default(), "{place}");
        assert!(
            matches!(resolved.config_file, ConfigFile::File(_)),
            "{place}"
        );
    }
}

#[test]
fn unknown_keys_and_tables_in_a_discovered_config_still_load() {
    for (place, m, inputs, path) in each_discovered_place() {
        m.write(
            path.strip_prefix(&m.root).unwrap().to_str().unwrap(),
            "no_such_key = 1\n[brigade]\nworkers = 3\nno_such = true\n[no_such_table]\nx = 1\n",
        );
        let (config, _) = resolve(&inputs, Strictness::Strict).unwrap();
        assert_eq!(config.brigade.workers, 3, "{place}");
    }
}

#[test]
fn a_known_key_with_a_value_it_does_not_take_stops_banto_wherever_the_file_is() {
    for (place, m, inputs, path) in each_discovered_place() {
        m.write(
            path.strip_prefix(&m.root).unwrap().to_str().unwrap(),
            "[brigade]\nworkers = 3\nworker_agent = \"typo\"\n",
        );
        assert!(
            matches!(
                config_error_of(&inputs),
                Some(io_config::ConfigError::Parse { .. })
            ),
            "{place}"
        );
        // The hook reads leniently: a typo costs it the file, not the operator's agent.
        let (config, _) = resolve(&inputs, Strictness::Lenient).unwrap();
        assert_eq!(config, Config::default(), "{place}");
    }
}

#[test]
fn an_explicit_config_with_a_value_it_does_not_take_is_refused_too() {
    let m = Machine::new();
    let path = m.write("typo.toml", "[brigade]\nrelay = \"typo\"\n");
    let mut inputs = m.inputs();
    inputs.cli_config = Some(path);
    assert!(matches!(
        config_error_of(&inputs),
        Some(io_config::ConfigError::Parse { .. })
    ));
}

#[test]
fn an_explicit_config_still_refuses_what_it_refused_and_the_lenient_hook_still_does_not() {
    let m = Machine::new();
    for (name, text) in [
        ("syntax", "agents = [not toml"),
        ("type", "claude_home = 5\n"),
    ] {
        let path = m.write(&format!("{name}.toml"), text);
        for from_flag in [true, false] {
            let mut inputs = m.inputs();
            if from_flag {
                inputs.cli_config = Some(path.clone());
            } else {
                inputs.env.banto_config = Some(path.clone());
            }
            assert!(
                matches!(
                    config_error_of(&inputs),
                    Some(io_config::ConfigError::Parse { .. })
                ),
                "{name} {from_flag}"
            );
            let (config, _) = resolve(&inputs, Strictness::Lenient).unwrap();
            assert_eq!(config, Config::default(), "{name} {from_flag}");
        }
    }
}

#[test]
fn the_lenient_hook_never_refuses_a_discovered_config() {
    for (place, m, inputs, path) in each_discovered_place() {
        m.write(
            path.strip_prefix(&m.root).unwrap().to_str().unwrap(),
            "agents = [not toml",
        );
        let (config, _) = resolve(&inputs, Strictness::Lenient).unwrap();
        assert_eq!(config, Config::default(), "{place}");
    }
}

#[test]
fn a_parents_config_that_does_not_parse_stops_the_strict_child_but_not_the_hook() {
    let m = Machine::new();
    let broken = m.write("broken.toml", "this is not toml [");
    let mut inputs = m.inputs();
    inputs.parent_config = Some(broken.clone());
    let error = config_error_of(&inputs);
    assert!(
        matches!(&error, Some(io_config::ConfigError::Parse { path, .. }) if *path == broken),
        "{error:?}"
    );
    // The hook reads it leniently: it must never fail the operator's own agent.
    let (config, r) = resolve(&inputs, Strictness::Lenient).unwrap();
    assert_eq!(config, Config::default());
    assert_eq!(r.config_file, ConfigFile::File(broken));
}

#[test]
fn a_parents_config_that_is_not_there_is_the_defaults_because_a_parent_hands_over_a_default_path_that_may_not_exist()
 {
    // `Resolved::child_args` passes `--parent-config` for the platform default
    // whether or not the file exists (`ConfigFile::File` "may not exist"): a
    // machine with no config.toml at all is the ordinary case, and its `_mcp`
    // children must start.
    let m = Machine::new();
    let parent = resolved(&m.inputs());
    assert_eq!(
        parent.config_file,
        ConfigFile::File(m.path("platform/config.toml"))
    );
    assert!(!m.path("platform/config.toml").exists());
    let mut child = m.inputs();
    child.parent_config = Some(m.path("platform/config.toml"));
    let (config, _) = resolve(&child, Strictness::Strict).unwrap();
    assert_eq!(config, Config::default());
}

/// What the operator reads when `text` is the config file: the message, with the
/// file's path shown as `<FILE>`. The path is not what is pinned (a Windows one
/// must show single backslashes, which `a_refusal_names_the_path_as_it_is_spelled`
/// checks); the words around `toml`'s own text are, so a `toml` upgrade that
/// rewords it is noticed here rather than by an operator.
fn refusal_for(text: &str) -> String {
    let m = Machine::new();
    let path = m.write("platform/config.toml", text);
    let error = config_error_of(&m.inputs()).unwrap();
    assert_eq!(error.path(), path);
    refusal_message(&error).replace(&path.display().to_string(), "<FILE>")
}

#[test]
fn the_refusal_for_a_syntax_error_has_this_shape() {
    assert_eq!(
        refusal_for("agents = \"codex\"\n[brigade\nworkers = 3\n"),
        "banto: config file <FILE> could not be used:\n\
         TOML parse error at line 2, column 9\n  |\n2 | [brigade\n  |         ^\n\
         unclosed table, expected `]`\n\
         banto did not start. Fix the file and run banto again."
    );
}

#[test]
fn the_refusal_for_a_known_key_of_the_wrong_type_has_this_shape() {
    assert_eq!(
        refusal_for("agents = \"codex\"\nclaude_home = 5\n"),
        "banto: config file <FILE> could not be used:\n\
         TOML parse error at line 2, column 15\n  |\n2 | claude_home = 5\n  |               ^\n\
         claude_home is no longer supported; set CLAUDE_CONFIG_DIR before starting banto\n\
         banto did not start. Fix the file and run banto again."
    );
}

#[test]
fn the_refusal_for_a_value_a_key_does_not_take_has_this_shape() {
    assert_eq!(
        refusal_for("agents = \"codex\"\n[brigade]\nworker_agent = \"claud\"\n"),
        "banto: config file <FILE> could not be used:\n\
         TOML parse error at line 3, column 16\n  |\n3 | worker_agent = \"claud\"\n  |                ^^^^^^^\n\
         `worker_agent` does not take \"claud\"; it takes \"inherit\", \"claude\", \"codex\", \"agy\" or \"select\"\n\
         banto did not start. Fix the file and run banto again."
    );
}

#[test]
fn a_refusal_names_the_path_as_it_is_spelled_and_a_read_error_names_the_io_error() {
    let m = Machine::new();
    let path = m.write("platform/config.toml", "");
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    let error = config_error_of(&m.inputs()).unwrap();
    let message = refusal_message(&error);
    assert!(
        message.starts_with(&format!(
            "banto: config file {} could not be used:\n",
            path.display()
        )),
        "{message}"
    );
    // Not the `{:?}` spelling, which doubles every backslash.
    assert!(
        !message.contains(&format!("{path:?}")) || !cfg!(windows),
        "{message}"
    );
    assert!(message.contains(&error.reason()), "{message}");
    assert!(message.ends_with("banto did not start. Fix the file and run banto again."));
}

#[test]
fn agy_is_listed_from_the_antigravity_directory_of_the_gemini_home_only_where_the_platform_lists_it()
 {
    let gemini = Path::new("/home/someone/.gemini");
    assert_eq!(
        agy_home_in(Some(gemini), true).map(|home| home.root().to_path_buf()),
        Some(gemini.join("antigravity-cli"))
    );
    assert!(
        agy_home_in(Some(gemini), false).is_none(),
        "a platform where agy's presence lock was never measured lists no agy"
    );
    assert!(
        agy_home_in(None, true).is_none(),
        "no home directory, no agy home"
    );
}

#[test]
fn the_resolved_agy_home_follows_the_platform() {
    let m = Machine::new();
    let (_, resolved) = resolve(&m.inputs(), Strictness::Strict).unwrap();
    assert_eq!(
        resolved.agy_home().is_some(),
        banto_io::agy_presence::READABLE_HERE
    );
}
