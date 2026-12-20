//! `banto agy install`, `uninstall` and `check`: the commands an operator runs to
//! put agy's side of a Brigade in place, take it out, and ask whether it is there.
//!
//! The decisions are `banto_core::agy_install`; the files and the `agy` process are
//! `banto_io::agy_install`. This is the order they are used in and the words the
//! operator reads. `run` takes the shell the platform runs agy's commands with (none
//! where banto starts no agy members) and the agy it found as arguments, so a test
//! drives every path against a synthetic home and a fake agy, and the one `cfg!` is
//! at the call in `main`.
//!
//! Every refusal is decided before the first change, and a command that stops
//! halfway can be run again: each step changes only what is not already as wanted.
//!
//! What this module words is ASCII, as the help pages are: a Windows console that is
//! not UTF-8 garbles anything else. What it quotes is not: a path, and what `agy`
//! said, come through as they are.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use banto_core::agy_hook::AgyShell;
use banto_core::agy_install::{
    Facts, PluginState, Refusal, Registration, mcp_add_command, mcp_remove_command, plan_install,
    plan_uninstall,
};
use banto_io::agy_install::{
    AgyRunner, Layout, read_facts, read_registration, remove_made_by_agy, remove_plugin,
    remove_plugins_dir_if_empty, write_plugin,
};

/// The three subcommands of `banto agy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Install,
    Uninstall,
    Check,
}

/// How a command ends: what it printed on each stream and the exit status.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Report {
    pub stdout: String,
    pub stderr: String,
    pub code: i32,
}

impl Report {
    fn done(stdout: String) -> Self {
        Self {
            stdout,
            stderr: String::new(),
            code: 0,
        }
    }

    fn failed(stderr: String) -> Self {
        Self {
            stdout: String::new(),
            stderr,
            code: 1,
        }
    }

    pub(crate) fn finish(self) -> ! {
        use std::io::Write;
        let _ = std::io::stdout().write_all(self.stdout.as_bytes());
        let _ = std::io::stderr().write_all(self.stderr.as_bytes());
        std::process::exit(self.code);
    }
}

/// An agy executable that was found, and the way to run it.
pub(crate) struct Agy<'a> {
    pub path: &'a Path,
    pub runner: &'a dyn AgyRunner,
}

/// Find `name` the way the PTY host that starts the pane does (`[agent_binaries]`
/// gave the name or a path; a bare name is looked for on `path`, and on Windows with
/// each `pathext` extension). `None` when nothing is a file there.
pub(crate) fn locate(name: &str, path: Option<&OsStr>, pathext: Option<&OsStr>) -> Option<PathBuf> {
    let found = banto_io::codex_catalog::resolve_program(name, path, pathext);
    found.is_file().then_some(found)
}

/// `agy.cmd` and `agy.bat` are run through `cmd`. The registration's one argument
/// that matters, `%BANTO_AGY_MCP%`, has to reach agy as those characters, and how a
/// percent sign is passed through a batch file was not measured here (that `cmd`
/// expands it first was suspected, and Rust may escape it for a batch file, so it is
/// neither known to break nor known to work). An npm-style shim is how Codex is
/// installed on Windows, so it is a shape an agy could have; the one measured is an
/// executable, and install asks for that one.
fn is_batch_shim(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat"))
}

/// What a Brigade asks before it starts an agy Director (`crate::agy_launch`): the
/// answer `banto agy check` would give about what `install` puts in place, read
/// from the files alone. No process is started, so it is as cheap as five small file
/// reads, and it reads at each ask, so an `install` run in another terminal is seen
/// by the next attempt. Whether an agy is found is not asked: a pane that cannot
/// start it says so itself.
pub(crate) struct FilesProbe {
    /// `None` where no home directory is known: nothing is installed in it.
    layout: Option<Layout>,
    /// The shell this platform runs agy's commands with, or `None` where it starts
    /// no agy members. The caller passes `agy_shell_here()`.
    shell: Option<AgyShell>,
}

impl FilesProbe {
    pub(crate) fn new(layout: Option<Layout>, shell: Option<AgyShell>) -> Self {
        Self { layout, shell }
    }
}

impl crate::agy_launch::AgyInstallProbe for FilesProbe {
    fn read(&self) -> banto_core::config::AgyInstall {
        match &self.layout {
            Some(layout) => read_facts(layout, self.shell, true).install(),
            None if self.shell.is_some() => banto_core::config::AgyInstall::NotInstalled,
            None => banto_core::config::AgyInstall::Unsupported,
        }
    }
}

const RESTART_NOTE: &str = "If an agy is running, close it and start it again: whether a running agy \
    reads these changes was not measured.";

pub(crate) fn run(
    action: Action,
    shell: Option<AgyShell>,
    gemini_home: Option<&Path>,
    agy: Option<Agy<'_>>,
) -> Report {
    let name = match action {
        Action::Install => "install",
        Action::Uninstall => "uninstall",
        Action::Check => "check",
    };
    // Before anything is read: on another platform there is nothing to look at.
    let Some(shell) = shell else {
        return Report::failed(format!(
            "banto agy {name}: {}\n",
            Refusal::UnsupportedHere.sentence()
        ));
    };
    let Some(gemini_home) = gemini_home else {
        return Report::failed(format!(
            "banto agy {name}: banto found no home directory, so it does not know where agy keeps its files\n"
        ));
    };
    let layout = Layout::new(gemini_home);
    let facts = read_facts(&layout, Some(shell), agy.is_some());
    match action {
        Action::Check => check(&layout, &facts, agy.as_ref()),
        Action::Install => install(&layout, shell, &facts, agy.as_ref()),
        Action::Uninstall => uninstall(&layout, shell, &facts, agy.as_ref()),
    }
}

// ---------------------------------------------------------------------------
// check
// ---------------------------------------------------------------------------

fn check(layout: &Layout, facts: &Facts, agy: Option<&Agy<'_>>) -> Report {
    let agy_line = match agy {
        Some(agy) => format!("found ({})", agy.path.display()),
        None => "not found".to_string(),
    };
    let registration = match facts.registration {
        Registration::Banto { disabled: false } => "banto's MCP server is registered".to_string(),
        Registration::Banto { disabled: true } => {
            "banto's MCP server is registered but disabled".into()
        }
        Registration::BantoOtherShape => {
            "banto's MCP server is registered the way banto does on another platform".into()
        }
        Registration::Absent => "no MCP server named banto".into(),
        Registration::Foreign => "an MCP server named banto that is not banto's".into(),
        Registration::Unreadable => "mcp_config.json cannot be read".into(),
    };
    let plugin = match facts.plugin {
        PluginState::Current => "banto's plugin is installed".to_string(),
        PluginState::Newer => "a newer banto plugin is installed".into(),
        PluginState::NewerIncomplete => "a newer banto plugin is incomplete".into(),
        PluginState::NewerMajor => "a newer major version of the banto plugin is installed".into(),
        PluginState::Absent => "banto's plugin is not installed".into(),
        PluginState::Stale => "banto's plugin differs from this banto's".into(),
        PluginState::Foreign => "a plugin named banto that is not banto's".into(),
    };
    let mut text = format!(
        "agy:          {agy_line}\nregistration: {registration}\n              {}\n\
         plugin:       {plugin}\n              {}\n",
        layout.mcp_config().display(),
        layout.plugin_dir().display(),
    );
    let problems = facts.problems();
    if problems.is_empty() {
        text.push_str("Ready: a Brigade can start an agy Director.\n");
        return Report::done(text);
    }
    text.push_str("Not ready:\n");
    for problem in problems {
        text.push_str(&format!("  - {}\n", problem.sentence()));
    }
    // The report is the answer, so it goes to standard output for a script to read;
    // the exit status says it was not ready.
    Report {
        stdout: text,
        stderr: String::new(),
        code: 1,
    }
}

// ---------------------------------------------------------------------------
// install
// ---------------------------------------------------------------------------

fn install(layout: &Layout, shell: AgyShell, facts: &Facts, agy: Option<&Agy<'_>>) -> Report {
    let plan = match plan_install(facts) {
        Ok(plan) => plan,
        Err(refusal) => return refused("install", refusal, layout),
    };
    if plan.register {
        // `plan_install` has seen to it that an agy is there when this is needed.
        let Some(agy) = agy else {
            return refused("install", Refusal::AgyNotFound, layout);
        };
        if is_batch_shim(agy.path) {
            return Report::failed(format!(
                "banto agy install: the agy found, {}, is a batch file. How %BANTO_AGY_MCP% in \
                 the arguments of `agy mcp add` would reach agy through one was not measured, \
                 and a registration written without it would not work. Point `agy` under \
                 [agent_binaries] in config.toml at agy.exe. Nothing was changed.\n",
                agy.path.display()
            ));
        }
    }
    let mut text = String::new();
    if plan.register {
        let agy = agy.expect("checked above");
        match agy.runner.run(&mcp_add_command(shell)) {
            Ok(said) => text.push_str(&format!(
                "registered:   agy {}{}\n",
                mcp_add_command(shell).join(" "),
                if said.is_empty() {
                    String::new()
                } else {
                    format!("\n              agy said: {said}")
                }
            )),
            Err(error) => {
                return Report::failed(format!(
                    "banto agy install: {error}\nThe plugin was not written. Run it again once agy works.\n"
                ));
            }
        }
        // agy is the one that writes the file, so its answer is read back rather
        // than taken on its word.
        if read_registration(layout, shell) != (Registration::Banto { disabled: false }) {
            return Report::failed(format!(
                "banto agy install: `agy mcp add` said it succeeded, but {} does not show \
                 banto's entry as banto registers it. Not writing the plugin.\n",
                layout.mcp_config().display()
            ));
        }
    } else {
        text.push_str("registered:   already in place\n");
    }
    if plan.write_plugin {
        if let Err(error) = write_plugin(layout, shell) {
            return Report::failed(format!(
                "banto agy install: could not write {}: {error}\nThe registration is in place; run it again.\n",
                layout.plugin_dir().display()
            ));
        }
        text.push_str(&format!(
            "plugin:       written to {}\n",
            layout.plugin_dir().display()
        ));
    } else if facts.plugin == PluginState::Newer {
        text.push_str("plugin:       newer banto plugin preserved\n");
    } else {
        text.push_str("plugin:       already in place\n");
    }
    if !plan.register && !plan.write_plugin {
        text.push_str("Nothing changed.\n");
    } else {
        text.push_str(RESTART_NOTE);
        text.push('\n');
    }
    Report::done(text)
}

// ---------------------------------------------------------------------------
// uninstall
// ---------------------------------------------------------------------------

fn uninstall(layout: &Layout, shell: AgyShell, facts: &Facts, agy: Option<&Agy<'_>>) -> Report {
    let plan = match plan_uninstall(facts) {
        Ok(plan) => plan,
        Err(refusal) => return refused("uninstall", refusal, layout),
    };
    let mut text = String::new();
    let mut changed = false;
    if plan.remove_registration {
        let Some(agy) = agy else {
            return refused("uninstall", Refusal::AgyNotFound, layout);
        };
        if let Err(error) = agy.runner.run(&mcp_remove_command()) {
            return Report::failed(format!(
                "banto agy uninstall: {error}\nNothing else was removed. Run it again once agy works.\n"
            ));
        }
        if read_registration(layout, shell) != Registration::Absent {
            return Report::failed(format!(
                "banto agy uninstall: `agy mcp remove` said it succeeded, but {} still has an \
                 entry named banto. Nothing else was removed.\n",
                layout.mcp_config().display()
            ));
        }
        text.push_str("registration: removed (agy mcp remove banto)\n");
        changed = true;
    }
    if plan.remove_plugin {
        match remove_plugin(layout) {
            Ok(true) => {
                if let Err(error) = remove_plugins_dir_if_empty(layout) {
                    // Its own sentence: the plugin is gone, and what is left to do is
                    // an empty directory and the rest of the uninstall.
                    return Report::failed(format!(
                        "banto agy uninstall: removed {}, but could not remove the plugins \
                         directory around it, which it left empty: {error}\nRemove {} by hand, \
                         and run uninstall again for the rest.\n",
                        layout.plugin_dir().display(),
                        layout
                            .plugin_dir()
                            .parent()
                            .unwrap_or(layout.plugin_dir().as_path())
                            .display()
                    ));
                }
            }
            Ok(false) => {}
            Err(error) => {
                return Report::failed(format!(
                    "banto agy uninstall: could not remove {}: {error}\n",
                    layout.plugin_dir().display()
                ));
            }
        }
        text.push_str(&format!(
            "plugin:       removed {}\n",
            layout.plugin_dir().display()
        ));
        changed = true;
    }
    match remove_made_by_agy(layout) {
        Ok(removed) => {
            for dir in removed {
                text.push_str(&format!("removed:      {}\n", dir.display()));
                changed = true;
            }
        }
        Err(error) => {
            return Report::failed(format!(
                "banto agy uninstall: could not remove what agy made for banto: {error}\n"
            ));
        }
    }
    if !changed {
        text.push_str("Nothing to remove.\n");
    } else {
        text.push_str(&format!(
            "agy keeps {} with an empty `mcpServers`; it is agy's file and is left as agy wrote it.\n",
            layout.mcp_config().display()
        ));
        text.push_str(RESTART_NOTE);
        text.push('\n');
    }
    Report::done(text)
}

// ---------------------------------------------------------------------------
// refusals
// ---------------------------------------------------------------------------

fn refused(name: &str, refusal: Refusal, layout: &Layout) -> Report {
    let mut text = format!("banto agy {name}: {}\n", refusal.sentence());
    match refusal {
        Refusal::ForeignRegistration | Refusal::UnreadableConfig => {
            text.push_str(&format!("  in {}\n", layout.mcp_config().display()));
        }
        Refusal::ForeignPlugin | Refusal::NewerPluginIncomplete | Refusal::NewerPluginMajor => {
            text.push_str(&format!("  at {}\n", layout.plugin_dir().display()));
        }
        Refusal::AgyNotFound if name == "uninstall" => {
            // The registration is in agy's file, which banto does not edit, so the
            // way out without agy is the operator's hands.
            text.push_str(&format!(
                "Nothing was changed. To remove banto by hand:\n  \
                 - delete the \"banto\" entry under \"mcpServers\" in {}\n  \
                 - delete {}\n  - delete {}\n  - delete {}\n",
                layout.mcp_config().display(),
                layout.plugin_dir().display(),
                layout.tool_copy_dir().display(),
                layout.plugin_data_dir().display(),
            ));
        }
        Refusal::AgyNotFound | Refusal::UnsupportedHere => {
            text.push_str("Nothing was changed.\n");
        }
    }
    Report::failed(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agy_launch::AgyInstallProbe;
    use banto_core::config::AgyInstall;
    use serde_json::{Value, json};
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    /// agy's `mcp add` / `remove` as the lab measured them: the whole file is
    /// written again with two-space indents and sorted keys, an added entry gets
    /// `"disabled": false`, an entry of the same name is replaced outright, and
    /// removing the last one leaves `{"mcpServers": {}}`.
    struct FakeAgy {
        config: PathBuf,
        calls: RefCell<Vec<Vec<String>>>,
        fail: Option<&'static str>,
        /// Says it succeeded and writes nothing.
        silent: bool,
    }

    impl FakeAgy {
        fn new(layout: &Layout) -> Self {
            Self {
                config: layout.mcp_config(),
                calls: RefCell::new(Vec::new()),
                fail: None,
                silent: false,
            }
        }

        fn calls(&self) -> usize {
            self.calls.borrow().len()
        }

        fn load(&self) -> Value {
            match std::fs::read_to_string(&self.config) {
                Ok(text) if !text.trim().is_empty() => serde_json::from_str(&text).unwrap(),
                _ => json!({}),
            }
        }

        fn save(&self, mut root: Value) {
            root.as_object_mut()
                .unwrap()
                .entry("mcpServers")
                .or_insert_with(|| json!({}));
            std::fs::create_dir_all(self.config.parent().unwrap()).unwrap();
            std::fs::write(
                &self.config,
                serde_json::to_string_pretty(&root).unwrap() + "\n",
            )
            .unwrap();
        }
    }

    impl AgyRunner for FakeAgy {
        fn run(&self, args: &[String]) -> Result<String, String> {
            self.calls.borrow_mut().push(args.to_vec());
            if let Some(failure) = self.fail {
                return Err(failure.to_string());
            }
            if self.silent {
                return Ok("Added MCP server \"banto\" (stdio)".into());
            }
            let mut root = self.load();
            let servers = root["mcpServers"]
                .as_object_mut()
                .map(std::mem::take)
                .unwrap_or_default();
            let mut servers: BTreeMap<String, Value> = servers.into_iter().collect();
            let out = match args
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .as_slice()
            {
                ["mcp", "add", name, command, rest @ ..] => {
                    servers.insert(
                        name.to_string(),
                        json!({"args": rest, "command": command, "disabled": false}),
                    );
                    format!("Added MCP server \"{name}\" (stdio)")
                }
                ["mcp", "remove", name] => {
                    if servers.remove(*name).is_none() {
                        return Err(format!("Error: MCP server \"{name}\" not found"));
                    }
                    format!("Removed MCP server \"{name}\"")
                }
                other => panic!("an agy call banto should not make: {other:?}"),
            };
            root["mcpServers"] = json!(servers);
            self.save(root);
            Ok(out)
        }
    }

    /// A synthetic `~/.gemini` with the files a real one has around the part banto
    /// touches, and the 0-byte `mcp_config.json` agy starts with. It has no
    /// `config/plugins/`, as the operator's has none (measured before the first
    /// install), so that a round trip has to take the directory it made away again.
    fn home() -> (tempfile::TempDir, PathBuf, Layout) {
        let dir = tempfile::tempdir().unwrap();
        let gemini = dir.path().join(".gemini");
        let write = |relative: &str, content: &str| {
            let path = gemini.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        };
        write("config/mcp_config.json", "");
        write("config/settings.json", "{\"synthetic\": true}\n");
        write("antigravity-cli/conversation_summaries.db", "synthetic");
        // The parents of what agy makes for banto's names are agy's own directories,
        // and other servers' and plugins' directories sit in them.
        for parent in ["antigravity-cli/mcp", "antigravity-cli/plugin_data"] {
            std::fs::create_dir_all(gemini.join(parent)).unwrap();
        }
        let layout = Layout::new(&gemini);
        (dir, gemini, layout)
    }

    /// Every file under `root`, by relative path, with its bytes.
    fn snapshot(root: &Path) -> BTreeMap<String, Vec<u8>> {
        fn walk(dir: &Path, root: &Path, into: &mut BTreeMap<String, Vec<u8>>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                let name = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                if path.is_dir() {
                    into.insert(format!("{name}/"), Vec::new());
                    walk(&path, root, into);
                } else {
                    into.insert(name, std::fs::read(&path).unwrap());
                }
            }
        }
        let mut all = BTreeMap::new();
        walk(root, root, &mut all);
        all
    }

    fn go(action: Action, gemini: &Path, fake: &FakeAgy) -> Report {
        go_as(AgyShell::Cmd, action, gemini, fake)
    }

    fn go_as(shell: AgyShell, action: Action, gemini: &Path, fake: &FakeAgy) -> Report {
        let path = PathBuf::from("agy.exe");
        run(
            action,
            Some(shell),
            Some(gemini),
            Some(Agy {
                path: &path,
                runner: fake,
            }),
        )
    }

    fn go_without_agy(action: Action, gemini: &Path) -> Report {
        run(action, Some(AgyShell::Cmd), Some(gemini), None)
    }

    #[test]
    fn install_check_and_uninstall_leave_the_home_as_it_was_but_for_an_empty_server_list() {
        let (_keep, gemini, layout) = home();
        let before = snapshot(&gemini);
        let fake = FakeAgy::new(&layout);

        let said = go(Action::Check, &gemini, &fake);
        assert_eq!(said.code, 1);
        assert_eq!(snapshot(&gemini), before, "check wrote something");

        let said = go(Action::Install, &gemini, &fake);
        assert_eq!(said.code, 0, "{said:?}");
        assert!(said.stdout.contains(
            "registered:   agy mcp add banto cmd /d /c if defined BANTO_AGY_MCP %BANTO_AGY_MCP%"
        ));
        assert!(said.stdout.contains("plugin:       written to"));
        assert!(said.stdout.contains("close it and start it again"));

        let installed = snapshot(&gemini);
        let said = go(Action::Check, &gemini, &fake);
        assert_eq!(said.code, 0, "{said:?}");
        assert!(
            said.stdout
                .contains("Ready: a Brigade can start an agy Director.")
        );
        assert_eq!(snapshot(&gemini), installed, "check wrote something");

        // What agy makes once it has connected to the server and loaded the plugin.
        std::fs::create_dir_all(layout.tool_copy_dir()).unwrap();
        std::fs::write(layout.tool_copy_dir().join("tools.json"), "{}").unwrap();
        std::fs::create_dir_all(layout.plugin_data_dir()).unwrap();

        let said = go(Action::Uninstall, &gemini, &fake);
        assert_eq!(said.code, 0, "{said:?}");
        assert!(said.stdout.contains("registration: removed"));
        assert!(said.stdout.contains("`mcpServers`"));

        let mut after = snapshot(&gemini);
        let config = after.remove("config/mcp_config.json").unwrap();
        let mut expected = before.clone();
        expected.remove("config/mcp_config.json");
        assert_eq!(after, expected, "the home is not as it was");
        assert_eq!(
            serde_json::from_slice::<Value>(&config).unwrap(),
            json!({"mcpServers": {}})
        );
        assert_eq!(go(Action::Check, &gemini, &fake).code, 1);
    }

    #[test]
    fn another_plugin_in_the_plugins_directory_keeps_the_directory_through_a_round_trip() {
        let (_keep, gemini, layout) = home();
        let other = layout.plugin_dir().parent().unwrap().join("other");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("plugin.json"), "{\"name\":\"other\"}\n").unwrap();
        let before = snapshot(&gemini);
        let fake = FakeAgy::new(&layout);
        assert_eq!(go(Action::Install, &gemini, &fake).code, 0);
        assert_eq!(go(Action::Uninstall, &gemini, &fake).code, 0);
        let mut after = snapshot(&gemini);
        after.remove("config/mcp_config.json");
        let mut expected = before;
        expected.remove("config/mcp_config.json");
        assert_eq!(after, expected);
    }

    #[test]
    fn a_plugin_directory_left_by_an_install_that_stopped_halfway_is_mended_and_removed() {
        for remove_it in [false, true] {
            let (_keep, gemini, layout) = home();
            let fake = FakeAgy::new(&layout);
            assert_eq!(go(Action::Install, &gemini, &fake).code, 0);
            // The manifest is written last, so a stop leaves everything but it.
            std::fs::remove_file(layout.plugin_dir().join("plugin.json")).unwrap();
            assert_eq!(go(Action::Check, &gemini, &fake).code, 1);
            let said = if remove_it {
                go(Action::Uninstall, &gemini, &fake)
            } else {
                go(Action::Install, &gemini, &fake)
            };
            assert_eq!(said.code, 0, "{said:?}");
            assert_eq!(layout.plugin_dir().exists(), !remove_it);
            assert_eq!(go(Action::Check, &gemini, &fake).code, i32::from(remove_it));
        }
    }

    #[test]
    fn a_link_in_the_plugin_directory_is_refused_by_both_and_its_target_is_not_written() {
        let (keep, gemini, layout) = home();
        let fake = FakeAgy::new(&layout);
        assert_eq!(go(Action::Install, &gemini, &fake).code, 0);
        let elsewhere = keep.path().join("elsewhere.json");
        std::fs::write(&elsewhere, "{\"not\": \"banto's\"}").unwrap();
        let hooks = layout.plugin_dir().join("hooks.json");
        std::fs::remove_file(&hooks).unwrap();
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(&elsewhere, &hooks);
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_file(&elsewhere, &hooks);
        // An unprivileged Windows account cannot make one: nothing to try there.
        if made.is_err() {
            return;
        }
        let before = snapshot(&gemini);
        let calls = fake.calls();
        for action in [Action::Install, Action::Uninstall] {
            let said = go(action, &gemini, &fake);
            assert_eq!(said.code, 1, "{action:?} {said:?}");
            assert!(said.stderr.contains("not banto's plugin"), "{said:?}");
        }
        assert_eq!(snapshot(&gemini), before);
        assert_eq!(fake.calls(), calls);
        assert_eq!(
            std::fs::read_to_string(&elsewhere).unwrap(),
            "{\"not\": \"banto's\"}"
        );
    }

    #[test]
    fn another_servers_entry_survives_an_install_and_an_uninstall() {
        let (_keep, gemini, layout) = home();
        std::fs::write(
            layout.mcp_config(),
            "{\"mcpServers\": {\"zeta\": {\"command\": \"z\", \"args\": []}}, \"_note\": \"keep\"}",
        )
        .unwrap();
        let fake = FakeAgy::new(&layout);
        assert_eq!(go(Action::Install, &gemini, &fake).code, 0);
        assert_eq!(go(Action::Uninstall, &gemini, &fake).code, 0);
        let config: Value =
            serde_json::from_str(&std::fs::read_to_string(layout.mcp_config()).unwrap()).unwrap();
        assert_eq!(config["_note"], "keep");
        assert_eq!(config["mcpServers"]["zeta"]["command"], "z");
        assert!(config["mcpServers"].get("banto").is_none());
    }

    #[test]
    fn a_second_install_and_a_second_uninstall_change_nothing_and_do_not_call_agy() {
        let (_keep, gemini, layout) = home();
        let fake = FakeAgy::new(&layout);
        assert_eq!(go(Action::Install, &gemini, &fake).code, 0);
        let once = snapshot(&gemini);
        assert_eq!(fake.calls(), 1);

        let again = go(Action::Install, &gemini, &fake);
        assert_eq!(again.code, 0);
        assert!(again.stdout.contains("Nothing changed."), "{again:?}");
        assert_eq!(snapshot(&gemini), once);
        assert_eq!(fake.calls(), 1, "a second install called agy");

        assert_eq!(go(Action::Uninstall, &gemini, &fake).code, 0);
        let removed = snapshot(&gemini);
        assert_eq!(fake.calls(), 2);
        let again = go(Action::Uninstall, &gemini, &fake);
        assert_eq!(again.code, 0);
        assert!(again.stdout.contains("Nothing to remove."), "{again:?}");
        assert_eq!(snapshot(&gemini), removed);
        assert_eq!(fake.calls(), 2, "a second uninstall called agy");
    }

    #[test]
    fn install_puts_right_what_is_stale_or_disabled() {
        let (_keep, gemini, layout) = home();
        let fake = FakeAgy::new(&layout);
        assert_eq!(go(Action::Install, &gemini, &fake).code, 0);
        let good = snapshot(&gemini);

        std::fs::write(layout.plugin_dir().join("hooks.json"), "{}").unwrap();
        let said = go(Action::Check, &gemini, &fake);
        assert_eq!(said.code, 1);
        assert!(said.stdout.contains("differs from this banto's"));
        assert_eq!(go(Action::Install, &gemini, &fake).code, 0);
        assert_eq!(snapshot(&gemini), good);

        let text = std::fs::read_to_string(layout.mcp_config()).unwrap();
        std::fs::write(
            layout.mcp_config(),
            text.replace("\"disabled\": false", "\"disabled\": true"),
        )
        .unwrap();
        let said = go(Action::Check, &gemini, &fake);
        assert!(said.stdout.contains("registered but disabled"), "{said:?}");
        assert_eq!(go(Action::Install, &gemini, &fake).code, 0);
        assert_eq!(snapshot(&gemini), good);
    }

    #[test]
    fn another_banto_entry_is_refused_by_both_and_left_alone() {
        let (_keep, gemini, layout) = home();
        std::fs::write(
            layout.mcp_config(),
            "{\"mcpServers\": {\"banto\": {\"command\": \"python\", \"args\": [\"mine.py\"]}}}",
        )
        .unwrap();
        let before = snapshot(&gemini);
        let fake = FakeAgy::new(&layout);
        for action in [Action::Install, Action::Uninstall] {
            let said = go(action, &gemini, &fake);
            assert_eq!(said.code, 1, "{action:?}");
            assert!(
                said.stderr.contains("not the one banto registers"),
                "{said:?}"
            );
            assert!(said.stderr.contains("nothing was changed"), "{said:?}");
            assert_eq!(snapshot(&gemini), before, "{action:?} changed something");
        }
        assert_eq!(fake.calls(), 0);
        let said = go(Action::Check, &gemini, &fake);
        assert_eq!(said.code, 1);
        assert!(said.stdout.contains("not banto's"), "{said:?}");
    }

    #[test]
    fn newer_plugin_is_preserved_by_install_and_removed_by_uninstall() {
        for shell in [AgyShell::Cmd, AgyShell::Sh] {
            let (_keep, gemini, layout) = home();
            let fake = FakeAgy::new(&layout);
            assert_eq!(go_as(shell, Action::Install, &gemini, &fake).code, 0);
            let manifest = layout.plugin_dir().join("plugin.json");
            std::fs::write(
                &manifest,
                banto_core::agy_hook::PLUGIN_JSON.replace("1.1.0", "1.2.0"),
            )
            .unwrap();
            std::fs::write(layout.plugin_dir().join("hooks.json"), "future hooks").unwrap();
            let script = layout
                .plugin_dir()
                .join("scripts")
                .join(shell.hook_script_name());
            std::fs::write(&script, "future script").unwrap();
            let before = snapshot(&gemini);
            let calls = fake.calls();
            let check = go_as(shell, Action::Check, &gemini, &fake);
            assert_eq!(check.code, 0, "{check:?}");
            let install = go_as(shell, Action::Install, &gemini, &fake);
            assert_eq!(install.code, 0, "{install:?}");
            assert!(install.stdout.contains("newer banto plugin"), "{install:?}");
            assert_eq!(snapshot(&gemini), before);
            assert_eq!(fake.calls(), calls);
            for disabled in [false, true] {
                let mut config = fake.load();
                if disabled {
                    config["mcpServers"]["banto"]["disabled"] = json!(true);
                } else {
                    config["mcpServers"]
                        .as_object_mut()
                        .unwrap()
                        .remove("banto");
                }
                fake.save(config);
                let plugin_before = snapshot(&layout.plugin_dir());
                let calls_before = fake.calls();
                assert_eq!(go_as(shell, Action::Check, &gemini, &fake).code, 1);
                let installed = go_as(shell, Action::Install, &gemini, &fake);
                assert_eq!(installed.code, 0, "{installed:?}");
                assert!(installed.stdout.contains("registered:"), "{installed:?}");
                assert!(
                    installed.stdout.contains("newer banto plugin preserved"),
                    "{installed:?}"
                );
                assert_eq!(fake.calls(), calls_before + 1);
                assert_eq!(snapshot(&layout.plugin_dir()), plugin_before);
                assert_eq!(go_as(shell, Action::Check, &gemini, &fake).code, 0);
            }
            std::fs::write(
                &manifest,
                banto_core::agy_hook::PLUGIN_JSON.replace("1.1.0", "2.0.0"),
            )
            .unwrap();
            let major_before = snapshot(&gemini);
            let major_check = go_as(shell, Action::Check, &gemini, &fake);
            assert_eq!(major_check.code, 1);
            assert!(
                major_check.stdout.contains("newer banto"),
                "{major_check:?}"
            );
            assert_eq!(go_as(shell, Action::Install, &gemini, &fake).code, 1);
            assert_eq!(snapshot(&gemini), major_before);
            assert_eq!(go_as(shell, Action::Uninstall, &gemini, &fake).code, 0);
            assert!(!layout.plugin_dir().exists());

            assert_eq!(go_as(shell, Action::Install, &gemini, &fake).code, 0);
            std::fs::write(
                &manifest,
                banto_core::agy_hook::PLUGIN_JSON.replace("1.1.0", "1.2.0"),
            )
            .unwrap();
            std::fs::remove_file(&script).unwrap();
            let incomplete = snapshot(&gemini);
            assert_eq!(go_as(shell, Action::Check, &gemini, &fake).code, 1);
            assert_eq!(go_as(shell, Action::Install, &gemini, &fake).code, 1);
            assert_eq!(snapshot(&gemini), incomplete);
            assert_eq!(go_as(shell, Action::Uninstall, &gemini, &fake).code, 0);
            assert!(!layout.plugin_dir().exists());
        }
    }

    #[test]
    fn another_banto_plugin_is_refused_before_the_registration_is_made() {
        let (_keep, gemini, layout) = home();
        std::fs::create_dir_all(layout.plugin_dir()).unwrap();
        std::fs::write(
            layout.plugin_dir().join("plugin.json"),
            "{\"name\":\"banto\",\"version\":\"1\",\"description\":\"mine\"}",
        )
        .unwrap();
        let before = snapshot(&gemini);
        let fake = FakeAgy::new(&layout);
        let said = go(Action::Install, &gemini, &fake);
        assert_eq!(said.code, 1);
        assert!(said.stderr.contains("not banto's plugin"), "{said:?}");
        assert_eq!(
            fake.calls(),
            0,
            "the registration was made before the refusal"
        );
        assert_eq!(snapshot(&gemini), before);

        // Uninstall with the registration banto's and the plugin not: nothing goes.
        let mut registered = FakeAgy::new(&layout);
        registered.calls = RefCell::new(Vec::new());
        let setup = {
            // Register through a clean copy of the logic: the fake, not agy.
            registered
                .run(&mcp_add_command(AgyShell::Cmd))
                .expect("the fake registers");
            snapshot(&gemini)
        };
        let calls_before = registered.calls();
        let said = go(Action::Uninstall, &gemini, &registered);
        assert_eq!(said.code, 1);
        assert_eq!(registered.calls(), calls_before);
        assert_eq!(snapshot(&gemini), setup);
    }

    #[test]
    fn an_mcp_config_banto_cannot_read_is_refused() {
        let (_keep, gemini, layout) = home();
        std::fs::write(layout.mcp_config(), "{ not json").unwrap();
        let before = snapshot(&gemini);
        let fake = FakeAgy::new(&layout);
        for action in [Action::Install, Action::Uninstall] {
            let said = go(action, &gemini, &fake);
            assert_eq!(said.code, 1);
            assert!(said.stderr.contains("cannot be read"), "{said:?}");
        }
        assert_eq!(snapshot(&gemini), before);
        assert_eq!(fake.calls(), 0);
    }

    #[test]
    fn with_no_agy_install_writes_nothing_and_uninstall_says_where_to_remove_by_hand() {
        let (_keep, gemini, layout) = home();
        let before = snapshot(&gemini);
        let said = go_without_agy(Action::Install, &gemini);
        assert_eq!(said.code, 1);
        assert!(
            said.stderr.contains("no agy executable was found"),
            "{said:?}"
        );
        assert_eq!(snapshot(&gemini), before, "install wrote without an agy");
        let said = go_without_agy(Action::Check, &gemini);
        assert_eq!(said.code, 1);
        assert!(said.stdout.contains("agy:          not found"), "{said:?}");

        // An install made earlier, then agy is gone.
        let fake = FakeAgy::new(&layout);
        assert_eq!(go(Action::Install, &gemini, &fake).code, 0);
        let installed = snapshot(&gemini);
        let said = go_without_agy(Action::Uninstall, &gemini);
        assert_eq!(said.code, 1, "a missing agy must not read as success");
        assert_eq!(said.stdout, "");
        assert!(
            said.stderr
                .contains("Nothing was changed. To remove banto by hand")
        );
        for place in [
            layout.mcp_config(),
            layout.plugin_dir(),
            layout.tool_copy_dir(),
            layout.plugin_data_dir(),
        ] {
            assert!(
                said.stderr.contains(&place.display().to_string()),
                "{place:?} is not named: {said:?}"
            );
        }
        assert_eq!(snapshot(&gemini), installed);
    }

    #[test]
    fn uninstall_with_no_registration_needs_no_agy() {
        let (_keep, gemini, layout) = home();
        write_plugin(&layout, AgyShell::Cmd).unwrap();
        let said = go_without_agy(Action::Uninstall, &gemini);
        assert_eq!(said.code, 0, "{said:?}");
        assert!(!layout.plugin_dir().exists());
    }

    #[test]
    fn an_agy_that_fails_or_says_nothing_stops_the_install_before_the_plugin() {
        let (_keep, gemini, layout) = home();
        let before = snapshot(&gemini);
        let mut fake = FakeAgy::new(&layout);
        fake.fail = Some("Error: disk full");
        let said = go(Action::Install, &gemini, &fake);
        assert_eq!(said.code, 1);
        assert!(said.stderr.contains("disk full"), "{said:?}");
        assert!(said.stderr.contains("The plugin was not written"));
        assert_eq!(snapshot(&gemini), before);

        let mut quiet = FakeAgy::new(&layout);
        quiet.silent = true;
        let said = go(Action::Install, &gemini, &quiet);
        assert_eq!(said.code, 1);
        assert!(
            said.stderr.contains("does not show banto's entry"),
            "{said:?}"
        );
        assert!(!layout.plugin_dir().exists());
    }

    #[test]
    fn an_agy_that_does_not_remove_the_entry_stops_the_uninstall_before_the_plugin() {
        let (_keep, gemini, layout) = home();
        let fake = FakeAgy::new(&layout);
        assert_eq!(go(Action::Install, &gemini, &fake).code, 0);
        let mut quiet = FakeAgy::new(&layout);
        quiet.silent = true;
        let said = go(Action::Uninstall, &gemini, &quiet);
        assert_eq!(said.code, 1);
        assert!(
            said.stderr.contains("still has an entry named banto"),
            "{said:?}"
        );
        assert!(layout.plugin_dir().exists());
    }

    #[test]
    fn a_batch_file_agy_is_refused_for_the_registration_that_carries_a_percent() {
        let (_keep, gemini, layout) = home();
        let before = snapshot(&gemini);
        let fake = FakeAgy::new(&layout);
        let path = PathBuf::from(r"C:\npm\agy.CMD");
        let said = run(
            Action::Install,
            Some(AgyShell::Cmd),
            Some(&gemini),
            Some(Agy {
                path: &path,
                runner: &fake,
            }),
        );
        assert_eq!(said.code, 1);
        assert!(said.stderr.contains("is a batch file"), "{said:?}");
        assert_eq!(fake.calls(), 0);
        assert_eq!(snapshot(&gemini), before);
        assert!(is_batch_shim(Path::new("agy.bat")));
        assert!(!is_batch_shim(Path::new("agy.exe")));
        assert!(!is_batch_shim(Path::new("agy")));
    }

    #[test]
    fn nothing_is_done_where_banto_does_not_start_agy_or_has_no_home() {
        let (_keep, gemini, layout) = home();
        let before = snapshot(&gemini);
        let fake = FakeAgy::new(&layout);
        let path = PathBuf::from("agy");
        for action in [Action::Install, Action::Uninstall, Action::Check] {
            let said = run(
                action,
                None,
                Some(&gemini),
                Some(Agy {
                    path: &path,
                    runner: &fake,
                }),
            );
            assert_eq!(said.code, 1, "{action:?}");
            assert!(
                said.stderr.contains("Windows, macOS and Linux only"),
                "{said:?}"
            );
            let said = run(action, Some(AgyShell::Cmd), None, None);
            assert_eq!(said.code, 1, "{action:?}");
            assert!(said.stderr.contains("no home directory"), "{said:?}");
        }
        assert_eq!(fake.calls(), 0);
        assert_eq!(snapshot(&gemini), before);
    }

    #[test]
    fn the_facts_a_brigade_reads_are_the_ones_check_prints() {
        let (_keep, gemini, layout) = home();
        let fake = FakeAgy::new(&layout);
        use banto_core::config::AgyInstall;
        assert_eq!(
            read_facts(&layout, Some(AgyShell::Cmd), true).install(),
            AgyInstall::NotInstalled
        );
        go(Action::Install, &gemini, &fake);
        assert_eq!(
            read_facts(&layout, Some(AgyShell::Cmd), true).install(),
            AgyInstall::Ready
        );
        assert_eq!(
            read_facts(&layout, None, true).install(),
            AgyInstall::Unsupported
        );
    }

    #[test]
    fn the_probe_a_brigade_asks_follows_the_files_at_each_ask() {
        use crate::agy_launch::AgyInstallProbe;
        use banto_core::config::AgyInstall;
        let (_keep, gemini, layout) = home();
        let probe = FilesProbe::new(Some(layout.clone()), Some(AgyShell::Cmd));
        assert_eq!(probe.read(), AgyInstall::NotInstalled);
        let fake = FakeAgy::new(&layout);
        go(Action::Install, &gemini, &fake);
        assert_eq!(probe.read(), AgyInstall::Ready);
        std::fs::remove_dir_all(layout.plugin_dir()).unwrap();
        assert_eq!(probe.read(), AgyInstall::NotInstalled);
        assert_eq!(
            FilesProbe::new(Some(layout), None).read(),
            AgyInstall::Unsupported
        );
        assert_eq!(
            FilesProbe::new(None, Some(AgyShell::Cmd)).read(),
            AgyInstall::NotInstalled
        );
        assert_eq!(FilesProbe::new(None, None).read(), AgyInstall::Unsupported);
    }

    #[test]
    fn locate_finds_the_executable_the_way_the_pane_host_does() {
        let dir = tempfile::tempdir().unwrap();
        // Spelled as PATHEXT spells it: `resolve_program` appends the extension
        // as given, and only Windows treats `agy.exe` and `agy.EXE` as one file.
        let exe = dir.path().join("agy.EXE");
        std::fs::write(&exe, "").unwrap();
        let path = std::env::join_paths([dir.path()]).unwrap();
        assert_eq!(
            locate("agy", Some(&path), Some(OsStr::new(".COM;.EXE;.CMD"))),
            Some(exe.clone())
        );
        assert_eq!(
            locate("nothing", Some(&path), Some(OsStr::new(".EXE"))),
            None
        );
        assert_eq!(locate(exe.to_str().unwrap(), None, None), Some(exe.clone()));
        assert_eq!(
            locate(dir.path().join("gone.exe").to_str().unwrap(), None, None),
            None
        );
    }

    // ---- the `sh` shape ------------------------------------------------------

    #[test]
    fn install_with_sh_registers_a_bin_sh_c_script_and_writes_the_sh_plugin() {
        let (_keep, gemini, layout) = home();
        let fake = FakeAgy::new(&layout);

        let said = go_as(AgyShell::Sh, Action::Install, &gemini, &fake);
        assert_eq!(said.code, 0, "{said:?}");
        assert!(
            said.stdout
                .contains("registered:   agy mcp add banto /bin/sh -c if [ -n"),
            "{said:?}"
        );
        assert_eq!(
            fake.calls.borrow().as_slice(),
            [mcp_add_command(AgyShell::Sh)]
        );
        let scripts = layout.plugin_dir().join("scripts");
        assert_eq!(
            std::fs::read(scripts.join("hook.sh")).unwrap(),
            banto_core::agy_hook::HOOK_SH.as_bytes()
        );
        assert!(!scripts.join("hook.cmd").exists());

        // What it wrote is what check and a second install call ready and done.
        let said = go_as(AgyShell::Sh, Action::Check, &gemini, &fake);
        assert_eq!(said.code, 0, "{said:?}");
        assert!(said.stdout.contains("Ready:"), "{said:?}");
        let calls = fake.calls();
        let said = go_as(AgyShell::Sh, Action::Install, &gemini, &fake);
        assert!(said.stdout.contains("Nothing changed."), "{said:?}");
        assert_eq!(fake.calls(), calls);

        let said = go_as(AgyShell::Sh, Action::Uninstall, &gemini, &fake);
        assert_eq!(said.code, 0, "{said:?}");
        assert!(!layout.plugin_dir().exists());
    }

    #[test]
    fn a_home_set_up_for_the_other_shell_is_registered_again_and_not_refused() {
        let (_keep, gemini, layout) = home();
        let fake = FakeAgy::new(&layout);
        // As a Windows banto left it, on a `~/.gemini` that came here by sync.
        assert_eq!(go(Action::Install, &gemini, &fake).code, 0);

        let said = go_as(AgyShell::Sh, Action::Check, &gemini, &fake);
        assert_eq!(said.code, 1, "{said:?}");
        assert!(
            said.stdout
                .contains("the way banto does on another platform"),
            "{said:?}"
        );
        assert!(
            said.stdout.contains("differs from this banto's"),
            "{said:?}"
        );

        let said = go_as(AgyShell::Sh, Action::Install, &gemini, &fake);
        assert_eq!(said.code, 0, "{said:?}");
        assert_eq!(
            fake.calls.borrow().last().unwrap(),
            &mcp_add_command(AgyShell::Sh)
        );
        let said = go_as(AgyShell::Sh, Action::Check, &gemini, &fake);
        assert_eq!(said.code, 0, "{said:?}");
        // The Windows script is still there: banto's name, left for its own banto.
        assert!(
            layout
                .plugin_dir()
                .join("scripts")
                .join("hook.cmd")
                .exists()
        );

        // And the way back.
        let said = go_as(AgyShell::Cmd, Action::Install, &gemini, &fake);
        assert_eq!(said.code, 0, "{said:?}");
        assert_eq!(go(Action::Check, &gemini, &fake).code, 0);
    }

    #[test]
    fn uninstall_takes_out_a_registration_made_in_the_other_shape() {
        let (_keep, gemini, layout) = home();
        let fake = FakeAgy::new(&layout);
        assert_eq!(go(Action::Install, &gemini, &fake).code, 0);
        let said = go_as(AgyShell::Sh, Action::Uninstall, &gemini, &fake);
        assert_eq!(said.code, 0, "{said:?}");
        assert!(said.stdout.contains("registration: removed"), "{said:?}");
        assert!(!layout.plugin_dir().exists());
    }

    #[test]
    fn with_no_shell_the_probe_and_the_commands_decline_on_every_os() {
        let (_keep, gemini, layout) = home();
        let fake = FakeAgy::new(&layout);
        assert_eq!(go(Action::Install, &gemini, &fake).code, 0);
        let before = snapshot(&gemini);
        let calls = fake.calls();
        // Whatever is installed, a platform with no shell reads as unsupported.
        assert_eq!(
            FilesProbe::new(Some(layout), None).read(),
            AgyInstall::Unsupported
        );
        let path = PathBuf::from("agy");
        for action in [Action::Install, Action::Uninstall, Action::Check] {
            let said = run(
                action,
                None,
                Some(&gemini),
                Some(Agy {
                    path: &path,
                    runner: &fake,
                }),
            );
            assert_eq!(said.code, 1, "{action:?}");
            assert!(
                said.stderr.contains("Windows, macOS and Linux only"),
                "{said:?}"
            );
        }
        assert_eq!(fake.calls(), calls);
        assert_eq!(snapshot(&gemini), before);
    }
}
