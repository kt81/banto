//! Running `crit`, the review tool `[brigade] plan_reviewer = "crit"` hands a Plan
//! version to (`banto_core::crit` holds the arguments and what an exit means).
//!
//! Behind a trait for the reason every external process is
//! (`docs/DISCIPLINE.md`): the emporium's tests never run crit. The only tests of
//! the real runner here run a stand-in program, never `crit`.
//!
//! Four commands run, all in the Plan's own directory and none with `--all`:
//!
//! - `crit plan`, the blocking client. Its stdout is the review report, which
//!   carries the operator's comment text, so it goes to the null device and is
//!   never read. Its stderr is read, cut to its end.
//! - `crit comments --plan <slug> --json`, whose stdout is the comments. It is
//!   written to a file and never held by the caller.
//! - `crit stop`, the daemon of the directory.
//! - `crit status --json`, whose stdout names the daemon's port. Only that field is
//!   read, and the page it makes is opened by `crate::browser`, never by crit.
//!
//! `crit plan` starts its daemon from inside the client. The daemon writes to its
//! own log file, not to the client's stderr, so the pipe closes with the client:
//! the reader is still given a short moment after the exit to hand over the last
//! bytes it read, and what it has by then is the answer. The moment is a bound
//! for a pipe that does not close (the measurement saw it close at once), not the
//! way a client is known to have ended.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use banto_core::crit::{
    CritComments, CritExit, DaemonState, Listened, comments_args, daemon_url, plan_args,
    read_daemon_state, status_args, stop_args,
};

use crate::codex_catalog::resolve_program;

/// How much of the end of a client's stderr is kept: the verdict is near it (an
/// approval is followed by a short session summary).
const STDERR_TAIL_BYTES: usize = 8 * 1024;
/// More than this from `crit comments` is not a list of comments.
const MAX_COMMENTS_BYTES: u64 = 4 * 1024 * 1024;
/// How long `crit comments` and `crit stop` may run.
const SHORT_TIMEOUT: Duration = Duration::from_secs(10);
/// How long the stderr reader may go on after the client exited.
const STDERR_GRACE: Duration = Duration::from_millis(500);

/// What can run crit for a Plan. `dir` is the Plan's own directory
/// (`DataDir::plan_review_dir`), which exists by the time the methods are called
/// except for [`Crit::stop_daemon`], which does nothing when it does not.
pub trait Crit: Send + Sync {
    /// Write `body` to `<dir>/<file_name>` and run `crit plan --name <slug>` on it
    /// until the operator finishes the review, or until `cancel` is set (the
    /// client is then killed and the exit says no code). An `Err` is a client that
    /// never ran. `no_open` keeps it from opening a browser tab
    /// ([`banto_core::crit::plan_args`]).
    fn review(
        &self,
        dir: &Path,
        slug: &str,
        file_name: &str,
        body: &str,
        no_open: bool,
        cancel: &AtomicBool,
    ) -> Result<CritExit, String>;

    /// Read the comments of the Plan (`crit comments --plan <slug> --json`) and,
    /// when there are any, write them to `<dir>/<out_name>`.
    fn read_comments(&self, dir: &Path, slug: &str, out_name: &str)
    -> Result<CritComments, String>;

    /// `crit stop` with no argument, in `dir`: the daemon of that directory only.
    fn stop_daemon(&self, dir: &Path);

    /// Hear the daemon of `dir` until `cancel` is set (nothing more is reported) or
    /// it cannot be heard any more: `Attached` once the first wait request is held,
    /// `Heard` for each Finish, then at most one of `Gone`, `CannotListen` and `Silent`
    /// ([`crate::crit_listen`]). Blocks; the caller gives it a thread.
    fn listen(&self, dir: &Path, cancel: &AtomicBool, report: &mut dyn FnMut(Listened));

    /// Where the daemon of `dir` serves its review (`crit status --json` there),
    /// as an address a browser can be given. An `Err` is a crit that could not be
    /// run or that names no running daemon.
    fn daemon_url(&self, dir: &Path) -> Result<String, String>;
}

/// Runs the real `crit`.
pub struct CritCli {
    program: String,
    /// Arguments put before crit's own. Always empty outside the tests, which use
    /// them to run a stand-in as `sh -c <body>`.
    leading: Vec<String>,
}

impl CritCli {
    pub fn new() -> Self {
        Self {
            program: "crit".to_string(),
            leading: Vec::new(),
        }
    }

    /// A runner for a stand-in (`stand_in`'s program and leading arguments), so the
    /// tests can run the real methods.
    #[cfg(test)]
    fn with_stand_in((program, leading): (PathBuf, Vec<String>)) -> Self {
        Self {
            program: program.to_string_lossy().into_owned(),
            leading,
        }
    }

    fn with_leading(&self, args: Vec<String>) -> Vec<String> {
        self.leading.iter().cloned().chain(args).collect()
    }

    fn resolved(&self) -> PathBuf {
        resolve_program(
            &self.program,
            std::env::var_os("PATH").as_deref(),
            std::env::var_os("PATHEXT").as_deref(),
        )
    }
}

impl Default for CritCli {
    fn default() -> Self {
        Self::new()
    }
}

impl Crit for CritCli {
    fn review(
        &self,
        dir: &Path,
        slug: &str,
        file_name: &str,
        body: &str,
        no_open: bool,
        cancel: &AtomicBool,
    ) -> Result<CritExit, String> {
        let file = dir.join(file_name);
        std::fs::write(&file, body)
            .map_err(|err| format!("could not write {}: {err}", file.display()))?;
        run_client(
            &self.resolved(),
            dir,
            &self.with_leading(plan_args(slug, Path::new(file_name), no_open)),
            cancel,
        )
    }

    fn read_comments(
        &self,
        dir: &Path,
        slug: &str,
        out_name: &str,
    ) -> Result<CritComments, String> {
        let stdout = run_for_stdout(
            &self.resolved(),
            dir,
            &self.with_leading(comments_args(slug)),
        )?;
        let count = banto_core::crit::count_comments(&stdout)?;
        if count == 0 {
            return Ok(CritComments { count, path: None });
        }
        let path = dir.join(out_name);
        std::fs::write(&path, stdout)
            .map_err(|err| format!("could not write {}: {err}", path.display()))?;
        Ok(CritComments {
            count,
            path: Some(path),
        })
    }

    fn stop_daemon(&self, dir: &Path) {
        if !dir.is_dir() {
            return;
        }
        let _ = run_for_stdout(&self.resolved(), dir, &self.with_leading(stop_args()));
    }

    fn listen(&self, dir: &Path, cancel: &AtomicBool, report: &mut dyn FnMut(Listened)) {
        let program = self.resolved();
        let args = self.with_leading(status_args());
        // The port is asked for at every connect and never remembered: another
        // daemon may hold the one a stopped daemon had.
        let mut ask_status = || {
            if !dir.is_dir() {
                return DaemonState::Stopped;
            }
            match run_for_stdout(&program, dir, &args) {
                Ok(stdout) => read_daemon_state(&stdout),
                Err(_) => DaemonState::Unreadable,
            }
        };
        crate::crit_listen::listen(
            &mut ask_status,
            cancel,
            crate::crit_listen::Timing::default(),
            report,
        );
    }

    fn daemon_url(&self, dir: &Path) -> Result<String, String> {
        if !dir.is_dir() {
            return Err("the Plan has no directory, so no review is open".to_string());
        }
        let stdout = run_for_stdout(&self.resolved(), dir, &self.with_leading(status_args()))?;
        daemon_url(&stdout)
    }
}

/// The last [`STDERR_TAIL_BYTES`] of a stream, filled by its own thread.
struct StderrTail {
    bytes: Mutex<Vec<u8>>,
    done: AtomicBool,
}

fn run_client(
    program: &Path,
    dir: &Path,
    args: &[String],
    cancel: &AtomicBool,
) -> Result<CritExit, String> {
    let mut child = Command::new(program)
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("could not run {}: {err}", program.display()))?;
    let mut stderr = child.stderr.take().expect("stderr was piped");
    let tail = Arc::new(StderrTail {
        bytes: Mutex::new(Vec::new()),
        done: AtomicBool::new(false),
    });
    let reader = Arc::clone(&tail);
    std::thread::spawn(move || {
        let mut chunk = [0u8; 2048];
        while let Ok(n) = stderr.read(&mut chunk) {
            if n == 0 {
                break;
            }
            let mut bytes = reader.bytes.lock().unwrap_or_else(|e| e.into_inner());
            bytes.extend_from_slice(&chunk[..n]);
            if bytes.len() > STDERR_TAIL_BYTES {
                let cut = bytes.len() - STDERR_TAIL_BYTES;
                bytes.drain(..cut);
            }
        }
        reader.done.store(true, Ordering::SeqCst);
    });
    let exit_code = loop {
        if cancel.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(CritExit {
                code: None,
                stderr: String::new(),
            });
        }
        match child.try_wait() {
            Ok(Some(status)) => break status.code(),
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(err) => return Err(format!("could not wait for crit: {err}")),
        }
    };
    let waited = Instant::now();
    while !tail.done.load(Ordering::SeqCst) && waited.elapsed() < STDERR_GRACE {
        std::thread::sleep(Duration::from_millis(10));
    }
    let bytes = tail.bytes.lock().unwrap_or_else(|e| e.into_inner());
    Ok(CritExit {
        code: exit_code,
        stderr: String::from_utf8_lossy(&bytes).into_owned(),
    })
}

/// Run `program args…` in `dir` and return its stdout. A non-zero exit is an
/// error carrying the exit code only: stderr is not passed on.
fn run_for_stdout(program: &Path, dir: &Path, args: &[String]) -> Result<String, String> {
    let mut child = Command::new(program)
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| format!("could not run {}: {err}", program.display()))?;
    let stdout = child.stdout.take().expect("stdout was piped");
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stdout.take(MAX_COMMENTS_BYTES).read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() >= SHORT_TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("crit did not answer in time".to_string());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(err) => return Err(format!("could not wait for crit: {err}")),
        }
    };
    let stdout = reader.join().unwrap_or_default();
    if status.success() {
        Ok(stdout)
    } else {
        Err(match status.code() {
            Some(code) => format!("crit exited with code {code}"),
            None => "crit was ended by a signal".to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in whose behaviour is `body`, in the shell language of the platform
    /// the tests run on (see `codex_queue`'s tests for why Unix runs `sh -c`).
    #[cfg(windows)]
    fn stand_in(dir: &Path, body: &str) -> (PathBuf, Vec<String>) {
        let path = dir.join("fake.cmd");
        std::fs::write(&path, format!("@echo off\r\n{body}\r\n")).unwrap();
        (path, Vec::new())
    }

    #[cfg(unix)]
    fn stand_in(_dir: &Path, body: &str) -> (PathBuf, Vec<String>) {
        (
            PathBuf::from("/bin/sh"),
            vec!["-c".to_string(), body.to_string(), "fake".to_string()],
        )
    }

    /// Two comments as crit prints them; the shells quote differently.
    #[cfg(windows)]
    const TWO_COMMENTS: &str = r#"echo [{"id":"a"},{"id":"b"}]"#;
    #[cfg(unix)]
    const TWO_COMMENTS: &str = r#"echo '[{"id":"a"},{"id":"b"}]'"#;

    #[cfg(windows)]
    const STATUS_RUNNING: &str = r#"echo {"daemon":{"pid":7,"port":41234,"running":true}}"#;
    #[cfg(unix)]
    const STATUS_RUNNING: &str = r#"echo '{"daemon":{"pid":7,"port":41234,"running":true}}'"#;
    #[cfg(windows)]
    const STATUS_STOPPED: &str = r#"echo {"daemon":{"port":41234,"running":false}}"#;
    #[cfg(unix)]
    const STATUS_STOPPED: &str = r#"echo '{"daemon":{"port":41234,"running":false}}'"#;

    #[cfg(windows)]
    const HANG: &str = "ping -n 6 127.0.0.1 > nul";
    #[cfg(unix)]
    const HANG: &str = "exec sleep 30";

    #[test]
    fn a_client_that_says_approved_exits_zero_with_the_verdict_on_stderr_and_stdout_is_dropped() {
        let tmp = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let (program, args) = stand_in(
            tmp.path(),
            "echo operator-comment-text\necho saved 1>&2\necho approved: true 1>&2\nexit 0",
        );
        let exit = run_client(&program, work.path(), &args, &AtomicBool::new(false)).unwrap();
        assert_eq!(exit.code, Some(0));
        assert!(exit.stderr.contains("approved: true"), "{exit:?}");
        assert!(
            !exit.stderr.contains("operator-comment-text"),
            "stdout is never read: {exit:?}"
        );
    }

    #[test]
    fn a_cancelled_client_is_killed_and_says_no_code() {
        let tmp = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let (program, args) = stand_in(tmp.path(), HANG);
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        let stopper = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            flag.store(true, Ordering::SeqCst);
        });
        let started = Instant::now();
        let exit = run_client(&program, work.path(), &args, &cancel).unwrap();
        stopper.join().unwrap();
        assert_eq!(exit.code, None);
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn a_program_that_does_not_exist_is_an_error_not_a_panic() {
        let work = tempfile::tempdir().unwrap();
        let err = run_client(
            &work.path().join("nothing-here"),
            work.path(),
            &[],
            &AtomicBool::new(false),
        )
        .unwrap_err();
        assert!(err.starts_with("could not run "), "{err}");
    }

    #[test]
    fn stdout_is_returned_and_a_failing_exit_is_an_error_naming_only_the_code() {
        let tmp = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let (program, args) = stand_in(tmp.path(), "echo []\nexit 0");
        assert_eq!(
            run_for_stdout(&program, work.path(), &args).unwrap().trim(),
            "[]"
        );
        let (program, args) = stand_in(tmp.path(), "echo secret 1>&2\nexit 3");
        let err = run_for_stdout(&program, work.path(), &args).unwrap_err();
        assert_eq!(err, "crit exited with code 3");
    }

    #[test]
    fn no_comments_write_no_file_and_some_are_written_as_crit_printed_them() {
        let tmp = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let none = CritCli::with_stand_in(stand_in(tmp.path(), "echo []"));
        assert_eq!(
            none.read_comments(work.path(), "slug", "comments-v1.json"),
            Ok(CritComments {
                count: 0,
                path: None
            })
        );
        assert!(!work.path().join("comments-v1.json").exists());

        let two = CritCli::with_stand_in(stand_in(tmp.path(), TWO_COMMENTS));
        let read = two
            .read_comments(work.path(), "slug", "comments-v1.json")
            .unwrap();
        assert_eq!(read.count, 2);
        let path = read.path.unwrap();
        assert_eq!(path, work.path().join("comments-v1.json"));
        assert!(std::fs::read_to_string(path).unwrap().contains("\"id\""));

        let broken = CritCli::with_stand_in(stand_in(tmp.path(), "echo not json"));
        assert!(
            broken
                .read_comments(work.path(), "slug", "comments-v2.json")
                .is_err()
        );
        assert!(!work.path().join("comments-v2.json").exists());
    }

    #[test]
    fn stopping_a_daemon_runs_crit_only_in_a_directory_that_exists() {
        let tmp = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let marker = tmp.path().join("ran");
        let crit = CritCli::with_stand_in(stand_in(
            tmp.path(),
            &format!("echo ran> \"{}\"", marker.display()),
        ));
        crit.stop_daemon(&work.path().join("no-such-plan"));
        assert!(
            !marker.exists(),
            "a Plan that never had a directory has no daemon"
        );
        crit.stop_daemon(work.path());
        assert!(marker.exists());
    }

    #[test]
    fn the_review_address_comes_from_crit_status_run_in_the_plan_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let running = CritCli::with_stand_in(stand_in(tmp.path(), STATUS_RUNNING));
        assert_eq!(
            running.daemon_url(work.path()).unwrap(),
            "http://localhost:41234"
        );
        let stopped = CritCli::with_stand_in(stand_in(tmp.path(), STATUS_STOPPED));
        assert!(stopped.daemon_url(work.path()).is_err());
        let failing = CritCli::with_stand_in(stand_in(tmp.path(), "exit 3"));
        assert_eq!(
            failing.daemon_url(work.path()).unwrap_err(),
            "crit exited with code 3"
        );
        // A Plan that never had a directory has no review to show: nothing runs.
        assert!(running.daemon_url(&work.path().join("none")).is_err());
    }

    #[test]
    fn the_review_directory_is_one_per_plan_beside_the_exports() {
        let dir = crate::data_dir::DataDir::new(PathBuf::from("root"));
        assert_eq!(
            dir.plan_review_dir(3, 2),
            Some(PathBuf::from("root").join("plans").join("3-2"))
        );
        assert_eq!(dir.plan_review_dir(3, 0), None);
    }
}
