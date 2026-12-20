//! The files and the process behind `banto agy install`, `uninstall` and `check`
//! (the decisions are `banto_core::agy_install`).
//!
//! This is the one place banto writes inside an agent's home, and only for those
//! two commands. No banto process runs them on its own: an operator runs them by
//! hand, and an E2E scenario or a measurement runs them inside a throwaway home,
//! never the real one (the exception to invariant 1 in `AGENTS.md`; its extent is
//! `docs/DISCIPLINE.md` Appendix A): the plugin directory
//! it makes and removes under `~/.gemini/config/plugins/` (and that `plugins/`
//! itself, when removing the plugin left it empty), and the two
//! directories agy makes for banto's names, which `uninstall` removes
//! ([`remove_made_by_agy`]). `mcp_config.json` is never written here: the
//! registration goes through `agy mcp add` / `remove` ([`AgyRunner`]), because the
//! file is shared with the Antigravity IDE and agy formats it itself. Reading is
//! all `check` does, and all the Brigade's own question about whether agy is set up
//! does ([`read_facts`] over a [`Layout`]).

use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use banto_core::agy_hook::{AgyShell, MCP_SERVER_NAME, PLUGIN_JSON, PLUGIN_NAME};
use banto_core::agy_install::{PluginDir, Registration, classify_registration};

/// Where agy keeps what banto installs, under the resolved gemini home
/// (`~/.gemini`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    gemini_home: PathBuf,
}

impl Layout {
    pub fn new(gemini_home: &Path) -> Self {
        Self {
            gemini_home: gemini_home.to_path_buf(),
        }
    }

    /// The layout around agy's own directory (`~/.gemini/antigravity-cli`), whose
    /// parent is the gemini home. `None` for a root with no parent.
    pub fn of_agy_home(agy_home: &crate::agy_home::AgyHome) -> Option<Self> {
        agy_home.root().parent().map(Self::new)
    }

    fn config_dir(&self) -> PathBuf {
        self.gemini_home.join("config")
    }

    /// The MCP servers agy and the Antigravity IDE both read.
    pub fn mcp_config(&self) -> PathBuf {
        self.config_dir().join("mcp_config.json")
    }

    /// Banto's plugin.
    pub fn plugin_dir(&self) -> PathBuf {
        self.config_dir().join("plugins").join(PLUGIN_NAME)
    }

    /// The copy of the server's tool descriptions agy makes once it has connected
    /// to a registered server.
    pub fn tool_copy_dir(&self) -> PathBuf {
        self.gemini_home
            .join("antigravity-cli")
            .join("mcp")
            .join(MCP_SERVER_NAME)
    }

    /// What agy makes for a plugin when it loads it; it can stay after the plugin
    /// is removed (measured: sometimes agy tidies it at its next start).
    pub fn plugin_data_dir(&self) -> PathBuf {
        self.gemini_home
            .join("antigravity-cli")
            .join("plugin_data")
            .join(PLUGIN_NAME)
    }
}

/// Banto's entry in `mcp_config.json`. A file that is not there is no entry; one
/// that cannot be read is [`Registration::Unreadable`], never "no entry", so a
/// permission error cannot be taken for a clean home.
pub fn read_registration(layout: &Layout, shell: AgyShell) -> Registration {
    match std::fs::read(layout.mcp_config()) {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(text) => classify_registration(shell, Some(&text)),
            Err(_) => Registration::Unreadable,
        },
        Err(err) if err.kind() == ErrorKind::NotFound => classify_registration(shell, None),
        Err(_) => Registration::Unreadable,
    }
}

/// What is at `plugins/banto/`, read without following a link out of it. The hook
/// script read is `shell`'s; a script of the other shell is not read (it is only
/// one of banto's names, [`only_banto_names`]).
pub fn read_plugin_dir(layout: &Layout, shell: AgyShell) -> PluginDir {
    let dir = layout.plugin_dir();
    let Ok(meta) = std::fs::symlink_metadata(&dir) else {
        return PluginDir::default();
    };
    let plain = meta.is_dir() && !meta.file_type().is_symlink();
    if !plain {
        return PluginDir {
            exists: true,
            ..PluginDir::default()
        };
    }
    let empty = std::fs::read_dir(&dir).is_ok_and(|mut entries| entries.next().is_none());
    let not_plain_inside = !PLUGIN_ENTRIES
        .iter()
        .all(|(relative, is_dir)| is_plain_entry(&dir.join(relative), *is_dir));
    // Not read through a link: what a link leads to is not banto's to look at either.
    let read = |relative: &str| {
        if not_plain_inside {
            None
        } else {
            std::fs::read_to_string(dir.join(relative)).ok()
        }
    };
    PluginDir {
        exists: true,
        plain: true,
        empty,
        not_plain_inside,
        only_banto_names: only_banto_names(&dir),
        manifest_missing: matches!(
            std::fs::symlink_metadata(dir.join("plugin.json")),
            Err(err) if err.kind() == ErrorKind::NotFound
        ),
        plugin_json: read("plugin.json"),
        hooks_json: read("hooks.json"),
        hook_script: read(&format!("scripts/{}", shell.hook_script_name())),
    }
}

/// The temporary file `plugin.json` is written to and renamed from.
const PLUGIN_JSON_TMP: &str = "plugin.json.tmp";

/// What `install` writes into the plugin directory, and whether each is a directory.
/// Both shells' scripts: a directory written on another platform is banto's, and
/// its script is checked as a link or a directory all the same.
const PLUGIN_ENTRIES: [(&str, bool); 6] = [
    ("plugin.json", false),
    (PLUGIN_JSON_TMP, false),
    ("hooks.json", false),
    ("scripts", true),
    ("scripts/hook.cmd", false),
    ("scripts/hook.sh", false),
];

/// An entry that is not there is fine (a stop halfway leaves some out); one that is
/// there has to be what `install` makes it: a regular file, a real directory, and
/// never a link, which `fs::write` would follow.
fn is_plain_entry(path: &Path, is_dir: bool) -> bool {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            // `symlink_metadata` does not follow, so a link is neither of these.
            let kind = meta.file_type();
            if is_dir {
                kind.is_dir()
            } else {
                kind.is_file()
            }
        }
        Err(err) => err.kind() == ErrorKind::NotFound,
    }
}

/// Every name in the directory, and in `scripts/`, is one `install` writes.
fn only_banto_names(dir: &Path) -> bool {
    let names = |path: &Path| -> Option<Vec<String>> {
        std::fs::read_dir(path)
            .ok()?
            .map(|entry| Some(entry.ok()?.file_name().to_string_lossy().into_owned()))
            .collect()
    };
    let Some(top) = names(dir) else {
        return false;
    };
    let known = ["plugin.json", "hooks.json", "scripts", PLUGIN_JSON_TMP];
    if !top.iter().all(|name| known.contains(&name.as_str())) {
        return false;
    }
    !top.iter().any(|name| name == "scripts")
        || names(&dir.join("scripts"))
            .is_some_and(|inner| inner.iter().all(|n| n == "hook.cmd" || n == "hook.sh"))
}

/// Both halves, read in one go: five small files at most, no process. Where there
/// is no shell (`None`) nothing is read: every command declines there before it
/// looks, and a file under `~/.gemini` that nothing needs is not opened.
pub fn read_facts(
    layout: &Layout,
    shell: Option<AgyShell>,
    agy_found: bool,
) -> banto_core::agy_install::Facts {
    let (registration, plugin) = match shell {
        Some(shell) => (
            read_registration(layout, shell),
            banto_core::agy_install::classify_plugin(shell, &read_plugin_dir(layout, shell)),
        ),
        None => (
            Registration::Absent,
            banto_core::agy_install::PluginState::Absent,
        ),
    };
    banto_core::agy_install::Facts {
        shell,
        agy_found,
        registration,
        plugin,
    }
}

/// Write the plugin's three files, for `shell`. Safe to repeat: each is replaced
/// whole. A script of the other shell that is already there is left alone: it is
/// banto's name, `uninstall` removes the directory as a whole, and what the other
/// platform's banto does with a directory kept in sync is its own check's to say.
///
/// `plugin.json` goes last, to a temporary file that is renamed into place. It is
/// the file that says the directory is banto's, so a stop at any earlier point
/// leaves a directory without a manifest and with banto's names only, which a
/// later `install` or `uninstall` reads as banto's own leftover
/// ([`banto_core::agy_install::PluginState::Stale`]); a manifest that was half
/// written would read as someone else's directory and could be neither mended nor
/// removed.
pub fn write_plugin(layout: &Layout, shell: AgyShell) -> std::io::Result<()> {
    let dir = layout.plugin_dir();
    std::fs::create_dir_all(dir.join("scripts"))?;
    // The bytes as they are: `fs::write` translates nothing, so a batch file stays
    // CRLF and a shell script LF. No execute bit is set: the hook is run as
    // `sh scripts/hook.sh`, and `check` does not ask for one.
    std::fs::write(dir.join("hooks.json"), shell.hooks_json())?;
    std::fs::write(
        dir.join("scripts").join(shell.hook_script_name()),
        shell.hook_script(),
    )?;
    let temporary = dir.join(PLUGIN_JSON_TMP);
    std::fs::write(&temporary, PLUGIN_JSON)?;
    std::fs::rename(temporary, dir.join("plugin.json"))
}

/// Remove banto's plugin directory; `true` when there was one. The caller has
/// already read it as banto's. `plugins/` is [`remove_plugins_dir_if_empty`], a
/// separate step so that its failure is not reported as this one's.
pub fn remove_plugin(layout: &Layout) -> std::io::Result<bool> {
    remove_dir_if_there(&layout.plugin_dir())
}

/// Remove `plugins/` if it holds nothing, after the plugin was taken out of it
/// (`install` makes it where agy has not, and an empty one left behind is a change
/// to agy's home that `install` caused). The code cannot tell who made it, so this
/// takes any `plugins/` that the plugin's removal left empty. One with anything
/// else in it stays: `remove_dir` fails on a directory that is not empty, and that
/// is the check. So does a link: `plugins/` that is a symlink or a junction leads
/// somewhere else, and on Windows `remove_dir` removes a junction even when its
/// target has files.
pub fn remove_plugins_dir_if_empty(layout: &Layout) -> std::io::Result<()> {
    let Some(plugins) = layout.plugin_dir().parent().map(Path::to_path_buf) else {
        return Ok(());
    };
    match std::fs::symlink_metadata(&plugins) {
        Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => {}
        Ok(_) => return Ok(()),
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err),
    }
    match std::fs::remove_dir(&plugins) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == ErrorKind::DirectoryNotEmpty => Ok(()),
        Err(err) => Err(err),
    }
}

/// Remove what agy made for banto's names: the copy of the tool descriptions and
/// the plugin's data directory. Returns the ones that were there.
pub fn remove_made_by_agy(layout: &Layout) -> std::io::Result<Vec<PathBuf>> {
    let mut removed = Vec::new();
    for dir in [layout.tool_copy_dir(), layout.plugin_data_dir()] {
        if remove_dir_if_there(&dir)? {
            removed.push(dir);
        }
    }
    Ok(removed)
}

/// `remove_dir_all` that does not mind a path that is not there. It removes a
/// link and not what the link points to.
fn remove_dir_if_there(dir: &Path) -> std::io::Result<bool> {
    match std::fs::remove_dir_all(dir) {
        Ok(()) => Ok(true),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err),
    }
}

// ---------------------------------------------------------------------------
// The process.
// ---------------------------------------------------------------------------

/// Runs `agy` with arguments. A trait because the commands need a real agy to run
/// against, and a test has none.
pub trait AgyRunner {
    /// Standard output (trimmed) when `agy` exits 0; otherwise what it said.
    fn run(&self, args: &[String]) -> Result<String, String>;
}

/// A call that outlives this is a hung agy: `agy mcp add` is a file edit.
const RUN_TIMEOUT: Duration = Duration::from_secs(60);

/// The real `agy`.
pub struct AgyProcess {
    program: PathBuf,
}

impl AgyProcess {
    pub fn new(program: PathBuf) -> Self {
        Self { program }
    }
}

impl AgyRunner for AgyProcess {
    fn run(&self, args: &[String]) -> Result<String, String> {
        run_captured(&self.program, args, RUN_TIMEOUT)
    }
}

/// What a pipe has delivered so far, and a signal for when it ended.
struct Drain {
    text: Arc<Mutex<Vec<u8>>>,
    ended: Receiver<()>,
}

impl Drain {
    /// Read `pipe` on a thread, a chunk at a time into a buffer that can be read at
    /// any moment: the pipe may never end, because a grandchild of the child can hold
    /// its write end after the child has gone, and what has arrived is still owed to
    /// the caller. The thread is not joined.
    fn start<R: Read + Send + 'static>(pipe: Option<R>) -> Self {
        let text = Arc::new(Mutex::new(Vec::new()));
        let (ended_tx, ended) = channel();
        let sink = Arc::clone(&text);
        std::thread::spawn(move || {
            if let Some(mut pipe) = pipe {
                let mut chunk = [0u8; 4096];
                while let Ok(read) = pipe.read(&mut chunk) {
                    if read == 0 {
                        break;
                    }
                    sink.lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .extend_from_slice(&chunk[..read]);
                }
            }
            let _ = ended_tx.send(());
        });
        Self { text, ended }
    }

    /// What the pipe delivered, once it has ended or `deadline` has come.
    fn collect(&self, deadline: Instant) -> String {
        // Timed out and disconnected both mean: take what there is.
        let _ = self
            .ended
            .recv_timeout(deadline.saturating_duration_since(Instant::now()));
        let bytes = self
            .text
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        String::from_utf8_lossy(&bytes).trim().to_string()
    }
}

/// Run `program`, and answer standard output when it exits 0. `timeout` bounds the
/// whole call: the wait for the exit, and then the wait for the output to end. A
/// child that exits and leaves a grandchild holding its pipes would otherwise hold
/// this call, and an `install`, for as long as the grandchild lives; what the
/// pipes delivered by the deadline is used, and the exit status decides success.
fn run_captured(program: &Path, args: &[String], timeout: Duration) -> Result<String, String> {
    let mut command = Command::new(program);
    command.args(args);
    run_command(
        command,
        &format!("{} {}", program.display(), args.join(" ")),
        timeout,
    )
}

/// [`run_captured`] for a command that is already built, which a test gives an
/// environment. `shown` is how it is named in what is said about it.
fn run_command(mut command: Command, shown: &str, timeout: Duration) -> Result<String, String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("could not run {program}: {err}"))?;
    // Both pipes are read on threads: a child that fills one while this loop waits
    // for it to exit would otherwise block on its write.
    let stdout = Drain::start(child.stdout.take());
    let stderr = Drain::start(child.stderr.take());
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                // What had arrived says where it was stuck.
                let said = [
                    stderr.collect(Instant::now()),
                    stdout.collect(Instant::now()),
                ]
                .into_iter()
                .find(|text| !text.is_empty());
                return Err(match said {
                    Some(said) => {
                        format!("`{shown}` did not finish within {timeout:?}; it had said: {said}")
                    }
                    None => format!("`{shown}` did not finish within {timeout:?}"),
                });
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(err) => return Err(format!("could not wait for `{shown}`: {err}")),
        }
    };
    let deadline = started + timeout;
    let out = stdout.collect(deadline);
    let err = stderr.collect(deadline);
    if status.success() {
        return Ok(out);
    }
    let said = if err.is_empty() { out } else { err };
    let code = status
        .code()
        .map_or_else(|| "a signal".to_string(), |code| format!("exit {code}"));
    Err(format!("`{shown}` failed ({code}): {said}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use banto_core::agy_hook::{HOOK_CMD, HOOK_SH, HOOKS_JSON_SH};
    use banto_core::agy_install::PluginState;

    fn layout() -> (tempfile::TempDir, Layout) {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(&dir.path().join(".gemini"));
        (dir, layout)
    }

    #[test]
    fn the_places_are_the_ones_the_lab_found() {
        let layout = Layout::new(Path::new("/h/.gemini"));
        let rel = |path: PathBuf| path.strip_prefix("/h/.gemini").unwrap().to_path_buf();
        assert_eq!(
            rel(layout.mcp_config()),
            Path::new("config").join("mcp_config.json")
        );
        assert_eq!(
            rel(layout.plugin_dir()),
            Path::new("config").join("plugins").join("banto")
        );
        assert_eq!(
            rel(layout.tool_copy_dir()),
            Path::new("antigravity-cli").join("mcp").join("banto")
        );
        assert_eq!(
            rel(layout.plugin_data_dir()),
            Path::new("antigravity-cli")
                .join("plugin_data")
                .join("banto")
        );
    }

    #[test]
    fn the_layout_of_agys_own_directory_is_the_one_around_it() {
        let gemini = Path::new("/h/.gemini");
        let agy_home = crate::agy_home::AgyHome::in_gemini_home(gemini);
        assert_eq!(Layout::of_agy_home(&agy_home), Some(Layout::new(gemini)));
    }

    #[test]
    fn an_empty_home_reads_as_nothing_installed() {
        let (_keep, layout) = layout();
        let facts = read_facts(&layout, Some(AgyShell::Cmd), true);
        assert_eq!(facts.registration, Registration::Absent);
        assert_eq!(facts.plugin, PluginState::Absent);
    }

    #[test]
    fn what_write_plugin_writes_reads_back_as_current_and_byte_for_byte() {
        let (_keep, layout) = layout();
        write_plugin(&layout, AgyShell::Cmd).unwrap();
        write_plugin(&layout, AgyShell::Cmd).unwrap();
        assert_eq!(
            read_facts(&layout, Some(AgyShell::Cmd), true).plugin,
            PluginState::Current
        );
        let script = std::fs::read(layout.plugin_dir().join("scripts").join("hook.cmd")).unwrap();
        assert_eq!(script, HOOK_CMD.as_bytes());
        assert!(script.windows(2).any(|pair| pair == b"\r\n"));
    }

    #[test]
    fn an_unreadable_config_is_not_a_clean_home() {
        let (_keep, layout) = layout();
        std::fs::create_dir_all(layout.mcp_config().parent().unwrap()).unwrap();
        // A directory where the file should be: reading it fails, and not with
        // "not found".
        std::fs::create_dir(layout.mcp_config()).unwrap();
        assert_eq!(
            read_registration(&layout, AgyShell::Cmd),
            Registration::Unreadable
        );
        std::fs::remove_dir(layout.mcp_config()).unwrap();
        std::fs::write(layout.mcp_config(), [0xff, 0xfe, 0x00]).unwrap();
        assert_eq!(
            read_registration(&layout, AgyShell::Cmd),
            Registration::Unreadable
        );
    }

    #[test]
    fn a_plugin_directory_that_is_a_file_is_not_banto_s() {
        let (_keep, layout) = layout();
        std::fs::create_dir_all(layout.plugin_dir().parent().unwrap()).unwrap();
        std::fs::write(layout.plugin_dir(), "x").unwrap();
        assert_eq!(
            read_facts(&layout, Some(AgyShell::Cmd), true).plugin,
            PluginState::Foreign
        );
    }

    #[test]
    fn writing_leaves_no_temporary_file_and_the_manifest_is_the_last_thing_in() {
        let (_keep, layout) = layout();
        write_plugin(&layout, AgyShell::Cmd).unwrap();
        assert!(!layout.plugin_dir().join(PLUGIN_JSON_TMP).exists());
        // What a stop before the rename leaves: banto's names, no manifest.
        std::fs::remove_file(layout.plugin_dir().join("plugin.json")).unwrap();
        let read = read_plugin_dir(&layout, AgyShell::Cmd);
        assert!(read.only_banto_names && !read.not_plain_inside);
        assert_eq!(
            read_facts(&layout, Some(AgyShell::Cmd), true).plugin,
            PluginState::Stale
        );
        std::fs::write(layout.plugin_dir().join(PLUGIN_JSON_TMP), "{\"na").unwrap();
        assert_eq!(
            read_facts(&layout, Some(AgyShell::Cmd), true).plugin,
            PluginState::Stale
        );
        // ...and writing again mends it, the leftover included.
        write_plugin(&layout, AgyShell::Cmd).unwrap();
        assert_eq!(
            read_facts(&layout, Some(AgyShell::Cmd), true).plugin,
            PluginState::Current
        );
        assert!(!layout.plugin_dir().join(PLUGIN_JSON_TMP).exists());
    }

    #[test]
    fn a_directory_with_a_name_banto_never_writes_and_no_manifest_is_not_banto_s() {
        let (_keep, layout) = layout();
        write_plugin(&layout, AgyShell::Cmd).unwrap();
        std::fs::remove_file(layout.plugin_dir().join("plugin.json")).unwrap();
        std::fs::write(layout.plugin_dir().join("README.md"), "mine").unwrap();
        assert_eq!(
            read_facts(&layout, Some(AgyShell::Cmd), true).plugin,
            PluginState::Foreign
        );
        std::fs::remove_file(layout.plugin_dir().join("README.md")).unwrap();
        std::fs::write(layout.plugin_dir().join("scripts").join("other.cmd"), "x").unwrap();
        assert_eq!(
            read_facts(&layout, Some(AgyShell::Cmd), true).plugin,
            PluginState::Foreign
        );
    }

    #[cfg(any(unix, windows))]
    fn link_file(target: &Path, link: &Path) -> bool {
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(target, link);
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_file(target, link);
        made.is_ok()
    }

    // A link in the directory is read as someone else's before anything is written, so
    // `write_plugin` is never reached to write through it. Where the machine will not
    // make a symlink (an unprivileged Windows account) there is nothing to test.
    #[test]
    fn a_link_inside_the_plugin_directory_is_foreign_and_is_not_followed() {
        for name in [
            "plugin.json",
            "hooks.json",
            "scripts/hook.cmd",
            // Not there after a write, but what `plugin.json` is written to first:
            // a link in its place would take the manifest to wherever it leads.
            PLUGIN_JSON_TMP,
        ] {
            let (keep, layout) = layout();
            write_plugin(&layout, AgyShell::Cmd).unwrap();
            let elsewhere = keep.path().join("elsewhere");
            std::fs::write(&elsewhere, "not banto's").unwrap();
            let inside = layout.plugin_dir().join(name);
            std::fs::remove_file(&inside).ok();
            if !link_file(&elsewhere, &inside) {
                return;
            }
            let read = read_plugin_dir(&layout, AgyShell::Cmd);
            assert!(read.not_plain_inside, "{name}");
            assert_eq!(
                read_facts(&layout, Some(AgyShell::Cmd), true).plugin,
                PluginState::Foreign,
                "{name}"
            );
            assert_eq!(std::fs::read_to_string(&elsewhere).unwrap(), "not banto's");
        }
    }

    // A manifest that is there and cannot be read as a banto manifest is someone
    // else's, whatever else the directory holds: only a missing one is what a stop
    // halfway leaves.
    #[test]
    fn a_manifest_that_cannot_be_read_is_not_taken_for_a_leftover() {
        let manifest = |layout: &Layout| layout.plugin_dir().join("plugin.json");
        let with_mark = [&[0xef, 0xbb, 0xbf][..], PLUGIN_JSON.as_bytes()].concat();
        let cases: [(&str, Vec<u8>); 4] = [
            ("a byte-order mark", with_mark),
            ("not UTF-8", vec![0xff, 0xfe, 0x00]),
            ("a trailing comma", br#"{"name":"banto",}"#.to_vec()),
            ("empty", Vec::new()),
        ];
        for (what, bytes) in cases {
            let (_keep, layout) = layout();
            write_plugin(&layout, AgyShell::Cmd).unwrap();
            std::fs::write(manifest(&layout), bytes).unwrap();
            let read = read_plugin_dir(&layout, AgyShell::Cmd);
            assert!(!read.manifest_missing && read.only_banto_names, "{what}");
            assert_eq!(
                read_facts(&layout, Some(AgyShell::Cmd), true).plugin,
                PluginState::Foreign,
                "{what}"
            );
        }
        // Missing, with banto's names only: banto's own leftover.
        let (_keep, layout) = layout();
        write_plugin(&layout, AgyShell::Cmd).unwrap();
        std::fs::remove_file(manifest(&layout)).unwrap();
        assert!(read_plugin_dir(&layout, AgyShell::Cmd).manifest_missing);
        assert_eq!(
            read_facts(&layout, Some(AgyShell::Cmd), true).plugin,
            PluginState::Stale
        );
    }

    #[test]
    fn removing_the_plugin_takes_the_plugins_directory_only_when_it_was_left_empty() {
        let (_keep, layout) = layout();
        let plugins = layout.plugin_dir().parent().unwrap().to_path_buf();
        let remove = |layout: &Layout| {
            let removed = remove_plugin(layout).unwrap();
            if removed {
                remove_plugins_dir_if_empty(layout).unwrap();
            }
            removed
        };
        write_plugin(&layout, AgyShell::Cmd).unwrap();
        assert!(remove(&layout));
        assert!(!plugins.exists(), "the removal left it empty, so it goes");

        // Someone else's plugin beside it: it stays, and so does the directory.
        write_plugin(&layout, AgyShell::Cmd).unwrap();
        std::fs::create_dir(plugins.join("other")).unwrap();
        assert!(remove(&layout));
        assert!(plugins.join("other").is_dir());

        // Nothing of banto's to remove: an empty `plugins/` is not touched.
        std::fs::remove_dir(plugins.join("other")).unwrap();
        assert!(!remove(&layout));
        assert!(plugins.is_dir());
    }

    // `plugins/` that is a link leads to someone else's directory; on Windows
    // `remove_dir` on a junction removes the link even when its target is not empty.
    // The plugin is removed through the link, and the link and its target stay.
    #[test]
    fn a_plugins_directory_that_is_a_link_is_left_alone() {
        let (keep, layout) = layout();
        let plugins = layout.plugin_dir().parent().unwrap().to_path_buf();
        let target = keep.path().join("somewhere-else");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::create_dir_all(plugins.parent().unwrap()).unwrap();
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(&target, &plugins);
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_dir(&target, &plugins);
        // An unprivileged Windows account cannot make one: nothing to try there.
        if made.is_err() {
            return;
        }
        write_plugin(&layout, AgyShell::Cmd).unwrap();
        assert!(remove_plugin(&layout).unwrap());
        remove_plugins_dir_if_empty(&layout).unwrap();
        assert!(
            std::fs::symlink_metadata(&plugins)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert!(target.is_dir());
    }

    #[test]
    fn removing_takes_what_is_there_and_does_not_mind_what_is_not() {
        let (_keep, layout) = layout();
        write_plugin(&layout, AgyShell::Cmd).unwrap();
        std::fs::create_dir_all(layout.tool_copy_dir()).unwrap();
        std::fs::write(layout.tool_copy_dir().join("tools.json"), "{}").unwrap();
        assert!(remove_plugin(&layout).unwrap());
        assert!(!remove_plugin(&layout).unwrap());
        assert!(!layout.plugin_dir().exists());
        let gone = remove_made_by_agy(&layout).unwrap();
        assert_eq!(gone, vec![layout.tool_copy_dir()]);
        assert!(remove_made_by_agy(&layout).unwrap().is_empty());
    }

    // The runner, against a program every machine running these tests has: the test
    // binary itself, which lists its tests for `--list` and refuses an option it does
    // not know.
    // The runner's timeout and a pipe that outlives the child are tried against the
    // test binary itself, started so that the one test below runs as the child. The
    // environment variable is on the command and not on this process, so no other
    // test sees it.
    const CHILD_MODE: &str = "BANTO_RUNNER_TEST_CHILD_MODE";
    const CHILD_TEST: &str = "this_test_is_the_child_of_the_runner_tests";

    fn child(mode: &str) -> Command {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([CHILD_TEST, "--nocapture"])
            .env(CHILD_MODE, mode);
        command
    }

    /// Not a test: what the runner tests start. Without the variable it does nothing.
    #[test]
    fn this_test_is_the_child_of_the_runner_tests() {
        let Ok(mode) = std::env::var(CHILD_MODE) else {
            return;
        };
        match mode.as_str() {
            "hang" => {
                println!("the child started");
                std::thread::sleep(Duration::from_secs(120));
            }
            // Say something, start a grandchild that keeps this child's pipes (it
            // inherits them) for a few seconds, and exit at once.
            "leave-a-grandchild" => {
                println!("the child said this");
                // Not waited for: that it outlives this process is the point.
                #[allow(clippy::zombie_processes)]
                let _grandchild = child("linger").spawn().unwrap();
            }
            "linger" => std::thread::sleep(Duration::from_secs(10)),
            _ => {}
        }
    }

    #[test]
    fn a_child_that_does_not_finish_is_stopped_at_the_timeout() {
        let started = Instant::now();
        // The child says it has started before it hangs. The timeout is long enough
        // for a slow first start of the test binary (a virus scanner can take
        // seconds), so that what it said has arrived when the call gives up.
        let err = run_command(child("hang"), "the child", Duration::from_secs(5)).unwrap_err();
        assert!(err.contains("did not finish within"), "{err}");
        assert!(err.contains("the child started"), "{err}");
        assert!(started.elapsed() < Duration::from_secs(30), "{err}");
    }

    #[test]
    fn a_pipe_held_open_after_the_child_exits_does_not_hold_the_call() {
        let started = Instant::now();
        let said = run_command(
            child("leave-a-grandchild"),
            "the child",
            Duration::from_secs(3),
        )
        .unwrap();
        // The child exited 0 and the grandchild still has the pipes: the call returns
        // at the deadline with what had arrived, long before the grandchild is done.
        // The margins are wide for a slow first start (a virus scanner).
        assert!(said.contains("the child said this"), "{said}");
        assert!(
            started.elapsed() < Duration::from_secs(8),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn the_runner_returns_standard_output_and_names_a_failure() {
        let me = std::env::current_exe().unwrap();
        let args = |list: &[&str]| list.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        let out = run_captured(&me, &args(&["--list"]), Duration::from_secs(60)).unwrap();
        assert!(out.contains("the_runner_returns_standard_output_and_names_a_failure"));
        let err =
            run_captured(&me, &args(&["--no-such-option"]), Duration::from_secs(60)).unwrap_err();
        assert!(err.contains("failed (exit"), "{err}");
        assert!(err.contains("--no-such-option"), "{err}");
        let missing = run_captured(Path::new("no-such-agy-here"), &[], Duration::from_secs(1));
        assert!(missing.unwrap_err().starts_with("could not run"));
    }

    #[test]
    fn what_write_plugin_writes_for_sh_reads_back_as_current_in_lf_bytes_and_sets_no_mode() {
        let (_keep, layout) = layout();
        write_plugin(&layout, AgyShell::Sh).unwrap();
        write_plugin(&layout, AgyShell::Sh).unwrap();
        let sh = Some(AgyShell::Sh);
        assert_eq!(read_facts(&layout, sh, true).plugin, PluginState::Current);
        let scripts = layout.plugin_dir().join("scripts");
        let script = std::fs::read(scripts.join("hook.sh")).unwrap();
        assert_eq!(script, HOOK_SH.as_bytes());
        assert!(!script.contains(&b'\r'));
        assert_eq!(
            std::fs::read(layout.plugin_dir().join("hooks.json")).unwrap(),
            HOOKS_JSON_SH.as_bytes()
        );
        // The other shell's script is not written, and the same plugin is stale for it.
        assert!(!scripts.join("hook.cmd").exists());
        assert_eq!(
            read_facts(&layout, Some(AgyShell::Cmd), true).plugin,
            PluginState::Stale
        );
        // The hook runs through `sh`, so `check` must not need an execute bit.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(scripts.join("hook.sh"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o111, 0, "{mode:o}");
        }
    }

    #[test]
    fn a_plugin_of_one_shell_is_banto_s_to_the_other_and_is_rewritten_not_refused() {
        let (_keep, layout) = layout();
        write_plugin(&layout, AgyShell::Cmd).unwrap();
        let sh = Some(AgyShell::Sh);
        // Stale and not foreign: the directory holds only banto's names.
        assert_eq!(read_facts(&layout, sh, true).plugin, PluginState::Stale);
        write_plugin(&layout, AgyShell::Sh).unwrap();
        assert_eq!(read_facts(&layout, sh, true).plugin, PluginState::Current);
        // Both scripts side by side are both banto's names.
        assert_eq!(
            std::fs::read(layout.plugin_dir().join("scripts").join("hook.cmd")).unwrap(),
            HOOK_CMD.as_bytes()
        );
        assert_eq!(
            read_facts(&layout, Some(AgyShell::Cmd), true).plugin,
            PluginState::Stale
        );
    }

    #[test]
    fn a_registration_in_the_other_shape_reads_as_banto_s_in_both_directions() {
        let (_keep, layout) = layout();
        let config = layout.mcp_config();
        std::fs::create_dir_all(config.parent().unwrap()).unwrap();
        for form in [AgyShell::Cmd, AgyShell::Sh] {
            let entry = serde_json::json!({"mcpServers": {"banto": {
                "args": banto_core::agy_install::mcp_args_for(form),
                "command": banto_core::agy_install::mcp_command(form),
                "disabled": false}}});
            std::fs::write(&config, entry.to_string()).unwrap();
            for read_as in [AgyShell::Cmd, AgyShell::Sh] {
                let expected = if read_as == form {
                    Registration::Banto { disabled: false }
                } else {
                    Registration::BantoOtherShape
                };
                assert_eq!(read_registration(&layout, read_as), expected);
            }
        }
    }

    #[test]
    fn with_no_shell_nothing_is_read_from_the_home() {
        let (_keep, layout) = layout();
        // Not even a file that would otherwise be refused as unreadable.
        std::fs::create_dir_all(layout.mcp_config().parent().unwrap()).unwrap();
        std::fs::write(layout.mcp_config(), [0xff, 0xfe]).unwrap();
        let facts = read_facts(&layout, None, true);
        assert_eq!(facts.shell, None);
        assert_eq!(facts.registration, Registration::Absent);
        assert_eq!(facts.plugin, PluginState::Absent);
    }
}
