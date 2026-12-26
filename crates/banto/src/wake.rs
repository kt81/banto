//! Claude's asyncRewake waiter. Failures must not become hook exit code 2.
//!
//! Exit 2 wakes the session and exit 0 says nothing. Exit 1 is for a waiter that
//! never got as far as waiting: no usable store means this member will not be
//! woken, and a silent 0 would leave no trace of that anywhere.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use banto_core::wake_log::{self, HookInput, WaiterEnd, WaiterId};
use banto_io::store::{Store, StoreError};
use banto_io::{sigterm, wake_log as log_file};

const POLL_EVERY: Duration = Duration::from_millis(250);
/// Pauses between two polls while the store is failing: 5 s. Counted in pauses
/// so that a signal is still seen within one.
const PAUSES_AFTER_AN_ERROR: u32 = 20;
const ARM_ATTEMPTS: u32 = 3;
/// How long the arm line waits for the hook's JSON, which is only for the record.
const HOOK_INPUT_WAIT: Duration = Duration::from_millis(500);
const HOOK_INPUT_LIMIT: u64 = 1 << 20;

pub fn run() {
    let input = read_hook_input();
    let args = parse(std::env::args_os().skip(2));
    let record = Record {
        logs: args
            .log_dir
            .clone()
            .filter(|dir| crate::startup::wake_db_path_safe(dir)),
        brigade_id: args.brigade.unwrap_or_default(),
        token: args.member.clone().unwrap_or_default(),
    };
    let code = guarded(std::panic::AssertUnwindSafe(|| {
        wait(&args, &record, &input)
    }))
    .unwrap_or_else(|| {
        record.end(None, WaiterEnd::Panicked, 0);
        0
    });
    if code != 0 {
        std::process::exit(code);
    }
}

fn guarded(waiter: impl FnOnce() -> i32 + std::panic::UnwindSafe) -> Option<i32> {
    std::panic::catch_unwind(waiter).ok()
}

/// Reads stdin to its end on a thread of its own, sending what the record wants
/// as soon as the first JSON value is complete.
fn read_hook_input() -> mpsc::Receiver<HookInput> {
    let (send, receive) = mpsc::channel();
    let _ = std::thread::Builder::new().spawn(move || {
        let mut stdin = std::io::stdin().lock();
        let first = serde_json::Deserializer::from_reader((&mut stdin).take(HOOK_INPUT_LIMIT))
            .into_iter::<serde_json::Value>()
            .next();
        if let Some(Ok(value)) = first {
            let _ = send.send(HookInput::from_value(&value));
        }
        drop(send);
        let _ = std::io::copy(&mut stdin, &mut std::io::sink());
    });
    receive
}

/// Where this waiter's lines go, when anywhere.
struct Record {
    logs: Option<PathBuf>,
    brigade_id: i64,
    token: String,
}

impl Record {
    fn id(&self, generation: Option<i64>) -> WaiterId<'_> {
        WaiterId {
            brigade_id: self.brigade_id,
            token: &self.token,
            generation,
            pid: std::process::id(),
        }
    }

    fn write(&self, line: impl FnOnce(u128) -> String) {
        if let Some(logs) = &self.logs {
            log_file::append(logs, &line(log_file::wall_ms()));
        }
    }

    fn end(&self, generation: Option<i64>, end: WaiterEnd<'_>, failed_polls: u64) {
        self.write(|at| wake_log::end_line(at, &self.id(generation), end, failed_polls));
    }

    /// The end of a waiter that could not wait at all.
    fn cannot_wait(&self, why: &str) -> i32 {
        self.end(None, WaiterEnd::GaveUp(why), 0);
        let _ = writeln!(std::io::stderr(), "banto _wake: {why}");
        1
    }
}

/// What a wait needs of the store.
trait WakeStore {
    fn arm(&self) -> Result<Option<i64>, StoreError>;
    fn poll(&self, generation: i64) -> Result<Option<bool>, StoreError>;
    /// Whether the member is still on the roster: what tells a superseded waiter
    /// from one whose member is gone.
    fn has_member(&self) -> Result<bool, StoreError>;
    /// Returns a wake this waiter took and will not deliver.
    fn give_back(&self, generation: i64) -> Result<(), StoreError>;
}

struct Member<'a> {
    store: Store,
    brigade_id: i64,
    token: &'a str,
}

impl WakeStore for Member<'_> {
    fn arm(&self) -> Result<Option<i64>, StoreError> {
        self.store.arm_wake(self.brigade_id, self.token)
    }

    fn poll(&self, generation: i64) -> Result<Option<bool>, StoreError> {
        self.store
            .poll_wake(self.brigade_id, self.token, generation)
    }

    fn has_member(&self) -> Result<bool, StoreError> {
        Ok(self
            .store
            .brigade_member(self.brigade_id, self.token)?
            .is_some())
    }

    fn give_back(&self, generation: i64) -> Result<(), StoreError> {
        self.store
            .return_wake(self.brigade_id, self.token, generation)
    }
}

/// The process around a wait: its sleep, and the signal that ends it.
trait Around {
    fn pause(&self);
    fn signalled(&self) -> bool;
}

struct Process;

impl Around for Process {
    fn pause(&self) {
        std::thread::sleep(POLL_EVERY);
    }

    fn signalled(&self) -> bool {
        sigterm::raised()
    }
}

/// The exit code.
fn wait(args: &Args, record: &Record, input: &mpsc::Receiver<HookInput>) -> i32 {
    sigterm::watch();
    let (Some(path), Some(brigade_id), Some(token)) = (&args.db_path, args.brigade, &args.member)
    else {
        return record.cannot_wait("no database, brigade or member was named");
    };
    if !crate::startup::wake_db_path_safe(path) {
        return record.cannot_wait("the database path is relative or inside an agent's home");
    }
    let store = match with_retries(&Process, || Store::open_current(path)) {
        Ok(store) => store,
        Err(error) => return record.cannot_wait(&error.to_string()),
    };
    let member = Member {
        store,
        brigade_id,
        token,
    };
    let code = wait_on(&member, record, &Process, || {
        input.recv_timeout(HOOK_INPUT_WAIT).unwrap_or_default()
    });
    if sigterm::raised() {
        sigterm::die();
    }
    code
}

/// Tries `attempt` up to [`ARM_ATTEMPTS`] times. Another schema is not waited
/// out: no pause changes it.
fn with_retries<T>(
    around: &impl Around,
    mut attempt: impl FnMut() -> Result<T, StoreError>,
) -> Result<T, StoreError> {
    let mut tried = 1;
    loop {
        match attempt() {
            Ok(value) => return Ok(value),
            Err(error @ StoreError::SchemaMismatch { .. }) => return Err(error),
            Err(error) if tried == ARM_ATTEMPTS => return Err(error),
            Err(_) => {
                tried += 1;
                around.pause();
            }
        }
    }
}

/// Arm, then poll until there is mail, a later waiter, no member or a signal. A
/// store error ends none of it: the member is idle, so nothing would arm a new
/// waiter in this one's place.
fn wait_on(
    store: &impl WakeStore,
    record: &Record,
    around: &impl Around,
    input: impl FnOnce() -> HookInput,
) -> i32 {
    let generation = match with_retries(around, || store.arm()) {
        Ok(Some(generation)) => generation,
        Ok(None) => {
            record.end(None, WaiterEnd::MemberGone, 0);
            return 0;
        }
        Err(error) => return record.cannot_wait(&error.to_string()),
    };
    let input = input();
    record.write(|at| wake_log::armed_line(at, &record.id(Some(generation)), &input));
    let ended = |end, failed| record.end(Some(generation), end, failed);
    let mut failed_polls = 0;
    let mut skip = 0;
    loop {
        if around.signalled() {
            ended(WaiterEnd::Signalled, failed_polls);
            return 0;
        }
        if skip > 0 {
            skip -= 1;
            around.pause();
            continue;
        }
        match store.poll(generation) {
            Ok(Some(true)) => {
                // A signal that landed while the poll waited for the database:
                // Claude wakes for nothing this process still says.
                if around.signalled() {
                    if let Err(error) = store.give_back(generation) {
                        record.write(|at| {
                            wake_log::poll_error_line(
                                at,
                                &record.id(Some(generation)),
                                &error.to_string(),
                            )
                        });
                    }
                    ended(WaiterEnd::Signalled, failed_polls);
                    return 0;
                }
                let told = writeln!(
                    std::io::stderr(),
                    "{}",
                    banto_core::engine::RELAY_NUDGE_LINE
                );
                return match told {
                    Ok(()) => {
                        ended(WaiterEnd::Delivered, failed_polls);
                        2
                    }
                    Err(error) => {
                        ended(WaiterEnd::GaveUp(&error.to_string()), failed_polls);
                        0
                    }
                };
            }
            Ok(Some(false)) => around.pause(),
            Ok(None) => match store.has_member() {
                Ok(present) => {
                    let end = if present {
                        WaiterEnd::Superseded
                    } else {
                        WaiterEnd::MemberGone
                    };
                    ended(end, failed_polls);
                    return 0;
                }
                // The next poll answers `None` again and this is asked anew.
                Err(_) => around.pause(),
            },
            Err(error) => {
                if failed_polls == 0 {
                    record.write(|at| {
                        wake_log::poll_error_line(
                            at,
                            &record.id(Some(generation)),
                            &error.to_string(),
                        )
                    });
                }
                failed_polls += 1;
                skip = PAUSES_AFTER_AN_ERROR;
            }
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Args {
    db_path: Option<PathBuf>,
    log_dir: Option<PathBuf>,
    brigade: Option<i64>,
    member: Option<String>,
}

/// Unknown words are skipped: the hook's settings file and this binary can be of
/// different builds.
fn parse(mut args: impl Iterator<Item = OsString>) -> Args {
    let mut parsed = Args::default();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--db-path") => parsed.db_path = args.next().map(PathBuf::from),
            Some("--log-dir") => parsed.log_dir = args.next().map(PathBuf::from),
            Some("--brigade") => {
                parsed.brigade = args.next().and_then(|v| v.to_str()?.parse().ok())
            }
            Some("--member") => parsed.member = args.next().and_then(|v| v.into_string().ok()),
            _ => {}
        }
    }
    parsed
}

#[cfg(test)]
#[path = "wake_tests.rs"]
mod tests;
