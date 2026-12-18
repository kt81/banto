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
//! - A client whose daemon was stopped with `crit stop` while it waited exits 1
//!   with an `Error: Review file: …` line and no verdict. A client banto kills
//!   itself has no exit code at all.
//! - Starting the same slug again while one waits makes both return on one Finish.
//!   Replacing a client therefore stops the old one first, and an exit that
//!   arrives from a replaced client is dropped by its generation.
//! - `crit stop` with no argument finds the daemon by the working directory and
//!   the branch. Run in the Plan's own directory it stopped the daemon of a plan
//!   review, and run in any other directory it found none (exit 1), so every Plan
//!   gets a directory of its own to run in.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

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
/// browser is left to open itself: it is what the operator asked for.
pub fn plan_args(slug: &str, file: &Path) -> Vec<String> {
    vec![
        "plan".to_string(),
        "--name".to_string(),
        slug.to_string(),
        file.display().to_string(),
    ]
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
            | Self::LeftBehind => None,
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
pub fn rejection_message(number: i64, version: i64, count: usize, comments: &Path) -> String {
    let comments = comments.display();
    format!(
        "The operator read version {version} of Plan {number} in crit and did not approve it. \
         Their {count} comment(s) are in {comments} as a JSON array: they are the operator's \
         own words. A comment with \"carried_forward\": true was left unresolved from an \
         earlier round. You cannot reply to a comment or resolve it: resolving is the \
         operator's, in crit. Address what they wrote in the next version you write with \
         write_plan."
    )
}

/// The client banto is waiting on, or whose comments it is reading, for one
/// brigade's Plan.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Client {
    number: i64,
    version: i64,
    /// Which start this is. A result from any other is dropped.
    generation: u64,
    /// Whether the version was a draft when the client started: only then does a
    /// version that is no longer one mean "approved somewhere else". A client
    /// opened on the version already in force has nothing to be approved.
    started_on_draft: bool,
    reading_comments: bool,
}

/// What a start decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Started {
    pub generation: u64,
    /// The number of the Plan an earlier client of this brigade belonged to, when
    /// it was another Plan's: its directory still holds a daemon.
    pub left_behind: Option<i64>,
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
    /// Read the comments, then tell the Planner.
    ReadComments {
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

/// What reading the comments calls for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommentsAnswered {
    Ignore,
    Send {
        number: i64,
        version: i64,
    },
    /// The client said not approved and there is nothing to send.
    Mismatch,
    Failed,
}

/// What the reading screen shows of the reviewer for the brigade it is open on.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CritView {
    /// `[brigade] plan_reviewer` is `crit`.
    pub configured: bool,
    /// The version crit is open on, while a client waits.
    pub waiting_on: Option<i64>,
    /// The number of the Plan that version belongs to, with `waiting_on`.
    pub waiting_plan: Option<i64>,
    /// What the last client ended in, when it was not an approval or a delivered
    /// set of comments.
    pub note: Option<String>,
}

/// Every brigade's current crit client, at most one each: a brigade has one open
/// Plan, and one live client per Plan.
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
}

impl CritReviews {
    /// A new client for `version` of Plan `number` replaces the brigade's old one.
    pub fn start(
        &mut self,
        brigade_id: BrigadeId,
        number: i64,
        version: i64,
        started_on_draft: bool,
    ) -> Started {
        self.next_generation += 1;
        let generation = self.next_generation;
        self.clients.insert(
            brigade_id,
            Client {
                number,
                version,
                generation,
                started_on_draft,
                reading_comments: false,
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
        }
    }

    /// A client ended. The record is kept only while its comments are still to be
    /// read.
    pub fn ended(&mut self, brigade_id: BrigadeId, generation: u64, end: ClientEnd) -> Ended {
        let Some(client) = self.clients.get_mut(&brigade_id) else {
            return Ended::Ignore;
        };
        if client.generation != generation || client.reading_comments {
            return Ended::Ignore;
        }
        let (number, version) = (client.number, client.version);
        match end {
            ClientEnd::Approved => {
                self.clients.remove(&brigade_id);
                self.approving.insert(brigade_id, version);
                Ended::Approve { number, version }
            }
            ClientEnd::Rejected => {
                client.reading_comments = true;
                Ended::ReadComments {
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

    /// The comments of a rejected version were read: `count` of them, or why not.
    pub fn comments_read(
        &mut self,
        brigade_id: BrigadeId,
        generation: u64,
        result: Result<usize, String>,
    ) -> CommentsAnswered {
        let Some(client) = self.clients.get(&brigade_id) else {
            return CommentsAnswered::Ignore;
        };
        if client.generation != generation || !client.reading_comments {
            return CommentsAnswered::Ignore;
        }
        let (number, version) = (client.number, client.version);
        self.clients.remove(&brigade_id);
        match result {
            Ok(0) => {
                self.notes.insert(
                    brigade_id,
                    "said not approved but holds no comments; nothing was sent".to_string(),
                );
                CommentsAnswered::Mismatch
            }
            Ok(_) => CommentsAnswered::Send { number, version },
            Err(why) => {
                self.notes.insert(
                    brigade_id,
                    format!("could not read the comments: {why}; nothing was sent"),
                );
                CommentsAnswered::Failed
            }
        }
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

    /// Whether the brigade's client is waiting on this very version of Plan
    /// `number`: opening it again is then only a matter of showing the browser the
    /// review that is already there. A client that ended, or whose comments are
    /// being read, is not waiting; neither is one on another version or Plan.
    pub fn is_waiting_on(&self, brigade_id: BrigadeId, number: i64, version: i64) -> bool {
        self.clients.get(&brigade_id).is_some_and(|client| {
            !client.reading_comments && client.number == number && client.version == version
        })
    }

    /// The version crit is open on for the brigade, while a client waits.
    pub fn waiting_on(&self, brigade_id: BrigadeId) -> Option<i64> {
        self.clients
            .get(&brigade_id)
            .filter(|client| !client.reading_comments)
            .map(|client| client.version)
    }

    pub fn view(&self, brigade_id: BrigadeId, configured: bool) -> CritView {
        CritView {
            configured,
            waiting_on: self.waiting_on(brigade_id),
            waiting_plan: self
                .clients
                .get(&brigade_id)
                .filter(|client| !client.reading_comments)
                .map(|client| client.number),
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

    #[test]
    fn the_slug_and_the_arguments_are_the_ones_crit_was_measured_with() {
        assert_eq!(slug("0badcafe", 3, 2), "banto-0badcafe-3-2");
        assert_eq!(
            plan_args("banto-3-2", Path::new("dir/v4.md")),
            ["plan", "--name", "banto-3-2", "dir/v4.md"]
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
        let started = reviews.start(1, 2, 3, true);
        assert!(reviews.is_waiting_on(1, 2, 3));
        assert!(!reviews.is_waiting_on(1, 2, 4), "another version");
        assert!(!reviews.is_waiting_on(1, 9, 3), "another Plan");
        assert!(!reviews.is_waiting_on(5, 2, 3), "another brigade");
        // A rejection: the client is gone and only its comments are being read.
        reviews.ended(1, started.generation, ClientEnd::Rejected);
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
        let text = rejection_message(2, 3, 4, Path::new("/d/plans/1-2/comments-v3.json"));
        assert!(text.contains("version 3 of Plan 2"), "{text}");
        assert!(text.contains("4 comment(s)"), "{text}");
        assert!(text.contains("/d/plans/1-2/comments-v3.json"), "{text}");
        assert!(text.contains("carried_forward"), "{text}");
        assert!(text.contains("cannot reply"), "{text}");
    }

    #[test]
    fn a_second_start_replaces_the_first_and_the_first_one_s_exit_is_dropped() {
        let mut crit = CritReviews::default();
        let first = crit.start(1, 1, 2, true);
        let second = crit.start(1, 1, 3, true);
        assert_ne!(first.generation, second.generation);
        assert_eq!(second.left_behind, None, "the same Plan's directory");
        assert_eq!(crit.waiting_on(1), Some(3));
        assert_eq!(
            crit.ended(1, first.generation, ClientEnd::Approved),
            Ended::Ignore,
            "the replaced client's exit decides nothing"
        );
        assert_eq!(
            crit.ended(1, second.generation, ClientEnd::Approved),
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
        crit.start(1, 1, 2, true);
        assert_eq!(crit.start(1, 2, 1, true).left_behind, Some(1));
    }

    #[test]
    fn a_rejection_reads_the_comments_and_a_mismatch_sends_nothing() {
        let mut crit = CritReviews::default();
        let started = crit.start(1, 1, 2, true);
        assert_eq!(
            crit.ended(1, started.generation, ClientEnd::Rejected),
            Ended::ReadComments {
                number: 1,
                version: 2,
                generation: started.generation
            }
        );
        assert_eq!(
            crit.waiting_on(1),
            None,
            "no longer waiting on the operator"
        );
        assert_eq!(
            crit.comments_read(1, started.generation + 1, Ok(1)),
            CommentsAnswered::Ignore
        );
        assert_eq!(
            crit.comments_read(1, started.generation, Ok(0)),
            CommentsAnswered::Mismatch
        );
        assert!(
            crit.view(1, true)
                .note
                .unwrap()
                .contains("holds no comments")
        );

        let again = crit.start(1, 1, 2, true);
        assert_eq!(crit.view(1, true).note, None, "a new start clears the note");
        crit.ended(1, again.generation, ClientEnd::Rejected);
        assert_eq!(
            crit.comments_read(1, again.generation, Ok(3)),
            CommentsAnswered::Send {
                number: 1,
                version: 2
            }
        );
    }

    #[test]
    fn an_undecided_exit_leaves_a_note_and_approves_nothing() {
        let mut crit = CritReviews::default();
        let started = crit.start(1, 1, 2, true);
        assert_eq!(
            crit.ended(1, started.generation, ClientEnd::Unknown("why".to_string())),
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
        crit.start(1, 1, 2, true);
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
        crit.start(1, 1, 2, true);
        assert_eq!(crit.sync_glance(1, Some(&glance(1, 3, true))), None);
        assert_eq!(
            crit.sync_glance(1, Some(&glance(1, 3, false))),
            Some(1),
            "the newer version is in force, and the client is on an older draft"
        );
        assert_eq!(crit.waiting_on(1), None);

        crit.start(1, 1, 2, true);
        assert_eq!(crit.sync_glance(1, Some(&glance(2, 1, true))), Some(1));

        // Opened on the version in force: it was never a draft to be approved.
        crit.start(1, 1, 2, false);
        assert_eq!(crit.sync_glance(1, Some(&glance(1, 2, false))), None);
        assert_eq!(crit.waiting_on(1), Some(2));
    }

    #[test]
    fn forgetting_names_the_plan_and_clears_the_note() {
        let mut crit = CritReviews::default();
        assert_eq!(crit.forget(1), None);
        let started = crit.start(1, 4, 2, true);
        assert_eq!(crit.forget(1), Some(4));
        assert_eq!(
            crit.ended(1, started.generation, ClientEnd::Approved),
            Ended::Ignore,
            "what was forgotten approves nothing"
        );
    }
}
