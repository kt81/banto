//! How an agent is started: the argv for each product ([`AgentLaunch`]), the
//! `-c` overrides that carry a brigade member's identity into a Codex session
//! ([`CodexBrigade`]), the binary an `[agent_binaries]` entry selects
//! ([`agent_binary`]), and the check that refuses to resume a session that is
//! already running somewhere ([`is_live`]) — AGENTS.md invariant 4.
//!
//! The emporium (`crate::embedded::emporium`) is the only caller. Liveness is
//! judged by PID, the way `banto_io::status` judges session activity, except for
//! agy, which holds no PID record: its conversation's presence lock says it.

use std::path::{Path, PathBuf};

use banto_core::config::AgentBinaries;
use banto_core::model::{AgentKind, BrigadeRole, SessionToOpen};
use banto_io::agy_home::AgyHome;
use banto_io::agy_presence::{PresenceProbe, read_presence};
use banto_io::codex_home::CodexHome;
use banto_io::codex_liveness::{self, ProcessStartTime};
use banto_io::status::{LiveSession, ProcessProbe, entry_is_alive};

/// Read-only inputs an open/resume decision needs beyond the session itself
/// — bundled once `open_session`'s own argument list hit clippy's
/// too-many-arguments limit, rather than letting it keep growing one field
/// at a time.
pub struct OpenContext<'a> {
    pub probe: &'a dyn ProcessProbe,
    /// The current `<claude_home>/sessions/*.json` snapshot (see
    /// `banto_io::status::read_live_sessions`). Claude sessions only —
    /// Codex liveness goes through `codex_home`/`start_time` instead (see
    /// [`is_live`]).
    pub live: &'a [LiveSession],
    /// `None` degrades a Codex session to "not live" — see [`is_live`].
    pub codex_home: Option<&'a CodexHome>,
    pub start_time: &'a dyn ProcessStartTime,
    /// `None` degrades an agy conversation to "not open" — see [`is_live`].
    pub agy_home: Option<&'a AgyHome>,
    /// How agy's presence file is read; the real file's probe in the shell, a
    /// stated answer in a test.
    pub presence: &'a dyn PresenceProbe,
}

/// Whether `session` is currently running somewhere — in a pane of this banto
/// or another, or in an agent started by hand. The emporium refuses to resume
/// one that is: a second `--resume` would fork its history (AGENTS.md
/// invariant 4).
///
/// `session.agent` picks the source: Claude Code checks `ctx.live` (any
/// entry naming `session.id` with a currently-alive pid, regardless of
/// busy/idle status — unlike `banto_io::status::classify`, which is about
/// which activity dot to show, this only answers "is this actually running
/// right now"); Codex checks `ctx.codex_home` via
/// `codex_liveness::is_thread_alive`, which degrades to `false` — not live
/// — whenever it can't be determined (see that function's doc for why
/// under-reporting is the safe direction here too); agy reads the lock agy
/// holds on the conversation's presence file ([`read_presence`]), and counts
/// only a positive reading.
///
/// For Claude, when `entry` carries a `proc_start` (Claude Code's own
/// record of its process's kernel start time), liveness is checked via
/// [`ProcessProbe::is_alive_matching`] instead of a bare
/// [`ProcessProbe::is_alive`] ([`entry_is_alive`], which the relay's own
/// readings share) — so a pid recycled by an unrelated process
/// since the live-state file was written is not mistaken for the original
/// session still running, which would otherwise block a resume forever with
/// no self-heal (see that method's doc comment).
///
/// This intentionally remains a fresh point query, rather than using the
/// list's batched liveness snapshot: opening/resuming is a user action and
/// the `proc_start` identity comparison is a correctness guard, not a
/// reload-path throughput question.
pub(crate) fn is_live(session: &SessionToOpen, ctx: &OpenContext) -> bool {
    match session.agent {
        AgentKind::ClaudeCode => ctx.live.iter().any(|entry| {
            entry.session_id.as_deref() == Some(session.id.as_str())
                && entry_is_alive(entry, ctx.probe)
        }),
        AgentKind::Codex => ctx.codex_home.is_some_and(|codex_home| {
            codex_liveness::is_thread_alive(codex_home, &session.id, ctx.start_time)
        }),
        // An agy holds a lock on the conversation's presence file while it has the
        // conversation open, and a read of it says so. Not every agy that has it
        // open holds one: a second agy takes none, so once the first has closed the
        // lock is free with the conversation still open (invariant 4's named limit).
        // A conversation whose lock could not be read at all (no home, an id that is
        // no file name, a platform that cannot read it) counts as not open, as
        // Codex's does: the refusal rests on a positive reading, not on a guess.
        AgentKind::Agy => ctx
            .agy_home
            .is_some_and(|home| read_presence(home, &session.id, ctx.presence).is_open()),
    }
}

/// Whether a launch continues a session that exists or starts one — and the
/// only place a model or a reasoning effort can ride on a launch.
///
/// A resume has no field for either, so no caller can pass one. The reason is
/// what each product does with them (read in Codex's source at tag
/// `rust-v0.168.0` and in Claude Code's docs for 2.1.323; not measured by
/// running either): a flag-less `codex resume` and a flag-less `claude
/// --resume` restore the model the session last used, including one the
/// operator changed inside it, while `-m` on a Codex resume overrides that and
/// rewrites the thread's record at once, and `-c model_reasoning_effort` alone
/// on one switches Codex to "override" mode and drops the thread's model. A
/// flag given on a resume is therefore not a harmless repeat: it overwrites a
/// choice the operator made after the session began.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SessionStart {
    /// Continue the session with this id, with nothing else decided here.
    Resume(String),
    /// Start a session. `None` leaves the choice to the product's own default.
    Create {
        model: Option<String>,
        effort: Option<String>,
    },
}

/// The flags only a Planner's launch carries. One value rather than four
/// fields, so a launch cannot carry half of them: a Planner without its
/// `--strict-mcp-config` would load every MCP server the operator has configured,
/// and one without its tool list would have all of Claude's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PlannerLaunch {
    /// `--system-prompt-file <file>`: replaces Claude's own system prompt with the
    /// file's text, which `[brigade] planner_prompt` and banto's own paragraph
    /// make. Rewritten by the shell on every launch, resume included.
    pub system_prompt_file: PathBuf,
    /// `--tools <list>`: the built-in tools the Planner has
    /// (`[brigade.claude] planner_tools`). `None` leaves Claude's full set, which
    /// is what an operator who sets it empty asked for.
    pub tools: Option<String>,
}

/// A pending agent invocation, turned into argv by [`Self::argv`]. This is the
/// single place in the workspace that knows which flags each agent product
/// takes and in what order.
///
/// One variant per [`AgentKind`], not one struct with optional fields
/// spanning every product: `append_system_prompt`/`mcp_config` are Claude
/// Code concepts with no Codex equivalent (Codex 0.145's own `--help` has
/// no `--append-system-prompt`; its MCP config goes through
/// `-c mcp_servers.…` instead — see [`CodexBrigade`] for how a Codex launch
/// carries the same brigade identity by a different mechanism). A struct
/// with both products' fields left `None` for whichever one doesn't apply
/// would rely on every caller remembering to leave them unset; an enum
/// makes a launch physically unable to carry the other product's fields,
/// whether or not a caller remembers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AgentLaunch {
    Claude {
        /// `--resume <id>`, or, for a new session, `--model <model>` and
        /// `--effort <level>` (`claude --help`: `low`/`medium`/`high`/
        /// `xhigh`/`max`) — see [`SessionStart`].
        start: SessionStart,
        /// `--permission-mode <mode>` (`claude --help`: `manual`/
        /// `acceptEdits`/`plan`/`auto`/`dontAsk`/`bypassPermissions`) —
        /// unlike a [`SessionStart::Create`]'s model and effort, set for a
        /// Goinkyo on a resume too, not just a fresh spawn: who may approve a
        /// tool call is a property of the role, not of whether this
        /// particular launch is fresh.
        permission_mode: Option<String>,
        /// `--disallowedTools <tools>` (`claude --help`: comma- or
        /// space-separated tool names to deny) —
        /// `BrigadeConfig::goinkyo_disallowed_tools`, same scope as
        /// `permission_mode` just above (Goinkyo, fresh spawn or resume
        /// alike — which tools exist to call is as much a role property as
        /// who approves them).
        disallowed_tools: Option<String>,
        /// `--autocompact <value>` (`claude --help`: `auto`, or a window of
        /// 100k–1M tokens) — `BrigadeConfig::worker_autocompact`, a Worker's
        /// alone (Codex's counterpart is [`Self::Codex`]'s own field). Like
        /// `permission_mode` it rides on a resume too: banto does not count on
        /// a resumed session remembering a launch flag.
        autocompact: Option<String>,
        append_system_prompt: Option<String>,
        /// What makes this launch a Planner's: its own system prompt in place of
        /// Claude's, its tool list, and the two flags that keep it to banto's MCP
        /// server and out of the browser. `None` for every other member.
        planner: Option<PlannerLaunch>,
        /// `--settings <file>`: passed to every Claude brigade member (Director,
        /// Worker, Goinkyo, Planner) when the relay is `auto`, `None` otherwise.
        /// It always holds the wake hooks; a Worker's also holds the hook that
        /// gates its tool calls while an interrupt is unread. Pushed right before
        /// `--mcp-config`, so that both follow every other flag.
        settings: Option<PathBuf>,
        /// banto's MCP server: see [`ClaudeMcp`].
        mcp_config: Option<ClaudeMcp>,
        /// The positional prompt of `claude [flags] -- "<prompt>"`: the first
        /// user message of a session being created, which starts its first turn
        /// with no key typed. Rendered only for a [`SessionStart::Create`], and
        /// last, past a `--` that follows every flag; a resume never carries
        /// one, whatever is set here.
        first_prompt: Option<String>,
    },
    /// Codex takes its working directory as `-C <dir>` in argv itself
    /// (measured against Codex 0.145: unlike Claude, which only ever gets a
    /// cwd via the spawner's own `current_dir`/`Command::current_dir`) — so
    /// `cwd` lives on the launch here, even though [`Self::Claude`]'s own
    /// rendering keeps ignoring it in favor of the spawner.
    Codex {
        /// `resume <id>`, or, for a new session, `-m <model>` and
        /// `-c model_reasoning_effort="<level>"` — see [`SessionStart`].
        start: SessionStart,
        cwd: PathBuf,
        /// `-c model_auto_compact_token_limit=<tokens>`, a Codex Worker's
        /// share of `BrigadeConfig::worker_autocompact`: the token count only
        /// ("auto" is Claude's word, and gives Codex no override at all). Rides
        /// on a resume as on a creation, unlike the effort override, because it
        /// names neither a model nor an effort, so it does not switch the
        /// thread's saved choices off. Cited from upstream `main` as read on
        /// 2026-11-16, with codex-cli 0.169.0 installed. The config doc has the
        /// rest, including the one resumed thread seen compacting under it.
        autocompact: Option<String>,
        /// banto's MCP server, added by `-c` overrides: see [`CodexMcp`].
        mcp: Option<CodexMcp>,
        /// The positional prompt of `codex [flags] "<prompt>"`, as
        /// [`Self::Claude`]'s `first_prompt`: rendered for a
        /// [`SessionStart::Create`] only.
        first_prompt: Option<String>,
    },
    /// agy in the folder the spawner sets as the process's directory: the
    /// conversation `conversation` names, or, with `None`, a new one.
    ///
    /// A new one is the bare binary. agy has no argument that takes the id of a
    /// conversation to be made, and one given an id it does not know starts an
    /// empty conversation under another id
    /// (`docs/requirements/agy-data-sources-observed-2026-12-08.md`), so
    /// `--conversation` is for a resume only. Nothing else rides along: no `-i`,
    /// so no prompt (agy makes no conversation until its first prompt, and the id
    /// is found afterwards, `banto_core::agy_bind`), and no model or effort,
    /// which a resume must not override.
    ///
    /// A Brigade's Director, and a standalone pane with the shared memory, add
    /// the one thing banto can give agy per launch: `--settings` with an allow
    /// rule for banto's MCP tools, and the environment the installed MCP
    /// registration and hook read ([`AgyDirector`], [`AgyStandalone`]). A
    /// Director has no `-i`, and nothing is typed into the pane: a
    /// prompt given at launch met a turn with no banto tool in it in the one
    /// resumed conversation and the one new one that tried it, and a prompt typed
    /// after the server had connected did not
    /// (`docs/requirements/agy-data-sources-observed-2026-12-08.md`, "MCP servers
    /// and when a first turn can use them"). That is one run each, and whether `-i` or the typing made
    /// the difference for a resume was not separated from the conversation and a
    /// retry after a 503, so this is the cautious choice and not a measured need.
    Agy {
        conversation: Option<String>,
        /// banto's side of the launch, filled by the shell once it has the
        /// executable's path: see [`AgyMcp`].
        mcp: Option<AgyMcp>,
    },
}

/// What of the shared memory a Claude launch may use without a prompt. The server
/// enforces the same thing from the member's live role; this only keeps a pane
/// from stopping at an approval.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MemoryAccess {
    /// A standalone pane's, and a Director's.
    ReadWrite,
    /// Every other member's.
    ReadOnly,
}

impl MemoryAccess {
    pub(crate) fn of(role: BrigadeRole) -> Self {
        match role {
            BrigadeRole::Director => Self::ReadWrite,
            BrigadeRole::Worker | BrigadeRole::Goinkyo | BrigadeRole::Planner => Self::ReadOnly,
        }
    }

    /// `--allowedTools`' value. The wildcard is one of the three spellings Claude
    /// Code 2.1.355 was measured to allow an MCP server's tools by
    /// (`docs/notes/memory-mcp-spike-2026-12-22.md`).
    fn allowed_tools(self) -> &'static str {
        match self {
            Self::ReadWrite => "mcp__banto__memory_*",
            Self::ReadOnly => {
                "mcp__banto__memory_list,mcp__banto__memory_search,mcp__banto__memory_read"
            }
        }
    }
}

/// banto's MCP server as a Claude launch is pointed at it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ClaudeMcp {
    /// `--mcp-config`'s file.
    pub(crate) config: PathBuf,
    /// A brigade member's, as opposed to a pane outside any brigade, whose server
    /// has the shared memory alone.
    pub(crate) member: bool,
    /// `None` where the directory has no shared memory.
    pub(crate) memory: Option<MemoryAccess>,
}

/// banto's MCP server as a Codex launch is pointed at it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CodexMcp {
    Member(CodexBrigade),
    Standalone(CodexStandalone),
}

/// The shared memory of a Codex pane outside any brigade: banto's server and
/// nothing of a member's. No `SessionStart` hook, which carries a briefing this
/// pane has none of and would need trusting, and no `required=true`, so that a
/// server that fails leaves the operator a session all the same.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CodexStandalone {
    pub(crate) exe: PathBuf,
    /// The server's arguments ([`standalone_mcp_args`]).
    pub(crate) args: Vec<String>,
}

impl CodexStandalone {
    fn overrides(&self) -> Vec<String> {
        vec![
            mcp_server_command_override(&forward_slash_path(&self.exe)),
            mcp_args_override(&self.args),
            MCP_SERVER_APPROVAL_OVERRIDE.to_string(),
        ]
    }
}

/// The arguments of the server of a pane outside any brigade, from the
/// directories its parent resolved (`startup::Resolved::standalone_args`).
pub(crate) fn standalone_mcp_args(parent: Vec<String>, project_id: &str) -> Vec<String> {
    let mut args = parent;
    args.extend(["_mcp", "--project-id", project_id].map(str::to_string));
    args
}

/// banto's side of an agy launch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AgyMcp {
    Member(AgyDirector),
    Standalone(AgyStandalone),
}

/// The shared memory of an agy pane outside any brigade: the rule that lets
/// banto's tools run, and the variables the registration that `banto agy
/// install` made reads. None of a member's, so the installed hook does nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AgyStandalone {
    env: Vec<(String, String)>,
}

impl AgyStandalone {
    /// `server` is the value of `BANTO_AGY_MCP`
    /// ([`banto_core::agy_hook::AgyShell::variable_value`]) and `parent` the
    /// directories (`startup::Resolved::standalone_env`).
    pub(crate) fn new(server: String, project_id: &str, parent: Vec<(String, String)>) -> Self {
        let mut env = parent;
        env.push((banto_core::agy_hook::ENV_AGY_MCP.to_string(), server));
        env.push((
            crate::mcp::ENV_MEMORY_PROJECT_ID.to_string(),
            project_id.to_string(),
        ));
        Self { env }
    }
}

/// What tells a process which brigade member it is and what to serve. A banto
/// started from inside an agy pane inherits them, and would hand them on to the
/// agy it starts.
const AGY_IDENTITY_VARIABLES: [&str; 8] = [
    banto_core::agy_hook::ENV_AGY_HOOK,
    banto_core::agy_hook::ENV_AGY_CONVERSATION,
    banto_core::agy_hook::ENV_AGY_LAUNCHED_AT_MS,
    "BANTO_BRIGADE",
    "BANTO_MEMBER",
    "BANTO_ROLE",
    crate::mcp::ENV_MEMORY_PROJECT_ID,
    crate::mcp::ENV_MEMORY_ENABLED,
];

/// What else a standalone pane's server would read in place of its own.
const PARENT_VARIABLES: [&str; 5] = [
    crate::startup::ENV_PARENT_CONFIG,
    crate::startup::ENV_PARENT_DB,
    crate::startup::ENV_PARENT_CLAUDE_HOME,
    crate::startup::ENV_PARENT_CODEX_HOME,
    crate::startup::ENV_PARENT_GEMINI_HOME,
];

/// What an agy Brigade member is started with beyond a solo agy: the pane
/// variables of [`banto_core::agy_hook::pane_env`]. Whether they can be made at
/// all (an executable path that cannot be carried, a conversation with no usable
/// id) is decided where they are built, so a value of this type is always whole.
/// Every member of a Brigade is one of these, whatever its role (the name is the
/// first role that had it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AgyDirector {
    pub(crate) env: Vec<(String, String)>,
    /// `Some` only for a creation of a member that is not a Director.
    pub(crate) start: Option<AgyMemberStart>,
    /// Whether `--settings` carries the write deny of
    /// [`banto_core::agy_hook::read_only_settings`]: the Goinkyo and the Planner,
    /// on a creation and on every resume, since agy keeps `--settings` for the
    /// run only and a resume that left it out would be a Goinkyo that can write.
    pub(crate) read_only: bool,
}

/// What a freshly created agy Worker, Goinkyo or Planner is started with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AgyMemberStart {
    /// Its role's one line, [`agy_first_prompt`].
    pub(crate) first_prompt: &'static str,
    pub(crate) model: Option<String>,
    pub(crate) effort: Option<String>,
    pub(crate) mode: Option<String>,
}

pub(crate) const AGY_WORKER_FIRST_PROMPT: &str = "Check your banto briefing and wait for work.";

/// An agy Goinkyo's first line. agy runs no turn without a prompt, and the
/// briefing arrives with that turn (`PreInvocation`), so the line only has to
/// start it and point at the file the request is in. ASCII and quote-free like
/// every first prompt here: it is one argument on a command line, and a cmd shell
/// treats a quote in it as its own.
pub(crate) const AGY_GOINKYO_FIRST_PROMPT: &str =
    "Read the request file named in your banto briefing, then answer it.";

/// [`AGY_GOINKYO_FIRST_PROMPT`] for the Planner.
pub(crate) const AGY_PLANNER_FIRST_PROMPT: &str =
    "Read the request file named in your banto briefing, then start planning.";

/// The `--mode` an agy Goinkyo and Planner are created with. A constant and not a
/// key: the write deny, not the mode, is what holds them read-only, and `--mode
/// plan` was measured to stop at an approval screen instead of refusing.
pub(crate) const AGY_ADVISER_MODE: &str = "auto";

/// The first line an agy member of `role` is created with, or `None` for a
/// Director, which is always resumed on a conversation and given no prompt.
pub(crate) fn agy_first_prompt(role: BrigadeRole) -> Option<&'static str> {
    match role {
        BrigadeRole::Director => None,
        BrigadeRole::Worker => Some(AGY_WORKER_FIRST_PROMPT),
        BrigadeRole::Goinkyo => Some(AGY_GOINKYO_FIRST_PROMPT),
        BrigadeRole::Planner => Some(AGY_PLANNER_FIRST_PROMPT),
    }
}

/// The two variables that make agy report its state in the output stream
/// (`docs/requirements/agy-data-sources-observed-2026-12-08.md`, "What a pane
/// reports"), which is where the tile's word comes from.
const AGY_OSC_ENV: [(&str, &str); 2] = [
    ("AGY_CLI_OSC7501", "on"),
    ("AGY_CLI_OSC7501_MESSAGES", "brief"),
];

/// Brigade identity for a Codex launch, carried entirely as `-c` overrides
/// instead of `~/.codex/config.toml` — measured 2026-07-28
/// (`docs/notes/codex-briefing-spike.md`): a `-c`-registered MCP server
/// can't persist trust, and its tool-approval bypass degrades silently
/// (not an error) the moment a launch omits it, so both are supplied fresh
/// on every launch rather than written once to disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CodexBrigade {
    /// banto's own executable, re-invoked both as the `SessionStart` hook's
    /// command and as banto's own MCP server — see
    /// [`session_start_hook_override`]'s doc for why this is the *only*
    /// field of this struct the hook override may ever depend on.
    pub(crate) exe: PathBuf,
    pub(crate) brigade_id: i64,
    pub(crate) token: String,
    pub(crate) role: BrigadeRole,
    /// This member's own session id, once discovered — `None` for a
    /// freshly-spawned Worker still awaiting one (mirrors
    /// `embedded::emporium::write_mcp_config`'s `--session` fallback).
    pub(crate) session: Option<String>,
    /// What the server takes ahead of the member's identity: what the parent
    /// banto resolved (`startup::Resolved::child_args`), so that it reads the
    /// same config, database and homes rather than finding its own, and
    /// `--project-id` where the member's directory has a shared memory.
    pub(crate) child_args: Vec<String>,
}

/// Resolve the binary to invoke for `agent`: the operator's own
/// `[agent_binaries]` override from config.toml, or the product's own bare
/// name (found via `$PATH`) when unset.
pub(crate) fn agent_binary(agent: AgentKind, binaries: &AgentBinaries) -> String {
    let (override_path, default_name) = match agent {
        AgentKind::ClaudeCode => (&binaries.claude, "claude"),
        AgentKind::Codex => (&binaries.codex, "codex"),
        AgentKind::Agy => (&binaries.agy, "agy"),
    };
    match override_path {
        Some(path) => path.to_string_lossy().into_owned(),
        None => default_name.to_string(),
    }
}

/// Escapes `\` and `"` for embedding in the body of a TOML basic string —
/// the content between the quotes, not the quotes themselves, which every
/// call site below still writes explicitly. Order matters — backslashes
/// first, then quotes — or a backslash this function just inserted to
/// escape a `"` would itself get escaped a second time by a later pass.
///
/// [`forward_slash_path`] already eliminates backslashes from the one value
/// here that would otherwise be full of them (a Windows path), so both
/// passes below are defense against a byte class none of banto's own
/// current inputs (a forward-slash path, an `_mcp` argument) are known to
/// contain, not a load-bearing part of any of them. Letting a stray `\` or
/// `"` through unescaped would silently corrupt the outer TOML
/// `command="..."`/`args=[...]` value it sits inside rather than error, so
/// it stays in as cheap insurance.
fn toml_basic_string(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Normalizes a path to forward slashes for embedding in a `-c` override.
/// Codex's own `-c` value parser accepts both separators on Windows
/// (measured 2026-07-28, docs/notes/codex-briefing-spike.md) — forward
/// slashes are used unconditionally rather than backslashes-plus-escaping
/// because the double-escaping trap is easy to get wrong by hand (measured
/// the same day: a one-off manual test slipped to *four* backslashes and
/// happened to still work only because Windows itself tolerates the extra
/// pair — a mistake structurally impossible once there's nothing left to
/// double-escape).
pub(crate) fn forward_slash_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Whether `exe` (already forward-slash-normalized) can be embedded bare as
/// the hook command's first token. Codex splits `command` on whitespace
/// itself before spawning it, and a space anywhere in that first token
/// breaks the split — quoting was tried as the fix (worker-3, measured
/// 2026-07-29, `docs/notes/codex-briefing-spike.md`) and made the hook fail
/// *unconditionally*, quoted or not, space or no space: there is no working
/// quoting scheme for token 0. Every caller of
/// [`session_start_hook_override`] must check this first and, when it
/// returns `false`, skip the hook `-c` entirely — emitting a command that
/// can never fire trades a working briefing for a bare "SessionStart
/// Failed" in the pane and nothing more useful than that.
pub(crate) fn hook_command_is_launchable(exe: &str) -> bool {
    !exe.contains(' ')
}

/// The `-c hooks.SessionStart=...` override that makes banto's own
/// briefing hook fire. Depends on nothing but `exe` — no brigade id, member
/// token, role, or session id — because Codex keys hook trust off a hash of
/// this exact command string (measured 2026-07-28): one differing byte
/// between two members, or between two launches of the same member, drops
/// that member back to untrusted, and an untrusted hook is skipped with no
/// warning at all — not an error, not a log line. `matcher`/`timeout`
/// are spelled out explicitly rather than left to Codex's own defaults for
/// the same reason: a future default change would shift the hash under us
/// with no visible cause either. The field is `timeout`, not `timeout_sec`:
/// measured on Codex 0.175.0, a `-c` override naming `timeout_sec` is refused as
/// an unknown configuration field and `codex` exits 1 before it draws anything.
///
/// `exe` is embedded bare, with no quoting at all, unlike an earlier
/// version of this function that wrapped it in literal `"` characters to
/// protect a path containing a space: that was measured (worker-3,
/// 2026-07-29) to break the hook regardless of the space, quoted or not —
/// there is no working fix here, only [`hook_command_is_launchable`]
/// deciding up front whether to call this function at all. `_hook` is a
/// fixed literal with no spaces, so it was never the problem.
///
/// `pub(crate)` specifically so [`crate::codex_trust`] can call this same
/// function rather than reconstruct its own copy of the string: the whole
/// point of `codex-trust` is to show the operator, in a standalone `codex`
/// session with nothing else running, the *exact* hook they're about to
/// trust everywhere else. A hand-copied second implementation would drift
/// the moment either one changed, and the two need not even land in the
/// same commit for that to happen quietly.
pub(crate) fn session_start_hook_override(exe: &str) -> String {
    let command = toml_basic_string(&format!("{exe} _hook"));
    format!(
        "hooks.SessionStart=[{{matcher=\"\",hooks=[{{type=\"command\",timeout=600,command=\"{command}\"}}]}}]"
    )
}

/// `-c mcp_servers.banto.command=...`: banto re-invoked as its own MCP
/// server. Same `exe` as [`session_start_hook_override`], but *not*
/// quote-wrapped: `command`/`args` here are structured TOML fields Codex
/// hands to its own process spawner directly, never re-split by a shell the
/// way the hook's packed command string is (measured 2026-07-28) — wrapping
/// them anyway is unverified and not worth risking on a field this one
/// isn't hash-gated, so the constraint here stays only "correct", not
/// "byte-stable".
fn mcp_server_command_override(exe: &str) -> String {
    format!("mcp_servers.banto.command=\"{}\"", toml_basic_string(exe))
}

/// `-c mcp_servers.banto.args=...`: the `_mcp` argv this member's server
/// runs with — the brigade-identifying half. Unlike the two overrides
/// above, this one *is* meant to differ by member (`--member`/`--role`) and
/// by launch (`--session`, once discovered) — matches
/// `embedded::emporium::write_mcp_config`'s existing `--role` spelling
/// (`"director"`/`"worker"`) so a Codex member's identity resolves through
/// [`crate::mcp`] the same way a Claude one's does.
pub(crate) fn mcp_server_args_override(brigade: &CodexBrigade) -> String {
    let mut args = vec!["_mcp".to_string()];
    args.extend(brigade.child_args.iter().cloned());
    args.extend([
        "--brigade".to_string(),
        brigade.brigade_id.to_string(),
        "--member".to_string(),
        brigade.token.clone(),
        "--role".to_string(),
        brigade.role.as_token().to_string(),
    ]);
    if let Some(session) = &brigade.session {
        args.push("--session".to_string());
        args.push(session.clone());
    }
    mcp_args_override(&args)
}

fn mcp_args_override(args: &[String]) -> String {
    let rendered = args
        .iter()
        .map(|arg| format!("\"{}\"", toml_basic_string(arg)))
        .collect::<Vec<_>>()
        .join(",");
    format!("mcp_servers.banto.args=[{rendered}]")
}

/// `-c mcp_servers.banto.default_tools_approval_mode="approve"`: bypasses
/// the tool-approval prompt for every tool this server offers. Repeated on
/// every launch, deliberately, never written to `~/.codex/config.toml`: a
/// `-c`-registered MCP server can't persist trust at all, and (measured
/// 2026-07-28) the bypass itself degrades silently — no error, no
/// warning — the moment a launch leaves it off.
const MCP_SERVER_APPROVAL_OVERRIDE: &str =
    "mcp_servers.banto.default_tools_approval_mode=\"approve\"";

impl CodexBrigade {
    /// The `-c` overrides this member's launch adds, in the order
    /// [`AgentLaunch::argv`] must emit them — see each override function's
    /// own doc for why this specific one and not a different shape. Normally
    /// four; three when [`hook_command_is_launchable`] rejects `exe` — the
    /// hook override is left out entirely rather than emitted broken (see
    /// that function's own doc). The MCP overrides are unaffected either
    /// way: Codex hands `mcp_servers.banto.*` to its own process spawner
    /// directly rather than splitting them on whitespace itself, so a space
    /// in `exe` is no obstacle for those.
    fn overrides(&self) -> Vec<String> {
        let exe = forward_slash_path(&self.exe);
        let mut overrides = Vec::with_capacity(4);
        if hook_command_is_launchable(&exe) {
            overrides.push(session_start_hook_override(&exe));
        }
        overrides.push(mcp_server_command_override(&exe));
        overrides.push(mcp_server_args_override(self));
        overrides.push(MCP_SERVER_APPROVAL_OVERRIDE.to_string());
        overrides
    }
}

/// `-c tui.notifications=[...]`: the Codex notification events a launch opts
/// into, three of the four its TUI knows. Per Codex's source at tag
/// `rust-v0.168.0` (read, not measured here):
///
/// - `approval-requested`: a tool call waiting on the operator — exec
///   approvals, edit approvals and MCP elicitations.
/// - `async-question`: a question the model asks the user (`request_user_input`).
/// - `plan-mode-prompt`: the plan-implementation prompt.
///
/// All three are moments the session is waiting for a person, which is what a
/// bell here means (the engine turns a BEL from a pane that is not focused into
/// an attention mark). `agent-turn-complete`, the turn-end event, stays out:
/// measured on 0.146.1 (see [`NOTIFICATION_OVERRIDES`]), a plain turn rang
/// nothing with this list as it was, and the bell is meant to be rarer than every
/// turn.
///
/// This is the most fragile of the three overrides below, and the one that
/// breaks with no local edit whatsoever: `--strict-config` (Codex's own
/// config-validation flag) rejects an unknown config *key*, but does not
/// validate the strings inside a list *value* — a typo here, or an upstream
/// rename of an event, passes validation silently. The launch still succeeds,
/// nothing warns, and that prompt simply stops ringing. See
/// [`NOTIFICATION_OVERRIDES`] for the build/date this was last checked
/// against, and why nothing in this repository can catch it going stale; the two
/// names added later were not part of that measurement.
const NOTIFICATION_EVENT_OVERRIDE: &str =
    "tui.notifications=[\"approval-requested\",\"async-question\",\"plan-mode-prompt\"]";

/// `-c tui.notification_method="bel"`: the transport for the event above.
/// Breaks in two different shapes, neither of them a single obvious tidy:
///
/// - Switching to Codex's `auto` looks safe today — `auto` happens to fall
///   back to BEL in this environment — but that is one upstream
///   fallback-logic change away from silently going quiet; nothing local
///   would need to change again for it to break.
/// - Switching to `osc9` looks like the more "correct" choice — Codex's
///   approval notification really is a plain OSC 9 — but it broke
///   immediately, with no upstream change needed at all, when panes were
///   still opened through psmux: psmux models OSC 9;4 (the progress-bar
///   form) but drops any other OSC 9 payload as unmodelled, so a plain-text
///   notification died inside the multiplexer before it ever reached the
///   real terminal a human was looking at. That parser is psmux's own, not
///   part of this repository, so no path here would stay accurate — this is
///   the mechanism, not a citation. banto's own pane parser drops OSC 9 as
///   well (`PaneModes::unhandled_osc` reads only banto's OSC 7501), so `bel`
///   stays the only transport that reaches banto's attention.
///
/// See [`NOTIFICATION_OVERRIDES`] for the build/date this was checked
/// against.
const NOTIFICATION_METHOD_OVERRIDE: &str = "tui.notification_method=\"bel\"";

/// `-c tui.notification_condition="always"`: without it, Codex's own
/// documented default (`unfocused`) produces zero bells in any pane banto
/// opens, because Codex considers a banto-embedded pane focused regardless
/// of whether the operator is actually looking at it. Breaks from a single
/// local tidy back to that default — the most fragile-looking failure of
/// the three, even though it needs the most deliberate edit to trigger. See
/// [`NOTIFICATION_OVERRIDES`] for the build/date this was checked against.
const NOTIFICATION_CONDITION_OVERRIDE: &str = "tui.notification_condition=\"always\"";

/// The three `-c` overrides above, injected on every Codex launch
/// unconditionally by [`AgentLaunch::argv`]'s Codex arm — unlike
/// [`CodexBrigade::overrides`], these do not depend on brigade context at
/// all, and land on the ordinary resume/new-session routes too.
///
/// What these overrides make Codex emit is a bare BEL. banto's own vt100
/// parser (`banto_core::screen::Screen`) takes it off the pane's output
/// (`take_audible_bell`), and for a pane that is not focused the engine marks
/// it as needing attention and rings the host terminal (`Cmd::RingHostBell`).
///
/// None of the three values above is verified by anything inside this
/// repository: every external process banto spawns is mocked in tests by
/// design (`docs/DISCIPLINE.md`), so nothing here can catch a value that
/// has quietly stopped doing what its own doc comment says. Re-running
/// against a real `codex` build is the only gate.
///
/// Measured against codex-cli 0.146.1, 2026-08-06, via a PTY harness driving
/// a real Codex turn end to end (not part of this repository — external
/// processes are mocked here by design, see above): a plain turn producing
/// zero bells, then a shell-command turn forced to request approval
/// (`-c approval_policy="untrusted"`) producing exactly one bare `0x07`
/// with `notification_condition="always"` and zero with the condition left
/// at its default — confirming both the suppression `["approval-requested"]`
/// gives over ordinary turn completion and the `unfocused` default's zero
/// bells in a ConPTY-hosted pane. The same shape was first observed on
/// codex-cli 0.146.0 the same day, before the installed build moved out
/// from under this measurement mid-session — two builds agreeing here is
/// why the wording above says "still" and not just "was".
///
/// One thing this run also surfaced, worth knowing rather than assuming:
/// neither of Codex's own launch routes banto uses sets `approval_policy`,
/// and this account's default (with `guardian_approval` stable/on) silently
/// auto-approved a plain workspace-write shell command with no prompt and
/// no notification at all — the override chain here is correct, but how
/// often it actually fires in real use depends on Codex's own approval
/// heuristics, not on anything in this repository.
const NOTIFICATION_OVERRIDES: [&str; 3] = [
    NOTIFICATION_EVENT_OVERRIDE,
    NOTIFICATION_METHOD_OVERRIDE,
    NOTIFICATION_CONDITION_OVERRIDE,
];

/// The policy a Codex Goinkyo or Planner is launched under, as Codex's own
/// first-class flags: `--sandbox read-only --ask-for-approval never`. The Goinkyo
/// is an unattended advisor: nobody answers an approval at its pane. The Planner
/// is talked to, but nobody is at its pane on the first turn or on a relay wake, so
/// an approval there would stop it unanswered (the reason
/// `BrigadeConfig::planner_permission_mode` gives for the Claude one), and it has
/// nothing to change besides the Plan it writes through banto. So neither may write
/// or stop at an approval. Passed on a resume as on a creation, because banto does not count on
/// a resumed session remembering a launch flag (the rule [`AgentLaunch::Claude`]'s
/// `permission_mode` and `disallowed_tools` follow).
///
/// Measured on codex-cli 0.171.0 (Windows, four runs, Goinkyo): reads, `git log`
/// and `git status`, and banto's three MCP tools all worked under these with no
/// prompt, which holds only because every Codex member's launch also carries
/// `mcp_servers.banto.default_tools_approval_mode="approve"` ([`CodexBrigade`]).
/// That a write is blocked was measured on Codex 0.172.0 on 2026-11-27, in an
/// interactive launch with `-s read-only -a never`: a shell write was refused
/// ("Access to the path ... is denied", no file made) and `apply_patch` was
/// rejected ("writing is blocked by read-only sandbox"). The cost is that a Codex
/// advisor cannot build or run tests, and its shell has no network.
///
/// The four words are one set; do not take `read-only` or `never` out alone. With
/// `-a never` and a sandbox that is not read-only, Codex approves every MCP
/// tool call, the operator's own servers' included (upstream `main`,
/// `codex-rs/core/src/mcp_tool_call.rs`, read 2026-11-27, not the 0.172.0 tag).
/// Under `read-only` and `never` the same source runs a non-banto MCP tool
/// without approval only when it advertises `readOnlyHint`, or both
/// `destructiveHint: false` and `openWorldHint: false`, and denies it otherwise.
/// What was measured on 0.172.0 is three calls: `codex_tui` `create_thread` was
/// refused, and `read_thread` and `codex_apps` `pets_list_pets` ran.
const GOINKYO_CODEX_POLICY: [&str; 4] = ["-s", "read-only", "-a", "never"];

impl AgentLaunch {
    /// What the launch adds to the process's environment, past what every pane
    /// gets. Only agy: it says nothing of its own state unless asked to, and
    /// reports it as OSC 7501 when `AGY_CLI_OSC7501` is on. `AGY_CLI_OSC7501_MESSAGES=
    /// brief` asks for the status alone, without details such as the pending
    /// command or question (agy's own changelog says so): banto reads the
    /// state, never the message, and the protocol drops a sequence past 4096
    /// bytes whole (`banto_core::program_state`), which would leave the tile
    /// on `working`. Whether `brief` also drops the answer a `done` carries is
    /// not observed. Neither name is in `banto_io::pty::STRIPPED_CHILD_ENV_VARS`.
    pub(crate) fn env(&self) -> Vec<(String, String)> {
        match self {
            AgentLaunch::Agy { mcp, .. } => AGY_OSC_ENV
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .chain(mcp.iter().flat_map(|mcp| match mcp {
                    AgyMcp::Member(member) => member.env.clone(),
                    AgyMcp::Standalone(standalone) => standalone.env.clone(),
                }))
                .collect(),
            AgentLaunch::Claude { .. } | AgentLaunch::Codex { .. } => Vec::new(),
        }
    }

    /// What the launch takes out of the environment banto runs in, past what
    /// every pane loses. Only agy, whose one installed registration and hook act
    /// on whatever these say. Never a name [`Self::env`] sets: the PTY host
    /// removes after it adds.
    pub(crate) fn env_remove(&self) -> Vec<&'static str> {
        let AgentLaunch::Agy { mcp, .. } = self else {
            return Vec::new();
        };
        let names: Vec<&'static str> = match mcp {
            // The member's own identity is set beside `env`, not in it.
            Some(AgyMcp::Member(_)) => vec![
                crate::mcp::ENV_MEMORY_PROJECT_ID,
                crate::mcp::ENV_MEMORY_ENABLED,
            ],
            Some(AgyMcp::Standalone(_)) => AGY_IDENTITY_VARIABLES
                .into_iter()
                .chain(PARENT_VARIABLES)
                .collect(),
            None => AGY_IDENTITY_VARIABLES
                .into_iter()
                .chain([banto_core::agy_hook::ENV_AGY_MCP])
                .collect(),
        };
        let set = self.env();
        names
            .into_iter()
            .filter(|name| !set.iter().any(|(key, _)| key == name))
            .collect()
    }

    /// Render as `binary`'s own argv (see [`agent_binary`] for resolving
    /// it). Claude's fixed order is the one every existing call site already
    /// agreed on before this type existed, `effort` slotted in right after
    /// `--model` since `claude --help` groups the two: `--resume`, or `--model`
    /// then `--effort`, then `--permission-mode`, `--disallowedTools`,
    /// `--allowedTools` ([`MemoryAccess`]), `--autocompact`,
    /// `--append-system-prompt`, `--system-prompt-file` (a Planner's) and its
    /// `--tools`, `--system-prompt-snapshot off` (a resumed member's),
    /// `--settings`, `--mcp-config`. Codex's: the `resume <uuid>`
    /// subcommand (or nothing, for a fresh launch), then `-m`, then the
    /// notification `-c` overrides (always present — see
    /// [`NOTIFICATION_OVERRIDES`]), then `-c model_reasoning_effort` (a new
    /// session with an effort), then `-c model_auto_compact_token_limit` (a
    /// Worker's, create or resume), then brigade `-c` overrides (if any — see
    /// [`CodexBrigade::overrides`]), then a Goinkyo's or Planner's `-s read-only -a never`
    /// ([`GOINKYO_CODEX_POLICY`], create or resume), then `-C <cwd>` last, always
    /// present. After the session id and among the options on a resume as well:
    /// `codex resume --help` lists both flags, and the `-c`/`-C` options banto
    /// already places after the id parse there.
    ///
    /// A resumed Claude Brigade member also gets `--system-prompt-snapshot off`,
    /// whatever its role and whether or not it has a briefing. Claude records the
    /// system prompt and every tool definition in the transcript and reuses them
    /// on `--resume` (measured on 2.1.334; the system prompt since 2.1.265), so
    /// without the flag a resumed member goes on with the tools, banto's own MCP
    /// server's included, and the briefing it was created with. With it, Claude
    /// renders both afresh on every request. Measured on 2.1.334: the first launch
    /// with the flag writes the prompt cache again (`cache_read` 0,
    /// `cache_creation` 49228) and the next reads it (49203, 65 created), so the
    /// price is one cold start. A creation never takes the flag: it stops Claude
    /// recording, and a creation is where it records. A solo session is no member
    /// and is launched as the operator's own Claude would be; Codex has no such
    /// flag.
    ///
    /// "Member" is [`ClaudeMcp::member`] and not the presence of a config: a
    /// standalone pane has one too, for the shared memory.
    ///
    /// agy's is the binary, then `--settings` and its one argument where banto is
    /// wired, then `--conversation` and the id, and nothing else
    /// ([`AgentLaunch::Agy`]).
    /// `--settings` comes first because that is the order it was measured in.
    pub(crate) fn argv(&self, binary: &str) -> Vec<String> {
        let mut argv = vec![binary.to_string()];
        match self {
            AgentLaunch::Claude {
                start,
                permission_mode,
                disallowed_tools,
                autocompact,
                append_system_prompt,
                planner,
                settings,
                mcp_config,
                first_prompt,
            } => {
                match start {
                    SessionStart::Resume(id) => {
                        argv.push("--resume".to_string());
                        argv.push(id.clone());
                    }
                    SessionStart::Create { model, effort } => {
                        if let Some(model) = model {
                            argv.push("--model".to_string());
                            argv.push(model.clone());
                        }
                        if let Some(effort) = effort {
                            argv.push("--effort".to_string());
                            argv.push(effort.clone());
                        }
                    }
                }
                if let Some(mode) = permission_mode {
                    argv.push("--permission-mode".to_string());
                    argv.push(mode.clone());
                }
                if let Some(tools) = disallowed_tools {
                    argv.push("--disallowedTools".to_string());
                    argv.push(tools.clone());
                }
                // Takes a variable number of values, like `--disallowedTools`:
                // one comma-separated argument, with a flag always behind it.
                if let Some(memory) = mcp_config.as_ref().and_then(|mcp| mcp.memory) {
                    argv.push("--allowedTools".to_string());
                    argv.push(memory.allowed_tools().to_string());
                }
                if let Some(window) = autocompact {
                    argv.push("--autocompact".to_string());
                    argv.push(window.clone());
                }
                if let Some(prompt) = append_system_prompt {
                    argv.push("--append-system-prompt".to_string());
                    argv.push(prompt.clone());
                }
                if let Some(planner) = planner {
                    argv.push("--system-prompt-file".to_string());
                    argv.push(planner.system_prompt_file.to_string_lossy().into_owned());
                    if let Some(tools) = &planner.tools {
                        argv.push("--tools".to_string());
                        argv.push(tools.clone());
                    }
                }
                // After the prompt flags, which it is about. A Planner's prompt
                // file is rewritten on each launch, so an edited `planner_prompt`
                // reaches a resumed Planner only through this flag.
                if matches!(start, SessionStart::Resume(_))
                    && mcp_config.as_ref().is_some_and(|mcp| mcp.member)
                {
                    argv.push("--system-prompt-snapshot".to_string());
                    argv.push("off".to_string());
                }
                if let Some(path) = settings {
                    argv.push("--settings".to_string());
                    argv.push(path.to_string_lossy().into_owned());
                }
                if let Some(mcp) = mcp_config {
                    argv.push("--mcp-config".to_string());
                    argv.push(mcp.config.to_string_lossy().into_owned());
                }
                if planner.is_some() {
                    // `--strict-mcp-config`: only the server named just above, none
                    // of the operator's own, and it also ends the variadic
                    // `--mcp-config`. `--no-chrome`: a Planner reads files and
                    // writes a Plan; a browser is not among its tools.
                    argv.push("--strict-mcp-config".to_string());
                    argv.push("--no-chrome".to_string());
                }
                // `--mcp-config` and `--disallowedTools` take a variable number
                // of values, so a prompt right behind them is read as one more
                // of those: measured, `claude` exits 1 with "was read as a value
                // of --mcp-config, not as a prompt · put a prompt before
                // --mcp-config or after --". `--` after every flag works (and so
                // does a prompt placed first), so this must stay the last thing
                // pushed.
                if let (SessionStart::Create { .. }, Some(prompt)) = (start, first_prompt) {
                    argv.push("--".to_string());
                    argv.push(prompt.clone());
                }
            }
            AgentLaunch::Codex {
                start,
                cwd,
                autocompact,
                mcp,
                first_prompt,
            } => {
                let mut effort_override = None;
                match start {
                    SessionStart::Resume(id) => {
                        argv.push("resume".to_string());
                        argv.push(id.clone());
                    }
                    SessionStart::Create { model, effort } => {
                        if let Some(model) = model {
                            argv.push("-m".to_string());
                            argv.push(model.clone());
                        }
                        effort_override = effort.as_deref().map(model_reasoning_effort_override);
                    }
                }
                for value in NOTIFICATION_OVERRIDES {
                    argv.push("-c".to_string());
                    argv.push(value.to_string());
                }
                if let Some(value) = effort_override {
                    argv.push("-c".to_string());
                    argv.push(value);
                }
                // Outside the `SessionStart` match on purpose: this one rides
                // on a resume too (the field's doc says why that is safe).
                if let Some(tokens) = autocompact {
                    argv.push("-c".to_string());
                    argv.push(format!("model_auto_compact_token_limit={tokens}"));
                }
                if let Some(mcp) = mcp {
                    let overrides = match mcp {
                        CodexMcp::Member(brigade) => brigade.overrides(),
                        CodexMcp::Standalone(standalone) => standalone.overrides(),
                    };
                    for value in overrides {
                        argv.push("-c".to_string());
                        argv.push(value);
                    }
                    if let CodexMcp::Member(brigade) = mcp
                        && matches!(brigade.role, BrigadeRole::Goinkyo | BrigadeRole::Planner)
                    {
                        argv.extend(GOINKYO_CODEX_POLICY.map(str::to_string));
                    }
                }
                argv.push("-C".to_string());
                argv.push(cwd.to_string_lossy().into_owned());
                // After `-C <cwd>`, whose one value cannot take it. Measured:
                // Codex reads it as the first prompt, it survives the first-run
                // dialogs (folder trust, hook trust) and runs once they are
                // answered, and banto's SessionStart hook fires on that turn
                // as on any other.
                if let (SessionStart::Create { .. }, Some(prompt)) = (start, first_prompt) {
                    argv.push(prompt.clone());
                }
            }
            AgentLaunch::Agy { conversation, mcp } => {
                let director = match mcp {
                    Some(AgyMcp::Member(member)) => Some(member),
                    Some(AgyMcp::Standalone(_)) | None => None,
                };
                if conversation.is_none()
                    && let Some(start) = director.and_then(|member| member.start.as_ref())
                {
                    argv.extend(["-i".to_string(), start.first_prompt.to_string()]);
                    for (flag, value) in [
                        ("--mode", &start.mode),
                        ("--model", &start.model),
                        ("--effort", &start.effort),
                    ] {
                        if let Some(value) = value.as_ref().filter(|value| !value.is_empty()) {
                            argv.extend([flag.to_string(), value.clone()]);
                        }
                    }
                }
                if let Some(mcp) = mcp {
                    argv.push("--settings".to_string());
                    argv.push(match mcp {
                        AgyMcp::Member(member) if member.read_only => {
                            banto_core::agy_hook::read_only_settings()
                        }
                        AgyMcp::Member(_) | AgyMcp::Standalone(_) => {
                            banto_core::agy_hook::allow_settings()
                        }
                    });
                }
                if let Some(conversation) = conversation {
                    argv.push("--conversation".to_string());
                    argv.push(conversation.clone());
                }
            }
        }
        argv
    }
}

/// `-c model_reasoning_effort="<level>"`, for a Codex session being created.
/// The level is whatever the operator configured or typed, quoted as a TOML
/// string and not checked here: Codex is the one that knows its levels.
fn model_reasoning_effort_override(effort: &str) -> String {
    format!("model_reasoning_effort=\"{}\"", toml_basic_string(effort))
}

/// A presence probe that answers one thing whatever file it is asked about, for
/// a test that needs a conversation to read as open or not without a locked file.
#[cfg(test)]
pub(crate) struct StatedPresence(pub banto_io::agy_presence::PresenceReading);

#[cfg(test)]
impl PresenceProbe for StatedPresence {
    fn read(&self, _lock_path: &Path) -> banto_io::agy_presence::PresenceReading {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    struct MockProbe {
        alive: HashSet<u32>,
        /// Pids that are alive (per `is_alive`) but whose `is_alive_matching`
        /// must still report `false` regardless of the given `proc_start` —
        /// simulates a pid recycled by an unrelated process since a
        /// live-state file's `proc_start` was recorded.
        identity_mismatch: HashSet<u32>,
    }

    impl MockProbe {
        fn with_alive(pids: &[u32]) -> Self {
            Self {
                alive: pids.iter().copied().collect(),
                identity_mismatch: HashSet::new(),
            }
        }

        /// A probe whose given pids are alive but never match on identity —
        /// see [`Self::identity_mismatch`].
        fn with_alive_but_identity_mismatch(pids: &[u32]) -> Self {
            Self {
                alive: pids.iter().copied().collect(),
                identity_mismatch: pids.iter().copied().collect(),
            }
        }
    }

    impl ProcessProbe for MockProbe {
        fn is_alive(&self, pid: u32) -> bool {
            self.alive.contains(&pid)
        }

        fn parent_pid(&self, _pid: u32) -> Option<u32> {
            None
        }

        fn is_alive_matching(&self, pid: u32, _proc_start: &str) -> bool {
            self.is_alive(pid) && !self.identity_mismatch.contains(&pid)
        }
    }

    fn session() -> SessionToOpen {
        SessionToOpen {
            id: "sess-1".to_string(),
            agent: AgentKind::ClaudeCode,
            title: "Fix login".to_string(),
            cwd: PathBuf::from("/work/alpha"),
        }
    }

    /// An [`OpenContext`] for tests that don't care about Codex liveness
    /// (`codex_home: None` degrades every Codex check to "not live").
    fn test_ctx<'a>(probe: &'a dyn ProcessProbe, live: &'a [LiveSession]) -> OpenContext<'a> {
        OpenContext {
            probe,
            live,
            codex_home: None,
            start_time: &codex_liveness::SysinfoStartTime,
            agy_home: None,
            presence: &banto_io::agy_presence::FileLockPresence,
        }
    }

    /// A synthetic live-state entry, e.g. a session started by hand that's
    /// still running.
    fn live_entry(session_id: &str, pid: u32) -> LiveSession {
        LiveSession {
            pid,
            session_id: Some(session_id.to_string()),
            cwd: None,
            status: None,
            waiting_for: None,
            kind: None,
            name: None,
            proc_start: None,
            version: None,
            started_at: None,
        }
    }

    /// Same as [`live_entry`], but carrying a `proc_start` — exercises
    /// `is_live`'s [`ProcessProbe::is_alive_matching`] path instead of the
    /// bare [`ProcessProbe::is_alive`] one.
    fn live_entry_with_proc_start(session_id: &str, pid: u32, proc_start: &str) -> LiveSession {
        LiveSession {
            proc_start: Some(proc_start.to_string()),
            started_at: None,
            ..live_entry(session_id, pid)
        }
    }

    #[test]
    fn is_live_matches_only_a_live_entry_with_the_right_session_id_and_a_live_pid() {
        let probe = MockProbe::with_alive(&[100]);

        assert!(is_live(
            &session(),
            &test_ctx(&probe, &[live_entry("sess-1", 100)])
        ));
        // Wrong session id.
        assert!(!is_live(
            &session(),
            &test_ctx(&probe, &[live_entry("sess-2", 100)])
        ));
        // Right session id, dead pid.
        assert!(!is_live(
            &session(),
            &test_ctx(&probe, &[live_entry("sess-1", 999)])
        ));
        // No live entries at all.
        assert!(!is_live(&session(), &test_ctx(&probe, &[])));
    }

    #[test]
    fn is_live_confirms_a_proc_start_carrying_entry_via_is_alive_matching() {
        let probe = MockProbe::with_alive(&[100]);
        let entry = live_entry_with_proc_start("sess-1", 100, "1105463");

        assert!(is_live(&session(), &test_ctx(&probe, &[entry])));
    }

    #[test]
    fn is_live_rejects_a_recycled_pid_even_though_it_is_alive() {
        // The pid is alive per a bare liveness check, but the probe reports
        // it belongs to a different process than the one that recorded
        // `proc_start` (e.g. the original session crashed and the pid was
        // reused) — is_live must not treat this as still running.
        let probe = MockProbe::with_alive_but_identity_mismatch(&[100]);
        let entry = live_entry_with_proc_start("sess-1", 100, "1105463");

        assert!(!is_live(&session(), &test_ctx(&probe, &[entry])));
    }

    #[test]
    fn is_live_codex_session_with_no_codex_home_is_not_live() {
        // codex_home: None degrades every Codex liveness check to "not
        // live" — see `codex_liveness::is_thread_alive`'s doc for why that
        // is the safe direction to fail in.
        let probe = MockProbe::with_alive(&[]);
        let mut codex_session = session();
        codex_session.agent = AgentKind::Codex;

        assert!(!is_live(&codex_session, &test_ctx(&probe, &[])));
    }

    fn blank_claude() -> AgentLaunch {
        AgentLaunch::Claude {
            start: SessionStart::Create {
                model: None,
                effort: None,
            },
            permission_mode: None,
            disallowed_tools: None,
            autocompact: None,
            append_system_prompt: None,
            planner: None,
            settings: None,
            mcp_config: None,
            first_prompt: None,
        }
    }

    #[test]
    fn agent_launch_claude_with_no_fields_is_bare_claude() {
        assert_eq!(
            blank_claude().argv("claude"),
            ["claude"].map(str::to_string)
        );
    }

    #[test]
    fn agent_launch_appends_mcp_config_last_on_its_own() {
        let launch = AgentLaunch::Claude {
            start: SessionStart::Create {
                model: None,
                effort: None,
            },
            permission_mode: None,
            disallowed_tools: None,
            autocompact: None,
            append_system_prompt: None,
            planner: None,
            settings: None,
            mcp_config: Some(ClaudeMcp {
                config: PathBuf::from("C:/data/banto/mcp/1-worker-1.json"),
                member: true,
                memory: None,
            }),
            first_prompt: None,
        };
        assert_eq!(
            launch.argv("claude"),
            [
                "claude",
                "--mcp-config",
                "C:/data/banto/mcp/1-worker-1.json"
            ]
            .map(str::to_string)
        );
    }

    #[test]
    fn agent_launch_effort_renders_right_after_model_and_is_absent_when_none() {
        let launch = AgentLaunch::Claude {
            start: SessionStart::Create {
                model: Some("fable".to_string()),
                effort: Some("max".to_string()),
            },
            permission_mode: None,
            disallowed_tools: None,
            autocompact: None,
            append_system_prompt: None,
            planner: None,
            settings: None,
            mcp_config: None,
            first_prompt: None,
        };
        assert_eq!(
            launch.argv("claude"),
            ["claude", "--model", "fable", "--effort", "max"].map(str::to_string)
        );

        let no_effort = AgentLaunch::Claude {
            start: SessionStart::Create {
                model: Some("fable".to_string()),
                effort: None,
            },
            permission_mode: None,
            disallowed_tools: None,
            autocompact: None,
            append_system_prompt: None,
            planner: None,
            settings: None,
            mcp_config: None,
            first_prompt: None,
        };
        assert_eq!(
            no_effort.argv("claude"),
            ["claude", "--model", "fable"].map(str::to_string)
        );
    }

    #[test]
    fn agent_launch_permission_mode_renders_right_after_effort_and_is_absent_when_none() {
        let launch = AgentLaunch::Claude {
            start: SessionStart::Create {
                model: Some("fable".to_string()),
                effort: Some("max".to_string()),
            },
            permission_mode: Some("auto".to_string()),
            disallowed_tools: None,
            autocompact: None,
            append_system_prompt: None,
            planner: None,
            settings: None,
            mcp_config: None,
            first_prompt: None,
        };
        assert_eq!(
            launch.argv("claude"),
            [
                "claude",
                "--model",
                "fable",
                "--effort",
                "max",
                "--permission-mode",
                "auto"
            ]
            .map(str::to_string)
        );

        let no_permission_mode = AgentLaunch::Claude {
            start: SessionStart::Create {
                model: Some("fable".to_string()),
                effort: Some("max".to_string()),
            },
            permission_mode: None,
            disallowed_tools: None,
            autocompact: None,
            append_system_prompt: None,
            planner: None,
            settings: None,
            mcp_config: None,
            first_prompt: None,
        };
        assert_eq!(
            no_permission_mode.argv("claude"),
            ["claude", "--model", "fable", "--effort", "max"].map(str::to_string)
        );
    }

    #[test]
    fn agent_launch_autocompact_renders_after_the_role_flags_and_before_the_briefing() {
        let launch = AgentLaunch::Claude {
            start: SessionStart::Resume("sess-1".to_string()),
            permission_mode: Some("auto".to_string()),
            disallowed_tools: Some("Edit".to_string()),
            autocompact: Some("250000".to_string()),
            append_system_prompt: Some("you are a Worker".to_string()),
            planner: None,
            settings: None,
            mcp_config: Some(ClaudeMcp {
                config: PathBuf::from("/tmp/mcp.json"),
                member: true,
                memory: None,
            }),
            first_prompt: None,
        };
        assert_eq!(
            launch.argv("claude"),
            [
                "claude",
                "--resume",
                "sess-1",
                "--permission-mode",
                "auto",
                "--disallowedTools",
                "Edit",
                "--autocompact",
                "250000",
                "--append-system-prompt",
                "you are a Worker",
                "--system-prompt-snapshot",
                "off",
                "--mcp-config",
                "/tmp/mcp.json",
            ]
            .map(str::to_string)
        );
        let create = AgentLaunch::Claude {
            start: SessionStart::Create {
                model: Some("sonnet".to_string()),
                effort: None,
            },
            permission_mode: None,
            disallowed_tools: None,
            autocompact: Some("auto".to_string()),
            append_system_prompt: None,
            planner: None,
            settings: None,
            mcp_config: None,
            first_prompt: None,
        };
        assert_eq!(
            create.argv("claude"),
            ["claude", "--model", "sonnet", "--autocompact", "auto"].map(str::to_string)
        );
    }

    #[test]
    fn agent_launch_autocompact_is_absent_when_none() {
        let launch = AgentLaunch::Claude {
            start: SessionStart::Resume("sess-1".to_string()),
            permission_mode: None,
            disallowed_tools: None,
            autocompact: None,
            append_system_prompt: None,
            planner: None,
            settings: None,
            mcp_config: None,
            first_prompt: None,
        };
        assert_eq!(
            launch.argv("claude"),
            ["claude", "--resume", "sess-1"].map(str::to_string)
        );
    }

    #[test]
    fn agent_launch_disallowed_tools_renders_right_after_permission_mode_and_is_absent_when_none() {
        let launch = AgentLaunch::Claude {
            start: SessionStart::Create {
                model: Some("fable".to_string()),
                effort: Some("max".to_string()),
            },
            permission_mode: Some("auto".to_string()),
            disallowed_tools: Some("Edit,Write,NotebookEdit".to_string()),
            autocompact: None,
            append_system_prompt: None,
            planner: None,
            settings: None,
            mcp_config: None,
            first_prompt: None,
        };
        assert_eq!(
            launch.argv("claude"),
            [
                "claude",
                "--model",
                "fable",
                "--effort",
                "max",
                "--permission-mode",
                "auto",
                "--disallowedTools",
                "Edit,Write,NotebookEdit"
            ]
            .map(str::to_string)
        );

        let no_disallowed_tools = AgentLaunch::Claude {
            start: SessionStart::Create {
                model: Some("fable".to_string()),
                effort: Some("max".to_string()),
            },
            permission_mode: Some("auto".to_string()),
            disallowed_tools: None,
            autocompact: None,
            append_system_prompt: None,
            planner: None,
            settings: None,
            mcp_config: None,
            first_prompt: None,
        };
        assert_eq!(
            no_disallowed_tools.argv("claude"),
            [
                "claude",
                "--model",
                "fable",
                "--effort",
                "max",
                "--permission-mode",
                "auto"
            ]
            .map(str::to_string)
        );
    }

    fn every_claude_flag(start: SessionStart) -> AgentLaunch {
        AgentLaunch::Claude {
            start,
            permission_mode: Some("auto".to_string()),
            disallowed_tools: Some("Edit,Write,NotebookEdit".to_string()),
            autocompact: None,
            append_system_prompt: Some("you are the Director".to_string()),
            planner: None,
            settings: None,
            mcp_config: Some(ClaudeMcp {
                config: PathBuf::from("C:/data/banto/mcp/1-director.json"),
                member: true,
                memory: None,
            }),
            first_prompt: None,
        }
    }

    #[test]
    fn agent_launch_combines_every_flag_of_a_new_session_in_the_fixed_order() {
        let launch = every_claude_flag(SessionStart::Create {
            model: Some("opus".to_string()),
            effort: Some("high".to_string()),
        });
        assert_eq!(
            launch.argv("claude"),
            [
                "claude",
                "--model",
                "opus",
                "--effort",
                "high",
                "--permission-mode",
                "auto",
                "--disallowedTools",
                "Edit,Write,NotebookEdit",
                "--append-system-prompt",
                "you are the Director",
                "--mcp-config",
                "C:/data/banto/mcp/1-director.json",
            ]
            .map(str::to_string)
        );
    }

    #[test]
    fn a_resumed_claude_session_carries_no_model_and_no_effort_but_keeps_its_role_flags() {
        // The role's own flags (who approves, which tools exist, the briefing,
        // the brigade channel) are the role's on every launch; the model and
        // the effort are the operator's once the session exists.
        let argv = every_claude_flag(SessionStart::Resume("sess-1".to_string())).argv("claude");
        assert_eq!(
            argv,
            [
                "claude",
                "--resume",
                "sess-1",
                "--permission-mode",
                "auto",
                "--disallowedTools",
                "Edit,Write,NotebookEdit",
                "--append-system-prompt",
                "you are the Director",
                "--system-prompt-snapshot",
                "off",
                "--mcp-config",
                "C:/data/banto/mcp/1-director.json",
            ]
            .map(str::to_string)
        );
        assert!(!argv.iter().any(|arg| arg == "--model" || arg == "--effort"));
    }

    #[test]
    fn a_resumed_member_is_always_launched_with_the_snapshot_off_flag_briefing_or_not() {
        let mut launch = every_claude_flag(SessionStart::Resume("sess-1".to_string()));
        let with_briefing = launch.argv("claude");
        let at = with_briefing
            .iter()
            .position(|arg| arg == "--system-prompt-snapshot")
            .unwrap();
        assert_eq!(with_briefing[at + 1], "off");
        // Right after the briefing it is about, before the brigade channel.
        assert_eq!(with_briefing[at - 2], "--append-system-prompt");
        assert_eq!(with_briefing[at + 2], "--mcp-config");

        // The tools are what a resumed member would otherwise keep, so a member
        // with no briefing needs it as much.
        if let AgentLaunch::Claude {
            append_system_prompt,
            ..
        } = &mut launch
        {
            *append_system_prompt = None;
        }
        let argv = launch.argv("claude");
        assert_eq!(
            argv.iter()
                .filter(|arg| *arg == "--system-prompt-snapshot")
                .count(),
            1,
            "{argv:?}"
        );
        assert!(
            argv.windows(2)
                .any(|pair| pair == ["--system-prompt-snapshot", "off"])
        );
    }

    #[test]
    fn the_snapshot_off_flag_is_for_a_resumed_claude_member_only() {
        // A creation records the prompt; the flag would stop it.
        let created = every_claude_flag(SessionStart::Create {
            model: Some("opus".to_string()),
            effort: Some("high".to_string()),
        });
        assert!(
            !created
                .argv("claude")
                .iter()
                .any(|arg| arg.contains("snapshot"))
        );

        // A solo session has no banto channel and is no member.
        let solo = AgentLaunch::Claude {
            start: SessionStart::Resume("sess-1".to_string()),
            permission_mode: None,
            disallowed_tools: None,
            autocompact: None,
            append_system_prompt: None,
            planner: None,
            settings: None,
            mcp_config: None,
            first_prompt: None,
        };
        assert_eq!(
            solo.argv("claude"),
            ["claude", "--resume", "sess-1"].map(str::to_string)
        );

        // Codex has no such flag.
        let codex = AgentLaunch::Codex {
            start: SessionStart::Resume("codex-uuid-1".to_string()),
            cwd: PathBuf::from("/work/alpha"),
            autocompact: None,
            mcp: None,
            first_prompt: None,
        };
        assert!(
            !codex
                .argv("codex")
                .iter()
                .any(|arg| arg.contains("snapshot"))
        );
    }

    #[test]
    fn agent_launch_codex_autocompact_is_a_bare_integer_override_for_a_create_and_a_resume() {
        for start in [
            SessionStart::Create {
                model: Some("gpt-6.1-terra".to_string()),
                effort: Some("high".to_string()),
            },
            SessionStart::Resume("codex-uuid-1".to_string()),
        ] {
            let resumed = matches!(start, SessionStart::Resume(_));
            let argv = AgentLaunch::Codex {
                start,
                cwd: PathBuf::from("/work/alpha"),
                autocompact: Some("250000".to_string()),
                mcp: None,
                first_prompt: None,
            }
            .argv("codex");
            let at = argv
                .iter()
                .position(|arg| arg == "model_auto_compact_token_limit=250000")
                .unwrap_or_else(|| panic!("no override (resume: {resumed}): {argv:?}"));
            assert_eq!(argv[at - 1], "-c", "{argv:?}");
            // With the overrides that apply to both, and ahead of `-C`, which
            // stays last.
            assert_eq!(&argv[argv.len() - 2..], ["-C", "/work/alpha"], "{argv:?}");
            assert_eq!(argv.len() - at, 3, "{argv:?}");
            if !resumed {
                let effort = argv
                    .iter()
                    .position(|arg| arg.starts_with("model_reasoning_effort="))
                    .expect("a creation keeps its effort override");
                assert!(effort < at, "{argv:?}");
            }
        }
    }

    #[test]
    fn agent_launch_codex_autocompact_sits_before_the_brigade_overrides() {
        let launch = AgentLaunch::Codex {
            start: SessionStart::Resume("codex-uuid-1".to_string()),
            cwd: PathBuf::from("/work/alpha"),
            autocompact: Some("250000".to_string()),
            mcp: Some(CodexMcp::Member(CodexBrigade {
                exe: PathBuf::from("/opt/banto"),
                brigade_id: 1,
                token: "worker-1".to_string(),
                role: BrigadeRole::Worker,
                session: Some("codex-uuid-1".to_string()),
                child_args: Vec::new(),
            })),
            first_prompt: None,
        };
        let argv = launch.argv("codex");
        let limit = argv
            .iter()
            .position(|arg| arg == "model_auto_compact_token_limit=250000")
            .unwrap();
        let first_brigade_override = argv
            .iter()
            .position(|arg| arg.starts_with("mcp_servers."))
            .expect("a brigade launch carries its MCP override");
        assert!(limit < first_brigade_override, "{argv:?}");
    }

    #[test]
    fn agent_launch_codex_without_autocompact_has_no_such_override() {
        let argv = AgentLaunch::Codex {
            start: SessionStart::Resume("codex-uuid-1".to_string()),
            cwd: PathBuf::from("/work/alpha"),
            autocompact: None,
            mcp: None,
            first_prompt: None,
        }
        .argv("codex");
        assert!(
            !argv.iter().any(|arg| arg.contains("auto_compact")),
            "{argv:?}"
        );
    }

    #[test]
    fn agent_launch_codex_fresh_launch_carries_the_notification_overrides_plus_cwd() {
        let launch = AgentLaunch::Codex {
            start: SessionStart::Create {
                model: None,
                effort: None,
            },
            cwd: PathBuf::from("/work/alpha"),
            autocompact: None,
            mcp: None,
            first_prompt: None,
        };
        assert_eq!(
            launch.argv("codex"),
            [
                "codex",
                "-c",
                "tui.notifications=[\"approval-requested\",\"async-question\",\"plan-mode-prompt\"]",
                "-c",
                "tui.notification_method=\"bel\"",
                "-c",
                "tui.notification_condition=\"always\"",
                "-C",
                "/work/alpha",
            ]
            .map(str::to_string)
        );
    }

    #[test]
    fn agent_launch_codex_resume_renders_the_subcommand_then_notifications_then_cwd_and_no_model() {
        let launch = AgentLaunch::Codex {
            start: SessionStart::Resume("codex-uuid-1".to_string()),
            cwd: PathBuf::from("/work/alpha"),
            autocompact: None,
            mcp: None,
            first_prompt: None,
        };
        let argv = launch.argv("codex");
        assert_eq!(
            argv,
            [
                "codex",
                "resume",
                "codex-uuid-1",
                "-c",
                "tui.notifications=[\"approval-requested\",\"async-question\",\"plan-mode-prompt\"]",
                "-c",
                "tui.notification_method=\"bel\"",
                "-c",
                "tui.notification_condition=\"always\"",
                "-C",
                "/work/alpha",
            ]
            .map(str::to_string)
        );
        // Spelled out because these are the two flags that overwrite what the
        // thread recorded (`SessionStart`'s doc).
        assert!(!argv.iter().any(|arg| arg == "-m"));
        assert!(
            !argv
                .iter()
                .any(|arg| arg.contains("model_reasoning_effort"))
        );
    }

    #[test]
    fn a_new_codex_session_renders_model_then_notifications_then_effort_then_cwd() {
        let launch = AgentLaunch::Codex {
            start: SessionStart::Create {
                model: Some("gpt-6.1-terra".to_string()),
                effort: Some("high".to_string()),
            },
            cwd: PathBuf::from("/work/alpha"),
            autocompact: None,
            mcp: None,
            first_prompt: None,
        };
        assert_eq!(
            launch.argv("codex"),
            [
                "codex",
                "-m",
                "gpt-6.1-terra",
                "-c",
                "tui.notifications=[\"approval-requested\",\"async-question\",\"plan-mode-prompt\"]",
                "-c",
                "tui.notification_method=\"bel\"",
                "-c",
                "tui.notification_condition=\"always\"",
                "-c",
                "model_reasoning_effort=\"high\"",
                "-C",
                "/work/alpha",
            ]
            .map(str::to_string)
        );
    }

    #[test]
    fn a_new_codex_session_with_an_effort_puts_it_among_the_c_overrides_ahead_of_the_brigade_ones()
    {
        let launch = AgentLaunch::Codex {
            start: SessionStart::Create {
                model: None,
                effort: Some("xhigh".to_string()),
            },
            cwd: PathBuf::from("/work/alpha"),
            autocompact: None,
            mcp: Some(CodexMcp::Member(CodexBrigade {
                exe: PathBuf::from("/opt/banto/banto"),
                brigade_id: 1,
                token: "worker-1".to_string(),
                role: BrigadeRole::Worker,
                session: None,
                child_args: Vec::new(),
            })),
            first_prompt: None,
        };
        let argv = launch.argv("codex");
        let effort_at = argv
            .iter()
            .position(|arg| arg == "model_reasoning_effort=\"xhigh\"")
            .expect("the effort override is present");
        assert_eq!(argv[effort_at - 1], "-c");
        let hook_at = argv
            .iter()
            .position(|arg| arg.starts_with("hooks.SessionStart="))
            .unwrap();
        assert!(effort_at < hook_at, "{argv:?}");
        assert!(!argv.iter().any(|arg| arg == "-m"), "no model, no -m");
    }

    #[test]
    fn a_codex_effort_is_quoted_as_a_toml_string_and_an_absent_one_adds_nothing() {
        let launch = |effort: Option<&str>| AgentLaunch::Codex {
            start: SessionStart::Create {
                model: None,
                effort: effort.map(str::to_string),
            },
            cwd: PathBuf::from("/work/alpha"),
            autocompact: None,
            mcp: None,
            first_prompt: None,
        };
        let quoted = launch(Some("hi\"gh")).argv("codex");
        assert!(quoted.contains(&"model_reasoning_effort=\"hi\\\"gh\"".to_string()));
        let none = launch(None).argv("codex");
        assert!(
            !none
                .iter()
                .any(|arg| arg.contains("model_reasoning_effort"))
        );
    }

    #[test]
    fn agent_launch_codex_brigade_inserts_notification_then_brigade_overrides_between_model_and_cwd()
     {
        let launch = AgentLaunch::Codex {
            start: SessionStart::Create {
                model: None,
                effort: None,
            },
            cwd: PathBuf::from("/work/alpha"),
            autocompact: None,
            mcp: Some(CodexMcp::Member(CodexBrigade {
                exe: PathBuf::from("/opt/banto/banto"),
                brigade_id: 1,
                token: "worker-1".to_string(),
                role: BrigadeRole::Worker,
                session: None,
                child_args: Vec::new(),
            })),
            first_prompt: None,
        };
        assert_eq!(
            launch.argv("codex"),
            [
                "codex",
                "-c",
                "tui.notifications=[\"approval-requested\",\"async-question\",\"plan-mode-prompt\"]",
                "-c",
                "tui.notification_method=\"bel\"",
                "-c",
                "tui.notification_condition=\"always\"",
                "-c",
                "hooks.SessionStart=[{matcher=\"\",hooks=[{type=\"command\",timeout=600,command=\"/opt/banto/banto _hook\"}]}]",
                "-c",
                "mcp_servers.banto.command=\"/opt/banto/banto\"",
                "-c",
                "mcp_servers.banto.args=[\"_mcp\",\"--brigade\",\"1\",\"--member\",\"worker-1\",\"--role\",\"worker\"]",
                "-c",
                "mcp_servers.banto.default_tools_approval_mode=\"approve\"",
                "-C",
                "/work/alpha",
            ]
            .map(str::to_string)
        );
    }

    #[test]
    fn a_codex_goinkyo_launch_carries_the_hook_the_mcp_server_and_its_approval_bypass() {
        // Under `approval_policy = "never"` an MCP tool that needs approval is
        // denied rather than asked about, and nobody is at a Goinkyo's keyboard
        // to approve one: the override has to ride on this role's launch too.
        let launch = AgentLaunch::Codex {
            start: SessionStart::Create {
                model: None,
                effort: None,
            },
            cwd: PathBuf::from("/work/alpha"),
            autocompact: None,
            mcp: Some(CodexMcp::Member(CodexBrigade {
                exe: PathBuf::from("/opt/banto/banto"),
                brigade_id: 1,
                token: "goinkyo".to_string(),
                role: BrigadeRole::Goinkyo,
                session: None,
                child_args: Vec::new(),
            })),
            first_prompt: None,
        };
        let argv = launch.argv("codex");
        for expected in [
            "mcp_servers.banto.default_tools_approval_mode=\"approve\"",
            "mcp_servers.banto.args=[\"_mcp\",\"--brigade\",\"1\",\"--member\",\"goinkyo\",\"--role\",\"goinkyo\"]",
            "hooks.SessionStart=[{matcher=\"\",hooks=[{type=\"command\",timeout=600,command=\"/opt/banto/banto _hook\"}]}]",
        ] {
            assert!(
                argv.contains(&expected.to_string()),
                "{expected} in {argv:?}"
            );
        }
        assert_eq!(&argv[argv.len() - 2..], ["-C", "/work/alpha"]);
    }

    fn codex_member_launch(start: SessionStart, role: BrigadeRole) -> AgentLaunch {
        AgentLaunch::Codex {
            start,
            cwd: PathBuf::from("/work/alpha"),
            autocompact: None,
            mcp: Some(CodexMcp::Member(CodexBrigade {
                exe: PathBuf::from("/opt/banto/banto"),
                brigade_id: 1,
                token: "member".to_string(),
                role,
                session: None,
                child_args: Vec::new(),
            })),
            first_prompt: None,
        }
    }

    fn create() -> SessionStart {
        SessionStart::Create {
            model: None,
            effort: None,
        }
    }

    /// Whether `argv` carries `-s read-only` and `-a never` as adjacent pairs.
    fn read_only_and_never(argv: &[String]) -> (bool, bool) {
        let has = |flag: &str, value: &str| {
            argv.windows(2)
                .any(|pair| pair[0] == flag && pair[1] == value)
        };
        (has("-s", "read-only"), has("-a", "never"))
    }

    #[test]
    fn a_fresh_codex_goinkyo_is_launched_read_only_with_no_approval_prompts() {
        let argv = codex_member_launch(create(), BrigadeRole::Goinkyo).argv("codex");
        assert_eq!(read_only_and_never(&argv), (true, true), "{argv:?}");
        assert_eq!(&argv[argv.len() - 2..], ["-C", "/work/alpha"]);
    }

    #[test]
    fn a_resumed_codex_goinkyo_is_launched_read_only_with_no_approval_prompts_too() {
        let argv = codex_member_launch(
            SessionStart::Resume("codex-uuid-1".to_string()),
            BrigadeRole::Goinkyo,
        )
        .argv("codex");
        assert_eq!(&argv[..3], ["codex", "resume", "codex-uuid-1"]);
        assert_eq!(read_only_and_never(&argv), (true, true), "{argv:?}");
        assert_eq!(&argv[argv.len() - 2..], ["-C", "/work/alpha"]);
    }

    #[test]
    fn a_codex_planner_is_launched_like_a_codex_goinkyo_on_creation_and_on_resume() {
        for start in [create(), SessionStart::Resume("codex-uuid-1".to_string())] {
            let planner = codex_member_launch(start.clone(), BrigadeRole::Planner).argv("codex");
            assert_eq!(read_only_and_never(&planner), (true, true), "{planner:?}");
            assert_eq!(&planner[planner.len() - 2..], ["-C", "/work/alpha"]);
            // One set of four words, in the Goinkyo's order: a second list built
            // for the Planner could drift from it.
            let goinkyo = codex_member_launch(start, BrigadeRole::Goinkyo).argv("codex");
            let policy = |argv: &[String]| {
                let at = argv.iter().position(|arg| arg == "-s").unwrap();
                argv[at..at + 4].to_vec()
            };
            assert_eq!(policy(&planner), policy(&goinkyo));
        }
    }

    #[test]
    fn a_codex_worker_or_director_carries_neither_sandbox_nor_approval_flags() {
        for role in [BrigadeRole::Worker, BrigadeRole::Director] {
            for start in [create(), SessionStart::Resume("codex-uuid-1".to_string())] {
                let argv = codex_member_launch(start, role).argv("codex");
                assert!(
                    !argv.iter().any(|arg| matches!(
                        arg.as_str(),
                        "-s" | "--sandbox" | "-a" | "--ask-for-approval"
                    )),
                    "{role:?}: {argv:?}"
                );
            }
        }
        // Nor a plain, brigade-less launch.
        let plain = AgentLaunch::Codex {
            start: create(),
            cwd: PathBuf::from("/work/alpha"),
            autocompact: None,
            mcp: None,
            first_prompt: None,
        }
        .argv("codex");
        assert_eq!(read_only_and_never(&plain), (false, false));
    }

    #[test]
    fn agent_launch_codex_without_a_brigade_still_carries_the_three_notification_overrides() {
        // The case that does not exist today: an ordinary (non-brigade)
        // Codex launch used to emit no `-c` at all. It must now carry
        // exactly the three notification overrides, and nothing else that
        // brigade context would have added (no hook, no MCP server).
        let launch = AgentLaunch::Codex {
            start: SessionStart::Resume("codex-uuid-1".to_string()),
            cwd: PathBuf::from("/work/alpha"),
            autocompact: None,
            mcp: None,
            first_prompt: None,
        };
        let argv = launch.argv("codex");
        assert_eq!(
            argv.iter().filter(|arg| arg.as_str() == "-c").count(),
            3,
            "expected exactly the three notification overrides: {argv:?}"
        );
        for value in NOTIFICATION_OVERRIDES {
            assert!(
                argv.contains(&value.to_string()),
                "missing {value:?} in {argv:?}"
            );
        }
        assert!(!argv.iter().any(|arg| arg.contains("mcp_servers")));
        assert!(!argv.iter().any(|arg| arg.contains("hooks.SessionStart")));
    }

    #[test]
    fn codex_brigade_overrides_normalize_a_windows_exe_path_to_forward_slashes() {
        // Pins the exact `-c` text, not just "it round-trips": hook trust
        // is a hash of overrides()[0], so this string's shape must not
        // drift by even a byte once it lands (see
        // `session_start_hook_override`'s doc).
        let brigade = CodexBrigade {
            exe: PathBuf::from(r#"C:\Users\me\banto-dogfood\banto.exe"#),
            brigade_id: 1,
            token: "director".to_string(),
            role: BrigadeRole::Director,
            session: None,
            child_args: Vec::new(),
        };
        let overrides = brigade.overrides();
        assert_eq!(
            overrides[0],
            r#"hooks.SessionStart=[{matcher="",hooks=[{type="command",timeout=600,command="C:/Users/me/banto-dogfood/banto.exe _hook"}]}]"#
        );
        assert_eq!(
            overrides[1],
            r#"mcp_servers.banto.command="C:/Users/me/banto-dogfood/banto.exe""#
        );
    }

    #[test]
    fn codex_brigade_omits_the_hook_override_when_the_exe_path_contains_a_space() {
        // The measured failure mode this guards: quoting doesn't save a
        // spaced path either (see `hook_command_is_launchable`'s doc) — the
        // only fix left is to never emit a hook `-c` that can never fire.
        // The MCP overrides still go out: those aren't split on whitespace
        // by Codex, so the space is no obstacle for them.
        let brigade = CodexBrigade {
            exe: PathBuf::from(r#"C:\Program Files\banto\banto.exe"#),
            brigade_id: 1,
            token: "director".to_string(),
            role: BrigadeRole::Director,
            session: None,
            child_args: Vec::new(),
        };
        let overrides = brigade.overrides();
        assert_eq!(overrides.len(), 3);
        assert!(!overrides.iter().any(|o| o.contains("SessionStart")));
        assert_eq!(
            overrides[0],
            r#"mcp_servers.banto.command="C:/Program Files/banto/banto.exe""#
        );
    }

    #[test]
    fn toml_basic_string_escapes_backslash_before_quote_not_after() {
        // A literal `"` must become `\"`, not `\\"` — proves the two
        // replace passes run in the order the doc promises.
        assert_eq!(toml_basic_string(r#"a"b"#), r#"a\"b"#);
        assert_eq!(toml_basic_string(r"a\b"), r"a\\b");
    }

    #[test]
    fn codex_brigade_hook_and_mcp_command_overrides_are_identical_across_members() {
        // Hook trust is a hash of overrides()[0]'s exact text (see its own
        // doc) — it must not vary with brigade id, token, role, or session,
        // or every member drops back to untrusted with no warning at all.
        let director = CodexBrigade {
            exe: PathBuf::from("/opt/banto/banto"),
            brigade_id: 1,
            token: "director".to_string(),
            role: BrigadeRole::Director,
            session: Some("dir-session".to_string()),
            child_args: Vec::new(),
        };
        let worker = CodexBrigade {
            exe: PathBuf::from("/opt/banto/banto"),
            brigade_id: 7,
            token: "worker-1".to_string(),
            role: BrigadeRole::Worker,
            session: None,
            child_args: Vec::new(),
        };
        assert_eq!(director.overrides()[0], worker.overrides()[0]);
        // The MCP `command` override shares the same reasoning, even though
        // it isn't hash-gated.
        assert_eq!(director.overrides()[1], worker.overrides()[1]);
        // The identity-carrying `args` override, and only that one, differs.
        assert_ne!(director.overrides()[2], worker.overrides()[2]);
        assert_eq!(director.overrides()[3], worker.overrides()[3]);
    }

    #[test]
    fn codex_brigade_mcp_args_include_session_only_when_known() {
        let without_session = CodexBrigade {
            exe: PathBuf::from("/opt/banto/banto"),
            brigade_id: 1,
            token: "worker-1".to_string(),
            role: BrigadeRole::Worker,
            session: None,
            child_args: Vec::new(),
        };
        let with_session = CodexBrigade {
            session: Some("w1-session".to_string()),
            ..without_session.clone()
        };
        assert_eq!(
            without_session.overrides()[2],
            "mcp_servers.banto.args=[\"_mcp\",\"--brigade\",\"1\",\"--member\",\"worker-1\",\"--role\",\"worker\"]"
        );
        assert_eq!(
            with_session.overrides()[2],
            "mcp_servers.banto.args=[\"_mcp\",\"--brigade\",\"1\",\"--member\",\"worker-1\",\"--role\",\"worker\",\"--session\",\"w1-session\"]"
        );
    }

    #[test]
    fn agent_binary_falls_back_to_the_bare_name_when_unset() {
        let binaries = AgentBinaries::default();
        assert_eq!(agent_binary(AgentKind::ClaudeCode, &binaries), "claude");
        assert_eq!(agent_binary(AgentKind::Codex, &binaries), "codex");
    }

    #[test]
    fn agent_binary_uses_the_configured_override_when_set() {
        let binaries = AgentBinaries {
            claude: None,
            codex: Some(PathBuf::from("C:/tools/codex.exe")),
            agy: None,
        };
        assert_eq!(agent_binary(AgentKind::ClaudeCode, &binaries), "claude");
        assert_eq!(
            agent_binary(AgentKind::Codex, &binaries),
            "C:/tools/codex.exe"
        );
    }

    #[test]
    fn a_configured_binary_is_the_launchs_argv0() {
        let binaries = AgentBinaries {
            claude: None,
            codex: Some(PathBuf::from("C:/tools/codex.exe")),
            agy: None,
        };
        let launch = AgentLaunch::Codex {
            start: SessionStart::Resume("codex-uuid-1".to_string()),
            cwd: PathBuf::from("/work/alpha"),
            autocompact: None,
            mcp: None,
            first_prompt: None,
        };
        let argv = launch.argv(&agent_binary(AgentKind::Codex, &binaries));
        // The configured Codex binary, not the bare "codex" default.
        assert_eq!(argv[0], "C:/tools/codex.exe");
        assert_eq!(argv[1], "resume");
    }

    fn parent_args() -> Vec<String> {
        vec![
            "--parent-config".to_string(),
            "/my config/banto.toml".to_string(),
            "--db-path".to_string(),
            r"C:\Users\me\My Data\banto.db".to_string(),
        ]
    }

    #[test]
    fn a_codex_members_mcp_server_gets_the_parents_resolution_and_its_hook_is_unchanged() {
        let plain = CodexBrigade {
            exe: PathBuf::from("/opt/banto/banto"),
            brigade_id: 1,
            token: "worker-1".to_string(),
            role: BrigadeRole::Worker,
            session: None,
            child_args: Vec::new(),
        };
        let handed = CodexBrigade {
            child_args: parent_args(),
            ..plain.clone()
        };
        // Codex trusts the hook by a hash of this exact string: it must not depend
        // on anything the parent hands over.
        assert_eq!(handed.overrides()[0], plain.overrides()[0]);
        assert_eq!(handed.overrides()[1], plain.overrides()[1]);
        let args = handed.overrides()[2].clone();
        let rhs = args.strip_prefix("mcp_servers.banto.args=").unwrap();
        let parsed: toml::Table = toml::from_str(&format!("args = {rhs}")).unwrap();
        let args: Vec<&str> = parsed["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|arg| arg.as_str().unwrap())
            .collect();
        // Every value comes back whole and byte for byte, backslashes and spaces
        // included, and the server's own flags follow.
        assert_eq!(
            args[..5],
            [
                "_mcp",
                "--parent-config",
                "/my config/banto.toml",
                "--db-path",
                r"C:\Users\me\My Data\banto.db"
            ]
        );
        assert_eq!(
            args[5..],
            ["--brigade", "1", "--member", "worker-1", "--role", "worker"]
        );
    }

    // --- first_prompt -------------------------------------------------------

    const FIRST_PROMPT: &str = "[banto] This pane just started as a brigade member.";

    fn claude_with_prompt(start: SessionStart, prompt: Option<&str>) -> AgentLaunch {
        AgentLaunch::Claude {
            start,
            permission_mode: Some("auto".to_string()),
            disallowed_tools: Some("Bash,Edit".to_string()),
            autocompact: None,
            append_system_prompt: Some("brief".to_string()),
            planner: None,
            settings: None,
            mcp_config: Some(ClaudeMcp {
                config: PathBuf::from("C:/data/banto/mcp/1-goinkyo.json"),
                member: true,
                memory: None,
            }),
            first_prompt: prompt.map(str::to_string),
        }
    }

    /// Measured on a real `claude` with the real argv shape: a prompt straight
    /// after `--mcp-config <path>` is refused ("was read as a value of
    /// --mcp-config, not as a prompt"), while `--` after every flag starts the
    /// first turn with exactly that text.
    #[test]
    fn a_created_claude_session_gets_its_first_prompt_after_a_double_dash_behind_every_flag() {
        let argv = claude_with_prompt(create(), Some(FIRST_PROMPT)).argv("claude");
        assert_eq!(&argv[argv.len() - 2..], ["--", FIRST_PROMPT]);
        // Nothing else moved: the flags the prompt must not be mistaken for
        // a value of still come before it.
        let config = argv.iter().position(|arg| arg == "--mcp-config").unwrap();
        assert_eq!(argv[config + 1], "C:/data/banto/mcp/1-goinkyo.json");
        assert_eq!(config + 2, argv.len() - 2);
    }

    #[test]
    fn the_settings_file_comes_right_before_the_mcp_config_and_before_the_first_prompt() {
        let mut launch = claude_with_prompt(create(), Some(FIRST_PROMPT));
        let AgentLaunch::Claude { settings, .. } = &mut launch else {
            unreachable!();
        };
        *settings = Some(PathBuf::from("C:/data/banto/mcp/1-worker-1.settings.json"));
        let argv = launch.argv("claude");
        let at = argv.iter().position(|arg| arg == "--settings").unwrap();
        assert_eq!(argv[at + 1], "C:/data/banto/mcp/1-worker-1.settings.json");
        assert_eq!(argv[at + 2], "--mcp-config");
        assert_eq!(&argv[argv.len() - 2..], ["--", FIRST_PROMPT]);
        // A resume carries it too: the gate is the member's, not the session's.
        let mut resume = claude_with_prompt(SessionStart::Resume("sess-1".to_string()), None);
        let AgentLaunch::Claude { settings, .. } = &mut resume else {
            unreachable!();
        };
        *settings = Some(PathBuf::from("/s.json"));
        assert!(
            resume
                .argv("claude")
                .windows(2)
                .any(|w| w == ["--settings", "/s.json"])
        );
    }

    #[test]
    fn a_launch_without_a_settings_file_has_no_settings_flag() {
        let argv = claude_with_prompt(create(), Some(FIRST_PROMPT)).argv("claude");
        assert!(!argv.iter().any(|arg| arg == "--settings"));
    }

    #[test]
    fn a_resumed_claude_session_never_gets_a_first_prompt() {
        let resume = SessionStart::Resume("sess-1".to_string());
        let with = claude_with_prompt(resume.clone(), Some(FIRST_PROMPT)).argv("claude");
        let without = claude_with_prompt(resume, None).argv("claude");
        assert_eq!(with, without);
        assert!(!with.iter().any(|arg| arg == "--" || arg == FIRST_PROMPT));
    }

    #[test]
    fn a_created_claude_session_without_a_first_prompt_has_no_double_dash() {
        let argv = claude_with_prompt(create(), None).argv("claude");
        assert!(!argv.iter().any(|arg| arg == "--"));
    }

    #[test]
    fn a_created_codex_session_gets_its_first_prompt_last_after_its_directory() {
        let mut launch = codex_member_launch(create(), BrigadeRole::Worker);
        let AgentLaunch::Codex { first_prompt, .. } = &mut launch else {
            unreachable!();
        };
        *first_prompt = Some(FIRST_PROMPT.to_string());
        let argv = launch.argv("codex");
        assert_eq!(&argv[argv.len() - 3..], ["-C", "/work/alpha", FIRST_PROMPT]);
    }

    #[test]
    fn a_created_codex_goinkyo_keeps_its_read_only_policy_before_the_prompt() {
        let mut launch = codex_member_launch(create(), BrigadeRole::Goinkyo);
        let AgentLaunch::Codex { first_prompt, .. } = &mut launch else {
            unreachable!();
        };
        *first_prompt = Some(FIRST_PROMPT.to_string());
        let argv = launch.argv("codex");
        assert_eq!(&argv[argv.len() - 3..], ["-C", "/work/alpha", FIRST_PROMPT]);
        assert_eq!(read_only_and_never(&argv), (true, true), "{argv:?}");
    }

    #[test]
    fn a_resumed_codex_session_never_gets_a_first_prompt() {
        let resume = SessionStart::Resume("sess-1".to_string());
        let mut with = codex_member_launch(resume.clone(), BrigadeRole::Worker);
        let AgentLaunch::Codex { first_prompt, .. } = &mut with else {
            unreachable!();
        };
        *first_prompt = Some(FIRST_PROMPT.to_string());
        let without = codex_member_launch(resume, BrigadeRole::Worker);
        assert_eq!(with.argv("codex"), without.argv("codex"));
    }

    fn planner_launch(start: SessionStart, tools: Option<&str>) -> AgentLaunch {
        AgentLaunch::Claude {
            start,
            permission_mode: Some("auto".to_string()),
            disallowed_tools: None,
            autocompact: None,
            append_system_prompt: None,
            planner: Some(PlannerLaunch {
                system_prompt_file: PathBuf::from("/data/planner/1-prompt.md"),
                tools: tools.map(str::to_string),
            }),
            settings: Some(PathBuf::from("/data/hooks/1-planner.json")),
            mcp_config: Some(ClaudeMcp {
                config: PathBuf::from("/data/mcp/1-planner.json"),
                member: true,
                memory: None,
            }),
            first_prompt: None,
        }
    }

    #[test]
    fn the_memory_tools_a_claude_launch_may_call_are_one_argument_with_a_flag_behind_it() {
        for (role, allowed) in [
            (BrigadeRole::Director, "mcp__banto__memory_*"),
            (
                BrigadeRole::Planner,
                "mcp__banto__memory_list,mcp__banto__memory_search,mcp__banto__memory_read",
            ),
            (
                BrigadeRole::Goinkyo,
                "mcp__banto__memory_list,mcp__banto__memory_search,mcp__banto__memory_read",
            ),
        ] {
            let mut launch = planner_launch(SessionStart::Resume("s1".to_string()), Some("Read"));
            let AgentLaunch::Claude { mcp_config, .. } = &mut launch else {
                unreachable!();
            };
            mcp_config.as_mut().unwrap().memory = Some(MemoryAccess::of(role));
            let argv = launch.argv("claude");
            let at = argv.iter().position(|arg| arg == "--allowedTools").unwrap();
            assert_eq!(argv[at + 1], allowed);
            assert!(argv[at + 2].starts_with("--"), "{argv:?}");
            // The Planner's own set of built-in tools is left as it was.
            assert!(argv.windows(2).any(|pair| pair == ["--tools", "Read"]));
            assert!(argv.iter().any(|arg| arg == "--strict-mcp-config"));
        }
    }

    #[test]
    fn a_created_planner_carries_its_prompt_file_tools_and_first_prompt_in_the_fixed_order() {
        let mut launch = planner_launch(
            SessionStart::Create {
                model: Some("opus".to_string()),
                effort: Some("xhigh".to_string()),
            },
            Some("Read,Grep,Glob"),
        );
        let AgentLaunch::Claude { first_prompt, .. } = &mut launch else {
            unreachable!();
        };
        *first_prompt = Some("Start.".to_string());
        assert_eq!(
            launch.argv("claude"),
            [
                "claude",
                "--model",
                "opus",
                "--effort",
                "xhigh",
                "--permission-mode",
                "auto",
                "--system-prompt-file",
                "/data/planner/1-prompt.md",
                "--tools",
                "Read,Grep,Glob",
                "--settings",
                "/data/hooks/1-planner.json",
                "--mcp-config",
                "/data/mcp/1-planner.json",
                "--strict-mcp-config",
                "--no-chrome",
                "--",
                "Start.",
            ]
            .map(str::to_string)
        );
    }

    #[test]
    fn a_resumed_planner_turns_the_recorded_prompt_off_and_has_no_first_prompt() {
        let launch = planner_launch(
            SessionStart::Resume("sess-1".to_string()),
            Some("Read,Grep,Glob"),
        );
        assert_eq!(
            launch.argv("claude"),
            [
                "claude",
                "--resume",
                "sess-1",
                "--permission-mode",
                "auto",
                "--system-prompt-file",
                "/data/planner/1-prompt.md",
                "--tools",
                "Read,Grep,Glob",
                "--system-prompt-snapshot",
                "off",
                "--settings",
                "/data/hooks/1-planner.json",
                "--mcp-config",
                "/data/mcp/1-planner.json",
                "--strict-mcp-config",
                "--no-chrome",
            ]
            .map(str::to_string)
        );
    }

    #[test]
    fn a_planner_never_carries_the_flags_that_belong_to_other_roles() {
        for start in [
            SessionStart::Resume("sess-1".to_string()),
            SessionStart::Create {
                model: None,
                effort: None,
            },
        ] {
            let argv = planner_launch(start, Some("Read")).argv("claude");
            for flag in [
                "--append-system-prompt",
                "--autocompact",
                "--disallowedTools",
            ] {
                assert!(!argv.iter().any(|a| a == flag), "{flag} in {argv:?}");
            }
        }
    }

    #[test]
    fn a_planner_with_an_empty_tool_list_passes_no_tools_flag() {
        let argv = planner_launch(SessionStart::Resume("s".to_string()), None).argv("claude");
        assert!(!argv.iter().any(|a| a == "--tools"), "{argv:?}");
        assert!(argv.iter().any(|a| a == "--system-prompt-file"));
    }

    fn agy_session(id: &str) -> SessionToOpen {
        SessionToOpen {
            agent: AgentKind::Agy,
            ..SessionToOpen {
                id: id.to_string(),
                ..session()
            }
        }
    }

    #[test]
    fn an_agy_conversation_is_taken_as_open_only_on_a_positive_presence_reading() {
        use banto_io::agy_presence::PresenceReading;
        let probe = MockProbe::with_alive(&[]);
        let home = AgyHome::new(PathBuf::from("/agy"));
        for (reading, open) in [
            (PresenceReading::Open, true),
            (PresenceReading::NotOpen, false),
            // The Plan's rule, the direction Codex's check leans too: a probe that
            // could not tell does not forbid a resume.
            (PresenceReading::Undeterminable, false),
        ] {
            let presence = StatedPresence(reading);
            let ctx = OpenContext {
                agy_home: Some(&home),
                presence: &presence,
                ..test_ctx(&probe, &[])
            };
            assert_eq!(is_live(&agy_session("conv-1"), &ctx), open, "{reading:?}");
        }
    }

    #[test]
    fn an_agy_conversation_is_not_open_without_a_home_to_look_in() {
        let probe = MockProbe::with_alive(&[]);
        let presence = StatedPresence(banto_io::agy_presence::PresenceReading::Open);
        let ctx = OpenContext {
            presence: &presence,
            ..test_ctx(&probe, &[])
        };
        assert!(ctx.agy_home.is_none());
        assert!(!is_live(&agy_session("conv-1"), &ctx));
    }

    #[test]
    fn an_agy_id_that_is_not_one_file_name_is_never_read_as_open() {
        // The id reaches a path under agy's home, so one that would leave the
        // presence directory is not probed at all, whatever the probe says.
        let probe = MockProbe::with_alive(&[]);
        let home = AgyHome::new(PathBuf::from("/agy"));
        let presence = StatedPresence(banto_io::agy_presence::PresenceReading::Open);
        let ctx = OpenContext {
            agy_home: Some(&home),
            presence: &presence,
            ..test_ctx(&probe, &[])
        };
        for id in ["../other", "a/b", ""] {
            assert!(!is_live(&agy_session(id), &ctx), "{id:?}");
        }
    }

    #[test]
    fn an_agy_resume_is_the_binary_and_the_conversation_and_nothing_else() {
        let launch = AgentLaunch::Agy {
            conversation: Some("conv-1".to_string()),
            mcp: None,
        };
        assert_eq!(
            launch.argv("agy"),
            ["agy", "--conversation", "conv-1"].map(str::to_string)
        );
    }

    #[test]
    fn an_agy_director_adds_the_allow_rule_and_its_variables_and_still_no_prompt() {
        let director = AgyDirector {
            start: None,
            read_only: false,
            env: vec![(
                "BANTO_AGY_MCP".to_string(),
                "\"C:\\b.exe\" _agy_mcp".to_string(),
            )],
        };
        let launch = AgentLaunch::Agy {
            conversation: Some("conv-1".to_string()),
            mcp: Some(AgyMcp::Member(director)),
        };
        assert_eq!(
            launch.argv("agy"),
            [
                "agy",
                "--settings",
                r#"{"permissions":{"allow":["mcp(banto/*)"]}}"#,
                "--conversation",
                "conv-1",
            ]
            .map(str::to_string)
        );
        let argv = launch.argv("agy");
        assert!(!argv.iter().any(|arg| arg == "-i"), "{argv:?}");
        let env = launch.env();
        assert!(env.contains(&("AGY_CLI_OSC7501".to_string(), "on".to_string())));
        assert!(env.contains(&(
            "BANTO_AGY_MCP".to_string(),
            "\"C:\\b.exe\" _agy_mcp".to_string()
        )));
    }

    #[test]
    fn an_agy_worker_gets_a_prompt_and_choices_only_on_creation() {
        let member = AgyDirector {
            env: vec![],
            read_only: false,
            start: Some(AgyMemberStart {
                first_prompt: AGY_WORKER_FIRST_PROMPT,
                model: Some("model-x".to_string()),
                effort: Some("high".to_string()),
                mode: Some("auto".to_string()),
            }),
        };
        let create = AgentLaunch::Agy {
            conversation: None,
            mcp: Some(AgyMcp::Member(member.clone())),
        };
        assert_eq!(
            create.argv("agy"),
            [
                "agy",
                "-i",
                AGY_WORKER_FIRST_PROMPT,
                "--mode",
                "auto",
                "--model",
                "model-x",
                "--effort",
                "high",
                "--settings",
                r#"{"permissions":{"allow":["mcp(banto/*)"]}}"#
            ]
        );
        let resume = AgentLaunch::Agy {
            conversation: Some("conversation".to_string()),
            mcp: Some(AgyMcp::Member(member)),
        };
        assert_eq!(
            resume.argv("agy"),
            [
                "agy",
                "--settings",
                r#"{"permissions":{"allow":["mcp(banto/*)"]}}"#,
                "--conversation",
                "conversation"
            ]
        );
    }

    #[test]
    fn every_agy_first_prompt_is_one_ascii_argument_without_a_quote_and_only_a_director_has_none() {
        assert_eq!(agy_first_prompt(BrigadeRole::Director), None);
        let prompts: Vec<&str> = [
            BrigadeRole::Worker,
            BrigadeRole::Goinkyo,
            BrigadeRole::Planner,
        ]
        .into_iter()
        .map(|role| agy_first_prompt(role).unwrap())
        .collect();
        for prompt in &prompts {
            assert!(prompt.is_ascii(), "{prompt}");
            assert!(!prompt.contains(['"', '\'']), "{prompt}");
            assert!(!prompt.contains(['\n', '\r']), "{prompt}");
        }
        // One line per role: the two advisers name their request file, and no
        // two roles share one.
        let unique: std::collections::BTreeSet<_> = prompts.iter().collect();
        assert_eq!(unique.len(), 3);
        assert!(AGY_GOINKYO_FIRST_PROMPT.contains("request file"));
        assert!(AGY_PLANNER_FIRST_PROMPT.contains("request file"));
    }

    #[test]
    fn an_agy_goinkyo_and_planner_are_created_read_only_and_resumed_with_the_deny_and_nothing_else()
    {
        let deny = r#"{"permissions":{"allow":["mcp(banto/*)"],"deny":["write_file(*)"]}}"#;
        for (prompt, model) in [
            (AGY_GOINKYO_FIRST_PROMPT, Some("gemini-4-neon-high")),
            (AGY_PLANNER_FIRST_PROMPT, None),
        ] {
            let member = AgyDirector {
                env: vec![],
                read_only: true,
                start: Some(AgyMemberStart {
                    first_prompt: prompt,
                    model: model.map(str::to_string),
                    effort: None,
                    mode: Some(AGY_ADVISER_MODE.to_string()),
                }),
            };
            let create = AgentLaunch::Agy {
                conversation: None,
                mcp: Some(AgyMcp::Member(member.clone())),
            };
            let mut expected = vec!["agy", "-i", prompt, "--mode", "auto"];
            if let Some(model) = model {
                expected.extend(["--model", model]);
            }
            expected.extend(["--settings", deny]);
            assert_eq!(create.argv("agy"), expected);
            // A resume: the deny again, which agy does not keep, and no first
            // line, no mode and no model.
            let resume = AgentLaunch::Agy {
                conversation: Some("conv-9".to_string()),
                mcp: Some(AgyMcp::Member(member)),
            };
            assert_eq!(
                resume.argv("agy"),
                ["agy", "--settings", deny, "--conversation", "conv-9"]
            );
        }
    }

    #[test]
    fn a_new_agy_conversation_is_the_bare_binary_with_the_same_environment() {
        let new = AgentLaunch::Agy {
            conversation: None,
            mcp: None,
        };
        assert_eq!(new.argv("agy"), ["agy"].map(str::to_string));
        let resume = AgentLaunch::Agy {
            conversation: Some("conv-1".to_string()),
            mcp: None,
        };
        assert_eq!(new.env(), resume.env());
        assert!(!new.env().is_empty());
    }

    #[test]
    fn only_an_agy_launch_asks_for_osc_7501_and_neither_name_is_stripped() {
        let env = AgentLaunch::Agy {
            conversation: Some("conv-1".to_string()),
            mcp: None,
        }
        .env();
        assert_eq!(
            env,
            [
                ("AGY_CLI_OSC7501".to_string(), "on".to_string()),
                ("AGY_CLI_OSC7501_MESSAGES".to_string(), "brief".to_string()),
            ]
        );
        for (name, _) in &env {
            assert!(
                !banto_io::pty::STRIPPED_CHILD_ENV_VARS.contains(&name.as_str()),
                "{name} would be removed from the child's environment"
            );
        }
        assert!(
            every_claude_flag(SessionStart::Resume("s".to_string()))
                .env()
                .is_empty()
        );
        let codex = AgentLaunch::Codex {
            start: SessionStart::Resume("s".to_string()),
            cwd: PathBuf::from("/w"),
            autocompact: None,
            mcp: None,
            first_prompt: None,
        };
        assert!(codex.env().is_empty());
    }

    #[test]
    fn a_launch_without_the_planner_slot_is_what_it_always_was() {
        let launch = every_claude_flag(SessionStart::Resume("sess-1".to_string()));
        let argv = launch.argv("claude");
        for flag in [
            "--system-prompt-file",
            "--tools",
            "--strict-mcp-config",
            "--no-chrome",
        ] {
            assert!(!argv.iter().any(|a| a == flag), "{flag} in {argv:?}");
        }
    }
}
