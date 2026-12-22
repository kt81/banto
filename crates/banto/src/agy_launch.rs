//! What starting an agy Brigade Director needs from outside the core: whether
//! agy's side of a Brigade is installed ([`AgyInstallProbe`], reached through
//! [`AgyInstallSource`]) and the variables the pane is started with
//! ([`director`]).
//!
//! The install is asked twice. The core asks first, before any route that would
//! start an agy Director does anything (`Cmd::ReadAgyInstall`), so that a refusal
//! leaves no Brigade, no pane and no settings behind. Every open of a Brigade
//! member then leaves through `embedded::emporium`'s `execute_open_embedded`,
//! whichever route asked for it (forming a Brigade from an agy row, staging a
//! Brigade again, restarting banto, re-opening a Director); that is the last
//! guard, and it judges by the newest reading ([`AgyInstallSource::last`]) so
//! that no route can start a Director in a shape another would refuse.
//!
//! A reading is taken for each attempt and kept only as the newest: the operator
//! may run `banto agy install` in another terminal between two attempts, and the
//! second has to see it without a restart.
//!
//! An agy pane outside any brigade is opened either way, so nothing is asked
//! before it: one reading is started with the UI, and where the newest is still
//! missing or says agy is not set up, the open reads again on the spot
//! ([`AgyInstallSource::read_now`]) rather than go without on an old answer.

use std::collections::BTreeSet;
use std::panic::{self, AssertUnwindSafe};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};

use banto_core::engine::Event;

use banto_core::agy_hook::{AgyShell, pane_env};
use banto_core::config::{AgyInstall, CodexHookFacts, MemberRefusal, member_refusal_here};
use banto_core::model::{AgentKind, AgySupport, BrigadeRole};

use crate::launch::AgyDirector;

/// Reads whether what `banto agy install` puts in agy's home is in place. A
/// trait because the real reading is files on disk (`agy_cli::FilesProbe`) and the
/// core is handed only the answer, as a fact ([`member_refusal`]).
pub(crate) trait AgyInstallProbe {
    fn read(&self) -> AgyInstall;
}

/// Where the loop asks for a reading and collects it, as
/// [`crate::embedded::queue_worker::CodexQueue`] does for `codex queue`: the
/// reading touches the disk, and the loop is also what draws the screen, so it is
/// taken on a thread and comes back as an `Event`.
pub(crate) trait AgyInstallSource {
    /// Start a reading. Never waits. Returns the events already known: none in
    /// the ordinary case, and the answer itself when no reading can be started, so
    /// that what is held for it is never held for good.
    fn ask(&self) -> Vec<Event>;
    /// The readings that arrived since the last call. Never waits.
    fn answers(&self) -> Vec<Event>;
    /// The newest reading, `None` before the first.
    fn last(&self) -> Option<AgyInstall>;
    /// Take a reading now, on the caller's thread, for a launch that cannot wait
    /// for an `Event`. It becomes the newest one.
    fn read_now(&self) -> AgyInstall;
    /// The shell this platform runs agy's commands with, `None` where banto starts
    /// no agy members. Asked here and not read from `cfg!` at the launch so that a
    /// test sets it, and so that the launch uses the same one the reading did.
    fn shell(&self) -> Option<AgyShell>;
}

/// The shell agy's commands are run with on this operating system: `cmd` on
/// Windows, `sh` on macOS and Linux, and none elsewhere (a Director is refused).
/// The one `cfg!` that decides the shape of everything banto installs for agy; the
/// rest take it as an argument so that both shapes are tested on every OS.
pub(crate) fn agy_shell_here() -> Option<AgyShell> {
    if cfg!(windows) {
        Some(AgyShell::Cmd)
    } else if cfg!(any(target_os = "macos", target_os = "linux")) {
        Some(AgyShell::Sh)
    } else {
        None
    }
}

/// The `PWD` an agy pane is started with, for every agy pane on a Unix shell
/// (a standalone session, a Director, a Worker). A pane inherits banto's own
/// `PWD`, and agy takes its workspace from `PWD` when that names the same folder
/// as the one it really runs in, so banto started from a path spelled differently
/// (a capital where the folder has none) made agy ask about a workspace spelled
/// that way and trust it under another name. Set, never removed: an agy with no
/// `PWD` falls back to the folder it is in, which is the same as `cwd` only when
/// that folder has one spelling.
///
/// `None` leaves the variable as banto inherited it: another product's pane, the
/// `cmd` shell (Windows has no `PWD` for agy to read), and a `cwd` that is not an
/// absolute UTF-8 path (`.` is whatever banto stands in, which is not a spelling
/// to hand on).
pub(crate) fn agy_pane_pwd(
    agent: AgentKind,
    shell: Option<AgyShell>,
    cwd: &Path,
) -> Option<(String, String)> {
    if agent != AgentKind::Agy || shell != Some(AgyShell::Sh) {
        return None;
    }
    let cwd = cwd.to_str()?;
    banto_core::agy_trust::is_absolute(cwd, banto_core::agy_trust::TrustRule::Exact)
        .then(|| ("PWD".to_string(), cwd.to_string()))
}

/// How agy compares a Worker's folder with its trust list on this operating
/// system. Chosen here and read by both the UI and `_mcp`, which are separate
/// processes: a rule set in one alone would let the picker and `add_workers`
/// answer differently about one folder.
pub(crate) fn agy_trust_rule_here() -> banto_core::agy_trust::TrustRule {
    if cfg!(windows) {
        banto_core::agy_trust::TrustRule::Windows
    } else {
        banto_core::agy_trust::TrustRule::Exact
    }
}

/// Which Brigade roles this machine runs agy in. The Worker is the OSes its hold
/// and wake were measured on: Windows, macOS and Linux. Kept apart from
/// [`agy_shell_here`] although both are true on the same three OSes, so that a
/// further OS with a shell and no measured Worker is one line here. The Goinkyo and
/// the Planner run on the same three. Their first turn, hold, write deny and resume
/// were measured live with a real model on Windows and macOS
/// (`docs/requirements/agy-data-sources-observed-macos-2026-12-10.md`), and on Linux
/// against a stand-in model
/// (`docs/requirements/agy-data-sources-observed-linux-2026-12-20.md`). The one
/// place that reads the OS for this: the core takes the answer as a value and tests
/// every arm on every OS, and `_mcp` and the emporium read it from here too.
pub(crate) fn agy_support_here() -> AgySupport {
    AgySupport {
        worker: cfg!(any(windows, target_os = "macos", target_os = "linux")),
        goinkyo: cfg!(any(windows, target_os = "macos", target_os = "linux")),
        planner: cfg!(any(windows, target_os = "macos", target_os = "linux")),
    }
}

/// The probe and the newest thing it answered, shared by the thread and
/// [`AgyInstallSource::read_now`].
struct Readings {
    probe: Box<dyn AgyInstallProbe + Send + Sync>,
    started: AtomicU64,
    /// The number of the newest reading, by when it was started, and its answer.
    newest: Mutex<(u64, Option<AgyInstall>)>,
}

impl Readings {
    /// Reads, and returns the newest answer there is once that is done: a reading
    /// that was overtaken by one started after it (the thread's, still running
    /// while `read_now` ran) says nothing any more.
    fn take(&self) -> AgyInstall {
        let number = self.started.fetch_add(1, Ordering::Relaxed) + 1;
        // A probe that panics answers as one that found nothing: the thread would
        // end with the request taken and no reply, and every later attempt would
        // wait for it.
        let install = panic::catch_unwind(AssertUnwindSafe(|| self.probe.read()))
            .unwrap_or(AgyInstall::NotInstalled);
        let mut newest = self.newest.lock().unwrap_or_else(PoisonError::into_inner);
        if number > newest.0 {
            *newest = (number, Some(install));
        }
        newest.1.unwrap_or(install)
    }

    fn newest(&self) -> Option<AgyInstall> {
        self.newest.lock().unwrap_or_else(PoisonError::into_inner).1
    }
}

/// [`AgyInstallSource`] over one thread that takes each reading in turn.
pub(crate) struct AgyInstallWorker {
    jobs: Sender<()>,
    /// One message per reading the thread finished. The answer is not in it:
    /// [`AgyInstallSource::answers`] says the newest one there is by then, so that
    /// none delivered after a `read_now` puts an older one back.
    answers: Receiver<()>,
    readings: Arc<Readings>,
    shell: Option<AgyShell>,
    // Never joined: a reading is bounded by the probe, and the loop must not wait
    // for it on the way out.
    _thread: JoinHandle<()>,
}

impl AgyInstallWorker {
    pub(crate) fn spawn(
        probe: Box<dyn AgyInstallProbe + Send + Sync>,
        shell: Option<AgyShell>,
    ) -> Self {
        let (jobs, requests) = channel::<()>();
        let (replies, answers) = channel::<()>();
        let readings = Arc::new(Readings {
            probe,
            started: AtomicU64::new(0),
            newest: Mutex::new((0, None)),
        });
        let shared = Arc::clone(&readings);
        let thread = thread::Builder::new()
            .name("agy-install".to_string())
            .spawn(move || {
                for () in requests {
                    // Kept before the reply is sent, so that the guard at launch
                    // never sees an older reading than the one that released the
                    // attempt.
                    shared.take();
                    if replies.send(()).is_err() {
                        break;
                    }
                }
            })
            .expect("a thread can be spawned");
        Self {
            jobs,
            answers,
            readings,
            shell,
            _thread: thread,
        }
    }
}

impl AgyInstallSource for AgyInstallWorker {
    fn ask(&self) -> Vec<Event> {
        match self.jobs.send(()) {
            Ok(()) => Vec::new(),
            // The thread is gone: said as the one reading that stops an agy
            // Director, which the attempt held for it is then refused with.
            Err(_) => vec![Event::AgyInstallRead {
                install: AgyInstall::NotInstalled,
            }],
        }
    }

    fn answers(&self) -> Vec<Event> {
        self.answers
            .try_iter()
            .filter_map(|()| self.readings.newest())
            .map(|install| Event::AgyInstallRead { install })
            .collect()
    }

    fn last(&self) -> Option<AgyInstall> {
        self.readings.newest()
    }

    fn read_now(&self) -> AgyInstall {
        self.readings.take()
    }

    fn shell(&self) -> Option<AgyShell> {
        self.shell
    }
}

/// What the pane is started on, bundled to keep [`director`] under clippy's
/// `too_many_arguments`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PaneStart<'a> {
    pub exe: &'a Path,
    pub conversation: Option<&'a str>,
    pub launched_at_ms: i64,
}

/// What to start an agy member of `role` with, or the sentence that says why not.
///
/// `conversation` is the id the pane opens: an agy Director is always resumed, so
/// a launch with none is refused, since the hooks compare it with the one agy
/// sends on their stdin and would answer nothing. `launched_at_ms` is when the
/// pane is started, read from the clock by the caller (the shell is the edge).
/// `shell` is [`AgyShell`] of the platform: with none, nothing is started, whatever
/// the install says.
pub(crate) fn director(
    role: BrigadeRole,
    enabled: &BTreeSet<AgentKind>,
    home_resolved: bool,
    install: AgyInstall,
    shell: Option<AgyShell>,
    pane: PaneStart<'_>,
) -> Result<AgyDirector, String> {
    director_here(
        role,
        enabled,
        home_resolved,
        install,
        shell,
        pane,
        agy_support_here(),
    )
}

fn director_here(
    role: BrigadeRole,
    enabled: &BTreeSet<AgentKind>,
    home_resolved: bool,
    install: AgyInstall,
    shell: Option<AgyShell>,
    pane: PaneStart<'_>,
    agy_support: AgySupport,
) -> Result<AgyDirector, String> {
    let PaneStart {
        exe,
        conversation,
        launched_at_ms,
    } = pane;
    // The word, then the machine: `can_be` holds every role for agy now, so what
    // refuses an agy Goinkyo or Planner where it is not run is the fact inside
    // `member_refusal_here` (`AgySupport`), in the role's own sentence.
    if let Some(why) = AgentKind::Agy.role_refusal(role) {
        return Err(why);
    }
    if let Some(refusal) = member_refusal_here(
        AgentKind::Agy,
        role,
        enabled,
        home_resolved,
        CodexHookFacts::NOT_CODEX,
        install,
        agy_support,
    ) {
        return Err(refusal_sentence(refusal));
    }
    let Some(shell) = shell else {
        return Err(refusal_sentence(MemberRefusal::AgyUnsupportedHere));
    };
    if role == BrigadeRole::Director && conversation.is_none_or(str::is_empty) {
        return Err("an agy Director is started on a conversation, and this one has no id".into());
    }
    match pane_env(shell, exe, conversation.unwrap_or(""), launched_at_ms) {
        Some(env) => Ok(AgyDirector {
            env,
            start: None,
            read_only: matches!(role, BrigadeRole::Goinkyo | BrigadeRole::Planner),
        }),
        None => Err(match shell {
            AgyShell::Cmd => format!(
                "banto's path ({}) or the conversation id cannot be carried in an agy \
                 variable; move banto to a path without a quote in it",
                exe.display()
            ),
            // `sh` is handed the path as it is, so only one that is empty or not
            // UTF-8 (a variable holds text) cannot be carried.
            AgyShell::Sh => format!(
                "banto's path ({}) or the conversation id cannot be carried in an agy \
                 variable; the path must be valid UTF-8",
                exe.display()
            ),
        }),
    }
}

/// The words for a refusal of an agy member.
fn refusal_sentence(refusal: MemberRefusal) -> String {
    if let Some(said) = refusal.agy_sentence() {
        return said.to_string();
    }
    match refusal {
        MemberRefusal::NotEnabled(_) => {
            "agy is not enabled; add it to `agents` in banto's config.toml".to_string()
        }
        MemberRefusal::HomeUnresolved(_) => "banto found no agy home directory".to_string(),
        // Not asked of an agy member: the role was answered above, the agy ones
        // have their sentences, and the Codex hook is another product's. A
        // sentence anyway, so that a refusal added later is never shown as an
        // empty one.
        MemberRefusal::NotForRole(..)
        | MemberRefusal::CodexHookNotLaunchable
        | MemberRefusal::CodexHookNotPrimed
        | MemberRefusal::AgyNotInstalled
        | MemberRefusal::AgyUnsupportedHere
        | MemberRefusal::AgyWorkerUnsupportedHere
        | MemberRefusal::AgyGoinkyoUnsupportedHere
        | MemberRefusal::AgyPlannerUnsupportedHere => {
            "agy cannot be started in this role".to_string()
        }
    }
}

/// A probe that answers one thing, for a test that needs the install to read as
/// ready or not.
#[cfg(test)]
pub(crate) struct StubInstall(pub AgyInstall);

#[cfg(test)]
impl AgyInstallProbe for StubInstall {
    fn read(&self) -> AgyInstall {
        self.0
    }
}

/// The reading at once, for a test that runs a `Cmd` and looks at what came back
/// from it. `last` is always the stub's answer, as if a reading had been taken.
#[cfg(test)]
impl AgyInstallSource for StubInstall {
    fn ask(&self) -> Vec<Event> {
        vec![Event::AgyInstallRead { install: self.0 }]
    }

    fn answers(&self) -> Vec<Event> {
        Vec::new()
    }

    fn last(&self) -> Option<AgyInstall> {
        Some(self.0)
    }

    fn read_now(&self) -> AgyInstall {
        self.0
    }

    /// The Windows shape on every OS: the tests that look at the variables expect
    /// one form, and both are tested where they are made.
    fn shell(&self) -> Option<AgyShell> {
        Some(AgyShell::Cmd)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn all() -> BTreeSet<AgentKind> {
        AgentKind::ALL.into_iter().collect()
    }

    fn start(install: AgyInstall, conversation: Option<&str>) -> Result<AgyDirector, String> {
        director(
            BrigadeRole::Director,
            &all(),
            true,
            install,
            Some(AgyShell::Cmd),
            PaneStart {
                exe: &PathBuf::from(r"C:\Program Files\banto\banto.exe"),
                conversation,
                launched_at_ms: 1_765_000_000_123,
            },
        )
    }

    #[test]
    fn a_director_is_given_the_four_variables_with_a_quoted_path() {
        let env = start(AgyInstall::Ready, Some("conv-7")).unwrap().env;
        assert_eq!(
            env,
            [
                (
                    "BANTO_AGY_HOOK",
                    r#""C:\Program Files\banto\banto.exe" _agy_hook"#
                ),
                (
                    "BANTO_AGY_MCP",
                    r#""C:\Program Files\banto\banto.exe" _agy_mcp"#
                ),
                ("BANTO_AGY_CONVERSATION", "conv-7"),
                ("BANTO_AGY_LAUNCHED_AT_MS", "1765000000123"),
            ]
            .map(|(name, value)| (name.to_string(), value.to_string()))
        );
    }

    #[test]
    fn an_agy_director_is_refused_with_the_command_to_run_until_it_is_installed() {
        let said = start(AgyInstall::NotInstalled, Some("conv-7")).unwrap_err();
        assert!(said.contains("`banto agy install`"), "{said}");
        let said = start(AgyInstall::Unsupported, Some("conv-7")).unwrap_err();
        assert_eq!(
            Some(said.as_str()),
            MemberRefusal::AgyUnsupportedHere.agy_sentence()
        );
    }

    /// A probe that answers its readings in turn, the last one for good.
    struct Sequence(Mutex<Vec<AgyInstall>>);

    impl AgyInstallProbe for Sequence {
        fn read(&self) -> AgyInstall {
            let mut left = self.0.lock().unwrap();
            if left.len() > 1 {
                left.remove(0)
            } else {
                left[0]
            }
        }
    }

    fn answer_of(worker: &AgyInstallWorker) -> Event {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            if let Some(event) = worker.answers().into_iter().next() {
                return event;
            }
            assert!(std::time::Instant::now() < deadline, "no reading arrived");
            thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn each_ask_takes_a_new_reading_and_the_newest_is_kept() {
        let worker = AgyInstallWorker::spawn(
            Box::new(Sequence(Mutex::new(vec![
                AgyInstall::NotInstalled,
                AgyInstall::Ready,
            ]))),
            Some(AgyShell::Cmd),
        );
        assert_eq!(worker.last(), None);
        assert!(worker.ask().is_empty(), "the answer comes later");
        assert_eq!(
            answer_of(&worker),
            Event::AgyInstallRead {
                install: AgyInstall::NotInstalled
            }
        );
        assert_eq!(worker.last(), Some(AgyInstall::NotInstalled));
        // `banto agy install` ran in another terminal: the next ask sees it.
        assert!(worker.ask().is_empty());
        assert_eq!(
            answer_of(&worker),
            Event::AgyInstallRead {
                install: AgyInstall::Ready
            }
        );
        assert_eq!(worker.last(), Some(AgyInstall::Ready));
    }

    /// A probe that panics on its first reading and answers on the next.
    struct PanicsOnce(Mutex<bool>);

    impl AgyInstallProbe for PanicsOnce {
        fn read(&self) -> AgyInstall {
            let mut first = self
                .0
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if std::mem::replace(&mut *first, false) {
                panic!("a synthetic failure in the probe");
            }
            AgyInstall::Ready
        }
    }

    #[test]
    fn read_now_sees_an_install_made_since_the_last_reading() {
        let worker = AgyInstallWorker::spawn(
            Box::new(Sequence(Mutex::new(vec![
                AgyInstall::NotInstalled,
                AgyInstall::Ready,
            ]))),
            Some(AgyShell::Sh),
        );
        assert_eq!(worker.read_now(), AgyInstall::NotInstalled);
        assert_eq!(worker.read_now(), AgyInstall::Ready);
        assert_eq!(worker.last(), Some(AgyInstall::Ready));
    }

    #[test]
    fn read_now_answers_not_installed_for_a_probe_that_panics() {
        let worker = AgyInstallWorker::spawn(Box::new(PanicsOnce(Mutex::new(true))), None);
        assert_eq!(worker.read_now(), AgyInstall::NotInstalled);
        assert_eq!(worker.read_now(), AgyInstall::Ready);
    }

    /// The first reading waits to be released and then finds nothing; every later
    /// one finds the install.
    struct SlowFirst {
        calls: AtomicU64,
        entered: Sender<()>,
        release: Mutex<Receiver<()>>,
    }

    impl AgyInstallProbe for SlowFirst {
        fn read(&self) -> AgyInstall {
            if self.calls.fetch_add(1, Ordering::Relaxed) > 0 {
                return AgyInstall::Ready;
            }
            self.entered.send(()).unwrap();
            self.release.lock().unwrap().recv().unwrap();
            AgyInstall::NotInstalled
        }
    }

    #[test]
    fn a_reading_that_finishes_after_a_newer_one_changes_nothing() {
        let (entered, has_entered) = channel();
        let (release, released) = channel();
        let worker = AgyInstallWorker::spawn(
            Box::new(SlowFirst {
                calls: AtomicU64::new(0),
                entered,
                release: Mutex::new(released),
            }),
            Some(AgyShell::Sh),
        );
        assert!(worker.ask().is_empty());
        has_entered
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap();
        assert_eq!(worker.read_now(), AgyInstall::Ready);
        release.send(()).unwrap();
        assert_eq!(
            answer_of(&worker),
            Event::AgyInstallRead {
                install: AgyInstall::Ready
            },
            "the attempt that asked is still answered, with the newer reading"
        );
        assert_eq!(worker.last(), Some(AgyInstall::Ready));
    }

    #[test]
    fn a_probe_that_panics_still_answers_and_the_thread_goes_on() {
        let worker = AgyInstallWorker::spawn(Box::new(PanicsOnce(Mutex::new(true))), None);
        assert!(worker.ask().is_empty());
        assert_eq!(
            answer_of(&worker),
            Event::AgyInstallRead {
                install: AgyInstall::NotInstalled
            },
            "an attempt waiting for the reading is released, and refused"
        );
        assert_eq!(worker.last(), Some(AgyInstall::NotInstalled));
        // The thread survived: the next attempt is read.
        assert!(worker.ask().is_empty());
        assert_eq!(
            answer_of(&worker),
            Event::AgyInstallRead {
                install: AgyInstall::Ready
            }
        );
    }

    #[test]
    fn the_refusal_at_launch_is_the_sentence_the_core_says_before_it() {
        for install in [AgyInstall::NotInstalled, AgyInstall::Unsupported] {
            let said = start(install, Some("conv-1")).unwrap_err();
            assert_eq!(Some(said.as_str()), install.refusal());
        }
    }

    #[test]
    fn a_role_this_machine_does_not_run_is_refused_in_its_own_sentence_at_launch() {
        let launch = |role, support, conversation| {
            director_here(
                role,
                &all(),
                true,
                AgyInstall::Ready,
                Some(AgyShell::Cmd),
                PaneStart {
                    exe: Path::new("banto"),
                    conversation,
                    launched_at_ms: 1,
                },
                support,
            )
        };
        for role in [
            BrigadeRole::Worker,
            BrigadeRole::Goinkyo,
            BrigadeRole::Planner,
        ] {
            // With the fact false, as on an OS that runs no agy member: the real one
            // is true on Windows, macOS and Linux for a Worker, which would let it
            // through here. The sentence is
            // the one `consult_goinkyo`, `open_planner` and the status line say.
            for conversation in [None, Some("conv-7")] {
                assert_eq!(
                    launch(role, AgySupport::none(), conversation).unwrap_err(),
                    AgySupport::none().refusal(role).unwrap(),
                    "{role:?}"
                );
            }
            // Another role's fact does not run this one.
            for other in [
                BrigadeRole::Worker,
                BrigadeRole::Goinkyo,
                BrigadeRole::Planner,
            ] {
                let only = AgySupport {
                    worker: other == BrigadeRole::Worker,
                    goinkyo: other == BrigadeRole::Goinkyo,
                    planner: other == BrigadeRole::Planner,
                };
                assert_eq!(
                    launch(role, only, Some("conv-7")).is_ok(),
                    other == role,
                    "{role:?} under {other:?}"
                );
            }
        }
        assert_eq!(
            launch(BrigadeRole::Goinkyo, AgySupport::none(), None).unwrap_err(),
            "agy can be a Brigade's Goinkyo on Windows, macOS and Linux only for now"
        );
        assert_eq!(
            launch(BrigadeRole::Planner, AgySupport::none(), None).unwrap_err(),
            "agy can be a Brigade's Planner on Windows, macOS and Linux only for now"
        );
    }

    #[test]
    fn only_a_goinkyo_and_a_planner_are_wired_read_only_and_a_director_never_needs_the_fact() {
        let all_roles = AgySupport {
            worker: true,
            goinkyo: true,
            planner: true,
        };
        for (role, read_only) in [
            (BrigadeRole::Director, false),
            (BrigadeRole::Worker, false),
            (BrigadeRole::Goinkyo, true),
            (BrigadeRole::Planner, true),
        ] {
            // A resume (a conversation) and a creation, the Director's only a resume.
            for conversation in [Some("conv-7"), None] {
                let result = director_here(
                    role,
                    &all(),
                    true,
                    AgyInstall::Ready,
                    Some(AgyShell::Cmd),
                    PaneStart {
                        exe: Path::new("banto"),
                        conversation,
                        launched_at_ms: 1,
                    },
                    all_roles,
                );
                if role == BrigadeRole::Director && conversation.is_none() {
                    assert!(result.is_err());
                    continue;
                }
                let wiring = result.unwrap();
                assert_eq!(wiring.read_only, read_only, "{role:?}");
                assert_eq!(wiring.start, None, "the caller adds a creation's start");
            }
        }
        // A Director is started with the fact false: it is the install's.
        assert!(
            director_here(
                BrigadeRole::Director,
                &all(),
                true,
                AgyInstall::Ready,
                Some(AgyShell::Cmd),
                PaneStart {
                    exe: Path::new("banto"),
                    conversation: Some("conv-7"),
                    launched_at_ms: 1,
                },
                AgySupport::none(),
            )
            .is_ok()
        );
    }

    #[test]
    fn worker_creation_requires_availability_and_has_no_conversation_variable() {
        for supported in [false, true] {
            let result = director_here(
                BrigadeRole::Worker,
                &all(),
                true,
                AgyInstall::Ready,
                Some(AgyShell::Cmd),
                PaneStart {
                    exe: Path::new("banto"),
                    conversation: None,
                    launched_at_ms: 1,
                },
                AgySupport::worker_only(supported),
            );
            if supported {
                let env = result.unwrap().env;
                assert!(
                    !env.iter()
                        .any(|(key, _)| key == banto_core::agy_hook::ENV_AGY_CONVERSATION)
                );
                assert_eq!(env.len(), 3);
            } else {
                assert_eq!(result.unwrap_err(), AgentKind::AGY_WORKER_UNSUPPORTED_HERE);
            }
        }
    }

    #[test]
    fn a_launch_that_cannot_name_its_conversation_or_carry_its_path_is_refused() {
        for conversation in [None, Some("")] {
            let said = start(AgyInstall::Ready, conversation).unwrap_err();
            assert!(said.contains("no id"), "{said}");
        }
        let said = director(
            BrigadeRole::Director,
            &all(),
            true,
            AgyInstall::Ready,
            Some(AgyShell::Cmd),
            PaneStart {
                exe: Path::new(r#"C:\bad"name\banto.exe"#),
                conversation: Some("conv-7"),
                launched_at_ms: 1,
            },
        )
        .unwrap_err();
        assert!(said.contains("cannot be carried"), "{said}");
    }

    #[test]
    fn agents_and_the_home_are_asked_before_the_install() {
        let only_claude: BTreeSet<AgentKind> = [AgentKind::ClaudeCode].into();
        let said = director(
            BrigadeRole::Director,
            &only_claude,
            true,
            AgyInstall::NotInstalled,
            Some(AgyShell::Cmd),
            PaneStart {
                exe: Path::new("banto"),
                conversation: Some("conv-7"),
                launched_at_ms: 1,
            },
        )
        .unwrap_err();
        assert!(said.contains("`agents`"), "{said}");
        let said = director(
            BrigadeRole::Director,
            &all(),
            false,
            AgyInstall::NotInstalled,
            Some(AgyShell::Cmd),
            PaneStart {
                exe: Path::new("banto"),
                conversation: Some("conv-7"),
                launched_at_ms: 1,
            },
        )
        .unwrap_err();
        assert!(said.contains("no agy home"), "{said}");
    }

    fn start_as(
        shell: Option<AgyShell>,
        install: AgyInstall,
        exe: &Path,
        conversation: Option<&str>,
    ) -> Result<AgyDirector, String> {
        director(
            BrigadeRole::Director,
            &all(),
            true,
            install,
            shell,
            PaneStart {
                exe,
                conversation,
                launched_at_ms: 1_765_000_000_123,
            },
        )
    }

    #[test]
    fn a_director_for_sh_is_given_the_bare_path_whatever_is_in_it() {
        let exe = Path::new("/Users/a b/it's \"x\" $HOME `y`/banto");
        let env = start_as(Some(AgyShell::Sh), AgyInstall::Ready, exe, Some("conv-7"))
            .unwrap()
            .env;
        let path = exe.to_str().unwrap();
        assert_eq!(
            env,
            [
                ("BANTO_AGY_HOOK", path),
                ("BANTO_AGY_MCP", path),
                ("BANTO_AGY_CONVERSATION", "conv-7"),
                ("BANTO_AGY_LAUNCHED_AT_MS", "1765000000123"),
            ]
            .map(|(name, value)| (name.to_string(), value.to_string()))
        );
    }

    #[test]
    fn what_cannot_be_carried_is_said_in_the_words_of_the_shell() {
        let cmd = start_as(
            Some(AgyShell::Cmd),
            AgyInstall::Ready,
            Path::new("/tmp/a\"b/banto"),
            Some("conv-7"),
        )
        .unwrap_err();
        assert!(cmd.contains("without a quote in it"), "{cmd}");
        // The same path is fine for `sh`, and what it cannot carry is not a quote.
        assert!(
            start_as(
                Some(AgyShell::Sh),
                AgyInstall::Ready,
                Path::new("/tmp/a\"b/banto"),
                Some("conv-7")
            )
            .is_ok()
        );
        let sh = start_as(
            Some(AgyShell::Sh),
            AgyInstall::Ready,
            Path::new(""),
            Some("conv-7"),
        )
        .unwrap_err();
        assert!(sh.contains("valid UTF-8"), "{sh}");
        assert!(!sh.contains("quote"), "{sh}");
    }

    #[test]
    fn where_there_is_no_shell_a_director_is_refused_whatever_the_install_says() {
        let said =
            start_as(None, AgyInstall::Ready, Path::new("banto"), Some("conv-7")).unwrap_err();
        assert_eq!(
            Some(said.as_str()),
            MemberRefusal::AgyUnsupportedHere.agy_sentence()
        );
    }

    #[test]
    fn the_shell_of_this_os_is_cmd_on_windows_sh_on_macos_and_linux_and_none_elsewhere() {
        let expected = if cfg!(windows) {
            Some(AgyShell::Cmd)
        } else if cfg!(any(target_os = "macos", target_os = "linux")) {
            Some(AgyShell::Sh)
        } else {
            None
        };
        assert_eq!(agy_shell_here(), expected);
        let worker = AgyInstallWorker::spawn(Box::new(StubInstall(AgyInstall::Ready)), expected);
        assert_eq!(AgyInstallSource::shell(&worker), expected);
    }

    #[test]
    fn agy_workers_are_started_on_windows_macos_and_linux_and_only_where_there_is_a_shell() {
        assert_eq!(
            agy_support_here().worker,
            cfg!(any(windows, target_os = "macos", target_os = "linux"))
        );
        // The Goinkyo and the Planner run on the same three OSes.
        assert_eq!(
            agy_support_here().goinkyo,
            cfg!(any(windows, target_os = "macos", target_os = "linux"))
        );
        assert_eq!(
            agy_support_here().planner,
            cfg!(any(windows, target_os = "macos", target_os = "linux"))
        );
        // A Worker is a pane in agy's shell: no OS may start one without it.
        assert!(!agy_support_here().worker || agy_shell_here().is_some());
        // The sentence a refusal says is the one constant, in its words.
        assert_eq!(
            MemberRefusal::AgyWorkerUnsupportedHere.agy_sentence(),
            Some(AgentKind::AGY_WORKER_UNSUPPORTED_HERE)
        );
        assert!(AgentKind::AGY_WORKER_UNSUPPORTED_HERE.contains("Windows, macOS and Linux"));
    }

    #[test]
    fn an_agy_pane_on_sh_is_given_its_folder_as_pwd_and_nothing_else_is() {
        let cwd = Path::new("/Users/me/Projects/app");
        let pwd = Some(("PWD".to_string(), "/Users/me/Projects/app".to_string()));
        assert_eq!(agy_pane_pwd(AgentKind::Agy, Some(AgyShell::Sh), cwd), pwd);
        // Windows has none for agy to read; with no shell agy is not started at all.
        assert_eq!(agy_pane_pwd(AgentKind::Agy, Some(AgyShell::Cmd), cwd), None);
        assert_eq!(agy_pane_pwd(AgentKind::Agy, None, cwd), None);
        // Another product's pane keeps what it inherited.
        for agent in [AgentKind::ClaudeCode, AgentKind::Codex] {
            assert_eq!(agy_pane_pwd(agent, Some(AgyShell::Sh), cwd), None);
        }
        // A folder that is not a place banto can name is not handed on.
        for cwd in [".", "", "app", "./app", r"C:\app"] {
            assert_eq!(
                agy_pane_pwd(AgentKind::Agy, Some(AgyShell::Sh), Path::new(cwd)),
                None,
                "{cwd:?}"
            );
        }
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let not_utf8 = Path::new(std::ffi::OsStr::from_bytes(b"/a/\xff"));
            assert_eq!(
                agy_pane_pwd(AgentKind::Agy, Some(AgyShell::Sh), not_utf8),
                None
            );
        }
    }
}
