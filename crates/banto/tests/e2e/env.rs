//! The world a scenario's banto runs in: a temporary directory with its config
//! file, its data directory, the agents' homes and a home of its own, and the
//! environment the process starts with, built from a list rather than inherited.
//!
//! The pane these tests are usually run from carries a real banto's database
//! (`BANTO_PARENT_*`) and a Claude session's identity (`CLAUDECODE`,
//! `CLAUDE_CODE_*`); none of it may reach the banto under test.
//!
//! This file is compiled into two targets: the scenarios (`main.rs`), and
//! `tests/list_json.rs`, which runs its tests (`env_tests.rs`) under
//! `cargo test --workspace`. Each uses only part of it.
#![allow(dead_code)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Taken from this process's environment unchanged. A Windows program needs these
/// to find its system directory and start; none of them says where a database or a
/// session is. Unix needs nothing from here: what it does need is set.
#[cfg(windows)]
const INHERITED: &[&str] = &[
    "SystemRoot",
    "SystemDrive",
    "windir",
    "ComSpec",
    "PATHEXT",
    "NUMBER_OF_PROCESSORS",
    "PROCESSOR_ARCHITECTURE",
];
#[cfg(not(windows))]
const INHERITED: &[&str] = &[];

/// The variables a child is started with, as `PtyHost::open` takes them.
pub struct ChildEnv {
    /// The child's whole environment, set over what the PTY host starts from.
    pub set: Vec<(String, String)>,
    /// Every other name the PTY host would start the child with.
    pub remove: Vec<String>,
}

impl ChildEnv {
    pub fn remove_refs(&self) -> Vec<&str> {
        self.remove.iter().map(String::as_str).collect()
    }
}

/// `set` as the child's whole environment, given the names the PTY host's own
/// environment starts from (`base`): each base name not in `set` is removed.
/// `fold_case` compares names without case, as Windows does; the PTY host applies
/// the removals after the additions, so a set `Path` must not be removed as `PATH`.
pub fn compose(
    base: impl IntoIterator<Item = String>,
    set: Vec<(String, String)>,
    fold_case: bool,
) -> ChildEnv {
    let fold = |name: &str| {
        if fold_case {
            name.to_lowercase()
        } else {
            name.to_string()
        }
    };
    let kept: BTreeSet<String> = set.iter().map(|(name, _)| fold(name)).collect();
    let mut seen = BTreeSet::new();
    let remove = base
        .into_iter()
        .filter(|name| !kept.contains(&fold(name)) && seen.insert(fold(name)))
        .collect();
    ChildEnv { set, remove }
}

/// The value names `reg query <key>` lists. A value line is four spaces, the name,
/// four spaces, its type (`REG_SZ`, `REG_EXPAND_SZ`, ...) and its data.
pub fn reg_query_names(output: &str) -> Vec<String> {
    output
        .lines()
        .filter_map(|line| {
            let (name, _) = line.strip_prefix("    ")?.split_once("    REG_")?;
            Some(name.to_string())
        })
        .collect()
}

/// The names the PTY host starts a child's environment from. On Windows that is
/// this process's environment and then the system's and the user's saved
/// variables (`portable-pty-psmux` 0.9.6, `cmdbuilder.rs`, `get_base_env`), so
/// a variable the operator saved in their profile reaches the child unless it is
/// named here. On Unix the host also sets `SHELL` after everything else, which no
/// removal reaches; it names a shell and nothing of banto's or an agent's.
pub fn host_base_names() -> Vec<String> {
    let mut names: Vec<String> = std::env::vars_os()
        .map(|(name, _)| name.to_string_lossy().into_owned())
        .collect();
    names.extend(saved_variable_names());
    names
}

#[cfg(windows)]
fn saved_variable_names() -> Vec<String> {
    let system_root = std::env::var_os("SystemRoot").expect("SystemRoot is set on Windows");
    let reg = Path::new(&system_root).join("System32").join("reg.exe");
    let mut names = Vec::new();
    for key in [
        r"HKCU\Environment",
        r"HKLM\System\CurrentControlSet\Control\Session Manager\Environment",
    ] {
        let output = std::process::Command::new(&reg)
            .args(["query", key])
            .output()
            .unwrap_or_else(|error| panic!("cannot run {}: {error}", reg.display()));
        names.extend(reg_query_names(&String::from_utf8_lossy(&output.stdout)));
    }
    names
}

#[cfg(not(windows))]
fn saved_variable_names() -> Vec<String> {
    Vec::new()
}

/// `path` made absolute with every part that exists resolved (links, `..`) and the
/// rest appended, so that a place that does not exist yet compares like one that
/// does. `None` when a missing part would need `..` to resolve.
pub fn resolve(path: &Path) -> Option<PathBuf> {
    let absolute = std::path::absolute(path).ok()?;
    let mut existing = absolute.as_path();
    let mut missing = Vec::new();
    while !existing.exists() {
        let name = existing.file_name()?;
        missing.push(name.to_owned());
        existing = existing.parent()?;
    }
    let mut resolved = existing.canonicalize().ok()?;
    resolved.extend(missing.iter().rev());
    Some(resolved)
}

/// Where a scenario must never write: the agents' own homes (with the operator's
/// `CLAUDE_CONFIG_DIR` and `CODEX_HOME` when this process has them), banto's own
/// default config and data directories, the operator's crit, and this repository.
pub fn protected_places() -> Vec<PathBuf> {
    let mut places = Vec::new();
    if let Some(home) = dirs::home_dir() {
        for name in [".claude", ".codex", ".gemini", ".crit"] {
            places.push(home.join(name));
        }
    }
    for name in ["CLAUDE_CONFIG_DIR", "CODEX_HOME"] {
        if let Some(value) = std::env::var_os(name).filter(|value| !value.is_empty()) {
            places.push(PathBuf::from(value));
        }
    }
    places.extend(banto_io::data_dir::DataDir::default_root());
    places.extend(
        banto_io::config::default_config_path()
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf),
    );
    places.extend(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .map(Path::to_path_buf),
    );
    places
}

/// Refuses `path` when it is, or is inside, one of `protected`.
pub fn refuse_protected(path: &Path, protected: &[PathBuf]) -> Result<(), String> {
    let resolved = resolve(path).ok_or_else(|| format!("cannot resolve {}", path.display()))?;
    for place in protected {
        if resolve(place).is_some_and(|place| resolved.starts_with(&place)) {
            return Err(format!(
                "{} is inside {}, where a scenario must not write",
                path.display(),
                place.display()
            ));
        }
    }
    Ok(())
}

/// The system's temporary directory by its [`full_path`]. A Windows runner's
/// `TEMP` was `C:\Users\RUNNER~1\...`, and Claude 2.1.353 would not read a file
/// under it without asking: the path "contains a suspicious Windows path
/// pattern that requires manual approval".
pub fn full_temp_dir() -> PathBuf {
    full_path(&std::env::temp_dir())
}

/// `path` with its links and short names resolved ([`resolve`]).
pub fn full_path(path: &Path) -> PathBuf {
    resolve(path).map_or_else(|| path.to_path_buf(), without_verbatim_prefix)
}

/// `path` without the `\\?\` that `canonicalize` puts before a Windows drive
/// letter: a world's paths reach agents as working directories and arguments,
/// in the form a user would type.
pub fn without_verbatim_prefix(path: PathBuf) -> PathBuf {
    let plain = path
        .to_str()
        .and_then(|text| text.strip_prefix(r"\\?\"))
        .filter(|rest| rest.as_bytes().get(1) == Some(&b':'))
        .map(PathBuf::from);
    plain.unwrap_or(path)
}

/// Whether the world's `HOME` is where agy keeps its state. agy has no variable
/// of its own that moves its home (`~/.gemini`): it takes the user's home, which
/// on macOS and Linux is `HOME`, and on Windows is read from the system, where
/// no variable set here reaches it. So agy runs in a world only where `HOME`
/// is enough (measured with agy 1.6.1: nothing under the runner's own home
/// changed, on macOS and on a hosted Ubuntu runner; the Linux job compares the two
/// listings on every run).
pub const AGY_FOLLOWS_HOME: bool = cfg!(not(windows));

/// The agents a scenario's config file names ([`Sandbox::set_agents`]).
pub struct Agents {
    /// `agents`: the products banto lists and may start. agy only where
    /// [`AGY_FOLLOWS_HOME`], and from an executable inside the world: listed
    /// anywhere else it would read the operator's own home.
    pub listed: &'static str,
    /// The products started from a real executable. Every other product's
    /// `[agent_binaries]` entry is a path with nothing at it, so that banto
    /// never falls back to `PATH`.
    pub binaries: Vec<(&'static str, PathBuf)>,
}

/// Claude alone. With Codex listed, a brigade in the database and no Codex hook
/// trust recorded, banto's first status line is the Codex trust notice
/// (`session.rs`), which holds the key hints the driver waits for off the
/// screen for five seconds. A scenario that meets Codex lists it.
impl Default for Agents {
    fn default() -> Self {
        Agents {
            listed: "claude",
            binaries: Vec::new(),
        }
    }
}

/// One scenario's world. Everything banto, or an agent it starts, could write to
/// is under `root`, which is removed when this is dropped.
pub struct Sandbox {
    dir: tempfile::TempDir,
    /// Set over [`Sandbox::vars`]'s own: what an agent needs to reach the stub.
    added: Vec<(String, String)>,
    /// Directories put ahead of the system's own on the child's `PATH`
    /// ([`Sandbox::put_on_path`]).
    path_dirs: Vec<PathBuf>,
}

impl Sandbox {
    /// A world in the system's temporary directory ([`full_temp_dir`]); panics
    /// if that lies in a protected place.
    pub fn new() -> Sandbox {
        Sandbox::new_in(&full_temp_dir(), &protected_places())
            .unwrap_or_else(|refusal| panic!("{refusal}"))
    }

    /// A world under `parent`, refused when it would lie in one of `protected`.
    pub fn new_in(parent: &Path, protected: &[PathBuf]) -> Result<Sandbox, String> {
        refuse_protected(parent, protected)?;
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
        let dir = tempfile::Builder::new()
            .prefix("banto-e2e-")
            .tempdir_in(parent)
            .map_err(|error| {
                format!("cannot create a directory in {}: {error}", parent.display())
            })?;
        let sandbox = Sandbox {
            dir,
            added: Vec::new(),
            path_dirs: Vec::new(),
        };
        refuse_protected(sandbox.root(), protected)?;
        let mut dirs = vec![
            sandbox.data(),
            sandbox.claude_home().join("projects"),
            sandbox.codex_home(),
            sandbox.home(),
            sandbox.tmp(),
            sandbox.work(),
        ];
        if cfg!(windows) {
            dirs.extend([sandbox.app_data(), sandbox.local_app_data()]);
        }
        for dir in dirs {
            std::fs::create_dir_all(&dir)
                .map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
        }
        std::fs::write(sandbox.config(), "")
            .map_err(|error| format!("cannot write the config file: {error}"))?;
        sandbox.set_agents(&Agents::default());
        Ok(sandbox)
    }

    pub fn root(&self) -> &Path {
        self.dir.path()
    }

    /// Leaves the world where it is when this goes out of scope, and says where.
    pub fn keep(self) -> PathBuf {
        self.dir.keep()
    }

    pub fn config(&self) -> PathBuf {
        self.root().join("config.toml")
    }

    pub fn data(&self) -> PathBuf {
        self.root().join("data")
    }

    pub fn db(&self) -> PathBuf {
        self.data().join("banto.db")
    }

    pub fn claude_home(&self) -> PathBuf {
        self.root().join("claude")
    }

    pub fn codex_home(&self) -> PathBuf {
        self.root().join("codex")
    }

    /// The child's home directory, `HOME` and on Windows `USERPROFILE`.
    pub fn home(&self) -> PathBuf {
        self.root().join("home")
    }

    fn app_data(&self) -> PathBuf {
        self.home().join("AppData").join("Roaming")
    }

    fn local_app_data(&self) -> PathBuf {
        self.home().join("AppData").join("Local")
    }

    /// On Windows, where a profile keeps it. banto's PTY host overwrites the
    /// environment it was given with the registry's, so a pane's `TEMP` is
    /// `%USERPROFILE%\AppData\Local\Temp` expanded in this world, whatever
    /// [`Sandbox::vars`] set. With no directory there, Codex 0.179.0 on an empty
    /// `CODEX_HOME` cannot migrate its state database and exits (measured).
    pub fn tmp(&self) -> PathBuf {
        if cfg!(windows) {
            self.local_app_data().join("Temp")
        } else {
            self.root().join("tmp")
        }
    }

    /// Where banto is started, and the folder the seeded sessions ran in.
    pub fn work(&self) -> PathBuf {
        self.root().join("work")
    }

    /// Where `[agent_binaries]` points a product the scenario does not run: a path
    /// with nothing at it, so that banto never falls back to `PATH`.
    pub fn absent_binary(&self, product: &str) -> PathBuf {
        self.root().join("absent").join(product)
    }

    /// Puts `dir` ahead of the system's directories on the child's `PATH`, for a
    /// program a scenario stands in for (`crit`).
    pub fn put_on_path(&mut self, dir: PathBuf) {
        self.path_dirs.push(dir);
    }

    /// Changes the config file before banto starts: `change` gets the file's table.
    pub fn configure(&self, change: impl FnOnce(&mut toml::Table)) {
        let text = std::fs::read_to_string(self.config()).expect("read the config file");
        let mut config: toml::Table = toml::from_str(&text).expect("parse the config file");
        change(&mut config);
        std::fs::write(
            self.config(),
            toml::to_string(&config).expect("a config table serializes"),
        )
        .expect("write the config file");
    }

    /// Sets `agents` and `[agent_binaries]` in the config file, leaving the rest.
    pub fn set_agents(&self, agents: &Agents) {
        if agents
            .listed
            .split(',')
            .any(|product| product.trim() == "agy")
        {
            if !AGY_FOLLOWS_HOME {
                panic!(
                    "agy would read the operator's own home: nothing set here moves it on this OS"
                );
            }
            let (_, exe) = agents
                .binaries
                .iter()
                .find(|(name, _)| *name == "agy")
                .expect("agy is listed with the executable it is started from");
            assert!(
                exe.starts_with(self.root()),
                "agy starts from {}, which is not inside the world: it writes next to its executable",
                exe.display()
            );
        }
        let mut binaries = toml::Table::new();
        for product in ["claude", "codex", "agy"] {
            let path = agents
                .binaries
                .iter()
                .find(|(name, _)| *name == product)
                .map_or_else(|| self.absent_binary(product), |(_, path)| path.clone());
            binaries.insert(
                product.to_string(),
                toml::Value::String(path.display().to_string()),
            );
        }
        self.configure(|table| {
            table.insert(
                "agents".to_string(),
                toml::Value::String(agents.listed.to_string()),
            );
            table.insert("agent_binaries".to_string(), toml::Value::Table(binaries));
        });
    }

    /// Adds a variable to [`Sandbox::vars`], replacing one of the same name.
    pub fn set_var(&mut self, name: &str, value: impl Into<String>) {
        self.added.retain(|(added, _)| added != name);
        self.added.push((name.to_string(), value.into()));
    }

    /// Anything that honours a proxy goes to `proxy` (the stub's refusing one,
    /// which records the destination); the stub itself is reached directly.
    pub fn route_through_proxy(&mut self, proxy: &str) {
        for name in ["HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy"] {
            self.set_var(name, proxy);
        }
        self.set_var("NO_PROXY", "127.0.0.1,localhost");
    }

    /// The flags that put banto's config and data in this world. The data
    /// directory is not left to the platform default: on Windows banto finds that
    /// through the system, not through any variable set here.
    pub fn banto_args(&self) -> Vec<String> {
        vec![
            "--config".to_string(),
            self.config().display().to_string(),
            "--data-dir".to_string(),
            self.data().display().to_string(),
        ]
    }

    /// A child's whole environment: [`INHERITED`], a `PATH` of the system's own
    /// directories (an agent banto might look up there would be the operator's
    /// real one), this world's homes and temporary directory, and what
    /// [`Sandbox::set_var`] added. What
    /// `std::process::Command` takes after `env_clear`, which starts the child
    /// with these alone; the PTY host needs [`Sandbox::child_env`].
    pub fn vars(&self) -> Vec<(String, String)> {
        let mut set: Vec<(String, String)> = INHERITED
            .iter()
            .filter_map(|name| {
                std::env::var(name)
                    .ok()
                    .map(|value| (name.to_string(), value))
            })
            .collect();
        let text = |path: PathBuf| path.display().to_string();
        set.push(("PATH".to_string(), self.path()));
        set.push(("CLAUDE_CONFIG_DIR".to_string(), text(self.claude_home())));
        set.push(("CODEX_HOME".to_string(), text(self.codex_home())));
        set.push(("HOME".to_string(), text(self.home())));
        if cfg!(windows) {
            set.push(("USERPROFILE".to_string(), text(self.home())));
            set.push(("APPDATA".to_string(), text(self.app_data())));
            set.push(("LOCALAPPDATA".to_string(), text(self.local_app_data())));
            set.push(("TEMP".to_string(), text(self.tmp())));
            set.push(("TMP".to_string(), text(self.tmp())));
        } else {
            set.push(("TMPDIR".to_string(), text(self.tmp())));
            set.push(("TERM".to_string(), "xterm-256color".to_string()));
        }
        set.retain(|(name, _)| !self.added.iter().any(|(added, _)| added == name));
        set.extend(self.added.iter().cloned());
        set
    }

    /// The child's `PATH`: [`Sandbox::put_on_path`]'s directories, then the system's.
    fn path(&self) -> String {
        let system = system_path();
        let dirs = self
            .path_dirs
            .iter()
            .cloned()
            .chain(std::env::split_paths(&system));
        std::env::join_paths(dirs)
            .expect("the directories hold no path separator")
            .to_string_lossy()
            .into_owned()
    }

    /// [`Sandbox::vars`] as the PTY host takes them.
    pub fn child_env(&self) -> ChildEnv {
        compose(host_base_names(), self.vars(), cfg!(windows))
    }
}

#[cfg(windows)]
fn system_path() -> String {
    let root = std::env::var("SystemRoot").expect("SystemRoot is set on Windows");
    format!(r"{root}\System32;{root};{root}\System32\Wbem")
}

#[cfg(not(windows))]
fn system_path() -> String {
    "/usr/bin:/bin:/usr/sbin:/sbin".to_string()
}
