//! crit as the place the operator reads a Plan version and approves it
//! (`[brigade] plan_reviewer = "crit"`): what banto decides about the `crit plan`
//! clients it starts, with no process, file or clock in it.
//!
//! The shell runs the program, writes the files and reads the client's stderr; the
//! core is told what happened (an `Event`) and answers with what to do (a `Cmd`).
//! What this module holds is the part between: which client is the current one,
//! what its exit means, and what the reading screen says about it.
//!
//! What was measured of crit 0.25.1 (Windows) that the rules below stand on:
//!
//! - `crit plan` blocks until the operator presses Finish in the browser, then
//!   prints `approved: true` or `approved: false` on stderr and exits 0. After an
//!   approval a session summary follows it (crit's `client.go` prints the verdict
//!   first and the summary after, when it is not quiet), so the verdict is a line
//!   of stderr, not its last. Stdout is the prompt crit builds from the review,
//!   which carries the operator's comment text; banto never reads it.
//! - A client whose daemon was stopped with `crit stop` while it waited exits 0, prints
//!   `approved: false` on stderr and `crit daemon shut down before review was
//!   finished.` on stdout (measured with crit 0.25.1, Windows, three times): the
//!   verdict line alone cannot tell that from an operator's rejection, so a
//!   rejection is believed only once the daemon is seen to be running
//!   ([`Listened::Gone`]). A client banto kills itself has no exit code at all.
//! - A daemon outlives the client that started it, and `GET /api/wait-for-event`
//!   returns the next Finish to whoever asks, without starting a round
//!   ([`read_finish_event`]; measured, `docs/requirements/the-emporium-hosted-panes.md`).
//! - Starting the same slug again while one waits makes both return on one Finish.
//!   Replacing a client therefore stops the old one first, and an exit that
//!   arrives from a replaced client is dropped by its generation.
//! - `crit stop` with no argument finds the daemon by the working directory and
//!   the branch. Run in the Plan's own directory it stopped the daemon of a plan
//!   review, and run in any other directory it found none (exit 1), so every Plan
//!   gets a directory of its own to run in.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::model::BrigadeId;
use crate::plan::PlanGlance;

/// Eight hex digits that tell data directories apart, from the path the shell
/// resolved for the Plan's directory (FNV-1a, which is fixed by its definition:
/// the tag must come out the same in every run and every build).
pub fn scope_tag(resolved_dir: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in resolved_dir.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{:08x}", hash >> 32)
}

/// The name crit knows a Plan's review by: `crit plan --name <slug>`, and the
/// path its comments carry (`<slug>.md`).
///
/// crit keeps a plan's review under its slug alone, in the operator's own `~/.crit`,
/// whatever directory the client runs in, and carries the unresolved comments of an
/// earlier round into the next. Brigade and Plan numbers start at 1 in every
/// database, so a throwaway data directory (or a second banto) would otherwise
/// meet the review of another one and hand its comments to this Planner. The tag
/// keeps them apart. It cannot tell a data directory that was deleted and made
/// again at the same path from the one it replaced.
pub fn slug(scope: &str, brigade_id: BrigadeId, number: i64) -> String {
    format!("banto-{scope}-{brigade_id}-{number}")
}

/// The file a version's text is written to inside the Plan's directory.
pub fn version_file_name(version: i64) -> String {
    format!("v{version}.md")
}

/// The file the operator's comments on a version are written to, in the same
/// directory.
pub fn comments_file_name(version: i64) -> String {
    format!("comments-v{version}.json")
}

/// The arguments of the blocking client: `crit plan --name <slug> <file>`. The
/// browser is left to open itself when the operator asked for the review (`o`);
/// `no_open` is for a round banto starts by itself in a tab that is already
/// showing the review, where a second tab would be the one thing the operator
/// did not ask for.
pub fn plan_args(slug: &str, file: &Path, no_open: bool) -> Vec<String> {
    let mut args = vec!["plan".to_string(), "--name".to_string(), slug.to_string()];
    if no_open {
        args.push("--no-open".to_string());
    }
    args.push(file.display().to_string());
    args
}

/// The arguments that read the operator's comments on a Plan back as JSON.
pub fn comments_args(slug: &str) -> Vec<String> {
    vec![
        "comments".to_string(),
        "--plan".to_string(),
        slug.to_string(),
        "--json".to_string(),
    ]
}

/// The arguments that stop the daemon of the directory the command runs in. Never
/// `--all`: that would stop the operator's own reviews.
pub fn stop_args() -> Vec<String> {
    vec!["stop".to_string()]
}

/// The arguments that report the daemon of the directory the command runs in, as
/// JSON.
pub fn status_args() -> Vec<String> {
    vec!["status".to_string(), "--json".to_string()]
}

/// The address of the review's page, from what `crit status --json` printed in the
/// Plan's directory: `daemon.port` on `localhost`, the name crit opens its own
/// browser on. A page has the same origin only under the same name, and the
/// operator's unsent comments live in the browser's storage of that origin, so
/// `127.0.0.1` would show a tab without them. `status --json` has no address of
/// its own (measured with crit 0.25.1: `daemon` holds `pid`, `port` and `running`
/// only), so a `host` or `public_url` the operator set for crit is not followed.
/// An error says what was missing; nothing is guessed, so a daemon that is not
/// running or a crit that prints another shape opens nothing.
pub fn daemon_url(status_json: &str) -> Result<String, String> {
    let status: serde_json::Value = serde_json::from_str(status_json)
        .map_err(|_| "crit status did not print JSON".to_string())?;
    let daemon = status
        .get("daemon")
        .ok_or_else(|| "crit status names no daemon".to_string())?;
    if daemon.get("running").and_then(serde_json::Value::as_bool) == Some(false) {
        return Err(
            "crit's daemon for this Plan is not running (it may still be starting: try again \
             in a moment)"
                .to_string(),
        );
    }
    let port = daemon
        .get("port")
        .and_then(serde_json::Value::as_u64)
        .filter(|port| (1..=u64::from(u16::MAX)).contains(port))
        .ok_or_else(|| "crit status names no port".to_string())?;
    Ok(format!("http://localhost:{port}"))
}

/// What `crit status --json` says of a directory's daemon, for the listener.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DaemonState {
    Running(u16),
    /// The daemon is not running (`running: false`): the only thing that says the
    /// daemon is gone. A refused or timed-out connection never does: a stopping daemon
    /// still accepts for about two seconds and then answers nothing (measured).
    Stopped,
    /// Not JSON, or no daemon object: crit could not be asked.
    Unreadable,
}

/// Reads `crit status --json` for [`DaemonState`]. As [`daemon_url`] does, a daemon
/// that is not marked stopped and names a port is running.
pub fn read_daemon_state(status_json: &str) -> DaemonState {
    let Ok(status) = serde_json::from_str::<serde_json::Value>(status_json) else {
        return DaemonState::Unreadable;
    };
    let Some(daemon) = status.get("daemon") else {
        return DaemonState::Unreadable;
    };
    if daemon.get("running").and_then(serde_json::Value::as_bool) == Some(false) {
        return DaemonState::Stopped;
    }
    match daemon
        .get("port")
        .and_then(serde_json::Value::as_u64)
        .and_then(|port| u16::try_from(port).ok())
        .filter(|port| *port != 0)
    {
        Some(port) => DaemonState::Running(port),
        None => DaemonState::Unreadable,
    }
}

/// What `GET /api/health` says of a daemon banto may listen to: `api_version` 1 is
/// the only one this build was written against (measured with crit 0.25.1). Anything
/// else is a crit whose events banto would be guessing at; the word it returns goes
/// into the log and the note.
pub fn read_health(status: u16, body: &str) -> Result<(), String> {
    if status == 404 {
        return Err("no_endpoint".to_string());
    }
    if status != 200 {
        return Err("health_status".to_string());
    }
    let Ok(health) = serde_json::from_str::<serde_json::Value>(body) else {
        return Err("health_not_json".to_string());
    };
    match health
        .get("api_version")
        .and_then(serde_json::Value::as_u64)
    {
        Some(1) => Ok(()),
        Some(other) => Err(format!("api_version_{other}")),
        None => Err("api_version_missing".to_string()),
    }
}

/// How a `crit plan` client ended, as the shell saw it: its exit code (`None` for
/// a signal) and what it wrote to stderr, cut to its end. Stdout is not here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CritExit {
    pub code: Option<i32>,
    pub stderr: String,
}

/// What reading the operator's comments came to: how many there were, and the file
/// they were written to when there were any.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CritComments {
    pub count: usize,
    pub path: Option<PathBuf>,
}

/// What became of the message that tells the Planner about the comments.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReviewDelivery {
    Sent,
    /// The Plan closed meanwhile.
    NoOpenPlan,
    /// The Plan has no Planner to tell.
    NoPlanner,
}

/// Why banto stopped a brigade's crit client and daemon. It goes to `panes.log` with
/// the stop: crit's own session record cannot say who ended a review, so without
/// the reason a review that vanished could only be guessed at. The reasons that are
/// not the operator's own action are also said to them ([`Self::notice`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CritStopReason {
    /// The operator closed the Plan from this screen.
    PlanClosed,
    /// Someone else closed it (the Director, another process).
    PlanClosedElsewhere,
    /// The tick read the Plan as no longer open (the Director closed it, or another
    /// process did). A Plan that is still open without a Planner keeps its review,
    /// and one the tick could not read is not one that is gone.
    PlanGone,
    /// A version was approved, by any route.
    Approved,
    /// The tick's glance shows another Plan, or that the draft crit was opened
    /// on has been decided.
    PlanMoved,
    /// The client ended without a verdict: it may have left its daemon.
    ClientEnded,
    /// The brigade was disbanded.
    Disbanded,
    /// An earlier client of another Plan of the brigade.
    LeftBehind,
    /// banto could not listen to the daemon (its page does not answer the way
    /// this build reads, or its `api_version` is not one this build knows): the
    /// review is ended after the comments are delivered, and the next round opens
    /// in a new tab.
    CannotListen,
    /// `o` on another version before the daemon's first Finish: the daemon is
    /// replaced, not joined, because a round started in it is not signalled to the
    /// page, which keeps the old text, so a Finish there would approve text the
    /// operator was never shown.
    ReplacedBeforeFinish,
}

impl CritStopReason {
    pub fn as_word(self) -> &'static str {
        match self {
            Self::PlanClosed => "plan_closed",
            Self::PlanClosedElsewhere => "plan_closed_elsewhere",
            Self::PlanGone => "plan_gone",
            Self::Approved => "approved",
            Self::PlanMoved => "plan_moved",
            Self::ClientEnded => "client_ended",
            Self::Disbanded => "disbanded",
            Self::LeftBehind => "left_behind",
            Self::CannotListen => "cannot_listen",
            Self::ReplacedBeforeFinish => "replaced_before_finish",
        }
    }

    /// Why banto stopped crit, in words for the operator, for the reasons the
    /// operator did not cause: the tab they may be writing comments in stops taking
    /// them, and nothing else on screen says why. The others follow an action of
    /// theirs that has its own status line or note. The status line says it as
    /// "crit was closed: <this>"; the reading screen's note is this alone, since the
    /// screen puts "crit:" before it.
    pub fn notice(self) -> Option<&'static str> {
        match self {
            Self::PlanMoved => {
                Some("the Plan was decided another way or replaced, so its review ended")
            }
            Self::PlanGone => Some("the Plan is no longer open"),
            Self::PlanClosed
            | Self::PlanClosedElsewhere
            | Self::Approved
            | Self::ClientEnded
            | Self::Disbanded
            | Self::LeftBehind
            | Self::CannotListen
            | Self::ReplacedBeforeFinish => None,
        }
    }
}

/// Why the reviewer key (`o`) did nothing at all. It goes to `panes.log` with the
/// key, so that a press that seemed not to answer can be told from one that was
/// slow: the key's other two outcomes are lines of their own (`CritStart`,
/// `CritReopen`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CritKeyIgnored {
    /// The config does not name crit as the reviewer.
    NotConfigured,
    /// The screen shows no Plan version to read.
    NothingToRead,
}

impl CritKeyIgnored {
    pub fn as_word(self) -> &'static str {
        match self {
            Self::NotConfigured => "not_configured",
            Self::NothingToRead => "nothing_to_read",
        }
    }
}

/// What a finished `crit plan` client says, read from its exit code and stderr.
/// Stdout is not an input: it holds the operator's comment text and is never read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientEnd {
    Approved,
    Rejected,
    /// Neither. Nothing is approved and nothing is sent; the reading screen says
    /// why.
    Unknown(String),
}

/// Exit code 0 and exactly one line `approved: true` or `approved: false` is a
/// verdict. Anything else is not: a client stopped from outside has no such line,
/// a crit that prints something else (or two verdicts) is not one this build read.
pub fn read_client_end(exit_code: Option<i32>, stderr: &str) -> ClientEnd {
    match exit_code {
        Some(0) => {}
        Some(code) => return ClientEnd::Unknown(format!("exited with code {code}")),
        None => return ClientEnd::Unknown("was ended by a signal".to_string()),
    }
    let verdicts: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("approved:"))
        .collect();
    match verdicts.as_slice() {
        ["approved: true"] => ClientEnd::Approved,
        ["approved: false"] => ClientEnd::Rejected,
        [] => ClientEnd::Unknown("ended without saying approved or not".to_string()),
        [_] => ClientEnd::Unknown("said something other than approved: true or false".to_string()),
        _ => ClientEnd::Unknown("said approved more than once".to_string()),
    }
}

/// An operator's decision, as the daemon's Finish carries it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Verdict {
    Approved,
    Rejected,
}

impl From<Verdict> for ClientEnd {
    fn from(verdict: Verdict) -> Self {
        match verdict {
            Verdict::Approved => Self::Approved,
            Verdict::Rejected => Self::Rejected,
        }
    }
}

/// What one answer of `GET /api/wait-for-event` comes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FinishRead {
    Verdict(Verdict),
    /// Not an answer that says anything (a 504, an empty body, a status that is not
    /// 200): the request ended with no Finish. The caller asks `crit status` whether
    /// the daemon is still there; nothing is concluded from the end itself (a reset
    /// is what `crit stop` does to a waiting request, measured).
    NoVerdict,
    /// A 200 that is not a Finish this build reads. Never guessed at: the listener
    /// cannot be trusted with this crit, and the caller falls back to stopping it.
    Unreadable(String),
}

/// Reads the answer of `GET /api/wait-for-event` (crit 0.25.1: `{"type":"finish",
/// "filename":"","content":"<JSON text>"}`, and in `content` an `approved` boolean
/// beside the operator's comments, the prompt and the stats). Only `type` and
/// `approved` are read: every other field holds the operator's words or is not
/// banto's to interpret, and none of it is kept. The event names no version or
/// round (measured), so which version an approval is for is banto's to know
/// ([`CritReviews`]), not the event's to say.
///
/// `approved` must be a JSON boolean: a string `"true"` is a crit this build has not
/// read, and a guess here would approve a Plan.
pub fn read_finish_event(status: u16, body: &str) -> FinishRead {
    if status != 200 {
        return FinishRead::NoVerdict;
    }
    if body.trim().is_empty() {
        return FinishRead::NoVerdict;
    }
    let unreadable = |what: &str| FinishRead::Unreadable(format!("crit's finish event {what}"));
    let Ok(event) = serde_json::from_str::<serde_json::Value>(body) else {
        return unreadable("is not JSON");
    };
    if event.get("type").and_then(serde_json::Value::as_str) != Some("finish") {
        return unreadable("is not a finish");
    }
    let Some(content) = event.get("content").and_then(serde_json::Value::as_str) else {
        return unreadable("has no content");
    };
    let Ok(content) = serde_json::from_str::<serde_json::Value>(content) else {
        return unreadable("has content that is not JSON");
    };
    match content.get("approved").and_then(serde_json::Value::as_bool) {
        Some(true) => FinishRead::Verdict(Verdict::Approved),
        Some(false) => FinishRead::Verdict(Verdict::Rejected),
        None => unreadable("says approved as something other than true or false"),
    }
}

/// What the shell's listener reports of a daemon banto started
/// ([`crate::engine::Event::CritListened`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Listened {
    /// The first connect worked: the daemon is up, answers `/api/health` with an
    /// `api_version` this build knows, and a wait request is held on it.
    Attached,
    /// A Finish came, and whose it was.
    Heard(Verdict),
    /// The daemon runs but cannot be listened to (the handshake or the reply does
    /// not read the way this build was written for). The rejection, if one is being
    /// handled, was real. The string is a short plain word (`api_version_2`,
    /// `no_endpoint`, `unreadable_reply`…): it goes into the pane log and the note
    /// as it is, so it never carries crit's own text.
    CannotListen(String),
    /// The daemon cannot be told from a stopped one: `status` says it runs and it
    /// answers nothing (or `status` cannot be read), so the rejection being handled
    /// is not proven. Nothing is read or sent; the shell stops the daemon, and the
    /// comments stay in crit for the next `o`. Only a daemon that answered is proof
    /// that it lives, and only `status` saying it does not run is proof that it
    /// does not.
    Silent(String),
    /// `crit status --json` in the Plan's directory names no running daemon.
    Gone,
}

/// How many comments a `crit comments --json` output holds: `Ok(0)` for `[]`.
/// Anything that is not a JSON array is an error, and the shell sends nothing.
pub fn count_comments(json: &str) -> Result<usize, String> {
    match serde_json::from_str::<serde_json::Value>(json) {
        Ok(serde_json::Value::Array(comments)) => Ok(comments.len()),
        Ok(_) => Err("crit comments did not print a JSON array".to_string()),
        Err(_) => Err("crit comments did not print JSON".to_string()),
    }
}

/// What the Planner is told when the operator did not approve a version in crit.
/// The comments are in a file, not in the message: their text is the operator's
/// and can be long, and the Planner reads a file by its path.
///
/// `newer_draft` is the draft the Planner has written since: the comments were
/// written on `version`, and the operator's tab moves to the draft next, so the
/// Planner must not read them as comments on the text it wrote last.
pub fn rejection_message(
    number: i64,
    version: i64,
    count: usize,
    comments: &Path,
    newer_draft: Option<i64>,
) -> String {
    let comments = comments.display();
    let mut message = format!(
        "The operator read version {version} of Plan {number} in crit and did not approve it. \
         Their {count} comment(s) are in {comments} as a JSON array: they are the operator's \
         own words. A comment with \"carried_forward\": true was left unresolved from an \
         earlier round. You cannot reply to a comment or resolve it: resolving is the \
         operator's, in crit. Address what they wrote in the next version you write with \
         write_plan."
    );
    if let Some(draft) = newer_draft {
        message.push_str(&format!(
            " These comments were written on version {version}; the newest draft is already \
             version {draft}, which the operator's crit tab shows next: some of the comments \
             may be met there already."
        ));
    }
    message
}

/// Who hears the daemon's next Finish for a brigade's Plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ear {
    /// A `crit plan` client, for the round's first Finish. It is the only ear
    /// before that Finish, and the only one that starts a round in the page.
    Round,
    /// The client said not approved; the shell is attaching a listener. The
    /// comments are read once it has.
    Joining,
    /// The listener (`GET /api/wait-for-event`), for every Finish after the first.
    Listening,
    /// The listener could not be attached and the comments of the rejection are
    /// being read; the daemon is stopped after them.
    GivingUp,
}

/// The review banto is hearing, or whose comments it is reading, for one
/// brigade's Plan. `version` is the version of the last client banto started on
/// this daemon (the design's `shown`): every Finish that is heard is for it, never
/// for "the newest draft".
#[derive(Debug, Clone, PartialEq, Eq)]
struct Client {
    number: i64,
    version: i64,
    /// Which ear this is. A result from any other is dropped.
    generation: u64,
    /// Whether the version was a draft when the client started: only then does a
    /// version that is no longer one mean "approved somewhere else". A client
    /// opened on the version already in force has nothing to be approved.
    started_on_draft: bool,
    reading_comments: bool,
    ear: Ear,
    /// When the client was started, by the caller's clock.
    started_at: Instant,
    /// The client joined a daemon that had already had a Finish: a page in that
    /// daemon may still hold an old round's Finish button (see [`APPROVAL_GUARD`]).
    joined: bool,
}

/// How long after a round started in a daemon that had already had a Finish an
/// approval is not believed to be that round's. A Finish the operator pressed on the
/// round before can reach the new client (measured: one sent 0 to 0.14 s after the
/// start was consumed by the old round and answered `approved: false`, so the
/// reverse is not ruled out), and an approval of text the operator was never shown
/// is the one outcome here that cannot be undone. The page has the new text 0.18 s
/// after the start at the latest (measured, 10 runs), so a real approval of it takes
/// longer than this to arrive.
pub const APPROVAL_GUARD: Duration = Duration::from_secs(2);

/// What a start decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Started {
    pub generation: u64,
    /// The number of the Plan an earlier client of this brigade belonged to, when
    /// it was another Plan's: its directory still holds a daemon.
    pub left_behind: Option<i64>,
    /// An earlier client of this very Plan had not yet had its first Finish: the
    /// daemon is stopped before the new client starts, not joined (see
    /// [`CritStopReason::ReplacedBeforeFinish`]).
    pub replaced_before_finish: bool,
}

/// What a client's exit calls for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended {
    /// Not the current client's (replaced, or forgotten): nothing.
    Ignore,
    Approve {
        number: i64,
        version: i64,
    },
    /// Not approved: attach a listener to the daemon before anything is read or
    /// sent. A client stopped from outside also says `approved: false`, and only
    /// the daemon's absence tells that from a rejection.
    Listen {
        number: i64,
        version: i64,
        generation: u64,
    },
    /// An exit that decided nothing; the view's note says why. The Plan's
    /// directory may still hold a daemon.
    Undecided {
        number: i64,
    },
}

/// What a listener's report calls for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListenAnswer {
    Ignore,
    /// Read the comments, then tell the Planner (the same code as for a client's
    /// rejection).
    ReadComments {
        number: i64,
        version: i64,
        generation: u64,
    },
    /// The operator approved, in a tab that shows `version` (the version banto last
    /// gave the daemon).
    Approve {
        number: i64,
        version: i64,
    },
    /// The listener cannot go on: stop the daemon now (the comments were read).
    StopNow {
        number: i64,
    },
    /// No daemon runs any more: the record is gone and nothing is read or sent.
    Gone {
        number: i64,
    },
}

/// What reading the comments calls for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommentsAnswered {
    Ignore,
    Send {
        number: i64,
        version: i64,
        /// The newest draft the tick has seen that is newer than `version`.
        newer_draft: Option<i64>,
    },
    /// The client said not approved and there is nothing to send.
    Mismatch,
    Failed,
}

/// [`CommentsAnswered`], and the Plan whose daemon is to be stopped now that the
/// comments are in (the listener could not be attached).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentsRead {
    pub answer: CommentsAnswered,
    pub stop: Option<i64>,
}

/// What the reading screen shows of the reviewer for the brigade it is open on.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CritView {
    /// `[brigade] plan_reviewer` is `crit`.
    pub configured: bool,
    /// The version crit is open on, while a client waits or the daemon is heard.
    pub waiting_on: Option<i64>,
    /// The number of the Plan that version belongs to, with `waiting_on`.
    pub waiting_plan: Option<i64>,
    /// The review is past its first Finish: the daemon is alive with no client, and
    /// `o` on a newer version shows it in the same tab as a new round.
    pub listening: bool,
    /// While a round waits for its Finish: the version of a newer draft the Planner
    /// has written. The page is not moved to it until the round ends.
    pub newer_draft: Option<i64>,
    /// What the last client ended in, when it was not an approval or a delivered
    /// set of comments.
    pub note: Option<String>,
}

/// Every brigade's current crit review, at most one each: a brigade has one open
/// Plan, and one live ear per Plan (the client, or the listener after the first
/// rejection). "A daemon banto started lives only while banto hears its Finish."
#[derive(Debug, Default)]
pub struct CritReviews {
    next_generation: u64,
    clients: HashMap<BrigadeId, Client>,
    /// The Plan whose directory may hold a daemon, per brigade: set at a start and
    /// kept past the client's exit, because crit leaves the daemon running after a
    /// rejection and the operator may open the version again in it. It is what a
    /// closing Plan cleans up.
    daemons: HashMap<BrigadeId, i64>,
    notes: HashMap<BrigadeId, String>,
    /// The version crit approved that the store has not yet answered for. The
    /// operator is in the browser when the answer comes: a refusal has to be
    /// somewhere on the reading screen when they come back, not only in a status
    /// line that has gone.
    approving: HashMap<BrigadeId, i64>,
    /// The newest draft the tick saw for the brigade's Plan: its number and version.
    draft_seen: HashMap<BrigadeId, (i64, i64)>,
    /// The read of the newest draft that a listened-to review asked for, per
    /// brigade. It stays after a read that failed, so that the same draft is not
    /// asked for on every tick.
    following: HashMap<BrigadeId, Following>,
    /// The round and the draft a [`FollowTick::Overtaken`] was last said for.
    overtaken: HashMap<BrigadeId, (u64, i64)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Following {
    /// The listener's generation the read was asked for.
    generation: u64,
    /// The newest version the tick saw when it asked.
    latest: i64,
    in_flight: bool,
}

/// A draft as the store holds it: the one text and version a round is started on,
/// read together so that the version named and the body shown cannot differ.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CritDraft {
    pub number: i64,
    pub version: i64,
    pub body: String,
}

/// What the tick's glance of the Plan calls for in a review that crit shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FollowTick {
    Nothing,
    /// The daemon waits for the operator and a newer draft exists: read it from the
    /// store ([`CritReviews::follow_read`] takes the answer).
    Read {
        number: i64,
        generation: u64,
    },
    /// A round waits for its Finish and a newer draft exists: nothing moves, the
    /// round is only counted as overtaken (once per round and draft).
    Overtaken {
        number: i64,
        shown: i64,
        draft: i64,
    },
}

/// What the answer of the store's read of the newest draft calls for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FollowAnswer {
    /// Not this ear's, or the conditions no longer hold: nothing.
    Ignore,
    /// The read failed; the reading screen says so.
    Failed,
    /// Start a round on the draft, in the tab that is open: no `crit stop`, no new
    /// tab.
    Start {
        number: i64,
        version: i64,
        shown: i64,
        body: String,
        started: Started,
    },
}

impl CritReviews {
    fn issue_generation(&mut self) -> u64 {
        self.next_generation += 1;
        self.next_generation
    }

    /// A new client for `version` of Plan `number` replaces the brigade's old one.
    pub fn start(
        &mut self,
        brigade_id: BrigadeId,
        number: i64,
        version: i64,
        started_on_draft: bool,
        now: Instant,
    ) -> Started {
        // A version joins a live daemon only as a round after a Finish: before the
        // first one, a second client is not signalled to the page (measured), which
        // keeps the old text and offers a reload, and its Finish would approve text
        // the operator was never shown.
        let replaced_before_finish = self
            .clients
            .get(&brigade_id)
            .is_some_and(|old| old.ear == Ear::Round && old.number == number);
        let joined = self.clients.get(&brigade_id).is_some_and(|old| {
            matches!(old.ear, Ear::Joining | Ear::Listening) && old.number == number
        });
        let generation = self.issue_generation();
        self.clients.insert(
            brigade_id,
            Client {
                number,
                version,
                generation,
                started_on_draft,
                reading_comments: false,
                ear: Ear::Round,
                started_at: now,
                joined,
            },
        );
        let left_behind = self
            .daemons
            .insert(brigade_id, number)
            .filter(|old| *old != number);
        self.notes.remove(&brigade_id);
        Started {
            generation,
            left_behind,
            replaced_before_finish,
        }
    }

    /// A client ended. Only the round's own client counts, once.
    pub fn ended(
        &mut self,
        brigade_id: BrigadeId,
        generation: u64,
        end: ClientEnd,
        now: Instant,
    ) -> Ended {
        let Some(client) = self.clients.get(&brigade_id) else {
            return Ended::Ignore;
        };
        if client.generation != generation || client.ear != Ear::Round {
            return Ended::Ignore;
        }
        let (number, version) = (client.number, client.version);
        match end {
            ClientEnd::Approved => {
                let too_soon = client.joined
                    && now.saturating_duration_since(client.started_at) < APPROVAL_GUARD;
                self.clients.remove(&brigade_id);
                if too_soon {
                    // Not the operator's approval of what this round showed: the
                    // client has ended and with it the daemon, so the caller stops
                    // what is left and the next `o` opens the draft in a new tab.
                    self.daemons.remove(&brigade_id);
                    self.notes.insert(
                        brigade_id,
                        format!(
                            "crit said approved at the very moment version {version} was \
                             shown, so it may be the answer to the version before: nothing was \
                             approved. o opens the draft again, in a new tab"
                        ),
                    );
                    return Ended::Undecided { number };
                }
                self.approving.insert(brigade_id, version);
                Ended::Approve { number, version }
            }
            ClientEnd::Rejected => {
                // A new generation for the listener: the client's own end, once
                // handled, cannot be handled again.
                let generation = self.issue_generation();
                if let Some(client) = self.clients.get_mut(&brigade_id) {
                    client.ear = Ear::Joining;
                    client.generation = generation;
                    client.reading_comments = false;
                }
                Ended::Listen {
                    number,
                    version,
                    generation,
                }
            }
            ClientEnd::Unknown(why) => {
                self.clients.remove(&brigade_id);
                // The caller stops the directory's daemon at once.
                self.daemons.remove(&brigade_id);
                self.notes.insert(brigade_id, why);
                Ended::Undecided { number }
            }
        }
    }

    /// The listener reported. Only the current ear's report counts.
    pub fn listened(
        &mut self,
        brigade_id: BrigadeId,
        generation: u64,
        heard: Listened,
    ) -> ListenAnswer {
        let Some(client) = self.clients.get_mut(&brigade_id) else {
            return ListenAnswer::Ignore;
        };
        if client.generation != generation {
            return ListenAnswer::Ignore;
        }
        let (number, version) = (client.number, client.version);
        match (client.ear, heard) {
            (Ear::Joining, Listened::Attached) => {
                client.ear = Ear::Listening;
                client.reading_comments = true;
                ListenAnswer::ReadComments {
                    number,
                    version,
                    generation,
                }
            }
            (Ear::Joining, Listened::CannotListen(why)) => {
                // The daemon runs and the rejection was real: deliver it, then
                // stop (the next round opens in a new tab).
                client.ear = Ear::GivingUp;
                client.reading_comments = true;
                self.notes.insert(
                    brigade_id,
                    format!(
                        "this crit cannot be listened to ({why}): each round of this review \
                         opens in a new tab"
                    ),
                );
                ListenAnswer::ReadComments {
                    number,
                    version,
                    generation,
                }
            }
            (Ear::Listening, Listened::CannotListen(why)) => {
                self.clients.remove(&brigade_id);
                self.daemons.remove(&brigade_id);
                self.approving.remove(&brigade_id);
                self.notes.insert(
                    brigade_id,
                    format!(
                        "this crit can no longer be listened to ({why}): its review ended; o \
                         opens the draft in a new tab"
                    ),
                );
                ListenAnswer::StopNow { number }
            }
            (Ear::Joining | Ear::Listening, Listened::Silent(why)) => {
                // Neither proof: the daemon is not known to live, so no rejection is
                // believed, and not known to be gone, so it is stopped.
                self.clients.remove(&brigade_id);
                self.daemons.remove(&brigade_id);
                self.approving.remove(&brigade_id);
                self.notes.insert(
                    brigade_id,
                    format!(
                        "crit did not answer ({why}); it was stopped and nothing was read from \
                         it. Your comments stay in crit: the next o opens the draft again"
                    ),
                );
                ListenAnswer::StopNow { number }
            }
            (Ear::Joining | Ear::Listening, Listened::Gone) => {
                self.clients.remove(&brigade_id);
                self.daemons.remove(&brigade_id);
                self.approving.remove(&brigade_id);
                self.notes.insert(
                    brigade_id,
                    "crit was stopped before a verdict; o opens the draft again".to_string(),
                );
                ListenAnswer::Gone { number }
            }
            (Ear::Listening, Listened::Heard(Verdict::Rejected)) => {
                // Two rejections while the first one's comments are being read: the
                // read takes whatever is there when it runs, and one message is
                // enough.
                if client.reading_comments {
                    return ListenAnswer::Ignore;
                }
                client.reading_comments = true;
                ListenAnswer::ReadComments {
                    number,
                    version,
                    generation,
                }
            }
            (Ear::Listening, Listened::Heard(Verdict::Approved)) => {
                // For the version banto last gave this daemon, whatever the store's
                // newest draft is: a page that still shows an older one is answered
                // as stale by the store, never approved by luck. Not twice while the
                // store has not answered.
                if self.approving.contains_key(&brigade_id) {
                    return ListenAnswer::Ignore;
                }
                self.approving.insert(brigade_id, version);
                ListenAnswer::Approve { number, version }
            }
            // The listener's first report is `Attached` and nothing arrives from
            // it while the client is the ear (a late one has another generation).
            _ => ListenAnswer::Ignore,
        }
    }

    /// The comments of a rejected version were read: `count` of them, or why not.
    pub fn comments_read(
        &mut self,
        brigade_id: BrigadeId,
        generation: u64,
        result: Result<usize, String>,
    ) -> CommentsRead {
        let ignore = CommentsRead {
            answer: CommentsAnswered::Ignore,
            stop: None,
        };
        let Some(client) = self.clients.get_mut(&brigade_id) else {
            return ignore;
        };
        if client.generation != generation || !client.reading_comments {
            return ignore;
        }
        let (number, version) = (client.number, client.version);
        client.reading_comments = false;
        let stop = if client.ear == Ear::GivingUp {
            self.clients.remove(&brigade_id);
            self.daemons.remove(&brigade_id);
            Some(number)
        } else {
            None
        };
        let answer = match result {
            Ok(0) => {
                self.notes.insert(
                    brigade_id,
                    "said not approved but holds no comments; nothing was sent".to_string(),
                );
                CommentsAnswered::Mismatch
            }
            Ok(_) => CommentsAnswered::Send {
                number,
                version,
                newer_draft: self
                    .draft_seen
                    .get(&brigade_id)
                    .filter(|(draft_plan, draft)| *draft_plan == number && *draft > version)
                    .map(|(_, draft)| *draft),
            },
            Err(why) => {
                self.notes.insert(
                    brigade_id,
                    format!("could not read the comments: {why}; nothing was sent"),
                );
                CommentsAnswered::Failed
            }
        };
        CommentsRead { answer, stop }
    }

    /// Sets a line the reading screen shows (a delivery that failed).
    pub fn set_note(&mut self, brigade_id: BrigadeId, note: String) {
        self.notes.insert(brigade_id, note);
    }

    /// The store did not take the approval crit gave: keeps `reason` on the reading
    /// screen. Nothing when the approval was not crit's (the key's own refusal is
    /// shown in the status line, where the operator is).
    pub fn approval_declined(&mut self, brigade_id: BrigadeId, reason: &str) {
        if let Some(version) = self.approving.remove(&brigade_id) {
            self.notes.insert(
                brigade_id,
                format!(
                    "approved version {version} in crit, but banto did not approve it: {reason}"
                ),
            );
        }
    }

    /// Whether the daemon is alive past its first Finish, heard by the listener:
    /// the tab it serves is the one `o` shows a newer version in.
    pub fn is_listening(&self, brigade_id: BrigadeId) -> bool {
        self.clients
            .get(&brigade_id)
            .is_some_and(|client| matches!(client.ear, Ear::Joining | Ear::Listening))
    }

    /// Whether the brigade has a client or a daemon that something would have to
    /// stop.
    pub fn has_review(&self, brigade_id: BrigadeId) -> bool {
        self.clients.contains_key(&brigade_id) || self.daemons.contains_key(&brigade_id)
    }

    /// Forgets the brigade's client and daemon, whatever the client was doing, and
    /// says which Plan's directory they were in: the shell stops both there.
    pub fn forget(&mut self, brigade_id: BrigadeId) -> Option<i64> {
        self.notes.remove(&brigade_id);
        self.approving.remove(&brigade_id);
        self.following.remove(&brigade_id);
        self.overtaken.remove(&brigade_id);
        let client = self.clients.remove(&brigade_id).map(|client| client.number);
        self.daemons.remove(&brigade_id).or(client)
    }

    /// What the tick's glance of the brigade's open Plan says about its client:
    /// the Plan is another one now, or the draft the client was opened on was
    /// approved (or released) by another route. The number to clean up, if any.
    ///
    /// A glance of `None` says nothing: the store failing to read is `None` as well,
    /// and a client must not die of it. A Plan that closed is learnt from the
    /// close, or from a tick that read no open Plan (`BrigadeNameFacts::plan`),
    /// not from this.
    pub fn sync_glance(
        &mut self,
        brigade_id: BrigadeId,
        glance: Option<&PlanGlance>,
    ) -> Option<i64> {
        let glance = glance?;
        let other_plan = self
            .daemons
            .get(&brigade_id)
            .is_some_and(|number| *number != glance.number);
        let draft_gone = self.clients.get(&brigade_id).is_some_and(|client| {
            client.started_on_draft && glance.latest_version >= client.version && !glance.pending
        });
        (other_plan || draft_gone)
            .then(|| self.forget(brigade_id))
            .flatten()
    }

    /// What the tick's glance of the brigade's open Plan calls for in the review
    /// crit shows (see [`FollowTick`]).
    ///
    /// The page is moved only when it is waiting for the agent: the daemon is
    /// listened to, no round waits for a Finish, no comments are being read and no
    /// approval is out. A round that waits is left as it is, because the operator
    /// may be in the middle of reading it and a draft that replaces the text under
    /// their cursor is worse than one that waits (the tab moves when that round
    /// ends in a rejection). A glance that could not be read (`None`) says
    /// nothing, as in [`Self::sync_glance`].
    pub fn follow(&mut self, brigade_id: BrigadeId, glance: Option<&PlanGlance>) -> FollowTick {
        let Some(glance) = glance else {
            return FollowTick::Nothing;
        };
        if glance.pending {
            self.draft_seen
                .insert(brigade_id, (glance.number, glance.latest_version));
        } else {
            self.draft_seen.remove(&brigade_id);
        }
        let Some(client) = self.clients.get(&brigade_id) else {
            return FollowTick::Nothing;
        };
        let newer = glance.pending
            && glance.number == client.number
            && glance.latest_version > client.version;
        if !newer {
            return FollowTick::Nothing;
        }
        match client.ear {
            Ear::Round => {
                let said = (client.generation, glance.latest_version);
                if self.overtaken.get(&brigade_id) == Some(&said) {
                    return FollowTick::Nothing;
                }
                self.overtaken.insert(brigade_id, said);
                FollowTick::Overtaken {
                    number: client.number,
                    shown: client.version,
                    draft: glance.latest_version,
                }
            }
            Ear::Listening
                if !client.reading_comments && !self.approving.contains_key(&brigade_id) =>
            {
                let asked = self.following.get(&brigade_id).is_some_and(|asked| {
                    asked.generation == client.generation
                        && (asked.in_flight || asked.latest == glance.latest_version)
                });
                if asked {
                    return FollowTick::Nothing;
                }
                self.following.insert(
                    brigade_id,
                    Following {
                        generation: client.generation,
                        latest: glance.latest_version,
                        in_flight: true,
                    },
                );
                FollowTick::Read {
                    number: client.number,
                    generation: client.generation,
                }
            }
            // Joining and GivingUp are on their way to being heard, or gone; a
            // listener that is reading comments or has an approval out is not
            // waiting for the agent.
            Ear::Listening | Ear::Joining | Ear::GivingUp => FollowTick::Nothing,
        }
    }

    /// The store's answer to the read a [`FollowTick::Read`] asked for.
    pub fn follow_read(
        &mut self,
        brigade_id: BrigadeId,
        generation: u64,
        result: Result<Option<CritDraft>, String>,
        now: Instant,
    ) -> FollowAnswer {
        let Some(client) = self.clients.get(&brigade_id) else {
            return FollowAnswer::Ignore;
        };
        if client.generation != generation {
            return FollowAnswer::Ignore;
        }
        let (number, shown) = (client.number, client.version);
        if let Some(asked) = self.following.get_mut(&brigade_id)
            && asked.generation == generation
        {
            asked.in_flight = false;
        }
        let draft = match result {
            Err(why) => {
                self.notes.insert(
                    brigade_id,
                    format!("could not read the newer draft: {why}; crit stays on version {shown}"),
                );
                return FollowAnswer::Failed;
            }
            Ok(draft) => draft,
        };
        // Judged again on the answer: the read took a moment, and a Finish, an `o`
        // or a newer glance may have come in it. What no longer holds is forgotten,
        // so that the next tick asks again if it still should.
        let moves = self.clients.get(&brigade_id).is_some_and(|client| {
            client.ear == Ear::Listening
                && !client.reading_comments
                && !self.approving.contains_key(&brigade_id)
        });
        let Some(draft) =
            draft.filter(|draft| moves && draft.number == number && draft.version > shown)
        else {
            self.following.remove(&brigade_id);
            return FollowAnswer::Ignore;
        };
        self.following.remove(&brigade_id);
        let started = self.start(brigade_id, number, draft.version, true, now);
        FollowAnswer::Start {
            number,
            version: draft.version,
            shown,
            body: draft.body,
            started,
        }
    }

    /// Whether the brigade's review is open on this very version of Plan `number`
    /// in a tab that is alive: opening it again is then only a matter of showing
    /// the browser the review that is already there. A client that ended with no
    /// verdict, or a review given up, is not; neither is one on another version or
    /// Plan. A daemon that is being listened to is, until banto starts a round in
    /// it.
    pub fn is_waiting_on(&self, brigade_id: BrigadeId, number: i64, version: i64) -> bool {
        self.clients.get(&brigade_id).is_some_and(|client| {
            client.ear != Ear::GivingUp && client.number == number && client.version == version
        })
    }

    /// The version crit is open on for the brigade, while a client waits or the
    /// daemon is heard.
    pub fn waiting_on(&self, brigade_id: BrigadeId) -> Option<i64> {
        self.clients
            .get(&brigade_id)
            .filter(|client| client.ear != Ear::GivingUp)
            .map(|client| client.version)
    }

    pub fn view(&self, brigade_id: BrigadeId, configured: bool) -> CritView {
        let client = self
            .clients
            .get(&brigade_id)
            .filter(|client| client.ear != Ear::GivingUp);
        CritView {
            configured,
            waiting_on: client.map(|client| client.version),
            waiting_plan: client.map(|client| client.number),
            listening: self.is_listening(brigade_id),
            newer_draft: client
                .filter(|client| client.ear == Ear::Round)
                .and_then(|client| {
                    self.draft_seen
                        .get(&brigade_id)
                        .filter(|(number, version)| {
                            *number == client.number && *version > client.version
                        })
                        .map(|(_, version)| *version)
                }),
            note: self.notes.get(&brigade_id).cloned(),
        }
    }

    /// The brigades that have a client (or its comments to read).
    pub fn brigades(&self) -> Vec<BrigadeId> {
        self.clients.keys().copied().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::PlanState;
    use std::sync::OnceLock;

    /// A fixed starting point for the tests' clock, so that two readings of it
    /// differ only by what a test adds.
    #[allow(clippy::disallowed_methods)]
    fn at(millis: u64) -> Instant {
        static BASE: OnceLock<Instant> = OnceLock::new();
        *BASE.get_or_init(Instant::now) + Duration::from_millis(millis)
    }

    fn t0() -> Instant {
        at(0)
    }

    #[test]
    fn the_slug_and_the_arguments_are_the_ones_crit_was_measured_with() {
        assert_eq!(slug("0badcafe", 3, 2), "banto-0badcafe-3-2");
        assert_eq!(
            plan_args("banto-3-2", Path::new("dir/v4.md"), false),
            ["plan", "--name", "banto-3-2", "dir/v4.md"]
        );
        assert_eq!(
            plan_args("banto-3-2", Path::new("dir/v4.md"), true),
            ["plan", "--name", "banto-3-2", "--no-open", "dir/v4.md"]
        );
        assert_eq!(
            comments_args("banto-3-2"),
            ["comments", "--plan", "banto-3-2", "--json"]
        );
        assert_eq!(stop_args(), ["stop"], "never --all");
        assert_eq!(status_args(), ["status", "--json"]);
    }

    #[test]
    fn the_page_is_the_daemons_port_on_localhost_or_an_error_not_a_guess() {
        let running = r#"{"daemon":{"pid":7,"port":41234,"running":true},"round":1,"sessions":[]}"#;
        assert_eq!(daemon_url(running).unwrap(), "http://localhost:41234");
        // A port with no `running` field is read as it stands.
        assert_eq!(
            daemon_url(r#"{"daemon":{"port":80}}"#).unwrap(),
            "http://localhost:80"
        );
        for (bad, why) in [
            ("not json", "did not print JSON"),
            ("{}", "names no daemon"),
            (
                r#"{"daemon":{"port":41234,"running":false}}"#,
                "not running",
            ),
            (r#"{"daemon":{"running":true}}"#, "names no port"),
            (r#"{"daemon":{"port":0}}"#, "names no port"),
            (r#"{"daemon":{"port":70000}}"#, "names no port"),
            (r#"{"daemon":{"port":"41234"}}"#, "names no port"),
        ] {
            let err = daemon_url(bad).unwrap_err();
            assert!(err.contains(why), "{bad}: {err}");
        }
    }

    #[test]
    fn only_a_client_waiting_on_the_same_plan_and_version_is_waiting_on_it() {
        let mut reviews = CritReviews::default();
        assert!(!reviews.is_waiting_on(1, 2, 3), "no client");
        let started = reviews.start(1, 2, 3, true, t0());
        assert!(reviews.is_waiting_on(1, 2, 3));
        assert!(!reviews.is_waiting_on(1, 2, 4), "another version");
        assert!(!reviews.is_waiting_on(1, 9, 3), "another Plan");
        assert!(!reviews.is_waiting_on(5, 2, 3), "another brigade");
        // A rejection: the client is gone, but the daemon is heard, and the tab it
        // serves is still the one that shows this version.
        let Ended::Listen { generation, .. } =
            reviews.ended(1, started.generation, ClientEnd::Rejected, t0())
        else {
            panic!("a rejection attaches a listener");
        };
        assert!(reviews.is_waiting_on(1, 2, 3));
        // A review given up (the listener could not be attached) is not waited on.
        reviews.listened(1, generation, Listened::CannotListen("x".to_string()));
        assert!(!reviews.is_waiting_on(1, 2, 3));
    }

    #[test]
    fn only_exit_zero_and_exactly_one_verdict_line_is_a_verdict() {
        let saved = "Plan 'banto-1-1' saved as v001 (39 bytes)\nStarted crit daemon at http://localhost:1\n";
        assert_eq!(
            read_client_end(Some(0), &format!("{saved}approved: true\n")),
            ClientEnd::Approved
        );
        assert_eq!(
            read_client_end(Some(0), &format!("{saved}approved: false\r\n")),
            ClientEnd::Rejected
        );
        for (code, text) in [
            (Some(0), saved.to_string()),
            (Some(0), format!("{saved}approved: maybe\n")),
            (Some(0), format!("{saved}approved: true\napproved: true\n")),
            (Some(0), format!("{saved}approved: true\napproved: false\n")),
            (Some(1), format!("{saved}approved: true\n")),
            (Some(1), "Error: Review file: x\n".to_string()),
            (None, format!("{saved}approved: true\n")),
            (Some(0), String::new()),
        ] {
            assert!(
                matches!(read_client_end(code, &text), ClientEnd::Unknown(_)),
                "{code:?} {text:?}"
            );
        }
    }

    #[test]
    fn comments_are_counted_from_a_json_array_and_nothing_else() {
        assert_eq!(count_comments("[]"), Ok(0));
        assert_eq!(count_comments("[{\"body\":\"x\"},{}]\n"), Ok(2));
        assert!(count_comments("{}").is_err());
        assert!(count_comments("not json").is_err());
        assert!(count_comments("").is_err());
    }

    #[test]
    fn the_rejection_message_names_the_file_and_what_the_planner_cannot_do() {
        let text = rejection_message(2, 3, 4, Path::new("/d/plans/1-2/comments-v3.json"), None);
        assert!(text.contains("version 3 of Plan 2"), "{text}");
        assert!(text.contains("4 comment(s)"), "{text}");
        assert!(text.contains("/d/plans/1-2/comments-v3.json"), "{text}");
        assert!(text.contains("carried_forward"), "{text}");
        assert!(text.contains("cannot reply"), "{text}");
    }

    #[test]
    fn a_second_start_replaces_the_first_and_the_first_one_s_exit_is_dropped() {
        let mut crit = CritReviews::default();
        let first = crit.start(1, 1, 2, true, t0());
        let second = crit.start(1, 1, 3, true, t0());
        assert_ne!(first.generation, second.generation);
        assert_eq!(second.left_behind, None, "the same Plan's directory");
        assert_eq!(crit.waiting_on(1), Some(3));
        assert_eq!(
            crit.ended(1, first.generation, ClientEnd::Approved, t0()),
            Ended::Ignore,
            "the replaced client's exit decides nothing"
        );
        assert_eq!(
            crit.ended(1, second.generation, ClientEnd::Approved, t0()),
            Ended::Approve {
                number: 1,
                version: 3
            }
        );
        assert_eq!(crit.waiting_on(1), None);
    }

    #[test]
    fn a_start_for_another_plan_says_which_directory_was_left() {
        let mut crit = CritReviews::default();
        crit.start(1, 1, 2, true, t0());
        assert_eq!(crit.start(1, 2, 1, true, t0()).left_behind, Some(1));
    }

    /// The rejected client's listener is attached before anything is read.
    fn rejected_and_attached(crit: &mut CritReviews, generation: u64) -> u64 {
        let Ended::Listen { generation, .. } = crit.ended(1, generation, ClientEnd::Rejected, t0())
        else {
            panic!("a rejection attaches a listener");
        };
        assert_eq!(
            crit.listened(1, generation, Listened::Attached),
            ListenAnswer::ReadComments {
                number: 1,
                version: 2,
                generation
            }
        );
        generation
    }

    #[test]
    fn a_rejection_attaches_the_listener_then_reads_the_comments() {
        let mut crit = CritReviews::default();
        let started = crit.start(1, 1, 2, true, t0());
        let Ended::Listen {
            number,
            version,
            generation,
        } = crit.ended(1, started.generation, ClientEnd::Rejected, t0())
        else {
            panic!("a rejection attaches a listener");
        };
        assert_eq!((number, version), (1, 2));
        assert_ne!(generation, started.generation, "the listener is a new ear");
        assert_eq!(
            crit.waiting_on(1),
            Some(2),
            "the daemon is still heard: the version it shows is not forgotten"
        );
        assert!(crit.is_waiting_on(1, 1, 2));
        assert_eq!(
            crit.ended(1, started.generation, ClientEnd::Rejected, t0()),
            Ended::Ignore,
            "the client's own end is handled once"
        );
        assert_eq!(
            crit.comments_read(1, generation, Ok(1)),
            CommentsRead {
                answer: CommentsAnswered::Ignore,
                stop: None
            },
            "nothing is read before the listener is attached"
        );
    }

    #[test]
    fn a_mismatch_sends_nothing_and_a_start_clears_the_note() {
        let mut crit = CritReviews::default();
        let started = crit.start(1, 1, 2, true, t0());
        let generation = rejected_and_attached(&mut crit, started.generation);
        assert_eq!(
            crit.comments_read(1, generation + 1, Ok(1)).answer,
            CommentsAnswered::Ignore
        );
        assert_eq!(
            crit.comments_read(1, generation, Ok(0)).answer,
            CommentsAnswered::Mismatch
        );
        assert!(
            crit.view(1, true)
                .note
                .unwrap()
                .contains("holds no comments")
        );

        let again = crit.start(1, 1, 2, true, t0());
        assert_eq!(crit.view(1, true).note, None, "a new start clears the note");
        let generation = rejected_and_attached(&mut crit, again.generation);
        assert_eq!(
            crit.comments_read(1, generation, Ok(3)).answer,
            CommentsAnswered::Send {
                number: 1,
                version: 2,
                newer_draft: None
            }
        );
    }

    #[test]
    fn an_undecided_exit_leaves_a_note_and_approves_nothing() {
        let mut crit = CritReviews::default();
        let started = crit.start(1, 1, 2, true, t0());
        assert_eq!(
            crit.ended(
                1,
                started.generation,
                ClientEnd::Unknown("why".to_string()),
                t0()
            ),
            Ended::Undecided { number: 1 }
        );
        assert_eq!(crit.view(1, true).note.as_deref(), Some("why"));
        assert_eq!(crit.waiting_on(1), None);
    }

    fn glance(number: i64, latest_version: i64, pending: bool) -> PlanGlance {
        PlanGlance {
            number,
            latest_version,
            state: if pending {
                PlanState::Drafting
            } else {
                PlanState::Approved
            },
            pending,
        }
    }

    #[test]
    fn a_draft_approved_elsewhere_or_a_plan_that_moved_on_makes_the_client_moot() {
        let mut crit = CritReviews::default();
        crit.start(1, 1, 2, true, t0());
        assert_eq!(crit.sync_glance(1, Some(&glance(1, 2, true))), None);
        assert_eq!(
            crit.sync_glance(1, Some(&glance(1, 3, true))),
            None,
            "a newer draft"
        );
        assert_eq!(
            crit.sync_glance(1, None),
            None,
            "a store that could not be read says nothing"
        );
        assert_eq!(crit.sync_glance(1, Some(&glance(1, 2, false))), Some(1));
        assert_eq!(crit.waiting_on(1), None);

        // A newer draft came while the client waited (above, not moot), and it
        // was then approved or released by another route: the version the client
        // is open on is no longer the one to decide.
        crit.start(1, 1, 2, true, t0());
        assert_eq!(crit.sync_glance(1, Some(&glance(1, 3, true))), None);
        assert_eq!(
            crit.sync_glance(1, Some(&glance(1, 3, false))),
            Some(1),
            "the newer version is in force, and the client is on an older draft"
        );
        assert_eq!(crit.waiting_on(1), None);

        crit.start(1, 1, 2, true, t0());
        assert_eq!(crit.sync_glance(1, Some(&glance(2, 1, true))), Some(1));

        // Opened on the version in force: it was never a draft to be approved.
        crit.start(1, 1, 2, false, t0());
        assert_eq!(crit.sync_glance(1, Some(&glance(1, 2, false))), None);
        assert_eq!(crit.waiting_on(1), Some(2));
    }

    #[test]
    fn forgetting_names_the_plan_and_clears_the_note() {
        let mut crit = CritReviews::default();
        assert_eq!(crit.forget(1), None);
        let started = crit.start(1, 4, 2, true, t0());
        assert_eq!(crit.forget(1), Some(4));
        assert_eq!(
            crit.ended(1, started.generation, ClientEnd::Approved, t0()),
            Ended::Ignore,
            "what was forgotten approves nothing"
        );
    }

    fn finish_body(content: &str) -> String {
        serde_json::json!({"type": "finish", "filename": "", "content": content}).to_string()
    }

    #[test]
    fn read_finish_event_takes_only_a_json_boolean_in_a_finish() {
        let approved = |flag: &str| {
            finish_body(&format!(
                "{{\"approved\":{flag},\"comments\":[{{\"body\":\"not read\"}}]}}"
            ))
        };
        for (status, body, want) in [
            (
                200,
                approved("true"),
                FinishRead::Verdict(Verdict::Approved),
            ),
            (
                200,
                approved("false"),
                FinishRead::Verdict(Verdict::Rejected),
            ),
            // Other fields, and a filename, change nothing.
            (
                200,
                serde_json::json!({
                    "type": "finish",
                    "filename": "plan.md",
                    "extra": 1,
                    "content": "{\"approved\":true,\"prompt\":\"x\"}",
                })
                .to_string(),
                FinishRead::Verdict(Verdict::Approved),
            ),
            // The ends that say nothing: asked again after `crit status`.
            (504, String::new(), FinishRead::NoVerdict),
            (504, approved("true"), FinishRead::NoVerdict),
            (200, String::new(), FinishRead::NoVerdict),
            (200, "  \r\n".to_string(), FinishRead::NoVerdict),
        ] {
            assert_eq!(read_finish_event(status, &body), want, "{status} {body}");
        }
        for (what, body) in [
            ("approved as a string", approved("\\\"true\\\"")),
            ("approved as a number", approved("1")),
            ("approved missing", finish_body("{\"comments\":[]}")),
            ("content not JSON", finish_body("approved: true")),
            ("content absent", "{\"type\":\"finish\"}".to_string()),
            (
                "content not text",
                "{\"type\":\"finish\",\"content\":{\"approved\":true}}".to_string(),
            ),
            (
                "not a finish",
                serde_json::json!({"type": "edit-detected", "content": "{\"approved\":true}"})
                    .to_string(),
            ),
            (
                "type missing",
                serde_json::json!({"content": "{\"approved\":true}"}).to_string(),
            ),
            ("body not JSON", "approved: true".to_string()),
            ("body a list", "[]".to_string()),
        ] {
            assert!(
                matches!(read_finish_event(200, &body), FinishRead::Unreadable(_)),
                "{what}: {:?}",
                read_finish_event(200, &body)
            );
        }
    }

    #[test]
    fn what_read_finish_event_says_never_carries_the_operators_words() {
        let secret = "SECRET-COMMENT-TEXT";
        let body = finish_body(&format!(
            "{{\"approved\":\"yes\",\"comments\":[{{\"body\":\"{secret}\"}}]}}"
        ));
        let FinishRead::Unreadable(why) = read_finish_event(200, &body) else {
            panic!("a string is not a verdict");
        };
        assert!(!why.contains(secret), "{why}");
    }

    // ---- following the Planner's newer draft -------------------------------

    fn draft(version: i64) -> CritDraft {
        CritDraft {
            number: 1,
            version,
            body: format!("text of {version}"),
        }
    }

    /// A review of version `version` whose first round was rejected, whose
    /// comments were read and whose daemon is heard by the listener: the ear's
    /// generation.
    fn listening_on(crit: &mut CritReviews, version: i64) -> u64 {
        let started = crit.start(1, 1, version, true, t0());
        let generation = rejected_and_attached(crit, started.generation);
        assert!(matches!(
            crit.comments_read(1, generation, Ok(1)).answer,
            CommentsAnswered::Send { .. }
        ));
        generation
    }

    #[test]
    fn a_listened_review_follows_a_newer_draft_with_one_read_and_no_stop() {
        let mut crit = CritReviews::default();
        let listener = listening_on(&mut crit, 2);
        assert_eq!(
            crit.follow(1, Some(&glance(1, 3, true))),
            FollowTick::Read {
                number: 1,
                generation: listener
            }
        );
        // Asked once while the answer is out.
        assert_eq!(
            crit.follow(1, Some(&glance(1, 3, true))),
            FollowTick::Nothing
        );
        assert_eq!(
            crit.follow(1, Some(&glance(1, 4, true))),
            FollowTick::Nothing
        );
        let FollowAnswer::Start {
            number,
            version,
            shown,
            body,
            started,
        } = crit.follow_read(1, listener, Ok(Some(draft(4))), at(10))
        else {
            panic!("the answer starts the round");
        };
        assert_eq!((number, version, shown), (1, 4, 2));
        assert_eq!(
            body, "text of 4",
            "the body comes with the version it names"
        );
        assert!(
            !started.replaced_before_finish && started.left_behind.is_none(),
            "the tab that is open is joined: nothing is stopped"
        );
        assert_eq!(crit.waiting_on(1), Some(4));
        assert!(!crit.is_listening(1), "a round waits for its Finish now");
        // The new client is the ear: the listener's late report is not.
        assert_eq!(
            crit.listened(1, listener, Listened::Heard(Verdict::Approved)),
            ListenAnswer::Ignore
        );
    }

    #[test]
    fn a_round_waiting_for_its_finish_is_not_moved_and_is_counted_once() {
        let mut crit = CritReviews::default();
        crit.start(1, 1, 2, true, t0());
        assert_eq!(
            crit.follow(1, Some(&glance(1, 3, true))),
            FollowTick::Overtaken {
                number: 1,
                shown: 2,
                draft: 3
            }
        );
        assert_eq!(
            crit.follow(1, Some(&glance(1, 3, true))),
            FollowTick::Nothing
        );
        assert_eq!(crit.waiting_on(1), Some(2), "the page stays on version 2");
        let view = crit.view(1, true);
        assert_eq!(view.newer_draft, Some(3));
        assert!(!view.listening);
        // Another draft is another overtaking.
        assert_eq!(
            crit.follow(1, Some(&glance(1, 4, true))),
            FollowTick::Overtaken {
                number: 1,
                shown: 2,
                draft: 4
            }
        );
        assert_eq!(crit.view(1, true).newer_draft, Some(4));
        // A draft that was decided is not newer than anything to read.
        crit.follow(1, Some(&glance(1, 4, false)));
        assert_eq!(crit.view(1, true).newer_draft, None);
    }

    #[test]
    fn a_rejection_of_the_overtaken_round_tells_the_planner_and_then_follows() {
        let mut crit = CritReviews::default();
        let started = crit.start(1, 1, 2, true, t0());
        crit.follow(1, Some(&glance(1, 3, true)));
        let Ended::Listen { generation, .. } =
            crit.ended(1, started.generation, ClientEnd::Rejected, t0())
        else {
            panic!("a rejection attaches a listener");
        };
        // Until the comments are read and sent, nothing moves.
        assert_eq!(
            crit.follow(1, Some(&glance(1, 3, true))),
            FollowTick::Nothing
        );
        assert!(matches!(
            crit.listened(1, generation, Listened::Attached),
            ListenAnswer::ReadComments { .. }
        ));
        assert_eq!(
            crit.follow(1, Some(&glance(1, 3, true))),
            FollowTick::Nothing
        );
        assert_eq!(
            crit.comments_read(1, generation, Ok(2)).answer,
            CommentsAnswered::Send {
                number: 1,
                version: 2,
                newer_draft: Some(3)
            },
            "the comments are told to be those of version 2"
        );
        assert_eq!(
            crit.follow(1, Some(&glance(1, 3, true))),
            FollowTick::Read {
                number: 1,
                generation
            }
        );
    }

    #[test]
    fn an_approval_of_the_overtaken_round_is_for_the_version_it_showed() {
        let mut crit = CritReviews::default();
        let started = crit.start(1, 1, 2, true, t0());
        crit.follow(1, Some(&glance(1, 3, true)));
        assert_eq!(
            crit.ended(1, started.generation, ClientEnd::Approved, at(60_000)),
            Ended::Approve {
                number: 1,
                version: 2
            },
            "the store answers it as stale; banto never approves version 3 by it"
        );
    }

    #[test]
    fn an_answer_that_comes_after_the_conditions_changed_is_dropped() {
        let ask = |crit: &mut CritReviews| {
            let listener = listening_on(crit, 2);
            assert!(matches!(
                crit.follow(1, Some(&glance(1, 3, true))),
                FollowTick::Read { .. }
            ));
            listener
        };
        // A rejection came while the read was out: its comments go first.
        let mut crit = CritReviews::default();
        let listener = ask(&mut crit);
        assert_eq!(
            crit.listened(1, listener, Listened::Heard(Verdict::Rejected)),
            ListenAnswer::ReadComments {
                number: 1,
                version: 2,
                generation: listener
            }
        );
        assert_eq!(
            crit.follow_read(1, listener, Ok(Some(draft(3))), at(5)),
            FollowAnswer::Ignore
        );
        assert_eq!(crit.waiting_on(1), Some(2));
        crit.comments_read(1, listener, Ok(1));
        assert!(
            matches!(
                crit.follow(1, Some(&glance(1, 3, true))),
                FollowTick::Read { .. }
            ),
            "once the comments are in, the draft is asked for again"
        );
        // An approval came while the read was out.
        let mut crit = CritReviews::default();
        let listener = ask(&mut crit);
        assert!(matches!(
            crit.listened(1, listener, Listened::Heard(Verdict::Approved)),
            ListenAnswer::Approve { .. }
        ));
        assert_eq!(
            crit.follow_read(1, listener, Ok(Some(draft(3))), at(5)),
            FollowAnswer::Ignore
        );
        // `o` replaced the ear.
        let mut crit = CritReviews::default();
        let listener = ask(&mut crit);
        let by_hand = crit.start(1, 1, 3, true, at(1));
        assert_eq!(
            crit.follow_read(1, listener, Ok(Some(draft(3))), at(5)),
            FollowAnswer::Ignore
        );
        assert_eq!(crit.waiting_on(1), Some(3));
        assert!(crit.is_waiting_on(1, 1, 3));
        assert_ne!(by_hand.generation, listener);
        // The review ended.
        let mut crit = CritReviews::default();
        let listener = ask(&mut crit);
        crit.forget(1);
        assert_eq!(
            crit.follow_read(1, listener, Ok(Some(draft(3))), at(5)),
            FollowAnswer::Ignore
        );
        assert!(!crit.has_review(1));
        // What came back is no newer draft of this Plan.
        for answer in [
            Ok(None),
            Ok(Some(draft(2))),
            Ok(Some(draft(1))),
            Ok(Some(CritDraft {
                number: 2,
                ..draft(3)
            })),
        ] {
            let mut crit = CritReviews::default();
            let listener = ask(&mut crit);
            assert_eq!(
                crit.follow_read(1, listener, answer.clone(), at(5)),
                FollowAnswer::Ignore,
                "{answer:?}"
            );
            assert_eq!(crit.waiting_on(1), Some(2));
            assert!(
                matches!(
                    crit.follow(1, Some(&glance(1, 3, true))),
                    FollowTick::Read { .. }
                ),
                "a read that found nothing to follow is asked again: {answer:?}"
            );
        }
    }

    #[test]
    fn a_read_that_failed_is_not_asked_again_for_the_same_draft() {
        let mut crit = CritReviews::default();
        let listener = listening_on(&mut crit, 2);
        crit.follow(1, Some(&glance(1, 3, true)));
        assert_eq!(
            crit.follow_read(1, listener, Err("locked".to_string()), at(5)),
            FollowAnswer::Failed
        );
        assert!(
            crit.view(1, true)
                .note
                .is_some_and(|note| note.contains("locked"))
        );
        assert_eq!(
            crit.follow(1, Some(&glance(1, 3, true))),
            FollowTick::Nothing
        );
        assert!(
            matches!(
                crit.follow(1, Some(&glance(1, 4, true))),
                FollowTick::Read { .. }
            ),
            "another draft is another try"
        );
    }

    #[test]
    fn nothing_is_started_without_a_review_that_is_listened_to() {
        let newer = glance(1, 3, true);
        // No record at all.
        let mut crit = CritReviews::default();
        assert_eq!(crit.follow(1, Some(&newer)), FollowTick::Nothing);
        // The first round's client has not ended: it is the overtaken-round case.
        // A rejection whose listener is not attached yet.
        let mut crit = CritReviews::default();
        let started = crit.start(1, 1, 2, false, t0());
        let Ended::Listen { generation, .. } =
            crit.ended(1, started.generation, ClientEnd::Rejected, t0())
        else {
            panic!("listen");
        };
        assert_eq!(crit.follow(1, Some(&newer)), FollowTick::Nothing);
        // A review that cannot be listened to: its comments are delivered and it
        // ends, so the next round opens in a new tab by the operator's own `o`.
        assert!(matches!(
            crit.listened(1, generation, Listened::CannotListen("x".to_string())),
            ListenAnswer::ReadComments { .. }
        ));
        assert_eq!(crit.follow(1, Some(&newer)), FollowTick::Nothing);
        let read = crit.comments_read(1, generation, Ok(1));
        assert_eq!(read.stop, Some(1));
        assert_eq!(crit.follow(1, Some(&newer)), FollowTick::Nothing);
        // A review that ended with no verdict leaves no record to follow.
        let mut crit = CritReviews::default();
        let listener = listening_on(&mut crit, 2);
        crit.listened(1, listener, Listened::Gone);
        assert_eq!(crit.follow(1, Some(&newer)), FollowTick::Nothing);
        // Not newer, not a draft, not this Plan, or not read at all.
        let mut crit = CritReviews::default();
        listening_on(&mut crit, 2);
        for glance in [
            Some(glance(1, 2, true)),
            Some(glance(1, 3, false)),
            Some(glance(2, 9, true)),
            None,
        ] {
            assert_eq!(
                crit.follow(1, glance.as_ref()),
                FollowTick::Nothing,
                "{glance:?}"
            );
        }
    }

    #[test]
    fn an_approval_right_after_a_round_joined_a_live_daemon_is_not_believed() {
        let follow = |crit: &mut CritReviews, at_ms: u64| {
            let listener = listening_on(crit, 2);
            crit.follow(1, Some(&glance(1, 3, true)));
            let FollowAnswer::Start { started, .. } =
                crit.follow_read(1, listener, Ok(Some(draft(3))), at(at_ms))
            else {
                panic!("started");
            };
            started.generation
        };
        // Just inside the guard: the Finish may be the round before's.
        let mut crit = CritReviews::default();
        let generation = follow(&mut crit, 10_000);
        let guard = APPROVAL_GUARD.as_millis() as u64;
        assert_eq!(
            crit.ended(1, generation, ClientEnd::Approved, at(10_000 + guard - 1)),
            Ended::Undecided { number: 1 }
        );
        assert!(
            crit.view(1, true)
                .note
                .is_some_and(|note| note.contains("version 3"))
        );
        assert!(!crit.has_review(1), "the daemon is stopped by the caller");
        // At the guard's end it is the operator's.
        let mut crit = CritReviews::default();
        let generation = follow(&mut crit, 10_000);
        assert_eq!(
            crit.ended(1, generation, ClientEnd::Approved, at(10_000 + guard)),
            Ended::Approve {
                number: 1,
                version: 3
            }
        );
        // A rejection is believed at once: it only sends comments.
        let mut crit = CritReviews::default();
        let generation = follow(&mut crit, 10_000);
        assert!(matches!(
            crit.ended(1, generation, ClientEnd::Rejected, at(10_001)),
            Ended::Listen { .. }
        ));
        // `o` on a live daemon is a joined round as well.
        let mut crit = CritReviews::default();
        listening_on(&mut crit, 2);
        let by_hand = crit.start(1, 1, 3, true, at(20_000));
        assert_eq!(
            crit.ended(1, by_hand.generation, ClientEnd::Approved, at(20_100)),
            Ended::Undecided { number: 1 }
        );
        // A daemon's first round has no round before it.
        let mut crit = CritReviews::default();
        let first = crit.start(1, 1, 2, true, at(30_000));
        assert_eq!(
            crit.ended(1, first.generation, ClientEnd::Approved, at(30_010)),
            Ended::Approve {
                number: 1,
                version: 2
            }
        );
    }

    /// Whatever the order of what happens, a round is started by the tick's own
    /// reading only from a daemon that is listened to with no comments being read
    /// and no approval pending, and only on a newer draft of the same Plan.
    #[test]
    fn whatever_the_order_an_automatic_start_comes_only_from_a_listened_review() {
        let mut seed: u64 = 0xD1B5_4A32_D192_ED03;
        let mut next = move |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        let mut crit = CritReviews::default();
        let mut clock = 0u64;
        let mut started_by_follow = 0;
        for step in 0..30_000 {
            clock += 1 + next(400);
            let brigade = 1 + next(2) as BrigadeId;
            let client = crit.clients.get(&brigade).cloned();
            let generation = client.as_ref().map_or(9_999, |c| c.generation);
            match next(16) {
                0 => {
                    crit.start(brigade, 1, 1 + next(4) as i64, true, at(clock));
                }
                1 | 8 => {
                    crit.ended(
                        brigade,
                        generation,
                        match next(3) {
                            0 => ClientEnd::Approved,
                            1 => ClientEnd::Rejected,
                            _ => ClientEnd::Unknown("x".to_string()),
                        },
                        at(clock),
                    );
                }
                2 | 9 | 10 => {
                    crit.listened(
                        brigade,
                        generation,
                        match next(5) {
                            0 | 1 => Listened::Attached,
                            2 => Listened::Heard(Verdict::Rejected),
                            3 => Listened::Heard(Verdict::Approved),
                            _ => Listened::Gone,
                        },
                    );
                }
                3 | 11 => {
                    crit.comments_read(brigade, generation, Ok(next(3) as usize));
                }
                4 => {
                    if next(6) == 0 {
                        crit.forget(brigade);
                    }
                }
                12..=14 => {
                    // Whatever step the review is at, the way on: what a quiet
                    // operator and a busy Planner do. Left to chance the walk
                    // seldom gets as far as a start.
                    let Some(client) = client else { continue };
                    match client.ear {
                        Ear::Round => {
                            crit.ended(brigade, generation, ClientEnd::Rejected, at(clock));
                        }
                        Ear::Joining => {
                            crit.listened(brigade, generation, Listened::Attached);
                        }
                        Ear::GivingUp => {
                            crit.comments_read(brigade, generation, Ok(1));
                        }
                        Ear::Listening if client.reading_comments => {
                            crit.comments_read(brigade, generation, Ok(1));
                        }
                        Ear::Listening => {
                            let newest = client.version + 1 + next(2) as i64;
                            if let FollowTick::Read { generation, .. } =
                                crit.follow(brigade, Some(&glance(1, newest, true)))
                            {
                                assert_eq!(generation, client.generation, "step {step}");
                                if let FollowAnswer::Start { version, .. } = crit.follow_read(
                                    brigade,
                                    generation,
                                    Ok(Some(draft(newest))),
                                    at(clock),
                                ) {
                                    started_by_follow += 1;
                                    assert_eq!(version, newest, "step {step}");
                                    assert_eq!(
                                        crit.clients[&brigade].ear,
                                        Ear::Round,
                                        "step {step}"
                                    );
                                }
                            }
                        }
                    }
                }
                5 | 6 | 15 => {
                    let latest = 1 + next(6) as i64;
                    let tick = crit.follow(brigade, Some(&glance(1, latest, next(4) != 0)));
                    if let FollowTick::Read { generation, .. } = tick {
                        let client = crit.clients.get(&brigade).expect("a read needs a client");
                        assert_eq!(client.ear, Ear::Listening, "step {step}");
                        assert!(!client.reading_comments, "step {step}");
                        assert!(!crit.approving.contains_key(&brigade), "step {step}");
                        assert_eq!(client.generation, generation, "step {step}");
                    }
                }
                _ => {
                    let version = 1 + next(6) as i64;
                    let answer = match next(4) {
                        0 => Ok(None),
                        1 => Err("x".to_string()),
                        _ => Ok(Some(draft(version))),
                    };
                    let before = crit.clients.get(&brigade).cloned();
                    let was_approving = crit.approving.contains_key(&brigade);
                    if let FollowAnswer::Start {
                        version,
                        shown,
                        started,
                        ..
                    } = crit.follow_read(brigade, generation, answer, at(clock))
                    {
                        started_by_follow += 1;
                        let before = before.expect("a start needs the client it replaces");
                        assert_eq!(before.ear, Ear::Listening, "step {step}");
                        assert!(!before.reading_comments, "step {step}");
                        assert!(!was_approving, "step {step}");
                        assert!(version > before.version, "step {step}");
                        assert_eq!(shown, before.version, "step {step}");
                        assert!(
                            !started.replaced_before_finish && started.left_behind.is_none(),
                            "step {step}"
                        );
                        let now = &crit.clients[&brigade];
                        assert_eq!(now.ear, Ear::Round, "step {step}");
                        assert_eq!(now.version, version, "step {step}");
                    }
                }
            }
        }
        assert!(
            started_by_follow > 50,
            "the walk reaches the start often enough to mean something: {started_by_follow}"
        );
    }

    /// Any order of starts, ends, reports, comments and stops, on two brigades:
    /// a record has exactly the one ear the last start or rejection gave it, any
    /// other ear's report changes nothing, and what is asked of the store as an
    /// approval is always the version banto last gave that brigade's daemon.
    #[test]
    fn whatever_the_order_one_ear_is_current_and_an_approval_is_for_the_version_shown() {
        let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next = move |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        let mut crit = CritReviews::default();
        // Per brigade: the version of the last start, the current ear's generation,
        // and every generation that was once an ear.
        let mut shown: HashMap<BrigadeId, i64> = HashMap::new();
        let mut current: HashMap<BrigadeId, u64> = HashMap::new();
        let mut past: HashMap<BrigadeId, Vec<u64>> = HashMap::new();
        for step in 0..20_000 {
            let brigade = 1 + next(2) as BrigadeId;
            let op = next(9);
            let alive = crit.brigades().contains(&brigade);
            // A generation that is not the current ear's: an old one, or one never issued.
            let stale = past
                .get(&brigade)
                .and_then(|all| {
                    all.iter()
                        .rev()
                        .find(|g| Some(**g) != current.get(&brigade).copied())
                })
                .copied()
                .unwrap_or(9_999);
            let ear = current.get(&brigade).copied().unwrap_or(9_999);
            let before = format!("{:?}", crit.view(brigade, true));
            match op {
                0 | 1 => {
                    let version = 1 + next(4) as i64;
                    let started = crit.start(brigade, 1, version, next(2) == 0, t0());
                    shown.insert(brigade, version);
                    current.insert(brigade, started.generation);
                    past.entry(brigade).or_default().push(started.generation);
                }
                2 => {
                    let end = match next(3) {
                        0 => ClientEnd::Approved,
                        1 => ClientEnd::Rejected,
                        _ => ClientEnd::Unknown("x".to_string()),
                    };
                    match crit.ended(brigade, ear, end, t0()) {
                        Ended::Approve { version, .. } => {
                            assert_eq!(Some(&version), shown.get(&brigade), "step {step}");
                            current.remove(&brigade);
                        }
                        Ended::Listen {
                            version,
                            generation,
                            ..
                        } => {
                            assert_eq!(Some(&version), shown.get(&brigade), "step {step}");
                            assert_ne!(generation, ear, "the listener is a new ear");
                            current.insert(brigade, generation);
                            past.entry(brigade).or_default().push(generation);
                        }
                        Ended::Undecided { .. } => {
                            current.remove(&brigade);
                        }
                        Ended::Ignore => {}
                    }
                }
                3 | 4 => {
                    let heard = match next(7) {
                        0 => Listened::Attached,
                        1 => Listened::Heard(Verdict::Approved),
                        2 => Listened::Heard(Verdict::Rejected),
                        3 => Listened::CannotListen("x".to_string()),
                        4 => Listened::Gone,
                        5 => Listened::Silent("x".to_string()),
                        _ => Listened::Attached,
                    };
                    match crit.listened(brigade, ear, heard) {
                        ListenAnswer::Approve { version, .. } => {
                            assert_eq!(Some(&version), shown.get(&brigade), "step {step}");
                        }
                        ListenAnswer::ReadComments {
                            version,
                            generation,
                            ..
                        } => {
                            assert_eq!(Some(&version), shown.get(&brigade), "step {step}");
                            assert_eq!(generation, ear);
                        }
                        ListenAnswer::StopNow { .. } | ListenAnswer::Gone { .. } => {
                            current.remove(&brigade);
                        }
                        ListenAnswer::Ignore => {}
                    }
                }
                5 => {
                    let read = crit.comments_read(brigade, ear, Ok(next(3) as usize));
                    if read.stop.is_some() {
                        current.remove(&brigade);
                    }
                    if let CommentsAnswered::Send { version, .. } = read.answer {
                        assert_eq!(Some(&version), shown.get(&brigade), "step {step}");
                    }
                }
                6 => {
                    // A stop, by any of the causes: the record is gone.
                    crit.forget(brigade);
                    current.remove(&brigade);
                }
                7 => {
                    // Every other ear's report: nothing happens.
                    let state = format!("{:?}", crit.view(brigade, true));
                    assert_eq!(
                        crit.ended(brigade, stale, ClientEnd::Approved, t0()),
                        Ended::Ignore,
                        "step {step}"
                    );
                    assert_eq!(
                        crit.listened(brigade, stale, Listened::Heard(Verdict::Approved)),
                        ListenAnswer::Ignore,
                        "step {step}"
                    );
                    assert_eq!(
                        crit.listened(brigade, stale, Listened::Gone),
                        ListenAnswer::Ignore,
                        "step {step}"
                    );
                    assert_eq!(
                        crit.comments_read(brigade, stale, Ok(1)).answer,
                        CommentsAnswered::Ignore,
                        "step {step}"
                    );
                    assert_eq!(
                        state,
                        format!("{:?}", crit.view(brigade, true)),
                        "step {step}"
                    );
                }
                _ => {
                    // A glance that settles the Plan: the draft was decided elsewhere.
                    if crit
                        .sync_glance(brigade, Some(&glance(1, 9, false)))
                        .is_some()
                    {
                        current.remove(&brigade);
                    }
                }
            }
            // The record and the ear agree: no record means no current ear.
            let now_alive = crit.brigades().contains(&brigade);
            assert_eq!(
                now_alive,
                current.contains_key(&brigade),
                "step {step} op {op} (was alive: {alive}, before {before})"
            );
            if now_alive && crit.view(brigade, true).waiting_on.is_some() {
                assert!(
                    crit.is_waiting_on(brigade, 1, shown[&brigade]),
                    "step {step}"
                );
            }
        }
    }

    #[test]
    fn the_daemon_state_and_the_health_are_read_strictly() {
        for (json, want) in [
            (
                r#"{"daemon":{"pid":1,"port":5000,"running":true}}"#,
                DaemonState::Running(5000),
            ),
            (r#"{"daemon":{"port":5000}}"#, DaemonState::Running(5000)),
            (r#"{"daemon":{"running":false}}"#, DaemonState::Stopped),
            (
                r#"{"daemon":{"running":false,"port":5000}}"#,
                DaemonState::Stopped,
            ),
            (r#"{"daemon":{"running":true}}"#, DaemonState::Unreadable),
            (r#"{"daemon":{"port":70000}}"#, DaemonState::Unreadable),
            (r#"{"daemon":{"port":0}}"#, DaemonState::Unreadable),
            (r#"{}"#, DaemonState::Unreadable),
            ("not json", DaemonState::Unreadable),
        ] {
            assert_eq!(read_daemon_state(json), want, "{json}");
        }
        assert_eq!(
            read_health(200, r#"{"api_version":1,"status":"ok"}"#),
            Ok(())
        );
        for (status, body, why) in [
            (200, r#"{"api_version":2}"#, "api_version_2"),
            (200, r#"{"api_version":0}"#, "api_version_0"),
            (200, r#"{"status":"ok"}"#, "api_version_missing"),
            (200, r#"{"api_version":"1"}"#, "api_version_missing"),
            (200, "<html>", "health_not_json"),
            (404, "", "no_endpoint"),
            (500, "{}", "health_status"),
        ] {
            assert_eq!(read_health(status, body), Err(why.to_string()), "{body}");
        }
    }
}
