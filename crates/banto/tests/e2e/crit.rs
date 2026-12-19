//! `crit` as the scenarios have it: a program of their own on the child's `PATH`
//! (`crit_standin.rs` is its source), and what it recorded.
//!
//! banto starts `crit plan` for a Plan under review, asks `crit status --json` for the
//! address to open in the browser, and runs `crit comments` and `crit stop`
//! (`banto_io::crit`). The real `crit` would open the operator's browser and write
//! into `~/.crit`; this one answers and records, and says no daemon is running, so
//! banto never has an address to open.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use banto_io::status::{ProcessProbe, SysinfoProbe};

use crate::env::Sandbox;

const SOURCE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/e2e/crit_standin.rs");
const PROGRAM: &str = if cfg!(windows) { "crit.exe" } else { "crit" };

/// How long banto's own exit is given to end the clients it started.
const ENDED_BY_BANTO: Duration = Duration::from_secs(5);

/// The stand-in, compiled once for the whole run into cargo's scratch folder for
/// the test target. A compiled program, not a script: see `crit_standin.rs`.
fn built() -> &'static Path {
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT.get_or_init(|| {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("e2e-crit-standin");
        std::fs::create_dir_all(&folder).expect("create the stand-in's build folder");
        let exe = folder.join(PROGRAM);
        let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
        let output = Command::new(&rustc)
            .args(["--edition", "2024", "-O", "-o"])
            .arg(&exe)
            .arg(SOURCE)
            .output()
            .unwrap_or_else(|error| {
                panic!("cannot run {rustc:?} to build the crit stand-in: {error}")
            });
        assert!(
            output.status.success(),
            "the crit stand-in did not build:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        exe
    })
}

/// One call banto made to `crit`, as the stand-in recorded it.
#[derive(Debug, Clone)]
pub struct Call {
    pub pid: u32,
    /// When the process started, in the form `ProcessProbe::is_alive_matching`
    /// takes; empty for every call but `plan`, and for a platform that cannot read it.
    pub start: String,
    /// The first argument: `plan`, `status`, `comments` or `stop`.
    pub sub: String,
    pub cwd: PathBuf,
    /// Every argument, the subcommand first.
    pub args: Vec<String>,
}

/// The `plan` clients of a world, by what became of each.
#[derive(Default)]
struct Clients {
    /// Still running.
    left: Vec<Call>,
    /// Ended, and the id now belongs to a process that started later.
    recycled: Vec<Call>,
}

/// The stand-in as installed in one scenario's world.
pub struct CritStandIn {
    record: PathBuf,
}

impl CritStandIn {
    /// Puts the stand-in, as `crit`, first on the sandbox's `PATH`, and turns on
    /// the setting that makes `o` on the reading screen use it.
    pub fn install(sandbox: &mut Sandbox) -> CritStandIn {
        let bin = sandbox.root().join("crit-bin");
        std::fs::create_dir_all(&bin).expect("create the stand-in's folder");
        std::fs::copy(built(), bin.join(PROGRAM)).expect("copy the stand-in");
        sandbox.put_on_path(bin.clone());
        sandbox.configure(|config| {
            let mut brigade = toml::Table::new();
            brigade.insert("plan_reviewer".into(), toml::Value::String("crit".into()));
            config.insert("brigade".into(), toml::Value::Table(brigade));
        });
        CritStandIn {
            record: bin.join("record"),
        }
    }

    /// Lets a `plan` client the world's banto started go on after this is gone.
    /// A world left for someone to start by hand has nobody to ask the clients to
    /// end but banto's own exit.
    pub fn leave(self) {
        std::mem::forget(self);
    }

    pub fn calls(&self) -> Vec<Call> {
        let Ok(text) = std::fs::read_to_string(self.record.join("calls.log")) else {
            return Vec::new();
        };
        text.lines()
            .map(|line| {
                let mut fields = line.split('\t');
                let pid = fields.next().and_then(|pid| pid.parse().ok());
                let start = fields.next().unwrap_or_default().to_string();
                let sub = fields.next().unwrap_or_default().to_string();
                let cwd = PathBuf::from(fields.next().unwrap_or_default());
                Call {
                    pid: pid.unwrap_or_else(|| panic!("a call line without a pid: {line:?}")),
                    start,
                    args: fields.map(str::to_string).collect(),
                    sub,
                    cwd,
                }
            })
            .collect()
    }

    pub fn count(&self, sub: &str) -> usize {
        self.calls().iter().filter(|call| call.sub == sub).count()
    }

    /// The file the `plan` client with this pid was given, as it was when it started.
    pub fn plan_file_of(&self, pid: u32) -> String {
        std::fs::read_to_string(self.record.join(format!("plan-{pid}.md")))
            .unwrap_or_else(|error| panic!("no copy of the file plan {pid} was given: {error}"))
    }

    /// For after banto has exited: every `plan` client it started is gone, ended by
    /// banto and not by the stand-in's own timeout. A client still there is ended
    /// here, so that a failure does not leave it running, and then fails the
    /// scenario.
    ///
    /// A client counts as there only if the process holding its id started when
    /// it did. Ids are handed out again, and a runner busy with other tests may
    /// give one to a program that has nothing to do with banto within the
    /// seconds allowed here; going by the id alone would then blame banto for it.
    pub fn assert_none_left(&self) {
        let deadline = Instant::now() + ENDED_BY_BANTO;
        let mut clients = self.clients();
        while !clients.left.is_empty() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
            clients = self.clients();
        }
        self.halt();
        for call in &clients.recycled {
            eprintln!(
                "crit client {} (started {}) ended; its id is another program's now",
                call.pid, call.start
            );
        }
        assert!(
            clients.left.is_empty(),
            "banto exited and left crit clients running: {}; the stand-in recorded {} `stop` call(s)",
            clients
                .left
                .iter()
                .map(|call| match call.start.as_str() {
                    "" => format!(
                        "{} (start time not recorded, counted by its id alone)",
                        call.pid
                    ),
                    start => format!("{} (started {start})", call.pid),
                })
                .collect::<Vec<_>>()
                .join(", "),
            self.count("stop"),
        );
    }

    /// Where each `plan` client the stand-in recorded is now.
    fn clients(&self) -> Clients {
        let mut clients = Clients::default();
        for call in self.calls().into_iter().filter(|call| call.sub == "plan") {
            if SysinfoProbe.is_alive_matching(call.pid, &call.start) {
                clients.left.push(call);
            } else if SysinfoProbe.is_alive(call.pid) {
                clients.recycled.push(call);
            }
        }
        clients
    }

    /// Asks every `plan` client to end by itself. The stand-in looks for the file
    /// between its polls; a process id is never killed from here, since one that
    /// ended could by now be another program's.
    fn halt(&self) {
        let _ = std::fs::write(self.record.join("halt"), b"");
    }
}

impl Drop for CritStandIn {
    fn drop(&mut self) {
        self.halt();
    }
}

#[cfg(all(test, any(windows, target_os = "linux", target_os = "macos")))]
mod tests {
    use super::*;
    use std::process::Stdio;

    /// A real `plan` client, started the way banto starts one, in a folder of its own.
    fn start_client(root: &Path) -> (CritStandIn, std::process::Child) {
        let bin = root.join("bin");
        let work = root.join("work");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&work).unwrap();
        std::fs::write(work.join("plan.md"), "# plan\n").unwrap();
        std::fs::copy(built(), bin.join(PROGRAM)).unwrap();
        // Another test's copy of the stand-in, written in parallel, can hold its file
        // open when this one forks, and Linux then refuses to run a file that is open
        // for writing: wait it out.
        let mut tries = 0;
        let child = loop {
            let started = Command::new(bin.join(PROGRAM))
                .args(["plan", "--name", "selftest", "plan.md"])
                .current_dir(&work)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            match started {
                Err(error)
                    if error.kind() == std::io::ErrorKind::ExecutableFileBusy && tries < 100 =>
                {
                    tries += 1;
                    std::thread::sleep(Duration::from_millis(20));
                }
                other => break other.expect("start the stand-in"),
            }
        };
        let standin = CritStandIn {
            record: bin.join("record"),
        };
        let deadline = Instant::now() + Duration::from_secs(30);
        while standin.count("plan") == 0 {
            assert!(
                Instant::now() < deadline,
                "the client never recorded itself"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        (standin, child)
    }

    /// What banto's exit leaves is a client whose id still names the client. An id
    /// that names another process is not one: that is the case a recycled id makes,
    /// built here by recording a start time the process holding the id did not have.
    #[test]
    fn a_client_is_left_by_its_start_time_and_a_recycled_id_is_not() {
        let root = tempfile::tempdir().unwrap();
        let (standin, mut child) = start_client(root.path());
        let call = standin.calls().remove(0);
        assert_eq!(call.pid, child.id());
        assert!(
            !call.start.is_empty(),
            "the stand-in recorded no start time"
        );

        let now = standin.clients();
        assert_eq!(now.left.len(), 1, "the live client counts as left");
        assert!(now.recycled.is_empty());

        // The same id, recorded as started at another time.
        let other = call.start.parse::<u64>().map_or_else(
            |_| "Mon Jan  1 00:00:00 2001".to_string(),
            |ticks| (ticks + 1).to_string(),
        );
        let log = standin.record.join("calls.log");
        let text = std::fs::read_to_string(&log).unwrap();
        std::fs::write(&log, text.replacen(&call.start, &other, 1)).unwrap();

        let now = standin.clients();
        assert!(now.left.is_empty(), "another program is not a client left");
        assert_eq!(now.recycled.len(), 1);

        let _ = child.kill();
        let _ = child.wait();
        let now = standin.clients();
        assert!(
            now.left.is_empty() && now.recycled.is_empty(),
            "a client that ended is neither"
        );
    }

    /// The failure says which client was left and when it started, and whether the
    /// stand-in saw banto stop its daemon: what tells a client banto failed to end
    /// from one the check misjudged.
    #[test]
    fn a_left_client_is_named_with_its_start_time_and_the_stops_seen() {
        let root = tempfile::tempdir().unwrap();
        let (standin, mut child) = start_client(root.path());
        let call = standin.calls().remove(0);
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            standin.assert_none_left();
        }));
        let message = *caught
            .expect_err("a client that is still running fails the check")
            .downcast::<String>()
            .expect("an assertion message");
        assert!(
            message.contains(&format!("{} (started {})", call.pid, call.start))
                && message.contains("recorded 0 `stop` call(s)"),
            "{message}"
        );
        let _ = child.kill();
        let _ = child.wait();
    }
}
