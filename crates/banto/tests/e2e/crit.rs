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

use banto_io::status::SysinfoProbe;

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
    /// The first argument: `plan`, `status`, `comments` or `stop`.
    pub sub: String,
    pub cwd: PathBuf,
    /// Every argument, the subcommand first.
    pub args: Vec<String>,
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
                let sub = fields.next().unwrap_or_default().to_string();
                let cwd = PathBuf::from(fields.next().unwrap_or_default());
                Call {
                    pid: pid.unwrap_or_else(|| panic!("a call line without a pid: {line:?}")),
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
    pub fn assert_none_left(&self) {
        let pids: Vec<u32> = self
            .calls()
            .iter()
            .filter(|call| call.sub == "plan")
            .map(|call| call.pid)
            .collect();
        let deadline = Instant::now() + ENDED_BY_BANTO;
        let mut alive = SysinfoProbe::alive_pids(pids.iter().copied());
        while !alive.is_empty() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
            alive = SysinfoProbe::alive_pids(pids.iter().copied());
        }
        self.halt();
        assert!(
            alive.is_empty(),
            "banto exited and left crit clients running: {alive:?}"
        );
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
