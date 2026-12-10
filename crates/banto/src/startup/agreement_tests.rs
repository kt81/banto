//! A process banto starts must settle on the same config file, database and
//! agent homes as the banto that started it, whatever its own environment and
//! working directory are.
//!
//! Each test names a parent (an explicit `--config`, a `db_path` in it, home
//! overrides — relative ones and ones with a space in them), takes every child
//! invocation exactly as banto builds it, and resolves it the way that child's
//! own code does: parsed by the real command line, in another working directory,
//! with no `BANTO_CONFIG` inherited. Nothing here touches a real directory: the
//! "platform" locations are all inside a temp dir.

use std::path::{Path, PathBuf};

use clap::Parser;

use banto_core::model::BrigadeRole;

use super::*;
use crate::Cli;

/// A throwaway machine: a temp dir holding the parent's and the child's working
/// directories, a fake home, and the platform locations (none of which exists).
struct World {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    parent_cwd: PathBuf,
    child_cwd: PathBuf,
}

impl World {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().to_path_buf();
        let parent_cwd = root.join("parent cwd");
        let child_cwd = root.join("session dir");
        std::fs::create_dir_all(&parent_cwd).unwrap();
        std::fs::create_dir_all(&child_cwd).unwrap();
        Self {
            _tmp: tmp,
            root,
            parent_cwd,
            child_cwd,
        }
    }

    /// The environment of either process: nothing banto reads is set, and the
    /// platform locations are inside the temp dir and absent.
    fn env(&self) -> Env {
        Env {
            home: Some(self.root.join("fake home")),
            default_config: Some(self.root.join("platform config").join("config.toml")),
            data_dir: Some(self.root.join("platform data")),
            ..Env::default()
        }
    }

    /// The environment of a child: the same machine, except that its own idea of
    /// where the platform's data directory is differs from the parent's (another
    /// `XDG_DATA_HOME` / profile) — which is exactly what the hand-off must
    /// override.
    fn child_env(&self) -> Env {
        Env {
            data_dir: Some(self.root.join("a different data dir")),
            ..self.env()
        }
    }

    /// The parent: `--config "conf dir/banto.toml"` (relative to its working
    /// directory), whose file names a relative `db_path`; `--claude-home` and
    /// `--codex-home` given relative, the Codex one with a space in it.
    fn parent(&self) -> (Config, Resolved) {
        self.parent_in(self.env())
    }

    /// [`Self::parent`] in another environment (one with no data directory, say).
    fn parent_in(&self, env: Env) -> (Config, Resolved) {
        let conf = self.parent_cwd.join("conf dir");
        std::fs::create_dir_all(&conf).unwrap();
        std::fs::write(
            conf.join("banto.toml"),
            "db_path = \"state dir/banto.db\"\n",
        )
        .unwrap();
        let inputs = Inputs {
            cli_config: Some(PathBuf::from("conf dir/banto.toml")),
            cli_claude_home: Some(PathBuf::from("homes/claude")),
            cli_codex_home: Some(PathBuf::from("homes/codex home")),
            env,
            cwd: Some(self.parent_cwd.clone()),
            ..Inputs::default()
        };
        resolve(&inputs, Strictness::Strict).unwrap()
    }

    /// The same parent, but started with a relative `BANTO_CONFIG` in its
    /// environment instead of `--config`.
    fn parent_from_env(&self) -> (Config, Resolved) {
        let conf = self.parent_cwd.join("conf dir");
        std::fs::create_dir_all(&conf).unwrap();
        std::fs::write(
            conf.join("banto.toml"),
            "db_path = \"state dir/banto.db\"\n",
        )
        .unwrap();
        let mut env = self.env();
        env.banto_config = Some(PathBuf::from("conf dir/banto.toml"));
        let inputs = Inputs {
            env,
            cwd: Some(self.parent_cwd.clone()),
            ..Inputs::default()
        };
        resolve(&inputs, Strictness::Strict).unwrap()
    }

    /// What a child that is handed `argv` (everything after the executable)
    /// resolves, from its own working directory and the environment of the
    /// world — with no `BANTO_CONFIG` unless the test says it was inherited.
    fn resolve_argv(&self, argv: &[String], inherited_config: Option<&str>) -> Result<Resolved> {
        let mut env = self.child_env();
        env.banto_config = inherited_config.map(PathBuf::from);
        self.resolve_argv_in(argv, env)
    }

    /// [`Self::resolve_argv`] in an environment of the test's own making.
    fn resolve_argv_in(&self, argv: &[String], env: Env) -> Result<Resolved> {
        let mut full = vec!["banto".to_string()];
        full.extend(argv.iter().cloned());
        let cli = Cli::try_parse_from(&full)
            .unwrap_or_else(|err| panic!("the child's argv does not parse: {err}\n{full:?}"));
        let inputs = Inputs {
            cli_config: cli.config.clone(),
            cli_claude_home: cli.claude_home.clone(),
            cli_codex_home: cli.codex_home.clone(),
            cli_gemini_home: cli.gemini_home.clone(),
            cli_db_path: cli.db_path.clone(),
            cli_data_dir: cli.data_dir.clone(),
            parent_config: cli.parent_config.clone(),
            parent_no_config: cli.parent_no_config,
            env,
            cwd: Some(self.child_cwd.clone()),
        };
        resolve(&inputs, Strictness::Strict).map(|(_, resolved)| resolved)
    }

    /// What the `_hook` process resolves from the environment banto gave it.
    fn resolve_hook(&self, given: &[(String, String)], inherited_config: Option<&str>) -> Resolved {
        let mut env = self.child_env();
        env.banto_config = inherited_config.map(PathBuf::from);
        self.resolve_hook_in(given, env)
    }

    /// [`Self::resolve_hook`] in an environment of the test's own making.
    fn resolve_hook_in(&self, given: &[(String, String)], mut env: Env) -> Resolved {
        for (key, value) in given {
            match key.as_str() {
                "BANTO_CONFIG" => env.banto_config = Some(PathBuf::from(value)),
                "CLAUDE_CONFIG_DIR" => env.claude_config_dir = Some(value.clone()),
                "CODEX_HOME" => env.codex_home = Some(value.clone()),
                _ => {}
            }
        }
        let mut inputs = Inputs {
            env,
            cwd: Some(self.child_cwd.clone()),
            ..Inputs::default()
        };
        // What `_hook` does with the variables it was given.
        inputs.apply_parent_env(|key| {
            given
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.clone())
        });
        resolve(&inputs, Strictness::Lenient).unwrap().1
    }

    /// What agy's `_agy_mcp` resolves: the environment banto gave the pane and
    /// nothing else (no flag can reach it), taken the way `main` takes it, with
    /// the strict resolution a `_mcp` uses.
    fn resolve_agy_mcp_in(&self, given: &[(String, String)], env: Env) -> Resolved {
        let mut inputs = Inputs {
            env,
            cwd: Some(self.child_cwd.clone()),
            ..Inputs::default()
        };
        inputs.apply_parent_env(|key| {
            given
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.clone())
        });
        resolve(&inputs, Strictness::Strict).unwrap().1
    }
}

/// What a parent hands to a child: for now, what banto builds today.
struct Invocations {
    claude_mcp: Vec<String>,
    codex_mcp: Vec<String>,
    hook_env: Vec<(String, String)>,
}

fn invocations(parent: &Resolved) -> Invocations {
    let child_args = parent.child_args();
    let exe = "/opt/banto/banto";
    let brigade = (7, "worker-1".to_string(), BrigadeRole::Worker);

    let json = crate::embedded::mcp_config_json(
        Path::new(exe),
        &child_args,
        7,
        "worker-1",
        BrigadeRole::Worker,
        Some("sess-1"),
    );
    let claude_mcp = json["mcpServers"]["banto"]["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|arg| arg.as_str().unwrap().to_string())
        .collect();

    let codex = crate::launch::CodexBrigade {
        exe: PathBuf::from(exe),
        brigade_id: 7,
        token: "worker-1".to_string(),
        role: BrigadeRole::Worker,
        session: Some("sess-1".to_string()),
        child_args: child_args.clone(),
    };
    let override_ = crate::launch::mcp_server_args_override(&codex);
    let rhs = override_.strip_prefix("mcp_servers.banto.args=").unwrap();
    let parsed: toml::Table = toml::from_str(&format!("args = {rhs}")).unwrap();
    let codex_mcp = parsed["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|arg| arg.as_str().unwrap().to_string())
        .collect();

    Invocations {
        claude_mcp,
        codex_mcp,
        hook_env: crate::embedded::brigade_env(Some(&brigade), Some(parent)),
    }
}

/// Every difference at once, so a failure shows all of what disagrees.
fn assert_agrees(label: &str, parent: &Resolved, child: &Resolved, homes: bool) {
    let mut differences = Vec::new();
    let mut check = |what: &str, parent: String, child: String| {
        if parent != child {
            differences.push(format!(
                "  {what}:
    parent: {parent}
    child:  {child}"
            ));
        }
    };
    check(
        "config file",
        format!("{:?}", parent.config_file),
        format!("{:?}", child.config_file),
    );
    check(
        "database",
        format!("{:?}", parent.db_path),
        format!("{:?}", child.db_path),
    );
    // The data directory is every process's, the hook's included: it is where a
    // Goinkyo's consultation request is read from.
    check(
        "data directory",
        format!("{:?}", parent.data_dir),
        format!("{:?}", child.data_dir),
    );
    // Everything banto derives from it: the MCP configs (and where a member's
    // goes), the consultation requests, the message logs.
    let derived = |r: &Resolved| {
        r.data_dir().map(|d| {
            (
                d.mcp_dir(),
                d.member_config_path(7, "worker-1"),
                d.goinkyo_dir(),
                d.goinkyo_request_path(7),
                d.logs_dir(),
            )
        })
    };
    check(
        "paths derived from the data directory",
        format!("{:?}", derived(parent)),
        format!("{:?}", derived(child)),
    );
    if homes {
        check(
            "Claude home",
            format!("{:?}", parent.claude_home),
            format!("{:?}", child.claude_home),
        );
        check(
            "Codex home",
            format!("{:?}", parent.codex_home),
            format!("{:?}", child.codex_home),
        );
        check(
            "agy home",
            format!("{:?}", parent.gemini_home),
            format!("{:?}", child.gemini_home),
        );
    }
    assert!(
        differences.is_empty(),
        "{label} resolves differently from its parent:
{}",
        differences.join(
            "
"
        )
    );
}

#[test]
fn the_parent_makes_every_relative_input_absolute_against_its_own_directory() {
    let world = World::new();
    let (_, parent) = world.parent();
    assert_eq!(
        parent.config_file,
        ConfigFile::File(world.parent_cwd.join("conf dir/banto.toml"))
    );
    assert_eq!(
        parent.db_path,
        Some(world.parent_cwd.join("state dir/banto.db"))
    );
    assert_eq!(
        parent.claude_home,
        Some(world.parent_cwd.join("homes/claude"))
    );
    assert_eq!(
        parent.codex_home,
        Some(world.parent_cwd.join("homes/codex home"))
    );
}

#[test]
fn a_claude_mcp_server_resolves_what_its_parent_did() {
    let world = World::new();
    let (_, parent) = world.parent();
    let child = world
        .resolve_argv(&invocations(&parent).claude_mcp, None)
        .unwrap_or_else(|err| panic!("claude _mcp cannot start: {err:#}"));
    assert_agrees("claude _mcp", &parent, &child, true);
}

#[test]
fn a_codex_mcp_server_resolves_what_its_parent_did() {
    let world = World::new();
    let (_, parent) = world.parent();
    let child = world
        .resolve_argv(&invocations(&parent).codex_mcp, None)
        .unwrap_or_else(|err| panic!("codex _mcp cannot start: {err:#}"));
    assert_agrees("codex _mcp", &parent, &child, true);
}

/// A parent with no data directory (the platform has none) passes none, and a
/// child handed anything else must not find one for itself — as with the Codex
/// home, where the parent had none the child has none. The child's own platform
/// does have one here (`child_env`), which is what it must not use.
#[test]
fn children_of_a_parent_with_no_data_directory_have_none_either() {
    let world = World::new();
    let (_, parent) = world.parent_in(Env {
        data_dir: None,
        ..world.env()
    });
    assert_eq!(parent.data_dir, None);
    let invocations = invocations(&parent);
    assert!(
        !invocations.claude_mcp.iter().any(|arg| arg == "--data-dir"),
        "{:?}",
        invocations.claude_mcp
    );
    for (label, argv) in [
        ("claude _mcp", &invocations.claude_mcp),
        ("codex _mcp", &invocations.codex_mcp),
    ] {
        let child = world
            .resolve_argv(argv, None)
            .unwrap_or_else(|err| panic!("{label} cannot start: {err:#}"));
        assert_eq!(child.data_dir, None, "{label}");
        assert_agrees(label, &parent, &child, true);
    }
    // The hook is handed through the environment, which names no data directory
    // when the parent has none: it has none either, and its database is still the
    // parent's.
    let hook = world.resolve_hook(&invocations.hook_env, None);
    assert_eq!(hook.data_dir, None);
    assert_agrees("_hook", &parent, &hook, true);
}

/// A directory chosen by `BANTO_DATA_DIR`, written relative: the parent makes it
/// absolute against its own working directory, and a child — in another one, with
/// a variable of its own or none — is handed that answer.
#[test]
fn children_of_a_parent_whose_data_directory_was_chosen_by_variable_resolve_what_it_did() {
    let world = World::new();
    let (_, parent) = world.parent_in(Env {
        banto_data_dir: Some(PathBuf::from("chosen data")),
        ..world.env()
    });
    assert_eq!(parent.data_dir, Some(world.parent_cwd.join("chosen data")));
    let invocations = invocations(&parent);
    for (label, argv) in [
        ("claude _mcp", &invocations.claude_mcp),
        ("codex _mcp", &invocations.codex_mcp),
    ] {
        let child = world
            .resolve_argv(argv, None)
            .unwrap_or_else(|err| panic!("{label} cannot start: {err:#}"));
        assert_eq!(child.data_dir, parent.data_dir, "{label}");
        assert_agrees(label, &parent, &child, true);
    }
    let hook = world.resolve_hook(&invocations.hook_env, None);
    assert_eq!(hook.data_dir, parent.data_dir);
    assert_agrees("_hook", &parent, &hook, true);
}

#[test]
fn a_hook_resolves_the_config_database_and_data_directory_its_parent_did() {
    let world = World::new();
    let (_, parent) = world.parent();
    let child = world.resolve_hook(&invocations(&parent).hook_env, None);
    assert_agrees("_hook", &parent, &child, true);
}

/// agy's MCP server is started by a registration made once, with no argument to
/// carry the parent's answers, so the environment is all it gets. A process
/// handed its answers does not look for a home itself, so each of the three must
/// come through the variables: the Codex home (without it an agy Director cannot
/// start a Codex Worker, and `brigade_status` cannot read a Codex peer), agy's
/// own, and the Claude home the UI was given by flag.
#[test]
fn an_agy_mcp_server_resolves_the_homes_its_parent_did_from_the_environment_alone() {
    let world = World::new();
    let conf = world.parent_cwd.join("conf dir");
    std::fs::create_dir_all(&conf).unwrap();
    std::fs::write(conf.join("banto.toml"), "").unwrap();
    let inputs = Inputs {
        cli_config: Some(PathBuf::from("conf dir/banto.toml")),
        cli_claude_home: Some(PathBuf::from("homes/claude")),
        cli_codex_home: Some(PathBuf::from("homes/codex home")),
        cli_gemini_home: Some(PathBuf::from("homes/gemini")),
        env: world.env(),
        cwd: Some(world.parent_cwd.clone()),
        ..Inputs::default()
    };
    let (_, parent) = resolve(&inputs, Strictness::Strict).unwrap();
    assert!(
        parent.claude_home.is_some() && parent.codex_home.is_some() && parent.gemini_home.is_some()
    );
    let given = parent.child_env();
    for (label, env) in [
        ("its own machine", world.child_env()),
        (
            "another home",
            Env {
                home: Some(world.root.join("another home")),
                ..world.child_env()
            },
        ),
        (
            "no home",
            Env {
                home: None,
                ..world.child_env()
            },
        ),
    ] {
        let child = world.resolve_agy_mcp_in(&given, env);
        assert_agrees(&format!("_agy_mcp with {label}"), &parent, &child, true);
        assert_eq!(child, parent, "{label}");
    }
}

/// A parent that has no Codex home hands none, and an agy server on a machine
/// that has one must not find it, as with the data directory.
#[test]
fn an_agy_mcp_server_finds_no_home_its_parent_did_not_have() {
    let world = World::new();
    let (_, mut parent) = world.parent();
    parent.codex_home = None;
    let child = world.resolve_agy_mcp_in(
        &parent.child_env(),
        Env {
            codex_home: Some("/the/child/codex".to_string()),
            ..world.child_env()
        },
    );
    assert_eq!(child.codex_home, None);
}

/// The other way a parent gets its config: a relative `BANTO_CONFIG`. A child
/// inherits that variable verbatim — and a relative path means another file from
/// the session's directory.
#[test]
fn children_of_a_parent_started_from_a_relative_banto_config_resolve_what_it_did() {
    let world = World::new();
    let (_, parent) = world.parent_from_env();
    let inherited = Some("conf dir/banto.toml");
    let invocations = invocations(&parent);
    for (label, argv) in [
        ("claude _mcp", &invocations.claude_mcp),
        ("codex _mcp", &invocations.codex_mcp),
    ] {
        let child = world
            .resolve_argv(argv, inherited)
            .unwrap_or_else(|err| panic!("{label} cannot start: {err:#}"));
        assert_agrees(label, &parent, &child, true);
    }
    let hook = world.resolve_hook(&invocations.hook_env, inherited);
    assert_agrees("_hook", &parent, &hook, true);
}

/// A `~` in the parent's config is the parent's home, expanded once there. What
/// a child is handed is absolute, so a child whose home is another directory, or
/// that has none (the `_mcp` of a pane whose environment lost it), settles on the
/// directories its parent did, including the homes selected from its environment.
#[test]
fn a_tilde_in_the_parents_config_is_settled_by_the_parent_and_not_read_again() {
    let world = World::new();
    let config = world.root.join("tilde.toml");
    std::fs::write(&config, "data_dir = \"~/shared data\"\n").unwrap();
    let inputs = Inputs {
        cli_config: Some(config),
        env: world.env(),
        cwd: Some(world.parent_cwd.clone()),
        ..Inputs::default()
    };
    let (_, parent) = resolve(&inputs, Strictness::Strict).unwrap();
    let home = world.root.join("fake home");
    assert_eq!(parent.data_dir, Some(home.join("shared data")));
    assert_eq!(parent.claude_home, Some(home.join(".claude")));
    assert_eq!(parent.codex_home, Some(home.join(".codex")));

    let invocations = invocations(&parent);
    let other_home = Env {
        home: Some(world.root.join("another home")),
        ..world.child_env()
    };
    let no_home = Env {
        home: None,
        ..world.child_env()
    };
    for (home_label, env) in [("another home", other_home), ("no home", no_home)] {
        for (label, argv) in [
            ("claude _mcp", &invocations.claude_mcp),
            ("codex _mcp", &invocations.codex_mcp),
        ] {
            let child = world
                .resolve_argv_in(argv, env.clone())
                .unwrap_or_else(|err| panic!("{label} with {home_label} cannot start: {err:#}"));
            assert_agrees(&format!("{label} with {home_label}"), &parent, &child, true);
        }
        let hook = world.resolve_hook_in(&invocations.hook_env, env);
        assert_agrees(&format!("_hook with {home_label}"), &parent, &hook, true);
    }
}

/// Paths whose names hold a double quote, an apostrophe, a space and a backslash
/// (a separator on Windows, an ordinary character elsewhere), as far as a
/// string-level test can take them: nothing here is created on disk. They go
/// through the real JSON args builder, the real Codex TOML override builder, the
/// hook's environment, then back through clap, and must
/// come out byte for byte.
#[test]
fn awkward_paths_come_through_every_builder_and_back_unchanged() {
    let world = World::new();
    let base = std::env::temp_dir();
    let awkward = |name: &str| base.join(format!("it's a \"quoted\" dir\\with sub {name}"));
    // The one path that is read, and a child now refuses a config file it cannot
    // read: Windows answers a `"` in a name with "invalid name" (os error 123), not
    // "not found", where the other paths are only ever compared.
    let awkward_config = if cfg!(windows) {
        base.join("it's a dir\\with sub banto.toml")
    } else {
        awkward("banto.toml")
    };
    let parent = Resolved {
        config_file: ConfigFile::File(awkward_config.clone()),
        db_path: Some(awkward("banto.db")),
        claude_home: Some(awkward("claude home")),
        codex_home: Some(awkward("codex home")),
        gemini_home: Some(awkward("gemini home")),
        data_dir: Some(awkward("data dir")),
    };
    let invocations = invocations(&parent);

    // The paths really are in the arguments, whole.
    for args in [&invocations.claude_mcp, &invocations.codex_mcp] {
        for path in [
            awkward_config.clone(),
            awkward("banto.db"),
            awkward("claude home"),
            awkward("codex home"),
            awkward("gemini home"),
        ] {
            let text = path.display().to_string();
            assert!(args.contains(&text), "{text:?} in {args:?}");
        }
    }
    // Nothing of the parent's own command line is copied beside them.
    for argv in [&invocations.claude_mcp, &invocations.codex_mcp] {
        assert!(!argv.iter().any(|arg| arg == "--config"), "{argv:?}");
    }

    for (label, argv) in [
        ("claude _mcp", &invocations.claude_mcp),
        ("codex _mcp", &invocations.codex_mcp),
    ] {
        let child = world
            .resolve_argv(argv, None)
            .unwrap_or_else(|err| panic!("{label} cannot start: {err:#}"));
        assert_eq!(child, parent, "{label}");
    }
    let hook = world.resolve_hook(&invocations.hook_env, None);
    assert_agrees("_hook", &parent, &hook, true);
}

#[test]
fn pane_environment_only_carries_explicit_locations_and_commands_agree() {
    let world = World::new();
    let explicit = world.parent_cwd.join("explicit.toml");
    let configured_data = world.root.join("configured data");
    std::fs::write(
        &explicit,
        format!(
            "data_dir = {:?}\n",
            configured_data.to_string_lossy().replace('\\', "/")
        ),
    )
    .unwrap();
    let default_config = world.env().default_config.unwrap();
    std::fs::create_dir_all(default_config.parent().unwrap()).unwrap();
    std::fs::write(&default_config, "").unwrap();
    let with_db = world.parent_cwd.join("with-db.toml");
    let db = world.root.join("separate.db");
    std::fs::write(
        &with_db,
        format!("db_path = {:?}\n", db.to_string_lossy().replace('\\', "/")),
    )
    .unwrap();
    for case in [
        "flag-data",
        "env-data",
        "flag-config",
        "env-config",
        "none",
        "default-config",
        "db-path",
    ] {
        let mut inputs = Inputs {
            env: world.env(),
            cwd: Some(world.parent_cwd.clone()),
            ..Inputs::default()
        };
        match case {
            "flag-data" => inputs.cli_data_dir = Some(PathBuf::from("relative-data")),
            "env-data" => inputs.env.banto_data_dir = Some(PathBuf::from("relative-data")),
            "flag-config" => inputs.cli_config = Some(PathBuf::from("explicit.toml")),
            "env-config" => inputs.env.banto_config = Some(PathBuf::from("explicit.toml")),
            "none" => inputs.env.default_config = None,
            "db-path" => inputs.cli_config = Some(with_db.clone()),
            _ => {}
        }
        let (config, ui) = resolve(&inputs, Strictness::Strict).unwrap();
        let given = pane_env(&inputs, &config, &ui);
        let expected_name = match case {
            "flag-data" | "env-data" => Some("BANTO_DATA_DIR"),
            "flag-config" | "env-config" | "db-path" => Some("BANTO_CONFIG"),
            _ => None,
        };
        assert_eq!(given.len(), usize::from(expected_name.is_some()), "{case}");
        if let Some(name) = expected_name {
            assert_eq!(given[0].0, name, "{case}");
            assert!(Path::new(&given[0].1).is_absolute(), "{case}");
            let mut env = world.env();
            match name {
                "BANTO_DATA_DIR" => env.banto_data_dir = Some(given[0].1.clone().into()),
                _ => env.banto_config = Some(given[0].1.clone().into()),
            }
            let child = Inputs {
                env,
                cwd: Some(world.child_cwd.clone()),
                ..Inputs::default()
            };
            let (_, command) = resolve(&child, Strictness::Strict).unwrap();
            assert_eq!(ui.db_path, command.db_path, "{case}");
        }
    }
}
