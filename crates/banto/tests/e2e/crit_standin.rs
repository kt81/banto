//! A stand-in for `crit`, the review program banto starts for a Plan
//! (`banto_io::crit`). Not a module of the scenarios: `crit.rs` compiles this file
//! with `rustc` into a program of its own, and puts a copy of it on the scenario's
//! `PATH` as `crit`. It has to be a program of its own and not a script: banto
//! ends the `plan` client by killing it, and on Windows killing a `.cmd` kills
//! `cmd.exe` and leaves the process that script started running.
//!
//! It answers the four commands banto runs, and records each in `record/calls.log`
//! beside itself, one line a call: the process id, the process's start time (for
//! `plan` only, empty for the others), the subcommand, the working directory and
//! every argument, tab-separated.
//!
//! - `plan --name <slug> <file>`: keeps a copy of the file (`plan-<pid>.md`),
//!   records the call, then lives until it is killed, as the real client lives while a review is open.
//!   It also ends by itself when `record/halt` appears, when `record` is gone,
//!   or after [`LIFETIME`], so that a scenario that failed leaves nothing behind.
//! - `status --json`: says there is no daemon. It must never say one is running:
//!   banto would open the address in the real browser.
//! - `comments --plan <slug> --json`: says there are no comments.
//! - `stop`: records and ends.

use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

const LIFETIME: Duration = Duration::from_secs(120);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let exe = std::env::current_exe().expect("the stand-in's own path");
    let record = exe.parent().expect("a folder").join("record");
    std::fs::create_dir_all(&record).expect("create the record folder");
    let cwd = std::env::current_dir().unwrap_or_default();
    let sub = args.first().map(String::as_str).unwrap_or("");

    // The file is kept before the call is recorded, so that a scenario that has seen
    // the call can read the file.
    if sub == "plan" {
        let file = args.last().map(String::as_str).unwrap_or("");
        let _ = std::fs::copy(
            cwd.join(file),
            record.join(format!("plan-{}.md", std::process::id())),
        );
    }
    let start = if sub == "plan" { start_time() } else { String::new() };
    let mut line = format!("{}\t{}\t{}\t{}", std::process::id(), start, sub, cwd.display());
    for arg in &args {
        line.push('\t');
        line.push_str(arg);
    }
    line.push('\n');
    let mut calls = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(record.join("calls.log"))
        .expect("open the calls log");
    calls.write_all(line.as_bytes()).expect("record the call");
    drop(calls);

    match sub {
        "plan" => live(&record),
        "status" => println!("{{\"daemon\":{{\"running\":false}}}}"),
        "comments" => println!("[]"),
        _ => {}
    }
}

/// What a `plan` client does while the review is open: wait to be ended.
fn live(record: &Path) {
    let started = Instant::now();
    while record.exists() && !record.join("halt").exists() && started.elapsed() < LIFETIME {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// This process's start time, in the form banto's own liveness check compares
/// against (`ProcessProbe::is_alive_matching`): the creation FILETIME on Windows,
/// `/proc/self/stat`'s `starttime` ticks on Linux, `ps -o lstart=` in UTC on
/// macOS. It is recorded so that the scenario can tell this client from another
/// program that was handed its process id after it ended: a bare id cannot. Empty
/// when it cannot be read, and the scenario then goes by the id alone.
///
/// Only the standard library is available here, hence the one `extern` block.
#[cfg(windows)]
fn start_time() -> String {
    use std::ffi::c_void;

    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn GetProcessTimes(
            process: *mut c_void,
            creation: *mut FileTime,
            exit: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
    }

    let (mut creation, mut exit, mut kernel, mut user) = (
        FileTime::default(),
        FileTime::default(),
        FileTime::default(),
        FileTime::default(),
    );
    // SAFETY: the pseudo-handle of the current process needs no closing, and the
    // four pointers are to initialised locals that outlive the call.
    let got = unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut creation,
            &mut exit,
            &mut kernel,
            &mut user,
        )
    };
    if got == 0 {
        return String::new();
    }
    ((u64::from(creation.high) << 32) | u64::from(creation.low)).to_string()
}

#[cfg(target_os = "linux")]
fn start_time() -> String {
    // The last `)` ends the executable's name, which may itself hold spaces and
    // parentheses; `starttime` is the 20th field after it.
    std::fs::read_to_string("/proc/self/stat")
        .ok()
        .and_then(|stat| {
            let after_name = stat.rsplit_once(')')?.1.to_string();
            Some(after_name.split_whitespace().nth(19)?.to_string())
        })
        .unwrap_or_default()
}

#[cfg(target_os = "macos")]
fn start_time() -> String {
    std::process::Command::new("ps")
        .args(["-o", "lstart=", "-p", &std::process::id().to_string()])
        .env("LC_ALL", "C")
        .env("TZ", "UTC")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .unwrap_or_default()
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn start_time() -> String {
    String::new()
}
