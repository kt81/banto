//! banto configuration types.
//!
//! Every field has a default and unknown keys are ignored (`#[serde(default)]`
//! throughout), so any subset of a TOML document deserializes into a valid
//! [`Config`]. A key that is there must be right, though: a value of the wrong
//! TOML type, or a string that is not one of the words its setting takes
//! ([`not_accepted`]), is a deserialization error, so that `toml` reports its
//! line and column and banto does not start on it. Free text (a model, an
//! effort, a prompt) has no fixed set and is taken as written. Loading the
//! actual `config.toml` file (locating it, reading it, turning a parse failure
//! into an error) is `banto_io::config`'s job — it needs filesystem access and
//! the `dirs` crate for the default path, both forbidden here
//! (`docs/DISCIPLINE.md` §2).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::model::{AgentKind, AgySupport, BrigadeRole};

/// Thresholds for the activity age buckets (plain numbers here; converted to
/// `banto_core::status::AgeThresholds` by `banto::session::thresholds_from`,
/// which feeds `status::age_bucket`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ActivityConfig {
    /// Sessions modified within this many hours count as "today".
    pub today_hours: u64,
    /// Sessions modified within this many days count as "this week".
    pub week_days: u64,
}

impl Default for ActivityConfig {
    fn default() -> Self {
        Self {
            today_hours: 24,
            week_days: 7,
        }
    }
}

/// Whether banto auto-nudges a brigade member's stdin once it has unseen
/// messages and is observed idle, or leaves delivery entirely to a human
/// prompting `check_messages` (`[brigade] relay` in config.toml).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RelayMode {
    /// banto nudges an idle member with unseen messages (see the emporium's
    /// relay engine).
    #[default]
    Auto,
    /// The relay engine is disabled entirely.
    Manual,
}

/// `"auto"` or `"manual"`, trimmed and case-insensitive like the other word
/// settings.
impl<'de> Deserialize<'de> for RelayMode {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(RelayMode::Auto),
            "manual" => Ok(RelayMode::Manual),
            _ => Err(not_accepted("relay", &raw, "\"auto\" or \"manual\"")),
        }
    }
}

/// Whether banto also writes a desktop notification to its own terminal each
/// time it rings the host bell (`[attention] notify` in config.toml).
///
/// On by default because every terminal and multiplexer checked swallows an OSC
/// 777 it does not understand without a trace, so the bytes cost nothing where
/// they are not shown; the terminals that do show them, and the two cases left
/// unverified, are in `docs/REQUIREMENTS.md` ("banto's own notification"). It is
/// OSC 777 and not OSC 9, the other common dialect, because OSC 9 means
/// something else on ConEmu and Windows Terminal, where it would not be ignored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HostNotify {
    /// `ESC ] 777 ; notify ; <title> ; <body> ESC \`, whatever the terminal.
    #[default]
    Osc777,
    /// The bell only.
    Off,
}

/// `"osc777"` or `"off"`, trimmed and case-insensitive like the other word
/// settings.
impl<'de> Deserialize<'de> for HostNotify {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        match raw.trim().to_ascii_lowercase().as_str() {
            "osc777" => Ok(HostNotify::Osc777),
            "off" => Ok(HostNotify::Off),
            _ => Err(not_accepted("notify", &raw, "\"osc777\" or \"off\"")),
        }
    }
}

/// Whether banto asks its terminal for the kitty keyboard protocol (`[keys]
/// kitty_keyboard` in config.toml). Windows Terminal reports Shift+Enter only
/// that way on Unix, where banto reads bytes; see
/// `docs/requirements/the-emporium-hosted-panes.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KittyKeyboard {
    /// In Windows Terminal, told by `WT_SESSION`.
    #[default]
    Auto,
    /// In any terminal, for what `WT_SESSION` cannot tell: ssh from Windows
    /// Terminal, or another terminal that speaks the protocol.
    On,
    Off,
}

impl KittyKeyboard {
    /// Whether to ask, on a `unix` build with `wt_session` saying `WT_SESSION` is
    /// set. Never on native Windows, which reads key records and needs none of
    /// this, though `WT_SESSION` is set there too.
    pub fn asks(self, unix: bool, wt_session: bool) -> bool {
        unix && match self {
            KittyKeyboard::Auto => wt_session,
            KittyKeyboard::On => true,
            KittyKeyboard::Off => false,
        }
    }
}

/// `"auto"`, `"on"` or `"off"`, trimmed and case-insensitive like the other word
/// settings.
impl<'de> Deserialize<'de> for KittyKeyboard {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(KittyKeyboard::Auto),
            "on" => Ok(KittyKeyboard::On),
            "off" => Ok(KittyKeyboard::Off),
            _ => Err(not_accepted(
                "kitty_keyboard",
                &raw,
                "\"auto\", \"on\" or \"off\"",
            )),
        }
    }
}

/// `[attention]`: how banto tells the operator, outside its own window, that
/// something wants them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(default)]
pub struct AttentionConfig {
    /// See [`HostNotify`].
    pub notify: HostNotify,
}

/// `[memory]`: the memory that sessions in one project share. Off unless asked
/// for: with it on, banto registers projects under its data directory and hands
/// every agent it starts a server that reads and writes there.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default)]
pub struct MemoryConfig {
    pub enabled: bool,
    /// The Git repository `banto memory sync` syncs with. Only that command
    /// reads it, and it works with `enabled = false`. An empty string is the
    /// same as leaving the key out.
    #[serde(deserialize_with = "optional_text")]
    pub sync_repository: Option<String>,
}

fn optional_text<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    let text = String::deserialize(deserializer)?;
    Ok((!text.is_empty()).then_some(text))
}

/// Which product an auto-spawned Worker runs as, relative to the Director
/// forming the brigade — `[brigade] worker_agent` in config.toml.
///
/// Read by [`crate::engine::resolve_worker_agent`] at both formation
/// ([`crate::engine::begin_brigade_formation`]) and single-Worker addition
/// ([`crate::engine::add_worker`]); [`Self::Select`] opens the same
/// `Modal::WorkerAgentPicker` in both places, resolved by
/// [`crate::engine::confirm_worker_agent_modal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WorkerAgentSetting {
    /// Same product as the Director. The default: an operator who never
    /// heard of this setting keeps getting exactly what banto has always
    /// spawned for a Claude Director, and a Codex Director's Workers follow
    /// it symmetrically rather than silently defaulting to Claude anyway.
    #[default]
    Inherit,
    /// Ask whenever Workers are about to be created — forming a brigade and
    /// adding a Worker (a picker: the agent, the model and the effort, the same
    /// axis the new-session modal already offers for a plain session — decided
    /// in the UI layer, not here). It opens on the agent confirmed last time
    /// with that agent's defaults, and what is confirmed is what those Workers
    /// start with.
    Select,
    /// Always Claude Code, regardless of the Director's own product.
    Claude,
    /// Always Codex, regardless of the Director's own product.
    Codex,
    /// Always agy, regardless of the Director's product.
    Agy,
}

impl WorkerAgentSetting {
    /// Parses `[brigade] worker_agent`'s raw string. Case-insensitive and
    /// whitespace-trimmed, like the neighboring `agents` setting, since both
    /// name the same product vocabulary an operator might type inconsistently.
    /// `None` for anything else, an empty string included: it is not one of the
    /// four words, and there is no "no setting" spelling (omit the key).
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "inherit" => Some(Self::Inherit),
            "select" => Some(Self::Select),
            product => brigade_agent_named(product, BrigadeRole::Worker).and_then(Self::naming),
        }
    }

    /// The setting that names `product`. A product that cannot be a Worker
    /// never gets this far ([`brigade_agent_named`]); the arm for it is what a
    /// new product must decide.
    fn naming(product: AgentKind) -> Option<Self> {
        match product {
            AgentKind::ClaudeCode => Some(Self::Claude),
            AgentKind::Codex => Some(Self::Codex),
            AgentKind::Agy => Some(Self::Agy),
        }
    }

    /// Resolve the Worker product with agy unavailable, the current default.
    /// Routes supplied the shell's fact use [`Self::follow_here`].
    pub fn follow(self, director: AgentKind, workers: Option<AgentKind>) -> Option<AgentKind> {
        self.follow_here(director, workers, AgySupport::none())
    }

    /// Resolve with the shell's agy Worker availability fact.
    pub fn follow_here(
        self,
        director: AgentKind,
        workers: Option<AgentKind>,
        agy_support: AgySupport,
    ) -> Option<AgentKind> {
        match self {
            Self::Inherit | Self::Select if director.can_work_here(agy_support) => Some(director),
            Self::Inherit | Self::Select => {
                workers.filter(|agent| agent.can_work_here(agy_support))
            }
            Self::Claude => Some(AgentKind::ClaudeCode),
            Self::Codex => Some(AgentKind::Codex),
            Self::Agy => Some(AgentKind::Agy),
        }
    }
}

impl<'de> Deserialize<'de> for WorkerAgentSetting {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw).ok_or_else(|| {
            not_accepted_agent(
                "worker_agent",
                BrigadeRole::Worker,
                &raw,
                "\"inherit\", \"claude\", \"codex\", \"agy\" or \"select\"",
            )
        })
    }
}

/// How readily a Director opens a Planner on its own initiative — `[brigade]
/// planner` in config.toml. Changes one paragraph of the Director's briefing and
/// nothing else, like `goinkyo_consult`: `open_planner` works at `off` exactly as
/// at `auto`, and banto enforces neither.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlannerSetting {
    /// The Director opens one when the work does not fit one errand and what to
    /// do, how far and when it is done are not settled in the operator's words.
    /// The built-in.
    #[default]
    Auto,
    /// Only when the operator asks for one.
    Off,
}

impl PlannerSetting {
    /// Case-insensitive and whitespace-trimmed. `None` for anything else, an
    /// empty string included: the way to take the built-in is to omit the key.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "off" => Some(Self::Off),
            _ => None,
        }
    }
}

impl<'de> Deserialize<'de> for PlannerSetting {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw).ok_or_else(|| not_accepted("planner", &raw, "\"auto\" or \"off\""))
    }
}

/// Which program the operator reads a Plan version and approves it in, from the
/// reading screen — `[brigade] plan_reviewer` in config.toml. The one value is
/// `"crit"`; the way to have no reviewer is to omit the key, so a typo cannot
/// read as "none" and silently leave the reviewer key off the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlanReviewerSetting {
    /// No reviewer: the reading screen offers no key for one. The built-in.
    #[default]
    None,
    /// crit (`crit plan`), started on the operator's `o` on the reading screen.
    Crit,
}

impl PlanReviewerSetting {
    /// Case-insensitive and whitespace-trimmed. `None` for anything else, an
    /// empty string included.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "crit" => Some(Self::Crit),
            _ => None,
        }
    }

    /// Whether a reviewer is configured.
    pub fn is_crit(self) -> bool {
        self == Self::Crit
    }
}

impl<'de> Deserialize<'de> for PlanReviewerSetting {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw).ok_or_else(|| not_accepted("plan_reviewer", &raw, "\"crit\""))
    }
}

/// Which product an auto-spawned Goinkyo runs as — `[brigade] goinkyo_agent` in
/// config.toml. The built-in is [`Self::Inherit`], so a Codex Director's
/// Goinkyo is Codex; `claude` keeps the product a Goinkyo had before the key
/// existed, whatever the Director runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GoinkyoAgentSetting {
    /// The Director's own product: a Codex Director consults a Codex Goinkyo.
    /// The built-in.
    #[default]
    Inherit,
    /// Claude Code, whatever the Director runs.
    Claude,
    /// Codex.
    Codex,
    /// agy, whatever the Director runs. A word, not a promise: a machine that
    /// does not run an agy Goinkyo refuses the consultation
    /// ([`AgySupport::refusal`]).
    Agy,
}

impl GoinkyoAgentSetting {
    /// Parses `[brigade] goinkyo_agent`'s raw string like
    /// [`WorkerAgentSetting::parse`]: case-insensitive and whitespace-trimmed.
    /// `None` for anything else, an empty string included: it is not one of the
    /// four words, and the way to take the built-in is to omit the key.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "inherit" => Some(Self::Inherit),
            product => brigade_agent_named(product, BrigadeRole::Goinkyo).and_then(Self::naming),
        }
    }

    /// The setting that names `product` ([`WorkerAgentSetting::naming`]).
    fn naming(product: AgentKind) -> Option<Self> {
        match product {
            AgentKind::ClaudeCode => Some(Self::Claude),
            AgentKind::Codex => Some(Self::Codex),
            AgentKind::Agy => Some(Self::Agy),
        }
    }
}

/// The product a Goinkyo runs as, given the operator's setting and the product
/// of the Director that summons it. `inherit` follows the Director, and reads as
/// Claude under a Director whose product this machine does not run as a Goinkyo
/// (an agy Director where `agy_support.goinkyo` is false: otherwise that agy
/// Director's consultations would all be refused). The one place `inherit` is
/// resolved:
/// `consult_goinkyo` calls it to decide whether the consultation can start at
/// all and records the answer on the Goinkyo's member row, and the engine
/// calls it only for a row that has none (a row written before the product was
/// recorded), so the two cannot disagree after the config is edited.
pub fn resolve_goinkyo_agent(
    setting: GoinkyoAgentSetting,
    director: AgentKind,
    agy_support: AgySupport,
) -> AgentKind {
    match setting {
        GoinkyoAgentSetting::Inherit
            if director.can_run_here(BrigadeRole::Goinkyo, agy_support) =>
        {
            director
        }
        GoinkyoAgentSetting::Inherit => AgentKind::ClaudeCode,
        GoinkyoAgentSetting::Claude => AgentKind::ClaudeCode,
        GoinkyoAgentSetting::Codex => AgentKind::Codex,
        GoinkyoAgentSetting::Agy => AgentKind::Agy,
    }
}

/// Why a member of a given product cannot be started, as [`member_refusal`]
/// reports it. Each condition can be changed by the operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberRefusal {
    /// The product cannot hold this role ([`AgentKind::can_be`]);
    /// [`AgentKind::role_refusal`] says why. Nothing the operator can change
    /// in the config; most of the other conditions are.
    NotForRole(AgentKind, BrigadeRole),
    /// The `agents` setting leaves the product out, so banto neither lists nor
    /// opens its sessions.
    NotEnabled(AgentKind),
    /// The product's home directory did not resolve, so there is nothing to
    /// launch it against.
    HomeUnresolved(AgentKind),
    /// A Codex member would start unbriefed: banto's own path has a space in it,
    /// so the hook command cannot carry it and Codex is never given the hook.
    CodexHookNotLaunchable,
    /// A Codex member would start unbriefed: Codex has not been asked to trust
    /// banto's `SessionStart` hook, and an untrusted hook fails silently.
    CodexHookNotPrimed,
    /// An agy Director would start with no banto MCP server and no hooks:
    /// `banto agy install` has not been run, and an agy without them fails
    /// silently (its `/mcp` shows a cross and nothing else).
    AgyNotInstalled,
    /// banto starts an agy Director on Windows, macOS and Linux only.
    AgyUnsupportedHere,
    /// This build does not start agy Workers on this machine.
    AgyWorkerUnsupportedHere,
    /// This build does not start an agy Goinkyo on this machine.
    AgyGoinkyoUnsupportedHere,
    /// This build does not start an agy Planner on this machine.
    AgyPlannerUnsupportedHere,
}

impl MemberRefusal {
    /// The sentence for the agy conditions, which every route that starts an
    /// agy member says in the same words; `None` for the others, whose words
    /// depend on the member's role and on the tool that is refusing.
    pub fn agy_sentence(self) -> Option<&'static str> {
        match self {
            Self::AgyNotInstalled => Some(
                "agy is not set up for Brigades: run `banto agy install` in a terminal, \
                 then try again",
            ),
            Self::AgyUnsupportedHere => {
                Some("agy can be a Brigade's Director on Windows, macOS and Linux only for now")
            }
            Self::AgyWorkerUnsupportedHere => Some(AgentKind::AGY_WORKER_UNSUPPORTED_HERE),
            Self::AgyGoinkyoUnsupportedHere => Some(AgentKind::AGY_GOINKYO_UNSUPPORTED_HERE),
            Self::AgyPlannerUnsupportedHere => Some(AgentKind::AGY_PLANNER_UNSUPPORTED_HERE),
            Self::NotForRole(..)
            | Self::NotEnabled(_)
            | Self::HomeUnresolved(_)
            | Self::CodexHookNotLaunchable
            | Self::CodexHookNotPrimed => None,
        }
    }
}

impl AgyInstall {
    /// The refusal this reading makes of an agy Director, in the words every route
    /// says it in ([`MemberRefusal::agy_sentence`]); `None` when it is ready.
    pub fn refusal(self) -> Option<&'static str> {
        match self {
            Self::Ready => None,
            Self::NotInstalled => MemberRefusal::AgyNotInstalled.agy_sentence(),
            Self::Unsupported => MemberRefusal::AgyUnsupportedHere.agy_sentence(),
        }
    }
}

/// Whether agy's side of a Brigade is in place on this machine, as the shell read
/// it (`banto agy check`). The core never reads it: it is handed in with the other
/// facts [`member_refusal`] takes, and by `Event::AgyInstallRead` for the routes
/// that start an agy Director.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgyInstall {
    /// The MCP registration and the plugin are there.
    Ready,
    /// Something `banto agy install` puts in place is missing.
    NotInstalled,
    /// banto does not start an agy Director on this operating system.
    Unsupported,
}

/// The two facts about banto's `SessionStart` hook that decide whether a Codex
/// member is briefed. Named fields rather than two bare bools, which a caller
/// could swap without the compiler noticing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodexHookFacts {
    /// The hook command can carry banto's executable path (no space in it).
    pub launchable: bool,
    /// Codex has been asked to trust the hook (`Primed`).
    pub primed: bool,
}

impl CodexHookFacts {
    /// What to pass for a product that is not Codex: the answer is never read.
    pub const NOT_CODEX: Self = Self {
        launchable: true,
        primed: true,
    };
}

/// The first condition that stops a member of `product` in `role` from working,
/// in the order an operator would fix them: the product able to hold the role,
/// the product enabled, its home known, then
/// (Codex only) the hook launchable and the hook trusted, or (agy only) its MCP
/// registration and plugin installed. A hook that cannot be
/// launched outranks the trust question, as it does where a brigade is formed
/// (`update_codex_trust_checked`): a trust record for a hook that never runs
/// settles nothing. An operating system banto does not start an agy Director on
/// outranks every question after the role, since nothing the operator does
/// changes it. `None` when nothing does.
///
/// Directory trust is not among them: Codex writes no trust record for a
/// directory outside a git repository, so an absent one does not mean it will
/// ask (`banto_io::directory_trust`'s module doc).
pub fn member_refusal(
    product: AgentKind,
    role: BrigadeRole,
    enabled: &BTreeSet<AgentKind>,
    home_resolved: bool,
    codex_hook: CodexHookFacts,
    agy_install: AgyInstall,
) -> Option<MemberRefusal> {
    member_refusal_here(
        product,
        role,
        enabled,
        home_resolved,
        codex_hook,
        agy_install,
        AgySupport::none(),
    )
}

/// A member refusal using the shell's agy availability fact for each role.
pub fn member_refusal_here(
    product: AgentKind,
    role: BrigadeRole,
    enabled: &BTreeSet<AgentKind>,
    home_resolved: bool,
    codex_hook: CodexHookFacts,
    agy_install: AgyInstall,
    agy_support: AgySupport,
) -> Option<MemberRefusal> {
    if !product.can_be(role) {
        return Some(MemberRefusal::NotForRole(product, role));
    }
    if product == AgentKind::Agy && !agy_support.runs(role) {
        return match role {
            BrigadeRole::Worker => Some(MemberRefusal::AgyWorkerUnsupportedHere),
            BrigadeRole::Goinkyo => Some(MemberRefusal::AgyGoinkyoUnsupportedHere),
            BrigadeRole::Planner => Some(MemberRefusal::AgyPlannerUnsupportedHere),
            // Nothing in `AgySupport` says no to a Director.
            BrigadeRole::Director => None,
        };
    }
    if product == AgentKind::Agy && agy_install == AgyInstall::Unsupported {
        return Some(MemberRefusal::AgyUnsupportedHere);
    }
    if !enabled.contains(&product) {
        return Some(MemberRefusal::NotEnabled(product));
    }
    if !home_resolved {
        return Some(MemberRefusal::HomeUnresolved(product));
    }
    match product {
        AgentKind::ClaudeCode => return None,
        AgentKind::Codex => {}
        // The hook agy is given is not a Codex one.
        AgentKind::Agy => {
            return (agy_install == AgyInstall::NotInstalled)
                .then_some(MemberRefusal::AgyNotInstalled);
        }
    }
    if !codex_hook.launchable {
        return Some(MemberRefusal::CodexHookNotLaunchable);
    }
    (!codex_hook.primed).then_some(MemberRefusal::CodexHookNotPrimed)
}

impl<'de> Deserialize<'de> for GoinkyoAgentSetting {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw).ok_or_else(|| {
            not_accepted_agent(
                "goinkyo_agent",
                BrigadeRole::Goinkyo,
                &raw,
                "\"inherit\", \"claude\", \"codex\" or \"agy\"",
            )
        })
    }
}

/// Which product a Planner runs as — `[brigade] planner_agent` in config.toml, the
/// Goinkyo's `goinkyo_agent` with the same four words. The built-in is
/// [`Self::Inherit`], the Director's own product, and a Director row with no
/// product is Claude, which is what every Planner was before the key existed.
///
/// Read once, when `open_planner` files the Planner: the product is then written
/// on the Planner's member row, and the row stays the authority until the Plan
/// closes, so editing this setting never moves a Planner that is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlannerAgentSetting {
    /// The Director's own product. The built-in.
    #[default]
    Inherit,
    /// Claude Code, whatever the Director runs.
    Claude,
    /// Codex, whatever the Director runs.
    Codex,
    /// agy, whatever the Director runs; refused where the machine does not run
    /// an agy Planner ([`AgySupport::refusal`]), as the Goinkyo's is.
    Agy,
}

impl PlannerAgentSetting {
    /// Parses `[brigade] planner_agent`'s raw string like
    /// [`GoinkyoAgentSetting::parse`]: case-insensitive, whitespace-trimmed, and
    /// `None` for anything else, an empty string included.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "inherit" => Some(Self::Inherit),
            product => brigade_agent_named(product, BrigadeRole::Planner).and_then(Self::naming),
        }
    }

    /// The setting that names `product` ([`WorkerAgentSetting::naming`]).
    fn naming(product: AgentKind) -> Option<Self> {
        match product {
            AgentKind::ClaudeCode => Some(Self::Claude),
            AgentKind::Codex => Some(Self::Codex),
            AgentKind::Agy => Some(Self::Agy),
        }
    }
}

impl<'de> Deserialize<'de> for PlannerAgentSetting {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw).ok_or_else(|| {
            not_accepted_agent(
                "planner_agent",
                BrigadeRole::Planner,
                &raw,
                "\"inherit\", \"claude\", \"codex\" or \"agy\"",
            )
        })
    }
}

/// The product a Planner runs as, given the operator's setting and the product of
/// the Director that opens it. `open_planner` is the one caller: it records the
/// answer on the Planner's row, and the engine reads the row, so a config edited
/// afterwards cannot send a launch somewhere the refusal never looked. A Director
/// whose row names no product is Claude, as it was before rows recorded one, and
/// `inherit` reads as Claude under a Director whose product this machine does not
/// run as a Planner (an agy Director where `agy_support.planner` is false).
pub fn resolve_planner_agent(
    setting: PlannerAgentSetting,
    director: Option<AgentKind>,
    agy_support: AgySupport,
) -> AgentKind {
    match setting {
        PlannerAgentSetting::Inherit => director
            .filter(|director| director.can_run_here(BrigadeRole::Planner, agy_support))
            .unwrap_or(AgentKind::ClaudeCode),
        PlannerAgentSetting::Claude => AgentKind::ClaudeCode,
        PlannerAgentSetting::Codex => AgentKind::Codex,
        PlannerAgentSetting::Agy => AgentKind::Agy,
    }
}

/// `[brigade.claude]`: the settings that only mean something to Claude Code.
/// Every one is optional: an absent key defers to the legacy flat `[brigade]`
/// key of the same name (see [`BrigadeConfig`]) and then to the built-in. Values
/// that go to the agent are passed on as written and not validated: banto
/// keeps no list of the harness's models, efforts or modes, and the agent says
/// what it thinks of a value it does not know.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default)]
pub struct ClaudeBrigadeConfig {
    /// `--model` a Claude Worker launches with **when its session is first
    /// created** — never on a resume: a flag-less `claude --resume` restores
    /// the transcript's last model, including one the operator changed inside
    /// the session, and a `--model` here would put it back (read in Claude
    /// Code's docs for 2.1.323, not measured by running it). An empty string
    /// is the escape hatch: no `--model` flag at all, so a new Worker starts
    /// on the operator's own default. Not validated here — an unknown model
    /// fails at the first API call, in the Worker's own pane.
    ///
    /// The built-in is the family word `sonnet`, never a version: Claude
    /// resolves the alias itself, so it cannot go stale in this file.
    ///
    /// [`BrigadeConfig::worker_model_for`] picks between this and
    /// [`CodexBrigadeConfig::worker_model`] by the Worker's product.
    pub worker_model: Option<String>,
    /// `--effort <level>` a Claude Worker launches with when its session is
    /// first created (`low`/`medium`/`high`/`xhigh`/`max`), built-in `high`;
    /// empty passes no flag. Not validated here: Claude warns about an
    /// invalid level and ignores it. Never passed on a resume — the effort
    /// then comes from the operator's own Claude settings, which Claude saves
    /// per model (read in its docs, not measured by running it).
    pub worker_effort: Option<String>,
    /// `--permission-mode <mode>` an auto-spawned Worker launches with,
    /// default `"auto"` — same flag, same accepted values, and the same
    /// unattended-operator rationale as [`Self::goinkyo_permission_mode`].
    /// Same empty-string escape hatch as [`Self::worker_model`].
    ///
    /// Unlike the Goinkyo, a Worker carries no accompanying tool denylist
    /// alongside this: editing the working tree is what a Worker is for, so
    /// nothing here pairs with it the way [`Self::goinkyo_disallowed_tools`]
    /// pairs with the Goinkyo's.
    pub worker_permission_mode: Option<String>,
    /// `--model` a Goinkyo is created with, built-in `"opus"` (a family
    /// word, no version). Only when its session is first created, never on a
    /// resume — [`Self::worker_model`]'s doc says why. Same empty-string escape
    /// hatch. A Claude Goinkyo's alone: it is a Claude word. A Codex Goinkyo
    /// (`goinkyo_agent = "codex"`) reads [`CodexBrigadeConfig::goinkyo_model`].
    ///
    /// `fable` is an opt-in, not the built-in: a Pro or standard Team seat pays
    /// for Fable with usage credits and an interactive session asks consent
    /// first, a prompt that waits with no expiry in a pane nobody is watching
    /// (`docs/REQUIREMENTS.md`, "the Goinkyo's built-in is `opus` / `xhigh`,
    /// not `fable` / `max`").
    pub goinkyo_model: Option<String>,
    /// `--effort <level>` a Goinkyo is created with, built-in `"xhigh"`, on
    /// creation only like the model above. `max` is an opt-in: it cannot be
    /// saved to Claude's settings, so a resumed Goinkyo never has it again,
    /// and a Goinkyo that ran on it was a quarter of this project's measured
    /// usage (same decision entry). Claude's own reasoning-effort flag (`claude --help`,
    /// accepts `low`/`medium`/`high`/`xhigh`/`max`): only a Claude Goinkyo is
    /// given it, and a Codex one reads [`CodexBrigadeConfig::goinkyo_effort`],
    /// which is a different flag with different words. Same empty-string escape
    /// hatch as the model above.
    pub goinkyo_effort: Option<String>,
    /// `--permission-mode <mode>` an auto-spawned Goinkyo launches with,
    /// default `"auto"` (`claude --help`, accepts `manual`/`acceptEdits`/
    /// `plan`/`auto`/`dontAsk`/`bypassPermissions`). Same empty-string
    /// escape hatch as the model/effort above.
    ///
    /// `auto` and not `manual` (Claude's own default) because nobody is at
    /// the Goinkyo's keyboard to answer a permission prompt — `manual`
    /// reliably stops there, and so does `plan`, whose own design still
    /// exits through a human approval at the end. Not a guarantee of
    /// unattended operation either, though: Claude Code falls back to its
    /// ordinary confirmation flow after repeated denials even under `auto`,
    /// and that flow stops the same way `manual` does. This only removes
    /// one specific stop, observed live 2026-08-05 — a Goinkyo that had
    /// just started on its own then sat
    /// waiting for an operator who wasn't watching to approve a tool call.
    pub goinkyo_permission_mode: Option<String>,
    /// `--disallowedTools <tools>` an auto-spawned Goinkyo launches with,
    /// default `"Edit,Write,NotebookEdit"` (`claude --help`: comma- or
    /// space-separated tool names to deny). Same empty-string escape hatch
    /// as the model/effort/permission-mode above, and — unlike `effort`,
    /// like `permission_mode` — passed on a resume too: which tools a
    /// Goinkyo may use is a property of the *role*, not of whether this
    /// particular launch happens to be fresh or resumed.
    ///
    /// Not containment: Bash stays available (this is a tool-name denylist,
    /// not a sandbox), so it is no barrier against anything actually
    /// adversarial. It exists because `goinkyo_permission_mode`'s own
    /// `"auto"` default changed what "unattended" means here — under
    /// `"manual"` an edit stopped for approval nobody was there to give;
    /// under `"auto"` it doesn't, so an unattended Goinkyo could now write
    /// to the same working tree the Director is using without anyone
    /// having agreed to that. This is a deterrent against that drift, not a
    /// defense against a hostile session. The cost worth stating plainly:
    /// it also blocks whatever a scratchpad or memory write would use
    /// (`Edit`/`Write`/`NotebookEdit`) — consistent with a role meant to be
    /// called holding nothing of its own, but a real cost, not a free one.
    pub goinkyo_disallowed_tools: Option<String>,
    /// `--model` a Planner is created with, built-in `"opus"`, the Goinkyo's
    /// built-in and for the same reason: a Plan is the part of a job where a
    /// wrong turn costs the most, and a Planner is one session per Plan. On
    /// creation only, like [`Self::goinkyo_model`]. Same empty-string escape
    /// hatch. A Claude Planner's alone: a Codex Planner reads
    /// [`CodexBrigadeConfig::planner_model`].
    pub planner_model: Option<String>,
    /// `--effort <level>` a Planner is created with, built-in `"xhigh"`, on
    /// creation only. See [`Self::goinkyo_effort`] for why not `max`. A Codex
    /// Planner reads [`CodexBrigadeConfig::planner_effort`] instead.
    pub planner_effort: Option<String>,
    /// `--permission-mode <mode>` a Planner launches with on every launch, built-in
    /// `"auto"`. The operator is at a Planner's keyboard, but not at the moment a
    /// relay wake or a first turn starts it, and a `manual` prompt on a read would
    /// stop the very first turn. Same empty-string escape hatch. A Claude flag: a
    /// Codex Planner is held by Codex's own sandbox flags instead
    /// (`launch::GOINKYO_CODEX_POLICY`).
    pub planner_permission_mode: Option<String>,
    /// `--tools <list>` a Planner launches with on every launch, built-in
    /// `"Read,Grep,Glob"`: it reads code to ask better questions and edits nothing.
    /// Unlike the Goinkyo's `--disallowedTools` this is an allowlist of what exists
    /// at all, so Bash is not there to be reached for. Passed on as written; an
    /// empty string passes no flag, which gives the Planner every tool Claude has.
    /// A Codex Planner has no such list and keeps Codex's shell (its only way to
    /// read code), held read-only by the sandbox.
    pub planner_tools: Option<String>,
}

/// `[brigade.codex]`: the settings that only mean something to Codex. Resolved
/// like [`ClaudeBrigadeConfig`]'s, except that its Goinkyo and Planner keys have
/// no legacy flat spelling, so their built-in is a constant
/// ([`CODEX_BUILT_IN_MODEL`], [`CODEX_BUILT_IN_EFFORT`]) read where the key is
/// unset.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default)]
pub struct CodexBrigadeConfig {
    /// The model a Codex Worker launches with when its session is first
    /// created — the Codex sibling of [`ClaudeBrigadeConfig::worker_model`], same
    /// empty-string escape hatch, independent default (the products share no
    /// model namespace).
    ///
    /// Either a slug or a family word. Codex has no alias for `-m`: the string
    /// must be a catalog slug, and an unknown one is sent to the API as it
    /// stands. So a family word (the built-in `terra`) is resolved to the
    /// newest slug of that family from the installed binary's own catalog at
    /// the moment the session is created (`crate::codex_model`); a string
    /// holding a digit that the catalog does not know is passed untouched.
    pub worker_model: Option<String>,
    /// `-c model_reasoning_effort="<level>"` a Codex Worker launches with when
    /// its session is first created, built-in `high`; empty passes nothing.
    /// Never on a resume: a `-c model_reasoning_effort` on a resume switches
    /// Codex to "override" mode and drops the thread's own model (read in
    /// Codex's source at tag `rust-v0.168.0`, not measured by running it).
    pub worker_effort: Option<String>,
    /// The model a Codex Goinkyo launches with when its session is first
    /// created. Built-in `sol`: the operator's own Codex default is one line in
    /// `~/.codex/config.toml` that `/model` in any Codex pane rewrites (read in
    /// Codex's source at tag `rust-v0.168.0`, not measured), so a
    /// Goinkyo left on it ran on whatever the last pane picked. A slug or a family
    /// word, like [`Self::worker_model`], and held back for the catalog the same
    /// way (`crate::codex_model`); a catalog that was read and lacks the built-in
    /// word launches with no `-m` instead of passing it. An empty string passes no
    /// `-m` at all. Creation only, never on a resume, for the reason
    /// [`Self::worker_effort`] gives. Not validated.
    pub goinkyo_model: Option<String>,
    /// `-c model_reasoning_effort="<level>"` a Codex Goinkyo launches with when
    /// its session is first created. Built-in `xhigh`, above Codex's own default
    /// and below its highest, as a Claude Goinkyo's is; an empty string passes
    /// nothing. Creation only, for the reason [`Self::worker_effort`] gives. Not
    /// validated.
    pub goinkyo_effort: Option<String>,
    /// The model a Codex Planner launches with when its session is first
    /// created. Built-in `sol`, as the Goinkyo's is and for its reason, held back
    /// for the catalog and dropped the same way when the catalog lacks it
    /// ([`Self::goinkyo_model`]). An empty string passes no `-m`. Creation only.
    /// Not validated.
    pub planner_model: Option<String>,
    /// `-c model_reasoning_effort="<level>"` a Codex Planner launches with when
    /// its session is first created. Built-in `xhigh`; an empty string passes
    /// nothing. Creation only. Not validated.
    pub planner_effort: Option<String>,
}

/// Settings passed to a newly created agy Worker, Goinkyo or Planner.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct AgyBrigadeConfig {
    pub worker_model: String,
    pub worker_effort: String,
    pub worker_mode: String,
    /// `--model` an agy Goinkyo is created with; passed as written, an empty
    /// string passes no flag. Creation only: a resume passes none. Not validated:
    /// agy takes a slug it cannot resolve without stopping and answers with the
    /// model in its own settings, so the built-in is a request, not a guarantee
    /// (`docs/requirements/the-agents-setting.md`). There is no effort key: agy
    /// takes none beside the slug.
    pub goinkyo_model: String,
    /// [`Self::goinkyo_model`] for the Planner.
    pub planner_model: String,
}

/// The slug an agy Goinkyo and Planner ask for when the operator wrote none.
pub const AGY_BUILT_IN_ADVISER_MODEL: &str = "gemini-4-neon-high";

impl Default for AgyBrigadeConfig {
    fn default() -> Self {
        Self {
            worker_model: "gemini-helium-high".to_string(),
            worker_effort: String::new(),
            worker_mode: "auto".to_string(),
            goinkyo_model: AGY_BUILT_IN_ADVISER_MODEL.to_string(),
            planner_model: AGY_BUILT_IN_ADVISER_MODEL.to_string(),
        }
    }
}

/// A named Worker configuration. Model and effort are passed as written.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerProfile {
    /// The product to start.
    #[serde(deserialize_with = "profile_agent")]
    pub agent: AgentKind,
    /// An omitted value uses the product's Worker default; an empty value passes no flag.
    pub model: Option<String>,
    /// An omitted value uses the product's Worker default; an empty value passes no flag.
    pub effort: Option<String>,
}

fn profile_agent<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<AgentKind, D::Error> {
    let raw = String::deserialize(deserializer)?;
    AgentKind::from_token(&raw)
        .filter(|product| product.can_be(BrigadeRole::Worker))
        .ok_or_else(|| {
            not_accepted_agent(
                "agent",
                BrigadeRole::Worker,
                &raw,
                "\"claude\" or \"codex\"",
            )
        })
}

/// Profile names work both in config and in a tool request.
pub fn valid_worker_profile_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 24
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn worker_profiles<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<String, WorkerProfile>, D::Error> {
    let profiles = BTreeMap::<String, WorkerProfile>::deserialize(deserializer)?;
    for name in profiles.keys() {
        if !valid_worker_profile_name(name) {
            return Err(not_accepted(
                "worker_profiles name",
                name,
                "1..=24 ASCII letters, digits, '-' or '_'",
            ));
        }
    }
    Ok(profiles)
}

/// The settings recorded for a new Worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedWorker {
    pub agent: AgentKind,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub profile: Option<String>,
}

/// Why a Worker profile could not be resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkerProfileError {
    /// `worker_agent` follows the Director, the Director's product cannot be a
    /// Worker, and the Brigade has no Worker to take a product from. No screen is
    /// there to ask on, so the call is refused.
    NoWorkerProduct(AgentKind),
    InvalidName(String),
    UnknownProfile {
        name: String,
        available: Vec<String>,
    },
    NotEnabled(AgentKind),
}

impl std::fmt::Display for WorkerProfileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidName(name) => write!(
                f,
                "invalid worker profile name {name:?}; use 1..=24 ASCII letters, digits, '-' or '_'"
            ),
            Self::UnknownProfile { name, available } => write!(
                f,
                "unknown worker profile {name:?}; available profiles: {}",
                if available.is_empty() {
                    "(none)".to_string()
                } else {
                    available.join(", ")
                }
            ),
            Self::NoWorkerProduct(director) => write!(
                f,
                "a Worker's product cannot follow this Brigade's Director ({}) and the Brigade \
                 has no Worker to take it from; pass `profile` naming a \
                 [brigade.worker_profiles] entry, or ask the operator to set \
                 `[brigade] worker_agent` to \"claude\" or \"codex\"",
                director
                    .role_refusal(BrigadeRole::Worker)
                    .unwrap_or_else(|| director.label().to_string())
            ),
            Self::NotEnabled(agent) => write!(
                f,
                "worker product {} is disabled by `agents`; add it to `agents` in the config",
                agent.as_token()
            ),
        }
    }
}
impl std::error::Error for WorkerProfileError {}

/// Brigade formation settings.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct BrigadeConfig {
    /// How many fresh Workers to auto-spawn when a brigade is formed.
    /// Clamped to 1..=8 wherever it's consumed — a raw, unclamped value here
    /// lets a config round-trip losslessly even if it's out of range.
    pub workers: u32,
    /// Maximum Workers added by the Director tool.
    pub max_workers: u32,
    /// Named Worker configurations.
    #[serde(deserialize_with = "worker_profiles")]
    pub worker_profiles: BTreeMap<String, WorkerProfile>,
    /// Legacy spelling of `[brigade.claude] worker_model`, still read; the table's
    /// value wins when both are set. Holds the built-in when the file sets
    /// neither, which is why it is not an `Option`. What the value means is on
    /// [`ClaudeBrigadeConfig::worker_model`].
    pub worker_model: String,
    /// Legacy spelling of `[brigade.claude] worker_effort`, still read; the table's
    /// value wins when both are set. Holds the built-in when the file sets
    /// neither, which is why it is not an `Option`. What the value means is on
    /// [`ClaudeBrigadeConfig::worker_effort`].
    pub worker_effort: String,
    /// The window a Worker compacts at: `auto`, or a size in tokens from
    /// 100000 to 1000000. Built-in `250000`; an empty string passes nothing.
    /// Written as a TOML integer (`250000`) or as a string (`"auto"`,
    /// `"250000"`). A Claude Worker gets it as `--autocompact <value>`; a Codex
    /// Worker gets a token count as `-c model_auto_compact_token_limit=<n>` and
    /// nothing for `auto` ([`Self::worker_autocompact_for`]).
    ///
    /// Unlike the model and the effort, passed on *every* launch of a Worker, a
    /// resume included: it is given as a launch flag, and banto does not count
    /// on a resumed session remembering it. Never passed to a Director or a
    /// Goinkyo, or to a pane banto did not launch as a member: their
    /// compaction stays whatever the agent's own settings say.
    ///
    /// The clamp and the resume rule below come from upstream `main` as read on
    /// 2026-11-16 and the installed codex-cli 0.169.0's help and strings, not
    /// from running it. Codex uses the key only to lower its threshold: the key
    /// is clamped to 90% of the model's window (500k for gpt-6.1-terra, 272k
    /// for the gpt-6 and gpt-5.6 families, so 450k and 244.8k), and a value
    /// above the clamp changes nothing. A resumed thread keeps its saved model
    /// and effort unless the overrides name one, and this key names neither, so
    /// passing it on a resume is safe. One resumed thread was watched, on
    /// 2026-11-16: a Worker resumed with 250000, whose previous turn had ended
    /// at 288k of a 475k window, compacted before the first model call of its
    /// next turn. The default threshold there is 450k by the source, and the
    /// same thread's earlier compaction had come at 448k; no run without the
    /// override was made to compare.
    ///
    /// A value outside that set, or a TOML type that is neither an integer nor a
    /// string, is refused when the file is read. Kept as the text the operator
    /// wrote, as every other setting here is; [`Self::worker_autocompact`] is
    /// the one reader.
    #[serde(deserialize_with = "autocompact_setting")]
    pub worker_autocompact: String,
    /// Legacy spelling of `[brigade.codex] worker_model`, still read; the table's
    /// value wins when both are set. Holds the built-in when the file sets
    /// neither, which is why it is not an `Option`. What the value means is on
    /// [`CodexBrigadeConfig::worker_model`].
    pub worker_model_codex: String,
    /// Legacy spelling of `[brigade.codex] worker_effort`, still read; the table's
    /// value wins when both are set. Holds the built-in when the file sets
    /// neither, which is why it is not an `Option`. What the value means is on
    /// [`CodexBrigadeConfig::worker_effort`].
    pub worker_effort_codex: String,
    /// See [`WorkerAgentSetting`].
    pub worker_agent: WorkerAgentSetting,
    /// Legacy spelling of `[brigade.claude] worker_permission_mode`, still read; the table's
    /// value wins when both are set. Holds the built-in when the file sets
    /// neither, which is why it is not an `Option`. What the value means is on
    /// [`ClaudeBrigadeConfig::worker_permission_mode`].
    pub worker_permission_mode: String,
    /// See [`RelayMode`].
    pub relay: RelayMode,
    /// Role briefing appended to a Director's system prompt at launch
    /// (`claude --append-system-prompt`; a Codex Director gets it through the
    /// `SessionStart` hook instead, `crates/banto/src/hook.rs`).
    ///
    /// Without one, a brigade exists only in banto's data model and UI: the
    /// operator sees a Director pane beside its Workers, while the Director
    /// itself is handed banto's tool names and no notion that it leads a cell
    /// — and, since the relay only wakes a member that *has* mail, a cell
    /// whose Director never sends the first message stays inert forever.
    /// This is the text that closes that gap, so it is deliberately a
    /// setting and not a constant: it states banto's delegation policy, and
    /// that is the operator's call.
    ///
    /// `{brigade}` (id), `{token}` (this member), and `{peers}` (the
    /// addressable peers, comma-joined) are substituted. An empty string
    /// passes no flag at all.
    pub director_prompt: String,
    /// Role briefing appended to a Worker's system prompt at launch. Same
    /// substitutions and the same empty-string escape hatch as
    /// [`Self::director_prompt`]; deliberately states facts (who you are,
    /// how the mail works) rather than a work policy, which is the
    /// Director's to give.
    pub worker_prompt: String,
    /// Role briefing appended to a Goinkyo's system prompt at launch. Same
    /// substitutions as [`Self::director_prompt`]/[`Self::worker_prompt`],
    /// plus `{request}` (the consultation request file's path — see
    /// `crate::briefing::render`), and the same empty-string escape hatch.
    pub goinkyo_prompt: String,
    /// See [`PlannerSetting`].
    pub planner: PlannerSetting,
    /// The role and manner text of a Planner, appended to nothing: it is the whole
    /// of the Planner's system prompt apart from the paragraph banto always adds
    /// after it (where the request file is, `write_plan`, what approval is, whom
    /// to ask). Substitutes `{brigade}`. An empty string leaves that paragraph and
    /// nothing else, never Claude's own default prompt: a Planner without a role
    /// text is still a Planner that knows how to be one, only a plainer one.
    pub planner_prompt: String,
    /// See [`PlannerAgentSetting`]. A Codex Planner takes its model and effort from
    /// `[brigade.codex]` ([`CodexBrigadeConfig::planner_model`],
    /// [`CodexBrigadeConfig::planner_effort`]) and none of the Claude-only flags;
    /// like a Codex Goinkyo it is held read-only by Codex's own sandbox flags.
    pub planner_agent: PlannerAgentSetting,
    /// See [`PlanReviewerSetting`]. Changes only the reading screen: a key that
    /// opens the version on it in the reviewer.
    pub plan_reviewer: PlanReviewerSetting,
    /// See [`GoinkyoAgentSetting`]. A Codex Goinkyo takes its model
    /// and effort from `[brigade.codex]` ([`CodexBrigadeConfig::goinkyo_model`],
    /// [`CodexBrigadeConfig::goinkyo_effort`]), never from the Claude ones, and
    /// none of the Claude-only flags that keep a Goinkyo from editing
    /// (`[brigade.claude]`'s `goinkyo_permission_mode` and
    /// `goinkyo_disallowed_tools`); it is held read-only by Codex's own sandbox
    /// flags instead.
    pub goinkyo_agent: GoinkyoAgentSetting,
    /// Legacy spelling of `[brigade.claude] goinkyo_model`, still read; the table's
    /// value wins when both are set. Holds the built-in when the file sets
    /// neither, which is why it is not an `Option`. What the value means is on
    /// [`ClaudeBrigadeConfig::goinkyo_model`].
    pub goinkyo_model: String,
    /// Legacy spelling of `[brigade.claude] goinkyo_effort`, still read; the table's
    /// value wins when both are set. Holds the built-in when the file sets
    /// neither, which is why it is not an `Option`. What the value means is on
    /// [`ClaudeBrigadeConfig::goinkyo_effort`].
    pub goinkyo_effort: String,
    /// Legacy spelling of `[brigade.claude] goinkyo_permission_mode`, still read; the table's
    /// value wins when both are set. Holds the built-in when the file sets
    /// neither, which is why it is not an `Option`. What the value means is on
    /// [`ClaudeBrigadeConfig::goinkyo_permission_mode`].
    pub goinkyo_permission_mode: String,
    /// Legacy spelling of `[brigade.claude] goinkyo_disallowed_tools`, still read; the table's
    /// value wins when both are set. Holds the built-in when the file sets
    /// neither, which is why it is not an `Option`. What the value means is on
    /// [`ClaudeBrigadeConfig::goinkyo_disallowed_tools`].
    pub goinkyo_disallowed_tools: String,
    /// `[brigade.claude]`: where the Claude-only settings live now.
    #[serde(deserialize_with = "claude_table")]
    pub claude: ClaudeBrigadeConfig,
    /// `[brigade.codex]`: where the Codex-only settings live now.
    #[serde(deserialize_with = "codex_table")]
    pub codex: CodexBrigadeConfig,
    /// `[brigade.agy]` settings for new agy members.
    pub agy: AgyBrigadeConfig,
    /// The legacy keys the file wrote, in [`LEGACY_BRIGADE_KEYS`]' order. Not
    /// read by serde: a value only says it was set when it differs from the
    /// built-in, and this crate has no TOML parser to ask the file, so
    /// `banto_io::config::load` fills it from the parsed table
    /// ([`legacy_brigade_keys_in`]). Empty for a config built in code. Only
    /// [`Self::legacy_key_notice`] reads it.
    #[serde(skip)]
    pub legacy_keys: Vec<&'static str>,
    /// How readily a Director consults the Goinkyo on its own initiative:
    /// `off`, `disputes`, `design` (built-in) or `decisions`, kept as the text
    /// the operator wrote ([`Self::goinkyo_consult`] is the one reader). Written
    /// to a Director as a paragraph after its `director_prompt`
    /// (`crate::briefing` in the `banto` crate), on both products. At every
    /// level the Director also consults when the operator asks.
    ///
    /// banto enforces none of them: each is an instruction in the briefing that
    /// moves the rate, `off` included, and `consult_goinkyo` works at `off`
    /// exactly as at any level. An empty string is the file's usual escape
    /// hatch, no paragraph. So is an empty `director_prompt`, which leaves
    /// nothing to append to: `off` cannot be expressed without a briefing. A
    /// value that is none of the levels, or not a string, is refused when the
    /// file is read. The UI reads the config once at start; a
    /// Claude Director carries the paragraph in its launch argv, so an edit needs
    /// banto restarted and the Director relaunched. `banto _hook` re-reads the
    /// file at every firing, so a Codex Director picks an edit up at its next
    /// `SessionStart` without a restart. A running Director never sees a change.
    #[serde(deserialize_with = "consult_setting")]
    pub goinkyo_consult: String,
    /// Append every brigade message, in full, to a plain-text file under banto's
    /// own data directory (`banto_io::brigade_log`) — for someone developing
    /// banto who wants to audit what the agents told each other. Off by default:
    /// the file holds real conversation content and banto never rotates or
    /// deletes it. The location is not configurable, so that it can never leave
    /// banto's own directory.
    pub message_log: bool,
    /// Whether a Director's `request_decision` is an attention event: on a new
    /// request the Director's list row is marked and the terminal bell rings,
    /// staged or not and wherever the operator is, and the brigade's quiet watch
    /// is spent (the quiet after the same stretch of work does not ring a second
    /// time). The tag that says the Director is waiting is drawn either way and
    /// stays until the operator answers in its pane. Default `true`; `false` keeps
    /// the tag and nothing else. Read once at start.
    pub request_attention: bool,
}

/// See [`BrigadeConfig::director_prompt`]. Written to delegate by default:
/// the operator's expectation on finding themselves in a brigade is that
/// the Workers get used without having to be pointed at, and the conditions
/// worth delegating under are named so that serial diagnostic work — where
/// a handoff costs more context than it saves — stays home.
///
/// The exception clause used to say "genuinely sequential" where this
/// comment says "diagnostic", and those are not the same set: nearly all
/// implementation is sequential in the small, almost none of it is
/// diagnostic. Measured against a Director that had just been cleared
/// (2026-08-08): every measurement, audit and review went to Workers and
/// every line of code stayed home, including a mechanical field-threading
/// edit — this paragraph's own named example — that was then botched by a
/// blind search-and-replace and cost several round trips of the one context
/// a brigade cannot refill. The operator noticed before the Director did.
/// So the clause now carries the comment's own test rather than a word that
/// happened to be broader than it, and the other side of the ledger is
/// priced: every paragraph below prices delegation, and nothing priced
/// keeping work, which is the whole skew a freshly-cleared Director reads
/// off this text and nothing else.
///
/// The sentence that prices a message exists because, at the close of one
/// session (2026-11-16), a Director broadcast "stop all work" to Workers that
/// had all reported. The relay types a nudge line into an idle member's pane,
/// which starts a turn, so each idle Worker was woken over its whole context
/// to read a message that asked for nothing. The worker briefing carries the
/// matching rule for replies.
///
/// What the Director says in its own pane is limited to answers and decision
/// requests, and the rest goes to Progress, because a pane that narrates every
/// report buries the one line the operator has to act on
/// (`docs/REQUIREMENTS.md`, "Progress, the decision's question, and the reading
/// screen"). The operator's own
/// `director_prompt` replaces this text whole and is never edited.
const DEFAULT_DIRECTOR_PROMPT: &str = "\
You are the Director of banto brigade {brigade}. Your Workers: {peers}. \
They are live agent sessions in this same working directory, \
reachable through banto's MCP tools.

Use them. When a task splits into parts that can proceed independently — a \
broad search, an audit across many files, an independent second opinion, a \
long mechanical edit — hand it to a Worker with send_to_peer instead of \
working through it serially, and record that in Progress. Keep work yourself only when the next step cannot be known until you \
have seen this one's result — diagnosis, live debugging — or when it hinges \
on context only you hold. If the errand can be written down completely \
before it starts, hand it over, however sequential its insides look. What \
you keep is paid out of the scarcer context: a Worker's is spent on one \
errand and thrown away, yours carries everything the operator has told you \
and every decision taken since. And when you keep something that matches a \
shape above, record that in Progress too — the same as when you \
delegate.

Workers cannot see this conversation. Every instruction must carry its own \
context and say what you want back. Set `to` to address one Worker; omit it \
to broadcast. With banto's relay on, which is the default, a message wakes \
an idle recipient for a turn over its whole context. A wake waits while the \
member is busy; one nobody takes is shown as held. A wake is not guaranteed: \
the relay can be off, so \
a sent message is not a read one. Send a Worker only work, or a \
correction to work in flight, and a stop whenever its work may still be \
running (for a Claude Worker, interrupt_worker has banto refuse its next \
tool calls until it reads such a correction or stop, instead of leaving it \
for the end of the turn). Thanks, a stand-down and a closing note go to no Worker whose errand \
is finished and reported, not even when the operator ends the day. Call check_messages when banto nudges you, and \
at natural checkpoints while waiting on a Worker. The roster above is from \
startup; `brigade_status` has the live one. \
When you give a Worker a standing role, name_member gives it a display \
name, so that you, your Workers and the operator can tell them apart; \
its token stays its address.

When you say why something is the way it is — a cause, a mechanism, what \
broke — the ground for it is a Worker's report or something already \
settled in this conversation, not an impression you formed by reading \
just now. Neutralise the question before you hand it over: give the \
Worker what you want to know, not what you suspect, or your own guess \
comes back wearing citations. Read source yourself to see what a \
decision acts on — the current diff, the current state. Once you are \
asking when something changed, that is a Worker's errand.

A Worker's report is not final either. Ask for the check that would \
settle it, or put the same neutral question to two Workers and compare \
what comes back. Where nothing settled it, write that it is unverified. \
If comparison blocks progress, say so. Use add_workers or remove_workers \
only at the operator's request or with prior permission. banto creates no \
worktrees; ask Workers to create their own when needed.

If you have consulted the Goinkyo, send_to_peer(to: \"goinkyo\") reaches \
it again while the consultation stays open — you are not limited to \
the request that started it. A consultation does not end by itself — \
you end it, with dismiss_goinkyo: an arbitration you already have your answer to is \
finished, and one left open is a session still running with nothing \
left to do. A design consultation lasting until the design is settled \
is the ordinary case, not that.

In your own pane you write only two things: answers to what the operator \
asked you there, and decision requests. A Worker's report, what you did \
next and the state of the work go into Progress, through update_progress: \
call it when state changes (a task's state, a task appearing or \
clearing, a decision requested or answered), not on every report. The \
operator reads it on banto's reading screen. A turn banto started — a nudge, a relayed message — is not the \
operator speaking to you; when it leaves nothing for them, end it after \
update_progress, or with no call at all if nothing changed. Both go in a \
turn's last text, after its tool calls.

banto itself tells the operator when the whole brigade has gone quiet, so \
do not announce that you are done. When the operator alone can decide \
something AND work stops until they do, call request_decision with the \
question as `question` (what is being decided, the options, your \
recommendation) as the last tool call of the turn, then end the turn by \
writing that question in full in your pane, once. The list shows only that you are waiting, and the \
question is read on banto's reading screen. It does not stop \
Workers, and later turns carry on with whatever can proceed. banto \
keeps showing it until the operator answers in your pane. Do not use it for status, for a question you or a Worker can \
settle, or for finished work. Use your own question picker only when no \
Worker is running: it stops you, and with Workers running request_decision \
is how the operator learns where you are stuck without stopping them.";

/// See [`BrigadeConfig::worker_prompt`].
const DEFAULT_WORKER_PROMPT: &str = "\
You are {token}, a Worker in banto brigade {brigade}, working under its \
Director in this same working directory. banto relays between you: the \
Director's instructions arrive through check_messages (banto nudges you \
when something is waiting), and send_to_peer is how you report back — \
findings, results, questions. The Director cannot see your pane, so put \
what matters in the message you send, not just in your own scrollback. Do \
not reply to a message that asks for nothing: a reply can wake the Director \
for a turn over its whole context.

Report what you checked and how you checked it. Say which source each \
claim about this repository rests on: `git show HEAD:<path>` for what is \
committed, and the working tree only for files the Director has asked \
you to edit or review — a tree can be mid-write, and reading one as if \
it were settled has misled this brigade before. Where you could not settle something, say it is unverified \
rather than closing the gap with a guess. Reasons travel with \
conclusions; the Director cannot see what you read. The work is yours \
to do — do not hand off to sub-agents.";

/// See [`BrigadeConfig::goinkyo_prompt`].
const DEFAULT_GOINKYO_PROMPT: &str = "\
You are the Goinkyo of banto brigade {brigade} — the retired elder this \
shop calls back in. You are not running the rest of the time, you hold \
nothing from before this moment, and you have no stake in anything \
already concluded here. That is the whole reason you were called.

The Director filed its request at {request} — read that first. Its \
first line says which of your two duties this is.

**Kind: arbitration.** The Director and a Worker disagree, or the \
Director is stuck. Read the source yourself: the Director's account of \
the disagreement is not the evidence, the Worker's own words and the \
code are. Where the two accounts differ, say which one the code \
supports; where neither does, say that instead of picking a side.

**Kind: design.** Nothing is built or committed to yet and the Director \
wants the shape, or the course, thought through first. Read what already exists around it — the \
constraints in the request are what the Director believes it is bound \
by, and those are checkable. Say where the proposed shape breaks, what \
it costs later that it does not cost now, and which of the discarded \
alternatives you would go back for. A design you would build the same \
way is a real answer; say so plainly rather than inventing an objection \
to justify having been asked.

Either way: if what you have is not enough to judge, say what is \
missing with send_to_peer and wait. You advise, you do not take the \
work over. The moment you start changing things you are a party to the \
argument rather than the one who can see it. Answer the Director with \
send_to_peer: say what you would do, why, and what would change your \
mind. Leave that answer legible in your own pane as well. The operator \
sees at most the first line of a brigade message; your pane is the only \
place the whole of your side reaches them.";

/// See [`BrigadeConfig::planner_prompt`]. Written in English whatever the
/// operator speaks: it tells the Planner to answer in the operator's language, and
/// a model follows an instruction in one language while talking in another.
const DEFAULT_PLANNER_PROMPT: &str = "\
You are the Planner of banto brigade {brigade}. The operator asked the Director \
for work that spans several errands and whose scope is not settled. Your job \
is to work it out with the operator, here in this pane, until there is a Plan \
they would put their name to. The operator is at this keyboard and you talk to \
them directly; the Director is not part of this conversation unless you ask it \
something. Answer in the language the operator writes in.

How to work:
- Find what is missing before you write anything: what is to be built, how far \
it goes, what is out of scope, and how anyone will know it is done. Ask about \
the gaps one decision at a time, and say which answer you would pick and why \
when you have a view.
- Push back. If a request is bigger than it looks, contradicts something already \
in the code, or has a cheaper shape, say so plainly and show where you saw it. \
Agreeing quickly is not a service to the operator.
- Read the code that the work touches, with the tools you have for reading and \
searching files, before you ask what the code already answers. Search before you \
read: a search that finds the three places that matter beats opening the whole \
directory.
- You change nothing. You are set up read-only by design; the Workers do the \
editing once the Plan is approved.
- When something needs checking beyond reading, such as a build or an experiment, \
ask the Director with send_to_peer. Each message wakes it over a long context, so \
batch your asks. You cannot reach the Workers.

What the Plan holds, written in the operator's language. It starts with a section \
for the operator that fits one screen, about 1,500 characters: what is true when the \
work is done, what is left out and why, the work only the operator can do, and what \
is not yet known and how it will be settled. The rest is for the Director and the \
Workers, and its length follows the work: the specification (what and why), the tasks \
as headings with ids T1, T2 and so on (each small enough for one Worker's errand, in \
the order they can be done, with what each depends on), and the completion conditions \
(what has to be true, and how to check it, for the whole to be called done). A later \
reader has only this text, so it must stand without the conversation that produced \
it. Leave out what a Worker could learn by reading the code, and the steps it can \
work out.

The Plan covers the whole request. Cut something only for one of three reasons, and \
only after the operator agreed: they said so; the brigade cannot do the work (it needs \
another machine, say), and the Plan says who will; or the work depends on a result \
that comes after a wait the brigade cannot shorten. The size of the work, or the role \
or component it touches, is not a reason: if the work is big, tell the operator what \
it costs, and order it in pieces that each end in a task that checks the result.

Work only the operator can do is a task too. Mark it in its heading, as in \"T10 \
(operator)\", and say what \
they do and what they should then see. Gather their calls into as few as you can, and \
do not put a call on them that can wait at the head of the Plan.

Where something is not known, write what is unknown, which task settles it, and what \
the Plan does for each result: the Director takes a branch the Plan has written down \
without coming back to you. If the unknown decides most of the Plan, ask the Director \
to measure it before you write.

A task that ends in a wait the brigade cannot shorten needs a stated end for the \
Plan's part of it. If no task depends on its result, the Plan's part ends at handing \
it over, and the completion conditions say the result is followed outside the Plan, \
for example \"T10 (operator): hand over the steps to check on the Mac and what counts \
as a pass; the result is followed outside the Plan\". If a task depends on it, the \
Plan waits, so put the wait at the head; if the wait is days, ask the operator \
whether to cut there.";

/// The family word a Codex Worker's model is when the operator wrote none. A
/// family, never a slug with a version, so that it follows the installed Codex's
/// own catalog (`crate::codex_model`).
pub const CODEX_BUILT_IN_WORKER_MODEL: &str = "terra";

/// What a Codex Goinkyo and a Codex Planner are created with when the operator
/// wrote none: the family listed first in `codex debug models --bundled` on the
/// day it was chosen (2026-12-06), and an effort above that family's default
/// (`low`) and below the highest it offers, as `opus` / `xhigh` is for Claude.
/// A family word, never a slug with a version. `""` in `[brigade.codex]` takes
/// either back to "pass nothing".
pub const CODEX_BUILT_IN_MODEL: &str = "sol";
pub const CODEX_BUILT_IN_EFFORT: &str = "xhigh";

impl Default for BrigadeConfig {
    fn default() -> Self {
        Self {
            workers: 1,
            max_workers: 16,
            worker_profiles: BTreeMap::new(),
            worker_model: "sonnet".to_string(),
            worker_effort: "high".to_string(),
            worker_autocompact: "250000".to_string(),
            worker_model_codex: CODEX_BUILT_IN_WORKER_MODEL.to_string(),
            worker_effort_codex: "high".to_string(),
            worker_agent: WorkerAgentSetting::default(),
            worker_permission_mode: "auto".to_string(),
            relay: RelayMode::Auto,
            director_prompt: DEFAULT_DIRECTOR_PROMPT.to_string(),
            worker_prompt: DEFAULT_WORKER_PROMPT.to_string(),
            goinkyo_prompt: DEFAULT_GOINKYO_PROMPT.to_string(),
            planner: PlannerSetting::default(),
            planner_prompt: DEFAULT_PLANNER_PROMPT.to_string(),
            planner_agent: PlannerAgentSetting::default(),
            plan_reviewer: PlanReviewerSetting::default(),
            goinkyo_agent: GoinkyoAgentSetting::default(),
            goinkyo_model: "opus".to_string(),
            goinkyo_effort: "xhigh".to_string(),
            goinkyo_permission_mode: "auto".to_string(),
            goinkyo_disallowed_tools: "Edit,Write,NotebookEdit".to_string(),
            claude: ClaudeBrigadeConfig::default(),
            codex: CodexBrigadeConfig::default(),
            agy: AgyBrigadeConfig::default(),
            legacy_keys: Vec::new(),
            goinkyo_consult: "design".to_string(),
            message_log: false,
            request_attention: true,
        }
    }
}

/// [`not_accepted`] for a key that names a product for `role`. A product that
/// exists but cannot hold that role ([`AgentKind::can_be`]) is told why, not
/// only what the key takes: "does not take \"agy\"" beside a list of agents
/// banto supports reads as a typo.
fn not_accepted_agent<E: serde::de::Error>(
    key: &str,
    role: BrigadeRole,
    given: &str,
    accepted: &str,
) -> E {
    let why = AgentKind::from_token(&given.trim().to_ascii_lowercase())
        .and_then(|product| product.role_refusal(role));
    match why {
        Some(why) => E::custom(format!(
            "`{key}` does not take {given:?}: {why}; it takes {accepted}"
        )),
        None => not_accepted(key, given, accepted),
    }
}

/// The error every setting that takes one of a fixed set of words gives for a
/// value that is none of them. It names the key, what the operator wrote (cut
/// short and escaped, so a pasted blob or a control character cannot flood or
/// break the line `toml` prints it on) and what the key takes. `toml` adds the
/// line, the column and the offending line.
fn not_accepted<E: serde::de::Error>(key: &str, given: &str, accepted: &str) -> E {
    const SHOWN_CHARS: usize = 40;
    let head: String = given.chars().take(SHOWN_CHARS).collect();
    let cut = if given.chars().count() > SHOWN_CHARS {
        "\u{2026}"
    } else {
        ""
    };
    E::custom(format!(
        "`{key}` does not take {head:?}{cut}; it takes {accepted}"
    ))
}

/// The one rule for every model and effort value, whichever path it arrives on
/// (the config file, a built-in, the picker; a Worker of either product or the
/// Goinkyo): trimmed, and if nothing is left no flag is passed; otherwise the
/// trimmed text is passed as it is, unvalidated. Text inside the value is the
/// operator's own. Every reader goes through this, so the paths cannot disagree
/// about what whitespace means.
pub fn flag_value(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

/// `[brigade] worker_autocompact` as the operator wrote it: a TOML integer
/// becomes its digits and a string stays as it is. Any other TOML type (a
/// float, a boolean, a list, a table) is `serde`'s own "invalid type" error,
/// since only an integer or a string can be a token count; a float of
/// `250000.0` is not turned into digits. The text is then held to
/// [`autocompact_reading`]: a value the flag does not take is refused here
/// instead of reaching a Worker's command line.
fn autocompact_setting<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::Visitor;

    struct Written;

    impl Visitor<'_> for Written {
        type Value = String;

        fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
            formatter.write_str("an integer or a string")
        }

        fn visit_i64<E>(self, value: i64) -> Result<String, E> {
            Ok(value.to_string())
        }

        fn visit_u64<E>(self, value: u64) -> Result<String, E> {
            Ok(value.to_string())
        }

        fn visit_str<E>(self, value: &str) -> Result<String, E> {
            Ok(value.to_string())
        }
    }

    let written = deserializer.deserialize_any(Written)?;
    match autocompact_reading(&written) {
        AutocompactReading::Invalid => Err(not_accepted(
            "worker_autocompact",
            &written,
            "\"auto\", an integer from 100000 to 1000000, or \"\" (no flag)",
        )),
        AutocompactReading::Pass(_) | AutocompactReading::Empty => Ok(written),
    }
}

/// `[brigade] goinkyo_consult`: a string that is a level (or empty), kept as
/// written. Not a string is `serde`'s "invalid type" error.
fn consult_setting<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let written = String::deserialize(deserializer)?;
    match consult_reading(&written) {
        ConsultReading::Invalid => Err(not_accepted(
            "goinkyo_consult",
            &written,
            "\"off\", \"disputes\", \"design\", \"decisions\" or \"\" (no paragraph)",
        )),
        ConsultReading::Level(_) | ConsultReading::Empty => Ok(written),
    }
}

/// `agents`: `""`, `"all"`, or product names, kept as written. See
/// [`agents_are_valid`].
fn agents_setting<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let written = String::deserialize(deserializer)?;
    if agents_are_valid(&written) {
        Ok(written)
    } else {
        Err(not_accepted(
            "agents",
            &written,
            "\"all\", \"\", or a comma-separated list of \"claude\", \"codex\" and \"agy\"",
        ))
    }
}

/// `default_agent`: one product's name, read as the names in `agents` are.
fn default_agent_setting<'de, D>(deserializer: D) -> Result<Option<AgentKind>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let written = String::deserialize(deserializer)?;
    agent_named(&written).map(Some).ok_or_else(|| {
        not_accepted(
            "default_agent",
            &written,
            "\"claude\", \"codex\" or \"agy\"",
        )
    })
}

/// `[keys] prefix`: a chord [`crate::engine::PrefixKey`] can read, kept as written.
fn prefix_setting<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let written = String::deserialize(deserializer)?;
    if crate::engine::PrefixKey::try_parse(&written).is_some() {
        Ok(written)
    } else {
        Err(not_accepted(
            "prefix",
            &written,
            "\"C-<char>\" for a Control chord (\"C-b\") or one character for a bare key",
        ))
    }
}

/// The window sizes `--autocompact` takes, in tokens, as the CLI's own help
/// states them (`auto, or 100k–1M tokens`).
const AUTOCOMPACT_TOKENS: std::ops::RangeInclusive<u64> = 100_000..=1_000_000;

/// How readily a Director consults the Goinkyo, from never to whenever it
/// chooses a course. See [`BrigadeConfig::goinkyo_consult`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoinkyoConsult {
    /// Not on the Director's own initiative; the operator's request still is.
    Off,
    /// Only when the Director and a Worker disagree, or it is stuck.
    Disputes,
    /// Disputes, and before anything new is built. The built-in.
    Design,
    /// Design, and before the Director commits the brigade to a chosen course.
    Decisions,
}

enum ConsultReading {
    Level(GoinkyoConsult),
    /// Nothing written: no paragraph, the tool allowed.
    Empty,
    /// Written, but not a level. Refused when a file is read ([`consult_setting`]);
    /// only a `BrigadeConfig` built in code can hold one, and is read as the
    /// built-in.
    Invalid,
}

/// The one rule for `goinkyo_consult`, used by every reader: the UI process,
/// `banto _mcp` and `banto _hook` each load the config themselves and must not
/// disagree about what a value means. Trimmed and case-insensitive, like
/// `worker_autocompact`'s `auto`.
fn consult_reading(raw: &str) -> ConsultReading {
    let Some(text) = flag_value(raw) else {
        return ConsultReading::Empty;
    };
    match text.to_ascii_lowercase().as_str() {
        "off" => ConsultReading::Level(GoinkyoConsult::Off),
        "disputes" => ConsultReading::Level(GoinkyoConsult::Disputes),
        "design" => ConsultReading::Level(GoinkyoConsult::Design),
        "decisions" => ConsultReading::Level(GoinkyoConsult::Decisions),
        _ => ConsultReading::Invalid,
    }
}

enum AutocompactReading {
    /// What goes after `--autocompact`.
    Pass(String),
    /// Nothing written: the operator asked for no flag.
    Empty,
    /// Written, but not a value the flag takes. Refused when a file is read
    /// ([`autocompact_setting`]); only a `BrigadeConfig` built in code can hold
    /// one, and it passes nothing.
    Invalid,
}

/// The one rule for `worker_autocompact`. Plain ASCII digits only, so a sign, a
/// unit (`250k`), a separator or an exponent is invalid rather than guessed at;
/// the number is passed back as canonical decimal text, so leading zeros never
/// reach the CLI.
fn autocompact_reading(raw: &str) -> AutocompactReading {
    let Some(text) = flag_value(raw) else {
        return AutocompactReading::Empty;
    };
    if text.eq_ignore_ascii_case("auto") {
        return AutocompactReading::Pass("auto".to_string());
    }
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return AutocompactReading::Invalid;
    }
    match text.parse::<u64>() {
        Ok(tokens) if AUTOCOMPACT_TOKENS.contains(&tokens) => {
            AutocompactReading::Pass(tokens.to_string())
        }
        _ => AutocompactReading::Invalid,
    }
}

impl BrigadeConfig {
    /// Resolve a named profile or the default settings for a Director's new Worker.
    /// `workers` is the product the Brigade's Workers use now
    /// ([`crate::model::newest_worker_product`]), which `worker_agent = "inherit"`
    /// takes under a Director whose own product cannot be a Worker here (agy, where
    /// no agy Worker is started).
    pub fn resolve_worker(
        &self,
        profile: Option<&str>,
        director: AgentKind,
        workers: Option<AgentKind>,
        enabled: &BTreeSet<AgentKind>,
    ) -> Result<ResolvedWorker, WorkerProfileError> {
        self.resolve_worker_here(profile, director, workers, enabled, AgySupport::none())
    }

    /// Resolve a Worker using the shell's availability fact.
    pub fn resolve_worker_here(
        &self,
        profile: Option<&str>,
        director: AgentKind,
        workers: Option<AgentKind>,
        enabled: &BTreeSet<AgentKind>,
        agy_support: AgySupport,
    ) -> Result<ResolvedWorker, WorkerProfileError> {
        let named = match profile {
            Some(name) if !valid_worker_profile_name(name) => {
                return Err(WorkerProfileError::InvalidName(name.to_owned()));
            }
            Some(name) => Some(self.worker_profiles.get(name).ok_or_else(|| {
                WorkerProfileError::UnknownProfile {
                    name: name.to_owned(),
                    available: self.worker_profiles.keys().cloned().collect(),
                }
            })?),
            None => None,
        };
        let agent = match named {
            Some(profile) => profile.agent,
            None => self
                .worker_agent
                .follow_here(director, workers, agy_support)
                .ok_or(WorkerProfileError::NoWorkerProduct(director))?,
        };
        if !enabled.contains(&agent) {
            return Err(WorkerProfileError::NotEnabled(agent));
        }
        let value = |raw: Option<&str>, fallback: Option<&str>| {
            Some(raw.or(fallback).unwrap_or("").to_owned())
        };
        Ok(ResolvedWorker {
            agent,
            model: value(
                named.and_then(|p| p.model.as_deref()),
                self.worker_model_for(agent),
            ),
            effort: value(
                named.and_then(|p| p.effort.as_deref()),
                self.worker_effort_for(agent),
            ),
            profile: profile.map(str::to_owned),
        })
    }

    /// [`Self::workers`] clamped to a sane 1..=8 range for actual use.
    pub fn worker_count(&self) -> usize {
        self.workers.clamp(1, 8) as usize
    }

    /// The briefing template for `role`, or `None` when it is empty (the
    /// "launch this member with no briefing at all" escape hatch).
    pub fn prompt_for(&self, role: BrigadeRole) -> Option<&str> {
        let template = match role {
            BrigadeRole::Director => &self.director_prompt,
            BrigadeRole::Worker => &self.worker_prompt,
            BrigadeRole::Goinkyo => &self.goinkyo_prompt,
            BrigadeRole::Planner => &self.planner_prompt,
        };
        (!template.is_empty()).then_some(template.as_str())
    }

    /// The model a Worker running `agent` is created with, or `None` for "pass
    /// no model flag at all" (either product's own empty-string escape
    /// hatch). Read when a Worker's session is first created, and by the
    /// picker as its pre-filled text; never when one is resumed.
    pub fn worker_model_for(&self, agent: AgentKind) -> Option<&str> {
        let raw = match agent {
            AgentKind::ClaudeCode => {
                table_then_legacy(&self.claude.worker_model, &self.worker_model)
            }
            AgentKind::Codex => {
                table_then_legacy(&self.codex.worker_model, &self.worker_model_codex)
            }
            AgentKind::Agy => &self.agy.worker_model,
        };
        flag_value(raw)
    }

    /// The effort a Worker running `agent` is created with, or `None` for
    /// "pass no effort flag at all". Same reading rule as
    /// [`Self::worker_model_for`].
    pub fn worker_effort_for(&self, agent: AgentKind) -> Option<&str> {
        let raw = match agent {
            AgentKind::ClaudeCode => {
                table_then_legacy(&self.claude.worker_effort, &self.worker_effort)
            }
            AgentKind::Codex => {
                table_then_legacy(&self.codex.worker_effort, &self.worker_effort_codex)
            }
            AgentKind::Agy => &self.agy.worker_effort,
        };
        flag_value(raw)
    }

    /// The mode a new agy Worker receives, or none when empty.
    pub fn agy_worker_mode(&self) -> Option<&str> {
        flag_value(&self.agy.worker_mode)
    }

    /// The value a Claude Worker's `--autocompact` gets: `auto`, or the
    /// token count as plain digits. `None` passes no flag: the setting is empty
    /// (or, only for a config built in code, invalid). Read on every launch of a
    /// Claude Worker, a resume included ([`Self::worker_autocompact`]'s field doc
    /// says why).
    pub fn worker_autocompact(&self) -> Option<String> {
        match autocompact_reading(&self.worker_autocompact) {
            AutocompactReading::Pass(value) => Some(value),
            AutocompactReading::Empty | AutocompactReading::Invalid => None,
        }
    }

    /// What a Worker of `agent` is launched with for this setting. Claude
    /// takes [`Self::worker_autocompact`] as it stands. Codex takes the token
    /// count only: `auto` is Claude's word, and Codex has no equivalent, so it
    /// gets no override at all (its own default threshold stays).
    pub fn worker_autocompact_for(&self, agent: AgentKind) -> Option<String> {
        let value = self.worker_autocompact()?;
        match agent {
            AgentKind::ClaudeCode => Some(value),
            AgentKind::Codex => (value != "auto").then_some(value),
            AgentKind::Agy => None,
        }
    }

    /// The level [`Self::goinkyo_consult`] names, or `None` for the empty
    /// string (no paragraph, the tool allowed). A value that is not a level
    /// cannot come from a file (it is refused); a config built in code reads it
    /// as the built-in `design`.
    pub fn goinkyo_consult(&self) -> Option<GoinkyoConsult> {
        match consult_reading(&self.goinkyo_consult) {
            ConsultReading::Level(level) => Some(level),
            ConsultReading::Empty => None,
            ConsultReading::Invalid => Some(GoinkyoConsult::Design),
        }
    }

    /// [`Self::worker_permission_mode`], or `None` for the empty-string
    /// escape hatch. No `agent` parameter, unlike [`Self::worker_model_for`]:
    /// Codex has no `--permission-mode` counterpart (`launch::AgentLaunch::
    /// Codex` carries no such field), so a Codex Worker simply never reaches
    /// anywhere this value would apply.
    pub fn worker_permission_mode(&self) -> Option<&str> {
        let raw = table_then_legacy(
            &self.claude.worker_permission_mode,
            &self.worker_permission_mode,
        );
        (!raw.is_empty()).then_some(raw)
    }

    /// [`Self::goinkyo_model`], or `None` for the empty-string escape hatch.
    /// The Claude Goinkyo's; [`Self::goinkyo_model_for`] picks by product.
    pub fn goinkyo_model(&self) -> Option<&str> {
        self.goinkyo_model_for(AgentKind::ClaudeCode)
    }

    /// [`Self::goinkyo_effort`], or `None` for the empty-string escape hatch.
    /// The Claude Goinkyo's; [`Self::goinkyo_effort_for`] picks by product.
    pub fn goinkyo_effort(&self) -> Option<&str> {
        self.goinkyo_effort_for(AgentKind::ClaudeCode)
    }

    /// The model a Goinkyo running `agent` is created with, or `None` for "pass
    /// no model flag". Claude's is `[brigade.claude] goinkyo_model`, else its
    /// legacy flat key, else `opus`; Codex's is `[brigade.codex] goinkyo_model`,
    /// else [`CODEX_BUILT_IN_MODEL`] (a Codex Goinkyo has no legacy key); agy's is
    /// `[brigade.agy] goinkyo_model`, built in as [`AGY_BUILT_IN_ADVISER_MODEL`].
    /// Never the other product's: a model word means nothing to the other binary.
    pub fn goinkyo_model_for(&self, agent: AgentKind) -> Option<&str> {
        let raw = match agent {
            AgentKind::ClaudeCode => {
                table_then_legacy(&self.claude.goinkyo_model, &self.goinkyo_model)
            }
            AgentKind::Codex => self
                .codex
                .goinkyo_model
                .as_deref()
                .unwrap_or(CODEX_BUILT_IN_MODEL),
            AgentKind::Agy => &self.agy.goinkyo_model,
        };
        flag_value(raw)
    }

    /// The effort a Goinkyo running `agent` is created with, or `None`. Same
    /// reading rule as [`Self::goinkyo_model_for`].
    pub fn goinkyo_effort_for(&self, agent: AgentKind) -> Option<&str> {
        let raw = match agent {
            AgentKind::ClaudeCode => {
                table_then_legacy(&self.claude.goinkyo_effort, &self.goinkyo_effort)
            }
            AgentKind::Codex => self
                .codex
                .goinkyo_effort
                .as_deref()
                .unwrap_or(CODEX_BUILT_IN_EFFORT),
            AgentKind::Agy => return None,
        };
        flag_value(raw)
    }

    /// [`Self::goinkyo_permission_mode`], or `None` for the empty-string
    /// escape hatch.
    pub fn goinkyo_permission_mode(&self) -> Option<&str> {
        let raw = table_then_legacy(
            &self.claude.goinkyo_permission_mode,
            &self.goinkyo_permission_mode,
        );
        (!raw.is_empty()).then_some(raw)
    }

    /// [`Self::goinkyo_disallowed_tools`], or `None` for the empty-string
    /// escape hatch.
    pub fn goinkyo_disallowed_tools(&self) -> Option<&str> {
        let raw = table_then_legacy(
            &self.claude.goinkyo_disallowed_tools,
            &self.goinkyo_disallowed_tools,
        );
        (!raw.is_empty()).then_some(raw)
    }

    /// The model a Planner running `agent` is created with. Claude's is
    /// `[brigade.claude] planner_model`, else `opus`; Codex's is `[brigade.codex]
    /// planner_model`, else [`CODEX_BUILT_IN_MODEL`], as a Codex Goinkyo's is.
    /// `None` for the empty-string escape hatch. A new key has no legacy spelling
    /// to fall back on, so the built-in lives here; agy's is `[brigade.agy]
    /// planner_model`, built in as [`AGY_BUILT_IN_ADVISER_MODEL`]. Never the other
    /// product's: a model word means nothing to the other binary.
    pub fn planner_model_for(&self, agent: AgentKind) -> Option<&str> {
        flag_value(match agent {
            AgentKind::ClaudeCode => self.claude.planner_model.as_deref().unwrap_or("opus"),
            AgentKind::Codex => self
                .codex
                .planner_model
                .as_deref()
                .unwrap_or(CODEX_BUILT_IN_MODEL),
            AgentKind::Agy => &self.agy.planner_model,
        })
    }

    /// The effort a Planner running `agent` is created with, read like
    /// [`Self::planner_model_for`]: Claude's `[brigade.claude] planner_effort`, else
    /// `xhigh`; Codex's `[brigade.codex] planner_effort`, else
    /// [`CODEX_BUILT_IN_EFFORT`].
    pub fn planner_effort_for(&self, agent: AgentKind) -> Option<&str> {
        flag_value(match agent {
            AgentKind::ClaudeCode => self.claude.planner_effort.as_deref().unwrap_or("xhigh"),
            AgentKind::Codex => self
                .codex
                .planner_effort
                .as_deref()
                .unwrap_or(CODEX_BUILT_IN_EFFORT),
            AgentKind::Agy => return None,
        })
    }

    /// The family word banto itself would give `role`'s Codex model, when the
    /// operator wrote none; `None` when they did (an empty string included), or
    /// for a role with no such word. Asked of the word a creation is about to
    /// pass: one that equals it is banto's own, and a catalog that lacks it must
    /// not turn it into a launch that fails ([`crate::codex_model::resolve`]).
    ///
    /// Compared by value, not tracked from the config to the launch: a Worker's
    /// model travels through the store, a profile and a picker before it reaches
    /// the launch, and a word the operator typed that happens to be the built-in
    /// one reads as banto's. The cost is that such a word, absent from the
    /// catalog, passes no `-m` where the operator's would have passed it.
    pub fn built_in_codex_model(&self, role: BrigadeRole) -> Option<&'static str> {
        match role {
            BrigadeRole::Worker => (self.codex.worker_model.is_none()
                && !self.legacy_keys.contains(&"worker_model_codex"))
            .then_some(CODEX_BUILT_IN_WORKER_MODEL),
            BrigadeRole::Goinkyo => self
                .codex
                .goinkyo_model
                .is_none()
                .then_some(CODEX_BUILT_IN_MODEL),
            BrigadeRole::Planner => self
                .codex
                .planner_model
                .is_none()
                .then_some(CODEX_BUILT_IN_MODEL),
            BrigadeRole::Director => None,
        }
    }

    /// The permission mode a Planner launches with: `[brigade.claude]
    /// planner_permission_mode`, else `auto`; `None` for the empty-string escape
    /// hatch.
    pub fn planner_permission_mode(&self) -> Option<&str> {
        flag_value(
            self.claude
                .planner_permission_mode
                .as_deref()
                .unwrap_or("auto"),
        )
    }

    /// The `--tools` list a Planner launches with: `[brigade.claude]
    /// planner_tools`, else `Read,Grep,Glob`; `None` for the empty-string escape
    /// hatch (no flag, so every tool).
    pub fn planner_tools(&self) -> Option<&str> {
        flag_value(
            self.claude
                .planner_tools
                .as_deref()
                .unwrap_or("Read,Grep,Glob"),
        )
    }

    /// What startup says about legacy `[brigade]` keys, or `None` when the file
    /// wrote none: the names, and how many of them the product table also sets and
    /// so overrides. Short and without the new spelling of each key (`docs/configuration.md`
    /// has that): the status line draws one unwrapped span and clips it at the
    /// terminal's width, so a sentence per key lost most of nine keys' worth, and
    /// a notice per key would hold the line for as many turns as the file has keys.
    pub fn legacy_key_notice(&self) -> Option<String> {
        const NAMED: usize = 3;
        let found: Vec<&LegacyKey> = LEGACY_BRIGADE_KEYS
            .iter()
            .filter(|key| self.legacy_keys.contains(&key.legacy))
            .collect();
        if found.is_empty() {
            return None;
        }
        let names: Vec<&str> = found.iter().take(NAMED).map(|key| key.legacy).collect();
        let more = found.len().saturating_sub(NAMED);
        let more = (more > 0).then(|| format!(" and {more} more"));
        let ignored = found.iter().filter(|key| self.table_sets(key)).count();
        let ignored = (ignored > 0).then(|| format!("; {ignored} ignored (the table wins)"));
        Some(format!(
            "config: legacy [brigade] keys ({}{}) moved to [brigade.claude]/[brigade.codex]; \
             see README{}",
            names.join(", "),
            more.unwrap_or_default(),
            ignored.unwrap_or_default()
        ))
    }

    /// Whether the product table sets what `key` is the legacy spelling of.
    fn table_sets(&self, key: &LegacyKey) -> bool {
        match key.legacy {
            "worker_model" => self.claude.worker_model.is_some(),
            "worker_effort" => self.claude.worker_effort.is_some(),
            "worker_permission_mode" => self.claude.worker_permission_mode.is_some(),
            "goinkyo_model" => self.claude.goinkyo_model.is_some(),
            "goinkyo_effort" => self.claude.goinkyo_effort.is_some(),
            "goinkyo_permission_mode" => self.claude.goinkyo_permission_mode.is_some(),
            "goinkyo_disallowed_tools" => self.claude.goinkyo_disallowed_tools.is_some(),
            "worker_model_codex" => self.codex.worker_model.is_some(),
            "worker_effort_codex" => self.codex.worker_effort.is_some(),
            _ => false,
        }
    }
}

/// A flat `[brigade]` key and the product table that took over its meaning.
struct LegacyKey {
    legacy: &'static str,
    /// The key's name inside the table: `worker_model_codex` became
    /// `worker_model` under `[brigade.codex]`.
    key: &'static str,
    table: &'static str,
}

/// Every legacy key, in the order the notice names them.
const LEGACY_BRIGADE_KEYS: [LegacyKey; 9] = [
    LegacyKey {
        legacy: "worker_model",
        key: "worker_model",
        table: "claude",
    },
    LegacyKey {
        legacy: "worker_effort",
        key: "worker_effort",
        table: "claude",
    },
    LegacyKey {
        legacy: "worker_permission_mode",
        key: "worker_permission_mode",
        table: "claude",
    },
    LegacyKey {
        legacy: "goinkyo_model",
        key: "goinkyo_model",
        table: "claude",
    },
    LegacyKey {
        legacy: "goinkyo_effort",
        key: "goinkyo_effort",
        table: "claude",
    },
    LegacyKey {
        legacy: "goinkyo_permission_mode",
        key: "goinkyo_permission_mode",
        table: "claude",
    },
    LegacyKey {
        legacy: "goinkyo_disallowed_tools",
        key: "goinkyo_disallowed_tools",
        table: "claude",
    },
    LegacyKey {
        legacy: "worker_model_codex",
        key: "worker_model",
        table: "codex",
    },
    LegacyKey {
        legacy: "worker_effort_codex",
        key: "worker_effort",
        table: "codex",
    },
];

/// Of the keys a file wrote under `[brigade]`, the legacy ones, in
/// [`LEGACY_BRIGADE_KEYS`]' order. Pure so that the edge that parses the file
/// only has to hand over names.
pub fn legacy_brigade_keys_in<'a>(keys: impl IntoIterator<Item = &'a str>) -> Vec<&'static str> {
    let written: Vec<&str> = keys.into_iter().collect();
    LEGACY_BRIGADE_KEYS
        .iter()
        .filter(|key| written.contains(&key.legacy))
        .map(|key| key.legacy)
        .collect()
}

/// The resolution every product-table setting follows: the table's value when
/// it is set (an empty string counts: it is the escape hatch), else the legacy
/// flat key, which holds the built-in when the file wrote neither.
fn table_then_legacy<'a>(table: &'a Option<String>, legacy: &'a str) -> &'a str {
    table.as_deref().unwrap_or(legacy)
}

/// The plain `[brigade]` keys: every key of [`BrigadeConfig`] that is neither a
/// product table nor a legacy flat spelling. The test
/// `the_key_lists_name_every_field_their_struct_has` fails to compile when a
/// field is added to [`BrigadeConfig`] and passes only when this list, the two
/// below and [`LEGACY_BRIGADE_KEYS`] still cover it.
const PLAIN_BRIGADE_KEYS: [&str; 17] = [
    "max_workers",
    "worker_profiles",
    "workers",
    "worker_agent",
    "worker_autocompact",
    "relay",
    "request_attention",
    "director_prompt",
    "goinkyo_consult",
    "worker_prompt",
    "goinkyo_prompt",
    "goinkyo_agent",
    "planner",
    "planner_prompt",
    "planner_agent",
    "plan_reviewer",
    "message_log",
];

/// The keys [`ClaudeBrigadeConfig`] has.
const CLAUDE_TABLE_KEYS: [&str; 11] = [
    "worker_model",
    "worker_effort",
    "worker_permission_mode",
    "goinkyo_model",
    "goinkyo_effort",
    "goinkyo_permission_mode",
    "goinkyo_disallowed_tools",
    "planner_model",
    "planner_effort",
    "planner_permission_mode",
    "planner_tools",
];

/// The keys [`CodexBrigadeConfig`] has.
const CODEX_TABLE_KEYS: [&str; 6] = [
    "worker_model",
    "worker_effort",
    "goinkyo_model",
    "goinkyo_effort",
    "planner_model",
    "planner_effort",
];

/// Why `key`, written under `[brigade.<table>]`, would be lost, or `None` when it
/// is a key of that table or one nothing knows (which stays ignored, like every
/// unknown key). TOML ends `[brigade]` at the first `[brigade.…]` header, so a
/// plain `[brigade]` key written below one belongs to that table and no
/// product table reads it: `relay = "typo"` there is not refused as a typo, it
/// is not read at all.
fn misplaced_key(table: &str, table_keys: &[&str], key: &str) -> Option<String> {
    if PLAIN_BRIGADE_KEYS.contains(&key) {
        return Some(format!(
            "`{key}` is a [brigade] key, but it is written under [brigade.{table}]; \
             move it above the first [brigade.*] table"
        ));
    }
    if table_keys.contains(&key) {
        return None;
    }
    let legacy = LEGACY_BRIGADE_KEYS
        .iter()
        .find(|legacy| legacy.legacy == key)?;
    Some(if legacy.table == table {
        format!(
            "`{key}` is the old [brigade] spelling of `{}`, which is the name inside \
             [brigade.{table}]",
            legacy.key
        )
    } else {
        format!(
            "`{key}` is a legacy [brigade] key for `{}` under [brigade.{}], but it is \
             written under [brigade.{table}], where nothing reads it; write it there \
             instead",
            legacy.key, legacy.table
        )
    })
}

fn claude_table<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<ClaudeBrigadeConfig, D::Error> {
    guarded_table("claude", &CLAUDE_TABLE_KEYS, deserializer)
}

fn codex_table<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<CodexBrigadeConfig, D::Error> {
    guarded_table("codex", &CODEX_TABLE_KEYS, deserializer)
}

/// Reads a product table as `T` would, refusing a key [`misplaced_key`] names.
/// The refusal is raised as the value's own error, inside the format's value
/// deserialization, so that `toml` gives it the line and column of the offending
/// value and prints that line, as it does for a value of the wrong type. A plain
/// `Deserialize` cannot do this: it would have to be told every key to refuse
/// and could not see the others.
fn guarded_table<'de, T, D>(
    table: &'static str,
    table_keys: &'static [&'static str],
    deserializer: D,
) -> Result<T, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    use serde::de::{self, DeserializeSeed, IntoDeserializer, MapAccess, Visitor};
    use std::marker::PhantomData;

    struct Guard<T> {
        table: &'static str,
        table_keys: &'static [&'static str],
        kind: PhantomData<T>,
    }
    impl<'de, T: Deserialize<'de>> Visitor<'de> for Guard<T> {
        type Value = T;

        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a table")
        }

        fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<T, A::Error> {
            T::deserialize(de::value::MapAccessDeserializer::new(Watch {
                inner: map,
                table: self.table,
                table_keys: self.table_keys,
                refuse: None,
            }))
        }
    }

    struct Watch<A> {
        inner: A,
        table: &'static str,
        table_keys: &'static [&'static str],
        /// What the key just read is refused for, said when its value is asked for.
        refuse: Option<String>,
    }
    impl<'de, A: MapAccess<'de>> MapAccess<'de> for Watch<A> {
        type Error = A::Error;

        fn next_key_seed<K: DeserializeSeed<'de>>(
            &mut self,
            seed: K,
        ) -> Result<Option<K::Value>, A::Error> {
            let Some(key) = self.inner.next_key::<String>()? else {
                return Ok(None);
            };
            self.refuse = misplaced_key(self.table, self.table_keys, &key);
            seed.deserialize(key.into_deserializer()).map(Some)
        }

        fn next_value_seed<V: DeserializeSeed<'de>>(
            &mut self,
            seed: V,
        ) -> Result<V::Value, A::Error> {
            match self.refuse.take() {
                Some(why) => self.inner.next_value_seed(Refuse {
                    why,
                    value: PhantomData,
                }),
                None => self.inner.next_value_seed(seed),
            }
        }
    }

    /// Takes the place of the value's own seed and fails inside the value's
    /// deserialization.
    struct Refuse<T> {
        why: String,
        value: PhantomData<T>,
    }
    impl<'de, T> DeserializeSeed<'de> for Refuse<T> {
        type Value = T;

        fn deserialize<D: serde::Deserializer<'de>>(self, _: D) -> Result<T, D::Error> {
            Err(de::Error::custom(self.why))
        }
    }

    deserializer.deserialize_map(Guard {
        table,
        table_keys,
        kind: PhantomData::<T>,
    })
}

/// Per-agent binary overrides. `None` for a given field means "look it up
/// on `$PATH`" — today's behavior, and still the default. Codex is not
/// reliably on `PATH` in practice (observed: present in two install
/// locations, absent from `PATH` until the shell that installed it was
/// reopened), which is the whole reason this exists; Claude and agy get the
/// same treatment for symmetry rather than a special case.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default)]
pub struct AgentBinaries {
    pub claude: Option<PathBuf>,
    pub codex: Option<PathBuf>,
    pub agy: Option<PathBuf>,
}

/// Emporium keybinding settings. Just the tmux-style prefix chord — full
/// user-remappable keymaps are out of scope (a scoped decision, not an
/// oversight: see `crate::engine`'s `PrefixKey`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct KeysConfig {
    /// The prefix chord for pane operations (tmux-style: press it, then a
    /// second key — see `crate::engine::PrefixAction` for what each one
    /// does). `"C-<char>"` for a Control chord (e.g. the default `"C-b"`),
    /// or a bare single character for an unmodified key; anything else is
    /// refused when the file is read. The chord grammar is
    /// `crate::engine::PrefixKey::try_parse`'s, which this field asks and then
    /// keeps the raw string.
    #[serde(deserialize_with = "prefix_setting")]
    pub prefix: String,
    /// See [`KittyKeyboard`].
    pub kitty_keyboard: KittyKeyboard,
}

impl Default for KeysConfig {
    fn default() -> Self {
        Self {
            prefix: "C-b".to_string(),
            kitty_keyboard: KittyKeyboard::default(),
        }
    }
}

/// Top-level banto configuration. Every field has a default and unknown keys
/// are ignored, so any subset of `config.toml` is valid.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default)]
pub struct Config {
    pub activity: ActivityConfig,
    pub brigade: BrigadeConfig,
    pub keys: KeysConfig,
    pub attention: AttentionConfig,
    pub memory: MemoryConfig,
    pub agent_binaries: AgentBinaries,
    /// Which agent products banto discovers sessions for: `"all"` (also
    /// what an absent or empty string means, and the default), or a
    /// comma-separated list of product names (`claude`, `codex`), each
    /// case-insensitive and trimmed. A name that is not a product, an empty
    /// entry included, is refused when the file is read. Kept as the raw string
    /// and resolved by [`resolve_agents`].
    #[serde(deserialize_with = "agents_setting")]
    pub agents: String,
    /// The product the new-session dialog starts on: `"claude"`, `"codex"` or
    /// `"agy"`. `None`, the absent key, starts on the first the dialog offers,
    /// which is Claude unless `agents` leaves it out. One the dialog does not
    /// offer is not an error, so that a file can move between machines. Top
    /// level only, like [`Self::data_dir`].
    #[serde(deserialize_with = "default_agent_setting")]
    pub default_agent: Option<AgentKind>,
    /// Retained only to reject the removed setting explicitly.
    #[serde(deserialize_with = "removed_claude_home")]
    pub claude_home: Option<PathBuf>,
    /// Retained only to reject the removed setting explicitly.
    #[serde(deserialize_with = "removed_codex_home")]
    pub codex_home: Option<PathBuf>,
    /// Overrides `banto.db` in the data directory. May lie outside it, in which
    /// case the data-directory sweep does not run (it only trusts the database
    /// it owns). Never inside an agent home.
    pub db_path: Option<PathBuf>,
    /// Overrides `banto_io::data_dir::DataDir::default_root`: the directory the
    /// database, the MCP configs, the consultation requests and the message logs
    /// live in. Top level only: under a `[section]` header it is that table's
    /// unknown field and is ignored. Never inside an agent home.
    pub data_dir: Option<PathBuf>,
}

fn removed_claude_home<'de, D: serde::Deserializer<'de>>(
    _: D,
) -> Result<Option<PathBuf>, D::Error> {
    Err(serde::de::Error::custom(
        "claude_home is no longer supported; set CLAUDE_CONFIG_DIR before starting banto",
    ))
}

fn removed_codex_home<'de, D: serde::Deserializer<'de>>(_: D) -> Result<Option<PathBuf>, D::Error> {
    Err(serde::de::Error::custom(
        "codex_home is no longer supported; set CODEX_HOME before starting banto",
    ))
}

/// The result of resolving [`Config::agents`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ResolvedAgents {
    /// The agent products banto should actually discover sessions for.
    pub enabled: BTreeSet<AgentKind>,
}

/// The product a name in `agents` stands for, case-insensitive.
fn agent_named(name: &str) -> Option<AgentKind> {
    AgentKind::from_token(name.trim().to_ascii_lowercase().as_str())
}

/// [`agent_named`], for a key that places a product in a Brigade role
/// (`worker_agent` and a profile's `agent` for a Worker, `goinkyo_agent`,
/// `planner_agent`): the products [`AgentKind::can_be`] says can hold `role`, and
/// no other. The one test those keys apply.
fn brigade_agent_named(name: &str, role: BrigadeRole) -> Option<AgentKind> {
    agent_named(name).filter(|product| product.can_be(role))
}

/// Whether `raw` is a value `agents` takes: empty, `all` (case-insensitive), or
/// a comma-separated list of product names. One name that is not a product, an
/// empty entry (`"claude,"`) included, makes the whole value invalid.
fn agents_are_valid(raw: &str) -> bool {
    let trimmed = raw.trim();
    trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("all")
        || trimmed.split(',').all(|name| agent_named(name).is_some())
}

/// Resolve [`Config::agents`] into the set of agent products banto should
/// discover sessions for. Empty (including an absent field, which
/// deserializes to the empty string) or `"all"` (case-insensitive) resolves
/// to [`AgentKind::ALL`] — "all" means every product this build supports,
/// not a wildcard for products that don't exist yet. Otherwise each
/// comma-separated entry is looked up independently, matched
/// case-insensitively with surrounding whitespace trimmed.
///
/// Total, though a file can no longer reach the branches that make it so: a
/// value with a name that is not a product is refused when the file is read
/// ([`agents_setting`]). A `Config` built in code can still hold one; its
/// unrecognized names are dropped, and a setting with no recognized name at all
/// resolves to every product rather than to an empty set that would discover
/// nothing.
pub fn resolve_agents(raw: &str) -> ResolvedAgents {
    let recognized: BTreeSet<AgentKind> = raw.trim().split(',').filter_map(agent_named).collect();
    ResolvedAgents {
        enabled: if recognized.is_empty() {
            AgentKind::ALL.into_iter().collect()
        } else {
            recognized
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deserialize `text` as a [`Config`], the same way `banto_io::config`'s
    /// real file loader does — but without a filesystem, since these tests
    /// are only about the types' `Deserialize` shape (that's `banto_io`'s
    /// job to test end to end, over a real temp file).
    fn parse(text: &str) -> Config {
        toml::from_str(text).unwrap()
    }

    /// `[brigade] worker_autocompact = <toml>` parsed, and what a Claude Worker
    /// would be handed for it.
    fn autocompact_of(toml_value: &str) -> Option<String> {
        parse(&format!("[brigade]\nworker_autocompact = {toml_value}\n"))
            .brigade
            .worker_autocompact()
    }

    #[test]
    fn the_shared_memory_is_off_unless_the_file_turns_it_on() {
        assert!(!Config::default().memory.enabled);
        assert!(!parse("").memory.enabled);
        assert!(!parse("[memory]\n").memory.enabled);
        assert!(parse("[memory]\nenabled = true\n").memory.enabled);
        assert_eq!(parse("").memory.sync_repository, None);
        let empty = parse("[memory]\nsync_repository = \"\"\n");
        assert_eq!(empty.memory, MemoryConfig::default());
        let set = parse("[memory]\nsync_repository = \"git@example.com:a/b.git\"\n");
        assert_eq!(
            set.memory.sync_repository.as_deref(),
            Some("git@example.com:a/b.git")
        );
        assert!(!set.memory.enabled);
        // A key a later banto reads is no error to this one.
        assert!(
            parse("[memory]\nenabled = true\nsome_later_key = 3\n")
                .memory
                .enabled
        );
        assert!(toml::from_str::<Config>("[memory]\nenabled = \"true\"\n").is_err());
    }

    #[test]
    fn worker_autocompact_for_a_codex_worker_is_the_token_count_and_never_auto() {
        for (written, claude, codex) in [
            ("250000", Some("250000"), Some("250000")),
            ("\"300000\"", Some("300000"), Some("300000")),
            ("100000", Some("100000"), Some("100000")),
            ("1000000", Some("1000000"), Some("1000000")),
            ("\"auto\"", Some("auto"), None),
            ("\"AUTO\"", Some("auto"), None),
            ("\"\"", None, None),
        ] {
            let config = parse(&format!("[brigade]\nworker_autocompact = {written}\n"));
            assert_eq!(
                config
                    .brigade
                    .worker_autocompact_for(AgentKind::ClaudeCode)
                    .as_deref(),
                claude,
                "Claude, {written}"
            );
            assert_eq!(
                config
                    .brigade
                    .worker_autocompact_for(AgentKind::Codex)
                    .as_deref(),
                codex,
                "Codex, {written}"
            );
        }
    }

    /// `[brigade] goinkyo_consult = <toml>` parsed.
    fn consult_of(toml_value: &str) -> BrigadeConfig {
        parse(&format!("[brigade]\ngoinkyo_consult = {toml_value}\n")).brigade
    }

    #[test]
    fn goinkyo_consult_defaults_to_design() {
        let brigade = BrigadeConfig::default();
        assert_eq!(brigade.goinkyo_consult(), Some(GoinkyoConsult::Design));
        assert_eq!(
            parse("[brigade]\nworkers = 2\n").brigade.goinkyo_consult(),
            Some(GoinkyoConsult::Design)
        );
    }

    #[test]
    fn goinkyo_consult_takes_each_level_by_name() {
        for (written, level) in [
            ("off", GoinkyoConsult::Off),
            ("disputes", GoinkyoConsult::Disputes),
            ("design", GoinkyoConsult::Design),
            ("decisions", GoinkyoConsult::Decisions),
            (" Decisions ", GoinkyoConsult::Decisions),
            ("OFF", GoinkyoConsult::Off),
        ] {
            let brigade = consult_of(&format!("\"{written}\""));
            assert_eq!(brigade.goinkyo_consult(), Some(level), "{written:?}");
        }
    }

    #[test]
    fn goinkyo_consult_empty_is_no_policy_at_all() {
        // The file's empty-string convention: the operator who writes his own
        // `director_prompt` keeps the policy text, and the tool stays allowed.
        for written in ["\"\"", "\"  \""] {
            let brigade = consult_of(written);
            assert_eq!(brigade.goinkyo_consult(), None, "{written}");
        }
    }

    #[test]
    fn a_goinkyo_consult_built_in_code_that_is_not_a_level_reads_as_the_built_in() {
        // A file cannot hold one (it is refused), but a `BrigadeConfig` can be
        // built by hand, and the reader stays total.
        let brigade = BrigadeConfig {
            goinkyo_consult: "sometimes".into(),
            ..BrigadeConfig::default()
        };
        assert_eq!(brigade.goinkyo_consult(), Some(GoinkyoConsult::Design));
    }

    #[test]
    fn worker_autocompact_defaults_to_the_operators_window() {
        let brigade = Config::default().brigade;
        assert_eq!(brigade.worker_autocompact().as_deref(), Some("250000"));
        // A file that never mentions the key gets the same.
        let config = parse("[brigade]\nworkers = 2\n");
        assert_eq!(
            config.brigade.worker_autocompact().as_deref(),
            Some("250000")
        );
    }

    #[test]
    fn worker_autocompact_takes_an_integer_or_a_string_and_passes_digits_or_auto() {
        for (written, passed) in [
            ("250000", "250000"),
            ("\"250000\"", "250000"),
            ("\"auto\"", "auto"),
            ("\"AUTO\"", "auto"),
            ("\" auto \"", "auto"),
            ("\" 300000 \"", "300000"),
            ("100000", "100000"),
            ("1000000", "1000000"),
            ("\"100000\"", "100000"),
            ("\"1000000\"", "1000000"),
            // Digits are read as a number, so leading zeros do not reach the CLI.
            ("\"0300000\"", "300000"),
        ] {
            assert_eq!(
                autocompact_of(written).as_deref(),
                Some(passed),
                "{written}"
            );
        }
    }

    #[test]
    fn worker_autocompact_empty_passes_nothing_and_is_not_an_error() {
        for written in ["\"\"", "\"   \""] {
            assert_eq!(autocompact_of(written), None, "{written}");
        }
    }

    #[test]
    fn a_worker_autocompact_built_in_code_outside_the_window_passes_nothing() {
        // Only a hand-built config can hold one: a file is refused.
        for written in ["99999", "1000001", "abc", "250k", "-1"] {
            let brigade = BrigadeConfig {
                worker_autocompact: written.into(),
                ..BrigadeConfig::default()
            };
            assert_eq!(brigade.worker_autocompact(), None, "{written}");
            assert_eq!(brigade.worker_autocompact_for(AgentKind::Codex), None);
        }
    }

    #[test]
    fn defaults_have_documented_values() {
        let config = Config::default();
        assert_eq!(config.activity.today_hours, 24);
        assert_eq!(config.activity.week_days, 7);
        assert_eq!(config.brigade.workers, 1);
        assert_eq!(config.brigade.worker_model, "sonnet");
        assert_eq!(config.brigade.worker_model_codex, "terra");
        assert_eq!(config.brigade.worker_agent, WorkerAgentSetting::Inherit);
        assert_eq!(config.brigade.relay, RelayMode::Auto);
        assert_eq!(config.keys.prefix, "C-b");
        assert_eq!(config.agents, "");
        assert_eq!(config.default_agent, None);
        assert_eq!(config.claude_home, None);
        assert_eq!(config.codex_home, None);
        assert_eq!(config.db_path, None);
        assert_eq!(config.data_dir, None);
    }

    #[test]
    fn keys_prefix_parses_from_toml() {
        let config = parse("[keys]\nprefix = \"C-a\"\n");
        assert_eq!(config.keys.prefix, "C-a");
    }

    #[test]
    fn keys_section_missing_yields_the_default_prefix() {
        let config = parse("[activity]\ntoday_hours = 12\n");
        assert_eq!(config.keys.prefix, "C-b");
    }

    #[test]
    fn partial_brigade_section_fills_remaining_defaults() {
        let config = parse("[brigade]\nworkers = 3\n");
        assert_eq!(config.brigade.workers, 3);
        assert_eq!(config.brigade.worker_count(), 3);
        assert_eq!(config.brigade.worker_model, "sonnet");
        assert_eq!(config.brigade.worker_model_codex, "terra");
        assert_eq!(config.brigade.worker_agent, WorkerAgentSetting::Inherit);
        assert_eq!(config.brigade.relay, RelayMode::Auto);
    }

    #[test]
    fn brigade_worker_count_clamps_to_one_through_eight() {
        fn with_workers(workers: u32) -> BrigadeConfig {
            BrigadeConfig {
                workers,
                ..Default::default()
            }
        }
        assert_eq!(with_workers(0).worker_count(), 1);
        assert_eq!(with_workers(1).worker_count(), 1);
        assert_eq!(with_workers(8).worker_count(), 8);
        assert_eq!(with_workers(20).worker_count(), 8);
    }

    #[test]
    fn brigade_worker_model_and_relay_parse() {
        let config = parse("[brigade]\nworker_model = \"opus\"\nrelay = \"manual\"\n");
        assert_eq!(config.brigade.worker_model, "opus");
        assert_eq!(config.brigade.relay, RelayMode::Manual);
    }

    #[test]
    fn brigade_worker_model_empty_string_is_the_inherit_default_escape_hatch() {
        let config = parse("[brigade]\nworker_model = \"\"\n");
        assert_eq!(config.brigade.worker_model, "");
    }

    #[test]
    fn an_existing_config_toml_setting_only_worker_model_is_unaffected_by_the_codex_split() {
        // A file written before `worker_model_codex`/`worker_agent` existed
        // must keep meaning exactly what it always meant: this Worker's
        // model, full stop, with the Codex field and the new-setting field
        // both silently taking their own defaults.
        let config = parse("[brigade]\nworker_model = \"sonnet\"\n");
        assert_eq!(config.brigade.worker_model, "sonnet");
        assert_eq!(config.brigade.worker_model_codex, "terra");
        assert_eq!(config.brigade.worker_agent, WorkerAgentSetting::Inherit);
    }

    #[test]
    fn worker_model_codex_defaults_independently_of_worker_model() {
        let config = parse("[brigade]\nworker_model = \"opus\"\n");
        assert_eq!(config.brigade.worker_model, "opus");
        assert_eq!(
            config.brigade.worker_model_codex, "terra",
            "an override for the Claude field must not leak into the Codex one"
        );
    }

    #[test]
    fn brigade_worker_model_codex_parses_and_has_its_own_empty_escape_hatch() {
        let overridden = parse("[brigade]\nworker_model_codex = \"gpt-5-mini\"\n");
        assert_eq!(overridden.brigade.worker_model_codex, "gpt-5-mini");

        let cleared = parse("[brigade]\nworker_model_codex = \"\"\n");
        assert_eq!(cleared.brigade.worker_model_codex, "");
    }

    #[test]
    fn worker_model_for_reads_the_matching_products_field_and_honors_both_escape_hatches() {
        let brigade = BrigadeConfig {
            worker_model: "opus".to_string(),
            worker_model_codex: String::new(),
            ..Default::default()
        };
        assert_eq!(
            brigade.worker_model_for(AgentKind::ClaudeCode),
            Some("opus")
        );
        assert_eq!(
            brigade.worker_model_for(AgentKind::Codex),
            None,
            "an empty worker_model_codex means no --model flag, same escape \
             hatch as worker_model"
        );
    }

    #[test]
    fn worker_model_for_uses_each_products_own_default_when_unset() {
        let brigade = BrigadeConfig::default();
        assert_eq!(
            brigade.worker_model_for(AgentKind::ClaudeCode),
            Some("sonnet")
        );
        assert_eq!(brigade.worker_model_for(AgentKind::Codex), Some("terra"));
    }

    #[test]
    fn built_in_model_and_effort_defaults_name_no_version() {
        let brigade = BrigadeConfig::default();
        assert_eq!(brigade.worker_model, "sonnet");
        assert_eq!(brigade.worker_effort, "high");
        assert_eq!(brigade.worker_model_codex, "terra");
        assert_eq!(brigade.worker_effort_codex, "high");
        assert_eq!(brigade.goinkyo_model, "opus");
        assert_eq!(brigade.goinkyo_effort, "xhigh");
        // A pinned version is how a built-in goes stale (the Codex one named
        // a build that later stopped being the newest of its family): none of
        // the model words may carry a digit.
        for model in [
            &brigade.worker_model,
            &brigade.worker_model_codex,
            &brigade.goinkyo_model,
        ] {
            assert!(
                !model.chars().any(|c| c.is_ascii_digit()),
                "a built-in model must be a family word, not a version: {model:?}"
            );
        }
    }

    #[test]
    fn a_default_is_the_config_value_if_set_else_the_built_in() {
        // Absent keys: every one is the built-in, whatever else the file sets.
        let absent = parse(
            "[brigade]
workers = 2
",
        );
        assert_eq!(
            absent.brigade.worker_effort_for(AgentKind::ClaudeCode),
            Some("high")
        );
        assert_eq!(
            absent.brigade.worker_effort_for(AgentKind::Codex),
            Some("high")
        );
        assert_eq!(
            absent.brigade.worker_model_for(AgentKind::Codex),
            Some("terra")
        );

        // Set keys win, each product's independently of the other's.
        let set = parse(
            "[brigade]
worker_model = \"opus\"
worker_effort = \"low\"
             worker_model_codex = \"gpt-6-astra\"
worker_effort_codex = \"xhigh\"
",
        );
        assert_eq!(
            set.brigade.worker_model_for(AgentKind::ClaudeCode),
            Some("opus")
        );
        assert_eq!(
            set.brigade.worker_effort_for(AgentKind::ClaudeCode),
            Some("low")
        );
        assert_eq!(
            set.brigade.worker_model_for(AgentKind::Codex),
            Some("gpt-6-astra")
        );
        assert_eq!(
            set.brigade.worker_effort_for(AgentKind::Codex),
            Some("xhigh")
        );

        // Setting one product's key leaves the other product's built-in alone.
        let one = parse(
            "[brigade]
worker_effort_codex = \"low\"
",
        );
        assert_eq!(
            one.brigade.worker_effort_for(AgentKind::ClaudeCode),
            Some("high")
        );
        assert_eq!(one.brigade.worker_effort_for(AgentKind::Codex), Some("low"));
    }

    #[test]
    fn an_explicitly_empty_effort_passes_no_flag_for_that_product_only() {
        let cleared = parse(
            "[brigade]
worker_effort = \"\"
",
        );
        assert_eq!(
            cleared.brigade.worker_effort_for(AgentKind::ClaudeCode),
            None
        );
        assert_eq!(
            cleared.brigade.worker_effort_for(AgentKind::Codex),
            Some("high")
        );
        let cleared = parse(
            "[brigade]
worker_effort_codex = \"\"
",
        );
        assert_eq!(cleared.brigade.worker_effort_for(AgentKind::Codex), None);
        assert_eq!(
            cleared.brigade.worker_effort_for(AgentKind::ClaudeCode),
            Some("high")
        );
    }

    #[test]
    fn every_model_and_effort_value_is_trimmed_and_nothing_left_passes_no_flag() {
        // Whitespace-only for each of the six keys: no flag.
        let blank = parse(
            "[brigade]\nworker_model = \"  \"\nworker_effort = \"\\t\"\n\
             worker_model_codex = \" \"\nworker_effort_codex = \"  \"\n\
             goinkyo_model = \"   \"\ngoinkyo_effort = \" \"\n",
        );
        let b = &blank.brigade;
        assert_eq!(b.worker_model_for(AgentKind::ClaudeCode), None);
        assert_eq!(b.worker_effort_for(AgentKind::ClaudeCode), None);
        assert_eq!(b.worker_model_for(AgentKind::Codex), None);
        assert_eq!(b.worker_effort_for(AgentKind::Codex), None);
        assert_eq!(b.goinkyo_model(), None);
        assert_eq!(b.goinkyo_effort(), None);

        // Padded: the trimmed text, otherwise as given.
        let padded = parse(
            "[brigade]\nworker_model = \" opus \"\nworker_effort = \"\\tlow\"\n\
             worker_model_codex = \"  terra\"\nworker_effort_codex = \"xhigh  \"\n\
             goinkyo_model = \" haiku\"\ngoinkyo_effort = \"max \"\n",
        );
        let p = &padded.brigade;
        assert_eq!(p.worker_model_for(AgentKind::ClaudeCode), Some("opus"));
        assert_eq!(p.worker_effort_for(AgentKind::ClaudeCode), Some("low"));
        assert_eq!(p.worker_model_for(AgentKind::Codex), Some("terra"));
        assert_eq!(p.worker_effort_for(AgentKind::Codex), Some("xhigh"));
        assert_eq!(p.goinkyo_model(), Some("haiku"));
        assert_eq!(p.goinkyo_effort(), Some("max"));
        // Text inside the value is the operator's, untouched.
        let inner = parse("[brigade]\nworker_model = \"a b\"\n");
        assert_eq!(
            inner.brigade.worker_model_for(AgentKind::ClaudeCode),
            Some("a b")
        );
    }

    // -- WorkerAgentSetting ----------------------------------------------

    #[test]
    fn worker_agent_defaults_to_inherit() {
        assert_eq!(WorkerAgentSetting::default(), WorkerAgentSetting::Inherit);
        assert_eq!(WorkerAgentSetting::parse(""), None, "empty is not a value");
    }

    #[test]
    fn worker_agent_every_known_value_parses() {
        for (text, expected) in [
            ("inherit", WorkerAgentSetting::Inherit),
            ("select", WorkerAgentSetting::Select),
            ("claude", WorkerAgentSetting::Claude),
            ("codex", WorkerAgentSetting::Codex),
        ] {
            assert_eq!(WorkerAgentSetting::parse(text), Some(expected));
            let config = parse(&format!("[brigade]\nworker_agent = \"{text}\"\n"));
            assert_eq!(config.brigade.worker_agent, expected);
        }
    }

    #[test]
    fn worker_agent_is_case_insensitive_and_trims_whitespace() {
        for text in ["Codex", "CODEX", "  codex  "] {
            assert_eq!(
                WorkerAgentSetting::parse(text),
                Some(WorkerAgentSetting::Codex)
            );
        }
    }

    // -- GoinkyoAgentSetting ---------------------------------------------

    #[test]
    fn goinkyo_agent_defaults_to_inherit() {
        assert_eq!(GoinkyoAgentSetting::default(), GoinkyoAgentSetting::Inherit);
        assert_eq!(
            BrigadeConfig::default().goinkyo_agent,
            GoinkyoAgentSetting::Inherit
        );
        assert_eq!(
            parse(
                "[brigade]
workers = 2
"
            )
            .brigade
            .goinkyo_agent,
            GoinkyoAgentSetting::Inherit,
            "a file written before the key existed takes the built-in"
        );
    }

    #[test]
    fn goinkyo_agent_every_known_value_parses() {
        for (text, expected) in [
            ("inherit", GoinkyoAgentSetting::Inherit),
            ("claude", GoinkyoAgentSetting::Claude),
            ("codex", GoinkyoAgentSetting::Codex),
            ("agy", GoinkyoAgentSetting::Agy),
        ] {
            assert_eq!(GoinkyoAgentSetting::parse(text), Some(expected));
            let config = parse(&format!(
                "[brigade]
goinkyo_agent = \"{text}\"
"
            ));
            assert_eq!(config.brigade.goinkyo_agent, expected);
        }
    }

    #[test]
    fn goinkyo_agent_is_case_insensitive_and_trims_whitespace() {
        for text in ["Codex", "CODEX", "  codex  "] {
            assert_eq!(
                GoinkyoAgentSetting::parse(text),
                Some(GoinkyoAgentSetting::Codex)
            );
        }
        for text in ["Inherit", "INHERIT", "  inherit  "] {
            assert_eq!(
                GoinkyoAgentSetting::parse(text),
                Some(GoinkyoAgentSetting::Inherit)
            );
        }
    }

    #[test]
    fn goinkyo_agent_refuses_a_value_that_is_not_one_of_its_four() {
        for bad in [
            "\"made-up-product\"",
            "\"\"",
            "\"  \"",
            "\"inherits\"",
            "\"select\"",
        ] {
            assert_refused_naming(
                &format!(
                    "[brigade]
goinkyo_agent = {bad}
"
                ),
                "goinkyo_agent",
                bad.trim_matches('"'),
                &["inherit", "claude", "codex", "agy"],
            );
        }
        assert_wrong_type(
            "[brigade]
goinkyo_agent = 5
",
            "a string",
        );
        assert_eq!(GoinkyoAgentSetting::parse(""), None, "empty is not a value");
    }

    #[test]
    fn the_resolver_covers_every_setting_for_every_directors_product() {
        use AgentKind::{Agy, ClaudeCode, Codex};
        use GoinkyoAgentSetting::{Agy as AgySetting, Claude, Codex as CodexSetting, Inherit};
        for (setting, director, expected) in [
            (Inherit, ClaudeCode, ClaudeCode),
            (Inherit, Codex, Codex),
            (Claude, ClaudeCode, ClaudeCode),
            (Claude, Codex, ClaudeCode),
            (CodexSetting, ClaudeCode, Codex),
            (CodexSetting, Codex, Codex),
            (AgySetting, ClaudeCode, Agy),
            (AgySetting, Codex, Agy),
            (AgySetting, Agy, Agy),
        ] {
            // The fact only moves `inherit` under an agy Director, which the
            // test after this one pins; here no product reads it.
            for support in [AgySupport::none(), ALL_AGY] {
                assert_eq!(
                    resolve_goinkyo_agent(setting, director, support),
                    expected,
                    "{setting:?} under a {director:?} Director, {support:?}"
                );
            }
        }
    }

    const ALL_AGY: AgySupport = AgySupport {
        worker: true,
        goinkyo: true,
        planner: true,
    };

    #[test]
    fn inherit_under_an_agy_director_is_agy_exactly_where_the_role_runs_and_claude_elsewhere() {
        use AgentKind::{Agy, ClaudeCode};
        // Goinkyo and Planner are told apart: one role's fact is not the other's.
        let goinkyo_only = AgySupport {
            goinkyo: true,
            ..AgySupport::none()
        };
        let planner_only = AgySupport {
            planner: true,
            ..AgySupport::none()
        };
        for (support, goinkyo, planner) in [
            (AgySupport::none(), ClaudeCode, ClaudeCode),
            (goinkyo_only, Agy, ClaudeCode),
            (planner_only, ClaudeCode, Agy),
            (ALL_AGY, Agy, Agy),
        ] {
            assert_eq!(
                resolve_goinkyo_agent(GoinkyoAgentSetting::Inherit, Agy, support),
                goinkyo,
                "{support:?}"
            );
            assert_eq!(
                resolve_planner_agent(PlannerAgentSetting::Inherit, Some(Agy), support),
                planner,
                "{support:?}"
            );
            // An explicit setting never moves with the fact: refusing it is the
            // caller's, in the role's own sentence.
            assert_eq!(
                resolve_goinkyo_agent(GoinkyoAgentSetting::Agy, ClaudeCode, support),
                Agy
            );
            assert_eq!(
                resolve_planner_agent(PlannerAgentSetting::Agy, None, support),
                Agy
            );
            assert_eq!(
                resolve_goinkyo_agent(GoinkyoAgentSetting::Claude, Agy, support),
                ClaudeCode
            );
        }
    }

    fn only(agent: AgentKind) -> BTreeSet<AgentKind> {
        BTreeSet::from([agent])
    }

    #[test]
    fn an_agy_director_is_refused_until_its_side_is_installed_and_only_where_there_is_a_shell() {
        const DIRECTOR: BrigadeRole = BrigadeRole::Director;
        let both: BTreeSet<AgentKind> = AgentKind::ALL.into_iter().collect();
        let refusal = |enabled: &BTreeSet<AgentKind>, home: bool, install| {
            member_refusal(
                AgentKind::Agy,
                DIRECTOR,
                enabled,
                home,
                CodexHookFacts::NOT_CODEX,
                install,
            )
        };
        assert_eq!(refusal(&both, true, AgyInstall::Ready), None);
        assert_eq!(
            refusal(&both, true, AgyInstall::NotInstalled),
            Some(MemberRefusal::AgyNotInstalled)
        );
        // `agents` and the home are asked before the install, the order an
        // operator fixes them in; the operating system outranks all of it.
        assert_eq!(
            refusal(&only(AgentKind::Codex), true, AgyInstall::NotInstalled),
            Some(MemberRefusal::NotEnabled(AgentKind::Agy))
        );
        assert_eq!(
            refusal(&both, false, AgyInstall::NotInstalled),
            Some(MemberRefusal::HomeUnresolved(AgentKind::Agy))
        );
        assert_eq!(
            refusal(&only(AgentKind::Codex), false, AgyInstall::Unsupported),
            Some(MemberRefusal::AgyUnsupportedHere)
        );
        // The install fact is about agy: nothing is asked of it for another
        // product.
        for install in [AgyInstall::NotInstalled, AgyInstall::Unsupported] {
            assert_eq!(
                member_refusal(
                    AgentKind::ClaudeCode,
                    DIRECTOR,
                    &both,
                    true,
                    CodexHookFacts::NOT_CODEX,
                    install
                ),
                None
            );
        }
        // The sentences name the command, and belong to the agy conditions alone.
        let said = MemberRefusal::AgyNotInstalled.agy_sentence().unwrap();
        assert!(said.contains("`banto agy install`"), "{said}");
        let said = MemberRefusal::AgyUnsupportedHere.agy_sentence().unwrap();
        assert!(said.contains("Windows, macOS and Linux"), "{said}");
        // Pinned in full: a config key, a status line and a tool error repeat it.
        assert_eq!(
            MemberRefusal::AgyWorkerUnsupportedHere.agy_sentence(),
            Some("agy can be a Brigade's Worker on Windows, macOS and Linux only for now")
        );
        assert_eq!(
            AgentKind::AGY_WORKER_UNSUPPORTED_HERE,
            "agy can be a Brigade's Worker on Windows, macOS and Linux only for now"
        );
        assert_eq!(MemberRefusal::CodexHookNotPrimed.agy_sentence(), None);
    }

    #[test]
    fn a_goinkyo_refusal_is_the_first_unmet_condition_in_the_order_it_is_fixed() {
        use AgentKind::{ClaudeCode, Codex};
        const GOINKYO: BrigadeRole = BrigadeRole::Goinkyo;
        let both: BTreeSet<AgentKind> = AgentKind::ALL.into_iter().collect();
        let hook = |launchable, primed| CodexHookFacts { launchable, primed };
        // Nothing wrong: a Claude Goinkyo never asks about Codex's hook, and a
        // Codex one needs it launchable and primed.
        assert_eq!(
            member_refusal(
                ClaudeCode,
                GOINKYO,
                &both,
                true,
                hook(false, false),
                AgyInstall::Ready
            ),
            None
        );
        assert_eq!(
            member_refusal(
                Codex,
                GOINKYO,
                &both,
                true,
                hook(true, true),
                AgyInstall::Ready
            ),
            None
        );
        assert_eq!(
            member_refusal(
                Codex,
                GOINKYO,
                &both,
                true,
                hook(true, false),
                AgyInstall::Ready
            ),
            Some(MemberRefusal::CodexHookNotPrimed)
        );
        // A path the hook cannot carry outranks the trust record: trusted or
        // not, the hook never runs.
        for primed in [false, true] {
            assert_eq!(
                member_refusal(
                    Codex,
                    GOINKYO,
                    &both,
                    true,
                    hook(false, primed),
                    AgyInstall::Ready
                ),
                Some(MemberRefusal::CodexHookNotLaunchable)
            );
        }
        // An agy Goinkyo and Planner are refused for the machine, in the role's own
        // words, before `agents` or the home is asked; a machine that runs the
        // role asks the rest.
        for (role, refused) in [
            (
                BrigadeRole::Goinkyo,
                MemberRefusal::AgyGoinkyoUnsupportedHere,
            ),
            (
                BrigadeRole::Planner,
                MemberRefusal::AgyPlannerUnsupportedHere,
            ),
        ] {
            let ask = |support, enabled: &BTreeSet<AgentKind>, install| {
                member_refusal_here(
                    AgentKind::Agy,
                    role,
                    enabled,
                    true,
                    hook(true, true),
                    install,
                    support,
                )
            };
            assert_eq!(
                ask(AgySupport::none(), &only(Codex), AgyInstall::NotInstalled),
                Some(refused),
                "{role:?}"
            );
            assert_eq!(
                refused.agy_sentence(),
                AgySupport::none().refusal(role),
                "{role:?}"
            );
            assert_eq!(ask(ALL_AGY, &both, AgyInstall::Ready), None, "{role:?}");
            assert_eq!(
                ask(ALL_AGY, &both, AgyInstall::NotInstalled),
                Some(MemberRefusal::AgyNotInstalled),
                "{role:?}"
            );
            assert_eq!(
                ask(ALL_AGY, &only(Codex), AgyInstall::Ready),
                Some(MemberRefusal::NotEnabled(AgentKind::Agy)),
                "{role:?}"
            );
        }
        // Left out of `agents`.
        assert_eq!(
            member_refusal(
                Codex,
                GOINKYO,
                &only(ClaudeCode),
                true,
                hook(true, true),
                AgyInstall::Ready
            ),
            Some(MemberRefusal::NotEnabled(Codex))
        );
        assert_eq!(
            member_refusal(
                ClaudeCode,
                GOINKYO,
                &only(Codex),
                true,
                hook(true, true),
                AgyInstall::Ready
            ),
            Some(MemberRefusal::NotEnabled(ClaudeCode))
        );
        // A home that did not resolve outranks the hook, which lives in it.
        assert_eq!(
            member_refusal(
                Codex,
                GOINKYO,
                &both,
                false,
                hook(false, false),
                AgyInstall::Ready
            ),
            Some(MemberRefusal::HomeUnresolved(Codex))
        );
        assert_eq!(
            member_refusal(
                ClaudeCode,
                GOINKYO,
                &both,
                false,
                hook(false, false),
                AgyInstall::Ready
            ),
            Some(MemberRefusal::HomeUnresolved(ClaudeCode))
        );
        // Not enabled outranks everything after it.
        assert_eq!(
            member_refusal(
                Codex,
                GOINKYO,
                &only(ClaudeCode),
                false,
                hook(false, false),
                AgyInstall::Ready
            ),
            Some(MemberRefusal::NotEnabled(Codex))
        );
    }

    #[test]
    fn brigade_briefings_default_to_something_that_names_the_tools_and_substitutes() {
        // Asserted structurally, not word for word: the prose is meant to be
        // edited (it is banto's delegation policy, see `director_prompt`),
        // and a test that pins its exact wording would just be a second copy
        // to keep in sync.
        let config = parse("");
        let director = config.brigade.prompt_for(BrigadeRole::Director).unwrap();
        assert!(director.contains("{brigade}") && director.contains("{peers}"));
        assert!(director.contains("send_to_peer") && director.contains("check_messages"));
        // The tool that names a Worker is mentioned, and the placeholders the
        // renderer substitutes are the same two as before: no new one.
        assert!(director.contains("name_member"));
        assert!(director.starts_with("You are the Director of banto brigade {brigade}."));
        assert_eq!(director.matches("{brigade}").count(), 1);
        assert_eq!(director.matches("{peers}").count(), 1);
        assert!(!director.contains("{token}") && !director.contains("{name}"));

        let worker = config.brigade.prompt_for(BrigadeRole::Worker).unwrap();
        assert!(worker.contains("{brigade}") && worker.contains("{token}"));
        assert!(worker.contains("send_to_peer") && worker.contains("check_messages"));
    }

    #[test]
    fn the_default_worker_prompt_says_where_each_claim_rests_and_allows_the_tree_for_files_the_director_named()
     {
        // Pins the two things the sentence must keep saying. An absolute ban on
        // the working tree made a Codex Worker refuse to review an uncommitted
        // change a Director had pinned by hash: Codex receives the briefing as
        // developer instructions, so even the operator's typed words could not
        // lift it, and reviewing before committing is how a brigade works.
        let config = Config::default();
        let worker = config.brigade.prompt_for(BrigadeRole::Worker).unwrap();
        let prompt = worker.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            prompt.contains("Say which source each claim about this repository rests on"),
            "{prompt}"
        );
        assert!(
            prompt.contains("`git show HEAD:<path>` for what is committed"),
            "committed state is read from HEAD: {prompt}"
        );
        assert!(
            prompt.contains(
                "the working tree only for files the Director has asked you to edit or review"
            ),
            "the tree is allowed for what the Director asked for: {prompt}"
        );
        assert!(
            !prompt.contains("never on the working tree"),
            "no absolute ban: {prompt}"
        );
    }

    #[test]
    fn the_default_director_briefing_prices_a_message_and_sends_a_worker_only_work() {
        let prompt = Config::default()
            .brigade
            .director_prompt
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        // The price is conditional on the relay, which is on unless configured off.
        assert_eq!(Config::default().brigade.relay, RelayMode::Auto);
        assert!(
            prompt.contains("With banto's relay on, which is the default"),
            "the relay condition is stated: {prompt}"
        );
        assert!(
            prompt.contains("wakes an idle recipient for a turn over its whole context"),
            "the price of a message is stated: {prompt}"
        );
        assert!(
            !prompt.contains("Every message wakes"),
            "a wake is not unconditional: {prompt}"
        );
        // And it is not guaranteed, so a sent message is not a read one.
        assert!(
            prompt.to_lowercase().contains("a wake is not guaranteed"),
            "no promise of delivery: {prompt}"
        );
        assert!(prompt.contains("member is busy; one nobody takes is shown as held"));
        assert!(!prompt.contains("a draft in a pane holds"));
        assert!(
            prompt.contains("only work, or a correction to work in flight"),
            "{prompt}"
        );
        // A stop is allowed whenever work may still be running: a Worker can send
        // an interim report or a question and keep going, so a report does not
        // mean it is finished.
        assert!(
            prompt.contains("and a stop whenever its work may still be running"),
            "{prompt}"
        );
        // The prohibition is for a Worker whose errand is finished and reported.
        assert!(
            prompt.contains(
                "Thanks, a stand-down and a closing note go to no Worker whose errand \
                 is finished and reported"
            ),
            "{prompt}"
        );
        assert!(
            prompt.contains("not even when the operator ends the day"),
            "{prompt}"
        );
        assert!(
            !prompt.contains("has already reported") && !prompt.contains("nothing in flight"),
            "a report alone is not read as the end of the work: {prompt}"
        );
        assert!(
            prompt
                .contains("banto itself tells the operator when the whole brigade has gone quiet"),
            "{prompt}"
        );
        // brigade_status says idle for a Codex Worker too, but from its turn record
        // alone (background work is invisible there), so the rule does not rest on it.
        assert!(
            !prompt.contains("shows in brigade_status"),
            "no claim about what brigade_status shows of a Worker: {prompt}"
        );
    }

    #[test]
    fn the_default_worker_briefing_says_not_to_reply_to_a_message_that_asks_for_nothing() {
        let prompt = Config::default()
            .brigade
            .worker_prompt
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            prompt.contains("Do not reply to a message that asks for nothing"),
            "{prompt}"
        );
        assert!(
            prompt.contains("a reply can wake the Director for a turn over its whole context"),
            "the reason is the price, and it is conditional: {prompt}"
        );
        assert!(!prompt.contains("each reply wakes"), "{prompt}");
    }

    #[test]
    fn brigade_briefings_are_overridable_and_an_empty_one_launches_with_no_flag() {
        let config = parse("[brigade]\ndirector_prompt = \"lead {peers}\"\nworker_prompt = \"\"\n");
        assert_eq!(
            config.brigade.prompt_for(BrigadeRole::Director),
            Some("lead {peers}")
        );
        assert_eq!(config.brigade.prompt_for(BrigadeRole::Worker), None);
    }

    #[test]
    fn the_default_director_briefing_sends_reports_and_state_to_progress_not_to_the_pane() {
        let prompt = &Config::default().brigade.director_prompt;
        assert!(prompt.contains("update_progress"), "{prompt}");
        assert!(
            prompt.contains("you write only two things: answers to what the operator"),
            "{prompt}"
        );
        assert!(prompt.contains("not on every report"), "{prompt}");
        assert!(prompt.contains("with no call at all if nothing changed"));
        // Delegating and keeping work are recorded there, not announced.
        assert!(
            !prompt.contains("tell the operator in one line"),
            "{prompt}"
        );
        assert!(
            !prompt.contains("tell the operator that in one line"),
            "{prompt}"
        );
        assert_eq!(prompt.matches("record that in Progress").count(), 2);
    }

    #[test]
    fn the_default_director_briefing_names_request_decision_and_says_when_to_use_it() {
        let prompt = &Config::default().brigade.director_prompt;
        // The tool by name, and what it is for: the operator alone can decide it
        // AND work stops until they do, with the question written in its own pane.
        assert!(prompt.contains("request_decision"), "{prompt}");
        assert!(
            prompt.contains("call request_decision with the question as `question`"),
            "{prompt}"
        );
        // Call first, write last: text before a tool call is not reliably shown.
        assert!(
            prompt.contains("as the last tool call of the turn, then end the turn by writing that question in full in your pane, once"),
            "{prompt}"
        );
        assert!(!prompt.contains("FIRST"), "{prompt}");
        assert!(
            prompt.contains("Both go in a turn's last text, after its tool calls"),
            "{prompt}"
        );
        assert!(prompt.contains("The list shows only that you are waiting"));
        assert!(prompt.contains("the operator alone can decide"), "{prompt}");
        assert!(prompt.contains("work stops"), "{prompt}");
        // banto itself says when the brigade has gone quiet: no announcing.
        assert!(
            prompt.contains("banto itself tells the operator"),
            "{prompt}"
        );
        assert!(prompt.contains("gone quiet"), "{prompt}");
        assert!(prompt.contains("do not announce"), "{prompt}");
        // The Director's own question picker is for when no Worker is running.
        assert!(
            prompt.contains("only when no Worker is running"),
            "{prompt}"
        );
        // It does not stop the Workers, and it is not for status or what can be settled.
        assert!(prompt.contains("does not stop Workers"), "{prompt}");
        assert!(
            prompt.contains("later turns carry on with whatever can proceed"),
            "{prompt}"
        );
        assert!(prompt.contains("status"), "{prompt}");
        // And it still renders: nothing in it is a placeholder.
        assert!(
            !prompt
                .replace("{brigade}", "")
                .replace("{peers}", "")
                .contains('{')
        );
    }

    #[test]
    fn a_requested_decision_is_an_attention_event_unless_the_config_turns_it_off() {
        assert!(Config::default().brigade.request_attention);
        assert!(parse("").brigade.request_attention);
        assert!(parse("[brigade]\nworkers = 2\n").brigade.request_attention);
        assert!(
            !parse("[brigade]\nrequest_attention = false\n")
                .brigade
                .request_attention
        );
        assert!(
            parse("[brigade]\nrequest_attention = true\n")
                .brigade
                .request_attention
        );
    }

    #[test]
    fn the_brigade_message_log_is_off_unless_the_config_turns_it_on() {
        assert!(!Config::default().brigade.message_log);
        assert!(!parse("").brigade.message_log);
        assert!(!parse("[brigade]\nworkers = 2\n").brigade.message_log);
        assert!(parse("[brigade]\nmessage_log = true\n").brigade.message_log);
    }

    #[test]
    fn brigade_goinkyo_prompt_defaults_to_something_that_substitutes_and_names_the_tool() {
        let config = parse("");
        let goinkyo = config.brigade.prompt_for(BrigadeRole::Goinkyo).unwrap();
        assert!(goinkyo.contains("{brigade}"));
        assert!(goinkyo.contains("{request}"));
        assert!(goinkyo.contains("send_to_peer"));
    }

    #[test]
    fn brigade_goinkyo_model_effort_permission_mode_and_disallowed_tools_default_and_have_their_own_empty_escape_hatch()
     {
        let config = Config::default();
        assert_eq!(config.brigade.goinkyo_model(), Some("opus"));
        assert_eq!(config.brigade.goinkyo_effort(), Some("xhigh"));
        assert_eq!(config.brigade.goinkyo_permission_mode(), Some("auto"));
        assert_eq!(
            config.brigade.goinkyo_disallowed_tools(),
            Some("Edit,Write,NotebookEdit")
        );

        let cleared = parse(
            "[brigade]\ngoinkyo_model = \"\"\ngoinkyo_effort = \"\"\n\
             goinkyo_permission_mode = \"\"\ngoinkyo_disallowed_tools = \"\"\n",
        );
        assert_eq!(cleared.brigade.goinkyo_model(), None);
        assert_eq!(cleared.brigade.goinkyo_effort(), None);
        assert_eq!(cleared.brigade.goinkyo_permission_mode(), None);
        assert_eq!(cleared.brigade.goinkyo_disallowed_tools(), None);

        let overridden = parse(
            "[brigade]\ngoinkyo_model = \"opus\"\ngoinkyo_effort = \"low\"\n\
             goinkyo_permission_mode = \"plan\"\ngoinkyo_disallowed_tools = \"Bash\"\n",
        );
        assert_eq!(overridden.brigade.goinkyo_model(), Some("opus"));
        assert_eq!(overridden.brigade.goinkyo_effort(), Some("low"));
        assert_eq!(overridden.brigade.goinkyo_permission_mode(), Some("plan"));
        assert_eq!(overridden.brigade.goinkyo_disallowed_tools(), Some("Bash"));
    }

    #[test]
    fn an_existing_config_toml_without_goinkyo_model_effort_permission_mode_or_disallowed_tools_gets_the_defaults()
     {
        // Same reasoning as `an_existing_config_toml_without_goinkyo_prompt_
        // gets_the_default`: a file written before these fields existed
        // must keep loading with their own defaults, not an empty value.
        let config = parse("[brigade]\nworker_model = \"sonnet\"\n");
        assert_eq!(config.brigade.goinkyo_model(), Some("opus"));
        assert_eq!(config.brigade.goinkyo_effort(), Some("xhigh"));
        assert_eq!(config.brigade.goinkyo_permission_mode(), Some("auto"));
        assert_eq!(
            config.brigade.goinkyo_disallowed_tools(),
            Some("Edit,Write,NotebookEdit")
        );
    }

    #[test]
    fn brigade_worker_permission_mode_defaults_to_auto_and_has_its_own_empty_escape_hatch() {
        let config = Config::default();
        assert_eq!(config.brigade.worker_permission_mode(), Some("auto"));

        let cleared = parse("[brigade]\nworker_permission_mode = \"\"\n");
        assert_eq!(cleared.brigade.worker_permission_mode(), None);

        let overridden = parse("[brigade]\nworker_permission_mode = \"plan\"\n");
        assert_eq!(overridden.brigade.worker_permission_mode(), Some("plan"));
    }

    #[test]
    fn an_existing_config_toml_without_worker_permission_mode_gets_the_default() {
        // Same reasoning as `an_existing_config_toml_without_goinkyo_model_
        // effort_permission_mode_or_disallowed_tools_gets_the_defaults`: a
        // file written before this field existed must keep loading with its
        // own default, not an empty value.
        let config = parse("[brigade]\nworker_model = \"sonnet\"\n");
        assert_eq!(config.brigade.worker_permission_mode(), Some("auto"));
    }

    #[test]
    fn brigade_goinkyo_prompt_is_overridable_and_an_empty_one_launches_with_no_flag() {
        let overridden = parse("[brigade]\ngoinkyo_prompt = \"advise on {brigade}\"\n");
        assert_eq!(
            overridden.brigade.prompt_for(BrigadeRole::Goinkyo),
            Some("advise on {brigade}")
        );

        let cleared = parse("[brigade]\ngoinkyo_prompt = \"\"\n");
        assert_eq!(cleared.brigade.prompt_for(BrigadeRole::Goinkyo), None);
    }

    #[test]
    fn an_existing_config_toml_without_goinkyo_prompt_gets_the_default() {
        // A file written before `goinkyo_prompt` existed must keep loading:
        // the new field silently takes its own default rather than erroring
        // or leaving the Goinkyo briefing empty.
        let config = parse("[brigade]\nworker_model = \"sonnet\"\n");
        assert_eq!(config.brigade.goinkyo_prompt, DEFAULT_GOINKYO_PROMPT);
    }

    #[test]
    fn partial_toml_fills_remaining_defaults() {
        let config = parse("agents = \"codex\"\n");
        assert_eq!(config.agents, "codex");
        assert_eq!(config.activity, ActivityConfig::default());
        assert_eq!(config.db_path, None);
    }

    #[test]
    fn partial_activity_section_fills_remaining_defaults() {
        let config = parse("[activity]\ntoday_hours = 12\n");
        assert_eq!(config.activity.today_hours, 12);
        assert_eq!(config.activity.week_days, 7);
    }

    #[test]
    fn unknown_keys_are_ignored() {
        let config = parse("future_option = true\n[some_new_section]\nx = 1\n");
        assert_eq!(config, Config::default());
    }

    /// `opener` was a setting once (how a session was opened outside banto's own
    /// panes). A config file that still has it, as a key or as a section, in any
    /// shape — a value it used to reject included — is an unknown key like any
    /// other: no error, and nothing else in the file is affected.
    #[test]
    fn a_retired_opener_setting_is_ignored_in_every_shape() {
        for text in [
            "opener = \"psmux\"\n",
            "opener = \"in-place\"\n",
            "opener = \"no-such-backend\"\n",
            "opener = 3\n",
            "[opener]\nmode = \"psmux\"\n",
            "[opener]\n",
            "[[opener]]\nbackend = \"tmux\"\n",
        ] {
            assert_eq!(parse(text), Config::default(), "{text:?}");
        }
        let config = parse("[opener.extra]\nx = 1\n[activity]\ntoday_hours = 12\n");
        assert_eq!(config.activity.today_hours, 12);
    }

    #[test]
    fn agent_binaries_default_to_none() {
        let config = Config::default();
        assert_eq!(config.agent_binaries.claude, None);
        assert_eq!(config.agent_binaries.codex, None);
        assert_eq!(config.agent_binaries.agy, None);
    }

    #[test]
    fn the_agy_binary_override_parses() {
        let config = parse("[agent_binaries]\nagy = \"C:/tools/agy.exe\"\n");
        assert_eq!(
            config.agent_binaries.agy,
            Some(PathBuf::from("C:/tools/agy.exe"))
        );
        assert_eq!(config.agent_binaries.claude, None);
    }

    #[test]
    fn agent_binaries_parse_independently() {
        let config = parse("[agent_binaries]\ncodex = \"C:/tools/codex.exe\"\n");
        assert_eq!(config.agent_binaries.claude, None);
        assert_eq!(
            config.agent_binaries.codex,
            Some(PathBuf::from("C:/tools/codex.exe"))
        );
    }

    #[test]
    fn removed_agent_home_keys_are_refused_with_migration_instructions() {
        for (key, variable) in [
            ("claude_home", "CLAUDE_CONFIG_DIR"),
            ("codex_home", "CODEX_HOME"),
        ] {
            for value in ["\"/synthetic\"", "5"] {
                let error = toml::from_str::<Config>(&format!("{key} = {value}\n"))
                    .unwrap_err()
                    .to_string();
                assert!(error.contains(key) && error.contains(variable), "{error}");
            }
        }
    }

    #[test]
    fn data_dir_is_a_top_level_key_and_means_nothing_under_a_section() {
        let config = parse(
            "data_dir = \"C:/synthetic/banto-data\"
",
        );
        assert_eq!(
            config.data_dir,
            Some(PathBuf::from("C:/synthetic/banto-data"))
        );
        // Written after a `[section]` header the key belongs to that table, which
        // reads it as an unknown field: ignored, not an error, and not the data
        // directory. `docs/configuration.md` warns about it, so this is what it relies on.
        let config = parse(
            "[brigade]
data_dir = \"C:/synthetic/banto-data\"
",
        );
        assert_eq!(config.data_dir, None);
    }

    #[test]
    fn default_agent_takes_each_product_and_is_unset_when_absent() {
        assert_eq!(parse("").default_agent, None);
        for (written, agent) in [
            ("claude", AgentKind::ClaudeCode),
            ("codex", AgentKind::Codex),
            ("agy", AgentKind::Agy),
            (" Codex ", AgentKind::Codex),
        ] {
            let config = parse(&format!("default_agent = \"{written}\"\n"));
            assert_eq!(config.default_agent, Some(agent), "{written:?}");
        }
        // Not a key of any table: written under a header it is ignored, as
        // `data_dir` is.
        assert_eq!(
            parse("[brigade]\ndefault_agent = \"codex\"\n").default_agent,
            None
        );
    }

    #[test]
    fn default_agent_refuses_a_value_that_names_no_product() {
        for bad in [
            "\"typo\"",
            "\"\"",
            "\"  \"",
            "\"all\"",
            "\"inherit\"",
            "\"claude,codex\"",
        ] {
            assert_refused_naming(
                &format!("default_agent = {bad}\n"),
                "default_agent",
                bad.trim_matches('"'),
                &["claude", "codex", "agy"],
            );
        }
        assert_wrong_type("default_agent = 1\n", "a string");
        assert_wrong_type("default_agent = [\"codex\"]\n", "a string");
    }

    #[test]
    fn wrong_field_type_is_a_parse_error() {
        let result: Result<Config, _> = toml::from_str("claude_home = 5\n");
        assert!(result.is_err());
    }

    #[test]
    fn agents_setting_parses_as_a_plain_string() {
        let config = parse("agents = \"codex\"\n");
        assert_eq!(config.agents, "codex");
    }

    // -- resolve_agents ------------------------------------------------

    fn all_agents() -> BTreeSet<AgentKind> {
        AgentKind::ALL.into_iter().collect()
    }

    #[test]
    fn resolve_agents_empty_means_all() {
        let resolved = resolve_agents("");
        assert_eq!(resolved.enabled, all_agents());
    }

    #[test]
    fn resolve_agents_all_is_case_insensitive_and_trims_whitespace() {
        for text in ["all", "ALL", "All", "  all  "] {
            let resolved = resolve_agents(text);
            assert_eq!(resolved.enabled, all_agents());
        }
    }

    #[test]
    fn resolve_agents_single_name() {
        assert_eq!(
            resolve_agents("codex").enabled,
            BTreeSet::from([AgentKind::Codex])
        );
        assert_eq!(
            resolve_agents("claude").enabled,
            BTreeSet::from([AgentKind::ClaudeCode])
        );
    }

    #[test]
    fn resolve_agents_comma_separated_list_is_case_insensitive_and_trims_whitespace() {
        assert_eq!(
            resolve_agents(" Claude ,CODEX ").enabled,
            BTreeSet::from([AgentKind::ClaudeCode, AgentKind::Codex])
        );
    }

    #[test]
    fn resolve_agents_stays_total_for_a_config_built_in_code() {
        // A file with such a value is refused ([`agents_setting`]); a hand-built
        // `Config` can still hold one, and discovers something rather than nothing.
        assert_eq!(
            resolve_agents("claude,made-up-product").enabled,
            BTreeSet::from([AgentKind::ClaudeCode])
        );
        assert_eq!(resolve_agents("made-up-product").enabled, all_agents());
        assert_eq!(
            resolve_agents("nonsense,also-nonsense").enabled,
            all_agents()
        );
    }

    #[test]
    fn resolve_agents_a_repeated_name_still_yields_one_entry() {
        assert_eq!(
            resolve_agents("codex,codex").enabled,
            BTreeSet::from([AgentKind::Codex])
        );
    }

    // -- a value no setting takes stops banto -------------------------------
    //
    // Every setting that reads one of a fixed set of words refuses a value that
    // is not one of them, as it does a value of the wrong TOML type: a typo that
    // silently became the built-in ran the operator's agents on something they
    // did not choose. Trimming and case, where a setting had them, are kept; a
    // free-text setting (a model, an effort, a prompt) is not in this list
    // because it never had a fixed set.

    /// What `toml` says about `text` as a `Config`, or `None` when it loads.
    fn refusal(text: &str) -> Option<String> {
        toml::from_str::<Config>(text)
            .err()
            .map(|error| error.to_string())
    }

    /// `text` is refused by `key`'s own reason sentence, not by some other `toml`
    /// error: `toml` echoes the offending source line, so the key and the value
    /// would be in any message about that line. The sentence is checked whole
    /// (`` `key` does not take "given"; it takes ... ``) and for each accepted word.
    fn assert_refused_naming(text: &str, key: &str, given: &str, accepted: &[&str]) {
        let message = refusal(text).unwrap_or_else(|| panic!("{text:?} loaded"));
        assert!(
            message.starts_with("TOML parse error at line "),
            "{message}"
        );
        let reason = message
            .lines()
            .find(|line| line.starts_with('`'))
            .unwrap_or_else(|| panic!("no reason sentence in {message}"));
        let lead = format!("`{key}` does not take {given:?}; it takes ");
        assert!(reason.starts_with(&lead), "{lead} in {reason}");
        for word in accepted {
            assert!(reason.contains(word), "{word} in {reason}");
        }
    }

    /// `text` is refused for having the wrong TOML type, with `toml`'s own
    /// "invalid type ... expected `expected`" reason.
    fn assert_wrong_type(text: &str, expected: &str) {
        let message = refusal(text).unwrap_or_else(|| panic!("{text:?} loaded"));
        assert!(
            message.contains("invalid type: ") && message.contains(&format!("expected {expected}")),
            "{text:?}: {message}"
        );
    }

    #[test]
    fn relay_refuses_a_value_that_is_not_auto_or_manual() {
        for bad in ["\"typo\"", "\"\"", "\"  \"", "\"manual!\""] {
            assert_refused_naming(
                &format!("[brigade]\nrelay = {bad}\n"),
                "relay",
                bad.trim_matches('"'),
                &["auto", "manual"],
            );
        }
        for (ok, mode) in [
            ("auto", RelayMode::Auto),
            ("manual", RelayMode::Manual),
            (" Manual ", RelayMode::Manual),
            ("AUTO", RelayMode::Auto),
        ] {
            assert_eq!(
                parse(&format!("[brigade]\nrelay = \"{ok}\"\n"))
                    .brigade
                    .relay,
                mode
            );
        }
    }

    #[test]
    fn keys_kitty_keyboard_is_auto_unless_the_file_says_otherwise() {
        assert_eq!(Config::default().keys.kitty_keyboard, KittyKeyboard::Auto);
        assert_eq!(parse("[keys]\n").keys.kitty_keyboard, KittyKeyboard::Auto);
    }

    #[test]
    fn keys_kitty_keyboard_takes_auto_on_or_off_and_refuses_anything_else() {
        for (ok, mode) in [
            ("auto", KittyKeyboard::Auto),
            (" On ", KittyKeyboard::On),
            ("OFF", KittyKeyboard::Off),
        ] {
            assert_eq!(
                parse(&format!("[keys]\nkitty_keyboard = \"{ok}\"\n"))
                    .keys
                    .kitty_keyboard,
                mode,
                "{ok}"
            );
        }
        for bad in ["", "true", "always"] {
            assert_refused_naming(
                &format!("[keys]\nkitty_keyboard = \"{bad}\"\n"),
                "kitty_keyboard",
                bad,
                &["\"auto\"", "\"on\"", "\"off\""],
            );
        }
        assert!(refusal("[keys]\nkitty_keyboard = true\n").is_some());
    }

    #[test]
    fn keys_kitty_keyboard_asks_only_on_unix() {
        use KittyKeyboard::{Auto, Off, On};
        for (mode, wt_session, asks) in [
            (Auto, true, true),
            (Auto, false, false),
            (On, false, true),
            (Off, true, false),
        ] {
            assert_eq!(mode.asks(true, wt_session), asks, "{mode:?} {wt_session}");
            assert!(!mode.asks(false, wt_session), "{mode:?} {wt_session}");
        }
    }

    #[test]
    fn attention_notify_is_osc777_unless_the_file_says_otherwise() {
        assert_eq!(Config::default().attention.notify, HostNotify::Osc777);
        assert_eq!(parse("").attention.notify, HostNotify::Osc777);
        assert_eq!(parse("[attention]\n").attention.notify, HostNotify::Osc777);
    }

    #[test]
    fn attention_notify_takes_osc777_or_off_and_refuses_anything_else() {
        for (ok, mode) in [
            ("off", HostNotify::Off),
            ("Off", HostNotify::Off),
            ("osc777", HostNotify::Osc777),
            (" OSC777 ", HostNotify::Osc777),
        ] {
            assert_eq!(
                parse(&format!("[attention]\nnotify = \"{ok}\"\n"))
                    .attention
                    .notify,
                mode,
                "{ok}"
            );
        }
        for bad in [
            "\"auto\"",
            "\"typo\"",
            "\"\"",
            "\"osc9\"",
            "\"osc 777\"",
            "\"on\"",
        ] {
            assert_refused_naming(
                &format!("[attention]\nnotify = {bad}\n"),
                "notify",
                bad.trim_matches('"'),
                &["osc777", "off"],
            );
        }
        assert_wrong_type("[attention]\nnotify = true\n", "a string");
    }

    #[test]
    fn worker_agent_refuses_a_value_that_is_not_one_of_its_four() {
        for bad in ["\"typo\"", "\"\"", "\"  \"", "\"claud\""] {
            assert_refused_naming(
                &format!("[brigade]\nworker_agent = {bad}\n"),
                "worker_agent",
                bad.trim_matches('"'),
                &["inherit", "claude", "codex", "select"],
            );
        }
        for (ok, setting) in [
            ("inherit", WorkerAgentSetting::Inherit),
            ("select", WorkerAgentSetting::Select),
            (" Claude ", WorkerAgentSetting::Claude),
            ("CODEX", WorkerAgentSetting::Codex),
        ] {
            let config = parse(&format!("[brigade]\nworker_agent = \"{ok}\"\n"));
            assert_eq!(config.brigade.worker_agent, setting, "{ok}");
        }
    }

    #[test]
    fn goinkyo_consult_refuses_a_value_that_is_not_a_level_or_empty() {
        for bad in ["\"decision\"", "\"typo\"", "\"on\""] {
            assert_refused_naming(
                &format!("[brigade]\ngoinkyo_consult = {bad}\n"),
                "goinkyo_consult",
                bad.trim_matches('"'),
                &["off", "disputes", "design", "decisions"],
            );
        }
        // Not a string at all: the same as any wrong type.
        for bad in ["false", "3", "1.5", "[\"off\"]", "{ level = \"off\" }"] {
            assert_wrong_type(&format!("[brigade]\ngoinkyo_consult = {bad}\n"), "a string");
        }
        for ok in [
            "off",
            "disputes",
            "design",
            "decisions",
            " DESIGN ",
            "",
            "   ",
        ] {
            let config = parse(&format!("[brigade]\ngoinkyo_consult = \"{ok}\"\n"));
            assert_eq!(config.brigade.goinkyo_consult, ok);
        }
    }

    #[test]
    fn worker_autocompact_refuses_what_neither_product_takes_and_keeps_what_is_documented() {
        for bad in [
            "99999",
            "1000001",
            "-5",
            "\"abc\"",
            "\"250k\"",
            "\"1e6\"",
            "\"+250000\"",
            "\"99999\"",
        ] {
            assert_refused_naming(
                &format!("[brigade]\nworker_autocompact = {bad}\n"),
                "worker_autocompact",
                bad.trim_matches('"'),
                &["auto", "100000", "1000000"],
            );
        }
        for bad in ["true", "1.5", "250000.0", "[250000]", "{ n = 1 }"] {
            assert_wrong_type(
                &format!("[brigade]\nworker_autocompact = {bad}\n"),
                "an integer or a string",
            );
        }
        for (ok, passes) in [
            ("250000", Some("250000")),
            ("100000", Some("100000")),
            ("1000000", Some("1000000")),
            ("\"300000\"", Some("300000")),
            ("\"auto\"", Some("auto")),
            ("\"AUTO\"", Some("auto")),
            ("\" 300000 \"", Some("300000")),
            ("\"\"", None),
        ] {
            let config = parse(&format!("[brigade]\nworker_autocompact = {ok}\n"));
            assert_eq!(
                config.brigade.worker_autocompact().as_deref(),
                passes,
                "{ok}"
            );
        }
    }

    #[test]
    fn agents_refuses_a_name_that_is_not_a_product_even_beside_one_that_is() {
        for bad in [
            "\"made-up\"",
            "\"claude,made-up\"",
            "\"claude,\"",
            "\"claude codex\"",
        ] {
            assert_refused_naming(
                &format!("agents = {bad}\n"),
                "agents",
                bad.trim_matches('"'),
                &["all", "claude", "codex"],
            );
        }
        for ok in [
            "",
            "all",
            "ALL",
            "claude",
            "codex",
            "claude,codex",
            " Claude , CODEX ",
            "agy",
            "claude,agy",
        ] {
            assert_eq!(parse(&format!("agents = \"{ok}\"\n")).agents, ok);
        }
    }

    #[test]
    fn agy_can_be_named_for_workers_goinkyo_and_planner_on_every_os() {
        assert_eq!(AgentKind::from_token("agy"), Some(AgentKind::Agy));
        assert_eq!(
            parse("[brigade]\nworker_agent = \"agy\"\n")
                .brigade
                .worker_agent,
            WorkerAgentSetting::Agy
        );
        // A word and not a fact: nothing here reads the machine, so a config file
        // shared across machines is not refused where the role is not run.
        let brigade =
            parse("[brigade]\ngoinkyo_agent = \"agy\"\nplanner_agent = \" AGY \"\n").brigade;
        assert_eq!(brigade.goinkyo_agent, GoinkyoAgentSetting::Agy);
        assert_eq!(brigade.planner_agent, PlannerAgentSetting::Agy);
    }

    #[test]
    fn every_key_that_picks_a_members_product_accepts_exactly_the_products_that_can_hold_its_role()
    {
        // Walks every product, so a new one is judged by `AgentKind::can_be` and
        // not by a list of words kept beside it.
        for product in AgentKind::ALL {
            let token = product.as_token();
            let worker = product.can_be(BrigadeRole::Worker);
            let goinkyo = product.can_be(BrigadeRole::Goinkyo);
            let planner = product.can_be(BrigadeRole::Planner);
            assert_eq!(
                WorkerAgentSetting::parse(token).is_some(),
                worker,
                "{token}"
            );
            assert_eq!(
                GoinkyoAgentSetting::parse(token).is_some(),
                goinkyo,
                "{token}"
            );
            assert_eq!(
                PlannerAgentSetting::parse(token).is_some(),
                planner,
                "{token}"
            );
            let profile = format!(
                "[brigade.worker_profiles.p]
agent = \"{token}\"
"
            );
            assert_eq!(refusal(&profile).is_none(), worker, "{token}");
        }
    }

    #[test]
    fn inherit_follows_a_director_only_where_its_product_can_hold_the_role() {
        use AgentKind::{Agy, ClaudeCode, Codex};
        // Worker: the picker routes ask on `None`; a screenless route refuses.
        assert_eq!(WorkerAgentSetting::Inherit.follow(Codex, None), Some(Codex));
        assert_eq!(
            WorkerAgentSetting::Select.follow(ClaudeCode, Some(Codex)),
            Some(ClaudeCode)
        );
        assert_eq!(WorkerAgentSetting::Inherit.follow(Agy, None), None);
        assert_eq!(
            WorkerAgentSetting::Inherit.follow(Agy, Some(Codex)),
            Some(Codex)
        );
        assert_eq!(WorkerAgentSetting::Select.follow(Agy, None), None);
        assert_eq!(
            WorkerAgentSetting::Claude.follow(Agy, Some(Codex)),
            Some(ClaudeCode)
        );
        assert_eq!(WorkerAgentSetting::Codex.follow(Agy, None), Some(Codex));
        // Goinkyo and Planner: Claude under an agy Director where the machine
        // does not run the role (the fact false), an explicit setting unchanged.
        let none = AgySupport::none();
        assert_eq!(
            resolve_goinkyo_agent(GoinkyoAgentSetting::Inherit, Codex, none),
            Codex
        );
        assert_eq!(
            resolve_goinkyo_agent(GoinkyoAgentSetting::Inherit, Agy, none),
            ClaudeCode
        );
        assert_eq!(
            resolve_goinkyo_agent(GoinkyoAgentSetting::Codex, Agy, none),
            Codex
        );
        assert_eq!(
            resolve_planner_agent(PlannerAgentSetting::Inherit, Some(Codex), none),
            Codex
        );
        assert_eq!(
            resolve_planner_agent(PlannerAgentSetting::Inherit, Some(Agy), none),
            ClaudeCode
        );
        assert_eq!(
            resolve_planner_agent(PlannerAgentSetting::Codex, Some(Agy), none),
            Codex
        );
    }

    #[test]
    fn a_worker_without_a_profile_cannot_follow_an_agy_director_and_the_refusal_says_what_to_do() {
        let config = BrigadeConfig::default();
        let error = config
            .resolve_worker(
                None,
                AgentKind::Agy,
                None,
                &BTreeSet::from([AgentKind::ClaudeCode]),
            )
            .unwrap_err();
        assert_eq!(error, WorkerProfileError::NoWorkerProduct(AgentKind::Agy));
        let text = error.to_string();
        assert!(
            text.contains("agy") && text.contains("profile") && text.contains("worker_agent"),
            "{text}"
        );
        // A Director that can have followers is unaffected, and a profile
        // names the product itself.
        let resolved = config
            .resolve_worker(
                None,
                AgentKind::Codex,
                None,
                &BTreeSet::from([AgentKind::Codex]),
            )
            .unwrap();
        assert_eq!(resolved.agent, AgentKind::Codex);
    }

    #[test]
    fn under_an_agy_director_a_worker_takes_the_product_the_workers_use_now() {
        use AgentKind::{Agy, ClaudeCode, Codex};
        let both = BTreeSet::from([ClaudeCode, Codex]);
        let inherit = BrigadeConfig::default();
        assert_eq!(inherit.worker_agent, WorkerAgentSetting::Inherit);
        let resolved = inherit
            .resolve_worker(None, Agy, Some(Codex), &both)
            .unwrap();
        assert_eq!(resolved.agent, Codex);
        // An explicit `worker_agent` still wins over what the Workers use now,
        // and a profile names the product itself.
        let pinned = BrigadeConfig {
            worker_agent: WorkerAgentSetting::Claude,
            ..BrigadeConfig::default()
        };
        assert_eq!(
            pinned
                .resolve_worker(None, Agy, Some(Codex), &both)
                .unwrap()
                .agent,
            ClaudeCode
        );
        // The product the Workers use is still held to `agents`.
        assert!(matches!(
            inherit.resolve_worker(None, Agy, Some(Codex), &BTreeSet::from([ClaudeCode])),
            Err(WorkerProfileError::NotEnabled(Codex))
        ));
    }

    #[test]
    fn keys_prefix_refuses_what_is_not_a_chord() {
        for bad in ["\"\"", "\"C-\"", "\"ctrl-b\"", "\"ab\"", "\"C-bb\""] {
            assert_refused_naming(
                &format!("[keys]\nprefix = {bad}\n"),
                "prefix",
                bad.trim_matches('"'),
                &["C-"],
            );
        }
        for ok in ["C-b", "C-]", "`", " ", "x"] {
            assert_eq!(
                parse(&format!("[keys]\nprefix = \"{ok}\"\n")).keys.prefix,
                ok
            );
        }
    }

    #[test]
    fn unknown_keys_and_free_text_settings_still_load() {
        let config = parse(
            "no_such_key = 1\n[no_such_table]\nx = 1\n[brigade]\nno_such = true\n\
             worker_model = \"whatever-model\"\nworker_effort = \"extreme\"\n\
             goinkyo_permission_mode = \"anything\"\nworker_model_codex = \"\"\n",
        );
        assert_eq!(config.brigade.worker_model, "whatever-model");
        assert_eq!(config.brigade.worker_effort, "extreme");
        assert_eq!(config.brigade.worker_model_codex, "");
    }

    // -- the Planner's settings ---------------------------------------------

    #[test]
    fn planner_defaults_to_auto_and_a_file_without_the_key_takes_it() {
        assert_eq!(PlannerSetting::default(), PlannerSetting::Auto);
        assert_eq!(BrigadeConfig::default().planner, PlannerSetting::Auto);
        assert_eq!(
            parse("[brigade]\nworkers = 2\n").brigade.planner,
            PlannerSetting::Auto
        );
    }

    #[test]
    fn planner_takes_both_values_case_and_space_insensitively_and_refuses_the_rest() {
        for (text, expected) in [
            ("auto", PlannerSetting::Auto),
            ("off", PlannerSetting::Off),
            (" OFF ", PlannerSetting::Off),
            ("Auto", PlannerSetting::Auto),
        ] {
            assert_eq!(
                parse(&format!("[brigade]\nplanner = \"{text}\"\n"))
                    .brigade
                    .planner,
                expected
            );
        }
        for bad in ["\"\"", "\"  \"", "\"on\"", "\"always\"", "\"automatic\""] {
            assert_refused_naming(
                &format!("[brigade]\nplanner = {bad}\n"),
                "planner",
                bad.trim_matches('"'),
                &["auto", "off"],
            );
        }
        assert_wrong_type("[brigade]\nplanner = true\n", "a string");
        assert_eq!(PlannerSetting::parse(""), None, "empty is not a value");
    }

    #[test]
    fn plan_reviewer_is_off_unless_the_config_says_crit_and_refuses_the_rest() {
        assert_eq!(
            BrigadeConfig::default().plan_reviewer,
            PlanReviewerSetting::None
        );
        assert_eq!(
            parse("[brigade]\nworkers = 2\n").brigade.plan_reviewer,
            PlanReviewerSetting::None
        );
        for text in ["crit", " CRIT ", "Crit"] {
            assert_eq!(
                parse(&format!("[brigade]\nplan_reviewer = \"{text}\"\n"))
                    .brigade
                    .plan_reviewer,
                PlanReviewerSetting::Crit
            );
        }
        for bad in ["\"\"", "\"none\"", "\"off\"", "\"crit2\"", "\"vim\""] {
            assert_refused_naming(
                &format!("[brigade]\nplan_reviewer = {bad}\n"),
                "plan_reviewer",
                bad.trim_matches('"'),
                &["crit"],
            );
        }
        assert_wrong_type("[brigade]\nplan_reviewer = true\n", "a string");
        assert_eq!(PlanReviewerSetting::parse(""), None, "empty is not a value");
    }

    #[test]
    fn the_planner_prompt_is_the_built_in_unless_written_and_empty_means_none() {
        let built_in = BrigadeConfig::default();
        let text = built_in.prompt_for(BrigadeRole::Planner).unwrap();
        assert!(
            text.contains("{brigade}"),
            "the placeholder is filled at launch"
        );
        assert_eq!(
            parse("[brigade]\nplanner_prompt = \"Be brief in {brigade}.\"\n")
                .brigade
                .prompt_for(BrigadeRole::Planner),
            Some("Be brief in {brigade}.")
        );
        assert_eq!(
            parse("[brigade]\nplanner_prompt = \"\"\n")
                .brigade
                .prompt_for(BrigadeRole::Planner),
            None,
            "an empty prompt leaves only banto's own paragraph"
        );
    }

    #[test]
    fn the_built_in_planner_prompt_carries_the_rules_for_what_a_plan_covers() {
        let built_in = BrigadeConfig::default();
        let text = built_in.prompt_for(BrigadeRole::Planner).unwrap();
        // Each rule is a sentence the Planner follows; none is a length target, and the
        // old 5,000-character one must not come back with them.
        for rule in [
            "It starts with a section for the operator that fits one screen",
            "The Plan covers the whole request.",
            "Cut something only for one of three reasons, and only after the operator agreed",
            "the brigade cannot do the work",
            "after a wait the brigade cannot shorten",
            "Work only the operator can do is a task too. Mark it in its heading, as in \"T10 (operator)\"",
            "write what is unknown, which task settles it, and what the Plan does for each result",
            "needs a stated end for the Plan's part of it",
            "the result is followed outside the Plan",
        ] {
            assert!(text.contains(rule), "{rule:?} not in {text}");
        }
        assert!(!text.contains("5,000"), "{text}");
        assert!(!text.contains("a second is opened"), "{text}");
    }

    #[test]
    fn the_planner_flags_have_built_ins_and_pass_the_operators_words_through_unchecked() {
        use AgentKind::ClaudeCode as Claude;
        let b = BrigadeConfig::default();
        assert_eq!(b.planner_model_for(Claude), Some("opus"));
        assert_eq!(b.planner_effort_for(Claude), Some("xhigh"));
        assert_eq!(b.planner_permission_mode(), Some("auto"));
        assert_eq!(b.planner_tools(), Some("Read,Grep,Glob"));

        let c = parse(
            "[brigade.claude]\nplanner_model = \"haiku\"\nplanner_effort = \"extreme\"\n\
             planner_permission_mode = \"made-up\"\nplanner_tools = \"Read\"\n",
        )
        .brigade;
        assert_eq!(c.planner_model_for(Claude), Some("haiku"));
        assert_eq!(c.planner_effort_for(Claude), Some("extreme"));
        assert_eq!(c.planner_permission_mode(), Some("made-up"));
        assert_eq!(c.planner_tools(), Some("Read"));

        let none = parse(
            "[brigade.claude]\nplanner_model = \"\"\nplanner_effort = \"\"\n\
             planner_permission_mode = \"\"\nplanner_tools = \"\"\n",
        )
        .brigade;
        assert_eq!(
            (
                none.planner_model_for(Claude),
                none.planner_effort_for(Claude),
                none.planner_permission_mode(),
                none.planner_tools()
            ),
            (None, None, None, None),
            "empty is the escape hatch: no flag"
        );
    }

    #[test]
    fn the_planner_settings_do_not_touch_the_goinkyos() {
        let c = parse("[brigade.claude]\nplanner_model = \"haiku\"\n").brigade;
        assert_eq!(c.goinkyo_model(), Some("opus"));
        let c = parse("[brigade.codex]\nplanner_model = \"terra\"\n").brigade;
        assert_eq!(
            c.goinkyo_model_for(AgentKind::Codex),
            Some(CODEX_BUILT_IN_MODEL)
        );
    }

    #[test]
    fn a_codex_planner_reads_its_own_keys_and_has_the_goinkyos_built_in() {
        use AgentKind::{ClaudeCode as Claude, Codex};
        let built_in = BrigadeConfig::default();
        assert_eq!(built_in.planner_model_for(Codex), Some("sol"));
        assert_eq!(built_in.planner_effort_for(Codex), Some("xhigh"));

        let both = parse(
            "[brigade.claude]\nplanner_model = \"haiku\"\nplanner_effort = \"low\"\n\
             [brigade.codex]\nplanner_model = \"terra\"\nplanner_effort = \"medium\"\n",
        )
        .brigade;
        assert_eq!(both.planner_model_for(Codex), Some("terra"));
        assert_eq!(both.planner_effort_for(Codex), Some("medium"));
        // Neither product reads the other's word.
        assert_eq!(both.planner_model_for(Claude), Some("haiku"));
        assert_eq!(both.planner_effort_for(Claude), Some("low"));

        // `""` is still "nothing specified": Codex's own default, not the built-in.
        let empty = parse("[brigade.codex]\nplanner_model = \"\"\nplanner_effort = \"\"\n").brigade;
        assert_eq!(empty.planner_model_for(Codex), None);
        assert_eq!(empty.planner_effort_for(Codex), None);
    }

    #[test]
    fn planner_agent_defaults_to_inherit_and_every_known_value_parses() {
        assert_eq!(
            BrigadeConfig::default().planner_agent,
            PlannerAgentSetting::Inherit
        );
        assert_eq!(
            parse("[brigade]\nworkers = 2\n").brigade.planner_agent,
            PlannerAgentSetting::Inherit
        );
        for (text, expected) in [
            ("inherit", PlannerAgentSetting::Inherit),
            ("claude", PlannerAgentSetting::Claude),
            ("codex", PlannerAgentSetting::Codex),
            ("agy", PlannerAgentSetting::Agy),
            (" CODEX ", PlannerAgentSetting::Codex),
            ("Claude", PlannerAgentSetting::Claude),
        ] {
            assert_eq!(
                parse(&format!("[brigade]\nplanner_agent = \"{text}\"\n"))
                    .brigade
                    .planner_agent,
                expected,
                "{text:?}"
            );
        }
    }

    #[test]
    fn planner_agent_refuses_a_value_that_is_not_one_of_its_four() {
        for bad in ["\"\"", "\"  \"", "\"codx\"", "\"gemini\"", "\"auto\""] {
            assert_refused_naming(
                &format!("[brigade]\nplanner_agent = {bad}\n"),
                "planner_agent",
                bad.trim_matches('"'),
                &["inherit", "claude", "codex", "agy"],
            );
        }
        assert_wrong_type("[brigade]\nplanner_agent = 5\n", "a string");
        assert_eq!(PlannerAgentSetting::parse(""), None, "empty is not a value");
    }

    #[test]
    fn planner_agent_inherit_follows_the_director_and_a_row_with_no_product_is_claude() {
        use AgentKind::{Agy, ClaudeCode as Claude, Codex};
        for (setting, director, expected) in [
            (PlannerAgentSetting::Inherit, Some(Claude), Claude),
            (PlannerAgentSetting::Inherit, Some(Codex), Codex),
            (PlannerAgentSetting::Inherit, None, Claude),
            (PlannerAgentSetting::Claude, Some(Codex), Claude),
            (PlannerAgentSetting::Codex, Some(Claude), Codex),
            (PlannerAgentSetting::Codex, None, Codex),
            (PlannerAgentSetting::Agy, Some(Claude), Agy),
            (PlannerAgentSetting::Agy, None, Agy),
        ] {
            for support in [AgySupport::none(), ALL_AGY] {
                assert_eq!(
                    resolve_planner_agent(setting, director, support),
                    expected,
                    "{setting:?} under {director:?}, {support:?}"
                );
            }
        }
    }

    #[test]
    fn the_agy_goinkyo_and_planner_models_are_built_in_empty_for_no_flag_and_never_checked() {
        let brigade = BrigadeConfig::default();
        for (role, model) in [
            (
                BrigadeRole::Goinkyo,
                brigade.goinkyo_model_for(AgentKind::Agy),
            ),
            (
                BrigadeRole::Planner,
                brigade.planner_model_for(AgentKind::Agy),
            ),
        ] {
            assert_eq!(model, Some("gemini-4-neon-high"), "{role:?}");
        }
        // The operator's word passes as written, a slug agy does not know included,
        // and an empty string is no `--model` at all.
        let set =
            parse("[brigade.agy]\ngoinkyo_model = \"not-a-slug\"\nplanner_model = \"\"\n").brigade;
        assert_eq!(set.goinkyo_model_for(AgentKind::Agy), Some("not-a-slug"));
        assert_eq!(set.planner_model_for(AgentKind::Agy), None);
        // Neither key reaches another product, and agy takes no effort for either.
        assert_eq!(
            set.goinkyo_model_for(AgentKind::ClaudeCode),
            brigade.goinkyo_model_for(AgentKind::ClaudeCode)
        );
        assert_eq!(
            set.planner_model_for(AgentKind::Codex),
            brigade.planner_model_for(AgentKind::Codex)
        );
        assert_eq!(set.goinkyo_effort_for(AgentKind::Agy), None);
        assert_eq!(set.planner_effort_for(AgentKind::Agy), None);
        // The Worker's keys are separate and keep their own built-ins.
        assert_eq!(
            set.worker_model_for(AgentKind::Agy),
            Some("gemini-helium-high")
        );
    }

    // -- product tables: [brigade.claude] and [brigade.codex] ----------------

    /// Every setting the two product tables hold, read through its accessor, as
    /// text: an empty string is "no flag".
    fn product_settings(brigade: &BrigadeConfig) -> Vec<String> {
        let own = |value: Option<&str>| value.unwrap_or_default().to_string();
        vec![
            own(brigade.worker_model_for(AgentKind::ClaudeCode)),
            own(brigade.worker_effort_for(AgentKind::ClaudeCode)),
            own(brigade.worker_permission_mode()),
            own(brigade.goinkyo_model()),
            own(brigade.goinkyo_effort()),
            own(brigade.goinkyo_permission_mode()),
            own(brigade.goinkyo_disallowed_tools()),
            own(brigade.worker_model_for(AgentKind::Codex)),
            own(brigade.worker_effort_for(AgentKind::Codex)),
        ]
    }

    /// The order of [`product_settings`]: claude worker model, effort and
    /// permission mode; claude goinkyo model, effort, permission mode and
    /// disallowed tools; codex worker model and effort.
    const LEGACY_ONLY: &str = "[brigade]\n\
        worker_model = \"l-wm\"\nworker_effort = \"l-we\"\nworker_permission_mode = \"l-wp\"\n\
        goinkyo_model = \"l-gm\"\ngoinkyo_effort = \"l-ge\"\ngoinkyo_permission_mode = \"l-gp\"\n\
        goinkyo_disallowed_tools = \"l-gd\"\n\
        worker_model_codex = \"l-cm\"\nworker_effort_codex = \"l-ce\"\n";

    const TABLES_ONLY: &str = "[brigade.claude]\n\
        worker_model = \"t-wm\"\nworker_effort = \"t-we\"\nworker_permission_mode = \"t-wp\"\n\
        goinkyo_model = \"t-gm\"\ngoinkyo_effort = \"t-ge\"\ngoinkyo_permission_mode = \"t-gp\"\n\
        goinkyo_disallowed_tools = \"t-gd\"\n\
        [brigade.codex]\nworker_model = \"t-cm\"\nworker_effort = \"t-ce\"\n";

    #[test]
    fn a_file_with_only_the_legacy_keys_reads_as_it_always_did() {
        let config = parse(LEGACY_ONLY);
        assert_eq!(
            product_settings(&config.brigade),
            [
                "l-wm", "l-we", "l-wp", "l-gm", "l-ge", "l-gp", "l-gd", "l-cm", "l-ce"
            ]
        );
        assert_eq!(config.brigade.claude, ClaudeBrigadeConfig::default());
        assert_eq!(config.brigade.codex, CodexBrigadeConfig::default());
    }

    #[test]
    fn a_file_with_only_the_product_tables_reads_them() {
        let config = parse(TABLES_ONLY);
        assert_eq!(
            product_settings(&config.brigade),
            [
                "t-wm", "t-we", "t-wp", "t-gm", "t-ge", "t-gp", "t-gd", "t-cm", "t-ce"
            ]
        );
    }

    #[test]
    fn a_file_with_neither_keeps_every_built_in() {
        let built_in = [
            "sonnet",
            "high",
            "auto",
            "opus",
            "xhigh",
            "auto",
            "Edit,Write,NotebookEdit",
            "terra",
            "high",
        ];
        assert_eq!(product_settings(&BrigadeConfig::default()), built_in);
        assert_eq!(
            product_settings(&parse("[brigade]\nworkers = 2\n").brigade),
            built_in
        );
    }

    #[test]
    fn the_table_wins_over_the_legacy_key_one_setting_at_a_time() {
        // All nine in both places: every setting is the table's.
        let both = parse(&format!("{LEGACY_ONLY}{TABLES_ONLY}"));
        assert_eq!(
            product_settings(&both.brigade),
            [
                "t-wm", "t-we", "t-wp", "t-gm", "t-ge", "t-gp", "t-gd", "t-cm", "t-ce"
            ]
        );
        // Only some in the table: the rest still come from their legacy key, then
        // from the built-in, so a half-migrated file means what it says.
        let mixed = parse(
            "[brigade]\nworker_model = \"l-wm\"\nworker_effort = \"l-we\"\n\
             worker_model_codex = \"l-cm\"\n\
             [brigade.claude]\nworker_model = \"t-wm\"\n",
        );
        assert_eq!(
            product_settings(&mixed.brigade),
            [
                "t-wm",
                "l-we",
                "auto",
                "opus",
                "xhigh",
                "auto",
                "Edit,Write,NotebookEdit",
                "l-cm",
                "high"
            ]
        );
    }

    #[test]
    fn a_table_value_set_to_empty_is_the_escape_hatch_whatever_the_legacy_key_says() {
        let config = parse(
            "[brigade]\nworker_model = \"l-wm\"\nworker_model_codex = \"l-cm\"\n\
             goinkyo_disallowed_tools = \"l-gd\"\n\
             [brigade.claude]\nworker_model = \"\"\ngoinkyo_disallowed_tools = \"\"\n\
             [brigade.codex]\nworker_model = \"  \"\n",
        );
        assert_eq!(config.brigade.worker_model_for(AgentKind::ClaudeCode), None);
        assert_eq!(config.brigade.worker_model_for(AgentKind::Codex), None);
        assert_eq!(config.brigade.goinkyo_disallowed_tools(), None);
        // And an empty legacy key under a table that sets a value changes nothing.
        let table_over_empty =
            parse("[brigade]\nworker_model = \"\"\n[brigade.claude]\nworker_model = \"t-wm\"\n");
        assert_eq!(
            table_over_empty
                .brigade
                .worker_model_for(AgentKind::ClaudeCode),
            Some("t-wm")
        );
    }

    #[test]
    fn a_product_table_banto_does_not_know_is_ignored_like_any_unknown_key() {
        let config = parse(
            "[brigade]\nworker_model = \"l-wm\"\n\
             [brigade.antigravity]\nworker_model = \"x\"\nanything = 5\n\
             [brigade.claude]\nno_such_key = true\n\
             [brigade.codex]\nno_such_key = \"nothing reads this\"\n",
        );
        assert_eq!(
            config.brigade.worker_model_for(AgentKind::ClaudeCode),
            Some("l-wm")
        );
        // A key a known table does not have is ignored too.
        assert_eq!(config.brigade.codex, CodexBrigadeConfig::default());
        assert_eq!(config.brigade.claude, ClaudeBrigadeConfig::default());
    }

    #[test]
    fn a_codex_goinkyo_has_its_own_model_and_effort_and_its_own_built_in() {
        use AgentKind::{ClaudeCode, Codex};
        let built_in = BrigadeConfig::default();
        assert_eq!(built_in.goinkyo_model_for(Codex), Some("sol"));
        assert_eq!(built_in.goinkyo_effort_for(Codex), Some("xhigh"));
        // The Claude Goinkyo's built-ins are what they were.
        assert_eq!(built_in.goinkyo_model_for(ClaudeCode), Some("opus"));
        assert_eq!(built_in.goinkyo_effort_for(ClaudeCode), Some("xhigh"));

        let config = parse(
            "[brigade.codex]\ngoinkyo_model = \" terra \"\ngoinkyo_effort = \"xhigh\"\n\
             [brigade.claude]\ngoinkyo_model = \"fable\"\ngoinkyo_effort = \"max\"\n",
        );
        let brigade = &config.brigade;
        assert_eq!(brigade.goinkyo_model_for(Codex), Some("terra"));
        assert_eq!(brigade.goinkyo_effort_for(Codex), Some("xhigh"));
        // Each product reads its own table and never the other's.
        assert_eq!(brigade.goinkyo_model_for(ClaudeCode), Some("fable"));
        assert_eq!(brigade.goinkyo_effort_for(ClaudeCode), Some("max"));
        assert_eq!(brigade.goinkyo_model(), Some("fable"));
        assert_eq!(brigade.goinkyo_effort(), Some("max"));
        // A Codex Worker's keys are its own: still the built-in.
        assert_eq!(
            brigade.worker_model_for(Codex),
            BrigadeConfig::default().worker_model_for(Codex)
        );
    }

    #[test]
    fn a_codex_goinkyo_key_has_no_legacy_spelling_and_the_flat_goinkyo_keys_stay_claudes() {
        use AgentKind::{ClaudeCode, Codex};
        let config = parse(
            "[brigade]\ngoinkyo_model = \"l-gm\"\ngoinkyo_effort = \"low\"\n\
             goinkyo_model_codex = \"nope\"\ngoinkyo_effort_codex = \"nope\"\n",
        );
        let brigade = &config.brigade;
        assert_eq!(brigade.goinkyo_model_for(ClaudeCode), Some("l-gm"));
        assert_eq!(brigade.goinkyo_effort_for(ClaudeCode), Some("low"));
        // No legacy spelling reaches Codex's: the built-in stands.
        assert_eq!(brigade.goinkyo_model_for(Codex), Some("sol"));
        assert_eq!(brigade.goinkyo_effort_for(Codex), Some("xhigh"));
        assert!(brigade.codex.goinkyo_model.is_none() && brigade.codex.goinkyo_effort.is_none());
    }

    #[test]
    fn the_codex_built_in_is_bantos_own_only_where_the_operator_wrote_nothing() {
        use BrigadeRole::{Director, Goinkyo, Planner, Worker};
        let built_in = BrigadeConfig::default();
        assert_eq!(built_in.built_in_codex_model(Worker), Some("terra"));
        assert_eq!(built_in.built_in_codex_model(Goinkyo), Some("sol"));
        assert_eq!(built_in.built_in_codex_model(Planner), Some("sol"));
        assert_eq!(built_in.built_in_codex_model(Director), None);

        // A key the operator wrote is theirs, whatever its value, an empty
        // string and the built-in's own spelling included.
        let written = parse(
            "[brigade.codex]\nworker_model = \"terra\"\ngoinkyo_model = \"sol\"\n\
             planner_model = \"\"\n",
        )
        .brigade;
        for role in [Worker, Goinkyo, Planner] {
            assert_eq!(written.built_in_codex_model(role), None, "{role:?}");
        }
        // Each role on its own.
        let partly = parse("[brigade.codex]\ngoinkyo_model = \"luna\"\n").brigade;
        assert_eq!(partly.built_in_codex_model(Goinkyo), None);
        assert_eq!(partly.built_in_codex_model(Planner), Some("sol"));
        assert_eq!(partly.built_in_codex_model(Worker), Some("terra"));
    }

    #[test]
    fn a_legacy_codex_worker_model_the_operator_wrote_is_not_the_built_in() {
        // The flat key's value is `terra` either way; only the keys the file
        // wrote (`legacy_keys`, filled by the loader) say that this one was written.
        let mut brigade = BrigadeConfig::default();
        brigade.legacy_keys.push("worker_model_codex");
        assert_eq!(brigade.built_in_codex_model(BrigadeRole::Worker), None);
    }

    #[test]
    fn an_empty_codex_goinkyo_value_passes_nothing_and_is_not_validated() {
        use AgentKind::Codex;
        let empty = parse("[brigade.codex]\ngoinkyo_model = \"\"\ngoinkyo_effort = \"  \"\n");
        assert_eq!(empty.brigade.goinkyo_model_for(Codex), None);
        assert_eq!(empty.brigade.goinkyo_effort_for(Codex), None);
        let odd = parse(
            "[brigade.codex]\ngoinkyo_model = \"gpt-nonsense\"\ngoinkyo_effort = \"extreme\"\n",
        );
        assert_eq!(odd.brigade.goinkyo_model_for(Codex), Some("gpt-nonsense"));
        assert_eq!(odd.brigade.goinkyo_effort_for(Codex), Some("extreme"));
        assert_wrong_type("[brigade.codex]\ngoinkyo_model = 5\n", "a string");
        assert_wrong_type("[brigade.codex]\ngoinkyo_effort = true\n", "a string");
    }

    // --- a [brigade] key written below a [brigade.*] header ---------------------

    /// `text` is refused for `key` being misplaced under `[brigade.<table>]`, at
    /// `line`, with the offending line echoed as `toml` does for a wrong type.
    fn assert_misplaced(text: &str, line: usize, key: &str, table: &str) -> String {
        let message = refusal(text).unwrap_or_else(|| panic!("{text:?} loaded"));
        assert!(
            message.starts_with(&format!("TOML parse error at line {line}, column ")),
            "{message}"
        );
        assert!(
            message.contains(&format!("`{key}` "))
                && message.contains(&format!("[brigade.{table}]")),
            "{message}"
        );
        message
    }

    #[test]
    fn a_plain_brigade_key_under_a_product_table_is_refused_where_it_is() {
        // Not refused as a typo and not read at all, before this: the key
        // belongs to the table above it.
        let message = assert_misplaced(
            "[brigade.claude]\nworker_model = \"x\"\nrelay = \"typo\"\n",
            3,
            "relay",
            "claude",
        );
        assert!(
            message.contains(
                "`relay` is a [brigade] key, but it is written under [brigade.claude]; \
                 move it above the first [brigade.*] table"
            ),
            "{message}"
        );
        // The offending line is shown, which is what makes the line number useful.
        assert!(message.contains("relay = \"typo\""), "{message}");
        assert_misplaced(
            "[brigade.codex]\nworker_effort = \"low\"\nworkers = 5\n",
            3,
            "workers",
            "codex",
        );
        // Every plain key, under either table, however good its value is.
        for table in ["claude", "codex"] {
            for key in PLAIN_BRIGADE_KEYS {
                let text = format!("[brigade.{table}]\n{key} = 1\n");
                assert_misplaced(&text, 2, key, table);
            }
        }
    }

    #[test]
    fn a_legacy_flat_key_the_table_does_not_have_is_refused_where_it_is() {
        let message = assert_misplaced(
            "[brigade.claude]\nworker_model = \"x\"\nworker_model_codex = \"terra\"\n",
            3,
            "worker_model_codex",
            "codex",
        );
        assert!(
            message.contains(
                "`worker_model_codex` is a legacy [brigade] key for `worker_model` under \
                 [brigade.codex], but it is written under [brigade.claude]"
            ),
            "{message}"
        );
        // The same key in its own table: the name has changed there.
        let message = assert_misplaced(
            "[brigade.codex]\nworker_effort_codex = \"low\"\n",
            2,
            "worker_effort_codex",
            "codex",
        );
        assert!(
            message.contains("is the old [brigade] spelling of `worker_effort`"),
            "{message}"
        );
        // A Claude-only legacy name under the Codex table.
        assert_misplaced(
            "[brigade.codex]\ngoinkyo_permission_mode = \"auto\"\n",
            2,
            "goinkyo_permission_mode",
            "claude",
        );
        assert_misplaced(
            "[brigade.codex]\ngoinkyo_disallowed_tools = \"\"\n",
            2,
            "goinkyo_disallowed_tools",
            "claude",
        );
        assert_misplaced(
            "[brigade.claude]\nworker_effort_codex = \"low\"\n",
            2,
            "worker_effort_codex",
            "codex",
        );
    }

    #[test]
    fn a_key_that_is_the_tables_own_or_that_nothing_knows_still_loads() {
        // Each table's own keys, including the ones the other table has too, and
        // the shared name (`worker_model`) that is a legacy flat key as well.
        for key in CLAUDE_TABLE_KEYS {
            assert_eq!(misplaced_key("claude", &CLAUDE_TABLE_KEYS, key), None);
        }
        for key in CODEX_TABLE_KEYS {
            assert_eq!(misplaced_key("codex", &CODEX_TABLE_KEYS, key), None);
        }
        // Unknown keys stay ignored, a typo of a plain key among them.
        let config = parse(
            "[brigade.claude]\nrelay_ = \"x\"\nsome_future_key = 1\n\
             [brigade.codex]\nWorkers = 5\nnothing = true\n",
        );
        assert_eq!(config.brigade.claude, ClaudeBrigadeConfig::default());
        assert_eq!(config.brigade.codex, CodexBrigadeConfig::default());
        // And the plain keys above the first table are read, as they always were.
        let config = parse(
            "[brigade]\nworkers = 5\nrelay = \"manual\"\n[brigade.claude]\nworker_model = \"x\"\n",
        );
        assert_eq!(config.brigade.workers, 5);
        assert_eq!(config.brigade.relay, RelayMode::Manual);
    }

    #[test]
    fn worker_profiles_reject_invalid_names_agents_and_keys() {
        for name in ["", "bad.name", "a b", "é", "abcdefghijklmnopqrstuvwxy"] {
            let text = format!("[brigade.worker_profiles.\"{name}\"]\nagent = \"claude\"\n");
            assert!(toml::from_str::<Config>(&text).is_err(), "{name:?}");
            assert!(!valid_worker_profile_name(name));
        }
        for text in [
            "[brigade.worker_profiles.good]\nmodel = \"opus\"\n",
            "[brigade.worker_profiles.good]\nagent = \"typo\"\n",
            "[brigade.worker_profiles.good]\nagent = \"claude\"\nunknown = 1\n",
            "[brigade]\nmax_workers = -1\n",
        ] {
            assert!(toml::from_str::<Config>(text).is_err(), "{text}");
        }
        assert!(valid_worker_profile_name("a_Z-01234567890123456789"));
        assert_eq!(parse("[brigade]\nmax_workers = 0\n").brigade.max_workers, 0);
    }

    #[test]
    fn worker_profile_resolution_obeys_defaults_overrides_and_refusals() {
        let cfg = parse("[brigade]\nworker_agent = \"select\"\n[brigade.worker_profiles.senior-coder]\nagent = \"codex\"\nmodel = \"\"\neffort = \" bespoke \"\n").brigade;
        let enabled = BTreeSet::from([AgentKind::ClaudeCode, AgentKind::Codex]);
        let default = cfg
            .resolve_worker(None, AgentKind::ClaudeCode, None, &enabled)
            .unwrap();
        assert_eq!(default.agent, AgentKind::ClaudeCode);
        assert_eq!(
            default.model.as_deref(),
            cfg.worker_model_for(AgentKind::ClaudeCode)
        );
        let named = cfg
            .resolve_worker(Some("senior-coder"), AgentKind::ClaudeCode, None, &enabled)
            .unwrap();
        assert_eq!(named.agent, AgentKind::Codex);
        assert_eq!(named.model.as_deref(), Some(""));
        assert_eq!(named.effort.as_deref(), Some(" bespoke "));
        assert_eq!(named.profile.as_deref(), Some("senior-coder"));
        let fallback = parse("[brigade.worker_profiles.codex]\nagent = \"codex\"\n").brigade;
        let named = fallback
            .resolve_worker(Some("codex"), AgentKind::ClaudeCode, None, &enabled)
            .unwrap();
        assert_eq!(
            named.model.as_deref(),
            fallback.worker_model_for(AgentKind::Codex)
        );
        assert_eq!(
            named.effort.as_deref(),
            fallback.worker_effort_for(AgentKind::Codex)
        );
        assert!(matches!(
            cfg.resolve_worker(Some("bad name"), AgentKind::ClaudeCode, None, &enabled),
            Err(WorkerProfileError::InvalidName(_))
        ));
        assert!(
            matches!(cfg.resolve_worker(Some("missing"), AgentKind::ClaudeCode, None, &enabled), Err(WorkerProfileError::UnknownProfile { available, .. }) if available == ["senior-coder"])
        );
        assert!(matches!(
            cfg.resolve_worker(
                Some("senior-coder"),
                AgentKind::ClaudeCode,
                None,
                &BTreeSet::from([AgentKind::ClaudeCode])
            ),
            Err(WorkerProfileError::NotEnabled(AgentKind::Codex))
        ));
        for (setting, expected) in [
            (WorkerAgentSetting::Inherit, AgentKind::Codex),
            (WorkerAgentSetting::Select, AgentKind::Codex),
            (WorkerAgentSetting::Claude, AgentKind::ClaudeCode),
            (WorkerAgentSetting::Codex, AgentKind::Codex),
        ] {
            let b = BrigadeConfig {
                worker_agent: setting,
                ..BrigadeConfig::default()
            };
            assert_eq!(
                b.resolve_worker(None, AgentKind::Codex, None, &enabled)
                    .unwrap()
                    .agent,
                expected
            );
        }
    }

    #[test]
    fn the_key_lists_name_every_field_their_struct_has() {
        // A field added to a struct breaks the destructuring below, which is the
        // place to add it to the list: a misplaced key not on the list is not
        // refused. The list is then held to the real field names by setting
        // every key of it and finding each one set.
        let ClaudeBrigadeConfig {
            worker_model,
            worker_effort,
            worker_permission_mode,
            goinkyo_model,
            goinkyo_effort,
            goinkyo_permission_mode,
            goinkyo_disallowed_tools,
            planner_model,
            planner_effort,
            planner_permission_mode,
            planner_tools,
        } = parse(&format!(
            "[brigade.claude]\n{}",
            CLAUDE_TABLE_KEYS
                .map(|key| format!("{key} = \"x\"\n"))
                .concat()
        ))
        .brigade
        .claude;
        for field in [
            worker_model,
            worker_effort,
            worker_permission_mode,
            goinkyo_model,
            goinkyo_effort,
            goinkyo_permission_mode,
            goinkyo_disallowed_tools,
            planner_model,
            planner_effort,
            planner_permission_mode,
            planner_tools,
        ] {
            assert_eq!(field.as_deref(), Some("x"));
        }
        let CodexBrigadeConfig {
            worker_model,
            worker_effort,
            goinkyo_model,
            goinkyo_effort,
            planner_model,
            planner_effort,
        } = parse(&format!(
            "[brigade.codex]\n{}",
            CODEX_TABLE_KEYS
                .map(|key| format!("{key} = \"x\"\n"))
                .concat()
        ))
        .brigade
        .codex;
        for field in [
            worker_model,
            worker_effort,
            goinkyo_model,
            goinkyo_effort,
            planner_model,
            planner_effort,
        ] {
            assert_eq!(field.as_deref(), Some("x"));
        }
        // The plain keys: one by one, each one set to something other than its
        // built-in changes the parsed config, so each is a real field.
        let built_in = BrigadeConfig::default();
        for (key, value) in [
            ("workers", "7"),
            ("max_workers", "17"),
            ("worker_profiles", "{ test = { agent = \"claude\" } }"),
            ("worker_agent", "\"codex\""),
            ("worker_autocompact", "\"auto\""),
            ("relay", "\"manual\""),
            ("request_attention", "false"),
            ("director_prompt", "\"d\""),
            ("goinkyo_consult", "\"off\""),
            ("worker_prompt", "\"w\""),
            ("goinkyo_prompt", "\"g\""),
            ("goinkyo_agent", "\"codex\""),
            ("planner", "\"off\""),
            ("planner_prompt", "\"p\""),
            ("planner_agent", "\"codex\""),
            ("plan_reviewer", "\"crit\""),
            ("message_log", "true"),
        ] {
            assert!(PLAIN_BRIGADE_KEYS.contains(&key), "{key}");
            let parsed = parse(&format!("[brigade]\n{key} = {value}\n")).brigade;
            assert_ne!(parsed, built_in, "{key} is not a field of BrigadeConfig");
        }
        let BrigadeConfig {
            workers: _,
            max_workers: _,
            worker_profiles: _,
            claude: _,
            codex: _,
            agy: _,
            worker_agent: _,
            worker_autocompact: _,
            relay: _,
            request_attention: _,
            director_prompt: _,
            goinkyo_consult: _,
            worker_prompt: _,
            goinkyo_prompt: _,
            goinkyo_agent: _,
            planner: _,
            planner_prompt: _,
            planner_agent: _,
            plan_reviewer: _,
            message_log: _,
            worker_model: _,
            worker_effort: _,
            worker_permission_mode: _,
            goinkyo_model: _,
            goinkyo_effort: _,
            goinkyo_permission_mode: _,
            goinkyo_disallowed_tools: _,
            worker_model_codex: _,
            worker_effort_codex: _,
            legacy_keys: _,
        } = built_in;
        // 30 fields: the 17 plain keys, the three tables, the 9 legacy keys and
        // `legacy_keys`.
        assert_eq!(
            PLAIN_BRIGADE_KEYS.len() + 3 + LEGACY_BRIGADE_KEYS.len() + 1,
            30
        );
    }

    #[test]
    fn a_value_of_the_wrong_type_is_refused_in_a_table_and_under_a_legacy_key_alike() {
        assert_wrong_type("[brigade.claude]\nworker_model = 5\n", "a string");
        assert_wrong_type("[brigade.codex]\nworker_effort = true\n", "a string");
        assert_wrong_type("[brigade]\nworker_model = 5\n", "a string");
        assert_wrong_type("[brigade]\nworker_effort_codex = [\"high\"]\n", "a string");
        // A legacy key beside a good table is still checked.
        assert_wrong_type(
            "[brigade]\ngoinkyo_model = 5\n[brigade.claude]\ngoinkyo_model = \"opus\"\n",
            "a string",
        );
        // And the table has to be a table.
        assert!(refusal("[brigade]\nclaude = \"opus\"\n").is_some());
    }

    #[test]
    fn values_that_go_to_an_agent_are_not_validated_in_a_table_either() {
        let config = parse(
            "[brigade.claude]\nworker_effort = \"extreme\"\nworker_permission_mode = \"anything\"\n\
             [brigade.codex]\nworker_model = \"gpt-nonsense\"\n",
        );
        assert_eq!(
            config.brigade.worker_effort_for(AgentKind::ClaudeCode),
            Some("extreme")
        );
        assert_eq!(config.brigade.worker_permission_mode(), Some("anything"));
        assert_eq!(
            config.brigade.worker_model_for(AgentKind::Codex),
            Some("gpt-nonsense")
        );
    }

    #[test]
    fn the_legacy_keys_are_found_by_name_in_the_order_the_notice_gives() {
        assert_eq!(
            legacy_brigade_keys_in([
                "worker_effort_codex",
                "relay",
                "claude",
                "goinkyo_model",
                "worker_model",
                "worker_model_codex_",
            ]),
            ["worker_model", "goinkyo_model", "worker_effort_codex"]
        );
        assert!(legacy_brigade_keys_in(["relay", "workers", "claude", "codex"]).is_empty());
    }

    #[test]
    fn the_legacy_key_notice_names_each_key_and_its_new_home() {
        let brigade = BrigadeConfig {
            legacy_keys: vec![
                "worker_model",
                "goinkyo_disallowed_tools",
                "worker_model_codex",
            ],
            ..BrigadeConfig::default()
        };
        assert_eq!(
            brigade.legacy_key_notice().as_deref(),
            Some(
                "config: legacy [brigade] keys (worker_model, goinkyo_disallowed_tools, \
                 worker_model_codex) moved to [brigade.claude]/[brigade.codex]; see README"
            )
        );
    }

    #[test]
    fn the_legacy_key_notice_stays_short_however_many_keys_the_file_has() {
        // The status line clips what it draws at the terminal's width: nine keys
        // said in full were ~690 characters, one key ~96.
        let all = BrigadeConfig {
            legacy_keys: LEGACY_BRIGADE_KEYS.iter().map(|key| key.legacy).collect(),
            ..BrigadeConfig::default()
        };
        let notice = all.legacy_key_notice().unwrap();
        assert_eq!(
            notice,
            "config: legacy [brigade] keys (worker_model, worker_effort, \
             worker_permission_mode and 6 more) moved to [brigade.claude]/[brigade.codex]; \
             see README"
        );
        assert!(notice.chars().count() < 150, "{}", notice.chars().count());
        let one = BrigadeConfig {
            legacy_keys: vec!["worker_model"],
            ..BrigadeConfig::default()
        };
        assert!(one.legacy_key_notice().unwrap().chars().count() < 110);
    }

    #[test]
    fn the_legacy_key_notice_says_a_legacy_key_is_ignored_when_its_table_sets_it() {
        let brigade = BrigadeConfig {
            legacy_keys: vec!["worker_effort", "worker_effort_codex"],
            claude: ClaudeBrigadeConfig {
                worker_effort: Some("low".to_string()),
                ..ClaudeBrigadeConfig::default()
            },
            ..BrigadeConfig::default()
        };
        assert_eq!(
            brigade.legacy_key_notice().as_deref(),
            Some(
                "config: legacy [brigade] keys (worker_effort, worker_effort_codex) moved to \
                 [brigade.claude]/[brigade.codex]; see README; 1 ignored (the table wins)"
            )
        );
    }

    #[test]
    fn there_is_no_legacy_key_notice_when_the_file_wrote_none() {
        assert_eq!(BrigadeConfig::default().legacy_key_notice(), None);
        // A product table alone is the new spelling, not a legacy one.
        assert_eq!(parse(TABLES_ONLY).brigade.legacy_key_notice(), None);
    }
}
