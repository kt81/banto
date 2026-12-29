//! TUI application state.
//!
//! All filtering, sorting, selection and scroll math lives here as a plain,
//! UI-free struct so it can be unit-tested without a terminal. The emporium's
//! `crate::engine` drives it and `banto-tui` renders it.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::model::{Activity, AgentKind, AgySupport, BrigadeRole, SessionRow};
use crate::path_completion::{self, PathRules};
use crate::reading::ReadingState;

/// A group id, mirroring `banto_io::store::GroupId` (`i64`) without
/// coupling `App` to the store crate's types.
pub type GroupId = i64;

/// Whether the session list lists `row` at `reveal`: the level shows it, and it
/// is not a brigade member's session (`hidden`: Workers, Goinkyo and Planners,
/// hidden at every level). The query is not part of it. `App::compute_filtered`
/// and `banto list --json` both ask this, so the two cannot disagree about which
/// rows exist.
pub fn is_listed(row: &SessionRow, hidden: &HashSet<String>, reveal: Reveal) -> bool {
    reveal.shows(row) && !hidden.contains(&row.id)
}

/// Physical lines one session row occupies in the list: title and age, then
/// cwd and agent (`banto_tui::view` draws exactly this many). A section
/// header is always one line, so [`App::offset`]/[`App::viewport_height`]
/// stay in *item* units (a position in [`App::display_sequence`]) while
/// everything that compares against physical space — `ensure_visible`,
/// `click`, `visible`, `selected_in_viewport` — converts through
/// [`App::line_weight`] instead of assuming one line per item.
pub const ROW_LINES: usize = 2;

/// Maximum gap between two clicks on the same row to count as a double-click.
const DOUBLE_CLICK_INTERVAL: Duration = Duration::from_millis(400);

/// Number of Unicode scalar values in `s` — the unit every text-input cursor
/// position is counted in, so a cursor index can never land inside a
/// multi-byte character's encoding.
fn char_len(s: &str) -> usize {
    s.chars().count()
}

/// Byte offset of the char-index `idx` position within `s` (i.e. where a
/// cursor at that index actually sits), or `s.len()` once `idx` is at or past
/// the end.
fn byte_offset(s: &str, idx: usize) -> usize {
    s.char_indices().nth(idx).map(|(i, _)| i).unwrap_or(s.len())
}

fn insert_at_cursor(s: &mut String, cursor: usize, c: char) {
    s.insert(byte_offset(s, cursor), c);
}

/// Remove the character immediately before char-index `cursor`, returning
/// whether anything was removed (`false` when `cursor == 0`, matching how
/// Backspace at the start of a field does nothing).
fn remove_before_cursor(s: &mut String, cursor: usize) -> bool {
    if cursor == 0 {
        return false;
    }
    let end = byte_offset(s, cursor);
    let start = byte_offset(s, cursor - 1);
    s.replace_range(start..end, "");
    true
}

/// Remove the character at char-index `cursor`, returning whether anything
/// was removed (`false` once the cursor is at or past the end).
fn remove_at_cursor(s: &mut String, cursor: usize) -> bool {
    let start = byte_offset(s, cursor);
    let Some(c) = s[start..].chars().next() else {
        return false;
    };
    s.replace_range(start..start + c.len_utf8(), "");
    true
}

/// Outcome of a left-click on the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickOutcome {
    Selected,
    /// The row was activated (double click) — equivalent to pressing Enter.
    Activated,
}

/// The list's search (`/`), present while it is open.
struct SearchBox {
    query: String,
    /// Char-index position of the text cursor within `query` (0..=its char
    /// length).
    cursor: usize,
    /// The session selected when the box was opened: where a search with no
    /// hit leaves the selection when it ends.
    origin: Option<String>,
}

/// A modal dialog overlaying the list, blocking the list's and the search box's
/// key handling until it's confirmed or cancelled. Only one is ever open at a time.
pub enum Modal {
    /// The `n` new-session dialog: pick or type a cwd to launch `claude`
    /// fresh in (not a resume of an existing session).
    NewSession(NewSessionState),
    /// The `d` archive confirm dialog: Enter archives, Esc cancels.
    ConfirmArchive { session_id: String, title: String },
    /// The `g` group-join dialog: pick an existing group or type a new name.
    GroupJoin(GroupJoinState),
    /// The `g` dialog's Ctrl+R on a highlighted existing group: type a
    /// replacement name (`GroupRenameState`), kept as its own `Modal` rather
    /// than a `GroupJoin` field so the join filter's input and the new name
    /// are never the same buffer. See `App::open_group_rename_modal`.
    GroupRename(GroupRenameState),
    /// The `g` dialog's Ctrl+X on a highlighted existing group: Enter
    /// deletes it, Esc cancels. Deleting only removes `group_id`'s
    /// membership rows (`Store::delete_group`) — the sessions that were in
    /// it are untouched and simply become ungrouped, same as
    /// `GroupJoinTarget::Leave`.
    ConfirmGroupDelete { group_id: GroupId, name: String },
    /// The emporium's `B`-on-a-Director disband confirm dialog: Enter
    /// disbands the brigade (`brigade_id`), Esc cancels. `name` is the
    /// Director's title, for the prompt.
    ConfirmDisband { brigade_id: i64, name: String },
    /// The emporium's close-a-brigade confirm dialog (prefix-`x` on the
    /// Director's tile, `x` on the Director's row): Enter ends every process
    /// the brigade has hosted, Esc cancels. Nothing is deleted: the brigade, its
    /// members, their sessions and the mail all stay, and Enter on the
    /// Director's row opens it again. `name` is how the brigade is called, for
    /// the prompt. The dialog carries no list of panes: it is drawn from, and
    /// confirmed against, the panes hosted at that moment
    /// (`EmporiumState::close_reading`), so what it says is what Enter ends.
    ConfirmCloseBrigade { brigade_id: i64, name: String },
    /// Prefix-`x` on a Planner's tile: Enter closes the brigade's open Plan and ends
    /// the Planner with it, Esc cancels. Its own dialog rather than
    /// [`Self::ConfirmKill`]'s, because a Planner is not dismissed like a Worker:
    /// what leaves is a Plan, with its export and the operator's own word as the
    /// result, and the dialog has to say so. `name` is the brigade, as it is called
    /// to the operator.
    ConfirmClosePlanner { brigade_id: i64, name: String },
    /// The emporium's prefix-`x` confirm dialog. Enter confirms, Esc cancels.
    /// What confirming does depends on who the focused pane is:
    ///
    /// - a brigade member other than the Director — a Worker or the Goinkyo
    ///   (`dismisses` is `Some`) — is **dismissed**: it leaves the brigade for
    ///   good (membership, read cursor, mail addressed to it) and its pane ends.
    ///   There is no "close the pane and keep the member": a Worker is
    ///   disposable, and a member with no pane has no tile to act on.
    /// - a single non-brigade session (`dismisses` is `None`) has its process
    ///   ended and nothing else; it has no brigade at all. (A Director's pane
    ///   never opens this dialog: its Prefix+`x` is [`Self::ConfirmCloseBrigade`],
    ///   because a brigade whose Director alone was ended is broken.)
    ///
    /// `key` is the pane's `SessionKey` as a plain string (kept a `String` so
    /// `Modal` does not depend on an `embedded`-internal type); `title` is its
    /// session title, for the plain prompt.
    ConfirmKill {
        key: String,
        title: String,
        /// How the dialog names the member it is about to dismiss — what the
        /// operator calls it (a quoted display name or its bare token), decided
        /// in core so the dialog and the statuses agree. `None`: this is the
        /// plain kill prompt (see above).
        dismisses: Option<String>,
    },
    /// The F5 reading screen: what a brigade's Director asked the operator and
    /// how far its work is, read-only. Not a dialog the operator answers: it takes
    /// no text and confirms nothing but a jump to the Director's pane, and it is
    /// kept in this family so that, like the others, it is the only thing taking
    /// keys while it is open.
    Reading(ReadingState),
    /// The emporium's Worker picker for `[brigade] worker_agent = "select"`:
    /// choose which product the *Workers* about to be created (not the
    /// Director — that's already whatever session was promoted) will run
    /// as, and their model and reasoning effort, before any of them spawn.
    /// Shown when a brigade is formed and when a Worker is added; which of the
    /// two is in [`WorkerAgentPickerState::purpose`], and the dialog says so.
    WorkerAgentPicker(WorkerAgentPickerState),
    /// Shown instead of forming a brigade (or the `Select` picker above)
    /// when the brigade's Director or resolved Worker product is Codex and banto's
    /// `SessionStart` hook doesn't look trusted yet — Enter opens a solo
    /// pane running Codex's own trust-review startup
    /// (`Cmd::OpenCodexTrustPane`), Esc cancels. Either way, forming the
    /// brigade itself is abandoned for this press, not resumed afterward —
    /// see `crate::engine::update_codex_trust_checked`'s doc for why.
    ConfirmCodexTrust,
    /// Shown instead of forming a brigade (before either gate above) when
    /// the session about to become Director already has a pane open:
    /// brigade wiring (MCP config, Codex's `-c` overrides) only ever travels
    /// through a launch's own argv, so a pane opened before formation can't
    /// carry it — Enter kills that pane and reopens it wired once it's
    /// actually gone (`crate::engine::confirm_director_reopen_modal`/
    /// `update_pty_exited`), Esc cancels and nothing forms.
    ConfirmDirectorReopen {
        director_row_id: String,
        name: String,
    },
}

/// How much of the list the `a` key is currently revealing.
///
/// The order is the taxonomy, not a preference: **who hid a row decides
/// where it reappears.** `Hidden` reveals what banto hid on its own
/// judgment — agent-run sessions, presumed noise.
/// `Archived` additionally reveals what the *operator* buried: one row at a
/// time with `d`, and a dismissed Goinkyo's session, which banto archives
/// itself on the operator's standing instruction. That is a different kind of
/// fact from banto's own judgment and so sits a step further in rather than
/// beside it. (The archive cannot say which of the two buried a row; the store's
/// consultation record can for a Goinkyo's session, and nothing here asks it.)
///
/// Monotonic on purpose: each level is a strict superset of the one before,
/// so the count of what is still hidden means the same thing at every step
/// and the key stays one verb — "show me more".
///
/// Un-archiving is `D`, never `d` on a revealed row. A single key whose verb
/// flips depending on a mark drawn beside the row would put the meaning in
/// what is drawn rather than in what the key is — the same mistake
/// [`LEAVE_GROUP_LABEL`] exists to avoid one layer down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reveal {
    /// Ordinary sessions only.
    Ordinary,
    /// Plus what banto hid: agent-run sessions.
    Hidden,
    /// Plus what the operator archived, or told banto to archive.
    Archived,
}

impl Reveal {
    /// Whether this level shows `row` at all: the one place the three levels
    /// are turned into a yes or no, so the list, `hidden_count` and `banto list
    /// --json` ([`is_listed`]) can never drift apart about what "hidden" means.
    pub fn shows(self, row: &SessionRow) -> bool {
        let machine_hidden = row.is_agent;
        let operator_hidden = row.archived;
        match self {
            Reveal::Ordinary => !machine_hidden && !operator_hidden,
            Reveal::Hidden => !operator_hidden,
            Reveal::Archived => true,
        }
    }

    /// The next step of the `a` cycle, wrapping back to [`Self::Ordinary`].
    pub fn next(self) -> Self {
        match self {
            Reveal::Ordinary => Reveal::Hidden,
            Reveal::Hidden => Reveal::Archived,
            Reveal::Archived => Reveal::Ordinary,
        }
    }

    /// A word for the status line, naming what is now on screen.
    pub fn label(self) -> &'static str {
        match self {
            Reveal::Ordinary => "ordinary sessions",
            Reveal::Hidden => "hidden sessions",
            Reveal::Archived => "hidden and archived sessions",
        }
    }
}

/// State for the group-join modal: a free-text new-group-name input plus a
/// substring-filtered list of existing groups to pick from instead.
pub struct GroupJoinState {
    session_id: String,
    /// Every existing group, alphabetical (same order as `App::groups`) —
    /// captured once when the modal opens.
    candidates: Vec<(GroupId, String)>,
    /// What the user has typed so far: the name [`GroupJoinRow::Create`] would
    /// give a new group, and what the group rows are filtered by.
    input: String,
    /// Char-index position of the text cursor within `input` (0..=its char
    /// length); see [`Self::push_char`]/[`Self::move_cursor_left`] etc.
    cursor: usize,
    /// The rows currently offered, in display order — [`GroupJoinRow::Create`]
    /// first when the input names no existing group exactly, the groups whose
    /// name contains `input` (case-insensitive), then [`GroupJoinRow::Leave`]
    /// when it applies.
    filtered: Vec<GroupJoinRow>,
    /// Selected position within `filtered`.
    selected: usize,
    /// Whether this session is in a group at all. Decides whether leaving
    /// one is offered: a session that belongs to nothing has nothing to
    /// leave, and a row that would do nothing is worse than no row.
    grouped: bool,
}

/// One row of the group-join modal's list.
#[derive(Debug, Clone, Copy, PartialEq)]
enum GroupJoinRow {
    /// The group at this index in `candidates`.
    Group(usize),
    /// Make a new group named after the input and put the session in it.
    Create,
    /// Take the session out of its group without putting it in another.
    Leave,
}

/// A row of the group-join dialog as the renderer sees it: which kind it is, and
/// the text a group row or the create row stands for. What a row *says* is the
/// renderer's; what Enter does with it is [`GroupJoinTarget`]'s, decided by the
/// variant alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupJoinRowView<'a> {
    /// An existing group, by name.
    Group(&'a str),
    /// Create a group with this name, the input as typed.
    Create(&'a str),
    /// Leave the session's group; drawn as [`LEAVE_GROUP_LABEL`].
    Leave,
}

/// What the row that leaves a group is labelled. A real group could be named
/// this too; the two are still told apart, because a row's meaning comes
/// from which variant it is and never from the text drawn for it.
pub const LEAVE_GROUP_LABEL: &str = "(no group)";

/// What confirming the group-join modal would do.
#[derive(Debug)]
pub enum GroupJoinTarget {
    /// Join the highlighted existing group (id, name).
    Existing(GroupId, String),
    /// Create a new group with this name, then join it.
    New(String),
    /// Leave the group this session is in, joining no other.
    Leave,
}

impl GroupJoinState {
    fn new(session_id: String, candidates: Vec<(GroupId, String)>, grouped: bool) -> Self {
        let mut state = Self {
            session_id,
            candidates,
            input: String::new(),
            cursor: 0,
            filtered: Vec::new(),
            selected: 0,
            grouped,
        };
        state.refilter();
        state
    }

    fn refilter(&mut self) {
        let needle = self.input.to_lowercase();
        self.filtered = self
            .candidates
            .iter()
            .enumerate()
            .filter(|(_, (_, name))| needle.is_empty() || name.to_lowercase().contains(&needle))
            .map(|(i, _)| GroupJoinRow::Group(i))
            .collect();
        // Byte for byte, not folded like the filter: the store's names are
        // unique byte for byte (`groups.name`), so "Banto" is a new group
        // beside "banto".
        let exact = self
            .candidates
            .iter()
            .position(|(_, name)| *name == self.input);
        // Without it a name that is part of an existing one ("banto" beside
        // "banto-dev") could never be created: the filter keeps the longer
        // group on offer and Enter would join it. First, so that it is one Up
        // from wherever the highlight starts.
        if !self.input.is_empty() && exact.is_none() {
            self.filtered.insert(0, GroupJoinRow::Create);
        }
        // Offered only with the input empty, and last. Typing means the user
        // is naming a group — an existing one or a new one — and a row that
        // removed them from their group instead would be reachable by typing
        // a name that happens to match its label. Last, so the highlight below
        // is a group whenever there is one.
        if self.grouped && self.input.is_empty() {
            self.filtered.push(GroupJoinRow::Leave);
        }
        // The group the input spells out, else the first group, else — nothing
        // typed matches — the row that creates it, so Enter on a name nobody has
        // used creates it. A fragment still joins the first group it is part of;
        // creating is the one row up.
        self.selected = self
            .filtered
            .iter()
            .position(|row| matches!(row, GroupJoinRow::Group(i) if Some(*i) == exact))
            .or_else(|| {
                (self.filtered.iter()).position(|row| matches!(row, GroupJoinRow::Group(_)))
            })
            .or_else(|| (self.filtered.iter()).position(|row| matches!(row, GroupJoinRow::Create)))
            .unwrap_or(0);
    }

    fn push_char(&mut self, c: char) {
        insert_at_cursor(&mut self.input, self.cursor, c);
        self.cursor += 1;
        self.refilter();
    }

    /// Delete the character before the cursor and re-filter (no-op at the
    /// start of the input).
    fn backspace(&mut self) {
        if remove_before_cursor(&mut self.input, self.cursor) {
            self.cursor -= 1;
            self.refilter();
        }
    }

    /// Delete the character at the cursor and re-filter (no-op at the end of
    /// the input).
    fn delete_forward(&mut self) {
        if remove_at_cursor(&mut self.input, self.cursor) {
            self.refilter();
        }
    }

    fn move_cursor_left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    fn move_cursor_right(&mut self) {
        self.cursor = (self.cursor + 1).min(char_len(&self.input));
    }

    fn move_cursor_home(&mut self) {
        self.cursor = 0;
    }

    fn move_cursor_end(&mut self) {
        self.cursor = char_len(&self.input);
    }

    /// Char-index position of the text cursor within [`Self::input`].
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    fn move_selection(&mut self, delta: isize) {
        if self.filtered.is_empty() {
            return;
        }
        let max = self.filtered.len() - 1;
        let target = (self.selected as isize + delta).clamp(0, max as isize);
        self.selected = target as usize;
    }

    /// The session this modal is assigning to a group.
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// What the user has typed so far.
    pub fn input(&self) -> &str {
        &self.input
    }

    /// The rows on offer, in display order: the create row when the input is
    /// not the name of a group, the existing groups whose name contains the
    /// input, alphabetical, then the leave row when leaving is offered.
    pub fn rows(&self) -> Vec<GroupJoinRowView<'_>> {
        self.filtered
            .iter()
            .map(|row| match row {
                GroupJoinRow::Group(i) => GroupJoinRowView::Group(self.candidates[*i].1.as_str()),
                GroupJoinRow::Create => GroupJoinRowView::Create(&self.input),
                GroupJoinRow::Leave => GroupJoinRowView::Leave,
            })
            .collect()
    }

    /// Position within [`Self::rows`] that's highlighted, or `None` when there
    /// are no rows (nothing typed, no groups, nothing to leave).
    pub fn selected(&self) -> Option<usize> {
        (!self.filtered.is_empty()).then_some(self.selected)
    }

    /// What confirming right now would do: exactly what the highlighted row
    /// says. `None` when there is no row, which is when there is nothing to
    /// confirm.
    fn target(&self) -> Option<GroupJoinTarget> {
        Some(match self.filtered.get(self.selected)? {
            GroupJoinRow::Group(i) => {
                let (id, name) = &self.candidates[*i];
                GroupJoinTarget::Existing(*id, name.clone())
            }
            GroupJoinRow::Create => GroupJoinTarget::New(self.input.clone()),
            GroupJoinRow::Leave => GroupJoinTarget::Leave,
        })
    }
}

/// State for the group-rename sub-modal: reached by Ctrl+R from the `g`
/// dialog on a highlighted existing group (never `(no group)`, never a typed
/// name with no match — see [`App::open_group_rename_modal`]'s guard). A
/// single free-text buffer, no candidate list, so it can't reuse
/// [`GroupJoinState`] itself — its `push_char`/cursor methods mirror that
/// state's own rather than share it, since sharing would also drag along a
/// `filtered`/`candidates` list this has no use for.
pub struct GroupRenameState {
    group_id: GroupId,
    old_name: String,
    /// The new name typed so far — starts empty, never pre-filled with
    /// `old_name`: the prompt shows `old_name` as a label
    /// (`old_name -> <input>`), so pre-filling would make Backspace-to-clear
    /// the first thing anyone renaming a group has to do.
    input: String,
    cursor: usize,
}

impl GroupRenameState {
    fn new(group_id: GroupId, old_name: String) -> Self {
        Self {
            group_id,
            old_name,
            input: String::new(),
            cursor: 0,
        }
    }

    fn push_char(&mut self, c: char) {
        insert_at_cursor(&mut self.input, self.cursor, c);
        self.cursor += 1;
    }

    fn backspace(&mut self) {
        if remove_before_cursor(&mut self.input, self.cursor) {
            self.cursor -= 1;
        }
    }

    fn delete_forward(&mut self) {
        remove_at_cursor(&mut self.input, self.cursor);
    }

    fn move_cursor_left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    fn move_cursor_right(&mut self) {
        self.cursor = (self.cursor + 1).min(char_len(&self.input));
    }

    fn move_cursor_home(&mut self) {
        self.cursor = 0;
    }

    fn move_cursor_end(&mut self) {
        self.cursor = char_len(&self.input);
    }

    pub fn group_id(&self) -> GroupId {
        self.group_id
    }

    pub fn old_name(&self) -> &str {
        &self.old_name
    }

    pub fn input(&self) -> &str {
        &self.input
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }
}

/// The directories found on disk for one directory part of the typed path, kept
/// until the operator's input names a different directory.
struct DirListing {
    dir: PathBuf,
    /// Every subdirectory name, unfiltered and in disk order: narrowing to the
    /// last component is [`NewSessionState::rebuild_lists`]'s, so typing on within
    /// a component asks the disk for nothing.
    names: Vec<String>,
}

/// The products the new-session modal offers, in the order its agent key cycles
/// through them, the first being the one it starts on without `default_agent`: those the `agents` setting
/// names and whose sessions this operating system can list (`agy_listable`, which
/// the shell decides). A product the operator turned off has no rows in the list,
/// and a pane the list could never show again is a tile nobody can find; neither
/// is offered. Never empty: when nothing is left (`agents = "agy"` where agy is
/// not listed), the two that every platform lists are offered, since a dialog with
/// nothing to start would be a key that does nothing.
pub(crate) fn new_session_agents(
    enabled: &BTreeSet<AgentKind>,
    agy_listable: bool,
) -> Vec<AgentKind> {
    let listed = |agent: AgentKind| agent != AgentKind::Agy || agy_listable;
    let offered: Vec<AgentKind> = [AgentKind::ClaudeCode, AgentKind::Codex, AgentKind::Agy]
        .into_iter()
        .filter(|agent| enabled.contains(agent) && listed(*agent))
        .collect();
    if offered.is_empty() {
        vec![AgentKind::ClaudeCode, AgentKind::Codex]
    } else {
        offered
    }
}

/// The products the Worker picker offers, in cycling order: those that can be a
/// Worker ([`AgentKind::for_role`]), not every product that can be opened alone.
fn worker_picker_agents(agy_support: AgySupport) -> Vec<AgentKind> {
    AgentKind::for_role(BrigadeRole::Worker)
        .filter(|agent| *agent != AgentKind::Agy || agy_support.worker)
        .collect()
}

/// The choice after `current` in `choices`, wrapping; the first when `current`
/// is not among them.
fn next_choice(choices: &[AgentKind], current: AgentKind) -> AgentKind {
    let next = choices
        .iter()
        .position(|&choice| choice == current)
        .map_or(0, |at| (at + 1) % choices.len());
    choices[next]
}

/// State for the new-session modal: a free-text cwd input, the directories Tab
/// found on disk for it, and a substring-filtered list of previously seen cwds
/// (extracted from the loaded sessions) to pick from instead of typing a full
/// path.
pub struct NewSessionState {
    /// Every distinct cwd seen across the loaded sessions, most-recent-use
    /// first — captured once when the modal opens rather than re-derived on
    /// every keystroke (`base_rows` is already mtime-descending, so keeping
    /// the first occurrence of each cwd preserves that order).
    candidates: Vec<String>,
    /// What the user has typed so far. A `~` stays as typed; what it means is
    /// [`Self::resolve`]'s.
    input: String,
    /// Char-index position of the text cursor within `input` (0..=its char
    /// length); see [`Self::push_char`]/[`Self::move_cursor_left`] etc.
    cursor: usize,
    /// Indices into `candidates` whose text contains the resolved `input`
    /// (case-insensitive), in the same recency order as `candidates` —
    /// filtering narrows the list, it doesn't re-rank it.
    filtered: Vec<usize>,
    /// The disk's answer for the directory part of `input`, if Tab asked and
    /// that part has not changed since.
    listing: Option<DirListing>,
    /// The directory a `Cmd::ListNewSessionDirs` is out for, so that an answer
    /// nobody asked for is not taken.
    listing_asked: Option<PathBuf>,
    /// The listing's names that begin with the last component, each written with
    /// the directory part as typed: what is shown above the remembered cwds.
    matches: Vec<String>,
    /// The highlighted row of the matches followed by the filtered candidates, or
    /// none: Enter then launches what was typed.
    selected: Option<usize>,
    /// Inline validation error from the last confirm attempt (e.g. the typed
    /// path doesn't exist), cleared as soon as the input changes again.
    error: Option<String>,
    /// Set while a `Cmd::CheckNewSessionCwd` round trip is in flight for
    /// this modal (Enter sent it, `Event::NewSessionCwdChecked` hasn't
    /// answered yet) — see `engine::confirm_new_session_modal`'s doc. Gates
    /// a second Enter from firing a second round trip before the first
    /// answers.
    checking: bool,
    /// Which agent product confirming would launch. It opens on `default_agent`
    /// when that is one of [`Self::choices`], else on the first of them, and is
    /// toggled by [`Self::toggle_agent`].
    agent: AgentKind,
    /// The products [`Self::toggle_agent`] cycles through ([`new_session_agents`]),
    /// fixed when the dialog opens.
    choices: Vec<AgentKind>,
    /// The home directory a leading `~` stands for; `None` when none is known.
    home: Option<PathBuf>,
    rules: PathRules,
}

impl NewSessionState {
    fn new(
        rows: &[SessionRow],
        home: Option<PathBuf>,
        rules: PathRules,
        choices: Vec<AgentKind>,
        preferred: Option<AgentKind>,
    ) -> Self {
        let mut state = Self {
            candidates: unique_cwds(rows),
            input: String::new(),
            cursor: 0,
            filtered: Vec::new(),
            listing: None,
            listing_asked: None,
            matches: Vec::new(),
            selected: None,
            error: None,
            checking: false,
            agent: preferred
                .filter(|agent| choices.contains(agent))
                .unwrap_or(choices[0]),
            choices,
            home,
            rules,
        };
        state.refilter();
        state
    }

    /// What `text` names as a directory: `~` read as the home, separators
    /// normalised. The one value the launch, its check, the stale-answer guard,
    /// the pane title and the filter's needle all use.
    fn resolve(&self, text: &str) -> PathBuf {
        path_completion::resolve(text, self.home.as_deref(), self.rules)
    }

    fn path_like(&self) -> bool {
        path_completion::is_path_like(&self.input, self.rules)
    }

    /// The directory Tab would list for the current input: its parent, resolved.
    fn current_dir(&self) -> Option<PathBuf> {
        let (typed_dir, _) = path_completion::split_input(&self.input, self.rules);
        path_completion::listing_dir(&typed_dir, self.home.as_deref(), self.rules)
    }

    /// Re-derive the two lists from `input`, leaving the highlight and the error
    /// alone. A listing is kept only while the input still names its directory.
    fn rebuild_lists(&mut self) {
        let dir = self.current_dir();
        if self
            .listing
            .as_ref()
            .is_some_and(|listing| Some(&listing.dir) != dir.as_ref())
        {
            self.listing = None;
        }
        let (typed_dir, fragment) = path_completion::split_input(&self.input, self.rules);
        self.matches = match &self.listing {
            Some(listing) => path_completion::narrow(&listing.names, fragment)
                .into_iter()
                .map(|name| format!("{typed_dir}{name}"))
                .collect(),
            None => Vec::new(),
        };
        let needle = self.resolve(&self.input).to_string_lossy().to_lowercase();
        self.filtered = self
            .candidates
            .iter()
            .enumerate()
            .filter(|(_, candidate)| {
                needle.is_empty() || candidate.to_lowercase().contains(&needle)
            })
            .map(|(i, _)| i)
            .collect();
    }

    /// After the input was edited: a word highlights the first remembered cwd, as
    /// it always did, and a path highlights nothing, so that Enter launches the
    /// path that was typed rather than a row it happens to be a substring of. Rows
    /// that Tab brought up are not highlighted either: the operator is walking the
    /// disk, and Enter should mean the place they have typed.
    fn refilter(&mut self) {
        self.rebuild_lists();
        self.selected = (!self.path_like() && self.matches.is_empty() && !self.filtered.is_empty())
            .then_some(0);
        self.error = None;
    }

    fn row_count(&self) -> usize {
        self.matches.len() + self.filtered.len()
    }

    /// The text of row `i` of the matches followed by the filtered candidates.
    fn row(&self, i: usize) -> Option<&str> {
        match self.matches.get(i) {
            Some(typed) => Some(typed),
            None => self
                .filtered
                .get(i - self.matches.len())
                .map(|&c| self.candidates[c].as_str()),
        }
    }

    /// Down enters the list from no highlight and stops at the last row; Up from
    /// the first row leaves it again.
    fn move_selection(&mut self, delta: isize) {
        let rows = self.row_count();
        if rows == 0 {
            return;
        }
        self.selected = match (self.selected, delta.signum()) {
            (None, 1) => Some(0),
            (None, _) => None,
            (Some(0), -1) => None,
            (Some(i), d) => Some((i as isize + d).clamp(0, rows as isize - 1) as usize),
        };
    }

    /// Tab. With a row highlighted, fill that row in as a directory (a trailing
    /// separator, in the style already typed) and let the lists follow the new
    /// text: the input is then a path, so nothing is highlighted, which is also
    /// what keeps the highlight from jumping to whichever row would come first
    /// for the new text. Enter launches the same directory the row named, and
    /// another Tab lists what is in it. With none highlighted, complete the typed
    /// path from disk: from the listing already held if it is for this directory,
    /// else by returning the directory the caller must list, to be answered by
    /// [`Self::listed`].
    fn tab(&mut self) -> Option<PathBuf> {
        if let Some(text) = self.selected.and_then(|i| self.row(i)).map(str::to_string) {
            // The style the operator typed; a word has none yet, so the row's own.
            let typed_a_separator = self.input.chars().any(|c| self.rules.is_separator(c));
            let style = if typed_a_separator {
                &self.input
            } else {
                &text
            };
            let separator = path_completion::separator_for(style, self.rules);
            self.input = path_completion::with_trailing_separator(&text, separator, self.rules);
            self.cursor = char_len(&self.input);
            self.rebuild_lists();
            self.selected = None;
            self.error = None;
            return None;
        }
        // Without a home `~` is just a name, not a directory to enter: listing it
        // would show a relative folder called `~` that the operator never meant.
        if self.input == "~" && self.home.is_none() {
            return None;
        }
        let dir = self.current_dir()?;
        if self.listing.as_ref().is_some_and(|l| l.dir == dir) {
            self.fill_from_listing();
            return None;
        }
        self.listing_asked = Some(dir.clone());
        Some(dir)
    }

    /// The answer to the listing [`Self::tab`] asked for. Dropped unless `dir` is
    /// the directory that was asked for and is still the input's own: the
    /// operator may have typed on while the disk answered, and what matters is the
    /// directory part, not whether the last component is the one they pressed Tab
    /// on.
    fn listed(&mut self, dir: &Path, names: Vec<String>) {
        if self.listing_asked.as_deref() != Some(dir) {
            return;
        }
        self.listing_asked = None;
        if self.current_dir().as_deref() != Some(dir) {
            return;
        }
        self.listing = Some(DirListing {
            dir: dir.to_path_buf(),
            names,
        });
        self.fill_from_listing();
    }

    fn fill_from_listing(&mut self) {
        let (typed_dir, fragment) = path_completion::split_input(&self.input, self.rules);
        let narrowed = match &self.listing {
            Some(listing) => path_completion::narrow(&listing.names, fragment),
            None => return,
        };
        let separator = path_completion::separator_for(&typed_dir, self.rules);
        // `typed_dir` is the input up to the last component, except for a lone
        // `~`, which gains its separator here: that is what enters the home.
        let completed = path_completion::tab_completion(fragment, &narrowed, separator);
        let filled = format!("{typed_dir}{}", completed.as_deref().unwrap_or(fragment));
        if filled != self.input {
            self.input = filled;
            self.cursor = char_len(&self.input);
        }
        self.rebuild_lists();
        // Not `refilter`: a word typed over no remembered cwd and then completed
        // from disk would otherwise light up row 0, and Enter would launch it
        // instead of the directory just completed.
        self.selected = None;
        self.error = None;
    }

    fn push_char(&mut self, c: char) {
        insert_at_cursor(&mut self.input, self.cursor, c);
        self.cursor += 1;
        self.refilter();
    }

    // Same as GroupJoinState::backspace/delete_forward.
    fn backspace(&mut self) {
        if remove_before_cursor(&mut self.input, self.cursor) {
            self.cursor -= 1;
            self.refilter();
        }
    }

    fn delete_forward(&mut self) {
        if remove_at_cursor(&mut self.input, self.cursor) {
            self.refilter();
        }
    }

    fn move_cursor_left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    fn move_cursor_right(&mut self) {
        self.cursor = (self.cursor + 1).min(char_len(&self.input));
    }

    fn move_cursor_home(&mut self) {
        self.cursor = 0;
    }

    fn move_cursor_end(&mut self) {
        self.cursor = char_len(&self.input);
    }

    // Same as GroupJoinState::cursor.
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// The cwd typed so far.
    pub fn input(&self) -> &str {
        &self.input
    }

    /// The rows to show: the directories Tab found for the last component, in the
    /// spelling typed, then the remembered cwds that contain the input,
    /// most-recent-use first.
    pub fn candidates(&self) -> Vec<&str> {
        self.matches
            .iter()
            .map(String::as_str)
            .chain(self.filtered.iter().map(|&i| self.candidates[i].as_str()))
            .collect()
    }

    /// Position within [`Self::candidates`] that's highlighted, or `None` when
    /// nothing is: Enter then launches the typed path.
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// The inline validation error from the last confirm attempt, if any.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Which agent product confirming would launch.
    pub fn agent(&self) -> AgentKind {
        self.agent
    }

    fn toggle_agent(&mut self) {
        self.agent = next_choice(&self.choices, self.agent);
    }

    /// The cwd that would be launched if confirmed right now: the highlighted
    /// row if there is one, otherwise the typed input (`None` if that's empty
    /// too — nothing to launch). A row Tab brought up is spelled as typed, so it
    /// is resolved like the input; a remembered cwd is an absolute path already
    /// and is launched as it was recorded.
    fn target(&self) -> Option<PathBuf> {
        if let Some(i) = self.selected {
            if let Some(typed) = self.matches.get(i) {
                return Some(self.resolve(typed));
            }
            if let Some(&c) = self.filtered.get(i - self.matches.len()) {
                return Some(PathBuf::from(&self.candidates[c]));
            }
        }
        (!self.input.is_empty()).then(|| self.resolve(&self.input))
    }
}

/// Which operation a Worker picker belongs to. The two used to be the same
/// dialog, byte for byte, and the one that forms a brigade was taken for the
/// one that adds a Worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerPickerFor {
    /// `B` on a session that is not yet a Director: a brigade is about to be
    /// formed, with this many Workers (the `workers` setting).
    FormBrigade,
    /// `b` in a staged brigade: one more Worker is about to be added.
    AddWorker,
}

/// The configured model and effort for each product — what the picker opens
/// with for whichever agent it shows, and what toggling the agent puts back.
/// A configuration value if the file sets one, else banto's built-in
/// (`BrigadeConfig`'s own doc).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerDefaults {
    pub claude_model: String,
    pub claude_effort: String,
    pub codex_model: String,
    pub codex_effort: String,
    pub agy_model: String,
    pub agy_effort: String,
}

impl WorkerDefaults {
    pub fn of(brigade: &crate::config::BrigadeConfig) -> Self {
        // Through the accessors, so a padded or blank value opens the picker as
        // it will be launched: trimmed, or empty.
        let text = |value: Option<&str>| value.unwrap_or("").to_string();
        Self {
            claude_model: text(brigade.worker_model_for(AgentKind::ClaudeCode)),
            claude_effort: text(brigade.worker_effort_for(AgentKind::ClaudeCode)),
            codex_model: text(brigade.worker_model_for(AgentKind::Codex)),
            codex_effort: text(brigade.worker_effort_for(AgentKind::Codex)),
            agy_model: text(brigade.worker_model_for(AgentKind::Agy)),
            agy_effort: text(brigade.worker_effort_for(AgentKind::Agy)),
        }
    }

    fn model_for(&self, agent: AgentKind) -> &str {
        match agent {
            AgentKind::ClaudeCode => &self.claude_model,
            AgentKind::Codex => &self.codex_model,
            AgentKind::Agy => &self.agy_model,
        }
    }

    fn effort_for(&self, agent: AgentKind) -> &str {
        match agent {
            AgentKind::ClaudeCode => &self.claude_effort,
            AgentKind::Codex => &self.codex_effort,
            AgentKind::Agy => &self.agy_effort,
        }
    }
}

/// Which of the picker's two text fields has the cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerPickerField {
    Model,
    Effort,
}

/// State for [`Modal::WorkerAgentPicker`]: an [`AgentKind`] toggle (same
/// binding and vocabulary as [`NewSessionState::agent`]) plus two free-text
/// fields, the model and the reasoning effort, for whichever product is
/// currently selected.
///
/// Unlike [`NewSessionState`], there's no candidate list to pick from — a
/// model name isn't drawn from a set of previously seen values the way a
/// cwd is — so there are only the two text fields, always in scope (no
/// [`Modal::ConfirmArchive`]-style "no text input" case to gate on). The
/// Codex model is shown as typed, a family word such as `terra`: it is
/// resolved to a slug only when the session is created, so what the operator
/// sees is what they wrote.
pub struct WorkerAgentPickerState {
    purpose: WorkerPickerFor,
    agent: AgentKind,
    model_input: String,
    effort_input: String,
    field: WorkerPickerField,
    /// Char-index position of the text cursor within the active field
    /// (0..=its char length); see [`Self::push_char`]/[`Self::move_cursor_left`]
    /// etc. — same convention as every other modal's text field.
    cursor: usize,
    /// This brigade's configured defaults, captured once at construction so
    /// [`Self::toggle_agent`] can refill the fields without needing the
    /// config again.
    defaults: WorkerDefaults,
    agy_support: AgySupport,
}

impl WorkerAgentPickerState {
    fn new(
        purpose: WorkerPickerFor,
        agent: AgentKind,
        defaults: WorkerDefaults,
        agy_support: AgySupport,
    ) -> Self {
        let model_input = defaults.model_for(agent).to_string();
        let effort_input = defaults.effort_for(agent).to_string();
        let cursor = char_len(&model_input);
        Self {
            purpose,
            agent,
            model_input,
            effort_input,
            field: WorkerPickerField::Model,
            cursor,
            defaults,
            agy_support,
        }
    }

    /// Which operation confirming would carry out.
    pub fn purpose(&self) -> WorkerPickerFor {
        self.purpose
    }

    /// Which product confirming would spawn every fresh Worker as.
    pub fn agent(&self) -> AgentKind {
        self.agent
    }

    /// The model confirming would create the Workers with (empty means "pass
    /// no model flag at all", the same escape hatch `worker_model` has under
    /// `[brigade.claude]` and `[brigade.codex]` in config.toml).
    pub fn model_input(&self) -> &str {
        &self.model_input
    }

    /// The reasoning effort confirming would create the Workers with (empty
    /// means "pass no effort flag at all").
    pub fn effort_input(&self) -> &str {
        &self.effort_input
    }

    pub fn field(&self) -> WorkerPickerField {
        self.field
    }

    /// Cursor position within the active field.
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    fn active(&mut self) -> &mut String {
        match self.field {
            WorkerPickerField::Model => &mut self.model_input,
            WorkerPickerField::Effort => &mut self.effort_input,
        }
    }

    fn active_len(&self) -> usize {
        match self.field {
            WorkerPickerField::Model => char_len(&self.model_input),
            WorkerPickerField::Effort => char_len(&self.effort_input),
        }
    }

    /// Move to the other field, the cursor going to the end of its text.
    fn switch_field(&mut self) {
        self.field = match self.field {
            WorkerPickerField::Model => WorkerPickerField::Effort,
            WorkerPickerField::Effort => WorkerPickerField::Model,
        };
        self.cursor = self.active_len();
    }

    /// Switch product and refill *both* fields from *that* product's own
    /// defaults, discarding whatever was typed for the one just left: Claude
    /// and Codex share no model namespace and no effort vocabulary, so
    /// carrying an edit across the toggle would show a stale, wrong-shaped
    /// string for the newly selected product rather than a clean default to
    /// start editing from again. The field with the cursor stays the same.
    fn toggle_agent(&mut self) {
        self.agent = next_choice(&worker_picker_agents(self.agy_support), self.agent);
        self.model_input = self.defaults.model_for(self.agent).to_string();
        self.effort_input = self.defaults.effort_for(self.agent).to_string();
        self.cursor = self.active_len();
    }

    fn push_char(&mut self, c: char) {
        let cursor = self.cursor;
        insert_at_cursor(self.active(), cursor, c);
        self.cursor += 1;
    }

    // Same as GroupJoinState::backspace/delete_forward, minus the refilter
    // (nothing to filter here).
    fn backspace(&mut self) {
        let cursor = self.cursor;
        if remove_before_cursor(self.active(), cursor) {
            self.cursor -= 1;
        }
    }

    fn delete_forward(&mut self) {
        let cursor = self.cursor;
        remove_at_cursor(self.active(), cursor);
    }

    fn move_cursor_left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    fn move_cursor_right(&mut self) {
        self.cursor = (self.cursor + 1).min(self.active_len());
    }

    fn move_cursor_home(&mut self) {
        self.cursor = 0;
    }

    fn move_cursor_end(&mut self) {
        self.cursor = self.active_len();
    }
}

/// Distinct cwd strings across `rows`, most-recently-used first (rows are
/// already mtime-descending, so keeping the first occurrence of each
/// preserves that order). Rows with no known cwd are skipped.
fn unique_cwds(rows: &[SessionRow]) -> Vec<String> {
    let mut seen = HashSet::new();
    rows.iter()
        .filter_map(|row| row.cwd.as_ref())
        .map(|cwd| cwd.display().to_string())
        .filter(|cwd| seen.insert(cwd.clone()))
        .collect()
}

/// The whole TUI state: the full session list plus the live query, filter
/// result, selection and scroll position.
pub struct App {
    /// All sessions exactly as last loaded/replaced, in the provider's
    /// original order (mtime-descending). Never reordered in place — `rows`
    /// is re-derived from this (plus `pinned`) on every `resort_rows` call,
    /// so a pin followed by an unpin restores this exact order instead of
    /// leaving the session at whatever position it had while pinned.
    base_rows: Vec<SessionRow>,
    /// `base_rows` sorted pinned-first (each group keeping `base_rows`'s
    /// relative order); what `haystacks`/`filtered`/rendering index into.
    rows: Vec<SessionRow>,
    /// Search haystacks, parallel to `rows` (`title + " " + cwd`).
    haystacks: Vec<String>,
    /// Ids of pinned sessions. A cache for sorting/display only — the store
    /// is the durable source of truth; see [`Self::toggle_pin`].
    pinned: HashSet<String>,
    /// Loaded session ids whose current Activity is Waiting. Rebuilt with the
    /// row cache, so the emporium can classify a staged key in O(1) even when
    /// that member is hidden from the list.
    waiting_rows: HashSet<String>,
    /// Activities the emporium knows better than the session files do: what a
    /// hosted program has told banto about itself (see
    /// [`Self::set_reported_activity`]). Laid over `base_rows`' own activity
    /// whenever `rows` is rebuilt, so a reload of the list cannot lose it.
    reported_activity: HashMap<String, Activity>,
    /// The ids of the sessions this banto hosts a pane for ([`Self::set_hosted_ids`]):
    /// a row among them that says it has no live process is shown as live.
    hosted_ids: HashSet<String>,
    /// The Director rows whose brigade has an open request
    /// ([`Self::set_request_rows`]), by id.
    request_rows: HashSet<String>,
    /// Directors whose brigade wants the operator ([`Self::set_brigade_marks`]):
    /// shown as Waiting on their rows and counted, nothing else.
    brigade_marks: HashSet<String>,
    /// Which of the ids in `reported_activity` are Waiting for a dialog.
    reported_dialogs: HashSet<String>,
    /// Ids of the rows that are Waiting only because a dialog is open
    /// ([`SessionRow::dialog_open`]), after what hosted panes reported is laid
    /// over: such a row is displayed as Waiting like any other but is not one the
    /// bell is rung for.
    dialog_rows: HashSet<String>,
    /// Where each id sits in `rows`, rebuilt with it, so [`Self::row_for_id`]
    /// costs a lookup: every staged tile asks for its row on every frame.
    row_index: HashMap<String, usize>,
    /// Claude session ids of brigade Workers and Goinkyos (while still a
    /// member of one — a dismissed Goinkyo's row is gone, its session archived
    /// instead: see `Store::brigade_hidden_session_ids`'s own doc),
    /// hidden from `filtered` (see [`Self::compute_filtered`]) — both are
    /// banto's own implementation detail, not a session the user picks
    /// directly; the Director is deliberately not in this set, since that
    /// pane *is* the operator's own session. A cache loaded from the store
    /// at startup and on every reload (see [`Self::with_hidden_member_ids`]/
    /// [`Self::set_hidden_member_ids`]); never used to pre-filter `base_rows`
    /// itself, so `row_for_id` can still resolve a hidden member's row when
    /// staging its brigade.
    hidden: HashSet<String>,
    /// Claude session ids of brigade Directors, for the list/summary marker
    /// (mirrors `pinned`'s cache-only role); see
    /// [`Self::with_directors`]/[`Self::set_directors`].
    directors: HashSet<String>,
    /// `Config.agents`, resolved — display-only here, not a name-doubling
    /// coincidence with [`Self::reveal`]: that one hides/reveals
    /// already-loaded *rows* (agent-run and archived ones), this one only
    /// explains why [`Self::rows`] can be short to begin with — the actual
    /// filtering happened before discovery ever produced a row (see
    /// `crate::config::resolve_agents`'s doc). Never affects `filtered`.
    /// Defaults to every product ([`AgentKind::ALL`]) so a caller that never
    /// calls [`Self::with_enabled_agents`] (most tests) behaves as
    /// unrestricted, matching `Config.agents`'s own empty-string default.
    enabled_agents: BTreeSet<AgentKind>,
    /// Whether this operating system can list agy's sessions, which the new-session
    /// dialog needs before it offers agy ([`new_session_agents`]). A startup fact
    /// like `enabled_agents`; `false` until [`Self::with_agy_listable`].
    agy_listable: bool,
    /// The `default_agent` setting. A startup fact like `enabled_agents`.
    default_agent: Option<AgentKind>,
    /// Which Brigade roles this machine can start agy in. A startup fact like
    /// `agy_listable`; none until [`Self::with_agy_support`].
    agy_support: AgySupport,
    /// The operator's home directory, for the `~` of the new-session dialog's
    /// path. A startup fact like `enabled_agents`, and like it not part of the
    /// event stream (`crate::replay`): `None` until [`Self::with_home`].
    home: Option<PathBuf>,
    /// How much of the list `filtered` includes (see [`Reveal`]). Ordinary
    /// sessions only by default: a human browsing their own sessions doesn't
    /// usually want every spawned-agent session, or what they archived,
    /// cluttering the list.
    reveal: Reveal,
    /// Every known group, alphabetical by name — a cache for sorting/display
    /// only, the store is the durable source of truth; see [`Self::with_groups`].
    groups: Vec<(GroupId, String)>,
    /// Session id -> group id, for sessions that belong to one. A cache
    /// mirroring `groups`; see [`Self::with_groups`].
    session_group: HashMap<String, GroupId>,
    /// Whether the list is shown grouped into sections (Pinned, then each
    /// group by name, then Ungrouped) — default on, toggled by Tab. Only
    /// takes effect with an empty query; an active search always stays flat
    /// ranked regardless of this flag (see [`Self::compute_filtered`]).
    grouped_view: bool,
    /// A modal dialog currently overlaying the list, if any; see [`Modal`].
    modal: Option<Modal>,
    /// The open search box. The query lives only here, so the list cannot be
    /// filtered by one that no box shows.
    search: Option<SearchBox>,
    /// Indices into `rows` that match the query, in display order.
    filtered: Vec<usize>,
    /// Session ids of the Waiting rows that pass [`is_listed`], whatever the
    /// query: the bell rings when this set grows, so one that followed the
    /// query would ring a standing wait again when a search ends. Cached so an
    /// embedded PTY-output update can ask its count/membership without
    /// re-scanning a potentially large list.
    listed_waiting: HashSet<String>,
    /// Monotonically changes whenever `listed_waiting` is rebuilt. The
    /// emporium uses this to avoid copying the cached set on every PTY chunk;
    /// only a real list change needs that O(n) work.
    listed_waiting_generation: u64,
    /// Selected position within `filtered`.
    selected: usize,
    /// First visible position within [`Self::display_sequence`] (scroll
    /// offset) — a display-line index, not a `filtered` index: in grouped
    /// view, section headers occupy lines of their own, so the two spaces
    /// diverge whenever any header is above the current scroll position.
    offset: usize,
    /// Number of physical lines currently visible.
    viewport_height: usize,
    /// The press a second press may pair with (session id + time). Keyed by id,
    /// not by position: the list is rebuilt under the pointer all the time (a
    /// reload, an activity overlay), and a position-keyed pairing was wiped by
    /// every rebuild — on WSL 24 of 37 double-clicks, presses 131-192ms apart,
    /// never activated. Only the clock, a completed pair, and a press that
    /// resolves to another session end it; a rebuild does not.
    last_click: Option<(String, Instant)>,
    /// Set once the user asks to quit.
    should_quit: bool,
}

/// One session row as rendered in the viewport (see [`ListLine`]).
pub struct VisibleRow<'a> {
    pub row: &'a SessionRow,
    pub pinned: bool,
    pub director: bool,
    /// The row's brigade wants the operator ([`App::set_brigade_marks`]): the dot
    /// reads Waiting whatever the session's own state is.
    pub brigade_mark: bool,
    /// The Director's brigade has an open request
    /// ([`App::set_request_rows`]): the fixed tag is drawn on line two in place of
    /// the cwd.
    pub request: bool,
}

/// One item in the rendered list, in display order: either a real session
/// row, or (grouped view only) a section header — its own item, not bundled
/// into the row after it, so it occupies exactly one slot in the same index
/// space [`App::click`]/[`App::scroll`]/[`App::ensure_visible`] use. That's
/// what lets a click below a header land on the right row and keeps "how
/// many rows fit in the viewport" accurate even when headers are present —
/// seeded in the previous pass, headers were bundled into the following
/// row's item instead, which under-counted physical rows and misaligned
/// every click below a header. A header is always exactly one physical
/// line; a row is [`ROW_LINES`] — see [`App::line_weight`] for how the index
/// space above converts between item position and physical line. See
/// [`App::display_sequence`].
pub enum ListLine<'a> {
    /// `count` is how many rows fall under this section under the current
    /// filter — varies as the filter changes, so a consumer comparing
    /// header identity (not just displaying it) must compare `name` only.
    Header {
        name: String,
        count: usize,
    },
    Row(VisibleRow<'a>),
}

/// A line in the full grouped-view display sequence (every matching row
/// plus its headers, not just the current viewport window) — the index
/// space [`App::click`]/[`App::scroll`]/[`App::ensure_visible`] all convert
/// through, via [`App::display_sequence`]. `Row` holds a position *within
/// `filtered`* (not a row index directly), so translating a display line
/// back to a session is always `self.rows[self.filtered[k]]`.
enum DisplayLine {
    Header { name: String, count: usize },
    Row(usize),
}

impl App {
    /// Build the state from a session list (already sorted newest-first).
    /// No sessions are pinned initially; see [`Self::with_pinned`].
    pub fn new(rows: Vec<SessionRow>) -> Self {
        let mut app = Self {
            base_rows: rows,
            rows: Vec::new(),
            haystacks: Vec::new(),
            pinned: HashSet::new(),
            waiting_rows: HashSet::new(),
            reported_activity: HashMap::new(),
            hosted_ids: HashSet::new(),
            request_rows: HashSet::new(),
            brigade_marks: HashSet::new(),
            reported_dialogs: HashSet::new(),
            row_index: HashMap::new(),
            dialog_rows: HashSet::new(),
            hidden: HashSet::new(),
            directors: HashSet::new(),
            enabled_agents: AgentKind::ALL.into_iter().collect(),
            agy_listable: false,
            default_agent: None,
            agy_support: AgySupport::none(),
            home: None,
            reveal: Reveal::Ordinary,
            groups: Vec::new(),
            session_group: HashMap::new(),
            grouped_view: true,
            modal: None,
            search: None,
            filtered: Vec::new(),
            listed_waiting: HashSet::new(),
            listed_waiting_generation: 0,
            selected: 0,
            offset: 0,
            viewport_height: 0,
            last_click: None,
            should_quit: false,
        };
        app.resort_rows();
        app.rebuild_filtered();
        app
    }

    // --- search -----------------------------------------------------------

    /// Whether the search box is open.
    pub fn is_searching(&self) -> bool {
        self.search.is_some()
    }

    /// Open an empty search box (`/`). Nothing is filtered until something is
    /// typed. No-op with a box open.
    pub fn enter_search(&mut self) {
        if self.search.is_none() {
            self.search = Some(SearchBox {
                query: String::new(),
                cursor: 0,
                origin: self.selected_row().map(|row| row.id.clone()),
            });
        }
    }

    /// End the search: the whole list again, with the selection on the hit that
    /// was selected, or, with no hit, on the row that was selected when the box
    /// was opened. No-op with no box open.
    pub fn exit_search(&mut self) {
        let Some(search) = self.search.take() else {
            return;
        };
        let keep = self.selected_row().map(|row| row.id.clone());
        self.refilter_keeping_selected(keep.or(search.origin));
    }

    // --- modal ------------------------------------------------------------

    /// The currently open modal, if any.
    pub fn modal(&self) -> Option<&Modal> {
        self.modal.as_ref()
    }

    /// Whether typed characters are currently being accepted as text:
    /// the search box, or a modal with a text field ([`Modal::NewSession`]/
    /// [`Modal::GroupJoin`]/[`Modal::WorkerAgentPicker`]). `false` for a
    /// confirm-only modal (`ConfirmArchive`/`ConfirmDisband`/`ConfirmKill`/
    /// `ConfirmCloseBrigade`)
    /// — those ignore [`Self::push_char`]/[`Self::modal_push_char`]
    /// entirely. Named for its one consumer so far, the emporium's paste
    /// accumulator (`paste_accum::is_in_scope`, see its doc for why a
    /// confirm-only modal's y/n/Enter keys must stay out of scope), which
    /// widens paste synthesis to exactly this set of contexts on top of a
    /// focused pane, without teaching the shell about modal variants.
    pub fn accepts_text_input(&self) -> bool {
        if self.search.is_some() {
            return true;
        }
        matches!(
            self.modal,
            Some(Modal::NewSession(_))
                | Some(Modal::GroupJoin(_))
                | Some(Modal::GroupRename(_))
                | Some(Modal::WorkerAgentPicker(_))
        )
    }

    /// Open the new-session modal, seeding its candidate list from every
    /// distinct cwd across all loaded sessions.
    pub fn open_new_session_modal(&mut self) {
        self.modal = Some(Modal::NewSession(NewSessionState::new(
            &self.base_rows,
            self.home.clone(),
            PathRules::NATIVE,
            new_session_agents(&self.enabled_agents, self.agy_listable),
            self.default_agent,
        )));
    }

    /// Open the `d` archive confirm modal for the selected session (no-op
    /// when nothing is selected; bound to `d` on the list).
    pub fn open_confirm_archive_modal(&mut self) {
        if let Some(row) = self.selected_row() {
            self.modal = Some(Modal::ConfirmArchive {
                session_id: row.id.clone(),
                title: row.sentence_name(),
            });
        }
    }

    /// Open the `g` group-join modal for the selected session, seeding its
    /// candidate list from every known group (no-op when nothing is
    /// selected; bound to `g` on the list).
    pub fn open_group_join_modal(&mut self) {
        if let Some(row) = self.selected_row() {
            let grouped = self.session_group.contains_key(&row.id);
            self.modal = Some(Modal::GroupJoin(GroupJoinState::new(
                row.id.clone(),
                self.groups.clone(),
                grouped,
            )));
        }
    }

    /// Open the group-rename sub-modal (Ctrl+R from the `g` dialog). No-op
    /// unless `Modal::GroupJoin` is open with an existing group highlighted
    /// — `(no group)` and a typed name with no match both resolve to
    /// something other than `GroupJoinTarget::Existing` and so leave this
    /// untouched, same guard `open_confirm_group_delete_modal` uses.
    pub fn open_group_rename_modal(&mut self) {
        if let Some(GroupJoinTarget::Existing(group_id, name)) = self.modal_group_join_target() {
            self.modal = Some(Modal::GroupRename(GroupRenameState::new(group_id, name)));
        }
    }

    /// Open the group delete-confirm sub-modal (Ctrl+X from the `g`
    /// dialog). Same guard as [`Self::open_group_rename_modal`].
    pub fn open_confirm_group_delete_modal(&mut self) {
        if let Some(GroupJoinTarget::Existing(group_id, name)) = self.modal_group_join_target() {
            self.modal = Some(Modal::ConfirmGroupDelete { group_id, name });
        }
    }

    /// Close whatever modal is open (no-op if none); bound to Esc while a
    /// modal is open.
    pub fn close_modal(&mut self) {
        self.modal = None;
    }

    /// Insert a character at the open modal's text-input cursor and
    /// re-filter its candidates. No-op when no modal is open, or it has no
    /// text input (e.g. the archive confirm dialog).
    pub fn modal_push_char(&mut self, c: char) {
        if c.is_control() {
            return;
        }
        match &mut self.modal {
            Some(Modal::NewSession(state)) => state.push_char(c),
            Some(Modal::GroupJoin(state)) => state.push_char(c),
            Some(Modal::GroupRename(state)) => state.push_char(c),
            Some(Modal::WorkerAgentPicker(state)) => state.push_char(c),
            Some(Modal::ConfirmArchive { .. })
            | Some(Modal::ConfirmGroupDelete { .. })
            | Some(Modal::ConfirmDisband { .. })
            | Some(Modal::ConfirmCloseBrigade { .. })
            | Some(Modal::ConfirmClosePlanner { .. })
            | Some(Modal::ConfirmKill { .. })
            | Some(Modal::ConfirmCodexTrust)
            | Some(Modal::ConfirmDirectorReopen { .. })
            | Some(Modal::Reading(_))
            | None => {}
        }
    }

    /// Delete the character before the open modal's text-input cursor and
    /// re-filter. No-op when no modal is open, the cursor is at the start,
    /// or it has no text input.
    pub fn modal_backspace(&mut self) {
        match &mut self.modal {
            Some(Modal::NewSession(state)) => state.backspace(),
            Some(Modal::GroupJoin(state)) => state.backspace(),
            Some(Modal::GroupRename(state)) => state.backspace(),
            Some(Modal::WorkerAgentPicker(state)) => state.backspace(),
            _ => {}
        }
    }

    /// Delete the character at the open modal's text-input cursor and
    /// re-filter. No-op when no modal is open, the cursor is at the end, or
    /// it has no text input.
    pub fn modal_delete_forward(&mut self) {
        match &mut self.modal {
            Some(Modal::NewSession(state)) => state.delete_forward(),
            Some(Modal::GroupJoin(state)) => state.delete_forward(),
            Some(Modal::GroupRename(state)) => state.delete_forward(),
            Some(Modal::WorkerAgentPicker(state)) => state.delete_forward(),
            _ => {}
        }
    }

    /// Move the open modal's text-input cursor one character left, clamped
    /// at the start. No-op when no modal is open or it has no text input.
    pub fn modal_cursor_left(&mut self) {
        match &mut self.modal {
            Some(Modal::NewSession(state)) => state.move_cursor_left(),
            Some(Modal::GroupJoin(state)) => state.move_cursor_left(),
            Some(Modal::GroupRename(state)) => state.move_cursor_left(),
            Some(Modal::WorkerAgentPicker(state)) => state.move_cursor_left(),
            _ => {}
        }
    }

    /// Move the open modal's text-input cursor one character right, clamped
    /// at the end. No-op when no modal is open or it has no text input.
    pub fn modal_cursor_right(&mut self) {
        match &mut self.modal {
            Some(Modal::NewSession(state)) => state.move_cursor_right(),
            Some(Modal::GroupJoin(state)) => state.move_cursor_right(),
            Some(Modal::GroupRename(state)) => state.move_cursor_right(),
            Some(Modal::WorkerAgentPicker(state)) => state.move_cursor_right(),
            _ => {}
        }
    }

    /// Move the open modal's text-input cursor to the start. No-op when no
    /// modal is open or it has no text input.
    pub fn modal_cursor_home(&mut self) {
        match &mut self.modal {
            Some(Modal::NewSession(state)) => state.move_cursor_home(),
            Some(Modal::GroupJoin(state)) => state.move_cursor_home(),
            Some(Modal::GroupRename(state)) => state.move_cursor_home(),
            Some(Modal::WorkerAgentPicker(state)) => state.move_cursor_home(),
            _ => {}
        }
    }

    /// Move the open modal's text-input cursor to the end. No-op when no
    /// modal is open or it has no text input.
    pub fn modal_cursor_end(&mut self) {
        match &mut self.modal {
            Some(Modal::NewSession(state)) => state.move_cursor_end(),
            Some(Modal::GroupJoin(state)) => state.move_cursor_end(),
            Some(Modal::GroupRename(state)) => state.move_cursor_end(),
            Some(Modal::WorkerAgentPicker(state)) => state.move_cursor_end(),
            _ => {}
        }
    }

    /// Move the open modal's candidate selection. No-op when no modal is
    /// open, or it has no candidate list.
    pub fn modal_select_prev(&mut self) {
        match &mut self.modal {
            Some(Modal::NewSession(state)) => state.move_selection(-1),
            Some(Modal::GroupJoin(state)) => state.move_selection(-1),
            Some(Modal::WorkerAgentPicker(state)) => state.switch_field(),
            _ => {}
        }
    }

    /// Move the open modal's candidate selection. No-op when no modal is
    /// open, or it has no candidate list.
    pub fn modal_select_next(&mut self) {
        match &mut self.modal {
            Some(Modal::NewSession(state)) => state.move_selection(1),
            Some(Modal::GroupJoin(state)) => state.move_selection(1),
            Some(Modal::WorkerAgentPicker(state)) => state.switch_field(),
            _ => {}
        }
    }

    /// Tab in the open modal. The new-session modal fills in its highlighted row,
    /// or with none completes the typed path from disk: when that needs the disk
    /// it returns the directory to list, and [`Self::modal_new_session_dirs_listed`]
    /// takes the answer. The worker picker moves to its other field. `None` for
    /// everything else, and whenever nothing needs listing.
    pub fn modal_complete_candidate(&mut self) -> Option<PathBuf> {
        match &mut self.modal {
            Some(Modal::NewSession(state)) => return state.tab(),
            // The picker has no candidates; its Tab moves to the other field.
            Some(Modal::WorkerAgentPicker(state)) => state.switch_field(),
            _ => {}
        }
        None
    }

    /// The disk's answer to a listing [`Self::modal_complete_candidate`] asked
    /// for. Ignored when no new-session modal is open, when nothing was asked of
    /// `dir`, and when the typed path has since moved to another directory.
    pub fn modal_new_session_dirs_listed(&mut self, dir: &Path, names: Vec<String>) {
        if let Some(Modal::NewSession(state)) = &mut self.modal {
            state.listed(dir, names);
        }
    }

    /// The cwd the new-session modal would launch if confirmed right now
    /// (see [`NewSessionState::target`]); `None` if no modal is open or
    /// there's nothing to launch. Does not close the modal — the caller
    /// does that once the launch itself succeeds.
    pub fn modal_new_session_target(&self) -> Option<PathBuf> {
        match &self.modal {
            Some(Modal::NewSession(state)) => state.target(),
            _ => None,
        }
    }

    /// Which agent the open new-session modal would launch, defaulting to
    /// [`AgentKind::ClaudeCode`] when no such modal is open — callers only
    /// ever read this while one is (see `engine::update_new_session_cwd_checked`),
    /// so the default is never observed in production.
    pub fn modal_new_session_agent(&self) -> AgentKind {
        match &self.modal {
            Some(Modal::NewSession(state)) => state.agent(),
            _ => AgentKind::ClaudeCode,
        }
    }

    /// Toggle the open modal's agent choice ([`Modal::NewSession`] or
    /// [`Modal::WorkerAgentPicker`]). No-op for every other modal kind.
    pub fn modal_toggle_agent(&mut self) {
        match &mut self.modal {
            Some(Modal::NewSession(state)) => state.toggle_agent(),
            Some(Modal::WorkerAgentPicker(state)) => state.toggle_agent(),
            _ => {}
        }
    }

    /// Whether the new-session modal has a `Cmd::CheckNewSessionCwd` round
    /// trip already in flight — `false` when no modal is open, since there
    /// is nothing to gate. See [`NewSessionState::checking`].
    pub fn modal_new_session_check_pending(&self) -> bool {
        matches!(&self.modal, Some(Modal::NewSession(state)) if state.checking)
    }

    /// Mark the open new-session modal as awaiting a check-cwd verdict. No-op
    /// when no such modal is open.
    pub fn modal_begin_new_session_check(&mut self) {
        if let Some(Modal::NewSession(state)) = &mut self.modal {
            state.checking = true;
        }
    }

    /// Resolve a `Cmd::CheckNewSessionCwd` round trip for `cwd`: `true` if
    /// this verdict still applies (the new-session modal is open, was
    /// awaiting one, and `cwd` still matches its *current* target) and the
    /// caller should act on it; `false` — with nothing touched beyond
    /// clearing the pending marker, if it was set — for a stale verdict
    /// (the operator kept typing and the target moved on) or one with
    /// nothing left to resolve (no such modal open, or none pending). Either
    /// way the pending marker ends up cleared, so a fresh Enter is live
    /// again immediately.
    pub fn modal_new_session_check_resolves(&mut self, cwd: &Path) -> bool {
        let Some(Modal::NewSession(state)) = &mut self.modal else {
            return false;
        };
        if !state.checking {
            return false;
        }
        state.checking = false;
        state.target().as_deref() == Some(cwd)
    }

    /// What confirming the open group-join modal would do (see
    /// [`GroupJoinState::target`]); `None` if no group-join modal is open or
    /// there's nothing to confirm.
    pub fn modal_group_join_target(&self) -> Option<GroupJoinTarget> {
        match &self.modal {
            Some(Modal::GroupJoin(state)) => state.target(),
            _ => None,
        }
    }

    /// What confirming the open group-rename modal would do: `(group_id,
    /// old_name, new_name)`. `None` if no rename modal is open or the typed
    /// name is still empty — mirrors [`Self::modal_group_join_target`]'s own
    /// "nothing to confirm yet" contract for
    /// [`GroupJoinTarget::New`]'s empty-input case.
    pub fn modal_group_rename_target(&self) -> Option<(GroupId, String, String)> {
        match &self.modal {
            Some(Modal::GroupRename(state)) if !state.input().is_empty() => Some((
                state.group_id(),
                state.old_name().to_string(),
                state.input().to_string(),
            )),
            _ => None,
        }
    }

    /// Set the open modal's inline validation error (e.g. "not a
    /// directory"), leaving it open so the user can correct the input. No-op
    /// when no modal is open, or it has no text input.
    pub fn modal_set_error(&mut self, message: String) {
        if let Some(Modal::NewSession(state)) = &mut self.modal {
            state.error = Some(message);
        }
    }

    // --- groups -------------------------------------------------------------

    /// Seed the initial group cache (loaded once from the store at startup)
    /// and re-sort so grouped view reflects it.
    pub fn with_groups(
        mut self,
        groups: Vec<(GroupId, String)>,
        session_group: HashMap<String, GroupId>,
    ) -> Self {
        self.groups = groups;
        self.groups.sort_by(|a, b| a.1.cmp(&b.1));
        self.session_group = session_group;
        let selected_id = self.selected_row().map(|row| row.id.clone());
        self.refilter_keeping_selected(selected_id);
        self
    }

    /// Record a session's group assignment in the cache after the `g` modal
    /// confirms (the caller persists the change to the store first). Inserts
    /// `group_name` into the known-groups cache if it's a newly created
    /// group. Keeps the same session selected (by id), since grouping may
    /// move it to a new section.
    pub fn set_session_group_cache(
        &mut self,
        session_id: &str,
        group_id: GroupId,
        group_name: String,
    ) {
        self.session_group.insert(session_id.to_string(), group_id);
        if !self.groups.iter().any(|&(id, _)| id == group_id) {
            self.groups.push((group_id, group_name));
            self.groups.sort_by(|a, b| a.1.cmp(&b.1));
        }
        let selected_id = Some(session_id.to_string());
        self.refilter_keeping_selected(selected_id);
    }

    /// The counterpart for a session that just left its group. The group
    /// itself stays in `groups` whether or not this emptied it: what is
    /// still on offer in the join modal is the store's business, and this
    /// cache is rebuilt from it on the next reload anyway.
    pub fn clear_session_group_cache(&mut self, session_id: &str) {
        self.session_group.remove(session_id);
        let selected_id = Some(session_id.to_string());
        self.refilter_keeping_selected(selected_id);
    }

    /// Record a group rename in the cache after the rename modal confirms
    /// (caller persists to the store first). No-op if `group_id` isn't
    /// cached (nothing to rename, so nothing to do).
    pub fn rename_group_cache(&mut self, group_id: GroupId, new_name: String) {
        if let Some(entry) = self.groups.iter_mut().find(|(id, _)| *id == group_id) {
            entry.1 = new_name;
            self.groups.sort_by(|a, b| a.1.cmp(&b.1));
        }
    }

    /// Record a group deletion in the cache after the delete-confirm modal
    /// confirms (caller persists to the store first) — every session that
    /// was in it moves to Ungrouped in the cache too, mirroring
    /// `Store::delete_group`'s own membership-row cleanup, so the grouped
    /// view doesn't keep showing a section for a group that no longer
    /// exists until the next full reload.
    pub fn delete_group_cache(&mut self, group_id: GroupId) {
        self.groups.retain(|(id, _)| *id != group_id);
        self.session_group.retain(|_, id| *id != group_id);
        let selected_id = self.selected_row().map(|row| row.id.clone());
        self.refilter_keeping_selected(selected_id);
    }

    /// Whether the list is shown grouped into sections; see the
    /// `grouped_view` field doc.
    pub fn grouped_view(&self) -> bool {
        self.grouped_view
    }

    /// Toggle grouped view, returning the new state (bound to Tab in
    /// the list).
    pub fn toggle_grouped_view(&mut self) -> bool {
        self.grouped_view = !self.grouped_view;
        let selected_id = self.selected_row().map(|row| row.id.clone());
        self.refilter_keeping_selected(selected_id);
        self.grouped_view
    }

    /// Whether grouped-section display is actually in effect right now: the
    /// toggle is on, the query is blank (an active search always stays flat
    /// ranked), and `ranked` actually spans more than one section —
    /// otherwise a lone "Ungrouped" header would show above every row for
    /// no benefit (e.g. before the user has pinned or grouped anything at
    /// all). Takes `ranked` explicitly rather than reading `self.filtered`:
    /// the one call site inside [`Self::compute_filtered`] runs *before*
    /// `self.filtered` is reassigned, while `self.rows` may already have
    /// changed size (e.g. `replace_rows` shrinking it) — reading the stale
    /// field there would index into `self.rows` with indices from before
    /// the resize and panic.
    fn grouped_view_active(&self, ranked: &[usize]) -> bool {
        self.grouped_view
            && crate::search::is_blank(self.query())
            && self.has_multiple_sections(ranked)
    }

    /// Public form of [`Self::grouped_view_active`] against the current
    /// `filtered` set, for a renderer deciding view-mode-wide layout (e.g.
    /// whether the pin marker's column exists at all this frame — see
    /// `banto_tui::view`'s row layout doc). Every pinned row's section is
    /// "Pinned" (`section_name` gives it top priority), so whenever this is
    /// true, per-row pin suppression under that header would apply to every
    /// pinned row without exception — hence "the slot doesn't exist" rather
    /// than "the slot renders blank".
    pub fn grouped_view_in_effect(&self) -> bool {
        self.grouped_view_active(&self.filtered)
    }

    /// Whether `ranked` spans more than one grouped-view section.
    fn has_multiple_sections(&self, ranked: &[usize]) -> bool {
        let mut ranks = ranked.iter().map(|&i| self.section_rank(i));
        let Some(first) = ranks.next() else {
            return false;
        };
        ranks.any(|rank| rank != first)
    }

    /// The section a row belongs to in grouped view: "Pinned" takes
    /// priority over group membership (a pinned+grouped session shows once,
    /// under Pinned, not duplicated into its group's section too), then the
    /// session's group name if it has one, else "Ungrouped".
    fn section_name(&self, row_index: usize) -> String {
        let row = &self.rows[row_index];
        if self.pinned.contains(&row.id) {
            "Pinned".to_string()
        } else if let Some(group_id) = self.session_group.get(&row.id) {
            self.groups
                .iter()
                .find(|&&(id, _)| id == *group_id)
                .map(|(_, name)| name.clone())
                .unwrap_or_else(|| "Ungrouped".to_string())
        } else {
            "Ungrouped".to_string()
        }
    }

    /// Sort key for a row's section in grouped view: 0 = Pinned, 1..=N = each
    /// known group in alphabetical order (matching `self.groups`), `MAX` =
    /// Ungrouped (always sorts last).
    fn section_rank(&self, row_index: usize) -> usize {
        let row = &self.rows[row_index];
        if self.pinned.contains(&row.id) {
            return 0;
        }
        match self.session_group.get(&row.id) {
            Some(group_id) => self
                .groups
                .iter()
                .position(|&(id, _)| id == *group_id)
                .map_or(usize::MAX, |rank| rank + 1),
            None => usize::MAX,
        }
    }

    /// The full display sequence (not just the current viewport window):
    /// every entry of `filtered`, each represented as `DisplayLine::Row(k)`
    /// (`k` being its position within `filtered`), with a
    /// `DisplayLine::Header` inserted immediately before the first row of
    /// each new section when grouped view is actually in effect (see
    /// [`Self::grouped_view_active`]). This is the single source of truth
    /// [`Self::click`]/[`Self::scroll`]/[`Self::ensure_visible`]/
    /// [`Self::visible`] all convert through, so headers always occupy
    /// exactly one line in whichever index space each of those needs.
    fn display_sequence(&self) -> Vec<DisplayLine> {
        if !self.grouped_view_active(&self.filtered) {
            return (0..self.filtered.len()).map(DisplayLine::Row).collect();
        }
        // Sections are contiguous in `filtered` (sorted by `section_rank`),
        // so a plain occurrence count per name is exactly each header's
        // row count under the current filter.
        let mut section_counts: HashMap<String, usize> = HashMap::new();
        for &row_index in &self.filtered {
            *section_counts
                .entry(self.section_name(row_index))
                .or_insert(0) += 1;
        }
        let mut lines = Vec::with_capacity(self.filtered.len());
        let mut prev_section: Option<String> = None;
        for (k, &row_index) in self.filtered.iter().enumerate() {
            let section = self.section_name(row_index);
            if prev_section.as_ref() != Some(&section) {
                lines.push(DisplayLine::Header {
                    name: section.clone(),
                    count: section_counts[&section],
                });
                prev_section = Some(section);
            }
            lines.push(DisplayLine::Row(k));
        }
        lines
    }

    // --- reveal levels ------------------------------------------------------

    /// Whether any row on screen right now is one the operator archived —
    /// what decides whether `D`'s hint is worth the width it costs. True
    /// only at [`Reveal::Archived`] with something actually buried, which is
    /// exactly when the key has anything to act on.
    pub fn any_archived_visible(&self) -> bool {
        self.filtered.iter().any(|&i| self.rows[i].archived)
    }

    /// What the list is currently revealing — see [`Reveal`].
    pub fn reveal(&self) -> Reveal {
        self.reveal
    }

    /// Advance the `a` cycle one step and return where it landed. Keeps the
    /// current selection (by id) if it's still visible.
    pub fn cycle_reveal(&mut self) -> Reveal {
        self.reveal = self.reveal.next();
        let selected_id = self.selected_row().map(|row| row.id.clone());
        self.refilter_keeping_selected(selected_id);
        self.reveal
    }

    /// Number of sessions matching the current query that the current
    /// [`Reveal`] level is hiding: agent-run sessions and archived ones. Always `0` at
    /// [`Reveal::Archived`]. Only the tests count what is hidden.
    #[cfg(test)]
    fn hidden_count(&self) -> usize {
        rank_indices(self.query(), &self.haystacks)
            .into_iter()
            .filter(|&i| !self.reveal.shows(&self.rows[i]))
            .count()
    }

    /// Seed the initial pinned-id set (loaded once from the store at
    /// startup) and re-sort so pinned sessions appear first.
    pub fn with_pinned(mut self, pinned: HashSet<String>) -> Self {
        self.pinned = pinned;
        self.resort_rows();
        // Startup intentionally selects the new first (pinned) row, rather
        // than preserving the old first row across the initial sort.
        self.refilter_keeping_selected(None);
        self
    }

    /// Seed the initial hidden-member-id set (loaded from the store at
    /// startup — see [`Self::set_hidden_member_ids`] for reloads).
    pub fn with_hidden_member_ids(mut self, hidden: HashSet<String>) -> Self {
        self.hidden = hidden;
        let selected_id = self.selected_row().map(|row| row.id.clone());
        self.refilter_keeping_selected(selected_id);
        self
    }

    /// Replace the hidden-member-id set (e.g. after a reload, or once a
    /// brigade is formed/disbanded), keeping the current selection if it's
    /// still visible. Returns whether an id the old set held is gone from the
    /// new one: a row that has just come out of hiding. Its `archived` mark is
    /// only ever set by a reload, and the store may have archived the session
    /// in the write that released it (a dismissed Goinkyo's), so a caller that
    /// is not itself carrying rows asks for a reload when this says `true`.
    pub fn set_hidden_member_ids(&mut self, hidden: HashSet<String>) -> bool {
        let released = self.hidden.iter().any(|id| !hidden.contains(id));
        self.hidden = hidden;
        let selected_id = self.selected_row().map(|row| row.id.clone());
        self.refilter_keeping_selected(selected_id);
        released
    }

    /// Seed the `Config.agents` setting, resolved (loaded once at startup —
    /// config never hot-reloads, so unlike [`Self::with_directors`] there is
    /// no corresponding `set_*`). Display-only, like `directors`: the actual
    /// filtering already happened in `discover_all`, before any of these
    /// rows existed, so this never re-filters — it only lets
    /// [`Self::restricted_agents_label`] explain a short (or empty) list
    /// that a genuinely-empty machine would otherwise look identical to.
    pub fn with_enabled_agents(mut self, enabled: BTreeSet<AgentKind>) -> Self {
        self.enabled_agents = enabled;
        self
    }

    /// Say whether this operating system can list agy's sessions (read once at
    /// startup). Without it the new-session dialog never offers agy.
    pub fn with_agy_listable(mut self, listable: bool) -> Self {
        self.agy_listable = listable;
        self
    }

    /// Seed the `default_agent` setting (read once at startup).
    pub fn with_default_agent(mut self, agent: Option<AgentKind>) -> Self {
        self.default_agent = agent;
        self
    }

    /// The shell's fact about which Brigade roles this machine can start agy in.
    pub fn with_agy_support(mut self, support: AgySupport) -> Self {
        self.agy_support = support;
        self
    }

    pub fn agy_support(&self) -> AgySupport {
        self.agy_support
    }

    /// Hand in the home directory a leading `~` stands for in the new-session
    /// dialog (read once at startup; it never changes while banto runs). Without
    /// one, `~` stays as typed.
    pub fn with_home(mut self, home: Option<PathBuf>) -> Self {
        self.home = home;
        self
    }

    /// A short, comma-joined label of the currently enabled agent products
    /// (e.g. `"Codex"`), or `None` when every product this build supports is
    /// enabled — the common case, and the one where no explanation is
    /// needed. See [`Self::with_enabled_agents`].
    pub fn restricted_agents_label(&self) -> Option<String> {
        if self.enabled_agents.len() >= AgentKind::ALL.len() {
            return None;
        }
        Some(
            self.enabled_agents
                .iter()
                .map(|kind| kind.label())
                .collect::<Vec<_>>()
                .join(", "),
        )
    }

    /// Seed the initial brigade-director-id set (loaded from the store at
    /// startup — see [`Self::set_directors`] for reloads). Unlike
    /// [`Self::with_hidden_member_ids`], this never affects filtering
    /// (`directors` is display-only), so no re-filter is needed.
    pub fn with_directors(mut self, directors: HashSet<String>) -> Self {
        self.directors = directors;
        self
    }

    /// Replace the brigade-director-id set (e.g. after a reload, or once a
    /// brigade is formed/disbanded).
    pub fn set_directors(&mut self, directors: HashSet<String>) {
        self.directors = directors;
    }

    /// Open the emporium's disband confirm dialog for the given brigade
    /// (bound to `B` on a session that is that brigade's Director).
    pub fn open_confirm_disband_modal(&mut self, brigade_id: i64, name: String) {
        self.modal = Some(Modal::ConfirmDisband { brigade_id, name });
    }

    /// Open the emporium's close-a-brigade confirm dialog — see
    /// [`Modal::ConfirmCloseBrigade`].
    pub fn open_confirm_close_brigade_modal(&mut self, brigade_id: i64, name: String) {
        self.modal = Some(Modal::ConfirmCloseBrigade { brigade_id, name });
    }

    /// Open the close-the-Plan confirm dialog — see [`Modal::ConfirmClosePlanner`].
    pub fn open_confirm_close_planner_modal(&mut self, brigade_id: i64, name: String) {
        self.modal = Some(Modal::ConfirmClosePlanner { brigade_id, name });
    }

    /// Open the reading screen — see [`Modal::Reading`].
    pub fn open_reading_modal(&mut self, state: ReadingState) {
        self.modal = Some(Modal::Reading(state));
    }

    /// The open reading screen, if that is the modal that is open.
    pub fn reading(&self) -> Option<&ReadingState> {
        match &self.modal {
            Some(Modal::Reading(state)) => Some(state),
            _ => None,
        }
    }

    pub fn reading_mut(&mut self) -> Option<&mut ReadingState> {
        match &mut self.modal {
            Some(Modal::Reading(state)) => Some(state),
            _ => None,
        }
    }

    /// Open the emporium's Codex-hook-trust confirm dialog — see
    /// [`Modal::ConfirmCodexTrust`]. Takes no parameters: unlike
    /// `open_confirm_disband_modal`/`open_confirm_kill_modal`, the modal
    /// carries nothing forward for its own confirm to read, since confirming
    /// it only opens a review pane rather than resuming whatever brigade
    /// formation this interrupted.
    pub fn open_confirm_codex_trust_modal(&mut self) {
        self.modal = Some(Modal::ConfirmCodexTrust);
    }

    /// Open the emporium's Director-reopen confirm dialog — see
    /// [`Modal::ConfirmDirectorReopen`]. `director_row_id`/`name` are the
    /// session about to be promoted, carried on the modal itself (unlike
    /// [`Self::open_confirm_codex_trust_modal`]) because confirming it needs
    /// to know *which* pane to kill.
    pub fn open_confirm_director_reopen_modal(&mut self, director_row_id: String, name: String) {
        self.modal = Some(Modal::ConfirmDirectorReopen {
            director_row_id,
            name,
        });
    }

    /// Open the emporium's confirm dialog for the given session (bound to
    /// prefix-`x` on the focused pane, and to `x` on a single session's row).
    /// `dismisses` is how the dialog names the member that confirming dismisses
    /// from its brigade — `Some` for a Worker or a Goinkyo pane, `None` for a
    /// solo session, whose confirm only ends the process — see
    /// [`Modal::ConfirmKill`].
    pub fn open_confirm_kill_modal(
        &mut self,
        key: String,
        title: String,
        dismisses: Option<String>,
    ) {
        self.modal = Some(Modal::ConfirmKill {
            key,
            title,
            dismisses,
        });
    }

    /// Open the emporium's Worker picker (bound where brigade formation or
    /// adding a Worker would otherwise proceed directly, when `[brigade]
    /// worker_agent = "select"`). `purpose` says which of the two, so the
    /// dialog can. `agent` seeds the toggle — the agent chosen last time, or
    /// with none stored the Director's own product, the same starting point
    /// `Inherit` would resolve to; `defaults` seed the editable model and
    /// effort text for whichever product ends up selected.
    pub fn open_worker_agent_modal(
        &mut self,
        purpose: WorkerPickerFor,
        agent: AgentKind,
        defaults: WorkerDefaults,
    ) {
        self.modal = Some(Modal::WorkerAgentPicker(WorkerAgentPickerState::new(
            purpose,
            agent,
            defaults,
            self.agy_support,
        )));
    }

    /// Toggle the pinned state of the selected session (no-op when nothing
    /// is selected), returning its id and new pinned state. `App` only
    /// caches pin state for sorting/display — the caller persists the
    /// change to the store, which is the durable source of truth. Re-sorts
    /// and keeps the same session selected (by id), since pinning may move
    /// it to a new position.
    pub fn toggle_pin(&mut self) -> Option<(String, bool)> {
        let id = self.selected_row()?.id.clone();
        let now_pinned = if self.pinned.remove(&id) {
            false
        } else {
            self.pinned.insert(id.clone());
            true
        };
        self.resort_rows();
        self.refilter_keeping_selected(Some(id.clone()));
        Some((id, now_pinned))
    }

    /// Replace the activities laid over the list from outside the session files
    /// (a hosted Codex pane's own report of being blocked or working). A session
    /// named here shows, counts and is marked as having that activity — in the
    /// list, the Waiting count and the attention marks, which all read the rows —
    /// until it is left out of a later call. Nothing changes when `reported` is
    /// what it already was, so calling this on every update costs a comparison.
    ///
    /// `dialogs` names, among the ids that are Waiting here, those that are
    /// Waiting only because a dialog is open (a row-less member's live file said
    /// so): shown and counted, left out of what rings the bell, like a row that
    /// says it.
    pub fn set_reported_activity(
        &mut self,
        reported: HashMap<String, Activity>,
        dialogs: HashSet<String>,
    ) {
        if self.reported_activity == reported && self.reported_dialogs == dialogs {
            return;
        }
        self.reported_activity = reported;
        self.reported_dialogs = dialogs;
        let selected_id = self.selected_row().map(|row| row.id.clone());
        self.resort_rows();
        self.refilter_keeping_selected(selected_id);
    }

    /// The Directors, by id, whose brigade has an open request, on stage or not:
    /// the row's second line carries the fixed tag in place of the cwd. Display
    /// only, like [`Self::set_brigade_marks`]: no row's activity, order, filter or
    /// count reads it.
    pub fn set_request_rows(&mut self, rows: HashSet<String>) {
        self.request_rows = rows;
    }

    /// Tell the list which sessions this banto hosts a pane for. A row of such a
    /// session whose own activity says there is no live process (`Idle(_)`: the
    /// Codex check of the logs database runs on a reload, which a pane at its
    /// prompt never causes) is shown as live (`Alive`) while the pane lasts: the
    /// process is the one banto started, whatever the files could prove. Anything
    /// the row or a pane already says (busy, waiting) stands. Laid over `rows`
    /// like [`Self::set_reported_activity`], so a reload cannot lose it and ending
    /// the pane gives the row its own word back; and costs a comparison when
    /// nothing changed.
    pub fn set_hosted_ids(&mut self, hosted: HashSet<String>) {
        if self.hosted_ids == hosted {
            return;
        }
        self.hosted_ids = hosted;
        let selected_id = self.selected_row().map(|row| row.id.clone());
        self.resort_rows();
        self.refilter_keeping_selected(selected_id);
    }

    /// The Directors whose brigade wants the operator — it went quiet, or one of
    /// its members off stage is waiting — laid over the list as a mark: the
    /// row's dot reads Waiting and the row is counted, which is all it does. It
    /// is deliberately not laid into `rows`' activity the way
    /// [`Self::set_reported_activity`] is: a row's activity is the session's own
    /// state and the tile's word, the quit question and the relay's reading of
    /// it must stay that, so this is a separate set that only the Waiting sets
    /// and the row's dot read.
    pub fn set_brigade_marks(&mut self, marks: HashSet<String>) {
        if self.brigade_marks == marks {
            return;
        }
        self.brigade_marks = marks;
        let selected_id = self.selected_row().map(|row| row.id.clone());
        self.resort_rows();
        self.refilter_keeping_selected(selected_id);
    }

    /// Whether `id` is a Director whose brigade is marked ([`Self::set_brigade_marks`]).
    pub fn has_brigade_mark(&self, id: &str) -> bool {
        self.brigade_marks.contains(id)
    }

    /// Replace the session list (e.g. after a filesystem-change reload),
    /// re-applying the current query unchanged. The previously selected
    /// session stays selected if it still exists, by id rather than index
    /// (rows may have been reordered or removed); otherwise the selection
    /// falls back to the top of the new list. Scroll is re-clamped to the
    /// new bounds.
    pub fn replace_rows(&mut self, rows: Vec<SessionRow>) {
        self.replace_rows_keeping(rows, &BTreeSet::new());
    }

    /// [`Self::replace_rows`] for a read in which the products in `kept` could not
    /// be read: their rows are not in `rows`, and the ones already listed stay
    /// (as they were last read, activity included) instead of vanishing with the
    /// read that failed. The merged list keeps the order a read gives: newest
    /// first, ties by id.
    pub fn replace_rows_keeping(&mut self, mut rows: Vec<SessionRow>, kept: &BTreeSet<AgentKind>) {
        let selected_id = self.selected_row().map(|row| row.id.clone());
        if !kept.is_empty() {
            let before = rows.len();
            rows.extend(
                self.base_rows
                    .iter()
                    .filter(|row| kept.contains(&row.agent))
                    .cloned(),
            );
            if rows.len() > before {
                rows.sort_by(|a, b| b.mtime.cmp(&a.mtime).then_with(|| a.id.cmp(&b.id)));
            }
        }
        self.base_rows = rows;
        self.resort_rows();
        self.refilter_keeping_selected(selected_id);
    }

    /// The agy rows of the last list read, each with whether that read found it
    /// alive: what the presence watch compares a lock read again against. From
    /// `base_rows`, not `rows`: a pane's own report can lay a different activity
    /// over a row, and the question is what the lock said when the list was read.
    pub fn agy_rows_read(&self) -> Vec<(String, bool)> {
        self.base_rows
            .iter()
            .filter(|row| row.agent == AgentKind::Agy)
            .map(|row| (row.id.clone(), row.activity == Activity::Alive))
            .collect()
    }

    /// Whether the last list read found the lock on agy conversation `id` held, as
    /// [`Self::agy_rows_read`] has it. Not [`Self::row_for_id`]'s activity: the row
    /// of a hosted pane reads alive there whatever the lock said, since the pane is
    /// laid over it.
    pub fn agy_lock_read_held(&self, id: &str) -> bool {
        self.base_rows.iter().any(|row| {
            row.id == id && row.agent == AgentKind::Agy && row.activity == Activity::Alive
        })
    }

    /// Rebuild `rows` from `base_rows` sorted pinned-first, and `haystacks`
    /// to match. The sort is stable and `base_rows` is already
    /// mtime-descending, so each group (pinned / not) keeps that relative
    /// order without needing to know actual mtimes here. Always rebuilding
    /// from `base_rows` (rather than re-sorting `rows` in place) is what
    /// makes pin/unpin round trips restore the exact original order. This
    /// deliberately does not rebuild `filtered`: callers changing rows must
    /// immediately call `refilter_keeping_selected` to make those indices
    /// valid again and preserve the selection in one filter computation.
    fn resort_rows(&mut self) {
        self.rows = self.base_rows.clone();
        for row in &mut self.rows {
            if let Some(&activity) = self.reported_activity.get(&row.id) {
                row.activity = activity;
            } else if matches!(row.activity, Activity::Idle(_)) && self.hosted_ids.contains(&row.id)
            {
                row.activity = Activity::Alive;
            }
        }
        self.rows.sort_by_key(|row| !self.pinned.contains(&row.id));
        self.row_index.clear();
        for (at, row) in self.rows.iter().enumerate() {
            self.row_index.entry(row.id.clone()).or_insert(at);
        }
        self.haystacks = self.rows.iter().map(SessionRow::haystack).collect();
        self.waiting_rows = self
            .rows
            .iter()
            .filter(|row| row.activity == Activity::Waiting)
            .map(|row| row.id.clone())
            .collect();
        // A pane that reported itself waiting is waiting whether or not the list
        // has a row for it yet (a member it has not picked up, a reload window),
        // so its tile is marked, counted and rung for like one that has a row.
        self.waiting_rows.extend(
            self.reported_activity
                .iter()
                .filter(|(_, activity)| **activity == Activity::Waiting)
                .map(|(id, _)| id.clone()),
        );
        // A brigade's mark is Waiting for the sets that count and ring, and for
        // nothing else: the row's own activity is untouched.
        self.waiting_rows.extend(self.brigade_marks.iter().cloned());
        // Read after the overlay: a row a pane reported over is not a dialog.
        self.dialog_rows = self
            .rows
            .iter()
            .filter(|row| row.activity == Activity::Waiting && row.dialog_open)
            .map(|row| row.id.clone())
            .collect();
        self.dialog_rows.extend(
            self.reported_dialogs
                .iter()
                .filter(|id| self.reported_activity.get(*id) == Some(&Activity::Waiting))
                .cloned(),
        );
    }

    /// Recompute `filtered` from the current query/haystacks, then re-select
    /// `keep_id` if it's still present — by id, since sorting or reloading
    /// makes index-based tracking meaningless — falling back to the top of
    /// the list. Leaves `last_click` alone: it is keyed by session id, so it
    /// survives a reorder or a reload by construction.
    fn refilter_keeping_selected(&mut self, keep_id: Option<String>) {
        self.rebuild_filtered();
        self.selected = keep_id
            .and_then(|id| self.filtered.iter().position(|&i| self.rows[i].id == id))
            .unwrap_or(0);
        self.ensure_visible();
    }

    /// Rebuild the filter result and the Waiting cache together. This is the
    /// sole assignment path for `filtered`, and everything that changes what is
    /// listed ends here, so a new caller cannot leave the PTY-update cache
    /// behind.
    fn rebuild_filtered(&mut self) {
        self.filtered = self.compute_filtered();
        self.listed_waiting = self
            .rows
            .iter()
            .filter(|row| is_listed(row, &self.hidden, self.reveal))
            .filter(|row| row.activity == Activity::Waiting || self.brigade_marks.contains(&row.id))
            .map(|row| row.id.clone())
            .collect();
        self.listed_waiting_generation = self.listed_waiting_generation.wrapping_add(1);
    }

    /// Rank `rows` against the current query, then drop what the current
    /// [`Reveal`] level hides (agent-run and archived sessions), and always
    /// drop brigade Workers
    /// (banto's own implementation detail, not something the user picks
    /// directly — see `hidden`). Ranking (and, with an empty query, the
    /// pinned-first base order) always runs first and is never affected by
    /// either filter — they only remove results afterward. Finally, if
    /// grouped view is actually in effect (see [`Self::grouped_view_active`]),
    /// stably re-sorts into section order (Pinned, then each group
    /// alphabetically, then Ungrouped) — stable so each section keeps its
    /// mtime-descending relative order.
    fn compute_filtered(&self) -> Vec<usize> {
        let mut ranked: Vec<usize> = rank_indices(self.query(), &self.haystacks)
            .into_iter()
            .filter(|&i| is_listed(&self.rows[i], &self.hidden, self.reveal))
            .collect();
        if self.grouped_view_active(&ranked) {
            ranked.sort_by_key(|&i| self.section_rank(i));
        }
        ranked
    }

    // --- query editing --------------------------------------------------

    // Every one of these does nothing with no search box open.

    /// Insert a printable character at the query cursor and re-filter.
    pub fn push_char(&mut self, c: char) {
        if c.is_control() {
            return;
        }
        let Some(search) = &mut self.search else {
            return;
        };
        insert_at_cursor(&mut search.query, search.cursor, c);
        search.cursor += 1;
        self.refilter_after_edit();
    }

    /// Delete the character before the query cursor (if any) and re-filter.
    pub fn backspace(&mut self) {
        if let Some(search) = &mut self.search
            && remove_before_cursor(&mut search.query, search.cursor)
        {
            search.cursor -= 1;
            self.refilter_after_edit();
        }
    }

    /// Delete the character at the query cursor (if any) and re-filter.
    pub fn delete_forward(&mut self) {
        if let Some(search) = &mut self.search
            && remove_at_cursor(&mut search.query, search.cursor)
        {
            self.refilter_after_edit();
        }
    }

    /// Move the query cursor one character left, clamped at the start.
    pub fn move_cursor_left(&mut self) {
        if let Some(search) = &mut self.search {
            search.cursor = search.cursor.saturating_sub(1);
        }
    }

    /// Move the query cursor one character right, clamped at the end.
    pub fn move_cursor_right(&mut self) {
        if let Some(search) = &mut self.search {
            search.cursor = (search.cursor + 1).min(char_len(&search.query));
        }
    }

    /// Move the query cursor to the start of the query.
    pub fn move_cursor_home(&mut self) {
        if let Some(search) = &mut self.search {
            search.cursor = 0;
        }
    }

    /// Move the query cursor to the end of the query.
    pub fn move_cursor_end(&mut self) {
        if let Some(search) = &mut self.search {
            search.cursor = char_len(&search.query);
        }
    }

    /// The selection after an edit of the query: the best hit, or, with a query
    /// that is blank again, the row the search started from, so that Enter or
    /// Esc there does not act on whatever happens to be on top.
    fn refilter_after_edit(&mut self) {
        match &self.search {
            Some(search) if crate::search::is_blank(&search.query) => {
                let origin = search.origin.clone();
                self.refilter_keeping_selected(origin);
            }
            _ => self.refilter(),
        }
    }

    /// Recompute the filter result and reset selection/scroll to the top.
    fn refilter(&mut self) {
        self.rebuild_filtered();
        self.selected = 0;
        self.offset = 0;
        self.ensure_visible();
    }

    // --- selection ------------------------------------------------------

    /// Move the selection up one row.
    pub fn select_prev(&mut self) {
        self.move_selection(-1);
    }

    /// Move the selection down one row.
    pub fn select_next(&mut self) {
        self.move_selection(1);
    }

    /// Move the selection down by one page.
    pub fn page_down(&mut self) {
        self.move_selection(self.page_step());
    }

    /// Move the selection up by one page.
    pub fn page_up(&mut self) {
        self.move_selection(-self.page_step());
    }

    /// Select the first row.
    pub fn select_first(&mut self) {
        self.selected = 0;
        self.ensure_visible();
    }

    /// Select the last row.
    pub fn select_last(&mut self) {
        self.selected = self.filtered.len().saturating_sub(1);
        self.ensure_visible();
    }

    /// Page size for PgUp/PgDn (at least one row): the viewport's height in
    /// rows, ignoring headers entirely — a page near a section header moves
    /// by roughly, not exactly, one viewport height.
    fn page_step(&self) -> isize {
        (self.viewport_height / ROW_LINES).max(1) as isize
    }

    /// Move the selection by `delta`, clamped to the filtered range, then
    /// scroll so the selection stays visible.
    fn move_selection(&mut self, delta: isize) {
        if self.filtered.is_empty() {
            self.selected = 0;
            return;
        }
        let max = self.filtered.len() - 1;
        let target = (self.selected as isize + delta).clamp(0, max as isize);
        self.selected = target as usize;
        self.ensure_visible();
    }

    // --- scrolling ------------------------------------------------------

    /// Update the viewport height (called each frame from the render area).
    pub fn set_viewport_height(&mut self, height: usize) {
        self.viewport_height = height;
        self.ensure_visible();
    }

    /// Scroll the viewport by `delta` display lines without moving the
    /// selection (mouse-wheel behavior). Clamped to the valid offset range.
    pub fn scroll(&mut self, delta: isize) {
        if self.viewport_height == 0 {
            return;
        }
        let max_offset = self.max_offset(&self.display_sequence()) as isize;
        let target = (self.offset as isize + delta).clamp(0, max_offset);
        self.offset = target as usize;
    }

    /// Physical lines one display item occupies: a header is always one; a
    /// row is [`ROW_LINES`] — the seam every physical-space computation below
    /// converts through instead of assuming every item is one line.
    fn line_weight(&self, line: &DisplayLine) -> usize {
        match line {
            DisplayLine::Header { .. } => 1,
            DisplayLine::Row(_) => ROW_LINES,
        }
    }

    /// How many of `display[start..]`'s items fit within `budget` physical
    /// lines. `budget == 0` (no viewport set yet) fits none; otherwise
    /// always at least 1, even if that one item's own weight exceeds
    /// `budget` — mirrors `row_line`'s own "never let it vanish entirely"
    /// width-degradation philosophy, applied here to height instead of
    /// width.
    fn items_fitting(&self, display: &[DisplayLine], start: usize, budget: usize) -> usize {
        if budget == 0 {
            return 0;
        }
        let mut used = 0;
        let mut count = 0;
        for item in display.get(start..).unwrap_or(&[]) {
            let w = self.line_weight(item);
            if count > 0 && used + w > budget {
                break;
            }
            used += w;
            count += 1;
        }
        count
    }

    /// Largest `start <= end_excl` such that `display[start..end_excl]`
    /// fits within `budget` physical lines — i.e. the offset that puts item
    /// `end_excl - 1` at the very bottom of a full viewport. `budget == 0`
    /// yields `end_excl` itself (nothing fits); otherwise always includes
    /// at least the one item right before `end_excl` (the bottom-anchored
    /// mirror of [`Self::items_fitting`]'s own guarantee).
    fn bottom_anchored_start(
        &self,
        display: &[DisplayLine],
        end_excl: usize,
        budget: usize,
    ) -> usize {
        let end_excl = end_excl.min(display.len());
        if budget == 0 {
            return end_excl;
        }
        let mut used = 0;
        let mut start = end_excl;
        for item in display[..end_excl].iter().rev() {
            let w = self.line_weight(item);
            if start < end_excl && used + w > budget {
                break;
            }
            used += w;
            start -= 1;
        }
        start
    }

    /// Largest offset that still fills the viewport, in item-index space
    /// (see [`Self::bottom_anchored_start`], applied to the whole sequence).
    fn max_offset(&self, display: &[DisplayLine]) -> usize {
        self.bottom_anchored_start(display, display.len(), self.viewport_height)
    }

    /// Scroll the minimum amount so the selection is inside the viewport,
    /// then clamp the offset so we never scroll past the end. `self.offset`/
    /// `self.selected` stay in item-index space throughout (positions in
    /// [`Self::display_sequence`]) — only the "is it inside the viewport"
    /// and "where would the bottom-anchored offset be" questions convert
    /// through [`Self::items_fitting`]/[`Self::bottom_anchored_start`] into
    /// physical-line space, so a section header above the selection (one
    /// line) and a row ([`ROW_LINES`] lines) are both counted correctly
    /// rather than assumed uniform.
    fn ensure_visible(&mut self) {
        if self.viewport_height == 0 {
            return;
        }
        let display = self.display_sequence();
        let Some(selected_idx) = Self::display_line_of(&display, self.selected) else {
            return; // nothing selected (e.g. filtered is empty)
        };
        if selected_idx < self.offset {
            self.offset = selected_idx;
        } else if selected_idx
            >= self.offset + self.items_fitting(&display, self.offset, self.viewport_height)
        {
            self.offset =
                self.bottom_anchored_start(&display, selected_idx + 1, self.viewport_height);
        }
        let max_offset = self.max_offset(&display);
        if self.offset > max_offset {
            self.offset = max_offset;
        }
    }

    /// The display-line index of the `filtered` position `k`, if it's
    /// present in `display` (it always is, unless `filtered` is empty). An
    /// item-index (position in `display`), not a physical-line position —
    /// see [`Self::line_weight`] for why those differ.
    fn display_line_of(display: &[DisplayLine], k: usize) -> Option<usize> {
        display
            .iter()
            .position(|line| matches!(line, DisplayLine::Row(row_k) if *row_k == k))
    }

    // --- mouse ----------------------------------------------------------

    /// Handle a left click on viewport row `viewport_row` (0 = top visible
    /// physical line). Returns `None` when the click lands past the last
    /// line, or on a section header (grouped view only) — headers aren't
    /// selectable. Walks forward from `self.offset` (an item index) summing
    /// each item's physical-line weight, rather than a direct index add, so
    /// a click landing on either physical line of a row still resolves to
    /// that same row.
    pub fn click(&mut self, viewport_row: usize, now: Instant) -> Option<ClickOutcome> {
        let display = self.display_sequence();
        let mut remaining = viewport_row;
        let mut idx = self.offset;
        loop {
            let item = display.get(idx)?;
            if remaining < self.line_weight(item) {
                break;
            }
            remaining -= self.line_weight(item);
            idx += 1;
        }
        let filtered_index = match display.get(idx)? {
            DisplayLine::Row(k) => *k,
            DisplayLine::Header { .. } => return None,
        };
        if filtered_index >= self.filtered.len() {
            return None;
        }
        let id = self.rows[self.filtered[filtered_index]].id.clone();
        let is_double = matches!(
            &self.last_click,
            Some((pending, when))
                if *pending == id
                    && now.saturating_duration_since(*when) <= DOUBLE_CLICK_INTERVAL
        );
        self.selected = filtered_index;
        self.ensure_visible();
        if is_double {
            // Reset so a third quick click starts a fresh pair.
            self.last_click = None;
            Some(ClickOutcome::Activated)
        } else {
            self.last_click = Some((id, now));
            Some(ClickOutcome::Selected)
        }
    }

    // --- actions --------------------------------------------------------

    /// Request that the render loop exit.
    pub fn request_quit(&mut self) {
        self.should_quit = true;
    }

    // --- accessors (for the render loop) --------------------------------

    pub fn query(&self) -> &str {
        self.search.as_ref().map_or("", |search| &search.query)
    }

    /// Char-index position of the text cursor within [`Self::query`].
    pub fn query_cursor(&self) -> usize {
        self.search.as_ref().map_or(0, |search| search.cursor)
    }

    pub fn should_quit(&self) -> bool {
        self.should_quit
    }

    /// Raw selection index into the filtered list. Only the render loop's
    /// viewport-relative [`Self::selected_in_viewport`] is used in production;
    /// this is exposed for tests that check selection/scroll math directly.
    #[cfg(test)]
    fn selected(&self) -> usize {
        self.selected
    }

    pub fn filtered_len(&self) -> usize {
        self.filtered.len()
    }

    pub fn total_len(&self) -> usize {
        self.rows.len()
    }

    /// The currently selected session, if any.
    pub fn selected_row(&self) -> Option<&SessionRow> {
        self.filtered.get(self.selected).map(|&i| &self.rows[i])
    }

    /// The loaded session with this id, if present — searches the full list,
    /// not just the current filter/sort, so a session referenced by id (e.g. a
    /// brigade member that the reveal level or search would otherwise hide)
    /// can still be resolved back to its title/cwd. A plain accessor, unaware
    /// of any brigade concept.
    ///
    /// Reads `rows`, not `base_rows`, so the activity it returns is the one the
    /// list shows, with what a hosted pane has said about itself laid over
    /// ([`Self::set_reported_activity`]). A collapsed member's row of the
    /// bench draws its activity from this row, and reading the raw one showed a Codex Worker
    /// that reported `working` as plain "alive".
    pub fn row_for_id(&self, id: &str) -> Option<&SessionRow> {
        self.row_index.get(id).map(|&at| &self.rows[at])
    }

    /// Whether `id` is a Waiting row the list lists ([`is_listed`]), shown by
    /// the current search or not. A brigade member hidden from the list is
    /// represented by its staged tile instead.
    pub fn is_listed_waiting_id(&self, id: &str) -> bool {
        self.listed_waiting.contains(id)
    }

    /// Whether `id` is Waiting only because a dialog is open: shown and counted
    /// as Waiting, left out of what the bell rings for.
    pub fn is_dialog_open_id(&self, id: &str) -> bool {
        self.dialog_rows.contains(id)
    }

    /// Whether a loaded session currently reports Waiting, regardless of list
    /// filtering. Hidden brigade members need this to light their staged tile.
    pub fn is_waiting_id(&self, id: &str) -> bool {
        self.waiting_rows.contains(id)
    }

    /// Number of listed Waiting rows. Cached when the list changes so frequent
    /// embedded PTY-output updates do not rescan the full session list merely
    /// to render their sidebar title.
    pub fn listed_waiting_count(&self) -> usize {
        self.listed_waiting.len()
    }

    /// The cached listed Waiting ids, for the emporium's edge-triggered
    /// attention set. Callers should use [`Self::listed_waiting_generation`]
    /// to avoid copying it when it has not changed.
    pub fn listed_waiting_ids(&self) -> &HashSet<String> {
        &self.listed_waiting
    }

    /// Generation paired with [`Self::listed_waiting_ids`].
    pub fn listed_waiting_generation(&self) -> u64 {
        self.listed_waiting_generation
    }

    /// Whether the currently selected session is pinned (for the summary
    /// panel's marker); `false` when nothing is selected.
    pub fn is_selected_pinned(&self) -> bool {
        self.selected_row()
            .is_some_and(|row| self.pinned.contains(&row.id))
    }

    /// Whether the currently selected session is a brigade Director (for the
    /// summary panel's marker); `false` when nothing is selected.
    pub fn is_selected_director(&self) -> bool {
        self.selected_row()
            .is_some_and(|row| self.directors.contains(&row.id))
    }

    /// Selection index relative to the viewport — an item position within
    /// what [`Self::visible`] returns (for `ListState::select`), or `None`
    /// when the selection is scrolled out of view (or the list is empty).
    pub fn selected_in_viewport(&self) -> Option<usize> {
        if self.filtered.is_empty() {
            return None;
        }
        let display = self.display_sequence();
        let selected_idx = Self::display_line_of(&display, self.selected)?;
        if selected_idx < self.offset {
            return None;
        }
        let local = selected_idx - self.offset;
        let visible_items = self.items_fitting(&display, self.offset, self.viewport_height);
        (local < visible_items).then_some(local)
    }

    /// The display items currently visible in the viewport, top to bottom —
    /// real rows and (grouped view only) section headers (see [`ListLine`]/
    /// [`Self::display_sequence`]). A header is always one physical line; a
    /// row is [`ROW_LINES`] — the returned count already accounts for that
    /// (see [`Self::items_fitting`]), so the caller can render
    /// every item in order without doing its own height arithmetic. Which
    /// one (if any) is selected is reported separately by
    /// [`Self::selected_in_viewport`].
    pub fn visible(&self) -> Vec<ListLine<'_>> {
        let display = self.display_sequence();
        let count = self.items_fitting(&display, self.offset, self.viewport_height);
        let end = (self.offset + count).min(display.len());
        display[self.offset..end]
            .iter()
            .map(|line| match line {
                DisplayLine::Header { name, count } => ListLine::Header {
                    name: name.clone(),
                    count: *count,
                },
                DisplayLine::Row(k) => {
                    let row = &self.rows[self.filtered[*k]];
                    ListLine::Row(VisibleRow {
                        row,
                        pinned: self.pinned.contains(&row.id),
                        director: self.directors.contains(&row.id),
                        brigade_mark: self.brigade_marks.contains(&row.id),
                        request: self.request_rows.contains(&row.id),
                    })
                }
            })
            .collect()
    }
}

/// Rank `haystacks` against `query`, returning matching indices best-first.
///
/// Delegates to [`crate::search`] (nucleo smart-case fuzzy matching): an
/// empty query yields every index in the original order, otherwise only
/// matches are returned, best score first.
fn rank_indices(query: &str, haystacks: &[String]) -> Vec<usize> {
    crate::search::rank(query, haystacks)
        .into_iter()
        .map(|m| m.index)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Activity, AgeBucket, AgentKind};
    use std::path::PathBuf;
    use std::time::SystemTime;

    /// `Instant` has no stable constructor for an arbitrary value other than
    /// `now()` — this gives tests a concrete instant to seed the `now` they
    /// pass into `App`'s methods, without silencing `disallowed-methods` for
    /// the rest of this module. Not the clock access DISCIPLINE.md §3
    /// forbids: that's about production code reading the clock itself, not
    /// a test choosing its own fixed starting point.
    #[allow(clippy::disallowed_methods)]
    fn test_instant() -> Instant {
        Instant::now()
    }

    fn row(id: &str, title: &str, cwd: &str) -> SessionRow {
        SessionRow {
            id: id.to_string(),
            agent: AgentKind::ClaudeCode,
            title: (!title.is_empty()).then(|| title.to_string()),
            cwd: (!cwd.is_empty()).then(|| PathBuf::from(cwd)),
            dialog_open: false,
            activity: Activity::Idle(AgeBucket::Older),
            is_agent: false,
            preview: None,
            mtime: SystemTime::UNIX_EPOCH,
            size: 0,
            source_archived: false,
            archived: false,
        }
    }

    fn agent_row(id: &str, title: &str, cwd: &str) -> SessionRow {
        SessionRow {
            is_agent: true,
            ..row(id, title, cwd)
        }
    }

    fn numbered(count: usize) -> Vec<SessionRow> {
        (0..count)
            .map(|i| row(&format!("id{i}"), &format!("title {i}"), ""))
            .collect()
    }

    /// Session ids among the visible rows, in display order (headers
    /// skipped — most tests only care about the rows).
    fn ids(app: &App) -> Vec<String> {
        app.visible()
            .iter()
            .filter_map(|line| match line {
                ListLine::Row(r) => Some(r.row.id.clone()),
                ListLine::Header { .. } => None,
            })
            .collect()
    }

    /// Section header labels among the visible lines, in display order
    /// (rows skipped).
    fn headers(app: &App) -> Vec<String> {
        app.visible()
            .iter()
            .filter_map(|line| match line {
                ListLine::Header { name, .. } => Some(name.clone()),
                ListLine::Row(_) => None,
            })
            .collect()
    }

    /// Section headers among the visible lines, paired with their row count
    /// under the current filter, in display order.
    fn header_counts(app: &App) -> Vec<(String, usize)> {
        app.visible()
            .iter()
            .filter_map(|line| match line {
                ListLine::Header { name, count } => Some((name.clone(), *count)),
                ListLine::Row(_) => None,
            })
            .collect()
    }

    #[test]
    fn empty_query_keeps_all_in_order() {
        let mut app = App::new(numbered(3));
        app.set_viewport_height(10);
        assert_eq!(ids(&app), vec!["id0", "id1", "id2"]);
        assert_eq!(app.filtered_len(), 3);
    }

    #[test]
    fn filter_is_case_insensitive() {
        // A lowercase query matches case-insensitively (nucleo smart-case).
        let mut app = App::new(vec![
            row("a", "Apple pie", "/x"),
            row("b", "Banana bread", "/y"),
            row("c", "apple tart", "/z"),
        ]);
        app.set_viewport_height(10);
        app.enter_search();
        for c in "app".chars() {
            app.push_char(c);
        }
        let got = ids(&app);
        assert_eq!(got.len(), 2);
        assert!(got.contains(&"a".to_string()));
        assert!(got.contains(&"c".to_string()));
        assert_eq!(app.selected(), 0);
    }

    #[test]
    fn an_open_request_is_carried_by_the_directors_row_and_changes_nothing_else() {
        let mut app = App::new(vec![row("dir", "lead", ""), row("other", "other", "")]);
        app.set_viewport_height(20);
        let request_of = |app: &App, id: &str| {
            app.visible().into_iter().find_map(|line| match line {
                ListLine::Row(r) if r.row.id == id => Some(r.request),
                _ => None,
            })
        };
        assert_eq!(request_of(&app, "dir"), Some(false));
        app.set_request_rows(["dir".to_string()].into_iter().collect());
        assert_eq!(request_of(&app, "dir"), Some(true));
        assert_eq!(request_of(&app, "other"), Some(false));
        // A reload cannot lose it; the waiting sets are not touched by it.
        app.replace_rows(vec![row("dir", "lead", ""), row("other", "other", "")]);
        assert_eq!(request_of(&app, "dir"), Some(true));
        assert_eq!(app.listed_waiting_count(), 0);
        assert!(!app.is_waiting_id("dir"));
        app.set_request_rows(HashSet::new());
        assert_eq!(request_of(&app, "dir"), Some(false));
    }

    #[test]
    fn a_hosted_row_with_no_live_process_shows_live_and_nothing_else_is_changed() {
        let dormant = Activity::Idle(AgeBucket::Today);
        let with = |id: &str, activity: Activity| SessionRow {
            activity,
            ..row(id, id, "")
        };
        let mut app = App::new(vec![
            with("idle", dormant),
            with("away", dormant),
            with("busy", Activity::Busy),
            with("waiting", Activity::Waiting),
            with("live", Activity::Alive),
        ]);
        app.set_viewport_height(20);
        let activity_of = |app: &App, id: &str| {
            app.visible()
                .into_iter()
                .find_map(|line| match line {
                    ListLine::Row(r) if r.row.id == id => Some(r.row.activity),
                    _ => None,
                })
                .unwrap()
        };
        let hosted = ["idle", "busy", "waiting", "live"];
        app.set_hosted_ids(hosted.iter().map(|id| id.to_string()).collect());
        // A hosted session is not "no live process"; a session that is not hosted
        // keeps what the files say, and what a row already says stands.
        assert_eq!(activity_of(&app, "idle"), Activity::Alive);
        assert_eq!(activity_of(&app, "away"), dormant);
        assert_eq!(activity_of(&app, "busy"), Activity::Busy);
        assert_eq!(activity_of(&app, "waiting"), Activity::Waiting);
        assert_eq!(activity_of(&app, "live"), Activity::Alive);
        // A reported activity beats it, and a reload cannot lose it.
        app.set_reported_activity(
            [("idle".to_string(), Activity::Busy)].into_iter().collect(),
            HashSet::new(),
        );
        assert_eq!(activity_of(&app, "idle"), Activity::Busy);
        app.set_reported_activity(HashMap::new(), HashSet::new());
        app.replace_rows(vec![with("idle", dormant), with("away", dormant)]);
        assert_eq!(
            activity_of(&app, "idle"),
            Activity::Alive,
            "kept by a reload"
        );
        // The pane ends: the row has its own word back.
        app.set_hosted_ids(HashSet::new());
        assert_eq!(activity_of(&app, "idle"), dormant);
    }

    #[test]
    fn a_reported_activity_is_laid_over_the_list_and_survives_a_reload() {
        let mut app = App::new(vec![row("a", "A", ""), row("b", "B", "")]);
        app.set_viewport_height(20);
        let activity_of = |app: &App, id: &str| {
            app.visible()
                .into_iter()
                .find_map(|line| match line {
                    ListLine::Row(r) if r.row.id == id => Some(r.row.activity),
                    _ => None,
                })
                .unwrap()
        };
        assert_eq!(app.listed_waiting_count(), 0);

        app.set_reported_activity(
            [
                ("a".to_string(), Activity::Waiting),
                ("b".to_string(), Activity::Busy),
            ]
            .into_iter()
            .collect(),
            HashSet::new(),
        );
        assert_eq!(activity_of(&app, "a"), Activity::Waiting);
        assert_eq!(activity_of(&app, "b"), Activity::Busy);
        assert!(app.is_waiting_id("a") && app.is_listed_waiting_id("a"));
        assert_eq!(app.listed_waiting_count(), 1);

        // A reload brings the session files' own activity again; the overlay is
        // laid back over it.
        app.replace_rows(vec![row("a", "A", ""), row("b", "B", "")]);
        assert_eq!(activity_of(&app, "a"), Activity::Waiting);
        assert_eq!(app.listed_waiting_count(), 1);

        // Saying the same thing again changes nothing at all (no rebuild).
        let generation = app.listed_waiting_generation();
        app.set_reported_activity(
            [
                ("a".to_string(), Activity::Waiting),
                ("b".to_string(), Activity::Busy),
            ]
            .into_iter()
            .collect(),
            HashSet::new(),
        );
        assert_eq!(app.listed_waiting_generation(), generation);

        // Leaving a session out takes the overlay off it.
        app.set_reported_activity(
            [("b".to_string(), Activity::Busy)].into_iter().collect(),
            HashSet::new(),
        );
        assert_eq!(activity_of(&app, "a"), Activity::Idle(AgeBucket::Older));
        assert!(!app.is_waiting_id("a"));
        assert_eq!(app.listed_waiting_count(), 0);
    }

    #[test]
    fn row_for_id_finds_every_row_whatever_the_list_shows_and_follows_reloads_pins_and_reports() {
        let mut app = App::new(vec![
            row("a", "A", ""),
            row("b", "B", ""),
            row("c", "C", ""),
        ]);
        app.set_hidden_member_ids(["b".to_string()].into_iter().collect());
        for id in ["a", "b", "c"] {
            assert_eq!(app.row_for_id(id).map(|row| row.id.as_str()), Some(id));
        }
        assert!(app.row_for_id("zzz").is_none());

        // A reload drops one row and brings another.
        app.replace_rows(vec![row("c", "C", ""), row("d", "D", "")]);
        assert!(app.row_for_id("a").is_none() && app.row_for_id("b").is_none());
        assert_eq!(app.row_for_id("d").map(|row| row.id.as_str()), Some("d"));

        // Pinning reorders the rows; the lookup still lands on the right one.
        while app.selected_row().map(|row| row.id.as_str()) != Some("d") {
            app.select_next();
        }
        assert_eq!(app.toggle_pin(), Some(("d".to_string(), true)));
        assert_eq!(
            app.row_for_id("c").map(|row| row.title.clone()),
            Some(row("c", "C", "").title)
        );
        assert_eq!(
            app.row_for_id("d").map(|row| row.title.clone()),
            Some(row("d", "D", "").title)
        );

        // What a hosted pane reports is in the row it returns, and gone again.
        let reported = [("c".to_string(), Activity::Busy)].into_iter().collect();
        app.set_reported_activity(reported, HashSet::new());
        assert_eq!(
            app.row_for_id("c").map(|row| row.activity),
            Some(Activity::Busy)
        );
        assert_eq!(
            app.row_for_id("d").map(|row| row.activity),
            Some(Activity::Idle(AgeBucket::Older))
        );
        app.set_reported_activity(HashMap::new(), HashSet::new());
        assert_eq!(
            app.row_for_id("c").map(|row| row.activity),
            Some(Activity::Idle(AgeBucket::Older))
        );
    }

    #[test]
    fn a_dialog_open_row_is_waiting_everywhere_and_known_as_a_dialog_only_while_it_is_waiting() {
        let waiting_dialog = SessionRow {
            activity: Activity::Waiting,
            dialog_open: true,
            ..row("a", "A", "")
        };
        let waiting_question = SessionRow {
            activity: Activity::Waiting,
            ..row("b", "B", "")
        };
        // A stale flag on a row that is no longer waiting means nothing.
        let not_waiting = SessionRow {
            dialog_open: true,
            ..row("c", "C", "")
        };
        let mut app = App::new(vec![waiting_dialog, waiting_question, not_waiting]);
        assert_eq!(app.listed_waiting_count(), 2);
        assert!(app.is_waiting_id("a") && app.is_listed_waiting_id("a"));
        assert!(app.is_dialog_open_id("a"));
        assert!(!app.is_dialog_open_id("b") && !app.is_dialog_open_id("c"));
        // What a pane reported over the row replaces the whole picture.
        app.set_reported_activity(
            [("a".to_string(), Activity::Busy)].into_iter().collect(),
            HashSet::new(),
        );
        assert!(!app.is_dialog_open_id("a") && !app.is_waiting_id("a"));
        app.set_reported_activity(HashMap::new(), HashSet::new());
        assert!(app.is_dialog_open_id("a"));
    }

    #[test]
    fn a_search_leaves_the_listed_waiting_set_alone() {
        let mut waiting = row("waiting", "Waiting task", "");
        waiting.activity = Activity::Waiting;
        let mut app = App::new(vec![waiting, row("other", "Apple task", "")]);
        app.set_viewport_height(10);

        assert_eq!(app.listed_waiting_count(), 1);
        assert!(app.is_listed_waiting_id("waiting"));

        app.enter_search();
        for c in "app".chars() {
            app.push_char(c);
        }
        assert_eq!(ids(&app), vec!["other"]);
        assert_eq!(app.listed_waiting_count(), 1);
        assert!(app.is_listed_waiting_id("waiting"));
    }

    #[test]
    fn filter_preserves_order_on_score_ties() {
        // Identical prefix matches score equally, so the original (mtime)
        // order is preserved via the stable index tie-break.
        let mut app = App::new(vec![
            row("a", "match one", ""),
            row("b", "match two", ""),
            row("c", "match three", ""),
        ]);
        app.set_viewport_height(10);
        for c in "match".chars() {
            app.push_char(c);
        }
        assert_eq!(ids(&app), vec!["a", "b", "c"]);
    }

    #[test]
    fn filter_also_searches_cwd() {
        let mut app = App::new(vec![
            row("a", "one", "/work/alpha"),
            row("b", "two", "/work/beta"),
        ]);
        app.set_viewport_height(10);
        app.enter_search();
        for c in "beta".chars() {
            app.push_char(c);
        }
        assert_eq!(ids(&app), vec!["b"]);
    }

    #[test]
    fn backspace_and_clear_restore_matches() {
        let mut app = App::new(numbered(3));
        app.set_viewport_height(10);
        app.enter_search();
        app.push_char('t'); // "title N" all match
        assert_eq!(app.filtered_len(), 3);
        app.push_char('z'); // "titlez" matches nothing
        assert_eq!(app.filtered_len(), 0);
        app.backspace(); // back to "t"
        assert_eq!(app.filtered_len(), 3);
        app.push_char('z');
        app.exit_search();
        assert_eq!(app.filtered_len(), 3);
        assert_eq!(app.query(), "");
    }

    #[test]
    fn selection_clamps_at_both_ends() {
        let mut app = App::new(numbered(3));
        app.set_viewport_height(10);
        app.select_prev(); // already at top
        assert_eq!(app.selected(), 0);
        app.select_next();
        app.select_next();
        app.select_next(); // past the end
        assert_eq!(app.selected(), 2);
        app.select_last();
        assert_eq!(app.selected(), 2);
        app.select_first();
        assert_eq!(app.selected(), 0);
    }

    #[test]
    fn selection_on_empty_list_stays_zero() {
        let mut app = App::new(numbered(2));
        app.set_viewport_height(10);
        app.enter_search();
        for c in "nomatch".chars() {
            app.push_char(c);
        }
        assert_eq!(app.filtered_len(), 0);
        app.select_next();
        app.select_last();
        assert_eq!(app.selected(), 0);
        assert!(app.selected_row().is_none());
        assert_eq!(app.selected_in_viewport(), None);
    }

    #[test]
    fn scroll_window_follows_selection() {
        let mut app = App::new(numbered(10));
        app.set_viewport_height(3 * ROW_LINES);
        // Jump to the end: offset should reveal the last row.
        app.select_last();
        assert_eq!(app.selected(), 9);
        assert_eq!(app.selected_in_viewport(), Some(2)); // 9 - 7
        // Back to top.
        app.select_first();
        assert_eq!(app.selected_in_viewport(), Some(0));
        // Step down just past the viewport.
        for _ in 0..3 {
            app.select_next();
        }
        assert_eq!(app.selected(), 3);
        assert_eq!(app.selected_in_viewport(), Some(2)); // offset became 1
        assert_eq!(ids(&app), vec!["id1", "id2", "id3"]);
    }

    #[test]
    fn wheel_scroll_moves_offset_without_selection() {
        let mut app = App::new(numbered(10));
        app.set_viewport_height(3 * ROW_LINES);
        app.scroll(2);
        assert_eq!(app.selected(), 0); // selection unchanged
        assert_eq!(ids(&app), vec!["id2", "id3", "id4"]);
        // Cannot scroll past the end.
        app.scroll(100);
        assert_eq!(ids(&app), vec!["id7", "id8", "id9"]);
        // Nor before the start.
        app.scroll(-100);
        assert_eq!(ids(&app), vec!["id0", "id1", "id2"]);
    }

    #[test]
    fn page_navigation_moves_by_viewport_height() {
        let mut app = App::new(numbered(10));
        app.set_viewport_height(4 * ROW_LINES);
        app.page_down();
        assert_eq!(app.selected(), 4);
        app.page_down();
        assert_eq!(app.selected(), 8);
        app.page_down(); // clamps
        assert_eq!(app.selected(), 9);
        app.page_up();
        assert_eq!(app.selected(), 5);
    }

    #[test]
    fn double_click_activates_only_within_threshold_on_same_row() {
        let mut app = App::new(numbered(5));
        app.set_viewport_height(5 * ROW_LINES);
        let t0 = test_instant();

        // First click selects.
        assert_eq!(app.click(line_of(2), t0), Some(ClickOutcome::Selected));
        assert_eq!(app.selected(), 2);

        // Second quick click on the same row activates.
        let t1 = t0 + Duration::from_millis(200);
        assert_eq!(app.click(line_of(2), t1), Some(ClickOutcome::Activated));

        // The pair resets: a third quick click just selects again.
        let t2 = t1 + Duration::from_millis(50);
        assert_eq!(app.click(line_of(2), t2), Some(ClickOutcome::Selected));

        // A click on a different row never activates.
        let t3 = t2 + Duration::from_millis(50);
        assert_eq!(app.click(line_of(3), t3), Some(ClickOutcome::Selected));
        assert_eq!(app.selected(), 3);

        // Too slow: not a double click.
        let t4 = t3 + Duration::from_millis(500);
        assert_eq!(app.click(line_of(3), t4), Some(ClickOutcome::Selected));
    }

    // A pending click is keyed by session id, so a rebuild of the list under
    // the pointer neither ends it nor re-points it at whatever now sits there.

    /// The viewport line a row's first physical line sits on, in a list of
    /// plain (two-line) rows with no headers.
    fn line_of(row: usize) -> usize {
        row * ROW_LINES
    }

    #[test]
    fn overlay_sync_between_two_presses_keeps_the_pair_set_reported_activity() {
        let mut app = App::new(numbered(5));
        app.set_viewport_height(5 * ROW_LINES);
        let t0 = test_instant();

        assert_eq!(app.click(line_of(2), t0), Some(ClickOutcome::Selected));
        assert_eq!(app.selected_row().map(|row| row.id.as_str()), Some("id2"));

        // A value that merely differs from what `App` already holds (every
        // `numbered()` row starts `Activity::Idle(AgeBucket::Older)`).
        let mut reported = HashMap::new();
        reported.insert("id2".to_string(), Activity::Alive);
        app.set_reported_activity(reported, HashSet::new());

        // The overlay moved nothing: the row under the pointer is the same.
        assert_eq!(app.selected(), 2);
        assert_eq!(app.selected_row().map(|row| row.id.as_str()), Some("id2"));

        let t1 = t0 + Duration::from_millis(150);
        assert_eq!(app.click(line_of(2), t1), Some(ClickOutcome::Activated));
    }

    #[test]
    fn overlay_sync_between_two_presses_keeps_the_pair_set_hosted_ids() {
        let mut app = App::new(numbered(5));
        app.set_viewport_height(5 * ROW_LINES);
        let t0 = test_instant();

        assert_eq!(app.click(line_of(2), t0), Some(ClickOutcome::Selected));

        let mut hosted = HashSet::new();
        hosted.insert("id2".to_string());
        app.set_hosted_ids(hosted);

        assert_eq!(app.selected(), 2);
        assert_eq!(app.selected_row().map(|row| row.id.as_str()), Some("id2"));

        let t1 = t0 + Duration::from_millis(150);
        assert_eq!(app.click(line_of(2), t1), Some(ClickOutcome::Activated));
    }

    #[test]
    fn overlay_sync_between_two_presses_keeps_the_pair_set_brigade_marks() {
        let mut app = App::new(numbered(5));
        app.set_viewport_height(5 * ROW_LINES);
        let t0 = test_instant();

        assert_eq!(app.click(line_of(2), t0), Some(ClickOutcome::Selected));

        let mut marks = HashSet::new();
        marks.insert("id2".to_string());
        app.set_brigade_marks(marks);

        assert_eq!(app.selected(), 2);
        assert_eq!(app.selected_row().map(|row| row.id.as_str()), Some("id2"));

        let t1 = t0 + Duration::from_millis(150);
        assert_eq!(app.click(line_of(2), t1), Some(ClickOutcome::Activated));
    }

    #[test]
    fn reload_with_the_same_rows_between_two_presses_keeps_the_pair() {
        let mut app = App::new(numbered(5));
        app.set_viewport_height(5 * ROW_LINES);
        let t0 = test_instant();

        assert_eq!(app.click(line_of(2), t0), Some(ClickOutcome::Selected));
        app.replace_rows(numbered(5));

        let t1 = t0 + Duration::from_millis(150);
        assert_eq!(app.click(line_of(2), t1), Some(ClickOutcome::Activated));
    }

    #[test]
    fn reload_that_puts_another_session_under_the_pointer_does_not_pair() {
        let mut app = App::new(numbered(5));
        app.set_viewport_height(5 * ROW_LINES);
        let t0 = test_instant();

        assert_eq!(app.click(line_of(2), t0), Some(ClickOutcome::Selected));
        // id2 moves down one place; id3 now sits where the pointer is.
        app.replace_rows(vec![
            row("id0", "title 0", ""),
            row("id1", "title 1", ""),
            row("id3", "title 3", ""),
            row("id2", "title 2", ""),
            row("id4", "title 4", ""),
        ]);

        let t1 = t0 + Duration::from_millis(150);
        assert_eq!(app.click(line_of(2), t1), Some(ClickOutcome::Selected));
        assert_eq!(app.selected_row().map(|row| row.id.as_str()), Some("id3"));
    }

    #[test]
    fn reload_that_moves_the_pressed_session_pairs_where_it_now_is() {
        let mut app = App::new(numbered(5));
        app.set_viewport_height(5 * ROW_LINES);
        let t0 = test_instant();

        assert_eq!(app.click(line_of(2), t0), Some(ClickOutcome::Selected));
        // id2 jumps to the top, as a session that just got written to does.
        app.replace_rows(vec![
            row("id2", "title 2", ""),
            row("id0", "title 0", ""),
            row("id1", "title 1", ""),
            row("id3", "title 3", ""),
            row("id4", "title 4", ""),
        ]);

        let t1 = t0 + Duration::from_millis(150);
        assert_eq!(app.click(line_of(0), t1), Some(ClickOutcome::Activated));
        assert_eq!(app.selected_row().map(|row| row.id.as_str()), Some("id2"));
    }

    #[test]
    fn reload_that_removes_the_pressed_session_does_not_pair_with_its_successor() {
        let mut app = App::new(numbered(5));
        app.set_viewport_height(5 * ROW_LINES);
        let t0 = test_instant();

        assert_eq!(app.click(line_of(2), t0), Some(ClickOutcome::Selected));
        app.replace_rows(vec![
            row("id0", "title 0", ""),
            row("id1", "title 1", ""),
            row("id3", "title 3", ""),
            row("id4", "title 4", ""),
        ]);

        let t1 = t0 + Duration::from_millis(150);
        assert_eq!(app.click(line_of(2), t1), Some(ClickOutcome::Selected));
        assert_eq!(app.selected_row().map(|row| row.id.as_str()), Some("id3"));
    }

    #[test]
    fn a_press_on_another_session_ends_the_pending_pair() {
        let mut app = App::new(numbered(5));
        app.set_viewport_height(5 * ROW_LINES);
        let t0 = test_instant();

        assert_eq!(app.click(line_of(2), t0), Some(ClickOutcome::Selected));
        let t1 = t0 + Duration::from_millis(50);
        assert_eq!(app.click(line_of(3), t1), Some(ClickOutcome::Selected));
        // id2 is no longer pending, even though this is well inside the window.
        let t2 = t1 + Duration::from_millis(50);
        assert_eq!(app.click(line_of(2), t2), Some(ClickOutcome::Selected));
    }

    #[test]
    fn a_press_on_a_header_leaves_the_pending_pair_alone() {
        // Display sequence: [Header(Pinned), Row(pinned), Header(Ungrouped), ..].
        let mut app = App::new(vec![
            row("a", "A", ""),
            row("b", "B", ""),
            row("pinned", "P", ""),
        ])
        .with_pinned(["pinned".to_string()].into_iter().collect());
        app.set_viewport_height(4);
        let t0 = test_instant();

        assert_eq!(app.click(1, t0), Some(ClickOutcome::Selected));
        assert_eq!(app.click(0, t0 + Duration::from_millis(50)), None);
        assert_eq!(
            app.click(2, t0 + Duration::from_millis(150)),
            Some(ClickOutcome::Activated)
        );
    }

    #[test]
    fn click_past_last_row_is_ignored() {
        let mut app = App::new(numbered(2));
        app.set_viewport_height(5);
        assert_eq!(app.click(4, test_instant()), None);
    }

    /// Sets up 4 rows spanning 3 grouped-view sections (Pinned / "work" /
    /// Ungrouped), so the display sequence is:
    /// `[Header(Pinned), Row(id3), Header(work), Row(id1), Header(Ungrouped),
    /// Row(id0), Row(id2)]` — 7 display items for 4 rows, which as physical
    /// lines (a header is 1, a row is [`ROW_LINES`]) sit at: header 0, id3
    /// 1–2, header 3, id1 4–5, header 6, id0 7–8, id2 9–10.
    fn grouped_app_for_click_tests() -> App {
        let mut app = App::new(vec![
            row("id0", "zero", ""),
            row("id1", "one", ""),
            row("id2", "two", ""),
            row("id3", "three", ""),
        ])
        .with_pinned(["id3".to_string()].into_iter().collect())
        .with_groups(
            vec![(1, "work".to_string())],
            [("id1".to_string(), 1)].into_iter().collect(),
        );
        app.set_viewport_height(11);
        app
    }

    #[test]
    fn click_below_a_header_selects_the_right_session() {
        let mut app = grouped_app_for_click_tests();
        // Line 4 is Row(id1)'s first line, just below the "work" header.
        assert_eq!(app.click(4, test_instant()), Some(ClickOutcome::Selected));
        assert_eq!(app.selected_row().unwrap().id, "id1");
    }

    #[test]
    fn click_on_a_header_is_a_noop() {
        let mut app = grouped_app_for_click_tests();
        app.click(1, test_instant()); // select id3 first, as a baseline
        assert_eq!(app.selected_row().unwrap().id, "id3");

        // Line 3 is the "work" header, not a row.
        assert_eq!(app.click(3, test_instant()), None);
        // Selection untouched by the no-op click.
        assert_eq!(app.selected_row().unwrap().id, "id3");

        // Same for line 0, the "Pinned" header, and line 6, "Ungrouped".
        assert_eq!(app.click(0, test_instant()), None);
        assert_eq!(app.click(6, test_instant()), None);
        assert_eq!(app.selected_row().unwrap().id, "id3");
    }

    // --- two-line rows ----------------------------------------------------

    #[test]
    fn a_six_line_viewport_fits_three_rows() {
        let mut app = App::new(numbered(10));
        app.toggle_grouped_view(); // flat: no headers to complicate the count
        app.set_viewport_height(6);
        assert_eq!(ids(&app), vec!["id0", "id1", "id2"]);
    }

    #[test]
    fn two_line_rows_scroll_to_keep_the_selection_fully_visible() {
        let mut app = App::new(numbered(10));
        app.toggle_grouped_view();
        app.set_viewport_height(6); // 3 rows fit

        app.select_last();
        assert_eq!(app.selected_row().unwrap().id, "id9");
        assert_eq!(app.selected_in_viewport(), Some(2)); // bottom slot

        app.select_first();
        assert_eq!(app.selected_in_viewport(), Some(0));
    }

    #[test]
    fn two_line_rows_click_on_either_physical_line_selects_the_same_row() {
        let mut app = App::new(numbered(5));
        app.toggle_grouped_view();
        app.set_viewport_height(10); // all 5 rows (10 physical lines) fit

        // Spaced beyond DOUBLE_CLICK_INTERVAL: each click here is its own
        // pointer-down on a different physical line, not a double-click.
        let mut t = test_instant();
        let mut click_at = |app: &mut App, row: usize| {
            t += Duration::from_millis(500);
            app.click(row, t)
        };

        assert_eq!(click_at(&mut app, 0), Some(ClickOutcome::Selected));
        assert_eq!(app.selected_row().unwrap().id, "id0");
        assert_eq!(click_at(&mut app, 1), Some(ClickOutcome::Selected));
        assert_eq!(app.selected_row().unwrap().id, "id0"); // row 0's 2nd line

        assert_eq!(click_at(&mut app, 2), Some(ClickOutcome::Selected));
        assert_eq!(app.selected_row().unwrap().id, "id1");
        assert_eq!(click_at(&mut app, 3), Some(ClickOutcome::Selected));
        assert_eq!(app.selected_row().unwrap().id, "id1"); // row 1's 2nd line
    }

    /// 3 rows in 2 sections: display sequence `[Header(Pinned),
    /// Row(pinned), Header(Ungrouped), Row(a), Row(b)]`, physical weights
    /// `[1, 2, 1, 2, 2]`, 8 total. A viewport of 4 physical lines exactly
    /// fits `Header(Pinned) + Row(pinned) + Header(Ungrouped)` (1+2+1) —
    /// proof that a header (weight 1) and a row (weight 2) are counted by
    /// their own weight, not both assumed uniform.
    #[test]
    fn two_line_rows_account_for_header_weight_in_a_mixed_viewport() {
        let mut app = App::new(vec![
            row("a", "A", ""),
            row("b", "B", ""),
            row("pinned", "P", ""),
        ])
        .with_pinned(["pinned".to_string()].into_iter().collect());
        app.set_viewport_height(4);

        assert_eq!(ids(&app), vec!["pinned"]);
        assert_eq!(headers(&app), vec!["Pinned", "Ungrouped"]);

        // A click on either of "pinned"'s two physical lines selects it; the
        // headers immediately above/below stay non-selectable. Spaced beyond
        // DOUBLE_CLICK_INTERVAL so consecutive clicks on the same row don't
        // register as a double-click.
        let mut t = test_instant();
        let mut click_at = |app: &mut App, row: usize| {
            t += Duration::from_millis(500);
            app.click(row, t)
        };
        assert_eq!(click_at(&mut app, 0), None); // "Pinned" header
        assert_eq!(click_at(&mut app, 1), Some(ClickOutcome::Selected));
        assert_eq!(app.selected_row().unwrap().id, "pinned");
        assert_eq!(click_at(&mut app, 2), Some(ClickOutcome::Selected));
        assert_eq!(app.selected_row().unwrap().id, "pinned"); // 2nd line
        assert_eq!(click_at(&mut app, 3), None); // "Ungrouped" header

        // Selecting the last row scrolls so it's fully visible: "a" and "b"
        // (weight 2 each) exactly fill the 4-line budget bottom-anchored at
        // "b", so even the "Ungrouped" header above them scrolls off rather
        // than clipping "b"'s own second line off the bottom.
        app.select_last();
        assert_eq!(app.selected_row().unwrap().id, "b");
        assert_eq!(ids(&app), vec!["a", "b"]);
        assert_eq!(headers(&app), Vec::<String>::new());
        assert_eq!(app.selected_in_viewport(), Some(1));
    }

    #[test]
    fn replace_rows_preserves_selection_by_id_across_reorder() {
        let mut app = App::new(numbered(3)); // id0, id1, id2
        app.set_viewport_height(10);
        app.select_next(); // id1
        assert_eq!(app.selected_row().unwrap().id, "id1");

        // Reordered: id1 now comes first.
        app.replace_rows(vec![
            row("id1", "title 1", ""),
            row("id0", "title 0", ""),
            row("id2", "title 2", ""),
        ]);

        assert_eq!(app.selected_row().unwrap().id, "id1");
        assert_eq!(app.selected(), 0);
    }

    #[test]
    fn replace_rows_falls_back_to_the_top_when_the_selected_session_vanishes() {
        let mut app = App::new(numbered(3)); // id0, id1, id2
        app.set_viewport_height(10);
        app.select_next(); // id1

        app.replace_rows(vec![row("id0", "title 0", ""), row("id2", "title 2", "")]); // id1 gone

        assert_eq!(app.selected(), 0);
        assert_eq!(app.selected_row().unwrap().id, "id0");
    }

    #[test]
    fn replace_rows_with_no_matching_session_yields_an_empty_selection() {
        let mut app = App::new(numbered(3));
        app.set_viewport_height(10);
        app.select_next(); // id1

        app.replace_rows(Vec::new());

        assert_eq!(app.selected(), 0);
        assert!(app.selected_row().is_none());
    }

    #[test]
    fn replace_rows_clamps_scroll_when_the_list_shrinks() {
        let mut app = App::new(numbered(10));
        app.set_viewport_height(3 * ROW_LINES);
        app.select_last(); // id9, scrolled near the bottom

        // id9 no longer exists: selection falls back to the top, and the
        // viewport must not still be scrolled past the (now much shorter) end.
        app.replace_rows(numbered(3));

        assert_eq!(app.selected(), 0);
        assert_eq!(app.selected_in_viewport(), Some(0));
        assert_eq!(ids(&app), vec!["id0", "id1", "id2"]);
    }

    #[test]
    fn replace_rows_reapplies_the_current_query_without_changing_it() {
        let mut app = App::new(vec![row("a", "Alpha", ""), row("b", "Beta", "")]);
        app.set_viewport_height(10);
        app.enter_search();
        for c in "alpha".chars() {
            app.push_char(c);
        }
        assert_eq!(app.filtered_len(), 1);

        app.replace_rows(vec![
            row("a", "Alpha", ""),
            row("b", "Beta", ""),
            row("c", "Alpha 2", ""),
        ]);

        assert_eq!(app.query(), "alpha");
        assert_eq!(app.filtered_len(), 2);
    }

    #[test]
    fn with_pinned_sorts_pinned_sessions_first_preserving_group_order() {
        // id0, id1, id2 arrive in mtime-descending (i.e. incoming) order;
        // pinning id2 must move it to the front without disturbing the
        // relative order of the other two.
        let mut app = App::new(numbered(3));
        app.set_viewport_height(10);

        app = app.with_pinned(["id2".to_string()].into_iter().collect());

        assert_eq!(ids(&app), vec!["id2", "id0", "id1"]);
    }

    #[test]
    fn visible_reports_pinned_status_per_row() {
        let mut app = App::new(numbered(3));
        app.set_viewport_height(10);
        app = app.with_pinned(["id1".to_string()].into_iter().collect());
        app.toggle_grouped_view(); // flat: pinned/unpinned unrelated to sections

        let pinned_flags: Vec<bool> = app
            .visible()
            .iter()
            .filter_map(|line| match line {
                ListLine::Row(r) => Some(r.pinned),
                ListLine::Header { .. } => None,
            })
            .collect();
        // id1 sorted first (pinned), then id0, id2.
        assert_eq!(pinned_flags, vec![true, false, false]);
    }

    #[test]
    fn grouped_view_in_effect_reflects_the_current_display_mode() {
        let mut app = App::new(numbered(3)); // id0, id1, id2
        app.set_viewport_height(10);
        app = app.with_pinned(["id1".to_string()].into_iter().collect());

        // Grouped view is on by default and there are two sections
        // (Pinned, Ungrouped), so it's actually in effect — the renderer
        // (banto_tui::view) uses this to decide whether the pin marker's
        // column exists at all this frame (every pinned row's section is
        // "Pinned", so whenever this is true, no pin marker can ever
        // render).
        assert!(app.grouped_view_in_effect());

        // Flat view: never in effect.
        app.toggle_grouped_view();
        assert!(!app.grouped_view_in_effect());

        // Toggled back on, but an active search always flattens regardless
        // of the toggle.
        app.toggle_grouped_view();
        app.enter_search();
        app.push_char('i');
        assert!(!app.grouped_view_in_effect());
    }

    #[test]
    fn toggle_pin_moves_the_session_to_the_front_and_keeps_it_selected() {
        let mut app = App::new(numbered(3)); // id0, id1, id2
        app.set_viewport_height(10);
        app.select_next(); // id1

        let (id, now_pinned) = app.toggle_pin().unwrap();

        assert_eq!(id, "id1");
        assert!(now_pinned);
        assert_eq!(ids(&app), vec!["id1", "id0", "id2"]);
        // Still selected, just moved to its new (front) position.
        assert_eq!(app.selected(), 0);
        assert_eq!(app.selected_row().unwrap().id, "id1");
    }

    #[test]
    fn toggle_pin_twice_unpins_and_restores_original_order() {
        let mut app = App::new(numbered(3));
        app.set_viewport_height(10);
        app.select_next(); // id1

        let (_, first) = app.toggle_pin().unwrap();
        let (_, second) = app.toggle_pin().unwrap();

        assert!(first);
        assert!(!second);
        assert_eq!(ids(&app), vec!["id0", "id1", "id2"]);
    }

    #[test]
    fn toggle_pin_on_empty_list_returns_none() {
        let mut app = App::new(Vec::new());
        app.set_viewport_height(10);
        assert_eq!(app.toggle_pin(), None);
    }

    #[test]
    fn a_search_round_trip_clears_the_query() {
        let mut app = App::new(numbered(3));
        app.set_viewport_height(10);
        assert!(!app.is_searching());

        app.enter_search();
        assert!(app.is_searching());
        app.push_char('t');
        assert_eq!(app.query(), "t");

        app.exit_search();
        assert!(!app.is_searching());
        assert_eq!(app.query(), "");
        // Cleared query means the full list is back.
        assert_eq!(app.filtered_len(), 3);
    }

    #[test]
    fn query_cursor_moves_and_clamps_at_both_ends() {
        let mut app = App::new(numbered(1));
        app.enter_search();
        for c in "abc".chars() {
            app.push_char(c);
        }
        assert_eq!(app.query_cursor(), 3);

        app.move_cursor_right(); // already at the end
        assert_eq!(app.query_cursor(), 3);

        app.move_cursor_left();
        app.move_cursor_left();
        app.move_cursor_left();
        assert_eq!(app.query_cursor(), 0);

        app.move_cursor_left(); // already at the start
        assert_eq!(app.query_cursor(), 0);
    }

    #[test]
    fn push_char_inserts_at_the_cursor_not_always_at_the_end() {
        let mut app = App::new(numbered(1));
        app.enter_search();
        app.push_char('a');
        app.push_char('c');
        assert_eq!(app.query(), "ac");

        app.move_cursor_left(); // cursor between 'a' and 'c'
        app.push_char('b');

        assert_eq!(app.query(), "abc");
        assert_eq!(app.query_cursor(), 2); // right after the inserted 'b'
    }

    #[test]
    fn backspace_deletes_the_character_before_the_cursor_not_always_the_last_one() {
        let mut app = App::new(numbered(1));
        app.enter_search();
        for c in "abc".chars() {
            app.push_char(c);
        }
        app.move_cursor_left(); // cursor between 'b' and 'c'

        app.backspace(); // removes 'b'

        assert_eq!(app.query(), "ac");
        assert_eq!(app.query_cursor(), 1);
    }

    #[test]
    fn delete_forward_removes_the_character_at_the_cursor() {
        let mut app = App::new(numbered(1));
        app.enter_search();
        for c in "abc".chars() {
            app.push_char(c);
        }
        app.move_cursor_home();

        app.delete_forward(); // removes 'a'

        assert_eq!(app.query(), "bc");
        assert_eq!(app.query_cursor(), 0);
    }

    #[test]
    fn move_cursor_home_and_end_jump_to_the_respective_edges() {
        let mut app = App::new(numbered(1));
        app.enter_search();
        for c in "abc".chars() {
            app.push_char(c);
        }

        app.move_cursor_home();
        assert_eq!(app.query_cursor(), 0);

        app.move_cursor_end();
        assert_eq!(app.query_cursor(), 3);
    }

    #[test]
    fn a_query_of_only_spaces_neither_filters_nor_ungroups_the_list() {
        let mut app = App::new(vec![row("a", "Alpha", ""), row("b", "Beta", "")])
            .with_pinned(["b".to_string()].into_iter().collect());
        app.set_viewport_height(10);
        assert!(app.grouped_view_in_effect());

        app.enter_search();
        app.push_char(' ');
        app.push_char(' ');

        assert_eq!(app.filtered_len(), 2);
        assert!(app.grouped_view_in_effect());
    }

    #[test]
    fn hidden_count_reflects_the_current_query() {
        let mut app = App::new(vec![
            row("h1", "orange soda", ""),
            agent_row("a1", "orange fruit", ""),
            agent_row("a2", "apple pie", ""),
        ]);
        app.set_viewport_height(10);

        // No query: both agent rows count as hidden.
        assert_eq!(app.hidden_count(), 2);

        app.enter_search();
        for c in "orange".chars() {
            app.push_char(c);
        }
        // Only "orange fruit" (agent) matches "orange"; "apple pie" doesn't.
        assert_eq!(app.hidden_count(), 1);

        app.cycle_reveal();
        assert_eq!(app.hidden_count(), 0);
    }

    #[test]
    fn agent_sessions_are_hidden_by_default() {
        let mut app = App::new(vec![
            row("h1", "Human session", ""),
            agent_row("a1", "Agent session", ""),
        ]);
        app.set_viewport_height(10);

        assert_eq!(app.reveal(), Reveal::Ordinary);
        assert_eq!(app.total_len(), 2);
        assert_eq!(ids(&app), vec!["h1"]);
    }

    #[test]
    fn toggle_agent_filter_reveals_agent_sessions() {
        let mut app = App::new(vec![
            row("h1", "Human session", ""),
            agent_row("a1", "Agent session", ""),
        ]);
        app.set_viewport_height(10);

        assert_eq!(app.cycle_reveal(), Reveal::Hidden);
        assert_eq!(ids(&app), vec!["h1", "a1"]);

        // Archived is a further step in, not a different toggle, so the
        // agent row stays on screen through it.
        assert_eq!(app.cycle_reveal(), Reveal::Archived);
        assert_eq!(ids(&app), vec!["h1", "a1"]);

        assert_eq!(app.cycle_reveal(), Reveal::Ordinary);
        assert_eq!(ids(&app), vec!["h1"]);
    }

    #[test]
    fn restricted_agents_label_is_none_when_unset_or_explicitly_all() {
        assert_eq!(App::new(vec![]).restricted_agents_label(), None);
        assert_eq!(
            App::new(vec![])
                .with_enabled_agents(AgentKind::ALL.into_iter().collect())
                .restricted_agents_label(),
            None
        );
    }

    #[test]
    fn restricted_agents_label_names_a_narrower_set() {
        let app = App::new(vec![]).with_enabled_agents(BTreeSet::from([AgentKind::Codex]));
        assert_eq!(app.restricted_agents_label().as_deref(), Some("Codex"));
    }

    #[test]
    fn restricted_agents_label_is_none_when_every_kind_is_named_explicitly() {
        // Same outcome as the `all`/unset case, reached a different way
        // (naming every product individually rather than relying on the
        // `all` shorthand) — the check is "is every product enabled",
        // never "was the literal string `all` used".
        let app = App::new(vec![]).with_enabled_agents(BTreeSet::from([
            AgentKind::Codex,
            AgentKind::ClaudeCode,
            AgentKind::Agy,
        ]));
        assert_eq!(app.restricted_agents_label(), None);
    }

    #[test]
    fn with_enabled_agents_never_filters_rows() {
        let mut app = App::new(vec![row("h1", "Claude session", "")])
            .with_enabled_agents(BTreeSet::from([AgentKind::Codex]));
        app.set_viewport_height(10);
        // The row is already a Claude session (loaded before this setting
        // is even applied, in `discover_all`) — `with_enabled_agents` must
        // not re-filter it away a second time here.
        assert_eq!(app.total_len(), 1);
        assert_eq!(ids(&app), vec!["h1"]);
    }

    #[test]
    fn toggle_agent_filter_keeps_the_current_selection() {
        let mut app = App::new(vec![
            row("h1", "Human one", ""),
            row("h2", "Human two", ""),
            agent_row("a1", "Agent one", ""),
        ]);
        app.set_viewport_height(10);
        app.select_next(); // h2

        app.cycle_reveal();

        assert_eq!(app.selected_row().unwrap().id, "h2");
    }

    #[test]
    fn agent_filter_hides_matches_during_search_without_affecting_ranking() {
        let mut app = App::new(vec![
            row("h1", "match one", ""),
            agent_row("a1", "match two", ""),
        ]);
        app.set_viewport_height(10);
        for c in "match".chars() {
            app.push_char(c);
        }

        // The agent session matches the query too, but stays hidden.
        assert_eq!(ids(&app), vec!["h1"]);

        app.cycle_reveal();
        assert_eq!(ids(&app), vec!["h1", "a1"]);
    }

    #[test]
    fn opening_the_new_session_modal_seeds_deduped_recency_ordered_candidates() {
        // Rows arrive mtime-descending (newest first); "/a" repeats, so its
        // first (most recent) occurrence is what should survive the dedup.
        let mut app = App::new(vec![
            row("1", "one", "/a"),
            row("2", "two", "/b"),
            row("3", "three", "/a"),
        ]);
        app.set_viewport_height(10);

        app.open_new_session_modal();

        let Some(Modal::NewSession(state)) = app.modal() else {
            panic!("expected an open new-session modal");
        };
        assert_eq!(state.candidates(), vec!["/a", "/b"]);
        assert_eq!(state.input(), "");
    }

    #[test]
    fn new_session_modal_offers_agy_only_where_it_is_listable_and_enabled() {
        let cycle = |app: App| {
            let mut app = app;
            app.open_new_session_modal();
            let mut seen = vec![app.modal_new_session_agent()];
            for _ in 0..3 {
                app.modal_toggle_agent();
                seen.push(app.modal_new_session_agent());
            }
            seen
        };
        use AgentKind::{Agy, ClaudeCode, Codex};
        // Every product enabled, listable: the third key press reaches agy, the
        // fourth wraps to Claude.
        assert_eq!(
            cycle(App::new(vec![]).with_agy_listable(true)),
            [ClaudeCode, Codex, Agy, ClaudeCode]
        );
        // Not listable on this OS: never offered, enabled or not.
        assert_eq!(
            cycle(App::new(vec![])),
            [ClaudeCode, Codex, ClaudeCode, Codex]
        );
        // Listable but the `agents` setting leaves it out.
        assert_eq!(
            cycle(
                App::new(vec![])
                    .with_agy_listable(true)
                    .with_enabled_agents(BTreeSet::from([ClaudeCode, Codex]))
            ),
            [ClaudeCode, Codex, ClaudeCode, Codex]
        );
        // The setting takes a product out of the dialog, and the dialog starts on
        // the first that is left.
        assert_eq!(
            cycle(
                App::new(vec![])
                    .with_agy_listable(true)
                    .with_enabled_agents(BTreeSet::from([Codex]))
            ),
            [Codex, Codex, Codex, Codex]
        );
        assert_eq!(
            cycle(
                App::new(vec![])
                    .with_agy_listable(true)
                    .with_enabled_agents(BTreeSet::from([Codex, Agy]))
            ),
            [Codex, Agy, Codex, Agy]
        );
        assert_eq!(
            cycle(
                App::new(vec![])
                    .with_agy_listable(true)
                    .with_enabled_agents(BTreeSet::from([Agy]))
            ),
            [Agy, Agy, Agy, Agy]
        );
        // Nothing left to offer: not an empty dialog.
        assert_eq!(
            cycle(App::new(vec![]).with_enabled_agents(BTreeSet::from([Agy]))),
            [ClaudeCode, Codex, ClaudeCode, Codex]
        );
    }

    #[test]
    fn the_new_session_dialog_starts_on_default_agent_when_it_offers_it() {
        use AgentKind::{Agy, ClaudeCode, Codex};
        let cycle = |mut app: App| {
            app.set_viewport_height(10);
            app.open_new_session_modal();
            let mut seen = vec![app.modal_new_session_agent()];
            for _ in 0..3 {
                app.modal_toggle_agent();
                seen.push(app.modal_new_session_agent());
            }
            seen
        };
        let listable = || App::new(vec![]).with_agy_listable(true);
        // Set: it starts there, and the order it cycles in is the one it had.
        assert_eq!(
            cycle(listable().with_default_agent(Some(Codex))),
            [Codex, Agy, ClaudeCode, Codex]
        );
        assert_eq!(
            cycle(listable().with_default_agent(Some(Agy))),
            [Agy, ClaudeCode, Codex, Agy]
        );
        // Unset: the first offered.
        assert_eq!(
            cycle(listable().with_default_agent(None)),
            [ClaudeCode, Codex, Agy, ClaudeCode]
        );
        // Not offered on this OS.
        assert_eq!(
            cycle(App::new(vec![]).with_default_agent(Some(Agy))),
            [ClaudeCode, Codex, ClaudeCode, Codex]
        );
        // Left out by `agents`.
        assert_eq!(
            cycle(
                listable()
                    .with_enabled_agents(BTreeSet::from([Codex, Agy]))
                    .with_default_agent(Some(ClaudeCode))
            ),
            [Codex, Agy, Codex, Agy]
        );
    }

    #[test]
    fn new_session_modal_agent_defaults_to_claude_and_toggles_to_codex_and_back() {
        let mut app = App::new(vec![row("1", "one", "/a")]);
        app.set_viewport_height(10);
        app.open_new_session_modal();

        assert_eq!(app.modal_new_session_agent(), AgentKind::ClaudeCode);

        app.modal_toggle_agent();
        assert_eq!(app.modal_new_session_agent(), AgentKind::Codex);

        app.modal_toggle_agent();
        assert_eq!(app.modal_new_session_agent(), AgentKind::ClaudeCode);
    }

    #[test]
    fn modal_new_session_agent_defaults_to_claude_with_no_modal_open() {
        let app = App::new(vec![row("1", "one", "/a")]);
        assert_eq!(app.modal_new_session_agent(), AgentKind::ClaudeCode);
    }

    #[test]
    fn modal_toggle_agent_is_a_noop_for_a_confirm_only_modal() {
        let mut app = App::new(vec![row("1", "one", "/a")]);
        app.set_viewport_height(10);
        app.open_confirm_archive_modal();

        app.modal_toggle_agent(); // no text-input modal open
        assert_eq!(app.modal_new_session_agent(), AgentKind::ClaudeCode);
    }

    fn defaults() -> WorkerDefaults {
        WorkerDefaults {
            claude_model: "sonnet".to_string(),
            claude_effort: "high".to_string(),
            codex_model: "terra".to_string(),
            codex_effort: "medium".to_string(),
            agy_model: String::new(),
            agy_effort: String::new(),
        }
    }

    fn picker(app: &App) -> &WorkerAgentPickerState {
        match app.modal() {
            Some(Modal::WorkerAgentPicker(state)) => state,
            _ => panic!("expected the worker picker to be open"),
        }
    }

    #[test]
    fn worker_picker_opens_on_the_given_agent_with_that_agents_defaults() {
        let mut app = App::new(vec![]);
        app.open_worker_agent_modal(WorkerPickerFor::FormBrigade, AgentKind::Codex, defaults());
        let state = picker(&app);
        assert_eq!(state.agent(), AgentKind::Codex);
        assert_eq!(state.model_input(), "terra");
        assert_eq!(state.effort_input(), "medium");
        assert_eq!(state.purpose(), WorkerPickerFor::FormBrigade);
        assert_eq!(state.field(), WorkerPickerField::Model);

        app.open_worker_agent_modal(
            WorkerPickerFor::AddWorker,
            AgentKind::ClaudeCode,
            defaults(),
        );
        let state = picker(&app);
        assert_eq!(state.agent(), AgentKind::ClaudeCode);
        assert_eq!(state.model_input(), "sonnet");
        assert_eq!(state.effort_input(), "high");
        assert_eq!(state.purpose(), WorkerPickerFor::AddWorker);
    }

    #[test]
    fn the_worker_picker_offers_only_the_products_a_brigade_can_hold() {
        assert_eq!(
            worker_picker_agents(AgySupport::none()),
            [AgentKind::ClaudeCode, AgentKind::Codex]
        );
    }

    #[test]
    fn the_worker_picker_offers_agy_only_with_the_shell_fact() {
        assert!(!worker_picker_agents(AgySupport::none()).contains(&AgentKind::Agy));
        assert!(worker_picker_agents(AgySupport::worker_only(true)).contains(&AgentKind::Agy));
        let brigade = crate::config::BrigadeConfig {
            agy: crate::config::AgyBrigadeConfig {
                worker_model: "hydrogen".to_string(),
                worker_effort: "high".to_string(),
                ..Default::default()
            },
            ..Default::default()
        };
        let mut app = App::new(vec![]).with_agy_support(AgySupport::worker_only(true));
        app.open_worker_agent_modal(
            WorkerPickerFor::AddWorker,
            AgentKind::Codex,
            WorkerDefaults::of(&brigade),
        );
        app.modal_toggle_agent();
        assert_eq!(picker(&app).agent(), AgentKind::Agy);
        assert_eq!(picker(&app).model_input(), "hydrogen");
        assert_eq!(picker(&app).effort_input(), "high");
    }

    #[test]
    fn worker_picker_toggle_refills_model_and_effort_from_each_products_own_defaults() {
        let mut app = App::new(vec![]);
        app.open_worker_agent_modal(
            WorkerPickerFor::FormBrigade,
            AgentKind::ClaudeCode,
            defaults(),
        );
        app.modal_toggle_agent();
        let state = picker(&app);
        assert_eq!(state.agent(), AgentKind::Codex);
        assert_eq!(state.model_input(), "terra");
        assert_eq!(state.effort_input(), "medium");

        app.modal_toggle_agent();
        let state = picker(&app);
        assert_eq!(state.agent(), AgentKind::ClaudeCode);
        assert_eq!(state.model_input(), "sonnet");
        assert_eq!(state.effort_input(), "high");
    }

    #[test]
    fn worker_picker_toggle_discards_an_edit_to_either_field() {
        let mut app = App::new(vec![]);
        app.open_worker_agent_modal(
            WorkerPickerFor::FormBrigade,
            AgentKind::ClaudeCode,
            defaults(),
        );
        app.modal_push_char('!'); // edit the model while Claude is selected
        app.modal_complete_candidate(); // Tab: to the effort field
        app.modal_push_char('?'); // edit the effort too

        app.modal_toggle_agent(); // switch to Codex
        let state = picker(&app);
        assert_eq!(
            state.model_input(),
            "terra",
            "the Claude-side model edit must not leak into Codex's own default"
        );
        assert_eq!(
            state.effort_input(),
            "medium",
            "nor the effort edit into Codex's"
        );
        assert_eq!(
            state.field(),
            WorkerPickerField::Effort,
            "the cursor stays on the field it was on"
        );
        assert_eq!(state.cursor(), 6, "at the end of the refilled text");
    }

    #[test]
    fn worker_picker_empty_defaults_open_empty_fields() {
        let mut app = App::new(vec![]);
        app.open_worker_agent_modal(
            WorkerPickerFor::AddWorker,
            AgentKind::Codex,
            WorkerDefaults {
                claude_model: String::new(),
                claude_effort: String::new(),
                codex_model: String::new(),
                codex_effort: String::new(),
                agy_model: String::new(),
                agy_effort: String::new(),
            },
        );
        let state = picker(&app);
        assert_eq!((state.model_input(), state.effort_input()), ("", ""));
    }

    #[test]
    fn worker_picker_tab_and_up_down_move_between_the_two_fields_and_typing_goes_to_the_active_one()
    {
        let mut app = App::new(vec![]);
        app.open_worker_agent_modal(WorkerPickerFor::FormBrigade, AgentKind::Codex, defaults());
        app.modal_push_char('X'); // model field: "terraX"
        assert_eq!(picker(&app).model_input(), "terraX");
        assert_eq!(picker(&app).effort_input(), "medium");

        app.modal_complete_candidate(); // Tab
        assert_eq!(picker(&app).field(), WorkerPickerField::Effort);
        assert_eq!(picker(&app).cursor(), 6, "at the end of \"medium\"");
        app.modal_push_char('Y');
        assert_eq!(picker(&app).effort_input(), "mediumY");
        assert_eq!(
            picker(&app).model_input(),
            "terraX",
            "the other field is untouched"
        );

        app.modal_select_prev(); // Up
        assert_eq!(picker(&app).field(), WorkerPickerField::Model);
        app.modal_select_next(); // Down
        assert_eq!(picker(&app).field(), WorkerPickerField::Effort);
        app.modal_backspace();
        assert_eq!(picker(&app).effort_input(), "medium");
    }

    #[test]
    fn worker_picker_text_editing_moves_the_cursor_and_edits_in_place_in_each_field() {
        let mut app = App::new(vec![]);
        app.open_worker_agent_modal(
            WorkerPickerFor::FormBrigade,
            AgentKind::Codex,
            WorkerDefaults {
                codex_model: "gpt".to_string(),
                codex_effort: "hi".to_string(),
                ..defaults()
            },
        );
        assert_eq!(picker(&app).cursor(), 3); // at the end of the seeded "gpt"

        app.modal_cursor_left();
        app.modal_push_char('X');
        assert_eq!(picker(&app).model_input(), "gpXt");

        app.modal_complete_candidate();
        assert_eq!(picker(&app).cursor(), 2);
        app.modal_cursor_home();
        app.modal_push_char('o');
        app.modal_delete_forward();
        assert_eq!(picker(&app).effort_input(), "oi");
        assert_eq!(picker(&app).model_input(), "gpXt");
    }

    #[test]
    fn worker_defaults_read_each_products_model_and_effort_from_the_brigade_config() {
        let brigade = crate::config::BrigadeConfig {
            worker_model: "opus".to_string(),
            worker_effort: "low".to_string(),
            worker_model_codex: "gpt-9".to_string(),
            worker_effort_codex: String::new(),
            ..Default::default()
        };
        let defaults = WorkerDefaults::of(&brigade);
        assert_eq!(
            (
                defaults.claude_model.as_str(),
                defaults.claude_effort.as_str(),
                defaults.codex_model.as_str(),
                defaults.codex_effort.as_str()
            ),
            ("opus", "low", "gpt-9", "")
        );
    }

    #[test]
    fn modal_push_char_and_backspace_filter_and_restore_candidates() {
        let mut app = App::new(vec![
            row("1", "one", "/work/alpha"),
            row("2", "two", "/work/beta"),
        ]);
        app.set_viewport_height(10);
        app.open_new_session_modal();

        for c in "beta".chars() {
            app.modal_push_char(c);
        }
        let Some(Modal::NewSession(state)) = app.modal() else {
            panic!("expected an open new-session modal");
        };
        assert_eq!(state.candidates(), vec!["/work/beta"]);

        app.modal_backspace();
        app.modal_backspace();
        app.modal_backspace();
        app.modal_backspace();
        let Some(Modal::NewSession(state)) = app.modal() else {
            panic!("expected an open new-session modal");
        };
        assert_eq!(state.input(), "");
        assert_eq!(state.candidates(), vec!["/work/alpha", "/work/beta"]);
    }

    #[test]
    fn modal_push_char_inserts_at_the_cursor_not_always_at_the_end() {
        let mut app = App::new(vec![row("1", "one", "/work/alpha")]);
        app.set_viewport_height(10);
        app.open_new_session_modal();

        app.modal_push_char('a');
        app.modal_push_char('c');
        app.modal_cursor_left(); // cursor between 'a' and 'c'
        app.modal_push_char('b');

        let Some(Modal::NewSession(state)) = app.modal() else {
            panic!("expected an open new-session modal");
        };
        assert_eq!(state.input(), "abc");
        assert_eq!(state.cursor(), 2);
    }

    #[test]
    fn modal_delete_forward_removes_the_character_at_the_cursor() {
        let mut app = App::new(vec![row("1", "one", "/work/alpha")]);
        app.set_viewport_height(10);
        app.open_new_session_modal();
        for c in "abc".chars() {
            app.modal_push_char(c);
        }
        app.modal_cursor_home();

        app.modal_delete_forward(); // removes 'a'

        let Some(Modal::NewSession(state)) = app.modal() else {
            panic!("expected an open new-session modal");
        };
        assert_eq!(state.input(), "bc");
        assert_eq!(state.cursor(), 0);
    }

    #[test]
    fn modal_cursor_home_and_end_jump_to_the_respective_edges() {
        let mut app = App::new(vec![row("1", "one", "/work/alpha")]);
        app.set_viewport_height(10);
        app.open_new_session_modal();
        for c in "abc".chars() {
            app.modal_push_char(c);
        }

        app.modal_cursor_home();
        let Some(Modal::NewSession(state)) = app.modal() else {
            panic!("expected an open new-session modal");
        };
        assert_eq!(state.cursor(), 0);

        app.modal_cursor_end();
        let Some(Modal::NewSession(state)) = app.modal() else {
            panic!("expected an open new-session modal");
        };
        assert_eq!(state.cursor(), 3);
    }

    #[test]
    fn modal_cursor_left_right_move_the_text_cursor_independently_of_candidate_selection() {
        let mut app = App::new(vec![
            row("1", "one", "/work/alpha"),
            row("2", "two", "/work/beta"),
        ]);
        app.set_viewport_height(10);
        app.open_new_session_modal();
        for c in "wo".chars() {
            app.modal_push_char(c);
        }
        app.modal_select_next(); // highlight /work/beta
        let target_before = app.modal_new_session_target();

        app.modal_cursor_left();
        app.modal_cursor_left();

        assert_eq!(app.modal_new_session_target(), target_before);
        let Some(Modal::NewSession(state)) = app.modal() else {
            panic!("expected an open new-session modal");
        };
        assert_eq!(state.cursor(), 0);
    }

    #[test]
    fn modal_select_next_prev_clamps_within_candidates() {
        let mut app = App::new(vec![row("1", "one", "/a"), row("2", "two", "/b")]);
        app.set_viewport_height(10);
        app.open_new_session_modal();

        // A word (here, none yet) highlights the first candidate.
        assert_eq!(app.modal_new_session_target(), Some(PathBuf::from("/a")));

        app.modal_select_next();
        assert_eq!(app.modal_new_session_target(), Some(PathBuf::from("/b")));

        app.modal_select_next(); // clamps at the last candidate
        assert_eq!(app.modal_new_session_target(), Some(PathBuf::from("/b")));

        app.modal_select_prev();
        assert_eq!(app.modal_new_session_target(), Some(PathBuf::from("/a")));

        app.modal_select_prev(); // leaves the list: nothing typed, nothing to launch
        assert_eq!(app.modal_new_session_target(), None);

        app.modal_select_prev(); // and stays out
        assert_eq!(app.modal_new_session_target(), None);

        app.modal_select_next(); // Down enters at the first row
        assert_eq!(app.modal_new_session_target(), Some(PathBuf::from("/a")));
    }

    #[test]
    fn modal_new_session_target_falls_back_to_raw_input_when_nothing_matches() {
        let mut app = App::new(vec![row("1", "one", "/work/alpha")]);
        app.set_viewport_height(10);
        app.open_new_session_modal();

        for c in "/brand/new/path".chars() {
            app.modal_push_char(c);
        }

        let Some(Modal::NewSession(state)) = app.modal() else {
            panic!("expected an open new-session modal");
        };
        assert!(state.candidates().is_empty());
        assert_eq!(
            app.modal_new_session_target(),
            Some(PathBuf::from("/brand/new/path"))
        );
    }

    #[test]
    fn modal_new_session_target_is_none_with_empty_input_and_no_candidates() {
        let mut app = App::new(Vec::new());
        app.set_viewport_height(10);
        app.open_new_session_modal();

        assert_eq!(app.modal_new_session_target(), None);
    }

    #[test]
    fn close_modal_clears_it_and_modal_methods_become_noops() {
        let mut app = App::new(vec![row("1", "one", "/a")]);
        app.set_viewport_height(10);
        app.open_new_session_modal();
        assert!(app.modal().is_some());

        app.close_modal();
        assert!(app.modal().is_none());

        // No modal open: these must not panic and must do nothing.
        app.modal_push_char('x');
        app.modal_backspace();
        app.modal_delete_forward();
        app.modal_cursor_left();
        app.modal_cursor_right();
        app.modal_cursor_home();
        app.modal_cursor_end();
        app.modal_select_next();
        app.modal_select_prev();
        app.modal_complete_candidate();
        app.modal_set_error("ignored".to_string());
        assert_eq!(app.modal_new_session_target(), None);
        assert!(app.modal().is_none());
    }

    #[test]
    fn modal_complete_candidate_fills_the_input_with_the_highlighted_one() {
        let mut app = App::new(vec![row("1", "one", "/work/alpha")]);
        app.set_viewport_height(10);
        app.open_new_session_modal();
        app.modal_push_char('a');

        app.modal_complete_candidate();

        let Some(Modal::NewSession(state)) = app.modal() else {
            panic!("expected an open new-session modal");
        };
        // A directory to keep typing into, in the row's own style: the input was
        // a word with no separator of its own.
        assert_eq!(state.input(), "/work/alpha/");
    }

    #[test]
    fn modal_complete_candidate_leaves_the_input_alone_when_nothing_is_highlighted_and_asks_for_the_parent()
     {
        let mut app = App::new(vec![row("1", "one", "/work/alpha")]);
        app.set_viewport_height(10);
        app.open_new_session_modal();
        for c in "/nonexistent".chars() {
            app.modal_push_char(c);
        }

        let asked = app.modal_complete_candidate();

        // The disk, not the remembered cwds, is what Tab completes a typed path
        // from, and it is asked for the parent only.
        assert_eq!(asked, Some(PathBuf::from("/")));
        let Some(Modal::NewSession(state)) = app.modal() else {
            panic!("expected an open new-session modal");
        };
        assert_eq!(state.input(), "/nonexistent");
    }

    // --- new-session path completion -----------------------------------------

    /// One platform's way of writing the same places, so every behaviour below is
    /// checked against both rule sets on whatever host the tests run on.
    struct Dialect {
        rules: PathRules,
        root: &'static str,
        sep: char,
    }

    const UNIX_DIALECT: Dialect = Dialect {
        rules: PathRules::UNIX,
        root: "",
        sep: '/',
    };
    const WINDOWS_DIALECT: Dialect = Dialect {
        rules: PathRules::WINDOWS,
        root: "C:",
        sep: '\\',
    };

    /// The behaviours below go through `Path::components`, which is the host's, so
    /// each is checked with the spelling of the platform it runs on. What is purely
    /// text (what a path is, where it is cut, what is matched) is checked for both
    /// platforms in `path_completion`.
    fn native_dialect() -> Dialect {
        if cfg!(windows) {
            WINDOWS_DIALECT
        } else {
            UNIX_DIALECT
        }
    }

    impl Dialect {
        /// `"/work/alpha"` as this platform spells it.
        fn p(&self, path: &str) -> String {
            format!("{}{}", self.root, path.replace('/', &self.sep.to_string()))
        }

        fn state(&self, home: Option<&str>, cwds: &[&str]) -> NewSessionState {
            let rows: Vec<SessionRow> = cwds
                .iter()
                .enumerate()
                .map(|(i, cwd)| row(&i.to_string(), "t", &self.p(cwd)))
                .collect();
            NewSessionState::new(
                &rows,
                home.map(|h| PathBuf::from(self.p(h))),
                self.rules,
                vec![AgentKind::ClaudeCode, AgentKind::Codex],
                None,
            )
        }
    }

    fn type_text(state: &mut NewSessionState, text: &str) {
        for c in text.chars() {
            state.push_char(c);
        }
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_word_highlights_the_first_remembered_cwd_and_a_path_highlights_nothing() {
        let d = native_dialect();
        let mut state = d.state(None, &["/work/alpha", "/work/beta"]);
        assert_eq!(state.selected(), Some(0), "an empty line, as it always was");

        type_text(&mut state, "wor");
        assert_eq!(state.selected(), Some(0));
        assert_eq!(state.target(), Some(PathBuf::from(d.p("/work/alpha"))));

        let mut state = d.state(None, &["/work/alpha", "/work/beta"]);
        type_text(&mut state, &d.p("/work/"));
        assert_eq!(
            state.candidates().len(),
            2,
            "still filtered by what is typed"
        );
        assert_eq!(state.selected(), None, "{}", d.p("/work/"));
        // Enter launches the typed path, not a row that contains it.
        assert_eq!(state.target(), Some(PathBuf::from(d.p("/work"))));
    }

    #[test]
    fn down_enters_the_list_and_up_from_the_first_row_leaves_it() {
        let d = native_dialect();
        let mut state = d.state(None, &["/work/alpha", "/work/beta"]);
        type_text(&mut state, &d.p("/work"));
        assert_eq!(state.selected(), None);

        state.move_selection(-1);
        assert_eq!(state.selected(), None, "Up from nothing stays out");
        state.move_selection(1);
        assert_eq!(state.selected(), Some(0));
        assert_eq!(state.target(), Some(PathBuf::from(d.p("/work/alpha"))));
        state.move_selection(1);
        state.move_selection(1);
        assert_eq!(state.selected(), Some(1), "stops at the last row");
        state.move_selection(-1);
        state.move_selection(-1);
        assert_eq!(state.selected(), None);
        assert_eq!(state.target(), Some(PathBuf::from(d.p("/work"))));
    }

    #[test]
    fn tab_on_a_highlighted_row_fills_it_as_a_directory_and_nothing_is_highlighted() {
        let d = native_dialect();
        let mut state = d.state(None, &["/work/alpha", "/work/beta", "/work/gamma"]);
        type_text(&mut state, "w");
        state.move_selection(1);
        assert_eq!(state.selected(), Some(1));

        assert_eq!(state.tab(), None, "a row needs no disk");

        assert_eq!(state.input(), format!("{}{}", d.p("/work/beta"), d.sep));
        // Not back on the first row, and not on any: the line is a path now.
        assert_eq!(state.selected(), None);
        // The rows follow the new text at once, not at the next keystroke.
        assert_eq!(state.candidates(), vec![d.p("/work/beta")]);
        // Enter right after the fill launches the directory the row named.
        assert_eq!(state.target(), Some(PathBuf::from(d.p("/work/beta"))));
        // And another Tab lists what is in it, as a shell would.
        assert_eq!(state.tab(), Some(PathBuf::from(d.p("/work/beta"))));
    }

    #[test]
    fn a_remembered_root_is_not_given_a_second_separator() {
        let d = native_dialect();
        let mut state = d.state(None, &[]);
        state.candidates = vec![d.p("/")];
        state.refilter();
        assert_eq!(state.selected(), Some(0));

        assert_eq!(state.tab(), None);

        assert_eq!(state.input(), d.p("/"));
    }

    #[test]
    fn a_lone_tilde_with_no_home_is_left_alone_by_tab() {
        let d = native_dialect();
        let mut state = d.state(None, &[]);
        type_text(&mut state, "~");

        assert_eq!(state.tab(), None, "there is no home to list");

        assert_eq!(state.input(), "~");
        assert_eq!(state.selected(), None);
        assert_eq!(state.target(), Some(PathBuf::from("~")));
        // Further typing is still just a name.
        type_text(&mut state, &format!("{}x", d.sep));
        assert_eq!(state.input(), format!("~{}x", d.sep));
    }

    #[test]
    fn tab_with_nothing_highlighted_asks_for_the_parent_and_the_answer_fills_the_shared_prefix() {
        let d = native_dialect();
        let mut state = d.state(None, &[]);
        type_text(&mut state, &d.p("/work/pro"));

        let asked = state.tab();
        assert_eq!(asked, Some(PathBuf::from(d.p("/work"))));
        assert_eq!(
            state.candidates().len(),
            0,
            "rows come only after the answer"
        );

        state.listed(
            &PathBuf::from(d.p("/work")),
            names(&["Projects", "projects-old", "other"]),
        );
        // Shared prefix, in the on-disk spelling of the first match.
        assert_eq!(state.input(), d.p("/work/Projects"));
        assert_eq!(state.selected(), None);
        // Both still match what is typed now, shown in the spelling typed.
        assert_eq!(
            state.candidates(),
            vec![d.p("/work/Projects"), d.p("/work/projects-old")]
        );
    }

    #[test]
    fn a_single_match_is_completed_with_a_trailing_separator_and_its_rows_go() {
        let d = native_dialect();
        let mut state = d.state(None, &[]);
        type_text(&mut state, &d.p("/work/al"));
        let dir = state.tab().unwrap();
        state.listed(&dir, names(&["alpha", "beta"]));

        assert_eq!(state.input(), format!("{}{}", d.p("/work/alpha"), d.sep));
        // The directory part changed, so the listing is no longer this input's.
        assert!(state.candidates().is_empty());
        assert_eq!(state.selected(), None);
    }

    #[test]
    fn the_separator_the_operator_typed_is_the_one_added() {
        let d = &WINDOWS_DIALECT;
        let mut state = d.state(None, &[]);
        type_text(&mut state, "C:/work/al");
        let dir = state.tab().unwrap();
        state.listed(&dir, names(&["alpha"]));
        assert_eq!(state.input(), "C:/work/alpha/");
    }

    #[test]
    fn typing_on_within_a_component_narrows_without_asking_again_and_a_new_parent_drops_the_listing()
     {
        let d = native_dialect();
        let mut state = d.state(None, &[]);
        type_text(&mut state, &d.p("/work/"));
        let dir = state.tab().unwrap();
        state.listed(&dir, names(&["alpha", "alpine", "beta"]));
        // Nothing in common with the empty fragment, so nothing was written.
        assert_eq!(state.input(), d.p("/work/"));
        assert_eq!(state.candidates().len(), 3);

        type_text(&mut state, "al");
        assert_eq!(
            state.candidates(),
            vec![d.p("/work/alpha"), d.p("/work/alpine")]
        );
        assert_eq!(
            state.selected(),
            None,
            "rows Tab brought up are not highlighted"
        );

        // The same directory: the next Tab uses the listing it holds.
        assert_eq!(state.tab(), None);
        assert_eq!(state.input(), d.p("/work/alp"));

        // Another directory: the listing is dropped, and Tab asks again.
        type_text(&mut state, &format!("ha{}x", d.sep));
        assert!(state.candidates().is_empty());
        assert_eq!(
            state.tab(),
            Some(PathBuf::from(d.p("/work/alpha"))),
            "{}",
            state.input()
        );
    }

    #[test]
    fn an_answer_nobody_asked_for_or_for_another_directory_is_dropped() {
        let d = native_dialect();
        let mut state = d.state(None, &[]);
        type_text(&mut state, &d.p("/work/al"));
        // Nothing asked yet.
        state.listed(&PathBuf::from(d.p("/work")), names(&["alpha"]));
        assert_eq!(state.input(), d.p("/work/al"));

        let dir = state.tab().unwrap();
        // The operator moved on to another directory while the disk answered.
        type_text(&mut state, &format!("pha{}", d.sep));
        state.listed(&dir, names(&["alpha"]));
        assert_eq!(state.input(), format!("{}{}", d.p("/work/alpha"), d.sep));
        assert!(state.candidates().is_empty());

        // An answer for some other directory than the one asked.
        let mut state = d.state(None, &[]);
        type_text(&mut state, &d.p("/work/al"));
        state.tab().unwrap();
        state.listed(&PathBuf::from(d.p("/other")), names(&["alpha"]));
        assert_eq!(state.input(), d.p("/work/al"));
    }

    #[test]
    fn an_answer_for_the_same_directory_is_taken_even_if_the_last_component_moved_on() {
        let d = native_dialect();
        let mut state = d.state(None, &[]);
        type_text(&mut state, &d.p("/work/a"));
        let dir = state.tab().unwrap();
        type_text(&mut state, "l");
        state.listed(&dir, names(&["alpha", "beta"]));
        assert_eq!(state.input(), format!("{}{}", d.p("/work/alpha"), d.sep));
    }

    #[test]
    fn a_completion_from_disk_never_lights_up_a_remembered_cwd() {
        let d = native_dialect();
        // A word with no remembered match: nothing highlighted, then the disk
        // completes it. Enter must still mean what is typed.
        let mut state = d.state(None, &["/work/alpha"]);
        type_text(&mut state, "zz");
        assert_eq!(state.selected(), None);
        let dir = state.tab().unwrap();
        assert_eq!(dir, PathBuf::from("."));
        state.listed(&dir, names(&["zzz-dir"]));
        assert_eq!(state.input(), format!("zzz-dir{}", d.sep));
        assert_eq!(state.selected(), None);
    }

    #[test]
    fn a_home_tilde_completes_from_the_home_and_stays_as_typed() {
        let d = native_dialect();
        let home = PathBuf::from(d.p("/h/me"));
        let mut state = d.state(Some("/h/me"), &[]);
        type_text(&mut state, "~");
        assert!(state.path_like());

        assert_eq!(state.tab(), Some(home.clone()));
        state.listed(&home, names(&["Projects", "Photos", "bin"]));
        // Several names, nothing shared by all of them: the home is entered
        // and the rows say what is in it, in the spelling typed.
        assert_eq!(state.input(), format!("~{}", d.sep));
        assert_eq!(
            state.candidates(),
            vec![
                format!("~{}bin", d.sep),
                format!("~{}Photos", d.sep),
                format!("~{}Projects", d.sep)
            ]
        );

        type_text(&mut state, "pro");
        let launch = home.join("Projects");
        assert_eq!(state.candidates(), vec![format!("~{}Projects", d.sep)]);
        assert_eq!(state.tab(), None);
        assert_eq!(state.input(), format!("~{}Projects{}", d.sep, d.sep));
        // The line keeps `~`; what is launched is the resolved directory.
        assert_eq!(state.target(), Some(launch));
    }

    #[test]
    fn a_highlighted_row_brought_up_by_tab_is_launched_resolved() {
        let d = native_dialect();
        let home = PathBuf::from(d.p("/h/me"));
        let mut state = d.state(Some("/h/me"), &[]);
        type_text(&mut state, &format!("~{}p", d.sep));
        let dir = state.tab().unwrap();
        state.listed(&dir, names(&["Projects", "photos"]));
        assert_eq!(state.candidates().len(), 2);

        state.move_selection(1);
        assert_eq!(state.target(), Some(home.join("photos")));
        // Tab then writes the row as typed, as a directory. The rows Tab brought
        // up belonged to the directory part that is now gone.
        assert_eq!(state.tab(), None);
        assert_eq!(state.input(), format!("~{}photos{}", d.sep, d.sep));
        assert_eq!(state.selected(), None);
        assert!(state.candidates().is_empty());
        assert_eq!(state.target(), Some(home.join("photos")));
        assert_eq!(state.tab(), Some(home.join("photos")));
    }

    #[test]
    fn without_a_home_a_tilde_is_launched_as_typed() {
        let d = native_dialect();
        let mut state = d.state(None, &[]);
        type_text(&mut state, &format!("~{}x", d.sep));
        assert_eq!(state.target(), Some(PathBuf::from(format!("~{}x", d.sep))));
    }

    #[test]
    fn the_history_filter_uses_the_resolved_text() {
        let d = native_dialect();
        let mut state = d.state(Some("/h/me"), &["/h/me/proj", "/work/proj"]);
        type_text(&mut state, &format!("~{}pr", d.sep));
        assert_eq!(state.candidates(), vec![d.p("/h/me/proj")]);
    }

    #[test]
    fn a_trailing_separator_does_not_change_what_is_launched() {
        let d = native_dialect();
        let mut state = d.state(None, &[]);
        type_text(&mut state, &format!("{}{}", d.p("/work/alpha"), d.sep));
        let plain = d.state(None, &[]);
        let mut plain = plain;
        type_text(&mut plain, &d.p("/work/alpha"));
        assert_eq!(state.target(), plain.target());
    }

    #[test]
    fn a_windows_double_backslash_with_no_host_asks_the_disk_nothing() {
        let d = &WINDOWS_DIALECT;
        let mut state = d.state(None, &[]);
        type_text(&mut state, "\\\\");
        assert!(state.path_like());
        assert_eq!(state.tab(), None);
    }

    #[test]
    fn editing_clears_the_error_and_a_completion_does_too() {
        let d = native_dialect();
        let mut state = d.state(None, &[]);
        type_text(&mut state, &d.p("/work/al"));
        state.error = Some("x is not a directory".to_string());
        let dir = state.tab().unwrap();
        state.listed(&dir, names(&["alpha"]));
        assert_eq!(state.error(), None);
    }

    #[test]
    fn modal_set_error_is_cleared_by_further_editing() {
        let mut app = App::new(vec![row("1", "one", "/work/alpha")]);
        app.set_viewport_height(10);
        app.open_new_session_modal();

        app.modal_set_error("not a directory".to_string());
        let Some(Modal::NewSession(state)) = app.modal() else {
            panic!("expected an open new-session modal");
        };
        assert_eq!(state.error(), Some("not a directory"));

        app.modal_push_char('x');
        let Some(Modal::NewSession(state)) = app.modal() else {
            panic!("expected an open new-session modal");
        };
        assert_eq!(state.error(), None);
    }

    #[test]
    fn is_selected_pinned_reflects_the_current_selection() {
        let mut app = App::new(vec![row("a", "Alpha", ""), row("b", "Beta", "")]);
        app.set_viewport_height(10);
        assert!(!app.is_selected_pinned());

        app = app.with_pinned(["a".to_string()].into_iter().collect());
        assert!(app.is_selected_pinned()); // "a" sorted first (pinned)

        app.select_next();
        assert!(!app.is_selected_pinned()); // now on "b", unpinned
    }

    #[test]
    fn is_selected_pinned_is_false_with_nothing_selected() {
        let app = App::new(Vec::new());
        assert!(!app.is_selected_pinned());
    }

    #[test]
    fn hidden_member_ids_are_excluded_from_filtered_but_still_resolve_by_id() {
        let mut app = App::new(numbered(3)); // id0, id1, id2
        app.set_viewport_height(10);

        app = app.with_hidden_member_ids(["id1".to_string()].into_iter().collect());

        assert_eq!(ids(&app), vec!["id0", "id2"]);
        // Still resolvable by id (e.g. to stage its brigade), just not listed.
        assert!(app.row_for_id("id1").is_some());
    }

    #[test]
    fn set_hidden_member_ids_updates_the_filter_after_a_reload() {
        let mut app = App::new(numbered(2)); // id0, id1
        app.set_viewport_height(10);
        assert_eq!(ids(&app), vec!["id0", "id1"]);

        app.set_hidden_member_ids(["id0".to_string()].into_iter().collect());
        assert_eq!(ids(&app), vec!["id1"]);

        // Un-hiding (e.g. the brigade was disbanded, or a Goinkyo dismissed)
        // brings it back.
        app.set_hidden_member_ids(HashSet::new());
        assert_eq!(ids(&app), vec!["id0", "id1"]);
    }

    #[test]
    fn is_selected_director_reflects_the_current_selection() {
        let mut app = App::new(vec![row("a", "Alpha", ""), row("b", "Beta", "")]);
        app.set_viewport_height(10);
        assert!(!app.is_selected_director());

        app = app.with_directors(["a".to_string()].into_iter().collect());
        assert!(app.is_selected_director());

        app.select_next();
        assert!(!app.is_selected_director()); // now on "b", not a director
    }

    #[test]
    fn visible_reports_director_status_per_row() {
        let mut app = App::new(numbered(3));
        app.set_viewport_height(10);
        app = app.with_directors(["id1".to_string()].into_iter().collect());
        app.toggle_grouped_view(); // flat: directors unrelated to sections

        let director_flags: Vec<bool> = app
            .visible()
            .iter()
            .filter_map(|line| match line {
                ListLine::Row(r) => Some(r.director),
                ListLine::Header { .. } => None,
            })
            .collect();
        assert_eq!(director_flags, vec![false, true, false]);
    }

    fn archived_row(id: &str, title: &str) -> SessionRow {
        SessionRow {
            archived: true,
            ..row(id, title, "")
        }
    }

    #[test]
    fn archived_rows_appear_only_at_the_last_step_of_the_cycle() {
        let mut app = App::new(vec![
            row("h1", "Human session", ""),
            agent_row("a1", "Agent session", ""),
            archived_row("z1", "Buried session"),
        ]);
        app.set_viewport_height(10);

        assert_eq!(ids(&app), vec!["h1"]);
        assert_eq!(app.cycle_reveal(), Reveal::Hidden);
        assert_eq!(
            ids(&app),
            vec!["h1", "a1"],
            "what banto hid comes back first; what the operator buried does not"
        );
        assert_eq!(app.cycle_reveal(), Reveal::Archived);
        assert_eq!(ids(&app), vec!["h1", "a1", "z1"]);
        assert_eq!(app.cycle_reveal(), Reveal::Ordinary);
        assert_eq!(ids(&app), vec!["h1"]);
    }

    #[test]
    fn the_hidden_count_is_always_answerable_by_pressing_a_again() {
        // The rule: it counts rows the current level hides that some further
        // level reveals. A number that included rows no key can reach would
        // send the operator hunting for a reveal that does not exist.
        let mut app = App::new(vec![
            row("h1", "Human session", ""),
            agent_row("a1", "Agent session", ""),
            archived_row("z1", "Buried session"),
        ]);
        app.set_viewport_height(10);

        assert_eq!(app.hidden_count(), 2, "the agent row and the buried one");
        app.cycle_reveal();
        assert_eq!(app.hidden_count(), 1, "only the buried one is left");
        app.cycle_reveal();
        assert_eq!(app.hidden_count(), 0);
    }

    #[test]
    fn nothing_archived_on_screen_means_nothing_to_say_about_restoring() {
        let mut app = App::new(vec![
            row("h1", "Human session", ""),
            archived_row("z1", "Buried session"),
        ]);
        app.set_viewport_height(10);

        assert!(!app.any_archived_visible());
        app.cycle_reveal();
        assert!(
            !app.any_archived_visible(),
            "still not revealed at this step"
        );
        app.cycle_reveal();
        assert!(app.any_archived_visible());
    }

    #[test]
    fn a_query_that_matches_nothing_buried_hides_the_restore_hint_again() {
        // `any_archived_visible` reads the filtered set, not the roster: at
        // the archived level with a query that excludes every buried row,
        // `D` has nothing to act on and the hint would be noise.
        let mut app = App::new(vec![
            row("h1", "Human session", ""),
            archived_row("z1", "Buried session"),
        ]);
        app.set_viewport_height(10);
        app.cycle_reveal();
        app.cycle_reveal();
        assert!(app.any_archived_visible());

        app.enter_search();
        for c in "Human".chars() {
            app.push_char(c);
        }

        assert!(!app.any_archived_visible());
    }

    #[test]
    fn open_confirm_disband_modal_captures_the_brigade() {
        let mut app = App::new(vec![row("dir", "Director", "")]);
        app.set_viewport_height(10);

        app.open_confirm_disband_modal(7, "Director".to_string());

        let Some(Modal::ConfirmDisband { brigade_id, name }) = app.modal() else {
            panic!("expected an open disband-confirm modal");
        };
        assert_eq!(*brigade_id, 7);
        assert_eq!(name, "Director");
    }

    #[test]
    fn close_modal_dismisses_the_disband_confirm() {
        let mut app = App::new(Vec::new());
        app.open_confirm_disband_modal(1, "cell".to_string());
        app.close_modal();
        assert!(app.modal().is_none());
    }

    #[test]
    fn accepts_text_input_truth_table_across_the_search_box_and_modals() {
        // The list, no modal: not accepting text.
        let mut app = App::new(vec![row("a", "Alpha", "")]);
        app.set_viewport_height(10);
        assert!(!app.accepts_text_input());

        // The search box: accepting.
        app.enter_search();
        assert!(app.accepts_text_input());
        app.exit_search();
        assert!(!app.accepts_text_input());

        // Text-field modals: accepting.
        app.open_new_session_modal();
        assert!(app.accepts_text_input());
        app.close_modal();

        app.open_group_join_modal();
        assert!(app.accepts_text_input());
        app.close_modal();

        // Confirm-only modals: not accepting (see accepts_text_input's doc).
        app.open_confirm_archive_modal();
        assert!(!app.accepts_text_input());
        app.close_modal();

        app.open_confirm_disband_modal(1, "cell".to_string());
        assert!(!app.accepts_text_input());
        app.close_modal();

        app.open_confirm_kill_modal("sess".to_string(), "Sess".to_string(), None);
        assert!(!app.accepts_text_input());
    }

    #[test]
    fn open_confirm_archive_modal_captures_the_selected_session() {
        let mut app = App::new(vec![row("a", "Alpha", "")]);
        app.set_viewport_height(10);

        app.open_confirm_archive_modal();

        let Some(Modal::ConfirmArchive { session_id, title }) = app.modal() else {
            panic!("expected an open archive-confirm modal");
        };
        assert_eq!(session_id, "a");
        assert_eq!(title, "Alpha");
    }

    #[test]
    fn the_archive_prompt_calls_an_untitled_session_by_the_start_of_its_id() {
        let mut app = App::new(vec![row("0123456789abcdef-0123-4567", "", "")]);
        app.set_viewport_height(10);

        app.open_confirm_archive_modal();

        let Some(Modal::ConfirmArchive { title, .. }) = app.modal() else {
            panic!("expected an open archive-confirm modal");
        };
        assert_eq!(title, "01234567");
    }

    #[test]
    fn open_confirm_archive_modal_is_a_noop_with_nothing_selected() {
        let mut app = App::new(Vec::new());
        app.open_confirm_archive_modal();
        assert!(app.modal().is_none());
    }

    #[test]
    fn open_group_join_modal_seeds_existing_groups_and_is_a_noop_with_nothing_selected() {
        let mut app = App::new(vec![row("a", "Alpha", "")]).with_groups(
            vec![(2, "work".to_string()), (1, "play".to_string())],
            HashMap::new(),
        );
        app.set_viewport_height(10);

        app.open_group_join_modal();

        let Some(Modal::GroupJoin(state)) = app.modal() else {
            panic!("expected an open group-join modal");
        };
        // Alphabetical, same as `with_groups` sorts them.
        assert_eq!(state.rows(), vec![V::Group("play"), V::Group("work")]);
        assert_eq!(state.session_id(), "a");

        app.close_modal();
        app = App::new(Vec::new());
        app.open_group_join_modal();
        assert!(app.modal().is_none());
    }

    #[test]
    fn modal_group_join_target_prefers_existing_group_else_creates_a_new_one() {
        let mut app = App::new(vec![row("a", "Alpha", "")])
            .with_groups(vec![(1, "work".to_string())], HashMap::new());
        app.set_viewport_height(10);
        app.open_group_join_modal();

        for c in "wor".chars() {
            app.modal_push_char(c);
        }
        assert!(matches!(
            app.modal_group_join_target(),
            Some(GroupJoinTarget::Existing(1, _))
        ));

        for _ in "wor".chars() {
            app.modal_backspace();
        }
        for c in "brand-new".chars() {
            app.modal_push_char(c);
        }
        match app.modal_group_join_target() {
            Some(GroupJoinTarget::New(name)) => assert_eq!(name, "brand-new"),
            other => panic!("expected New(\"brand-new\"), got {other:?}"),
        }
    }

    // --- leaving a group (the `(no group)` row) ---------------------------

    type V<'a> = GroupJoinRowView<'a>;

    fn app_with_one_group() -> App {
        let mut app = App::new(vec![row("a", "Alpha", "")])
            .with_groups(vec![(1, "work".to_string())], HashMap::new());
        app.set_viewport_height(10);
        app
    }

    #[test]
    fn a_session_in_no_group_is_not_offered_a_way_out_of_one() {
        let mut app = app_with_one_group();

        app.open_group_join_modal();

        let Some(Modal::GroupJoin(state)) = app.modal() else {
            panic!("expected an open group-join modal");
        };
        assert_eq!(
            state.rows(),
            vec![V::Group("work")],
            "a row that would do nothing is worse than no row"
        );
    }

    #[test]
    fn leaving_is_offered_last_so_opening_and_confirming_never_removes_a_group() {
        // The reason it is last: the highlight starts on the first group on
        // every refilter, so a first-position row would make `g` then Enter —
        // the fastest thing a hand does — mean "take this out of its group".
        let mut app = app_with_one_group();
        app.set_session_group_cache("a", 1, "work".to_string());

        app.open_group_join_modal();

        let Some(Modal::GroupJoin(state)) = app.modal() else {
            panic!("expected an open group-join modal");
        };
        assert_eq!(state.rows(), vec![V::Group("work"), V::Leave]);
        assert_eq!(state.selected(), Some(0));
        assert!(matches!(
            app.modal_group_join_target(),
            Some(GroupJoinTarget::Existing(1, _))
        ));
    }

    #[test]
    fn selecting_the_last_row_leaves_the_group() {
        let mut app = app_with_one_group();
        app.set_session_group_cache("a", 1, "work".to_string());
        app.open_group_join_modal();

        app.modal_select_next();

        assert!(matches!(
            app.modal_group_join_target(),
            Some(GroupJoinTarget::Leave)
        ));
    }

    #[test]
    fn typing_a_name_takes_the_leave_row_away() {
        // The footgun this avoids: with the row filtered by its own label,
        // typing a new group name containing "no" would leave it on offer,
        // and — with nothing else matching — selected. Enter would then
        // remove the session from its group while the operator was naming a
        // new one.
        let mut app = app_with_one_group();
        app.set_session_group_cache("a", 1, "work".to_string());
        app.open_group_join_modal();

        for c in "notes".chars() {
            app.modal_push_char(c);
        }

        let Some(Modal::GroupJoin(state)) = app.modal() else {
            panic!("expected an open group-join modal");
        };
        // Only the row that creates it: no Leave row, and nothing else matches.
        assert_eq!(state.rows(), vec![V::Create("notes")]);
        match app.modal_group_join_target() {
            Some(GroupJoinTarget::New(name)) => assert_eq!(name, "notes"),
            other => panic!("typing names a group: {other:?}"),
        }
    }

    #[test]
    fn clearing_the_input_brings_the_leave_row_back() {
        let mut app = app_with_one_group();
        app.set_session_group_cache("a", 1, "work".to_string());
        app.open_group_join_modal();
        for c in "notes".chars() {
            app.modal_push_char(c);
        }

        for _ in "notes".chars() {
            app.modal_backspace();
        }

        let Some(Modal::GroupJoin(state)) = app.modal() else {
            panic!("expected an open group-join modal");
        };
        assert_eq!(state.rows(), vec![V::Group("work"), V::Leave]);
    }

    // --- creating a group whose name is part of another's (the create row) ---

    /// The `g` dialog for session `a`, opened over groups with these ids and
    /// names.
    fn group_dialog(groups: &[(GroupId, &str)]) -> App {
        let groups = groups.iter().map(|(id, n)| (*id, n.to_string())).collect();
        let mut app = App::new(vec![row("a", "Alpha", "")]).with_groups(groups, HashMap::new());
        app.set_viewport_height(10);
        app.open_group_join_modal();
        app
    }

    fn type_into_group_dialog(app: &mut App, text: &str) {
        for c in text.chars() {
            app.modal_push_char(c);
        }
    }

    fn group_dialog_state(app: &App) -> &GroupJoinState {
        let Some(Modal::GroupJoin(state)) = app.modal() else {
            panic!("expected an open group-join modal");
        };
        state
    }

    fn join_target_is_new(app: &App, name: &str) -> bool {
        matches!(app.modal_group_join_target(), Some(GroupJoinTarget::New(n)) if n == name)
    }

    #[test]
    fn a_name_inside_an_existing_one_is_created_with_up_then_enter() {
        let mut app = group_dialog(&[(1, "banto-dev")]);

        type_into_group_dialog(&mut app, "banto");

        let state = group_dialog_state(&app);
        assert_eq!(
            state.rows(),
            vec![V::Create("banto"), V::Group("banto-dev")]
        );
        // A fragment and Enter still join the first group it is part of.
        assert_eq!(state.selected(), Some(1));
        assert!(matches!(
            app.modal_group_join_target(),
            Some(GroupJoinTarget::Existing(1, name)) if name == "banto-dev"
        ));
        // Creating the name is the one row up.
        app.modal_select_prev();
        assert!(join_target_is_new(&app, "banto"));
        // Typing on starts the highlight over on the group.
        type_into_group_dialog(&mut app, "-");
        assert_eq!(group_dialog_state(&app).selected(), Some(1));
    }

    #[test]
    fn a_name_that_is_a_whole_group_highlights_that_group_not_the_first_to_contain_it() {
        // Sorted, "banto-dev" comes first and also contains "dev".
        let mut app = group_dialog(&[(1, "banto-dev"), (2, "dev")]);

        type_into_group_dialog(&mut app, "dev");

        let state = group_dialog_state(&app);
        assert_eq!(state.rows(), vec![V::Group("banto-dev"), V::Group("dev")]);
        assert_eq!(state.selected(), Some(1));
        assert!(matches!(
            app.modal_group_join_target(),
            Some(GroupJoinTarget::Existing(2, name)) if name == "dev"
        ));
    }

    #[test]
    fn an_exact_name_offers_no_create_row_but_a_name_that_differs_in_case_does() {
        // The store keeps names unique byte for byte, so "Banto" is a new group
        // next to "banto".
        let mut app = group_dialog(&[(1, "banto")]);

        type_into_group_dialog(&mut app, "banto");
        assert_eq!(group_dialog_state(&app).rows(), vec![V::Group("banto")]);

        for _ in "banto".chars() {
            app.modal_backspace();
        }
        type_into_group_dialog(&mut app, "Banto");
        let state = group_dialog_state(&app);
        assert_eq!(state.rows(), vec![V::Create("Banto"), V::Group("banto")]);
        assert_eq!(
            state.selected(),
            Some(1),
            "the fragment rule: join the match"
        );
        app.modal_select_prev();
        assert!(join_target_is_new(&app, "Banto"));
    }

    #[test]
    fn a_name_no_group_contains_is_the_only_row_and_is_highlighted() {
        let mut app = group_dialog(&[(1, "work")]);

        type_into_group_dialog(&mut app, "brand-new");

        let state = group_dialog_state(&app);
        assert_eq!(state.rows(), vec![V::Create("brand-new")]);
        assert_eq!(state.selected(), Some(0));
        assert!(join_target_is_new(&app, "brand-new"));

        // Nor does it need a group to exist at all.
        let mut app = group_dialog(&[]);
        type_into_group_dialog(&mut app, "first");
        assert_eq!(group_dialog_state(&app).rows(), vec![V::Create("first")]);
        assert!(join_target_is_new(&app, "first"));
    }

    #[test]
    fn nothing_typed_and_nothing_to_choose_has_no_rows_and_nothing_to_confirm() {
        let app = group_dialog(&[]);

        let state = group_dialog_state(&app);
        assert!(state.rows().is_empty());
        assert_eq!(state.selected(), None);
        assert!(app.modal_group_join_target().is_none());
    }

    #[test]
    fn the_create_row_and_the_leave_row_are_never_offered_together() {
        let mut app = group_dialog(&[(1, "work")]);
        app.set_session_group_cache("a", 1, "work".to_string());
        app.close_modal();
        app.open_group_join_modal();

        let rows_with = |app: &App| {
            let rows = group_dialog_state(app).rows();
            (
                rows.iter().any(|r| matches!(r, V::Create(_))),
                rows.contains(&V::Leave),
            )
        };
        assert_eq!(rows_with(&app), (false, true), "nothing typed: only Leave");
        // Every prefix of a name that ends as the group's own, and beyond it.
        for c in "work-x".chars() {
            app.modal_push_char(c);
            let (create, leave) = rows_with(&app);
            assert!(!leave, "typing takes Leave away");
            assert_eq!(
                create,
                group_dialog_state(&app).input() != "work",
                "Create is there unless the input is a group's whole name"
            );
        }
        for _ in "work-x".chars() {
            app.modal_backspace();
        }
        assert_eq!(rows_with(&app), (false, true), "emptied: Leave is back");
    }

    #[test]
    fn rename_and_delete_do_nothing_on_the_create_row() {
        let mut app = group_dialog(&[(1, "banto-dev")]);
        type_into_group_dialog(&mut app, "banto");
        app.modal_select_prev(); // onto the create row

        app.open_group_rename_modal();
        assert!(matches!(app.modal(), Some(Modal::GroupJoin(_))));
        app.open_confirm_group_delete_modal();
        assert!(
            matches!(app.modal(), Some(Modal::GroupJoin(_))),
            "the create row names no group to rename or delete"
        );
    }

    #[test]
    fn clear_session_group_cache_takes_the_session_out_of_its_group() {
        let mut app = app_with_one_group();
        app.set_session_group_cache("a", 1, "work".to_string());

        app.clear_session_group_cache("a");

        app.open_group_join_modal();
        let Some(Modal::GroupJoin(state)) = app.modal() else {
            panic!("expected an open group-join modal");
        };
        assert_eq!(
            state.rows(),
            vec![V::Group("work")],
            "no longer grouped, so nothing to leave — and the group itself stays on offer"
        );
    }

    #[test]
    fn set_session_group_cache_updates_map_and_inserts_a_new_group() {
        let mut app = App::new(vec![row("a", "Alpha", "")])
            .with_groups(vec![(1, "work".to_string())], HashMap::new());
        app.set_viewport_height(10);

        // Joining an already-known group doesn't duplicate it.
        app.set_session_group_cache("a", 1, "work".to_string());
        app.open_group_join_modal();
        let Some(Modal::GroupJoin(state)) = app.modal() else {
            panic!("expected an open group-join modal");
        };
        // The session is in a group now, so leaving one is on offer too.
        assert_eq!(state.rows(), vec![V::Group("work"), V::Leave]);
        app.close_modal();

        // Joining a brand-new group id adds it to the known-groups cache.
        app.set_session_group_cache("a", 2, "play".to_string());
        app.open_group_join_modal();
        let Some(Modal::GroupJoin(state)) = app.modal() else {
            panic!("expected an open group-join modal");
        };
        assert_eq!(
            state.rows(),
            vec![V::Group("play"), V::Group("work"), V::Leave]
        );
    }

    // --- renaming/deleting a group from the `g` dialog (Ctrl+R/Ctrl+X) -----

    #[test]
    fn open_group_rename_modal_is_a_noop_on_the_leave_row() {
        let mut app = app_with_one_group();
        app.set_session_group_cache("a", 1, "work".to_string());
        app.open_group_join_modal();
        app.modal_select_next(); // onto the `(no group)` row

        app.open_group_rename_modal();

        assert!(
            matches!(app.modal(), Some(Modal::GroupJoin(_))),
            "the leave row names no group to rename"
        );
    }

    #[test]
    fn open_group_rename_modal_is_a_noop_with_nothing_selected() {
        let mut app = app_with_one_group();
        app.open_group_join_modal();
        for c in "brand-new".chars() {
            app.modal_push_char(c);
        }

        app.open_group_rename_modal();

        assert!(
            matches!(app.modal(), Some(Modal::GroupJoin(_))),
            "a typed name with no match isn't an existing group to rename"
        );
    }

    #[test]
    fn open_group_rename_modal_opens_on_the_highlighted_existing_group() {
        let mut app = app_with_one_group();
        app.open_group_join_modal();

        app.open_group_rename_modal();

        let Some(Modal::GroupRename(state)) = app.modal() else {
            panic!("expected the rename sub-modal to open");
        };
        assert_eq!(state.group_id(), 1);
        assert_eq!(state.old_name(), "work");
        assert_eq!(state.input(), "", "starts empty, never pre-filled");
    }

    #[test]
    fn open_confirm_group_delete_modal_is_a_noop_on_the_leave_row() {
        let mut app = app_with_one_group();
        app.set_session_group_cache("a", 1, "work".to_string());
        app.open_group_join_modal();
        app.modal_select_next(); // onto the `(no group)` row

        app.open_confirm_group_delete_modal();

        assert!(
            matches!(app.modal(), Some(Modal::GroupJoin(_))),
            "the leave row names no group to delete"
        );
    }

    #[test]
    fn open_confirm_group_delete_modal_opens_on_the_highlighted_existing_group() {
        let mut app = app_with_one_group();
        app.open_group_join_modal();

        app.open_confirm_group_delete_modal();

        assert!(matches!(
            app.modal(),
            Some(Modal::ConfirmGroupDelete { group_id: 1, name }) if name == "work"
        ));
    }

    #[test]
    fn modal_group_rename_target_is_none_while_the_typed_name_is_empty() {
        let mut app = app_with_one_group();
        app.open_group_join_modal();
        app.open_group_rename_modal();

        assert_eq!(app.modal_group_rename_target(), None);

        app.modal_push_char('x');
        assert_eq!(
            app.modal_group_rename_target(),
            Some((1, "work".to_string(), "x".to_string()))
        );
    }

    #[test]
    fn rename_group_cache_renames_and_resorts() {
        let mut app = App::new(vec![row("a", "Alpha", "")]).with_groups(
            vec![(1, "aaa".to_string()), (2, "zzz".to_string())],
            HashMap::new(),
        );
        app.set_viewport_height(10);

        app.rename_group_cache(2, "aaa-then".to_string());

        app.open_group_join_modal();
        let Some(Modal::GroupJoin(state)) = app.modal() else {
            panic!("expected an open group-join modal");
        };
        assert_eq!(state.rows(), vec![V::Group("aaa"), V::Group("aaa-then")]);
    }

    #[test]
    fn delete_group_cache_removes_the_group_and_ungroups_its_members() {
        let mut app = app_with_one_group();
        app.set_session_group_cache("a", 1, "work".to_string());

        app.delete_group_cache(1);

        app.open_group_join_modal();
        let Some(Modal::GroupJoin(state)) = app.modal() else {
            panic!("expected an open group-join modal");
        };
        assert!(
            state.rows().is_empty(),
            "the deleted group is gone, and session \"a\" (now ungrouped) has nothing left \
             to leave either: {:?}",
            state.rows()
        );
    }

    #[test]
    fn toggle_grouped_view_reorders_into_pinned_group_ungrouped_sections() {
        // mtime-descending arrival order: id0 newest .. id3 oldest.
        let mut app = App::new(vec![
            row("id0", "zero", ""),
            row("id1", "one", ""),
            row("id2", "two", ""),
            row("id3", "three", ""),
        ])
        .with_pinned(["id3".to_string()].into_iter().collect())
        .with_groups(
            vec![(1, "work".to_string())],
            [("id1".to_string(), 1)].into_iter().collect(),
        );
        app.set_viewport_height(11);

        // Pinned (id3) first, then the "work" group (id1), then Ungrouped
        // (id0, id2) in their original mtime-descending order.
        assert_eq!(ids(&app), vec!["id3", "id1", "id0", "id2"]);
        assert_eq!(headers(&app), vec!["Pinned", "work", "Ungrouped"]);

        let flat = app.toggle_grouped_view();
        assert!(!flat);
        // Flat view: back to the plain pinned-first order (no group section).
        assert_eq!(ids(&app), vec!["id3", "id0", "id1", "id2"]);
        assert!(headers(&app).is_empty());
    }

    #[test]
    fn headers_carry_the_row_count_of_their_section() {
        // Same layout as the test above: Pinned (id3, 1 row), "work" (id1, 1
        // row), Ungrouped (id0 + id2, 2 rows).
        let mut app = App::new(vec![
            row("id0", "zero", ""),
            row("id1", "one", ""),
            row("id2", "two", ""),
            row("id3", "three", ""),
        ])
        .with_pinned(["id3".to_string()].into_iter().collect())
        .with_groups(
            vec![(1, "work".to_string())],
            [("id1".to_string(), 1)].into_iter().collect(),
        );
        app.set_viewport_height(10);

        assert_eq!(
            header_counts(&app),
            vec![
                ("Pinned".to_string(), 1),
                ("work".to_string(), 1),
                ("Ungrouped".to_string(), 2),
            ]
        );
    }

    #[test]
    fn a_header_count_reflects_the_current_agent_filter() {
        // A search query flattens grouped view entirely (see
        // `grouped_view_stays_flat_while_searching`), so the reveal filter —
        // which doesn't — is what actually demonstrates a header's count
        // tracking the *filtered* set rather than every row in its section.
        let mut app = App::new(vec![
            row("h1", "Human one", ""),
            row("h2", "Human two", ""),
            agent_row("a1", "Agent one", ""),
        ])
        .with_pinned(["h1".to_string()].into_iter().collect());
        app.set_viewport_height(10);

        // Agents hidden by default: Ungrouped has only h2.
        assert_eq!(
            header_counts(&app),
            vec![("Pinned".to_string(), 1), ("Ungrouped".to_string(), 1)]
        );

        app.cycle_reveal();

        // Now a1 joins Ungrouped too.
        assert_eq!(
            header_counts(&app),
            vec![("Pinned".to_string(), 1), ("Ungrouped".to_string(), 2)]
        );
    }

    #[test]
    fn grouped_view_stays_flat_while_searching() {
        let mut app = App::new(vec![row("a", "Alpha", ""), row("b", "Beta", "")]).with_groups(
            vec![(1, "work".to_string())],
            [("a".to_string(), 1)].into_iter().collect(),
        );
        app.set_viewport_height(10);
        assert!(app.grouped_view());

        app.enter_search();
        app.push_char('a'); // matches both "Alpha" and "Beta" via cwd/title? just Alpha here
        // A search never shows section headers, even though grouped_view is on.
        assert!(headers(&app).is_empty());
    }

    #[test]
    fn grouped_view_skips_headers_when_everything_is_in_one_section() {
        // No pins, no groups: everything is "Ungrouped" — a single section,
        // so no header should show at all (avoids showing a lone,
        // meaningless "Ungrouped" banner by default).
        let mut app = App::new(vec![row("a", "Alpha", ""), row("b", "Beta", "")]);
        app.set_viewport_height(10);
        assert!(app.grouped_view());

        assert!(headers(&app).is_empty());
    }

    #[test]
    fn with_groups_sorts_alphabetically_regardless_of_input_order() {
        let mut app = App::new(vec![row("a", "Alpha", "")]).with_groups(
            vec![(3, "zeta".to_string()), (1, "alpha".to_string())],
            HashMap::new(),
        );
        app.set_viewport_height(10);

        app.open_group_join_modal();

        let Some(Modal::GroupJoin(state)) = app.modal() else {
            panic!("expected an open group-join modal");
        };
        assert_eq!(state.rows(), vec![V::Group("alpha"), V::Group("zeta")]);
    }

    #[test]
    fn the_agy_rows_read_are_every_agy_row_with_whether_the_list_read_it_as_alive() {
        let agy_row = |id: &str, agent, activity| SessionRow {
            agent,
            activity,
            ..row(id, "", "")
        };
        let mut app = App::new(vec![
            agy_row("agy-live", AgentKind::Agy, Activity::Alive),
            agy_row("agy-aged", AgentKind::Agy, Activity::Idle(AgeBucket::Today)),
            agy_row("claude-live", AgentKind::ClaudeCode, Activity::Alive),
            agy_row("codex-live", AgentKind::Codex, Activity::Alive),
        ]);
        let read = |app: &App| {
            let mut rows = app.agy_rows_read();
            rows.sort();
            rows
        };
        let expected = vec![
            ("agy-aged".to_string(), false),
            ("agy-live".to_string(), true),
        ];
        assert_eq!(read(&app), expected);
        // A pane's own report is laid over the row and is not the lock's word.
        app.set_reported_activity(
            HashMap::from([("agy-aged".to_string(), Activity::Busy)]),
            HashSet::new(),
        );
        assert_eq!(read(&app), expected);
    }
}
