//! Tests of the scenarios' world (`env.rs`). They are compiled into
//! `tests/list_json.rs` with it, so that `cargo test --workspace` runs them: the
//! scenarios' own target is not built there, and a target of their own would add
//! a link to every run.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use banto_core::model::PtyExitReason;
use banto_io::pty::{PortablePtyHost, PtyHost};

use super::e2e_env::{
    Agents, Sandbox, compose, full_path, protected_places, refuse_protected, reg_query_names,
    without_verbatim_prefix,
};

#[test]
fn compose_removes_every_name_it_does_not_set() {
    let base = [
        "Path",
        "BANTO_PARENT_DB",
        "CLAUDECODE",
        "CLAUDE_CODE_ENTRYPOINT",
        "OneDrive",
        "ONEDRIVE",
    ]
    .map(String::from);
    let set = vec![
        ("PATH".to_string(), "system".to_string()),
        ("CLAUDE_CONFIG_DIR".to_string(), "sandbox".to_string()),
    ];

    let folded = compose(base.clone(), set.clone(), true);
    assert_eq!(
        folded.remove,
        [
            "BANTO_PARENT_DB",
            "CLAUDECODE",
            "CLAUDE_CODE_ENTRYPOINT",
            "OneDrive"
        ],
        "without case, a set PATH keeps Path and a name is removed once"
    );
    assert_eq!(folded.set, set);

    let exact = compose(base, set, false);
    assert_eq!(
        exact.remove,
        [
            "Path",
            "BANTO_PARENT_DB",
            "CLAUDECODE",
            "CLAUDE_CODE_ENTRYPOINT",
            "OneDrive",
            "ONEDRIVE"
        ],
    );
}

#[test]
fn reg_query_names_reads_the_value_lines_only() {
    let output = "\r\n\
        HKEY_CURRENT_USER\\Environment\r\n    \
        Path    REG_EXPAND_SZ    C:\\tools;%USERPROFILE%\\bin\r\n    \
        TEMP    REG_EXPAND_SZ    %USERPROFILE%\\AppData\\Local\\Temp\r\n    \
        A NAME WITH SPACES    REG_SZ    value    with    gaps\r\n    \
        EMPTY    REG_SZ    \r\n\
        \r\n\
        HKEY_CURRENT_USER\\Environment\\Sub\r\n";
    assert_eq!(
        reg_query_names(output),
        ["Path", "TEMP", "A NAME WITH SPACES", "EMPTY"]
    );
}

#[test]
fn the_guard_refuses_a_place_inside_an_agent_home() {
    let fake_home = tempfile::tempdir().unwrap();
    let claude = fake_home.path().join(".claude");
    let work = fake_home.path().join("work");
    std::fs::create_dir_all(&claude).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    // `.codex` is not made: a home that does not exist yet is guarded the same.
    let protected = vec![claude.clone(), fake_home.path().join(".codex")];

    for inside in [
        claude.clone(),
        claude.join("projects").join("not-yet"),
        work.join("..").join(".claude").join("x"),
        fake_home.path().join(".codex").join("sessions"),
    ] {
        assert!(
            refuse_protected(&inside, &protected).is_err(),
            "{} was let through",
            inside.display()
        );
    }
    assert_eq!(refuse_protected(&work.join("sandbox"), &protected), Ok(()));

    assert!(Sandbox::new_in(&claude.join("e2e"), &protected).is_err());
    assert!(
        !claude.join("e2e").exists(),
        "a refused world must not be made"
    );
    let sandbox = Sandbox::new_in(&work, &protected).unwrap();
    assert!(sandbox.root().starts_with(&work));
}

#[test]
fn the_guard_knows_the_agent_homes_and_banto_s_own_places() {
    let places = protected_places();
    let home = dirs::home_dir().unwrap();
    for name in [".claude", ".codex", ".gemini", ".crit"] {
        assert!(places.contains(&home.join(name)), "{name} is not guarded");
    }
    let data = banto_io::data_dir::DataDir::default_root().unwrap();
    assert!(
        places.contains(&data),
        "banto's default data directory is not guarded"
    );
}

#[test]
fn the_config_runs_no_installed_agent_and_leaves_agy_out() {
    let sandbox = Sandbox::new();
    let text = std::fs::read_to_string(sandbox.config()).unwrap();
    let config: toml::Table = toml::from_str(&text).unwrap();
    assert_eq!(config["agents"].as_str(), Some("claude"));
    for product in ["claude", "codex", "agy"] {
        let binary = config["agent_binaries"][product].as_str().unwrap();
        assert!(Path::new(binary).starts_with(sandbox.root()), "{product}");
        assert!(!Path::new(binary).exists(), "{product}");
    }
}

#[test]
fn a_scenario_names_its_agents_and_only_the_binaries_it_runs_are_real() {
    let sandbox = Sandbox::new();
    let claude = sandbox.work().join("claude-for-this-scenario");
    sandbox.configure(|config| {
        let mut brigade = toml::Table::new();
        brigade.insert("plan_reviewer".into(), toml::Value::String("crit".into()));
        config.insert("brigade".into(), toml::Value::Table(brigade));
    });
    sandbox.set_agents(&Agents {
        listed: "claude,codex",
        binaries: vec![("claude", claude.clone())],
    });
    let text = std::fs::read_to_string(sandbox.config()).unwrap();
    let config: toml::Table = toml::from_str(&text).unwrap();
    assert_eq!(config["brigade"]["plan_reviewer"].as_str(), Some("crit"));
    assert_eq!(config["agents"].as_str(), Some("claude,codex"));
    let binary = |product: &str| PathBuf::from(config["agent_binaries"][product].as_str().unwrap());
    assert_eq!(binary("claude"), claude);
    assert_eq!(binary("codex"), sandbox.absent_binary("codex"));
    assert_eq!(binary("agy"), sandbox.absent_binary("agy"));
}

/// agy is listed only from a copy inside the world, where `HOME` moves its home.
#[cfg(not(windows))]
#[test]
fn agy_is_listed_from_an_executable_inside_the_world() {
    let sandbox = Sandbox::new();
    let inside = sandbox.root().join("agy-bin").join("agy");
    sandbox.set_agents(&Agents {
        listed: "agy",
        binaries: vec![("agy", inside.clone())],
    });
    let text = std::fs::read_to_string(sandbox.config()).unwrap();
    let config: toml::Table = toml::from_str(&text).unwrap();
    assert_eq!(config["agents"].as_str(), Some("agy"));
    assert_eq!(
        config["agent_binaries"]["agy"].as_str().map(PathBuf::from),
        Some(inside)
    );
}

#[cfg(not(windows))]
#[test]
#[should_panic(expected = "not inside the world")]
fn agy_is_refused_from_an_executable_outside_the_world() {
    let sandbox = Sandbox::new();
    sandbox.set_agents(&Agents {
        listed: "claude,agy",
        binaries: vec![("agy", std::env::temp_dir().join("agy-elsewhere"))],
    });
}

#[cfg(not(windows))]
#[test]
#[should_panic(expected = "the executable it is started from")]
fn agy_is_refused_without_an_executable() {
    let sandbox = Sandbox::new();
    sandbox.set_agents(&Agents {
        listed: "agy",
        binaries: Vec::new(),
    });
}

/// On Windows no variable set in a world moves agy's home, so listing it would
/// have it read the operator's own.
#[cfg(windows)]
#[test]
#[should_panic(expected = "operator's own home")]
fn agy_is_refused_where_the_worlds_home_does_not_move_it() {
    let sandbox = Sandbox::new();
    let inside = sandbox.root().join("agy-bin").join("agy.exe");
    sandbox.set_agents(&Agents {
        listed: "agy",
        binaries: vec![("agy", inside)],
    });
}

#[test]
fn an_added_variable_replaces_the_worlds_own_of_that_name() {
    let mut sandbox = Sandbox::new();
    sandbox.set_var("PATH", "first");
    sandbox.set_var("PATH", "second");
    sandbox.set_var("E2E_ADDED", "added");
    let vars = sandbox.vars();
    let values = |name: &str| {
        vars.iter()
            .filter(|(listed, _)| listed == name)
            .map(|(_, value)| value.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(values("PATH"), ["second"]);
    assert_eq!(values("E2E_ADDED"), ["added"]);
}

#[test]
fn only_a_drive_paths_verbatim_prefix_is_dropped() {
    let plain = |text: &str| without_verbatim_prefix(PathBuf::from(text));
    assert_eq!(plain(r"\\?\C:\Users\a"), PathBuf::from(r"C:\Users\a"));
    assert_eq!(
        plain(r"\\?\UNC\host\share"),
        PathBuf::from(r"\\?\UNC\host\share")
    );
    assert_eq!(plain(r"C:\Users\a"), PathBuf::from(r"C:\Users\a"));
    assert_eq!(plain("/tmp/a"), PathBuf::from("/tmp/a"));
}

/// A check where the temporary directory's name has a short name or a link in
/// it, as on the Windows runner; elsewhere both sides are the same path.
#[test]
fn a_world_is_named_by_its_full_path() {
    let sandbox = Sandbox::new();
    assert_eq!(sandbox.root(), full_path(sandbox.root()));
}

#[cfg(windows)]
#[test]
fn a_full_path_writes_a_short_name_out() {
    let short = Path::new(r"C:\PROGRA~1");
    if !short.exists() {
        eprintln!("skipped: the system drive has no 8.3 names");
        return;
    }
    let full = full_path(short);
    let text = full.to_str().unwrap();
    assert!(!text.contains('~') && !text.starts_with(r"\\"), "{text}");
    assert!(full.is_dir(), "{text}");
}

/// Where [`env_probe_child`] writes the environment it was started with.
const PROBE_OUT: &str = "E2E_ENV_PROBE_OUT";

/// The child [`a_child_starts_with_only_the_listed_environment`] starts, this
/// same test binary run for this one test. Run as part of the suite, without the
/// variable, it does nothing.
#[test]
fn env_probe_child() {
    let Some(out) = std::env::var_os(PROBE_OUT) else {
        return;
    };
    let seen: BTreeMap<String, String> = std::env::vars_os()
        .map(|(name, value)| {
            (
                name.to_string_lossy().into_owned(),
                value.to_string_lossy().into_owned(),
            )
        })
        .collect();
    std::fs::write(out, serde_json::to_string(&seen).unwrap()).unwrap();
}

/// What the scenarios' banto is started with, through the PTY host they start it
/// with, which on Windows adds the saved user and system variables to whatever it
/// is given (`env.rs`, `host_base_names`).
#[test]
fn a_child_starts_with_only_the_listed_environment() {
    let sandbox = Sandbox::new();
    let out = sandbox.tmp().join("probe.json");
    let env = sandbox.child_env();
    let mut set = env.set.clone();
    set.push((PROBE_OUT.to_string(), out.display().to_string()));
    let (_, this_module) = module_path!().split_once("::").unwrap();
    let argv = vec![
        std::env::current_exe().unwrap().display().to_string(),
        "--exact".to_string(),
        format!("{this_module}::env_probe_child"),
    ];
    let io = PortablePtyHost
        .open(
            &argv,
            Some(&sandbox.work()),
            &set,
            &env.remove_refs(),
            24,
            80,
        )
        .unwrap();

    let deadline = Instant::now() + Duration::from_secs(60);
    let exit = loop {
        while io.output.try_recv().is_ok() {}
        match io.exited.recv_timeout(Duration::from_millis(50)) {
            Ok(PtyExitReason::Unknown) | Err(RecvTimeoutError::Timeout) => {}
            Ok(reason) => break reason,
            Err(RecvTimeoutError::Disconnected) => panic!("the probe's exit was never reported"),
        }
        assert!(Instant::now() < deadline, "the probe did not exit in time");
    };
    // Closing the pseudoconsole can wait on the child's console; not here.
    std::thread::spawn(move || drop((io.input, io.resizer)));
    assert_eq!(exit, PtyExitReason::Code(0));

    let seen: BTreeMap<String, String> =
        serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    let fold = |name: &str| {
        if cfg!(windows) {
            name.to_lowercase()
        } else {
            name.to_string()
        }
    };
    let mut allowed: BTreeSet<String> = set.iter().map(|(name, _)| fold(name)).collect();
    if cfg!(unix) {
        // The PTY host sets it last on Unix, past any removal (`env.rs`).
        allowed.insert("SHELL".to_string());
    }
    if cfg!(target_os = "macos") {
        // The child had it on the macos-latest runner though the list does not
        // name it: CoreFoundation's text encoding, nothing of banto's or an
        // agent's.
        allowed.insert("__CF_USER_TEXT_ENCODING".to_string());
    }
    let outside: Vec<&String> = seen
        .keys()
        .filter(|name| !allowed.contains(&fold(name)))
        .collect();
    // Names only: a value that got through could be anything of the operator's.
    assert!(
        outside.is_empty(),
        "the child had names outside the list: {outside:?}"
    );
    let value = |name: &str| {
        seen.iter()
            .find(|(seen, _)| fold(seen) == fold(name))
            .map(|(_, value)| value.as_str())
    };
    for (name, path) in [
        ("CLAUDE_CONFIG_DIR", sandbox.claude_home()),
        ("CODEX_HOME", sandbox.codex_home()),
        ("HOME", sandbox.home()),
    ] {
        assert_eq!(
            value(name),
            Some(path.display().to_string().as_str()),
            "{name}"
        );
    }
}
