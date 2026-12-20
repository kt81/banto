//! The listener: the ear banto keeps on a crit daemon it started, after the
//! daemon's first Finish, when no `crit plan` client waits on it
//! (`banto_core::crit`, `docs/requirements/the-emporium-hosted-panes.md`).
//!
//! It holds `GET /api/wait-for-event` on the daemon, which answers the next Finish
//! to whoever asks and starts no round. Over a raw `TcpStream` and `serde_json`,
//! with no HTTP client crate: crit 0.25.1 answers HTTP/1.0 with a `Content-Length`,
//! no `Transfer-Encoding`, and closes after the body, so reading to the end of the
//! stream is the whole of a response (measured, Windows; HTTP/1.1 with
//! `Connection: close` gave the same shape).
//!
//! What it never does:
//!
//! - Keep a port. Every connect asks `crit status --json` in the Plan's own
//!   directory first. Another daemon may hold the port a stopped one had.
//! - Read a stopped daemon from a refused connection. A daemon that `crit stop` is
//!   ending still accepts for about two seconds and then answers nothing (measured:
//!   a new `/api/health` timed out in 5 of 6 trials, one was reset). Only
//!   `crit status` saying `running: false` is "gone"; a connection that fails is "no
//!   verdict", and `status` is asked.
//! - Treat a reset, a 504 or the end of the stream as a verdict. The request that
//!   `crit stop` interrupts ends in a reset.
//! - Request again on a read timeout. The socket's short read timeout only gives the
//!   cancel flag a turn; a second request while the first is held would be a second
//!   waiter, and both get the same Finish.
//! - Keep or log the body. It holds the operator's comment text; only `approved` is
//!   read from it ([`banto_core::crit::read_finish_event`]).
//!
//! After a Finish it connects again first and reports second, so that the next
//! Finish has an ear by the time the first one is acted on.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use banto_core::crit::{
    DaemonState, FinishRead, Listened, Verdict, read_finish_event, read_health,
};

/// What bounds a listener's patience. Production values in [`Timing::default`]; the
/// tests use short ones.
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// How long a connect may take.
    pub connect: Duration,
    /// How long the whole of a `/api/health` exchange may take. The same figure
    /// bounds a request sent to a daemon that is stopping, which accepts and says
    /// nothing.
    pub health: Duration,
    /// The socket's read timeout while a wait request is held: only how often the
    /// cancel flag is looked at.
    pub poll: Duration,
    /// The pause between two attempts that ended with no verdict.
    pub retry_pause: Duration,
    /// How long `crit status` is asked, again and again, before a daemon is
    /// connected to after a client's end or a request that ended with no verdict.
    /// A daemon `crit stop` is ending says it runs for up to 0.08 s and not any more
    /// at 0.24 s (measured), while it still accepts connections and answers none:
    /// one `running` proves nothing, one `not running` proves the daemon is gone.
    pub settle: Duration,
    /// The pause between two of those questions.
    pub status_every: Duration,
    /// An attempt that ended with no verdict sooner than this after it was made counts
    /// toward [`Timing::max_quick_failures`]; one that held longer proves the daemon
    /// is listenable and clears the count.
    pub quick: Duration,
    /// How many quick failures in a row make the daemon one that cannot be listened
    /// to (it runs, `crit status` says so, and it does not answer).
    pub max_quick_failures: u32,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(2),
            health: Duration::from_secs(2),
            poll: Duration::from_millis(100),
            retry_pause: Duration::from_millis(250),
            settle: Duration::from_secs(1),
            status_every: Duration::from_millis(100),
            quick: Duration::from_secs(5),
            max_quick_failures: 5,
        }
    }
}

/// More than this from a daemon is not a Finish.
const MAX_RESPONSE_BYTES: usize = 1024 * 1024;

/// Listens until `cancel` is set (nothing is reported then) or the daemon cannot be
/// listened to any more (`Gone`, `CannotListen` or `Silent`, once, and then it
/// returns).
///
/// `ask_status` runs `crit status --json` in the Plan's directory and reads its
/// answer. `report` is called from this thread, in order: `Attached` once, as soon
/// as the first wait request is held, then one `Heard` for each Finish, each after
/// the request for the next has been made.
pub fn listen(
    ask_status: &mut dyn FnMut() -> DaemonState,
    cancel: &AtomicBool,
    timing: Timing,
    report: &mut dyn FnMut(Listened),
) {
    let mut first = true;
    // Before a daemon is connected to the first time and after a request that ended
    // with no verdict, `status` is asked for `timing.settle`; after a Finish the
    // next request is made at once, since a daemon that just answered lives.
    let mut settle = true;
    let mut pending: Option<Verdict> = None;
    let mut quick_failures = 0u32;
    let flush = |report: &mut dyn FnMut(Listened), pending: &mut Option<Verdict>| {
        if let Some(verdict) = pending.take() {
            report(Listened::Heard(verdict));
        }
    };
    loop {
        if cancel.load(Ordering::SeqCst) {
            return;
        }
        let state = if settle {
            settled_status(ask_status, cancel, timing)
        } else {
            ask_status()
        };
        if cancel.load(Ordering::SeqCst) {
            return;
        }
        let port = match state {
            DaemonState::Running(port) => port,
            DaemonState::Stopped => {
                flush(report, &mut pending);
                report(Listened::Gone);
                return;
            }
            DaemonState::Unreadable => {
                quick_failures += 1;
                if quick_failures >= timing.max_quick_failures {
                    flush(report, &mut pending);
                    report(Listened::Silent("status_unreadable".to_string()));
                    return;
                }
                pause(cancel, timing.retry_pause);
                continue;
            }
        };
        let attempted = Instant::now();
        let held = match connect_and_ask(port, cancel, timing) {
            Connected::Held(stream) => stream,
            Connected::Cancelled => return,
            Connected::Cannot(why) => {
                flush(report, &mut pending);
                report(Listened::CannotListen(why));
                return;
            }
            Connected::NoAnswer => {
                quick_failures += 1;
                if quick_failures >= timing.max_quick_failures {
                    // `status` says it runs and it answers nothing, again and again:
                    // that proves neither that it lives nor that it is gone.
                    flush(report, &mut pending);
                    report(Listened::Silent("no_answer".to_string()));
                    return;
                }
                pause(cancel, timing.retry_pause);
                continue;
            }
        };
        if first {
            first = false;
            report(Listened::Attached);
        }
        flush(report, &mut pending);
        match read_event(held, cancel, timing) {
            Event::Cancelled => return,
            Event::Verdict(verdict) => {
                quick_failures = 0;
                settle = false;
                pending = Some(verdict);
            }
            Event::Unreadable(why) => {
                report(Listened::CannotListen(why));
                return;
            }
            Event::NoVerdict => {
                settle = true;
                if attempted.elapsed() >= timing.quick {
                    quick_failures = 0;
                } else {
                    quick_failures += 1;
                    if quick_failures >= timing.max_quick_failures {
                        report(Listened::Silent("no_answer".to_string()));
                        return;
                    }
                }
                pause(cancel, timing.retry_pause);
            }
        }
    }
}

/// Asks `status` for `timing.settle`, and returns at once when it says the daemon is
/// stopped: that is the only proof of it, while `running` proves nothing for as long
/// as a daemon that is being stopped keeps saying so. `Unreadable` when no answer
/// could be read.
fn settled_status(
    ask_status: &mut dyn FnMut() -> DaemonState,
    cancel: &AtomicBool,
    timing: Timing,
) -> DaemonState {
    let end = Instant::now() + timing.settle;
    let mut last = DaemonState::Unreadable;
    loop {
        match ask_status() {
            DaemonState::Stopped => return DaemonState::Stopped,
            DaemonState::Running(port) => last = DaemonState::Running(port),
            DaemonState::Unreadable => {}
        }
        if cancel.load(Ordering::SeqCst) || Instant::now() >= end {
            return last;
        }
        pause(cancel, timing.status_every);
    }
}

/// Sleeps `total`, giving the cancel flag a look every few milliseconds.
fn pause(cancel: &AtomicBool, total: Duration) {
    let end = Instant::now() + total;
    while Instant::now() < end && !cancel.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(10).min(total));
    }
}

enum Connected {
    /// The handshake passed and the wait request is sent; the stream holds it.
    Held(TcpStream),
    Cancelled,
    /// The daemon answered and it is not one this build listens to.
    Cannot(String),
    /// Refused, timed out, reset, or an answer that says nothing: ask `status`.
    NoAnswer,
}

/// `GET /api/health` on a connection of its own, then `GET /api/wait-for-event` on
/// another, which is sent and kept.
fn connect_and_ask(port: u16, cancel: &AtomicBool, timing: Timing) -> Connected {
    let Some(mut health) = connect(port, timing.connect) else {
        return Connected::NoAnswer;
    };
    let Some(answer) = exchange(&mut health, "/api/health", cancel, timing.health) else {
        return if cancel.load(Ordering::SeqCst) {
            Connected::Cancelled
        } else {
            Connected::NoAnswer
        };
    };
    drop(health);
    let Some(status) = answer.status else {
        return Connected::NoAnswer;
    };
    if let Err(why) = read_health(status, &answer.body) {
        return Connected::Cannot(why);
    }
    if cancel.load(Ordering::SeqCst) {
        return Connected::Cancelled;
    }
    let Some(mut wait) = connect(port, timing.connect) else {
        return Connected::NoAnswer;
    };
    if wait
        .write_all(request("/api/wait-for-event").as_bytes())
        .is_err()
    {
        return Connected::NoAnswer;
    }
    let _ = wait.set_read_timeout(Some(timing.poll));
    Connected::Held(wait)
}

fn request(path: &str) -> String {
    format!(
        "GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nAccept: application/json\r\n\r\n"
    )
}

fn connect(port: u16, within: Duration) -> Option<TcpStream> {
    let addrs: Vec<SocketAddr> = ("localhost", port).to_socket_addrs().ok()?.collect();
    addrs
        .into_iter()
        .find_map(|addr| TcpStream::connect_timeout(&addr, within).ok())
}

/// One response, as far as it was read.
struct Answer {
    /// `None` when no status line came.
    status: Option<u16>,
    body: String,
    /// The `Content-Length` header, when there was one: a body shorter than it was
    /// cut by a close, and is no answer.
    declared: Option<usize>,
    chunked: bool,
}

/// Sends `GET path` on `stream` and reads the answer to its end, within `within`.
/// `None` for a stream that failed before an answer, or a cancel.
fn exchange(
    stream: &mut TcpStream,
    path: &str,
    cancel: &AtomicBool,
    within: Duration,
) -> Option<Answer> {
    stream.write_all(request(path).as_bytes()).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(50)));
    let deadline = Instant::now() + within;
    read_answer(stream, cancel, Some(deadline))
}

/// Reads to the end of the stream. A read timeout is only a look at `cancel` and
/// `deadline`; the request is never made again.
fn read_answer(
    stream: &mut TcpStream,
    cancel: &AtomicBool,
    deadline: Option<Instant>,
) -> Option<Answer> {
    let mut raw: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        if cancel.load(Ordering::SeqCst) {
            return None;
        }
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            return None;
        }
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                raw.extend_from_slice(&chunk[..n]);
                // A server that keeps the connection open after a complete body is
                // not waited for (crit closes; a proxy in front of it might not).
                if complete(&raw) {
                    break;
                }
                if raw.len() > MAX_RESPONSE_BYTES {
                    return Some(Answer {
                        status: Some(200),
                        body: String::new(),
                        declared: None,
                        chunked: true,
                    });
                }
            }
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            // A reset says nothing about the daemon: it is what `crit stop` does to
            // a held request.
            Err(_) => return None,
        }
    }
    Some(parse_answer(&raw))
}

/// Whether `raw` holds a header and a body of the length the header declares.
fn complete(raw: &[u8]) -> bool {
    let answer = parse_answer(raw);
    answer.status.is_some() && answer.declared.is_some_and(|d| answer.body.len() >= d)
}

fn parse_answer(raw: &[u8]) -> Answer {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|at| (&raw[..at], &raw[at + 4..]));
    let Some((head, body)) = split else {
        return Answer {
            status: None,
            body: String::new(),
            declared: None,
            chunked: false,
        };
    };
    let head = String::from_utf8_lossy(head);
    let mut lines = head.lines();
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok());
    let mut declared = None;
    let mut chunked = false;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        match name.trim().to_ascii_lowercase().as_str() {
            "content-length" => declared = value.trim().parse::<usize>().ok(),
            "transfer-encoding" => chunked = value.trim().eq_ignore_ascii_case("chunked"),
            _ => {}
        }
    }
    Answer {
        status,
        body: String::from_utf8_lossy(body).into_owned(),
        declared,
        chunked,
    }
}

enum Event {
    Verdict(Verdict),
    NoVerdict,
    /// A 200 that is no Finish this build reads.
    Unreadable(String),
    Cancelled,
}

/// Holds the wait request until its answer, with no deadline: the request is
/// silent for as long as the operator is reviewing (130 s and longer, measured).
fn read_event(mut stream: TcpStream, cancel: &AtomicBool, timing: Timing) -> Event {
    let _ = stream.set_read_timeout(Some(timing.poll));
    let Some(answer) = read_answer(&mut stream, cancel, None) else {
        return if cancel.load(Ordering::SeqCst) {
            Event::Cancelled
        } else {
            Event::NoVerdict
        };
    };
    let Some(status) = answer.status else {
        return Event::NoVerdict;
    };
    if answer.chunked {
        return Event::Unreadable("chunked_reply".to_string());
    }
    if answer
        .declared
        .is_some_and(|declared| answer.body.len() < declared)
    {
        return Event::NoVerdict;
    }
    match read_finish_event(status, &answer.body) {
        FinishRead::Verdict(verdict) => Event::Verdict(verdict),
        FinishRead::NoVerdict => Event::NoVerdict,
        FinishRead::Unreadable(_) => Event::Unreadable("unreadable_reply".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::sync::{Arc, Mutex};

    fn quick() -> Timing {
        Timing {
            connect: Duration::from_millis(500),
            health: Duration::from_millis(400),
            poll: Duration::from_millis(20),
            retry_pause: Duration::from_millis(10),
            settle: Duration::from_millis(60),
            status_every: Duration::from_millis(10),
            quick: Duration::from_secs(5),
            max_quick_failures: 3,
        }
    }

    const HEALTH_OK: &str = r#"{"api_version":1,"browser_clients":false,"status":"ok"}"#;

    fn finish(approved: bool) -> String {
        let content = format!(
            "{{\"approved\":{approved},\"comments\":[{{\"body\":\"{}\"}}]}}",
            "x".repeat(1200)
        );
        serde_json::json!({"type": "finish", "filename": "", "content": content}).to_string()
    }

    fn response(status: &str, body: &str) -> String {
        format!(
            "HTTP/1.0 {status}\r\nContent-Length: {}\r\nContent-Type: application/json\r\n\r\n{body}",
            body.len()
        )
    }

    /// A stand-in daemon: each accepted connection reads its request line and is
    /// handled by `serve`, which is told the path and the stream.
    struct Daemon {
        port: u16,
        requests: Arc<Mutex<Vec<String>>>,
    }

    /// How many wait requests the stand-in has read, once it has read `at_least` of
    /// them or `within` has passed. The stand-in records a request on its own thread,
    /// so a request the listener has written is not in the list yet when the listener
    /// reports; a count taken at that moment is a race, one taken here is not.
    fn waits_seen(requests: &Mutex<Vec<String>>, at_least: usize, within: Duration) -> usize {
        let end = Instant::now() + within;
        loop {
            let count = requests
                .lock()
                .unwrap()
                .iter()
                .filter(|path| *path == "/api/wait-for-event")
                .count();
            if count >= at_least || Instant::now() >= end {
                return count;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn daemon(mut serve: impl FnMut(&str, usize, TcpStream) + Send + 'static) -> Daemon {
        let listener = TcpListener::bind("localhost:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&requests);
        std::thread::spawn(move || {
            let mut n = 0;
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut buf = [0u8; 2048];
                let got = stream.read(&mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..got]).into_owned();
                let path = head
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("")
                    .to_string();
                seen.lock().unwrap().push(path.clone());
                n += 1;
                serve(&path, n, stream);
            }
        });
        Daemon { port, requests }
    }

    /// Runs the listener on a thread and sends what it reports.
    fn run(
        port: u16,
        timing: Timing,
    ) -> (
        mpsc::Receiver<Listened>,
        Arc<AtomicBool>,
        std::thread::JoinHandle<()>,
    ) {
        run_with(Box::new(move || DaemonState::Running(port)), timing)
    }

    fn run_with(
        mut status: Box<dyn FnMut() -> DaemonState + Send>,
        timing: Timing,
    ) -> (
        mpsc::Receiver<Listened>,
        Arc<AtomicBool>,
        std::thread::JoinHandle<()>,
    ) {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        let handle = std::thread::spawn(move || {
            listen(&mut *status, &flag, timing, &mut |heard| {
                let _ = tx.send(heard);
            });
        });
        (rx, cancel, handle)
    }

    fn next(rx: &mpsc::Receiver<Listened>) -> Listened {
        rx.recv_timeout(Duration::from_secs(10))
            .expect("the listener reports")
    }

    #[test]
    fn a_long_body_is_read_to_its_end_and_the_next_request_is_made_before_it_is_reported() {
        // Each wait request is answered with a finish of ~1.3 KB, then closed; the
        // second is held. `Heard` comes only after the second request is in.
        let finish_true = finish(true);
        let finish_false = finish(false);
        let held = Arc::new(Mutex::new(Vec::<TcpStream>::new()));
        let keep = Arc::clone(&held);
        let mut waits = 0;
        let daemon = daemon(move |path, _n, mut stream| match path {
            "/api/health" => {
                let _ = stream.write_all(response("200 OK", HEALTH_OK).as_bytes());
            }
            "/api/wait-for-event" => {
                waits += 1;
                match waits {
                    1 => {
                        let _ = stream.write_all(response("200 OK", &finish_false).as_bytes());
                    }
                    2 => {
                        let _ = stream.write_all(response("200 OK", &finish_true).as_bytes());
                    }
                    _ => keep.lock().unwrap().push(stream),
                }
            }
            _ => {}
        });
        // The observation is made on the listener's own thread, inside the report: a
        // listener that reports before it has written the next request stays there
        // for the whole wait and the stand-in never sees one. One that wrote it first
        // is read by the stand-in within milliseconds.
        let (tx, rx) = mpsc::channel();
        let (seen_tx, seen_rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        let requests = Arc::clone(&daemon.requests);
        let port = daemon.port;
        let handle = std::thread::spawn(move || {
            let mut status = move || DaemonState::Running(port);
            listen(&mut status, &flag, quick(), &mut |heard| {
                if matches!(heard, Listened::Heard(_)) {
                    let _ = seen_tx.send(waits_seen(&requests, 2, Duration::from_secs(2)));
                }
                let _ = tx.send(heard);
            });
        });
        assert_eq!(next(&rx), Listened::Attached);
        assert_eq!(next(&rx), Listened::Heard(Verdict::Rejected));
        assert_eq!(
            seen_rx.recv_timeout(Duration::from_secs(10)).unwrap(),
            2,
            "the request for the next Finish was made before the first was reported"
        );
        assert_eq!(next(&rx), Listened::Heard(Verdict::Approved));
        cancel.store(true, Ordering::SeqCst);
        handle.join().unwrap();
        assert!(rx.try_recv().is_err(), "a cancel reports nothing");
    }

    #[test]
    fn a_504_and_a_close_mid_body_are_no_verdict_and_the_request_is_made_again() {
        let cut = format!(
            "HTTP/1.0 200 OK\r\nContent-Length: {}\r\n\r\n{}",
            finish(true).len(),
            &finish(true)[..40]
        );
        let held = Arc::new(Mutex::new(Vec::<TcpStream>::new()));
        let keep = Arc::clone(&held);
        let mut waits = 0;
        let daemon = daemon(move |path, _n, mut stream| match path {
            "/api/health" => {
                let _ = stream.write_all(response("200 OK", HEALTH_OK).as_bytes());
            }
            _ => {
                waits += 1;
                match waits {
                    1 => {
                        let _ = stream.write_all(response("504 Gateway Timeout", "").as_bytes());
                    }
                    2 => {
                        let _ = stream.write_all(cut.as_bytes());
                    }
                    _ => keep.lock().unwrap().push(stream),
                }
            }
        });
        let (rx, cancel, handle) = run(daemon.port, quick());
        // Attached once the first request is held; 504 and the cut body are not
        // verdicts, so the third request is the one that is held for good.
        assert_eq!(next(&rx), Listened::Attached);
        let waits = waits_seen(&daemon.requests, 3, Duration::from_secs(5));
        assert_eq!(waits, 3, "{:?}", daemon.requests.lock().unwrap());
        // No fourth one comes while the third is held.
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(waits_seen(&daemon.requests, 4, Duration::ZERO), 3);
        assert!(rx.try_recv().is_err(), "nothing was concluded from them");
        cancel.store(true, Ordering::SeqCst);
        handle.join().unwrap();
    }

    #[test]
    fn cancel_while_waiting_returns_at_once_and_reports_nothing() {
        let held = Arc::new(Mutex::new(Vec::<TcpStream>::new()));
        let keep = Arc::clone(&held);
        let daemon = daemon(move |path, _n, mut stream| {
            if path == "/api/health" {
                let _ = stream.write_all(response("200 OK", HEALTH_OK).as_bytes());
            } else {
                keep.lock().unwrap().push(stream);
            }
        });
        let (rx, cancel, handle) = run(daemon.port, quick());
        assert_eq!(next(&rx), Listened::Attached);
        let at = Instant::now();
        cancel.store(true, Ordering::SeqCst);
        handle.join().unwrap();
        assert!(at.elapsed() < Duration::from_secs(1), "{:?}", at.elapsed());
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn a_refused_connect_asks_status_and_a_stopped_daemon_is_gone() {
        // Bind and drop: the port is closed.
        let port = TcpListener::bind("localhost:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        // `status` says running twice (a stopping daemon, measured) and then stopped.
        let mut asked = 0;
        let (rx, _cancel, handle) = run_with(
            Box::new(move || {
                asked += 1;
                if asked <= 2 {
                    DaemonState::Running(port)
                } else {
                    DaemonState::Stopped
                }
            }),
            quick(),
        );
        assert_eq!(next(&rx), Listened::Gone);
        handle.join().unwrap();
    }

    #[test]
    fn a_daemon_that_runs_and_never_answers_cannot_be_listened_to() {
        let port = TcpListener::bind("localhost:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let (rx, _cancel, handle) = run(port, quick());
        assert_eq!(next(&rx), Listened::Silent("no_answer".to_string()));
        handle.join().unwrap();
    }

    #[test]
    fn status_is_asked_again_before_a_daemon_is_connected_to_and_one_not_running_is_gone() {
        // A daemon that is being stopped says `running` at first and `stopped` a
        // little later, and a connection to it would be accepted and not answered.
        let held = Arc::new(Mutex::new(Vec::<TcpStream>::new()));
        let keep = Arc::clone(&held);
        let daemon = daemon(move |_path, _n, stream| keep.lock().unwrap().push(stream));
        let port = daemon.port;
        let mut asked = 0;
        let timing = Timing {
            settle: Duration::from_millis(400),
            ..quick()
        };
        let (rx, _cancel, handle) = run_with(
            Box::new(move || {
                asked += 1;
                if asked <= 4 {
                    DaemonState::Running(port)
                } else {
                    DaemonState::Stopped
                }
            }),
            timing,
        );
        assert_eq!(next(&rx), Listened::Gone);
        handle.join().unwrap();
        assert!(
            daemon.requests.lock().unwrap().is_empty(),
            "nothing was asked of it: {:?}",
            daemon.requests.lock().unwrap()
        );
    }

    #[test]
    fn a_wait_that_is_answered_long_after_every_deadline_is_answered_to_the_first_request() {
        // The daemon answers the wait only after 1.5 s: longer than the connect, health
        // and quick figures of `quick()`. A listener that gave up on its request would
        // ask again, and a Finish that came in the gap is dropped by crit.
        let finish_false = finish(false);
        let held = Arc::new(Mutex::new(Vec::<TcpStream>::new()));
        let keep = Arc::clone(&held);
        let mut waits = 0;
        let daemon = daemon(move |path, _n, mut stream| match path {
            "/api/health" => {
                let _ = stream.write_all(response("200 OK", HEALTH_OK).as_bytes());
            }
            _ => {
                waits += 1;
                if waits == 1 {
                    let answer = response("200 OK", &finish_false);
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(1500));
                        let _ = stream.write_all(answer.as_bytes());
                    });
                } else {
                    keep.lock().unwrap().push(stream);
                }
            }
        });
        let started = Instant::now();
        let (rx, cancel, handle) = run(daemon.port, quick());
        assert_eq!(next(&rx), Listened::Attached);
        assert_eq!(next(&rx), Listened::Heard(Verdict::Rejected));
        assert!(started.elapsed() >= Duration::from_millis(1400));
        assert_eq!(
            waits_seen(&daemon.requests, 2, Duration::from_secs(2)),
            2,
            "the first request was never repeated, only the one after the Finish: {:?}",
            daemon.requests.lock().unwrap()
        );
        cancel.store(true, Ordering::SeqCst);
        handle.join().unwrap();
    }

    #[test]
    fn an_accepted_connection_with_no_answer_is_the_same_as_a_refusal() {
        // A daemon that is stopping accepts and says nothing.
        let held = Arc::new(Mutex::new(Vec::<TcpStream>::new()));
        let keep = Arc::clone(&held);
        let daemon = daemon(move |_path, _n, stream| keep.lock().unwrap().push(stream));
        let started = Instant::now();
        let mut asked = 0;
        let port = daemon.port;
        let (rx, _cancel, handle) = run_with(
            Box::new(move || {
                asked += 1;
                if asked == 1 {
                    DaemonState::Running(port)
                } else {
                    DaemonState::Stopped
                }
            }),
            quick(),
        );
        assert_eq!(next(&rx), Listened::Gone);
        handle.join().unwrap();
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn an_api_version_this_build_does_not_know_is_not_listened_to() {
        for (health, why) in [
            (response("200 OK", r#"{"api_version":2}"#), "api_version_2"),
            (
                response("200 OK", r#"{"status":"ok"}"#),
                "api_version_missing",
            ),
            (response("404 Not Found", "not found"), "no_endpoint"),
        ] {
            let daemon = daemon(move |_path, _n, mut stream| {
                let _ = stream.write_all(health.as_bytes());
            });
            let (rx, _cancel, handle) = run(daemon.port, quick());
            assert_eq!(next(&rx), Listened::CannotListen(why.to_string()));
            handle.join().unwrap();
            assert_eq!(
                *daemon.requests.lock().unwrap(),
                vec!["/api/health".to_string()],
                "no wait request is made to a daemon that is not listened to"
            );
        }
    }

    #[test]
    fn a_200_that_is_not_a_finish_cannot_be_listened_to_at_once() {
        for body in [
            r#"{"type":"finish","content":"{\"approved\":\"true\"}"}"#,
            r#"{"type":"edit-detected"}"#,
            "<html></html>",
        ] {
            let daemon = daemon(move |path, _n, mut stream| {
                let answer = if path == "/api/health" {
                    response("200 OK", HEALTH_OK)
                } else {
                    response("200 OK", body)
                };
                let _ = stream.write_all(answer.as_bytes());
            });
            let (rx, _cancel, handle) = run(daemon.port, quick());
            assert_eq!(next(&rx), Listened::Attached);
            assert_eq!(
                next(&rx),
                Listened::CannotListen("unreadable_reply".to_string()),
                "{body}"
            );
            handle.join().unwrap();
        }
    }

    #[test]
    fn a_status_that_cannot_be_read_is_retried_and_then_given_up_on() {
        let (rx, _cancel, handle) = run_with(Box::new(|| DaemonState::Unreadable), quick());
        assert_eq!(next(&rx), Listened::Silent("status_unreadable".to_string()));
        handle.join().unwrap();
    }

    #[test]
    fn what_the_listener_reports_never_holds_the_comment_text() {
        let daemon = daemon(move |path, _n, mut stream| {
            let answer = if path == "/api/health" {
                response("200 OK", HEALTH_OK)
            } else {
                response("200 OK", &finish(false))
            };
            let _ = stream.write_all(answer.as_bytes());
        });
        let (rx, cancel, handle) = run(daemon.port, quick());
        let mut all = vec![next(&rx), next(&rx)];
        cancel.store(true, Ordering::SeqCst);
        handle.join().unwrap();
        while let Ok(more) = rx.try_recv() {
            all.push(more);
        }
        assert!(!format!("{all:?}").contains("xxxx"));
    }
}
