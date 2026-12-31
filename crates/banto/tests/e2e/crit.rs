//! `crit` as the scenarios have it: a program of their own on the child's `PATH`
//! (`crit_standin.rs` is its source), and what it recorded.
//!
//! banto starts `crit plan` for a Plan under review, asks `crit status --json` for the
//! address to open in the browser, and runs `crit comments` and `crit stop`
//! (`banto_io::crit`). The real `crit` would open the operator's browser and write
//! into `~/.crit`; this one answers and records, and says no daemon is running, so
//! banto never has an address to open.
//!
//! A scenario about what banto does between rounds asks for the daemon part
//! ([`CritStandIn::install_with_daemon`]): a program on a loopback port that outlives
//! `plan`, as the real crit's does, and that the scenario's Finishes
//! ([`CritStandIn::finish`]) go through. The one thing banto then must not do is
//! press `o` on a version crit is already waiting on: `status` names a running
//! daemon, and the address would be opened in the real browser, unless the scenario
//! puts its own opener first (`o_again_under_wsl_opens_the_review_on_the_windows_side`).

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

    /// [`CritStandIn::install`] with the daemon part: `plan` starts a daemon that
    /// outlives it, and `status --json` names it with its port.
    pub fn install_with_daemon(sandbox: &mut Sandbox) -> CritStandIn {
        let standin = Self::install(sandbox);
        std::fs::create_dir_all(standin.record.join("finish")).expect("create the Finish queue");
        std::fs::write(standin.record.join("daemon-mode"), b"").expect("turn the daemon on");
        standin
    }

    /// The `api_version` the daemon's `/api/health` says (1 when never set).
    pub fn set_api_version(&self, version: u32) {
        std::fs::write(self.record.join("api-version"), version.to_string())
            .expect("write the api version");
    }

    /// What `crit comments` prints, and what a Finish carries as `comments`: one
    /// comment each, as crit writes them (`body` and the line it is on).
    pub fn set_comments(&self, bodies: &[&str]) {
        let comments: Vec<serde_json::Value> = bodies
            .iter()
            .map(|body| serde_json::json!({ "body": body, "start_line": 1, "end_line": 1 }))
            .collect();
        std::fs::write(
            self.record.join("comments.json"),
            serde_json::to_string(&comments).expect("comments as JSON"),
        )
        .expect("write the comments");
    }

    /// The operator presses Finish in the browser: `approved` is what the page says.
    /// Every `plan` client waiting at that moment, and every request held on
    /// `/api/wait-for-event`, is told; with nobody waiting it is lost, as in the
    /// real daemon. The scenario judges who heard it from [`CritStandIn::events`].
    pub fn finish(&self, approved: bool) {
        self.queue(&approved.to_string());
    }

    /// Someone runs `crit stop` from outside while a client waits: the client ends
    /// as it would for a rejection, and there is no daemon any more.
    pub fn stop_from_outside(&self) {
        self.queue("stop");
    }

    /// The order measured with the real crit: the client ends first, and `status`
    /// goes on saying a daemon runs for about 200ms before it says none.
    pub fn stop_from_outside_late(&self) {
        self.queue("stop-late");
    }

    /// From now on `/api/health` takes the connection and never answers.
    pub fn silence_health(&self) {
        std::fs::write(self.record.join("health-silent"), b"").expect("silence the health check");
    }

    fn queue(&self, word: &str) {
        let queue = self.record.join("finish");
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("a clock after 1970")
            .as_nanos();
        let pending = queue.join(format!("{nanos:040}.tmp"));
        std::fs::write(&pending, word).expect("write the Finish");
        std::fs::rename(&pending, queue.join(format!("{nanos:040}.json")))
            .expect("queue the Finish");
    }

    /// Waits until a `plan` client is in the state a Finish reaches it in. The call
    /// is recorded before the daemon is up, and a Finish sent between the two is
    /// lost, as the real daemon loses one nobody waits for: a scenario that sends
    /// one right after seeing the `plan` call would race the stand-in's start.
    pub fn wait_for_client(&self) {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let waiting = std::fs::read_dir(&self.record)
                .into_iter()
                .flatten()
                .flatten()
                .filter(|entry| entry.file_name().to_string_lossy().starts_with("waiting-"))
                .filter_map(|entry| std::fs::metadata(entry.path()).ok()?.modified().ok())
                .any(|modified| {
                    std::time::SystemTime::now()
                        .duration_since(modified)
                        .is_ok_and(|age| age < Duration::from_millis(300))
                });
            if waiting {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "no `plan` client is waiting for a Finish: {:?}",
                self.calls()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// What the daemon saw, in order: `health api_version=N`, `listener connected`,
    /// `finish approved=B plan_clients=N listeners=N`.
    pub fn events(&self) -> Vec<String> {
        std::fs::read_to_string(self.record.join("events.log"))
            .map(|text| text.lines().map(str::to_string).collect())
            .unwrap_or_default()
    }

    /// The Finish lines of [`CritStandIn::events`].
    pub fn finishes(&self) -> Vec<String> {
        self.events()
            .into_iter()
            .filter(|line| line.starts_with("finish "))
            .collect()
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
        let daemon = self.record.join("daemon");
        while daemon.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        let daemon_left = daemon.exists();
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
        assert!(
            !daemon_left,
            "banto exited and left crit's daemon running; the stand-in recorded {} `stop` call(s)",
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
    /// Its stderr is a pipe nobody reads unless the test does: it prints nothing
    /// until it is told a verdict.
    fn start_client(root: &Path) -> (CritStandIn, std::process::Child) {
        start_client_with(root, false)
    }

    fn start_client_with(root: &Path, daemon: bool) -> (CritStandIn, std::process::Child) {
        let bin = root.join("bin");
        let work = root.join("work");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&work).unwrap();
        if daemon {
            std::fs::create_dir_all(bin.join("record").join("finish")).unwrap();
            std::fs::write(bin.join("record").join("daemon-mode"), b"").unwrap();
        }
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
                .stderr(Stdio::piped())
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

    /// One request to the daemon, answered whole: the status line and the body.
    fn get(port: u16, path: &str) -> (String, String) {
        use std::io::{Read, Write};
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .write_all(
                format!("GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").as_bytes(),
            )
            .unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        let (head, body) = reply.split_once("\r\n\r\n").expect("a head and a body");
        (head.lines().next().unwrap().to_string(), body.to_string())
    }

    /// The daemon part does what banto's listener leans on: it outlives the client
    /// that started it, the first Finish goes to that client and a later one to the
    /// held `wait-for-event` request, `status` names the daemon as crit does, and
    /// `stop` ends it. Another `api_version` is answered, and refuses the request.
    #[test]
    fn the_daemon_outlives_its_client_and_hands_each_finish_to_who_waits() {
        use std::io::Read;
        let root = tempfile::tempdir().unwrap();
        let (standin, mut child) = start_client_with(root.path(), true);
        let daemon_file = standin.record.join("daemon");
        let deadline = Instant::now() + Duration::from_secs(30);
        while !daemon_file.exists() {
            assert!(Instant::now() < deadline, "no daemon came up");
            std::thread::sleep(Duration::from_millis(20));
        }
        let port: u16 = std::fs::read_to_string(&daemon_file)
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        let work = root.path().join("work");
        let status = Command::new(root.path().join("bin").join(PROGRAM))
            .args(["status", "--json"])
            .current_dir(&work)
            .output()
            .unwrap();
        let status: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
        assert_eq!(status["daemon"]["running"], true);
        assert_eq!(status["daemon"]["port"], port);

        let (line, body) = get(port, "/api/health");
        assert!(line.ends_with("200 OK"), "{line}");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&body).unwrap(),
            serde_json::json!({"api_version": 1, "browser_clients": false, "status": "ok"})
        );

        // The first Finish: the client prints the verdict and ends, the daemon stays.
        standin.wait_for_client();
        standin.set_comments(&["a comment"]);
        standin.finish(false);
        let deadline = Instant::now() + Duration::from_secs(20);
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let files: Vec<_> = std::fs::read_dir(&standin.record)
                    .unwrap()
                    .flatten()
                    .map(|entry| entry.file_name())
                    .collect();
                panic!(
                    "the client never heard the Finish: events {:?}, files {files:?}",
                    standin.events()
                );
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let mut said = String::new();
        child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut said)
            .unwrap();
        assert!(
            status.success() && said.trim() == "approved: false",
            "{status:?} {said:?}"
        );
        assert!(daemon_file.exists(), "the daemon went with the client");

        // The next one answers the held request.
        let held = std::thread::spawn(move || get(port, "/api/wait-for-event"));
        let deadline = Instant::now() + Duration::from_secs(30);
        while !standin
            .events()
            .iter()
            .any(|line| line == "listener connected")
        {
            assert!(Instant::now() < deadline, "the request was never held");
            std::thread::sleep(Duration::from_millis(20));
        }
        standin.finish(true);
        let (line, body) = held.join().unwrap();
        assert!(line.ends_with("200 OK"), "{line}");
        let event: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(event["type"], "finish");
        let content: serde_json::Value =
            serde_json::from_str(event["content"].as_str().unwrap()).unwrap();
        assert_eq!(content["approved"], true);
        assert_eq!(content["comments"][0]["body"], "a comment");
        let deadline = Instant::now() + Duration::from_secs(30);
        while standin.finishes().len() < 2 {
            assert!(Instant::now() < deadline, "{:?}", standin.events());
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(
            standin.finishes(),
            [
                "finish approved=false plan_clients=1 listeners=0",
                "finish approved=true plan_clients=0 listeners=1"
            ]
        );

        // A Finish nobody waits for is lost.
        standin.finish(true);
        let deadline = Instant::now() + Duration::from_secs(30);
        while standin.finishes().len() < 3 {
            assert!(Instant::now() < deadline, "{:?}", standin.events());
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(
            standin.finishes()[2],
            "finish approved=true plan_clients=0 listeners=0"
        );

        // Another api version is said, and the wait is refused.
        standin.set_api_version(2);
        assert!(get(port, "/api/health").1.contains("\"api_version\":2"));
        assert!(
            get(port, "/api/wait-for-event")
                .0
                .ends_with("404 Not Found")
        );

        let stop = Command::new(root.path().join("bin").join(PROGRAM))
            .arg("stop")
            .current_dir(&work)
            .output()
            .unwrap();
        assert!(stop.status.success());
        assert!(!daemon_file.exists(), "`stop` left the daemon");
        assert_eq!(standin.count("stop"), 1);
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
