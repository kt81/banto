//! Running `crit` off the event loop (`[brigade] plan_reviewer = "crit"`).
//!
//! The `crit plan` client blocks for as long as the operator reads, so it lives on
//! a thread of its own, one per brigade (a brigade has one open Plan, and a Plan
//! has one live client). Its end, and every other answer, comes back as an
//! `Event` that the loop drains right after it reads its input
//! ([`CritHost::answers`]). The threads only turn a request into an event. What an
//! exit means, and which client is the current one, is the core's
//! (`banto_core::crit`, `docs/DISCIPLINE.md` §6).
//!
//! Stopping a client is a flag the thread polls, not a kill from outside: the
//! thread owns its child, and the replaced client's own end still arrives (with the
//! generation the core drops it by). A daemon is stopped only after the client
//! that may be starting it is gone: killing a client does not stop its daemon, and
//! a `crit stop` that ran before the client had started one would leave it.
//!
//! After a rejection the daemon outlives its client, and a listener thread holds
//! the ear on it (`banto_io::crit_listen`): one ear per brigade, the client or the
//! listener, never both. Starting a client cancels the listener; a stop cancels it
//! before `crit stop`; what it reports comes back as `Event::CritListened` carrying
//! the generation the core drops a late report by. In one directory a stop finishes
//! before the next start begins: a client started while `crit stop` is still
//! running would join the dying daemon and be told it was stopped.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use banto_core::crit::{Listened, comments_file_name, scope_tag, slug, version_file_name};
use banto_core::engine::Event;
use banto_core::model::BrigadeId;
use banto_io::browser::BrowserOpener;
use banto_io::crit::Crit;

/// A `crit plan` client to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CritStart {
    pub brigade_id: BrigadeId,
    pub number: i64,
    pub version: i64,
    pub generation: u64,
    pub body: String,
    /// Start the client with `--no-open` ([`banto_core::engine::Cmd::StartCrit`]).
    pub no_open: bool,
    /// The Plan's own directory; `None` when banto has no data directory.
    pub dir: Option<PathBuf>,
}

/// The review a brigade's waiting client holds, to show in the browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CritOpen {
    pub brigade_id: BrigadeId,
    /// The Plan's own directory; `None` when banto has no data directory.
    pub dir: Option<PathBuf>,
}

/// The comments of a rejected version to read back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CritCommentsRequest {
    pub brigade_id: BrigadeId,
    pub number: i64,
    pub version: i64,
    pub generation: u64,
    pub dir: Option<PathBuf>,
}

/// The daemon of a rejected review to listen to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CritListen {
    pub brigade_id: BrigadeId,
    pub number: i64,
    pub generation: u64,
    /// The Plan's own directory; `None` when banto has no data directory.
    pub dir: Option<PathBuf>,
}

/// Where the loop sends the crit commands and collects what came of them.
pub trait CritHost {
    /// Start the client, replacing the brigade's earlier one. Returns the events
    /// already known: none in the ordinary case, and the end itself when it cannot
    /// be started at all, so a start is never silently lost.
    fn start(&self, request: CritStart) -> Vec<Event>;
    /// Hear the daemon of Plan `number`'s directory, replacing the brigade's client
    /// or listener: answered by [`Event::CritListened`]. Same contract as
    /// [`CritHost::start`] for what is known at once.
    fn listen(&self, request: CritListen) -> Vec<Event>;
    /// Stop the brigade's client or listener if it belongs to Plan `number`, and the
    /// daemon crit keeps in the Plan's directory.
    fn stop(&self, brigade_id: BrigadeId, number: i64, dir: Option<PathBuf>);
    /// Open the review the brigade's waiting client holds in the browser, starting
    /// no client: the answer is [`Event::CritBrowserOpened`], at once when it
    /// cannot be asked for. Same contract as [`CritHost::start`].
    fn open_browser(&self, request: CritOpen) -> Vec<Event>;
    /// Read the comments back. Same contract as [`CritHost::start`].
    fn read_comments(&self, request: CritCommentsRequest) -> Vec<Event>;
    /// The answers that have arrived since the last call. Never waits.
    fn answers(&self) -> Vec<Event>;
    /// At exit: end every client and stop every daemon this host started.
    fn stop_all(&self);
}

/// The review's name for a Plan whose directory is `dir`. The tag comes from the
/// resolved path of that directory, so the spelling a data directory was given
/// by (relative, `~`, symlink) does not change which review it is; a directory
/// that cannot be resolved is tagged by its path as given.
fn slug_in(dir: &Path, brigade_id: BrigadeId, number: i64) -> String {
    let resolved = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    slug(&scope_tag(&resolved.to_string_lossy()), brigade_id, number)
}

struct Running {
    number: i64,
    generation: u64,
    cancel: Arc<AtomicBool>,
    /// Set by the client's thread once its child has been waited for.
    finished: Arc<AtomicBool>,
}

/// The listener of a brigade's daemon.
struct Ear {
    number: i64,
    generation: u64,
    cancel: Arc<AtomicBool>,
    /// Set by the listener's thread as it returns.
    finished: Arc<AtomicBool>,
}

/// The stops in flight, per directory. A start waits for the stops that were
/// issued before it, and never for one issued after: a later stop waits for this
/// very client to end, and a client waiting for that stop would wait for itself.
#[derive(Default)]
struct Stopping {
    pending: Mutex<HashMap<PathBuf, Vec<Arc<AtomicBool>>>>,
}

impl Stopping {
    /// A stop of `dir` begins; the flag it sets when `crit stop` has returned.
    fn begin(&self, dir: &Path) -> Arc<AtomicBool> {
        let done = Arc::new(AtomicBool::new(false));
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(dir.to_path_buf())
            .or_default()
            .push(Arc::clone(&done));
        done
    }

    /// The stops of `dir` in flight now. Also forgets the ones that are done.
    fn in_flight(&self, dir: &Path) -> Vec<Arc<AtomicBool>> {
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        let Some(stops) = pending.get_mut(dir) else {
            return Vec::new();
        };
        stops.retain(|done| !done.load(Ordering::SeqCst));
        let now = stops.clone();
        if now.is_empty() {
            pending.remove(dir);
        }
        now
    }
}

/// Waits for `stops` (from [`Stopping::in_flight`]), for at most [`STOP_WAIT`]: a
/// `crit stop` that hangs does not hold a review back for good.
fn wait_for_stops(stops: &[Arc<AtomicBool>]) {
    let started = std::time::Instant::now();
    while stops.iter().any(|done| !done.load(Ordering::SeqCst)) && started.elapsed() < STOP_WAIT {
        thread::sleep(Duration::from_millis(5));
    }
}

/// How long a stop waits for the client it cancelled to be gone before it stops
/// the daemon anyway.
const CLIENT_GONE_WAIT: Duration = Duration::from_secs(3);
/// How long a start waits for a stop of its directory that is still running.
const STOP_WAIT: Duration = Duration::from_secs(15);

/// Stop the daemon in `dir` once every flag of `gone` (the client and the listener
/// that were cancelled, if there were any) says it is gone, or after
/// [`CLIENT_GONE_WAIT`].
fn stop_daemon_after(crit: &dyn Crit, dir: &Path, gone: &[Arc<AtomicBool>]) {
    let started = std::time::Instant::now();
    while gone.iter().any(|finished| !finished.load(Ordering::SeqCst))
        && started.elapsed() < CLIENT_GONE_WAIT
    {
        thread::sleep(Duration::from_millis(10));
    }
    crit.stop_daemon(dir);
}

/// [`CritHost`] over [`Crit`], one thread per client and per short command.
pub struct CritWorker {
    crit: Arc<dyn Crit>,
    browser: Arc<dyn BrowserOpener>,
    running: Arc<Mutex<HashMap<BrigadeId, Running>>>,
    /// The listener of each brigade's daemon, when no client is the ear.
    ears: Arc<Mutex<HashMap<BrigadeId, Ear>>>,
    stopping: Arc<Stopping>,
    /// The directories a daemon may be alive in, until stopped: what exit cleans.
    daemons: Mutex<HashMap<(BrigadeId, i64), PathBuf>>,
    replies: Sender<Event>,
    answers: Mutex<Receiver<Event>>,
}

/// How long exit waits for the daemons to be stopped.
const EXIT_GRACE: Duration = Duration::from_secs(5);

impl CritWorker {
    pub fn new(crit: Arc<dyn Crit>, browser: Arc<dyn BrowserOpener>) -> Self {
        let (replies, answers) = channel();
        Self {
            crit,
            browser,
            running: Arc::new(Mutex::new(HashMap::new())),
            ears: Arc::new(Mutex::new(HashMap::new())),
            stopping: Arc::new(Stopping::default()),
            daemons: Mutex::new(HashMap::new()),
            replies,
            answers: Mutex::new(answers),
        }
    }

    fn stopped(&self, brigade_id: BrigadeId, generation: u64, why: &str) -> Vec<Event> {
        vec![Event::CritClientEnded {
            brigade_id,
            generation,
            result: Err(why.to_string()),
        }]
    }
}

impl CritHost for CritWorker {
    fn start(&self, request: CritStart) -> Vec<Event> {
        let CritStart {
            brigade_id,
            number,
            version,
            generation,
            body,
            no_open,
            dir,
        } = request;
        let Some(dir) = dir else {
            return self.stopped(brigade_id, generation, "banto has no data directory");
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let finished = Arc::new(AtomicBool::new(false));
        // The client is the ear from now on.
        if let Some(ear) = self
            .ears
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&brigade_id)
        {
            ear.cancel.store(true, Ordering::SeqCst);
        }
        {
            let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(old) = running.insert(
                brigade_id,
                Running {
                    number,
                    generation,
                    cancel: Arc::clone(&cancel),
                    finished: Arc::clone(&finished),
                },
            ) {
                old.cancel.store(true, Ordering::SeqCst);
            }
        }
        self.daemons
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert((brigade_id, number), dir.clone());
        let crit = Arc::clone(&self.crit);
        let running = Arc::clone(&self.running);
        // The stops of this directory that were issued before this start: one that is
        // still running would take the daemon this client starts or joins.
        let earlier_stops = self.stopping.in_flight(&dir);
        let replies = self.replies.clone();
        let spawned = thread::Builder::new()
            .name("crit-client".to_string())
            .spawn(move || {
                wait_for_stops(&earlier_stops);
                let result = std::fs::create_dir_all(&dir)
                    .map_err(|err| format!("could not create {}: {err}", dir.display()))
                    .and_then(|()| {
                        crit.review(
                            &dir,
                            &slug_in(&dir, brigade_id, number),
                            &version_file_name(version),
                            &body,
                            no_open,
                            &cancel,
                        )
                    });
                finished.store(true, Ordering::SeqCst);
                {
                    let mut running = running.lock().unwrap_or_else(|e| e.into_inner());
                    if running
                        .get(&brigade_id)
                        .is_some_and(|current| current.generation == generation)
                    {
                        running.remove(&brigade_id);
                    }
                }
                let _ = replies.send(Event::CritClientEnded {
                    brigade_id,
                    generation,
                    result,
                });
            });
        match spawned {
            Ok(_) => Vec::new(),
            Err(err) => {
                self.running
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&brigade_id);
                self.stopped(
                    brigade_id,
                    generation,
                    &format!("could not start a thread: {err}"),
                )
            }
        }
    }

    fn listen(&self, request: CritListen) -> Vec<Event> {
        let CritListen {
            brigade_id,
            number,
            generation,
            dir,
        } = request;
        let Some(dir) = dir else {
            return vec![Event::CritListened {
                brigade_id,
                generation,
                heard: Listened::Gone,
            }];
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let finished = Arc::new(AtomicBool::new(false));
        if let Some(old) = self.ears.lock().unwrap_or_else(|e| e.into_inner()).insert(
            brigade_id,
            Ear {
                number,
                generation,
                cancel: Arc::clone(&cancel),
                finished: Arc::clone(&finished),
            },
        ) {
            old.cancel.store(true, Ordering::SeqCst);
        }
        let crit = Arc::clone(&self.crit);
        let ears = Arc::clone(&self.ears);
        let replies = self.replies.clone();
        let spawned = thread::Builder::new()
            .name("crit-listen".to_string())
            .spawn(move || {
                let mut report = |heard: Listened| {
                    let _ = replies.send(Event::CritListened {
                        brigade_id,
                        generation,
                        heard,
                    });
                };
                crit.listen(&dir, &cancel, &mut report);
                finished.store(true, Ordering::SeqCst);
                let mut ears = ears.lock().unwrap_or_else(|e| e.into_inner());
                if ears
                    .get(&brigade_id)
                    .is_some_and(|current| current.generation == generation)
                {
                    ears.remove(&brigade_id);
                }
            });
        match spawned {
            Ok(_) => Vec::new(),
            Err(_) => {
                self.ears
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&brigade_id);
                vec![Event::CritListened {
                    brigade_id,
                    generation,
                    heard: Listened::Silent("no_thread".to_string()),
                }]
            }
        }
    }

    fn stop(&self, brigade_id: BrigadeId, number: i64, dir: Option<PathBuf>) {
        let mut gone: Vec<Arc<AtomicBool>> = Vec::new();
        {
            let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
            if running
                .get(&brigade_id)
                .is_some_and(|current| current.number == number)
                && let Some(old) = running.remove(&brigade_id)
            {
                old.cancel.store(true, Ordering::SeqCst);
                gone.push(old.finished);
            }
        }
        {
            let mut ears = self.ears.lock().unwrap_or_else(|e| e.into_inner());
            if ears
                .get(&brigade_id)
                .is_some_and(|current| current.number == number)
                && let Some(ear) = ears.remove(&brigade_id)
            {
                ear.cancel.store(true, Ordering::SeqCst);
                gone.push(ear.finished);
            }
        }
        self.daemons
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&(brigade_id, number));
        if let Some(dir) = dir {
            let crit = Arc::clone(&self.crit);
            // Registered here, on the loop's thread, so that a start that follows
            // this stop in the same batch finds it pending.
            let done = self.stopping.begin(&dir);
            let flag = Arc::clone(&done);
            let spawned = thread::Builder::new()
                .name("crit-stop".to_string())
                .spawn(move || {
                    stop_daemon_after(&*crit, &dir, &gone);
                    flag.store(true, Ordering::SeqCst);
                });
            if spawned.is_err() {
                done.store(true, Ordering::SeqCst);
            }
        }
    }

    fn open_browser(&self, request: CritOpen) -> Vec<Event> {
        let CritOpen { brigade_id, dir } = request;
        let opened =
            |result: Result<(), String>| vec![Event::CritBrowserOpened { brigade_id, result }];
        let Some(dir) = dir else {
            return opened(Err("banto has no data directory".to_string()));
        };
        let crit = Arc::clone(&self.crit);
        let browser = Arc::clone(&self.browser);
        let replies = self.replies.clone();
        // `crit status` is a process of its own and may take a moment: not on the
        // loop's thread.
        let spawned = thread::Builder::new()
            .name("crit-open".to_string())
            .spawn(move || {
                let result = crit.daemon_url(&dir).and_then(|url| browser.open(&url));
                let _ = replies.send(Event::CritBrowserOpened { brigade_id, result });
            });
        match spawned {
            Ok(_) => Vec::new(),
            Err(err) => opened(Err(format!("could not start a thread: {err}"))),
        }
    }

    fn read_comments(&self, request: CritCommentsRequest) -> Vec<Event> {
        let CritCommentsRequest {
            brigade_id,
            number,
            version,
            generation,
            dir,
        } = request;
        let Some(dir) = dir else {
            return vec![Event::CritCommentsRead {
                brigade_id,
                generation,
                result: Err("banto has no data directory".to_string()),
            }];
        };
        let crit = Arc::clone(&self.crit);
        let replies = self.replies.clone();
        let spawned = thread::Builder::new()
            .name("crit-comments".to_string())
            .spawn(move || {
                let result = crit.read_comments(
                    &dir,
                    &slug_in(&dir, brigade_id, number),
                    &comments_file_name(version),
                );
                let _ = replies.send(Event::CritCommentsRead {
                    brigade_id,
                    generation,
                    result,
                });
            });
        match spawned {
            Ok(_) => Vec::new(),
            Err(err) => vec![Event::CritCommentsRead {
                brigade_id,
                generation,
                result: Err(format!("could not start a thread: {err}")),
            }],
        }
    }

    fn answers(&self) -> Vec<Event> {
        self.answers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .try_iter()
            .collect()
    }

    fn stop_all(&self) {
        let mut finished: HashMap<(BrigadeId, i64), Vec<Arc<AtomicBool>>> = HashMap::new();
        for (brigade_id, old) in self
            .running
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain()
        {
            old.cancel.store(true, Ordering::SeqCst);
            finished
                .entry((brigade_id, old.number))
                .or_default()
                .push(old.finished);
        }
        for (brigade_id, ear) in self.ears.lock().unwrap_or_else(|e| e.into_inner()).drain() {
            ear.cancel.store(true, Ordering::SeqCst);
            finished
                .entry((brigade_id, ear.number))
                .or_default()
                .push(ear.finished);
        }
        let daemons: Vec<((BrigadeId, i64), PathBuf)> = self
            .daemons
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain()
            .collect();
        let (done, stopped) = channel::<()>();
        let count = daemons.len();
        for (key, dir) in daemons {
            let crit = Arc::clone(&self.crit);
            let done = done.clone();
            let gone = finished.get(&key).cloned().unwrap_or_default();
            let _ = thread::Builder::new()
                .name("crit-stop".to_string())
                .spawn(move || {
                    stop_daemon_after(&*crit, &dir, &gone);
                    let _ = done.send(());
                });
        }
        drop(done);
        let deadline = std::time::Instant::now() + EXIT_GRACE;
        for _ in 0..count {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if stopped.recv_timeout(left).is_err() {
                break;
            }
        }
    }
}

/// A host for tests that are not about crit: nothing starts and nothing answers.
#[cfg(test)]
pub(super) struct NoCrit;

#[cfg(test)]
impl CritHost for NoCrit {
    fn start(&self, _: CritStart) -> Vec<Event> {
        Vec::new()
    }
    fn listen(&self, _: CritListen) -> Vec<Event> {
        Vec::new()
    }
    fn stop(&self, _: BrigadeId, _: i64, _: Option<PathBuf>) {}
    fn open_browser(&self, _: CritOpen) -> Vec<Event> {
        Vec::new()
    }
    fn read_comments(&self, _: CritCommentsRequest) -> Vec<Event> {
        Vec::new()
    }
    fn answers(&self) -> Vec<Event> {
        Vec::new()
    }
    fn stop_all(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use banto_core::crit::{CritComments, CritExit, Verdict};
    use std::path::Path;
    use std::sync::atomic::AtomicUsize;
    use std::time::Instant;

    /// A crit that waits for its cancel flag when `blocks`, and says `exit`
    /// otherwise; it records the directories it was asked to stop.
    struct FakeCrit {
        blocks: bool,
        reviews: AtomicUsize,
        stops: Mutex<Vec<PathBuf>>,
        /// `"client-gone"` and `"stop"` in the order they happened.
        order: Mutex<Vec<&'static str>>,
        /// The slugs the clients were started under.
        slugs: Mutex<Vec<String>>,
        /// Whether each client was started with `--no-open`.
        no_opens: Mutex<Vec<bool>>,
        /// The directories `crit status` was asked in, and what it answers.
        status_dirs: Mutex<Vec<PathBuf>>,
        url: Result<String, String>,
        /// What a listener reports as soon as it starts, in order; it then holds the
        /// ear until it is cancelled.
        heard: Mutex<Vec<Listened>>,
        listens: AtomicUsize,
        /// The beginnings and ends of stops and the starts of clients, in order.
        timeline: Mutex<Vec<&'static str>>,
        /// How long `crit stop` takes.
        stop_takes: Duration,
    }

    impl FakeCrit {
        fn new(blocks: bool) -> Arc<Self> {
            Arc::new(Self {
                blocks,
                reviews: AtomicUsize::new(0),
                stops: Mutex::new(Vec::new()),
                order: Mutex::new(Vec::new()),
                slugs: Mutex::new(Vec::new()),
                no_opens: Mutex::new(Vec::new()),
                status_dirs: Mutex::new(Vec::new()),
                url: Ok("http://localhost:41234".to_string()),
                heard: Mutex::new(Vec::new()),
                listens: AtomicUsize::new(0),
                timeline: Mutex::new(Vec::new()),
                stop_takes: Duration::ZERO,
            })
        }

        fn slow_stop(blocks: bool, takes: Duration) -> Arc<Self> {
            let mut fake = Arc::try_unwrap(Self::new(blocks)).ok().unwrap();
            fake.stop_takes = takes;
            Arc::new(fake)
        }
    }

    impl Crit for FakeCrit {
        fn review(
            &self,
            dir: &Path,
            slug: &str,
            file_name: &str,
            body: &str,
            no_open: bool,
            cancel: &AtomicBool,
        ) -> Result<CritExit, String> {
            self.timeline.lock().unwrap().push("client-starts");
            self.no_opens.lock().unwrap().push(no_open);
            self.reviews.fetch_add(1, Ordering::SeqCst);
            self.slugs.lock().unwrap().push(slug.to_string());
            std::fs::write(dir.join(file_name), body).map_err(|e| e.to_string())?;
            if self.blocks {
                let started = Instant::now();
                while !cancel.load(Ordering::SeqCst) {
                    assert!(started.elapsed() < Duration::from_secs(20), "never stopped");
                    thread::sleep(Duration::from_millis(5));
                }
                // Killing and waiting for a child takes a moment.
                thread::sleep(Duration::from_millis(150));
                self.order.lock().unwrap().push("client-gone");
                return Ok(CritExit {
                    code: None,
                    stderr: String::new(),
                });
            }
            Ok(CritExit {
                code: Some(0),
                stderr: format!("approved: true\n{slug}"),
            })
        }

        fn read_comments(&self, _: &Path, _: &str, out_name: &str) -> Result<CritComments, String> {
            Ok(CritComments {
                count: 2,
                path: Some(PathBuf::from(out_name)),
            })
        }

        fn stop_daemon(&self, dir: &Path) {
            self.order.lock().unwrap().push("stop");
            self.timeline.lock().unwrap().push("stop-begins");
            thread::sleep(self.stop_takes);
            self.stops.lock().unwrap().push(dir.to_path_buf());
            self.timeline.lock().unwrap().push("stop-returned");
        }

        fn listen(&self, _: &Path, cancel: &AtomicBool, report: &mut dyn FnMut(Listened)) {
            self.listens.fetch_add(1, Ordering::SeqCst);
            self.order.lock().unwrap().push("listening");
            let heard: Vec<Listened> = self.heard.lock().unwrap().drain(..).collect();
            for heard in heard {
                report(heard);
            }
            let started = Instant::now();
            while !cancel.load(Ordering::SeqCst) {
                assert!(
                    started.elapsed() < Duration::from_secs(20),
                    "never cancelled"
                );
                thread::sleep(Duration::from_millis(5));
            }
            thread::sleep(Duration::from_millis(100));
            self.order.lock().unwrap().push("listener-gone");
        }

        fn daemon_url(&self, dir: &Path) -> Result<String, String> {
            self.status_dirs.lock().unwrap().push(dir.to_path_buf());
            self.url.clone()
        }
    }

    /// Records the addresses it was asked to open.
    struct FakeBrowser {
        opened: Mutex<Vec<String>>,
        fail: bool,
    }

    impl FakeBrowser {
        fn new(fail: bool) -> Arc<Self> {
            Arc::new(Self {
                opened: Mutex::new(Vec::new()),
                fail,
            })
        }
    }

    impl BrowserOpener for FakeBrowser {
        fn open(&self, url: &str) -> Result<(), String> {
            self.opened.lock().unwrap().push(url.to_string());
            if self.fail {
                Err("no opener".to_string())
            } else {
                Ok(())
            }
        }
    }

    fn worker_of(fake: Arc<FakeCrit>) -> CritWorker {
        CritWorker::new(fake, FakeBrowser::new(false))
    }

    fn wait_for(worker: &CritWorker, count: usize) -> Vec<Event> {
        let started = Instant::now();
        let mut seen = Vec::new();
        while seen.len() < count {
            assert!(
                started.elapsed() < Duration::from_secs(20),
                "no answer: {seen:?}"
            );
            seen.extend(worker.answers());
            thread::sleep(Duration::from_millis(5));
        }
        seen
    }

    fn start(
        brigade_id: BrigadeId,
        number: i64,
        generation: u64,
        dir: Option<PathBuf>,
    ) -> CritStart {
        CritStart {
            brigade_id,
            number,
            version: 3,
            generation,
            body: "body\n".to_string(),
            no_open: false,
            dir,
        }
    }

    #[test]
    fn a_client_started_by_banto_is_told_not_to_open_a_tab_and_the_key_s_is_not() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("plans").join("5-2");
        let fake = FakeCrit::new(false);
        let worker = worker_of(Arc::clone(&fake));
        worker.start(start(5, 2, 1, Some(dir.clone())));
        wait_for(&worker, 1);
        worker.start(CritStart {
            no_open: true,
            ..start(5, 2, 2, Some(dir))
        });
        wait_for(&worker, 1);
        assert_eq!(*fake.no_opens.lock().unwrap(), vec![false, true]);
    }

    #[test]
    fn a_client_writes_the_version_in_the_plan_directory_and_its_end_comes_back_with_its_generation()
     {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("plans").join("5-2");
        let worker = worker_of(FakeCrit::new(false));
        assert!(worker.start(start(5, 2, 7, Some(dir.clone()))).is_empty());
        let events = wait_for(&worker, 1);
        assert!(matches!(
            &events[0],
            Event::CritClientEnded { brigade_id: 5, generation: 7, result: Ok(exit) }
                if exit.code == Some(0) && exit.stderr.starts_with("approved: true\nbanto-")
                && exit.stderr.ends_with("-5-2")
        ));
        assert_eq!(
            std::fs::read_to_string(dir.join("v3.md")).unwrap(),
            "body\n"
        );
    }

    #[test]
    fn the_review_is_named_by_the_data_directory_as_well_as_the_brigade_and_plan() {
        let tmp = tempfile::tempdir().unwrap();
        let slug_in_dir = |data: &str| {
            let fake = FakeCrit::new(false);
            let worker = worker_of(fake.clone());
            let dir = tmp.path().join(data).join("plans").join("1-1");
            worker.start(start(1, 1, 1, Some(dir)));
            wait_for(&worker, 1);
            let slugs = fake.slugs.lock().unwrap().clone();
            assert_eq!(slugs.len(), 1);
            slugs[0].clone()
        };
        // Two data directories that both have a first brigade's first Plan.
        let one = slug_in_dir("one");
        let two = slug_in_dir("two");
        assert_ne!(one, two);
        for slug in [&one, &two] {
            assert!(
                slug.starts_with("banto-") && slug.ends_with("-1-1"),
                "{slug}"
            );
        }
        // And the same directory is the same review again.
        assert_eq!(one, slug_in_dir("one"));
    }

    #[test]
    fn the_daemon_is_stopped_only_after_the_client_that_may_be_starting_it_is_gone() {
        let tmp = tempfile::tempdir().unwrap();
        let fake = FakeCrit::new(true);
        let worker = worker_of(fake.clone());
        let dir = tmp.path().join("p");
        worker.start(start(1, 4, 1, Some(dir.clone())));
        worker.stop(1, 4, Some(dir));
        let started = Instant::now();
        while fake.stops.lock().unwrap().is_empty() {
            assert!(started.elapsed() < Duration::from_secs(20));
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(*fake.order.lock().unwrap(), vec!["client-gone", "stop"]);
    }

    #[test]
    fn exit_waits_for_the_clients_before_it_stops_their_daemons() {
        let tmp = tempfile::tempdir().unwrap();
        let fake = FakeCrit::new(true);
        let worker = worker_of(fake.clone());
        worker.start(start(1, 4, 1, Some(tmp.path().join("p"))));
        thread::sleep(Duration::from_millis(50));
        worker.stop_all();
        assert_eq!(*fake.order.lock().unwrap(), vec!["client-gone", "stop"]);
    }

    #[test]
    fn a_second_start_for_the_brigade_ends_the_first_client_and_both_ends_are_reported() {
        let tmp = tempfile::tempdir().unwrap();
        let fake = FakeCrit::new(true);
        let worker = worker_of(fake.clone());
        worker.start(start(1, 1, 1, Some(tmp.path().join("a"))));
        worker.start(start(1, 1, 2, Some(tmp.path().join("a"))));
        let events = wait_for(&worker, 1);
        assert!(
            matches!(
                &events[0],
                Event::CritClientEnded { generation: 1, result: Ok(exit), .. } if exit.code.is_none()
            ),
            "the replaced client ended first: {events:?}"
        );
        worker.stop_all();
        let events = wait_for(&worker, 1);
        assert!(matches!(
            &events[0],
            Event::CritClientEnded { generation: 2, .. }
        ));
    }

    #[test]
    fn stop_ends_only_the_client_of_that_plan_and_runs_crit_stop_in_its_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let fake = FakeCrit::new(true);
        let worker = worker_of(fake.clone());
        let dir = tmp.path().join("p");
        worker.start(start(1, 4, 1, Some(dir.clone())));
        // Another Plan's number: the running client is not touched.
        worker.stop(1, 9, None);
        thread::sleep(Duration::from_millis(100));
        assert!(worker.answers().is_empty());
        worker.stop(1, 4, Some(dir.clone()));
        let events = wait_for(&worker, 1);
        assert!(matches!(
            &events[0],
            Event::CritClientEnded { generation: 1, .. }
        ));
        let started = Instant::now();
        while fake.stops.lock().unwrap().is_empty() {
            assert!(started.elapsed() < Duration::from_secs(20));
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(*fake.stops.lock().unwrap(), vec![dir]);
    }

    #[test]
    fn exit_stops_every_daemon_that_was_started_and_not_stopped() {
        let tmp = tempfile::tempdir().unwrap();
        let fake = FakeCrit::new(false);
        let worker = worker_of(fake.clone());
        worker.start(start(1, 1, 1, Some(tmp.path().join("one"))));
        worker.start(start(2, 1, 1, Some(tmp.path().join("two"))));
        wait_for(&worker, 2);
        worker.stop(2, 1, None);
        worker.stop_all();
        assert_eq!(*fake.stops.lock().unwrap(), vec![tmp.path().join("one")]);
    }

    #[test]
    fn a_start_without_a_data_directory_answers_at_once_and_runs_nothing() {
        let fake = FakeCrit::new(false);
        let worker = worker_of(fake.clone());
        let at_once = worker.start(start(1, 1, 3, None));
        assert!(matches!(
            &at_once[0],
            Event::CritClientEnded {
                generation: 3,
                result: Err(_),
                ..
            }
        ));
        assert_eq!(fake.reviews.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn opening_the_browser_asks_crit_in_the_plan_directory_and_starts_no_client() {
        let tmp = tempfile::tempdir().unwrap();
        let fake = FakeCrit::new(false);
        let browser = FakeBrowser::new(false);
        let worker = CritWorker::new(fake.clone(), browser.clone());
        let dir = tmp.path().join("5-2");
        let at_once = worker.open_browser(CritOpen {
            brigade_id: 5,
            dir: Some(dir.clone()),
        });
        assert!(at_once.is_empty());
        let events = wait_for(&worker, 1);
        assert!(matches!(
            &events[0],
            Event::CritBrowserOpened {
                brigade_id: 5,
                result: Ok(())
            }
        ));
        assert_eq!(*fake.status_dirs.lock().unwrap(), vec![dir]);
        assert_eq!(*browser.opened.lock().unwrap(), ["http://localhost:41234"]);
        assert_eq!(
            fake.reviews.load(Ordering::SeqCst),
            0,
            "no client was started"
        );
        assert!(fake.stops.lock().unwrap().is_empty());
    }

    #[test]
    fn a_crit_with_no_address_opens_nothing_and_a_browser_that_fails_says_so() {
        let tmp = tempfile::tempdir().unwrap();
        let mut no_daemon = FakeCrit::new(false);
        Arc::get_mut(&mut no_daemon).unwrap().url = Err("not running".to_string());
        let browser = FakeBrowser::new(false);
        let worker = CritWorker::new(no_daemon, browser.clone());
        worker.open_browser(CritOpen {
            brigade_id: 1,
            dir: Some(tmp.path().to_path_buf()),
        });
        let events = wait_for(&worker, 1);
        assert!(matches!(
            &events[0],
            Event::CritBrowserOpened { result: Err(why), .. } if why == "not running"
        ));
        assert!(browser.opened.lock().unwrap().is_empty());

        let worker = CritWorker::new(FakeCrit::new(false), FakeBrowser::new(true));
        worker.open_browser(CritOpen {
            brigade_id: 1,
            dir: Some(tmp.path().to_path_buf()),
        });
        let events = wait_for(&worker, 1);
        assert!(matches!(
            &events[0],
            Event::CritBrowserOpened { result: Err(why), .. } if why == "no opener"
        ));

        let at_once = worker.open_browser(CritOpen {
            brigade_id: 1,
            dir: None,
        });
        assert!(matches!(
            &at_once[0],
            Event::CritBrowserOpened { result: Err(_), .. }
        ));
    }

    #[test]
    fn comments_are_read_in_the_plan_directory_under_a_name_per_version() {
        let tmp = tempfile::tempdir().unwrap();
        let worker = worker_of(FakeCrit::new(false));
        worker.read_comments(CritCommentsRequest {
            brigade_id: 1,
            number: 2,
            version: 3,
            generation: 4,
            dir: Some(tmp.path().to_path_buf()),
        });
        let events = wait_for(&worker, 1);
        assert!(matches!(
            &events[0],
            Event::CritCommentsRead { generation: 4, result: Ok(c), .. }
                if c.count == 2 && c.path.as_deref() == Some(Path::new("comments-v3.json"))
        ));
    }

    fn listen_request(
        brigade_id: BrigadeId,
        number: i64,
        generation: u64,
        dir: &Path,
    ) -> CritListen {
        CritListen {
            brigade_id,
            number,
            generation,
            dir: Some(dir.to_path_buf()),
        }
    }

    fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
        let started = Instant::now();
        while !done() {
            assert!(started.elapsed() < Duration::from_secs(20), "{what}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_listener_reports_every_finish_it_hears_in_order_with_its_generation() {
        let tmp = tempfile::tempdir().unwrap();
        let fake = FakeCrit::new(false);
        *fake.heard.lock().unwrap() = vec![
            Listened::Attached,
            Listened::Heard(Verdict::Rejected),
            Listened::Heard(Verdict::Approved),
        ];
        let worker = worker_of(fake.clone());
        assert!(
            worker
                .listen(listen_request(1, 4, 9, tmp.path()))
                .is_empty()
        );
        let events = wait_for(&worker, 3);
        let heard: Vec<(u64, Listened)> = events
            .into_iter()
            .map(|event| match event {
                Event::CritListened {
                    brigade_id: 1,
                    generation,
                    heard,
                } => (generation, heard),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(
            heard,
            vec![
                (9, Listened::Attached),
                (9, Listened::Heard(Verdict::Rejected)),
                (9, Listened::Heard(Verdict::Approved)),
            ]
        );
        worker.stop_all();
    }

    #[test]
    fn starting_a_client_cancels_the_listener() {
        let tmp = tempfile::tempdir().unwrap();
        let fake = FakeCrit::new(false);
        let worker = worker_of(fake.clone());
        worker.listen(listen_request(1, 4, 2, tmp.path()));
        wait_until("the listener runs", || {
            fake.listens.load(Ordering::SeqCst) == 1
        });
        worker.start(start(1, 4, 3, Some(tmp.path().to_path_buf())));
        wait_until("the listener is cancelled", || {
            fake.order.lock().unwrap().contains(&"listener-gone")
        });
        // A second brigade's listener is not touched by the first one's start.
        worker.listen(listen_request(2, 1, 4, tmp.path()));
        worker.start(start(1, 4, 5, Some(tmp.path().to_path_buf())));
        thread::sleep(Duration::from_millis(250));
        assert_eq!(
            fake.order
                .lock()
                .unwrap()
                .iter()
                .filter(|what| **what == "listener-gone")
                .count(),
            1
        );
        worker.stop_all();
    }

    #[test]
    fn a_stop_cancels_the_listener_before_crit_stop_runs() {
        let tmp = tempfile::tempdir().unwrap();
        let fake = FakeCrit::new(false);
        let worker = worker_of(fake.clone());
        worker.listen(listen_request(1, 4, 2, tmp.path()));
        wait_until("the listener runs", || {
            fake.listens.load(Ordering::SeqCst) == 1
        });
        worker.stop(1, 4, Some(tmp.path().to_path_buf()));
        wait_until("crit stop ran", || !fake.stops.lock().unwrap().is_empty());
        let order = fake.order.lock().unwrap().clone();
        let gone = order.iter().position(|w| *w == "listener-gone").unwrap();
        let stop = order.iter().position(|w| *w == "stop").unwrap();
        assert!(gone < stop, "{order:?}");
    }

    #[test]
    fn a_stop_for_another_plan_leaves_the_listener() {
        let tmp = tempfile::tempdir().unwrap();
        let fake = FakeCrit::new(false);
        let worker = worker_of(fake.clone());
        worker.listen(listen_request(1, 4, 2, tmp.path()));
        wait_until("the listener runs", || {
            fake.listens.load(Ordering::SeqCst) == 1
        });
        worker.stop(1, 9, None);
        thread::sleep(Duration::from_millis(250));
        assert!(!fake.order.lock().unwrap().contains(&"listener-gone"));
        worker.stop_all();
    }

    #[test]
    fn in_one_directory_a_start_begins_only_after_the_stop_before_it_returned() {
        let tmp = tempfile::tempdir().unwrap();
        let fake = FakeCrit::slow_stop(false, Duration::from_millis(300));
        let worker = worker_of(fake.clone());
        let dir = tmp.path().join("p");
        std::fs::create_dir_all(&dir).unwrap();
        worker.stop(1, 4, Some(dir.clone()));
        worker.start(start(1, 4, 2, Some(dir)));
        wait_until("the client ran", || {
            fake.reviews.load(Ordering::SeqCst) == 1
        });
        assert_eq!(
            *fake.timeline.lock().unwrap(),
            vec!["stop-begins", "stop-returned", "client-starts"],
            "the stop was done first"
        );
        // Another directory does not wait for it.
        let other = FakeCrit::slow_stop(false, Duration::from_millis(600));
        let worker = worker_of(other.clone());
        let a = tmp.path().join("a");
        let b = tmp.path().join("b");
        worker.stop(1, 4, Some(a));
        let at = Instant::now();
        worker.start(start(2, 1, 1, Some(b)));
        wait_until("the other client ran", || {
            other.reviews.load(Ordering::SeqCst) == 1
        });
        assert!(
            at.elapsed() < Duration::from_millis(500),
            "{:?}",
            at.elapsed()
        );
    }
}
