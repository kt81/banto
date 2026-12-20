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
//! - `status --json`: says there is no daemon. It must never say one is running
//!   unless the scenario asked for a daemon (below): banto would open the address in
//!   the real browser.
//! - `comments --plan <slug> --json`: says there are no comments, or prints
//!   `record/comments.json` when the scenario wrote one.
//! - `stop`: records and ends. With a daemon, it ends the daemon too.
//!
//! # The daemon
//!
//! Only when `record/daemon-mode` exists. The real `crit plan` starts a daemon
//! that outlives it: after a rejection the client is gone and the daemon, with the
//! operator's tab on it, is not, and banto can only hear the next Finish by asking
//! that daemon (`GET /api/wait-for-event`). So `plan` starts a daemon (this program
//! again, as `__daemon`, in no call of banto's, so it is never recorded as one) and
//! `status --json` reports it with its port as the real crit does
//! (`daemon.{pid,port,running}`; measured with crit 0.25.1).
//!
//! The daemon serves two paths on `127.0.0.1`: `/api/health` (`api_version` from
//! `record/api-version`, 1 when absent) and `/api/wait-for-event`, which holds the
//! request until the next Finish and answers `{"type":"finish","filename":"","content":
//! "<JSON string>"}` with `approved`, `comments` and `prompt` in the content. Any
//! other path is a 404, and so is `/api/wait-for-event` when the api version is not 1.
//!
//! A Finish is a file the scenario puts in `record/finish/` (`true` or `false`). The
//! daemon hands it to everyone who is waiting at that moment, as the real daemon
//! does: every `plan` client (through `record/verdict-<pid>`; it prints
//! `approved: <word>` on stderr and exits 0) and every held `wait-for-event`
//! request. A Finish nobody waits for is dropped, which is what the bug was, and
//! `record/events.log` says how many heard each (`finish approved=… plan_clients=…
//! listeners=…`). An approval a `plan` client heard also ends the daemon, as the real
//! client's does. `stop` (or `halt`, or [`LIFETIME`]) ends it otherwise, and a
//! `plan` client still waiting then exits 1 with crit's own words. A queued `stop`
//! stands for a `crit stop` from outside while a client waits: the client is told
//! `approved: false` (measured with crit 0.25.1: exit 0, that line, no verdict
//! of the operator's) and the daemon goes.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

const LIFETIME: Duration = Duration::from_secs(120);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let exe = std::env::current_exe().expect("the stand-in's own path");
    let record = exe.parent().expect("a folder").join("record");
    std::fs::create_dir_all(&record).expect("create the record folder");
    let cwd = std::env::current_dir().unwrap_or_default();
    let sub = args.first().map(String::as_str).unwrap_or("");
    if sub == "__daemon" {
        daemon(&record);
    }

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

    let daemon_mode = record.join("daemon-mode").exists();
    match sub {
        "plan" => {
            if daemon_mode {
                ensure_daemon(&record, &exe);
            }
            live(&record, daemon_mode);
        }
        "status" => status(&record, daemon_mode),
        "comments" => match std::fs::read_to_string(record.join("comments.json")) {
            Ok(text) => print!("{text}"),
            Err(_) => println!("[]"),
        },
        "stop" if daemon_mode => stop_daemon(&record),
        _ => {}
    }
}

/// What a `plan` client does while the review is open: wait to be ended, or, with a
/// daemon, to be told the verdict.
fn live(record: &Path, daemon_mode: bool) {
    let started = Instant::now();
    let waiting = record.join(format!("waiting-{}", std::process::id()));
    let verdict = record.join(format!("verdict-{}", std::process::id()));
    while record.exists() && !record.join("halt").exists() && started.elapsed() < LIFETIME {
        if daemon_mode {
            let told = std::fs::read_to_string(&verdict).ok().or_else(|| {
                // A stop from outside takes the daemon's file away just before it
                // writes the verdicts: give the verdict the moment it needs before
                // calling this a daemon that went without a word.
                if record.join("daemon").exists() {
                    return None;
                }
                std::thread::sleep(Duration::from_millis(300));
                std::fs::read_to_string(&verdict).ok()
            });
            if let Some(word) = told {
                let _ = std::fs::remove_file(&waiting);
                eprintln!("approved: {}", word.trim());
                return;
            }
            if !record.join("daemon").exists() {
                let _ = std::fs::remove_file(&waiting);
                println!("crit daemon shut down before review was finished.");
                std::process::exit(1);
            }
            // The daemon counts a client as waiting while this file is fresh: a
            // client banto killed cannot take its file away. The bytes change on
            // every write because rewriting an empty file with nothing leaves its
            // time as it was (measured on NTFS).
            let _ = std::fs::write(&waiting, started.elapsed().as_nanos().to_string());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = std::fs::remove_file(&waiting);
}

/// `crit status --json` as the real crit prints it (measured with 0.25.1), with
/// the fields banto reads and the ones around them.
fn status(record: &Path, daemon_mode: bool) {
    let daemon = daemon_mode
        .then(|| std::fs::read_to_string(record.join("daemon")).ok())
        .flatten()
        .and_then(|text| {
            let mut fields = text.split_whitespace();
            Some((fields.next()?.to_string(), fields.next()?.to_string()))
        });
    let daemon = match daemon {
        Some((pid, port)) => format!("{{\"pid\":{pid},\"port\":{port},\"running\":true}}"),
        None => "{\"running\":false}".to_string(),
    };
    println!(
        "{{\"branch\":\"\",\"daemon\":{daemon},\"review_file\":{},\"review_file_exists\":false,\"sessions\":[],\"vcs\":\"\"}}",
        json_string(&record.join("review.json").display().to_string())
    );
}

/// The daemon is started by the first `plan` and shared by the ones after it, as the
/// real one is for the same directory.
fn ensure_daemon(record: &Path, exe: &Path) {
    if record.join("daemon").exists() {
        return;
    }
    let mut command = std::process::Command::new(exe);
    command
        .arg("__daemon")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    detach(&mut command);
    command.spawn().expect("start the stand-in's daemon");
    let deadline = Instant::now() + Duration::from_secs(10);
    while !record.join("daemon").exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The daemon outlives the client that started it, and holds none of the client's
/// pipes: banto reads the client's stderr until it closes.
///
/// Windows hands a child every inheritable handle of its parent, whatever the child's
/// own standard handles are set to, so the client's stderr pipe (banto's, or a
/// test's) would stay open as long as the daemon does. The three standard handles are
/// made non-inheritable first.
#[cfg(windows)]
fn detach(command: &mut std::process::Command) {
    use std::ffi::c_void;
    use std::os::windows::process::CommandExt;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetStdHandle(which: u32) -> *mut c_void;
        fn SetHandleInformation(handle: *mut c_void, mask: u32, flags: u32) -> i32;
    }
    const HANDLE_FLAG_INHERIT: u32 = 1;
    // STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE: -10, -11, -12.
    for which in [-10i32, -11, -12] {
        // SAFETY: a handle the process already has, or null/invalid, which the call
        // refuses; nothing is closed.
        unsafe {
            let handle = GetStdHandle(which as u32);
            if !handle.is_null() && handle as isize != -1 {
                SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0);
            }
        }
    }
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
}

#[cfg(unix)]
fn detach(command: &mut std::process::Command) {
    use std::os::unix::process::CommandExt;
    command.process_group(0);
}

/// `crit stop`: asks the daemon to end and waits until it has. Like the real one,
/// it fails when the directory has no daemon.
fn stop_daemon(record: &Path) {
    if !record.join("daemon").exists() {
        eprintln!("No daemon running.");
        std::process::exit(1);
    }
    let _ = std::fs::write(record.join("daemon-stop"), b"");
    let deadline = Instant::now() + Duration::from_secs(5);
    while record.join("daemon").exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    println!("Daemon stopped.");
}

/// A client is waiting while its file was written within this long.
const CLIENT_FRESH: Duration = Duration::from_millis(500);

/// The daemon: serves the two paths and hands each Finish the scenario queued to
/// whoever waits for it.
fn daemon(record: &Path) -> ! {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind the daemon's port");
    let port = listener.local_addr().expect("the bound address").port();
    // Written whole and moved into place, so that `status` never reads half of it.
    let pending = record.join("daemon.tmp");
    std::fs::write(&pending, format!("{} {port}", std::process::id())).expect("write the daemon");
    std::fs::rename(&pending, record.join("daemon")).expect("publish the daemon");

    let held: Arc<Mutex<Vec<Sender<String>>>> = Arc::default();
    {
        let held = Arc::clone(&held);
        let record = record.to_path_buf();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let held = Arc::clone(&held);
                let record = record.clone();
                std::thread::spawn(move || serve(stream, &record, &held));
            }
        });
    }

    let started = Instant::now();
    let mut ends_after_this = false;
    'serving: while record.exists()
        && !record.join("halt").exists()
        && !record.join("daemon-stop").exists()
        && started.elapsed() < LIFETIME
    {
        let mut queued: Vec<PathBuf> = std::fs::read_dir(record.join("finish"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
            .collect();
        queued.sort();
        for path in queued {
            let word = std::fs::read_to_string(&path).unwrap_or_default();
            let _ = std::fs::remove_file(&path);
            if word.trim() == "stop" || word.trim() == "stop-late" {
                // `crit stop` run from outside while a client waits: the client
                // ends with exit 0 and `approved: false` and no word of comments
                // (measured with crit 0.25.1), and the daemon is gone.
                // The daemon is gone before the client says so: banto asks `status`
                // the moment the client ends.
                // `stop-late` is the order measured with the real one (crit 0.25.1,
                // three runs): the client ends first and `status` still says running
                // for about 200ms.
                let late = word.trim() == "stop-late";
                if !late {
                    let _ = std::fs::remove_file(record.join("daemon"));
                }
                let clients = tell_clients(record, false);
                event(record, &format!("stopped from outside plan_clients={clients}"));
                if late {
                    std::thread::sleep(Duration::from_millis(200));
                }
                break 'serving;
            }
            let approved = word.trim() == "true";
            let clients = tell_clients(record, approved);
            let listeners = tell_listeners(record, &held, approved);
            event(
                record,
                &format!("finish approved={approved} plan_clients={clients} listeners={listeners}"),
            );
            ends_after_this |= approved && clients > 0;
        }
        if ends_after_this {
            // The responses to the held requests are written by threads of their own.
            std::thread::sleep(Duration::from_millis(300));
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = std::fs::remove_file(record.join("daemon-stop"));
    let _ = std::fs::remove_file(record.join("daemon"));
    std::process::exit(0);
}

/// Hands the verdict to every `plan` client that is waiting; how many were.
fn tell_clients(record: &Path, approved: bool) -> usize {
    let mut told = 0;
    for entry in std::fs::read_dir(record).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(pid) = name.strip_prefix("waiting-") else {
            continue;
        };
        // Not `entry.metadata()`: on NTFS the directory's own copy of the time lags
        // behind a file that was just written, and the file is rewritten every 20 ms.
        let fresh = std::fs::metadata(entry.path())
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|modified| SystemTime::now().duration_since(modified).ok())
            .is_some_and(|age| age < CLIENT_FRESH);
        if fresh && std::fs::write(record.join(format!("verdict-{pid}")), approved.to_string()).is_ok()
        {
            told += 1;
        }
    }
    told
}

/// Answers every held `wait-for-event` request with the Finish; how many there were.
fn tell_listeners(record: &Path, held: &Mutex<Vec<Sender<String>>>, approved: bool) -> usize {
    let comments = std::fs::read_to_string(record.join("comments.json"))
        .ok()
        .filter(|text| !text.trim().is_empty())
        .unwrap_or_else(|| "[]".to_string());
    let content = format!(
        "{{\"approved\":{approved},\"comments\":{},\"prompt\":\"stand-in prompt\"}}",
        comments.trim()
    );
    let body = format!(
        "{{\"type\":\"finish\",\"filename\":\"\",\"content\":{}}}\n",
        json_string(&content)
    );
    let senders = std::mem::take(&mut *held.lock().expect("the held requests"));
    senders
        .into_iter()
        .filter(|sender| sender.send(body.clone()).is_ok())
        .count()
}

fn event(record: &Path, line: &str) {
    let mut log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(record.join("events.log"))
        .expect("open the events log");
    let _ = log.write_all(format!("{line}\n").as_bytes());
}

/// One HTTP request: the first line decides, the headers are read and dropped.
fn serve(mut stream: TcpStream, record: &Path, held: &Mutex<Vec<Sender<String>>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut head = Vec::new();
    let mut chunk = [0u8; 512];
    while !head.windows(4).any(|window| window == b"\r\n\r\n") && head.len() < 8192 {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => head.extend_from_slice(&chunk[..n]),
        }
    }
    let head = String::from_utf8_lossy(&head).into_owned();
    let mut line = head.lines().next().unwrap_or("").split_whitespace();
    let (method, path) = (line.next().unwrap_or(""), line.next().unwrap_or(""));
    let api_version: u64 = std::fs::read_to_string(record.join("api-version"))
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(1);
    let (status, body) = match (method, path) {
        ("GET", "/api/health") => {
            event(record, &format!("health api_version={api_version}"));
            if record.join("health-silent").exists() {
                // Takes the connection and never answers, as the real daemon did
                // in five of six measured stops. The caller's own timeout ends it.
                std::thread::sleep(Duration::from_secs(20));
                return;
            }
            (
                "200 OK",
                format!(
                    "{{\"api_version\":{api_version},\"browser_clients\":false,\"status\":\"ok\"}}\n"
                ),
            )
        }
        ("GET", "/api/wait-for-event") if api_version == 1 => {
            let (sender, receiver) = mpsc::channel();
            held.lock().expect("the held requests").push(sender);
            event(record, "listener connected");
            match receiver.recv() {
                Ok(body) => ("200 OK", body),
                Err(_) => return,
            }
        }
        _ => ("404 Not Found", "{\"error\":\"not found\"}\n".to_string()),
    };
    let reply = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(reply.as_bytes());
    let _ = stream.flush();
}

/// `text` as a JSON string, quotes included.
fn json_string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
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
