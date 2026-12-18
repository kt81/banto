//! A brigade's Plan: what the operator and a Planner worked out, the rules for
//! writing and reading it, and the words banto says about it. Pure.
//!
//! A Plan is opened together with its Planner and closed with it (one open Plan
//! per brigade, one Planner per brigade, one lifetime). Its text is Markdown in
//! the operator's language; banto stores and draws it and never interprets it.
//! Versions only go forward. A Planner's `write_plan` adds a **draft**; the
//! operator's key on the reading screen turns the draft they were shown into the
//! version **in force**; after that the Planner may release a draft itself, for
//! a change that leaves the operator's things alone or that the operator already
//! said in words. So the version in force is always the newest version that is not
//! a draft, and a **pending** draft is the newest version when that one is a draft:
//! there is never more than one of either, and
//! the store needs no flag to say which.
//!
//! Who may read a draft's body is decided here ([`read_plan_text`]): Workers must
//! not implement an unapproved draft, and the Director's context should not carry
//! two bodies. The Planner writes it and the Goinkyo reviews it.
//!
//! Limits count characters (Unicode scalar values), as in `progress`: a bound on
//! what is stored, not on how wide it draws.

use serde::{Deserialize, Serialize};

use crate::config::GoinkyoConsult;
use crate::display_text::{display_lines, display_name};
use crate::model::{BrigadeId, BrigadeRole};
use crate::progress::{Progress, ProgressTask, TaskState};

/// The longest Plan body, in characters, line breaks included. A Plan is a spec,
/// a task breakdown and completion conditions; a bigger one is a document that
/// belongs in the repository and is linked from here.
pub const PLAN_BODY_MAX_CHARS: usize = 30_000;
/// The longest one-line summary of a version, in characters.
pub const PLAN_SUMMARY_MAX_CHARS: usize = 200;
/// The longest `request`, and the longest `known`, in characters.
pub const PLAN_REQUEST_MAX_CHARS: usize = 20_000;
/// The longest `words` of the Director's `approve_plan`, in characters: one line
/// the operator wrote, as it stands. Over it the call is refused and nothing is cut,
/// because a cut quotation is no longer what they wrote.
pub const APPROVAL_WORDS_MAX_CHARS: usize = 500;
/// The most versions one Plan holds. The Planner rewrites the whole body each
/// time, so this bounds the table and not any one reader's context.
pub const PLAN_VERSIONS_MAX: i64 = 100;

/// Where a Plan stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlanState {
    /// No version has been approved yet.
    Drafting,
    /// The operator has approved a version; a newer draft may be pending.
    Approved,
    Closed,
}

impl PlanState {
    pub fn as_token(self) -> &'static str {
        match self {
            PlanState::Drafting => "drafting",
            PlanState::Approved => "approved",
            PlanState::Closed => "closed",
        }
    }

    pub fn from_token(word: &str) -> Option<PlanState> {
        [PlanState::Drafting, PlanState::Approved, PlanState::Closed]
            .into_iter()
            .find(|state| state.as_token() == word)
    }
}

/// How a closed Plan ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlanResult {
    Completed,
    Abandoned,
}

impl PlanResult {
    pub fn as_token(self) -> &'static str {
        match self {
            PlanResult::Completed => "completed",
            PlanResult::Abandoned => "abandoned",
        }
    }

    pub fn from_token(word: &str) -> Option<PlanResult> {
        [PlanResult::Completed, PlanResult::Abandoned]
            .into_iter()
            .find(|result| result.as_token() == word)
    }
}

/// Who closed a Plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlanCloser {
    /// The Director's `close_planner`.
    Director,
    /// The operator: prefix-`x` on the Planner's tile, or disbanding the brigade.
    Operator,
}

impl PlanCloser {
    pub fn as_token(self) -> &'static str {
        match self {
            PlanCloser::Director => "director",
            PlanCloser::Operator => "operator",
        }
    }

    pub fn from_token(word: &str) -> Option<PlanCloser> {
        [PlanCloser::Director, PlanCloser::Operator]
            .into_iter()
            .find(|closer| closer.as_token() == word)
    }
}

/// What a version is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VersionKind {
    /// Written by the Planner and not yet approved or released.
    Draft,
    /// A draft the operator approved with a key on the reading screen.
    OperatorApproved,
    /// A draft the Planner released itself, on an already approved Plan.
    PlannerReleased,
}

impl VersionKind {
    pub fn as_token(self) -> &'static str {
        match self {
            VersionKind::Draft => "draft",
            VersionKind::OperatorApproved => "operator_approved",
            VersionKind::PlannerReleased => "planner_released",
        }
    }

    pub fn from_token(word: &str) -> Option<VersionKind> {
        [
            VersionKind::Draft,
            VersionKind::OperatorApproved,
            VersionKind::PlannerReleased,
        ]
        .into_iter()
        .find(|kind| kind.as_token() == word)
    }

    /// Whether this version is in force once it is the newest of its kind: any
    /// version that is not a draft.
    pub fn in_force(self) -> bool {
        self != VersionKind::Draft
    }
}

/// How the operator's approval of a version arrived. All three routes put the
/// version in force through the same store operation and leave the version's
/// kind `operator_approved`: they differ in what the record says about the route
/// and, for the Director, about the words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Approval {
    /// The operator's key on the reading screen.
    Key,
    /// The operator's Approve in crit, read from the client's exit.
    Crit,
    /// The Director's `approve_plan`, reporting the operator's words. banto
    /// records them and does not check them; why is item 3 of
    /// `docs/requirements/decision-2026-12-17-a-plan-is-approved-by-the-key-in-crit-or-on-the-operators-words.md`.
    Director { words: String },
}

impl Approval {
    /// The word `approved_via` holds.
    pub fn as_token(&self) -> &'static str {
        match self {
            Approval::Key => "key",
            Approval::Crit => "crit",
            Approval::Director { .. } => "director",
        }
    }

    /// The words, for the one route that records them.
    pub fn words(&self) -> Option<&str> {
        match self {
            Approval::Director { words } => Some(words),
            Approval::Key | Approval::Crit => None,
        }
    }

    /// The route from the two columns. `None` for a word this build does not know,
    /// and for a Director approval with no words: a row that says less than a
    /// Director's approval always does is not one this build wrote.
    pub fn from_columns(via: &str, words: Option<&str>) -> Option<Approval> {
        match (via, words) {
            ("key", _) => Some(Approval::Key),
            ("crit", _) => Some(Approval::Crit),
            ("director", Some(words)) => Some(Approval::Director {
                words: words.to_string(),
            }),
            _ => None,
        }
    }

    /// How the approval is told wherever it is shown: `read_plan`, the export and
    /// the reading screen. The same words in each, so that a reader who has seen
    /// one place knows the others.
    pub fn phrase(&self) -> String {
        match self {
            Approval::Key => "approved by the operator".to_string(),
            Approval::Crit => "approved by the operator in crit".to_string(),
            Approval::Director { words } => format!(
                "approved by the Director, reporting the operator's words: \u{ab}{words}\u{bb}"
            ),
        }
    }
}

/// `approve_plan`'s `words` checked and reduced to one line. The line is kept
/// whole: one over [`APPROVAL_WORDS_MAX_CHARS`] is refused, not cut.
pub fn check_approval_words(input: &str) -> Result<String, PlanRejection> {
    let words = display_name(input).ok_or(PlanRejection::NothingVisible { what: "words" })?;
    let chars = words.chars().count();
    if chars > APPROVAL_WORDS_MAX_CHARS {
        return Err(PlanRejection::TooLong {
            what: "words",
            limit: APPROVAL_WORDS_MAX_CHARS,
            chars,
        });
    }
    Ok(words)
}

/// One version of a Plan's text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanVersion {
    pub version: i64,
    pub body: String,
    /// One line, for the Director, the message that announces the version and
    /// the screen's title for it.
    pub summary: String,
    pub kind: VersionKind,
    pub created_at_ms: i64,
    /// When the operator approved it; `None` for a draft and for a version the
    /// Planner released.
    pub approved_at_ms: Option<i64>,
    /// How the operator's approval arrived: `Some` exactly for a version of kind
    /// [`VersionKind::OperatorApproved`].
    pub approval: Option<Approval>,
}

/// What changed after the operator last approved, by any route: the versions the
/// Planner released since, oldest first. A release takes effect without an approval,
/// so this list is how the operator sees later what took effect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseHistory {
    /// The newest version the operator approved, by any route; the releases are all newer.
    pub approved_version: i64,
    pub releases: Vec<ReleaseSummary>,
}

/// A released version as the list tells it. The summary is the Planner's, and
/// carries the operator's own words when the change came from them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseSummary {
    pub version: i64,
    pub summary: String,
}

/// A brigade's Plan as the store holds it, without its versions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    /// The Plan's number within its brigade, from 1: the export's file name.
    pub number: i64,
    pub title: String,
    /// The operator's request as the Director passed it, reduced for display.
    pub request: String,
    pub state: PlanState,
    pub result: Option<PlanResult>,
    pub closed_by: Option<PlanCloser>,
    pub opened_at_ms: i64,
    pub closed_at_ms: Option<i64>,
}

/// A Plan with the two versions that matter: the one in force and the pending
/// draft. Each is `None` when there is none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanView {
    pub plan: Plan,
    pub in_force: Option<PlanVersion>,
    /// Newer than `in_force`, and a draft.
    pub pending: Option<PlanVersion>,
    /// `Some` only while the version in force is one the Planner released.
    pub release_history: Option<ReleaseHistory>,
}

/// What the tick knows about a brigade's open Plan without reading a body: the
/// write count says whether the screen's text is stale, the state and the shown
/// version are the strip's and the hint line's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanGlance {
    pub number: i64,
    /// The newest version's number, `0` before the first draft.
    pub latest_version: i64,
    pub state: PlanState,
    /// Whether the newest version is a draft: something for the operator to
    /// approve.
    pub pending: bool,
}

/// What the reading screen draws of the brigade's open Plan: the store's view and
/// the moment, in unix milliseconds by the clock of the shell that read it, that
/// ages are counted from. The core reads no clock, so an age is the difference of
/// two stored times plus the time the screen has been open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanReading {
    pub view: PlanView,
    pub read_at_ms: i64,
}

impl PlanReading {
    /// The Plan's number and the version the approval key would approve: the
    /// pending draft, which is what the screen shows first. `None` when there is
    /// nothing to approve.
    pub fn approvable(&self) -> Option<(i64, i64)> {
        self.view
            .pending
            .as_ref()
            .map(|draft| (self.view.plan.number, draft.version))
    }
}

/// What the operator's approval did, as the status line tells it. The export is
/// written after the approval is stored, and a failure of it never undoes the
/// approval: the database holds the Plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlanApprovalReport {
    Approved {
        number: i64,
        version: i64,
        /// The file written, or why none was.
        export: Result<String, String>,
    },
    /// A newer version than the one on screen exists; nothing was approved.
    Stale { latest: i64 },
    /// The newest version is not a draft, or there is none.
    NothingToApprove,
    /// The Plan closed, or another opened, since the screen read it.
    NoOpenPlan,
}

impl PlanApprovalReport {
    pub fn status_line(&self) -> String {
        match self {
            PlanApprovalReport::Approved {
                number,
                version,
                export: Ok(path),
            } => format!("Plan {number} version {version} approved \u{2014} exported to {path}"),
            PlanApprovalReport::Approved {
                number,
                version,
                export: Err(error),
            } => format!("Plan {number} version {version} approved; its export failed: {error}"),
            PlanApprovalReport::Stale { latest } => format!(
                "Not approved: the Planner has written version {latest} since this was read. \
                 Read the new draft, then press A"
            ),
            PlanApprovalReport::NothingToApprove => {
                "Nothing to approve: the newest version is not a draft".to_string()
            }
            PlanApprovalReport::NoOpenPlan => "That Plan is no longer open".to_string(),
        }
    }
}

/// Why `write_plan` or `open_planner` was refused, worded for the agent that
/// made the call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanRejection {
    /// `what` has nothing visible once reduced.
    NothingVisible { what: &'static str },
    TooLong {
        what: &'static str,
        limit: usize,
        chars: usize,
    },
}

impl std::fmt::Display for PlanRejection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PlanRejection::NothingVisible { what } => write!(
                f,
                "`{what}` has nothing visible in it (control and invisible characters are \
                 dropped)."
            ),
            PlanRejection::TooLong { what, limit, chars } if *what == "summary" => write!(
                f,
                "`{what}` is {chars} characters; the limit is {limit}. Nothing was written. \
                 Shorten it to one line; when it begins with the operator's words, quote \
                 only the words that name the change."
            ),
            PlanRejection::TooLong { what, limit, chars } if *what == "words" => write!(
                f,
                "`{what}` is {chars} characters; the limit is {limit}. Nothing was approved. \
                 Quote what the operator wrote as it stands: when they wrote more than the \
                 approval, quote the sentence that approves, in their own words, and do not \
                 summarise."
            ),
            PlanRejection::TooLong { what, limit, chars } => write!(
                f,
                "`{what}` is {chars} characters; the limit is {limit}. Nothing was written. \
                 Shorten it: a Plan is a spec, tasks and completion conditions, and what \
                 does not fit belongs in a document the Plan points to."
            ),
        }
    }
}

fn check_text(what: &'static str, input: &str, limit: usize) -> Result<String, PlanRejection> {
    let text = display_lines(input);
    if text.is_empty() {
        return Err(PlanRejection::NothingVisible { what });
    }
    let chars = text.chars().count();
    if chars > limit {
        return Err(PlanRejection::TooLong { what, limit, chars });
    }
    Ok(text)
}

/// A `write_plan` call checked and reduced: the body keeps its lines, the summary
/// is folded to one. `Ok` is `(body, summary)` as stored. Nothing is cut: a text
/// over the limit is refused, so the Planner sees that it was.
pub fn check_write(body: &str, summary: &str) -> Result<(String, String), PlanRejection> {
    let body = check_text("body", body, PLAN_BODY_MAX_CHARS)?;
    let summary = display_name(summary).ok_or(PlanRejection::NothingVisible { what: "summary" })?;
    let chars = summary.chars().count();
    if chars > PLAN_SUMMARY_MAX_CHARS {
        return Err(PlanRejection::TooLong {
            what: "summary",
            limit: PLAN_SUMMARY_MAX_CHARS,
            chars,
        });
    }
    Ok((body, summary))
}

/// `open_planner`'s `request` (required) reduced for storage and display.
pub fn check_request(input: &str) -> Result<String, PlanRejection> {
    check_text("request", input, PLAN_REQUEST_MAX_CHARS)
}

/// `open_planner`'s `known` (optional) reduced; `Ok(None)` when nothing visible is
/// left, which is the same as passing none.
pub fn check_known(input: &str) -> Result<Option<String>, PlanRejection> {
    match check_text("known", input, PLAN_REQUEST_MAX_CHARS) {
        Ok(text) => Ok(Some(text)),
        Err(PlanRejection::NothingVisible { .. }) => Ok(None),
        Err(other) => Err(other),
    }
}

/// Why `completed` is refused. Abandoning is never refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompletionRefusal {
    /// The operator never approved a version (the Plan is still drafting).
    NeverApproved,
    /// The Director has written no task into Progress at all.
    NoTasks,
    /// Progress has tasks but every one is marked `outside_plan`, so none is this
    /// Plan's. Kept apart from [`CompletionRefusal::NoTasks`]: the cure differs
    /// (the Plan's tasks are there to copy in, not to invent), and a Director that
    /// marked everything needs to be told that the marks are what emptied the list.
    NoPlanTasks,
    /// One of this Plan's tasks (not marked `outside_plan`) is still `todo`,
    /// `doing` or `blocked`.
    OpenTasks(Vec<String>),
}

impl std::fmt::Display for CompletionRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CompletionRefusal::NeverApproved => write!(
                f,
                "this Plan was never approved by the operator, so it cannot be completed. \
                 Close it with result `abandoned` if the work is not going ahead."
            ),
            CompletionRefusal::NoTasks => write!(
                f,
                "Progress has no task at all, so there is nothing to call done. Copy the \
                 Plan's tasks into Progress with update_progress and mark them, or close with \
                 result `abandoned`."
            ),
            CompletionRefusal::NoPlanTasks => write!(
                f,
                "Every task in Progress is marked outside_plan, so none of them is this \
                 Plan's and there is nothing of the Plan's to call done. Copy the Plan's tasks \
                 into Progress under the Plan's ids, without the mark, or close with result \
                 `abandoned`."
            ),
            CompletionRefusal::OpenTasks(ids) => write!(
                f,
                "Progress still has open tasks ({}). A task is closed as `done` or `dropped`; \
                 update Progress first, or close with result `abandoned`. If one of these is \
                 not this Plan's work, mark it outside_plan in Progress and call again. Do not \
                 mark a task of this Plan outside_plan only because it is waiting: whether the \
                 Plan waits for a result is in its completion conditions, and changing them is \
                 the operator's. If the completion conditions already say the result is \
                 followed outside the Plan, mark the task done at the handover and add the \
                 wait as a new task with its own id, blocked and marked outside_plan.",
                ids.join(", ")
            ),
        }
    }
}

fn is_open(task: &ProgressTask) -> bool {
    matches!(
        task.state,
        TaskState::Todo | TaskState::Doing | TaskState::Blocked
    )
}

/// Whether a Plan in `state` with this Progress may close as `completed`: a
/// version was approved, and of the tasks that are the Plan's (not marked
/// `outside_plan`) there is at least one and none is `todo`, `doing` or
/// `blocked`. A marked task never blocks the close, whatever its state. `None` is
/// "yes".
pub fn completion_refusal(
    state: PlanState,
    progress: Option<&Progress>,
) -> Option<CompletionRefusal> {
    if state != PlanState::Approved {
        return Some(CompletionRefusal::NeverApproved);
    }
    let tasks = progress.map(|p| p.tasks.as_slice()).unwrap_or_default();
    if tasks.is_empty() {
        return Some(CompletionRefusal::NoTasks);
    }
    let mut plans_own = tasks.iter().filter(|task| !task.outside_plan).peekable();
    if plans_own.peek().is_none() {
        return Some(CompletionRefusal::NoPlanTasks);
    }
    let open: Vec<String> = plans_own
        .filter(|task| is_open(task))
        .map(|task| task.id.clone())
        .collect();
    (!open.is_empty()).then_some(CompletionRefusal::OpenTasks(open))
}

/// The result the operator's prefix-`x` on the Planner's tile closes with:
/// `completed` when its conditions hold, otherwise `abandoned`.
pub fn operator_close_result(state: PlanState, progress: Option<&Progress>) -> PlanResult {
    if completion_refusal(state, progress).is_none() {
        PlanResult::Completed
    } else {
        PlanResult::Abandoned
    }
}

/// How a version that is in force and not a release was approved. The store reads a
/// row with no route as the key, so the key's wording here is only for a view built
/// without one.
fn approved_phrase(version: &PlanVersion) -> String {
    version
        .approval
        .as_ref()
        .map_or_else(|| Approval::Key.phrase(), Approval::phrase)
}

/// What `read_plan` with `pending: true` gives the Director: the newest draft, which
/// no other read gives it, so that it can tell the operator what is waiting and
/// approve it on their words. The draft is whole: the operator's section comes
/// first in it because the Planner writes it first, and part 1 of the parts
/// ([`read_pending_parts`]) holds it.
pub fn read_pending_text(view: Option<&PlanView>) -> String {
    let Some(view) = view else {
        return "This brigade has no open Plan.".to_string();
    };
    let Some(draft) = &view.pending else {
        return format!(
            "No draft of Plan {} is waiting for the operator. What is in force is what \
             read_plan without `pending` shows.",
            view.plan.number
        );
    };
    format!(
        "Not approved: do not start work on it or pass it to Workers.\n\
         It is approved by the operator with the key on banto's reading screen (F5, A) or in \
         crit when `plan_reviewer` is set, or by you with approve_plan(number {}, version {}, \
         words), quoting what the operator wrote.\n\n\
         Plan {} \u{2014} {}\nDraft, version {} \u{2014} {}\n\n{}\n",
        view.plan.number,
        draft.version,
        view.plan.number,
        view.plan.title,
        draft.version,
        draft.summary,
        draft.body
    )
}

/// [`read_pending_text`] as the parts one call hands over, as [`read_plan_parts`]
/// cuts a view: the header of a part names the draft, so a reader holding parts of
/// two drafts knows to start over.
pub fn read_pending_parts(view: Option<&PlanView>, budget: usize) -> Vec<String> {
    let text = read_pending_text(view);
    let Some(view) = view else {
        return vec![text];
    };
    let number = view.plan.number;
    let in_force = view.in_force.as_ref().map(|version| version.version);
    let draft = view.pending.as_ref().map(|version| version.version);
    split_into_parts(
        &text,
        budget,
        |part, of| part_header(number, in_force, draft, part, of),
        part_footer,
    )
}

/// The text of `read_plan` for a caller of `role`: the request, the version in
/// force with how it came to be in force, and what is pending.
///
/// Only the Planner, who wrote it, and the Goinkyo, who reviews it before the
/// operator approves ([`draft_notice`]), are given a pending draft's body. Anyone
/// else is told that one awaits the operator, or, before any approval, that the Plan
/// is drafting with no approved version: what is not approved is not for Workers to
/// act on.
pub fn read_plan_text(role: BrigadeRole, view: Option<&PlanView>) -> String {
    let Some(view) = view else {
        return "This brigade has no open Plan.".to_string();
    };
    let plan = &view.plan;
    let mut out = format!(
        "Plan {} \u{2014} {}\nState: {}\n\nRequest (the operator's words):\n{}\n",
        plan.number,
        plan.title,
        plan.state.as_token(),
        plan.request
    );
    match &view.in_force {
        Some(version) => {
            let by = match version.kind {
                VersionKind::PlannerReleased => {
                    "released by the Planner; a summary that begins with the operator's \
                     words in quotation marks rests on them"
                        .to_string()
                }
                _ => approved_phrase(version),
            };
            out.push_str(&format!(
                "\nVersion in force: {} ({by}) \u{2014} {}\n\n{}\n",
                version.version, version.summary, version.body
            ));
        }
        None => out.push_str("\nNo version has been approved yet.\n"),
    }
    match (&view.pending, role) {
        (Some(draft), BrigadeRole::Planner) => out.push_str(&format!(
            "\nYour latest draft, version {} (not approved; it awaits the operator) \u{2014} {}\n\n{}\n",
            draft.version, draft.summary, draft.body
        )),
        (Some(draft), BrigadeRole::Goinkyo) => out.push_str(&format!(
            "\nThe Planner's latest draft, version {} (not approved; the operator may be \
             reading it, and the Planner may write a newer one while you review) \u{2014} {}\n\n{}\n",
            draft.version, draft.summary, draft.body
        )),
        (Some(_), _) if view.in_force.is_none() => out.push_str(
            "\nDrafting, no approved version. A draft awaits the operator's approval, and \
             nothing is settled: do not start work from this Plan.\n",
        ),
        (Some(_), _) => out.push_str(
            "\nA newer draft awaits the operator's approval. Do not act on it; the version in \
             force above is what stands.\n",
        ),
        (None, _) if view.in_force.is_none() => out.push_str(
            "\nDrafting, no approved version. Nothing is settled; do not start work from this \
             Plan.\n",
        ),
        (None, _) => {}
    }
    out
}

/// [`read_plan_text`] as the parts one `read_plan` call hands over, each at most
/// `budget` bytes of UTF-8 with its own header and footer. A view that fits is a
/// single part and its text is `read_plan_text`'s, byte for byte.
///
/// The view is cut because the reader's product cuts a long tool output in the
/// middle without an error; unlike a mailbox, a Plan can be asked for again, so
/// the cut is made here, at line boundaries, and the reader asks for the rest.
pub fn read_plan_parts(role: BrigadeRole, view: Option<&PlanView>, budget: usize) -> Vec<String> {
    let text = read_plan_text(role, view);
    let Some(view) = view else {
        return vec![text];
    };
    let number = view.plan.number;
    let in_force = view.in_force.as_ref().map(|version| version.version);
    let draft = view
        .pending
        .as_ref()
        .filter(|_| matches!(role, BrigadeRole::Planner | BrigadeRole::Goinkyo))
        .map(|version| version.version);
    split_into_parts(
        &text,
        budget,
        |part, of| part_header(number, in_force, draft, part, of),
        part_footer,
    )
}

/// What a part of a view begins with when the view has more than one: the Plan, the
/// versions its text shows (a draft only where the reader is shown one), and where
/// the part stands. The versions are there because a Plan can change between two
/// calls, and a reader holding parts of two versions must know to start over.
pub fn part_header(
    number: i64,
    in_force: Option<i64>,
    draft: Option<i64>,
    part: usize,
    of: usize,
) -> String {
    let in_force = in_force.map_or_else(|| "none".to_string(), |version| version.to_string());
    let draft = draft.map_or_else(String::new, |version| format!(", draft {version}"));
    format!("[banto] Plan {number}, version in force {in_force}{draft}, part {part} of {of}\n\n")
}

/// What every part but the last ends with.
pub fn part_footer(part: usize) -> String {
    format!(
        "\n[banto] More of this Plan follows: call read_plan with part = {}.\n",
        part + 1
    )
}

/// Split `text` into parts of at most `budget` bytes, header and footer counted,
/// cut at line boundaries (a line longer than a part is cut at a character
/// boundary). Text that fits is returned whole with no header and no footer. Taking
/// the parts apart again, `header(i, n)` + piece + `footer(i)` for every part but
/// the last, which has no footer, gives the pieces back in order, and joined they
/// are `text`.
///
/// The frame's width depends on how many digits the part numbers have, and the
/// count of parts on the width of the frame, so the room is reserved for the
/// widest numbers of a given digit count and that count is raised until the parts
/// that result need no more digits than it was reserved for. A frame never
/// outgrows its reservation, so no part exceeds the budget, provided the budget
/// leaves room for the frame of the widest part numbers it needs and four bytes
/// (the longest character) of text beside it. A budget below that cannot be kept:
/// the pieces are then four bytes or more and the parts exceed it, and a debug
/// build stops there. The caller passes a budget measured in kilobytes against a
/// frame of about a hundred bytes.
pub fn split_into_parts(
    text: &str,
    budget: usize,
    header: impl Fn(usize, usize) -> String,
    footer: impl Fn(usize) -> String,
) -> Vec<String> {
    if text.len() <= budget {
        return vec![text.to_string()];
    }
    for digits in 1..=usize::MAX.ilog10() as usize {
        let widest = 10usize.pow(digits as u32) - 1;
        let frame = header(widest, widest).len() + footer(widest).len();
        // Room for a character, whatever the frame takes: a budget that small is
        // not a real one, and the cut below needs at least four bytes to place.
        let room = budget.saturating_sub(frame).max(4);
        let pieces = split_at_lines(text, room);
        if pieces.len().to_string().len() > digits {
            continue;
        }
        debug_assert!(
            budget >= frame + 4,
            "a budget of {budget} bytes cannot hold a frame of {frame} and a character"
        );
        let of = pieces.len();
        return pieces
            .into_iter()
            .enumerate()
            .map(|(index, piece)| {
                let part = index + 1;
                let footer = if part < of {
                    footer(part)
                } else {
                    String::new()
                };
                format!("{}{piece}{footer}", header(part, of))
            })
            .collect();
    }
    vec![text.to_string()]
}

/// `text` in consecutive pieces of at most `room` bytes, each ending at the end of
/// a line when it can. `room` is at least four, the longest character.
fn split_at_lines(text: &str, room: usize) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut start = 0;
    let mut end = 0;
    for line in text.split_inclusive('\n') {
        if end - start + line.len() <= room {
            end += line.len();
            continue;
        }
        if end > start {
            pieces.push(&text[start..end]);
            start = end;
        }
        // A line that is more than a piece is cut where a character ends; what is
        // left of it, short enough, goes on being filled by the lines after it.
        let mut rest = line;
        while rest.len() > room {
            let mut at = room;
            while !rest.is_char_boundary(at) {
                at -= 1;
            }
            pieces.push(&text[start..start + at]);
            start += at;
            rest = &rest[at..];
        }
        end = start + rest.len();
    }
    if end > start {
        pieces.push(&text[start..end]);
    }
    pieces
}

/// The file a Planner reads on its first turn: the operator's request in their own
/// words, and what the Director already knows, kept apart so the Planner can tell
/// which is which. The first turn cannot call banto's tools (they are not
/// connected yet), so this file is the whole of what it is handed.
pub fn render_request_file(title: &str, request: &str, known: Option<&str>) -> String {
    let mut out = format!(
        "Plan request: {title}\n\nWhat the operator asked for, in their words (verbatim):\n{request}\n"
    );
    if let Some(known) = known {
        out.push_str(&format!(
            "\nWhat the Director already knows (the Director's words, not the operator's):\n{known}\n"
        ));
    }
    out
}

/// What a closed Plan's export says about how it ended.
fn ending(plan: &Plan) -> String {
    match (plan.result, plan.closed_by) {
        (Some(result), Some(by)) => format!("{} by the {}", result.as_token(), by.as_token()),
        (Some(result), None) => result.as_token().to_string(),
        _ => "open".to_string(),
    }
}

/// The file banto keeps of a Plan: its title and state, the text, and on close the
/// final Progress. The text is the version in force; when none was ever approved
/// it is the newest draft, and says so. Pure: the shell writes it, and a failed
/// write never fails the approval or close it came from, since the database is
/// the source of truth.
pub fn render_export(
    brigade: BrigadeId,
    view: &PlanView,
    final_progress: Option<&Progress>,
) -> String {
    let plan = &view.plan;
    let mut out = format!("# Plan {} \u{2014} {}\n\n", plan.number, plan.title);
    out.push_str(&format!("Brigade: {brigade}\n"));
    match plan.state {
        PlanState::Closed => out.push_str(&format!("State: closed ({})\n", ending(plan))),
        state => out.push_str(&format!("State: {}\n", state.as_token())),
    }
    out.push_str(&format!("\n## Request\n\n{}\n", plan.request));
    match (&view.in_force, &view.pending) {
        (Some(version), pending) => {
            let by = match version.kind {
                VersionKind::PlannerReleased => "released by the Planner".to_string(),
                _ => approved_phrase(version),
            };
            out.push_str(&format!(
                "\n## Plan \u{2014} version {} ({by})\n\n{}\n",
                version.version, version.body
            ));
            if let Some(draft) = pending {
                out.push_str(&format!(
                    "\n(A newer draft, version {}, was never approved and is not included.)\n",
                    draft.version
                ));
            }
        }
        (None, Some(draft)) => out.push_str(&format!(
            "\n## Plan \u{2014} DRAFT, version {} (never approved)\n\n{}\n",
            draft.version, draft.body
        )),
        (None, None) => out.push_str("\n## Plan\n\n(No version was ever written.)\n"),
    }
    if let Some(progress) = final_progress {
        out.push_str(&format!("\n## Progress at the end\n\n{}\n", progress.stage));
        // The two groups only when a version was in force: a Plan that never was
        // approved has no "its own" for a task to be outside of, and the mark is
        // not drawn there (the reading screen follows the same rule).
        let (plans_own, outside): (Vec<&ProgressTask>, Vec<&ProgressTask>) =
            if view.in_force.is_some() {
                progress.tasks.iter().partition(|task| !task.outside_plan)
            } else {
                (progress.tasks.iter().collect(), Vec::new())
            };
        for task in plans_own {
            out.push_str(&task_line(task));
        }
        if !outside.is_empty() {
            out.push_str("\nOutside the Plan:\n");
            for task in outside {
                out.push_str(&task_line(task));
            }
        }
    }
    out
}

/// One task as a Markdown list line: `- T1 [done] note`, with nothing after the
/// state when the note is empty.
fn task_line(task: &ProgressTask) -> String {
    if task.note.is_empty() {
        format!("- {} [{}]\n", task.id, task.state.as_token())
    } else {
        format!("- {} [{}] {}\n", task.id, task.state.as_token(), task.note)
    }
}

/// What the Director is told to do about a review of an approved Plan, by the
/// operator's `goinkyo_consult`. It is said in the approval message and not in the
/// briefing: the briefing has no room for it (a Codex Director's is near the size
/// past which Codex cannot match it again), and the message arrives when the Director
/// acts on it. `None` is an empty setting, which gives the Director no consultation
/// instruction at all, so it reads as `off`.
pub fn review_step(level: Option<GoinkyoConsult>) -> &'static str {
    match level {
        None | Some(GoinkyoConsult::Off) | Some(GoinkyoConsult::Disputes) => {
            "Send it to the Goinkyo for review only if the operator asks. If you do, build \
             nothing until the consultation is answered; its findings that leave what is \
             the operator's alone but change what the Plan says go to the Planner with \
             send_to_peer and to Progress; those that touch what is theirs (the scope, the \
             completion conditions, a choice the Plan says is theirs) go to the operator \
             with request_decision first, and to the Planner with their answer quoted; one \
             that changes only how you carry the work out, you act on yourself."
        }
        Some(GoinkyoConsult::Design) => {
            "If it contains a lasting change, as your consultation paragraph defines one, \
             send it to the Goinkyo with kind \"design\" before the first errand that builds \
             it; otherwise no review is needed. While a review is out, build nothing; its \
             findings that leave what is the operator's alone but change what the Plan says \
             go to the Planner with send_to_peer and to Progress; those that touch what is \
             theirs (the scope, the completion conditions, a choice the Plan says is \
             theirs) go to the operator with request_decision first, and to the Planner \
             with their answer quoted; one that changes only how you carry the work out, \
             you act on yourself."
        }
        Some(GoinkyoConsult::Decisions) => {
            "Send it to the Goinkyo with kind \"design\" before the first errand that builds \
             it. While the review is out, build nothing; its findings that leave what is \
             the operator's alone but change what the Plan says go to the Planner with \
             send_to_peer and to Progress; those that touch what is theirs (the scope, the \
             completion conditions, a choice the Plan says is theirs) go to the operator \
             with request_decision first, and to the Planner with their answer quoted; one \
             that changes only how you carry the work out, you act on yourself."
        }
    }
}

/// The message banto writes to the Director in the transaction that stores a Plan's
/// first draft, so that the Goinkyo's review runs while the operator reads and not
/// after they approve. Only `design` and `decisions` have anything to ask for before
/// an approval: at `off`, `disputes` and when empty a review waits for the operator
/// to ask, and the approval message already says so, so there is no message.
///
/// The operator's window until they approve is the Planner's pane, so a finding
/// that needs them goes to the Planner and not to a `request_decision`. A review
/// that was sent for this draft is not sent again at approval
/// ([`approval_notice`] says so); one that cannot be sent now, because a
/// consultation is open, waits for the approval.
pub fn draft_notice(number: i64, version: i64, level: Option<GoinkyoConsult>) -> Option<String> {
    let step = match level {
        Some(GoinkyoConsult::Design) => {
            "You cannot read the draft yet, so judge from the request you filed with \
             open_planner (its request and known): if that work calls for a lasting change, \
             as your consultation paragraph defines one, send the draft to the Goinkyo with \
             kind \"design\" now. If you cannot tell, wait: the approval message asks again \
             with the approved version in front of you."
        }
        Some(GoinkyoConsult::Decisions) => "Send it to the Goinkyo with kind \"design\" now.",
        None | Some(GoinkyoConsult::Off) | Some(GoinkyoConsult::Disputes) => return None,
    };
    Some(format!(
        "The Planner wrote the first draft of Plan {number}, version {version}. It is not \
         approved and nothing is built from it; the operator may be reading it. {step} The \
         Goinkyo reads the draft with read_plan: name version {version} in the request, and \
         ask for findings that name the version they read, because the Planner may write a \
         newer draft while the review is out. Its findings that change what the draft says \
         go to the Planner with send_to_peer, naming that version. The operator is in the \
         Planner's pane until they approve, so the Planner asks them about any that need \
         them: put no request_decision for it. Do not wait for the key: the operator may \
         approve at any time, and the approval message then says what holds. If a \
         consultation is already open this draft cannot be sent now, and the review comes \
         after the approval."
    ))
}

/// The message banto writes to the Director in the transaction that records the
/// operator's approval. banto's own words, from [`crate::model::BANTO_SENDER`]:
/// nothing about it came from another AI.
pub fn approval_notice(
    number: i64,
    version: i64,
    level: Option<GoinkyoConsult>,
    approval: &Approval,
) -> String {
    let how = match approval {
        Approval::Key => {
            format!(
                "The operator approved Plan {number}, version {version}, with the key on banto's reading screen."
            )
        }
        Approval::Crit => {
            format!("The operator approved Plan {number}, version {version}, in crit.")
        }
        Approval::Director { words } => format!(
            "You approved Plan {number}, version {version}, reporting the operator's words: \
             \u{ab}{words}\u{bb}. banto recorded them as you gave them and did not check them."
        ),
    };
    // The Director who approved read the draft a moment ago with `read_plan(pending)`,
    // and what is in force now is that text: sending it to read again would spend its
    // context on the same body, in parts when it is long.
    let next = match approval {
        Approval::Director { .. } => {
            "What is now in force is the draft you read with read_plan (pending: true): copy \
             its tasks into Progress with update_progress."
        }
        Approval::Key | Approval::Crit => {
            "Call read_plan to see what is now in force, and copy its tasks into Progress with \
             update_progress."
        }
    };
    format!(
        "{how} {next} Give each the id the Plan gives it, and set \
         outside_plan only on a task that is not this Plan's work. From now on you start no \
         work outside the Plan on your own initiative.\n\n\
         How the Plan is carried out is yours: the order, who does what, how many errands, \
         the steps the operator must do by hand, when to ask a question that can wait. \
         Decide and go; none of it goes to the Planner.\n\n\
         What the operator decides is the scope, the completion conditions and any choice \
         the Plan says is theirs, and from now on you are their window. A change to one of \
         those needs their words: words they already gave you, or their answer to a \
         request_decision that contains the change itself (ask with one if you do not have \
         them); only the work that depends on it waits. Send the change to the Planner with \
         send_to_peer, quoting their words; the Planner writes it with those words at the \
         head of its summary and releases it, and no key is needed unless they said they \
         will read it first, in which case pass that on to the Planner too. A change that \
         leaves those alone (a correction, a clearer wording, a task added or split inside \
         the scope) goes to the Planner too, batched in one message, and the work does not \
         stop for it. A task still open from before that the Plan should cover but does not \
         name is not yours to adopt: ask the Planner for an amendment, and since it changes \
         what done means, give it their words. When you send the Planner their words, say \
         so in your answer to the operator in that turn.\n\n\
         Review: {} If you already sent a draft of this Plan to the Goinkyo before this \
         approval (this version or an earlier one), do not send it again: its findings \
         still come by the rule above, and each names the version it read, so check it \
         against this version before you pass it on.",
        review_step(level)
    )
}

/// The message banto writes to the Director in the transaction in which the
/// operator closes the Plan from the Planner's tile. Without it the Director would
/// go on believing in a Planner that is gone.
pub fn operator_close_notice(number: i64, result: PlanResult) -> String {
    format!(
        "The operator closed Plan {number} ({}) from the Planner's tile. The Planner has \
         ended and the brigade has no open Plan.",
        result.as_token()
    )
}

/// Who closed a Plan from the UI's side: the two ways the UI process closes one.
/// (The Director's `close_planner` runs in its own `_mcp` process and no event
/// reports it.)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlanCloseCause {
    /// Prefix-`x` on the Planner's tile, confirmed.
    Operator,
    /// The brigade was disbanded.
    Disband,
}

/// What closing a Plan did, for the status line: which Plan, how it ended, and how
/// the export went. An export that failed never undoes the close: the database is
/// the Plan's source of truth, and the line says where the text did not go.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanCloseReport {
    pub cause: PlanCloseCause,
    pub number: i64,
    pub result: PlanResult,
    /// The file written, or why none was.
    pub export: Result<String, String>,
}

impl PlanCloseReport {
    /// What the operator is told. `None` for a disbanded brigade whose export went
    /// well: the disband has its own line, and a second one would only repeat it.
    pub fn status_line(&self) -> Option<String> {
        let ending = self.result.as_token();
        match (&self.export, self.cause) {
            (Ok(path), PlanCloseCause::Operator) => Some(format!(
                "Plan {} closed ({ending}) \u{2014} exported to {path}",
                self.number
            )),
            (Err(error), PlanCloseCause::Operator) => Some(format!(
                "Plan {} closed ({ending}); its export failed: {error}",
                self.number
            )),
            (Ok(_), PlanCloseCause::Disband) => None,
            (Err(error), PlanCloseCause::Disband) => Some(format!(
                "Plan {} was closed with the brigade, but its export failed: {error}",
                self.number
            )),
        }
    }
}

/// The message banto writes to the Director when the Planner releases a version.
pub fn release_notice(number: i64, version: i64, summary: &str) -> String {
    format!(
        "The Planner released Plan {number}, version {version} \u{2014} {summary}. It is not a \
         new approval, and it starts no review of its own. A summary that opens with the \
         operator's words is a change to what is theirs that they already said yes to: check \
         the words against what they wrote in your pane or answered to your request_decision, \
         and record in Progress that the version came in force on their words; if the words \
         are not theirs, ask the operator with request_decision whether to keep that \
         version. Words the summary says were written in the Planner's pane are not in \
         yours: record them in Progress as given there, and do not ask again. Any other \
         release leaves what is theirs alone. Call read_plan to see what is now in force \
         and bring Progress into line with it. If a review of this Plan is already out, \
         build nothing until it is answered."
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::progress::{Progress, ProgressTask};

    fn plan(state: PlanState) -> Plan {
        Plan {
            number: 3,
            title: "Layout".to_string(),
            request: "make the panes draggable".to_string(),
            state,
            result: None,
            closed_by: None,
            opened_at_ms: 1,
            closed_at_ms: None,
        }
    }

    fn version(n: i64, kind: VersionKind) -> PlanVersion {
        PlanVersion {
            version: n,
            body: format!("BODY-{n}"),
            summary: format!("summary {n}"),
            kind,
            created_at_ms: n,
            approved_at_ms: (kind == VersionKind::OperatorApproved).then_some(n),
            approval: (kind == VersionKind::OperatorApproved).then_some(Approval::Key),
        }
    }

    fn progress(states: &[(&str, TaskState)]) -> Progress {
        Progress {
            stage: "impl".to_string(),
            tasks: states
                .iter()
                .map(|(id, state)| ProgressTask {
                    id: id.to_string(),
                    state: *state,
                    note: String::new(),
                    outside_plan: false,
                })
                .collect(),
        }
    }

    /// A Progress whose tasks may carry the mark: (id, state, marked).
    fn marked_progress(tasks: &[(&str, TaskState, bool)]) -> Progress {
        Progress {
            stage: "impl".to_string(),
            tasks: tasks
                .iter()
                .map(|(id, state, outside_plan)| ProgressTask {
                    id: id.to_string(),
                    state: *state,
                    note: String::new(),
                    outside_plan: *outside_plan,
                })
                .collect(),
        }
    }

    #[test]
    fn tokens_round_trip_and_nothing_near_them_parses() {
        for state in [PlanState::Drafting, PlanState::Approved, PlanState::Closed] {
            assert_eq!(PlanState::from_token(state.as_token()), Some(state));
        }
        for result in [PlanResult::Completed, PlanResult::Abandoned] {
            assert_eq!(PlanResult::from_token(result.as_token()), Some(result));
        }
        for closer in [PlanCloser::Director, PlanCloser::Operator] {
            assert_eq!(PlanCloser::from_token(closer.as_token()), Some(closer));
        }
        for kind in [
            VersionKind::Draft,
            VersionKind::OperatorApproved,
            VersionKind::PlannerReleased,
        ] {
            assert_eq!(VersionKind::from_token(kind.as_token()), Some(kind));
        }
        assert_eq!(PlanState::from_token("Approved"), None);
        assert_eq!(PlanResult::from_token("done"), None);
        assert_eq!(VersionKind::from_token("approved"), None);
    }

    #[test]
    fn only_a_draft_is_not_in_force() {
        assert!(!VersionKind::Draft.in_force());
        assert!(VersionKind::OperatorApproved.in_force());
        assert!(VersionKind::PlannerReleased.in_force());
    }

    #[test]
    fn a_write_keeps_the_bodys_lines_and_folds_the_summary() {
        let (body, summary) = check_write(
            "# 仕様\n\n- T1 ドラッグ\n  - 詳細\r\n",
            " 一行目\n二行目\u{1b}[0m ",
        )
        .unwrap();
        assert_eq!(body, "# 仕様\n\n- T1 ドラッグ\n  - 詳細");
        assert_eq!(summary, "一行目 二行目[0m");
    }

    #[test]
    fn a_write_with_nothing_visible_or_too_much_is_refused_and_not_cut() {
        assert_eq!(
            check_write(" \n\u{200b}", "s"),
            Err(PlanRejection::NothingVisible { what: "body" })
        );
        assert_eq!(
            check_write("b", "\n"),
            Err(PlanRejection::NothingVisible { what: "summary" })
        );
        let long = "a".repeat(PLAN_BODY_MAX_CHARS + 1);
        assert_eq!(
            check_write(&long, "s"),
            Err(PlanRejection::TooLong {
                what: "body",
                limit: PLAN_BODY_MAX_CHARS,
                chars: PLAN_BODY_MAX_CHARS + 1
            })
        );
        assert!(check_write(&"a".repeat(PLAN_BODY_MAX_CHARS), "s").is_ok());
        let long_summary = "s".repeat(PLAN_SUMMARY_MAX_CHARS + 1);
        assert!(matches!(
            check_write("b", &long_summary),
            Err(PlanRejection::TooLong {
                what: "summary",
                ..
            })
        ));
        let said = check_write(&long, "s").unwrap_err().to_string();
        assert!(said.contains("Nothing was written"), "{said}");
        assert!(
            said.contains("belongs in a document the Plan points to"),
            "{said}"
        );
        // A summary is not a Plan: its refusal says how to shorten a line, not a spec.
        let said = check_write("b", &long_summary).unwrap_err().to_string();
        assert!(
            said.contains("quote only the words that name the change")
                && !said.contains("document the Plan points to"),
            "{said}"
        );
    }

    #[test]
    fn a_request_is_required_and_known_is_not() {
        assert!(check_request("  \n").is_err());
        assert_eq!(check_request("do it\n\n\nnow").unwrap(), "do it\n\nnow");
        assert_eq!(check_known("  ").unwrap(), None);
        assert_eq!(check_known("a").unwrap().as_deref(), Some("a"));
        assert!(check_known(&"a".repeat(PLAN_REQUEST_MAX_CHARS + 1)).is_err());
    }

    #[test]
    fn completed_needs_an_approved_plan_and_tasks_all_closed() {
        let done = progress(&[("T1", TaskState::Done), ("T2", TaskState::Dropped)]);
        assert_eq!(completion_refusal(PlanState::Approved, Some(&done)), None);
        assert_eq!(
            completion_refusal(PlanState::Drafting, Some(&done)),
            Some(CompletionRefusal::NeverApproved)
        );
        assert_eq!(
            completion_refusal(PlanState::Approved, None),
            Some(CompletionRefusal::NoTasks)
        );
        assert_eq!(
            completion_refusal(PlanState::Approved, Some(&progress(&[]))),
            Some(CompletionRefusal::NoTasks)
        );
        for open in [TaskState::Todo, TaskState::Doing, TaskState::Blocked] {
            let some_open = progress(&[("T1", TaskState::Done), ("T2", open)]);
            assert_eq!(
                completion_refusal(PlanState::Approved, Some(&some_open)),
                Some(CompletionRefusal::OpenTasks(vec!["T2".to_string()])),
                "{open:?}"
            );
        }
    }

    #[test]
    fn an_open_task_that_is_not_marked_refuses_and_a_marked_one_never_does() {
        for open in [TaskState::Todo, TaskState::Doing, TaskState::Blocked] {
            let unmarked_open = marked_progress(&[
                ("T1", TaskState::Done, false),
                ("A", TaskState::Done, true),
                ("T2", open, false),
            ]);
            assert_eq!(
                completion_refusal(PlanState::Approved, Some(&unmarked_open)),
                Some(CompletionRefusal::OpenTasks(vec!["T2".to_string()])),
                "{open:?}"
            );
            // The same state on a marked task is set aside, whatever it is.
            let marked_open = marked_progress(&[("T1", TaskState::Done, false), ("A", open, true)]);
            assert_eq!(
                completion_refusal(PlanState::Approved, Some(&marked_open)),
                None,
                "{open:?}"
            );
        }
    }

    #[test]
    fn marking_every_task_is_a_refusal_of_its_own_and_not_the_no_task_one() {
        let all_marked =
            marked_progress(&[("A", TaskState::Done, true), ("B", TaskState::Todo, true)]);
        let refusal = completion_refusal(PlanState::Approved, Some(&all_marked)).unwrap();
        assert_eq!(refusal, CompletionRefusal::NoPlanTasks);
        assert_ne!(
            Some(refusal.clone()),
            completion_refusal(PlanState::Approved, None)
        );
        let said = refusal.to_string();
        assert!(said.contains("marked outside_plan"), "{said}");
        assert!(said.contains("Plan's ids"), "{said}");
        // And the no-task wording stays what it was.
        let none = CompletionRefusal::NoTasks.to_string();
        assert!(none.contains("no task at all"), "{none}");
    }

    #[test]
    fn the_open_tasks_refusal_says_how_to_move_one_that_is_not_the_plans() {
        let said =
            CompletionRefusal::OpenTasks(vec!["T2".to_string(), "T3".to_string()]).to_string();
        assert!(said.contains("(T2, T3)"), "{said}");
        assert!(
            said.contains("mark it outside_plan in Progress and call again"),
            "{said}"
        );
        // A task that is only waiting is not the one that sentence is for.
        assert!(
            said.contains(
                "Do not mark a task of this Plan outside_plan only because it is waiting"
            ) && said.contains("changing them is the operator's")
                && said.contains("add the wait as a new task with its own id"),
            "{said}"
        );
    }

    #[test]
    fn the_operators_close_goes_through_the_same_gate_and_ignores_marked_tasks() {
        let only_marked_open = marked_progress(&[
            ("T1", TaskState::Done, false),
            ("A", TaskState::Doing, true),
        ]);
        assert_eq!(
            operator_close_result(PlanState::Approved, Some(&only_marked_open)),
            PlanResult::Completed
        );
        let all_marked = marked_progress(&[("A", TaskState::Done, true)]);
        assert_eq!(
            operator_close_result(PlanState::Approved, Some(&all_marked)),
            PlanResult::Abandoned
        );
        // The mark counts for nothing without a version in force.
        assert_eq!(
            operator_close_result(PlanState::Drafting, Some(&only_marked_open)),
            PlanResult::Abandoned
        );
    }

    #[test]
    fn the_operators_close_is_completed_only_when_completed_would_be_allowed() {
        let done = progress(&[("T1", TaskState::Done)]);
        let open = progress(&[("T1", TaskState::Doing)]);
        assert_eq!(
            operator_close_result(PlanState::Approved, Some(&done)),
            PlanResult::Completed
        );
        assert_eq!(
            operator_close_result(PlanState::Approved, Some(&open)),
            PlanResult::Abandoned
        );
        assert_eq!(
            operator_close_result(PlanState::Drafting, Some(&done)),
            PlanResult::Abandoned
        );
    }

    #[test]
    fn only_the_planner_and_the_goinkyo_get_a_drafts_body() {
        let view = PlanView {
            release_history: None,
            plan: plan(PlanState::Approved),
            in_force: Some(version(1, VersionKind::OperatorApproved)),
            pending: Some(version(2, VersionKind::Draft)),
        };
        for role in [BrigadeRole::Director, BrigadeRole::Worker] {
            let text = read_plan_text(role, Some(&view));
            assert!(text.contains("BODY-1"), "{role:?}: {text}");
            assert!(!text.contains("BODY-2"), "{role:?}: {text}");
            assert!(
                text.contains("A newer draft awaits the operator's approval"),
                "{role:?}: {text}"
            );
        }
        let planner = read_plan_text(BrigadeRole::Planner, Some(&view));
        assert!(
            planner.contains("BODY-1") && planner.contains("BODY-2"),
            "{planner}"
        );
        assert!(planner.contains("version 2 (not approved"), "{planner}");
        // The Goinkyo reviews a draft before the operator approves it, so it reads the
        // draft, and is told it is not settled and may be replaced.
        let goinkyo = read_plan_text(BrigadeRole::Goinkyo, Some(&view));
        assert!(
            goinkyo.contains("BODY-1") && goinkyo.contains("BODY-2"),
            "{goinkyo}"
        );
        assert!(
            goinkyo.contains("The Planner's latest draft, version 2 (not approved")
                && goinkyo.contains("may write a newer one while you review"),
            "{goinkyo}"
        );
    }

    #[test]
    fn before_any_approval_others_are_told_there_is_nothing_to_act_on() {
        let view = PlanView {
            release_history: None,
            plan: plan(PlanState::Drafting),
            in_force: None,
            pending: Some(version(1, VersionKind::Draft)),
        };
        let worker = read_plan_text(BrigadeRole::Worker, Some(&view));
        assert!(!worker.contains("BODY-1"), "{worker}");
        assert!(worker.contains("Drafting, no approved version"), "{worker}");
        let planner = read_plan_text(BrigadeRole::Planner, Some(&view));
        assert!(planner.contains("BODY-1"), "{planner}");
        // Not even a first draft yet.
        let empty = PlanView {
            release_history: None,
            plan: plan(PlanState::Drafting),
            in_force: None,
            pending: None,
        };
        let text = read_plan_text(BrigadeRole::Director, Some(&empty));
        assert!(text.contains("Drafting, no approved version"), "{text}");
        // The Goinkyo reads a first draft like the Planner does, before any approval.
        let goinkyo = read_plan_text(BrigadeRole::Goinkyo, Some(&view));
        assert!(goinkyo.contains("BODY-1"), "{goinkyo}");
    }

    #[test]
    fn a_release_is_said_to_be_the_planners_and_an_approval_the_operators() {
        let released = PlanView {
            release_history: None,
            plan: plan(PlanState::Approved),
            in_force: Some(version(2, VersionKind::PlannerReleased)),
            pending: None,
        };
        let text = read_plan_text(BrigadeRole::Director, Some(&released));
        assert!(text.contains("released by the Planner"), "{text}");
        assert!(
            !text.contains("within what the operator approved"),
            "a release can rest on the operator's words, so it is not said to stay inside what they approved: {text}"
        );
        assert!(!text.contains("awaits"), "{text}");
        let approved = PlanView {
            release_history: None,
            plan: plan(PlanState::Approved),
            in_force: Some(version(1, VersionKind::OperatorApproved)),
            pending: None,
        };
        assert!(
            read_plan_text(BrigadeRole::Worker, Some(&approved))
                .contains("approved by the operator")
        );
    }

    #[test]
    fn no_plan_is_said_so() {
        assert_eq!(
            read_plan_text(BrigadeRole::Worker, None),
            "This brigade has no open Plan."
        );
    }

    /// A frame of fixed width for the splitting tests: the budget arithmetic is
    /// then plain, and the real header and footer have their own test.
    fn frame_header(part: usize, of: usize) -> String {
        format!("<{part}/{of}>\n")
    }

    fn frame_footer(part: usize) -> String {
        format!("\n(next {})\n", part + 1)
    }

    fn split(text: &str, budget: usize) -> Vec<String> {
        split_into_parts(text, budget, frame_header, frame_footer)
    }

    /// The pieces of `parts` with every header and footer taken off, joined.
    fn unframed(parts: &[String]) -> String {
        let of = parts.len();
        parts
            .iter()
            .enumerate()
            .map(|(index, part)| {
                let part_no = index + 1;
                let rest = part
                    .strip_prefix(&frame_header(part_no, of))
                    .unwrap_or_else(|| panic!("part {part_no} has no header: {part:?}"));
                if part_no < of {
                    rest.strip_suffix(&frame_footer(part_no))
                        .unwrap_or_else(|| panic!("part {part_no} has no footer: {part:?}"))
                } else {
                    assert!(
                        !rest.contains("(next"),
                        "the last part has a footer: {part:?}"
                    );
                    rest
                }
            })
            .collect()
    }

    #[test]
    fn a_view_that_fits_is_one_part_and_is_returned_as_it_is() {
        let text = "line one\nline two\n";
        assert_eq!(split(text, text.len()), vec![text.to_string()]);
        assert_eq!(split("", 10), vec![String::new()]);
        let view = PlanView {
            release_history: None,
            plan: plan(PlanState::Approved),
            in_force: Some(version(1, VersionKind::OperatorApproved)),
            pending: None,
        };
        assert_eq!(
            read_plan_parts(BrigadeRole::Worker, Some(&view), 32_000),
            vec![read_plan_text(BrigadeRole::Worker, Some(&view))]
        );
        assert_eq!(
            read_plan_parts(BrigadeRole::Worker, None, 5),
            vec!["This brigade has no open Plan.".to_string()],
            "the words about there being no Plan are not cut"
        );
    }

    #[test]
    fn one_byte_over_the_budget_makes_two_parts_each_within_it() {
        let line = "0123456789\n";
        let text = line.repeat(4);
        // Room for exactly two lines after the frame of a one-digit part.
        let frame = frame_header(9, 9).len() + frame_footer(9).len();
        let budget = frame + 2 * line.len();
        let parts = split(&text, budget);
        assert_eq!(parts.len(), 2, "{parts:?}");
        assert!(parts.iter().all(|part| part.len() <= budget), "{parts:?}");
        assert_eq!(unframed(&parts), text);
        assert_eq!(parts[0], format!("<1/2>\n{}\n(next 2)\n", line.repeat(2)));

        // The text itself at the budget is one part; one byte less is not.
        assert_eq!(split(&text, text.len()).len(), 1);
        assert!(split(&text, text.len() - 1).len() > 1);
    }

    #[test]
    fn japanese_text_is_counted_in_bytes_and_cut_between_lines() {
        let line = "\u{65e5}\u{672c}\u{8a9e}\u{306e}\u{884c}\u{3067}\u{3059}\u{3002}\n";
        assert_eq!(line.len(), 25);
        let text = line.repeat(10);
        let budget = 100;
        let parts = split(&text, budget);
        assert!(parts.len() > 1);
        assert!(parts.iter().all(|part| part.len() <= budget), "{parts:?}");
        for part in &parts {
            let body_start = part.find('\n').unwrap() + 1;
            assert!(
                part[body_start..]
                    .lines()
                    .all(|l| l.is_empty() || l.starts_with('\u{65e5}') || l.starts_with('(')),
                "a line was cut: {part:?}"
            );
        }
        assert_eq!(unframed(&parts), text);
    }

    #[test]
    fn a_line_longer_than_a_part_is_cut_on_a_character_boundary() {
        // A three-byte character, with the cut landing on each of its bytes.
        for lead in 0..3 {
            let text = format!("{}{}\ntail\n", "a".repeat(lead), "\u{3042}".repeat(60));
            let parts = split(&text, 60);
            assert!(parts.len() > 2, "{parts:?}");
            assert!(parts.iter().all(|part| part.len() <= 60), "{parts:?}");
            assert_eq!(unframed(&parts), text, "lead {lead}");
        }
        // What is left of a cut line goes on being filled by the lines after it.
        let text = format!("{}\nshort\n", "x".repeat(100));
        let parts = split(&text, 70);
        assert_eq!(unframed(&parts), text);
        assert!(parts.last().unwrap().contains("short"), "{parts:?}");
    }

    #[test]
    fn every_part_but_the_last_ends_with_the_footer_that_names_the_next() {
        let text = "row\n".repeat(200);
        let parts = split(&text, 120);
        assert!(parts.len() > 3);
        for (index, part) in parts.iter().enumerate() {
            let part_no = index + 1;
            assert!(part.starts_with(&frame_header(part_no, parts.len())));
            assert_eq!(
                part.ends_with(&frame_footer(part_no)),
                part_no < parts.len(),
                "part {part_no}"
            );
        }
    }

    #[test]
    fn the_room_set_aside_follows_the_digits_of_the_part_count() {
        // Past nine parts the numbers have two digits and the frame grows: no part
        // may then exceed the budget, and the count in the headers must be right.
        let text = "row\n".repeat(400);
        let parts = split(&text, 60);
        assert!(parts.len() > 9, "{}", parts.len());
        assert!(parts.iter().all(|part| part.len() <= 60), "{parts:?}");
        assert_eq!(unframed(&parts), text);
    }

    #[test]
    fn the_header_names_the_plan_and_the_versions_the_text_shows() {
        assert_eq!(
            part_header(3, Some(5), None, 2, 4),
            "[banto] Plan 3, version in force 5, part 2 of 4\n\n"
        );
        assert_eq!(
            part_header(3, Some(5), Some(6), 1, 4),
            "[banto] Plan 3, version in force 5, draft 6, part 1 of 4\n\n"
        );
        assert_eq!(
            part_header(3, None, Some(1), 1, 2),
            "[banto] Plan 3, version in force none, draft 1, part 1 of 2\n\n"
        );
        assert_eq!(
            part_footer(2),
            "\n[banto] More of this Plan follows: call read_plan with part = 3.\n"
        );
    }

    #[test]
    fn a_long_view_is_cut_with_the_header_of_what_its_reader_is_shown() {
        let mut in_force = version(1, VersionKind::OperatorApproved);
        in_force.body = "spec line\n".repeat(120);
        let mut draft = version(2, VersionKind::Draft);
        draft.body = "draft line\n".repeat(120);
        let view = PlanView {
            release_history: None,
            plan: plan(PlanState::Approved),
            in_force: Some(in_force),
            pending: Some(draft),
        };
        let budget = 400;
        let planner = read_plan_parts(BrigadeRole::Planner, Some(&view), budget);
        let worker = read_plan_parts(BrigadeRole::Worker, Some(&view), budget);
        let goinkyo = read_plan_parts(BrigadeRole::Goinkyo, Some(&view), budget);
        assert!(
            goinkyo[0].starts_with("[banto] Plan 3, version in force 1, draft 2, part 1 of "),
            "a reader shown the draft is told which draft: {:?}",
            goinkyo[0]
        );
        assert!(planner.len() > 1 && worker.len() > 1);
        assert!(
            planner
                .iter()
                .chain(&worker)
                .all(|part| part.len() <= budget)
        );
        assert!(
            planner[0].starts_with("[banto] Plan 3, version in force 1, draft 2, part 1 of "),
            "{:?}",
            planner[0]
        );
        assert!(
            worker[0].starts_with("[banto] Plan 3, version in force 1, part 1 of "),
            "{:?}",
            worker[0]
        );
        let planner_all = planner.concat();
        assert_eq!(planner_all.matches("spec line").count(), 120);
        assert_eq!(planner_all.matches("draft line").count(), 120);
        assert_eq!(worker.concat().matches("draft line").count(), 0);
    }

    fn approved_by(approval: Option<Approval>) -> PlanView {
        let mut in_force = version(1, VersionKind::OperatorApproved);
        in_force.approval = approval;
        PlanView {
            release_history: None,
            plan: plan(PlanState::Approved),
            in_force: Some(in_force),
            pending: None,
        }
    }

    #[test]
    fn every_route_says_how_it_was_approved_in_read_plan_and_in_the_export() {
        let words = "Go ahead, but keep the key.";
        for (approval, said) in [
            (Some(Approval::Key), "approved by the operator)"),
            (None, "approved by the operator)"),
            (Some(Approval::Crit), "approved by the operator in crit)"),
            (
                Some(Approval::Director {
                    words: words.to_string(),
                }),
                "approved by the Director, reporting the operator's words: \
                 \u{ab}Go ahead, but keep the key.\u{bb})",
            ),
        ] {
            let view = approved_by(approval.clone());
            let read = read_plan_text(BrigadeRole::Director, Some(&view));
            assert!(
                read.contains(&format!("Version in force: 1 ({said}")),
                "{approval:?}: {read}"
            );
            let export = render_export(7, &view, None);
            assert!(
                export.contains(&format!("## Plan \u{2014} version 1 ({said}")),
                "{approval:?}: {export}"
            );
        }
    }

    #[test]
    fn a_pending_draft_read_by_the_director_is_whole_and_headed_not_approved() {
        let mut draft = version(2, VersionKind::Draft);
        draft.body = "first\nsecond\nthird".to_string();
        let view = PlanView {
            release_history: None,
            plan: plan(PlanState::Approved),
            in_force: Some(version(1, VersionKind::OperatorApproved)),
            pending: Some(draft),
        };
        let text = read_pending_text(Some(&view));
        assert!(
            text.starts_with("Not approved: do not start work on it or pass it to Workers.\n"),
            "{text}"
        );
        assert!(
            text.contains("approve_plan(number 3, version 2, words)"),
            "{text}"
        );
        assert!(text.contains("first\nsecond\nthird"), "{text}");
        assert!(
            !text.contains("BODY-1"),
            "the version in force is not what is asked for: {text}"
        );
        let none_waiting = approved_by(Some(Approval::Key));
        assert!(read_pending_text(Some(&none_waiting)).contains("No draft of Plan 3 is waiting"),);
        assert_eq!(read_pending_text(None), "This brigade has no open Plan.");
    }

    #[test]
    fn the_approval_tokens_and_columns_round_trip_and_refuse_what_they_cannot_read() {
        for approval in [
            Approval::Key,
            Approval::Crit,
            Approval::Director {
                words: "yes".to_string(),
            },
        ] {
            assert_eq!(
                Approval::from_columns(approval.as_token(), approval.words()),
                Some(approval)
            );
        }
        assert_eq!(Approval::from_columns("director", None), None);
        assert_eq!(Approval::from_columns("telepathy", None), None);
        // Words that came with a route that has none are not the route's.
        assert_eq!(
            Approval::from_columns("key", Some("stray")),
            Some(Approval::Key)
        );
    }

    #[test]
    fn the_operators_words_are_folded_to_one_line_and_refused_when_empty_or_too_long() {
        assert_eq!(
            check_approval_words("  ok,\n go \t ahead "),
            Ok("ok, go ahead".to_string())
        );
        for empty in ["", "   ", "\n\t", "\u{200b}"] {
            assert!(
                matches!(
                    check_approval_words(empty),
                    Err(PlanRejection::NothingVisible { what: "words" })
                ),
                "{empty:?}"
            );
        }
        let at_limit = "w".repeat(APPROVAL_WORDS_MAX_CHARS);
        assert_eq!(check_approval_words(&at_limit), Ok(at_limit.clone()));
        let too_long = format!("{at_limit}w");
        let refusal = check_approval_words(&too_long).unwrap_err();
        assert!(
            matches!(refusal, PlanRejection::TooLong { what: "words", .. }),
            "{refusal:?}"
        );
        assert!(
            refusal
                .to_string()
                .starts_with("`words` is 501 characters; the limit is 500."),
            "{refusal}"
        );
        // Multi-byte text counts characters, not bytes.
        let japanese = "\u{3042}".repeat(APPROVAL_WORDS_MAX_CHARS);
        assert_eq!(check_approval_words(&japanese), Ok(japanese.clone()));
    }

    #[test]
    fn the_notice_to_the_director_tells_the_route_and_the_key_s_text_is_unchanged() {
        let key = approval_notice(3, 2, None, &Approval::Key);
        assert!(
            key.starts_with(
                "The operator approved Plan 3, version 2, with the key on banto's reading screen. \
                 Call read_plan"
            ),
            "{key}"
        );
        let crit = approval_notice(3, 2, None, &Approval::Crit);
        assert!(
            crit.starts_with("The operator approved Plan 3, version 2, in crit. Call read_plan"),
            "{crit}"
        );
        let words = Approval::Director {
            words: "go".to_string(),
        };
        let director = approval_notice(3, 2, None, &words);
        assert!(
            director.starts_with(
                "You approved Plan 3, version 2, reporting the operator's words: \u{ab}go\u{bb}. \
                 banto recorded them as you gave them and did not check them. What is now in \
                 force is the draft you read with read_plan (pending: true): copy its tasks \
                 into Progress with update_progress."
            ),
            "{director}"
        );
        // The Director already read the draft, so it is not told to read it again; every
        // route gets the same rest of the message, from the ids on.
        assert!(!director.contains("Call read_plan"), "{director}");
        let tail = |text: &str| text[text.find(" Give each the id").unwrap()..].to_string();
        assert_eq!(tail(&key), tail(&crit));
        assert_eq!(tail(&key), tail(&director));
    }

    #[test]
    fn the_export_shows_the_version_in_force_and_never_a_pending_drafts_body() {
        let view = PlanView {
            release_history: None,
            plan: plan(PlanState::Approved),
            in_force: Some(version(1, VersionKind::OperatorApproved)),
            pending: Some(version(2, VersionKind::Draft)),
        };
        let out = render_export(7, &view, None);
        assert!(out.contains("# Plan 3"), "{out}");
        assert!(out.contains("State: approved"), "{out}");
        assert!(out.contains("BODY-1") && !out.contains("BODY-2"), "{out}");
        assert!(out.contains("never approved and is not included"), "{out}");
        assert!(!out.contains("Progress at the end"), "{out}");
    }

    #[test]
    fn the_export_of_a_plan_never_approved_marks_the_draft_as_one() {
        let view = PlanView {
            release_history: None,
            plan: plan(PlanState::Drafting),
            in_force: None,
            pending: Some(version(1, VersionKind::Draft)),
        };
        let out = render_export(7, &view, None);
        assert!(out.contains("DRAFT, version 1 (never approved)"), "{out}");
        assert!(out.contains("BODY-1"), "{out}");
    }

    #[test]
    fn a_closed_export_says_how_it_ended_and_ends_with_the_final_progress() {
        let mut closed = plan(PlanState::Closed);
        closed.result = Some(PlanResult::Completed);
        closed.closed_by = Some(PlanCloser::Director);
        let view = PlanView {
            release_history: None,
            plan: closed,
            in_force: Some(version(1, VersionKind::OperatorApproved)),
            pending: None,
        };
        let mut done = marked_progress(&[
            ("T1", TaskState::Done, false),
            ("A", TaskState::Doing, true),
        ]);
        done.tasks[0].note = "merged".to_string();
        done.tasks[1].note = "fixed a typo".to_string();
        let out = render_export(7, &view, Some(&done));
        assert!(
            out.contains("State: closed (completed by the director)"),
            "{out}"
        );
        assert!(out.contains("## Progress at the end"), "{out}");
        // The Plan's tasks first, then the group, in the same line format.
        assert!(
            out.contains("- T1 [done] merged\n\nOutside the Plan:\n- A [doing] fixed a typo\n"),
            "{out}"
        );
    }

    #[test]
    fn an_export_without_marked_tasks_has_no_outside_group_and_one_without_a_version_draws_no_mark()
    {
        let in_force = PlanView {
            release_history: None,
            plan: plan(PlanState::Closed),
            in_force: Some(version(1, VersionKind::OperatorApproved)),
            pending: None,
        };
        let plain = progress(&[("T1", TaskState::Done)]);
        let out = render_export(7, &in_force, Some(&plain));
        assert!(!out.contains("Outside the Plan"), "{out}");
        // Never approved: the mark is not drawn, the task is listed with the rest.
        let drafting = PlanView {
            release_history: None,
            plan: plan(PlanState::Closed),
            in_force: None,
            pending: Some(version(1, VersionKind::Draft)),
        };
        let marked =
            marked_progress(&[("T1", TaskState::Done, false), ("A", TaskState::Done, true)]);
        let out = render_export(7, &drafting, Some(&marked));
        assert!(!out.contains("Outside the Plan"), "{out}");
        assert!(out.contains("- T1 [done]\n- A [done]\n"), "{out}");
    }

    #[test]
    fn the_notices_are_banto_words_that_name_the_plan_and_version() {
        let approval = approval_notice(3, 2, Some(GoinkyoConsult::Design), &Approval::Key);
        assert!(approval.contains("Plan 3") && approval.contains("version 2"));
        assert!(approval.contains("read_plan") && approval.contains("update_progress"));
        assert!(
            approval.starts_with(
                "The operator approved Plan 3, version 2, with the key on banto's reading \
                 screen. Call read_plan to see what is now in force, and copy its tasks into \
                 Progress with update_progress."
            ),
            "plan_metrics matches the start of the body: {approval}"
        );
        for clause in [
            "Give each the id the Plan gives it",
            "set outside_plan only on a task that is not this Plan's work",
            "ask the Planner for an amendment",
            "you start no work outside the Plan on your own initiative",
        ] {
            assert!(approval.contains(clause), "{clause:?} not in {approval}");
        }
        for clause in [
            "How the Plan is carried out is yours",
            "none of it goes to the Planner",
            "you are their window",
            "no key is needed unless they said they will read it first",
            "the work does not stop for it",
            "ask with one if you do not have them",
            "say so in your answer to the operator in that turn",
        ] {
            assert!(approval.contains(clause), "{clause:?} not in {approval}");
        }
        let release = release_notice(3, 4, "split T2");
        assert!(release.contains("Plan 3") && release.contains("version 4"));
        assert!(release.contains("split T2") && release.contains("not a new approval"));
        assert!(release.contains("no review of its own") && release.contains("build nothing"));
        assert!(
            release.contains("opens with the operator's words")
                && release.contains("record in Progress that the version came in force")
                && release.contains("whether to keep that version")
                && release.contains("written in the Planner's pane are not in yours")
                && release.contains("leaves what is theirs alone"),
            "{release}"
        );
        assert!(
            !release.contains("inside what the operator approved"),
            "a release on the operator's words is not inside what they approved: {release}"
        );
    }

    #[test]
    fn the_first_draft_notice_carries_the_review_only_where_a_level_asks_for_one() {
        for level in [
            None,
            Some(GoinkyoConsult::Off),
            Some(GoinkyoConsult::Disputes),
        ] {
            assert_eq!(draft_notice(2, 1, level), None, "{level:?}");
        }
        let design = draft_notice(2, 1, Some(GoinkyoConsult::Design)).unwrap();
        let decisions = draft_notice(2, 1, Some(GoinkyoConsult::Decisions)).unwrap();
        assert!(
            design.contains("You cannot read the draft yet")
                && design
                    .contains("the request you filed with open_planner (its request and known)")
                && design.contains("the approval message asks again"),
            "{design}"
        );
        assert!(!decisions.contains("lasting change"), "{decisions}");
        assert!(!decisions.contains("cannot read the draft"), "{decisions}");
        for t in [&design, &decisions] {
            assert!(
                t.starts_with("The Planner wrote the first draft of Plan 2, version 1."),
                "{t}"
            );
            for clause in [
                "nothing is built from it",
                "The Goinkyo reads the draft with read_plan",
                "name version 1 in the request",
                "ask for findings that name the version they read",
                "go to the Planner with send_to_peer, naming that version",
                "put no request_decision for it",
                "Do not wait for the key",
                "the review comes after the approval",
            ] {
                assert!(t.contains(clause), "{clause:?} not in {t}");
            }
        }
    }

    #[test]
    fn the_approval_notice_does_not_send_again_what_the_first_draft_already_sent() {
        for level in [
            None,
            Some(GoinkyoConsult::Off),
            Some(GoinkyoConsult::Design),
            Some(GoinkyoConsult::Decisions),
        ] {
            let t = approval_notice(1, 2, level, &Approval::Key);
            assert!(
                t.contains(
                    "If you already sent a draft of this Plan to the Goinkyo before this approval \
                     (this version or an earlier one), do not send it again"
                ) && t.contains("each names the version it read"),
                "{level:?}: {t}"
            );
        }
    }

    #[test]
    fn the_approval_notice_says_what_each_consultation_level_does_with_a_plan() {
        let text = |level| approval_notice(1, 1, level, &Approval::Key);
        for level in [
            None,
            Some(GoinkyoConsult::Off),
            Some(GoinkyoConsult::Disputes),
        ] {
            let t = text(level);
            assert!(t.contains("only if the operator asks"), "{level:?}: {t}");
            assert!(!t.contains("before the first errand"), "{level:?}: {t}");
        }
        let design = text(Some(GoinkyoConsult::Design));
        assert!(
            design.contains("If it contains a lasting change"),
            "{design}"
        );
        assert!(design.contains("otherwise no review is needed"), "{design}");
        let decisions = text(Some(GoinkyoConsult::Decisions));
        assert!(
            decisions.contains("Send it to the Goinkyo with kind"),
            "{decisions}"
        );
        assert!(!decisions.contains("lasting change"), "{decisions}");
        // Whatever the level, a review in flight blocks the build and its findings
        // are sorted the same way: a change to the Plan's text goes to the Planner and
        // Progress, what is the operator's goes to them first, and how the work is
        // carried out stays with the Director.
        for level in [
            None,
            Some(GoinkyoConsult::Off),
            Some(GoinkyoConsult::Disputes),
            Some(GoinkyoConsult::Design),
            Some(GoinkyoConsult::Decisions),
        ] {
            let t = text(level);
            assert!(t.contains("build nothing"), "{level:?}: {t}");
            assert!(
                t.contains("one that changes only how you carry the work out, you act on yourself"),
                "{level:?}: {t}"
            );
            assert!(
                t.contains("go to the Planner with send_to_peer and to Progress"),
                "{level:?}: {t}"
            );
            assert!(
                t.contains("go to the operator with request_decision first, and to the Planner with their answer quoted")
                    && t.contains("a choice the Plan says is theirs"),
                "{level:?}: {t}"
            );
        }
    }
}
