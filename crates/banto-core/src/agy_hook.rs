//! What banto hands an agy brigade member, and what its hooks answer: the pure
//! half of `banto _agy_hook` and `banto _agy_mcp` (the processes, the store and
//! the environment are `crate`'s counterpart in the `banto` binary, `agy_hook`).
//!
//! agy is given no executable of banto's. The MCP server and the hooks are
//! installed once, in agy's own home (`banto agy install`), as two fixed commands
//! that call a variable and do nothing without it. Which shell runs them is the
//! platform's ([`AgyShell`]); on Windows:
//!
//! - the MCP server: `cmd /d /c if defined BANTO_AGY_MCP %BANTO_AGY_MCP%`;
//! - the hooks: the plugin's `scripts\hook.cmd`, which calls `%BANTO_AGY_HOOK%`.
//!
//! banto puts the two variables into the environment of the agy panes it starts
//! ([`pane_env`]). The registration therefore never names banto's executable: it
//! survives the executable moving or this build changing what the subcommands
//! do. On Windows each variable holds a whole command line, `"<exe>" <hidden
//! subcommand>`, and what runs through `cmd` is one quoted path; with `sh` each
//! holds the path alone, and the script that reads it carries the subcommand and
//! the quoting. An agy that banto did not start (a terminal of the operator's own,
//! the Antigravity IDE) has neither variable, and both commands end at once having
//! done nothing.
//!
//! The variables belong to the pane's process, not to a conversation, and the
//! hooks also run inside sub-agents and after the pane has moved to another
//! conversation. A Director pane carries the id of the conversation it opened
//! ([`ENV_AGY_CONVERSATION`]), and its hook answers only for that conversation.
//! A Worker, Goinkyo or Planner hook ([`BrigadeRole::waits_in_agy_hook`]) instead
//! requires the root conversation and binds its id to the pane launch; a resumed
//! one must also match the id carried by its pane.
//! These checks keep sub-agents from being treated as the brigade member.
//!
//! The briefing and the "mail is waiting" line go in as `systemMessage` steps,
//! which agy keeps in the conversation's history for every later turn. Said on
//! every call they would pile up, so each is said once, and what that means
//! differs:
//!
//! - the briefing is judged once per launch of the pane. `PreInvocation` fires on
//!   every model call, and a briefing compared on each of them would go into the
//!   history again whenever the roster changed (a Worker added, a consultation, a
//!   Planner opening). The pane's launch time ([`ENV_AGY_LAUNCHED_AT_MS`]) is
//!   compared with when the member was last briefed ([`briefing_due`]); the
//!   briefing is rendered, and compared with what was said last, only when it has
//!   not been judged since. The same conversation and the same text only move the
//!   time on; anything else is said and recorded;
//! - the line is said once per unread bundle: while the newest unread message is
//!   past the last one it was said for ([`HookMarks::nudged_id`]). That mark is
//!   the member's, not the conversation's: a cursor that only moves forward.
//!
//! Where the marks are kept is the shell's; this module turns the marks it was
//! given into what to write.

use std::path::Path;

use serde_json::{Value, json};

use crate::engine::RELAY_NUDGE_LINE;
use crate::model::BrigadeRole;

/// The variable holding the MCP command line, set in the environment of the agy
/// panes banto starts. The name is part of what `banto agy install` registers, so
/// it cannot change without every installed registration going stale.
pub const ENV_AGY_MCP: &str = "BANTO_AGY_MCP";
/// The variable holding the hook command line; read by the plugin's `hook.cmd`.
/// Fixed for the same reason as [`ENV_AGY_MCP`].
pub const ENV_AGY_HOOK: &str = "BANTO_AGY_HOOK";
/// The id of the conversation the pane opened, which the hooks compare with the
/// one agy sends on their stdin.
pub const ENV_AGY_CONVERSATION: &str = "BANTO_AGY_CONVERSATION";
/// When the pane was started, in milliseconds since the Unix epoch. The briefing
/// is judged once per launch, and this is what "this launch" is compared with:
/// `briefed_at_ms >= launched_at`.
pub const ENV_AGY_LAUNCHED_AT_MS: &str = "BANTO_AGY_LAUNCHED_AT_MS";

/// The name `banto agy install` registers the MCP server under, which is what the
/// tool names agy shows and what an allow rule has to name.
pub const MCP_SERVER_NAME: &str = "banto";

/// The `--settings` value of every agy pane banto starts as a Brigade member:
/// allow rules for every tool of banto's MCP server, which is what keeps agy from
/// asking the operator to approve each `call_mcp_tool`. Measured on an eager tool:
/// without the rule an approval screen appeared, with it none did; a lazy call
/// without the rule was not measured (`docs/requirements/agy-data-sources-observed-2026-12-08.md`,
/// "Hooks, injected steps and tool approval"). That measurement passed the same
/// JSON as a file path; given inline, as this is, it was not measured there. Only
/// for this session and never saved, as `agy --help` says of the flag. Compact
/// JSON, so that the one argument holds no space for a launcher to split on.
pub fn allow_settings() -> String {
    json!({"permissions": {"allow": [format!("mcp({MCP_SERVER_NAME}/*)")]}}).to_string()
}

/// The `--settings` value of an agy Goinkyo and an agy Planner: [`allow_settings`]
/// and a deny of `write_file`, which measured as refusing `edit_file` too, and a
/// write by a `self` subagent the pane started. One value for both roles, passed on a creation and on every
/// resume, because agy keeps `--settings` for the run only. The shell stays
/// allowed, for searching the code, so this is a deterrent and not a guarantee: a
/// redirect in a shell command writes, and a write tool agy adds or renames
/// later is not named here.
pub fn read_only_settings() -> String {
    json!({"permissions": {
        "allow": [format!("mcp({MCP_SERVER_NAME}/*)")],
        "deny": ["write_file(*)"],
    }})
    .to_string()
}

/// The hidden subcommand [`ENV_AGY_HOOK`] runs. Not `_hook`: that one takes no
/// argument, forever, because Codex trusts a hook by hashing its command string
/// (`crate::hook` of the binary), and an agy hook has nothing to be consistent
/// with.
pub const SUBCOMMAND_HOOK: &str = "_agy_hook";
/// The hidden subcommand [`ENV_AGY_MCP`] runs: the same MCP server as `_mcp`, with
/// its identity read from the environment instead of its arguments, because the
/// registered command can carry none.
pub const SUBCOMMAND_MCP: &str = "_agy_mcp";

/// The shell that runs banto's two fixed commands, which agy starts without one of
/// its own (measured: the registered server's parent is agy itself, and a hook's
/// command line is read by the shell the platform has). It decides every text banto
/// writes into agy's home, so each is a function of it and both are tested on every
/// platform: gating the I/O, not the logic (`AGENTS.md`, invariant 5).
///
/// A registration or a plugin banto wrote in one form is still banto's when it is
/// read in the other (a `~/.gemini` kept in sync between a Windows and a macOS
/// machine), and is only not current there
/// ([`crate::agy_install::classify_registration`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgyShell {
    /// `cmd.exe`. Every text for it is the one the first Windows release wrote.
    Cmd,
    /// POSIX `sh`: `/bin/sh -c '...'` for the MCP server and `/bin/sh
    /// scripts/hook.sh` for the hooks. The hook is run through `sh` and not by its
    /// own name so that nothing depends on an execute bit or a shebang, which a
    /// sync or a backup tool can drop.
    Sh,
}

impl AgyShell {
    /// The hook script's file name under the plugin's `scripts/`.
    pub fn hook_script_name(self) -> &'static str {
        match self {
            AgyShell::Cmd => "hook.cmd",
            AgyShell::Sh => "hook.sh",
        }
    }

    /// The hook script's content.
    pub fn hook_script(self) -> &'static str {
        match self {
            AgyShell::Cmd => HOOK_CMD,
            AgyShell::Sh => HOOK_SH,
        }
    }

    /// `hooks.json`'s content.
    pub fn hooks_json(self) -> &'static str {
        match self {
            AgyShell::Cmd => HOOKS_JSON,
            AgyShell::Sh => HOOKS_JSON_SH,
        }
    }

    /// The value of a pane variable that runs `subcommand` of the executable at
    /// `exe`, or `None` for a path that cannot be carried. With `cmd` it is the
    /// whole command line ([`command_line`]); with `sh` the path alone, because the
    /// scripts name the subcommand and quote the variable, and nothing is ever
    /// evaluated, so the only paths refused are the empty one and one that is not
    /// UTF-8 (an environment variable of banto's is text).
    pub fn variable_value(self, exe: &Path, subcommand: &str) -> Option<String> {
        match self {
            AgyShell::Cmd => command_line(exe, subcommand),
            AgyShell::Sh => exe
                .to_str()
                .filter(|exe| !exe.is_empty())
                .map(str::to_string),
        }
    }
}

/// `"<exe>" <subcommand>`, the value of a pane variable. `None` for an executable
/// path that cannot be carried through `cmd`: not UTF-8, or holding a double quote
/// or a control character, which no Windows path does and which would end the
/// quoting early.
///
/// The quotes are in the value and not in the registration: `cmd /d /c "%V%" arg`
/// breaks on a space in the path, while `cmd /d /c %V%` with the quotes inside
/// `V` runs a path holding spaces, parentheses and `&` (measured 2026-12-10 from a
/// shell with a copy of `whoami.exe` in a directory named `q t(x)&y`; the same
/// path in `V` without the quotes fails at the first space. Not measured through
/// agy's own spawn of the registered command).
pub fn command_line(exe: &Path, subcommand: &str) -> Option<String> {
    let exe = exe.to_str()?;
    if exe.is_empty() || exe.chars().any(|c| c == '"' || c.is_control()) {
        return None;
    }
    Some(format!("\"{exe}\" {subcommand}"))
}

/// The variables an agy pane is started with so its MCP server and hooks find
/// banto: the two commands ([`AgyShell::variable_value`]), the conversation it opens and when it was
/// started. An empty conversation is omitted for a fresh Worker. `None` means
/// the executable or conversation id cannot be carried.
pub fn pane_env(
    shell: AgyShell,
    exe: &Path,
    conversation: &str,
    launched_at_ms: i64,
) -> Option<Vec<(String, String)>> {
    if conversation.chars().any(char::is_control) {
        return None;
    }
    let mut env = vec![
        (
            ENV_AGY_HOOK.to_string(),
            shell.variable_value(exe, SUBCOMMAND_HOOK)?,
        ),
        (
            ENV_AGY_MCP.to_string(),
            shell.variable_value(exe, SUBCOMMAND_MCP)?,
        ),
        (
            ENV_AGY_LAUNCHED_AT_MS.to_string(),
            launched_at_ms.to_string(),
        ),
    ];
    if !conversation.is_empty() {
        env.insert(
            2,
            (ENV_AGY_CONVERSATION.to_string(), conversation.to_string()),
        );
    }
    Some(env)
}

/// What the hook reads of the pane's own variables.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PaneEnv {
    /// [`ENV_AGY_CONVERSATION`].
    pub conversation: Option<String>,
    /// [`ENV_AGY_LAUNCHED_AT_MS`]; `None` when absent or not a number.
    pub launched_at_ms: Option<i64>,
}

impl PaneEnv {
    /// Reads both from `get`; an empty value is absent.
    pub fn read(get: impl Fn(&str) -> Option<String>) -> Self {
        let value = |key: &str| get(key).filter(|value| !value.is_empty());
        Self {
            conversation: value(ENV_AGY_CONVERSATION),
            launched_at_ms: value(ENV_AGY_LAUNCHED_AT_MS).and_then(|ms| ms.trim().parse().ok()),
        }
    }
}

// ---------------------------------------------------------------------------
// The plugin `banto agy install` writes, as the files' content.
// ---------------------------------------------------------------------------

/// The plugin's directory name under `~/.gemini/config/plugins/`, and its `name`.
pub const PLUGIN_NAME: &str = "banto";

/// What `description` starts with in banto's own `plugin.json`. `uninstall` reads
/// the manifest before it deletes the directory and refuses one that does not
/// carry this: a `banto` directory that is someone else's is not banto's to
/// remove. In the description and not in a field of its own because
/// `agy plugin validate --strict` is known to accept `name`, `version` and
/// `description` only (measured 2026-12-08); an unknown field is untested.
pub const PLUGIN_DESCRIPTION_MARK: &str = "banto brigade hooks for agy";

/// Within a major version, updates add hook events only and keep the MCP
/// registration unchanged: it has no version to distinguish a new form. Scripts
/// keep calling BANTO_AGY_HOOK and older _agy_hook processes ignore unknown events
/// with {}. This version adds PostInvocation only; it does not add PreToolUse.
pub const PLUGIN_VERSION: &str = "1.1.0";

/// `plugin.json`.
pub const PLUGIN_JSON: &str = concat!(
    "{\"name\":\"banto\",\"version\":\"1.1.0\",",
    "\"description\":\"banto brigade hooks for agy. Written by `banto agy install`; ",
    "does nothing in an agy that banto did not start.\"}\n"
);

/// The hooks for model calls and turn endings. PostInvocation currently answers
/// nothing; Stop and PostInvocation use the same long timeout for held calls.
/// SessionStart is omitted because agy does not fire it on a resume.
pub const HOOKS_JSON: &str = r#"{
  "banto": {
    "PreInvocation": [{"type": "command", "command": "scripts\\hook.cmd"}],
    "PostInvocation": [{"type": "command", "command": "scripts\\hook.cmd", "timeout": 86400}],
    "Stop": [{"type": "command", "command": "scripts\\hook.cmd", "timeout": 86400}]
  }
}
"#;

/// `scripts\hook.cmd`, CRLF throughout: a batch file with bare LFs can
/// mis-handle its labels. Without [`ENV_AGY_HOOK`] it reads and drops the stdin
/// agy sent and answers `{}` with exit code 0, the shape measured not to inject,
/// warn or log (the observed-data document, "Hooks, injected steps and tool
/// approval"). With it, it runs the command line the variable holds, which also
/// reads the stdin; a command that cannot be started, or that dies, still ends in
/// `{}` and 0, so a banto that was removed does not break the operator's agy.
///
/// Two details are not the obvious spelling. `if errorlevel 1` is true only for an
/// exit code of 1 or more, and a crash exits with a negative one (0xC0000005 is
/// -1073741819), so the test is `not "%errorlevel%"=="0"`. And the command's
/// stderr goes to `nul`: when the variable names an executable that is gone, `cmd`
/// writes its complaint there in the console's code page, and upstream issue #2332
/// reports a hook's stderr in CP936 stopping the turn (not reproduced here).
pub const HOOK_CMD: &str = concat!(
    "@echo off\r\n",
    "if defined BANTO_AGY_HOOK goto run\r\n",
    "findstr /r \"^\" >nul\r\n",
    "echo {}\r\n",
    "exit /b 0\r\n",
    ":run\r\n",
    "%BANTO_AGY_HOOK% 2>nul\r\n",
    "if not \"%errorlevel%\"==\"0\" echo {}\r\n",
    "exit /b 0\r\n",
);

/// `hooks.json` for `sh`: the same events and timeouts, and the
/// command is `/bin/sh scripts/hook.sh`, relative to the plugin's directory, which
/// is the hook's working directory (measured on macOS with agy 1.5.28; `sh` itself
/// is not looked up on a `PATH`).
pub const HOOKS_JSON_SH: &str = r#"{
  "banto": {
    "PreInvocation": [{"type": "command", "command": "/bin/sh scripts/hook.sh"}],
    "PostInvocation": [{"type": "command", "command": "/bin/sh scripts/hook.sh", "timeout": 86400}],
    "Stop": [{"type": "command", "command": "/bin/sh scripts/hook.sh", "timeout": 86400}]
  }
}
"#;

/// `scripts/hook.sh`, LF, POSIX `sh` only. The counterpart of [`HOOK_CMD`] with the
/// same promise: without [`ENV_AGY_HOOK`] it reads and drops the stdin agy sent
/// and answers `{}` with exit code 0; with it, it runs the executable the variable
/// holds, which reads the stdin and answers, and when that cannot be started, or
/// does not succeed, the answer is `{}` and 0 all the same, so a banto that was
/// removed does not break the operator's agy.
///
/// Not `exec`: when banto cannot be started or dies, something has to be left to
/// say `{}`. The variable is quoted and never evaluated, so a path with a space, a
/// quote or a `$` is only a path. `2>/dev/null`, as for the batch file: a complaint
/// from `sh` about a missing executable must not reach agy's log.
pub const HOOK_SH: &str = concat!(
    "#!/bin/sh\n",
    "# Written by `banto agy install`; does nothing in an agy that banto did not start.\n",
    "if [ -n \"${BANTO_AGY_HOOK-}\" ]; then\n",
    "  \"$BANTO_AGY_HOOK\" _agy_hook 2>/dev/null && exit 0\n",
    "fi\n",
    "cat >/dev/null 2>&1\n",
    "echo '{}'\n",
    "exit 0\n",
);

/// Whether `plugin_json` is the manifest of banto's own plugin: this name, and a
/// description that starts with [`PLUGIN_DESCRIPTION_MARK`]. Anything else, an
/// unreadable manifest included, is not banto's.
pub fn is_banto_manifest(plugin_json: &str) -> bool {
    let Ok(manifest) = serde_json::from_str::<Value>(plugin_json) else {
        return false;
    };
    manifest.get("name").and_then(Value::as_str) == Some(PLUGIN_NAME)
        && manifest
            .get("description")
            .and_then(Value::as_str)
            .is_some_and(|text| text.starts_with(PLUGIN_DESCRIPTION_MARK))
}

// ---------------------------------------------------------------------------
// What a hook answers.
// ---------------------------------------------------------------------------

/// The hook events banto installs a hook for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookEvent {
    /// Before the model is called, on every model call of a turn, not once a turn.
    PreInvocation,
    /// After the model is called.
    PostInvocation,
    /// Before the agent loop ends a turn.
    Stop,
}

/// The fields of a hook's stdin this module reads. agy sends more (the
/// transcript's path, the model, the last prompt); none of it is used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookStdin {
    /// `hookEventName`; `None` for an event banto installs no hook for, which a
    /// future agy might route to the same script.
    pub event: Option<HookEvent>,
    /// The conversation making this hook call.
    pub conversation_id: Option<String>,
    /// The root conversation named by the hook.
    pub root_conversation_id: Option<String>,
    pub transcript_path: Option<String>,
    pub artifact_directory_path: Option<String>,
    pub termination_reason: Option<String>,
    /// `executionNum` of a `Stop`: how many times this turn has been continued
    /// already (0 on the first). `None` when absent or not a whole number.
    pub execution_num: Option<i64>,
    /// Whether the turn is fully idle; absent or non-boolean means unknown.
    pub fully_idle: Option<bool>,
}

/// Reads [`HookStdin`] leniently: anything missing, mistyped or not JSON is `None`
/// in its field.
pub fn parse_stdin(stdin: &Value) -> HookStdin {
    HookStdin {
        event: match stdin.get("hookEventName").and_then(Value::as_str) {
            Some("PreInvocation") => Some(HookEvent::PreInvocation),
            Some("PostInvocation") => Some(HookEvent::PostInvocation),
            Some("Stop") => Some(HookEvent::Stop),
            _ => None,
        },
        conversation_id: stdin
            .get("conversationId")
            .and_then(Value::as_str)
            .map(str::to_string),
        root_conversation_id: stdin
            .get("rootConversationId")
            .and_then(Value::as_str)
            .map(str::to_string),
        transcript_path: stdin
            .get("transcriptPath")
            .and_then(Value::as_str)
            .map(str::to_owned),
        artifact_directory_path: stdin
            .get("artifactDirectoryPath")
            .and_then(Value::as_str)
            .map(str::to_owned),
        termination_reason: stdin
            .get("terminationReason")
            .and_then(Value::as_str)
            .map(str::to_owned),
        execution_num: stdin.get("executionNum").and_then(Value::as_i64),
        fully_idle: stdin.get("fullyIdle").and_then(Value::as_bool),
    }
}

/// The event to answer for, after checking the pane and conversation identity.
/// A member held in the hook ([`BrigadeRole::waits_in_agy_hook`]: a Worker, a
/// Goinkyo or a Planner) must be a root call; the shell binds its launch before
/// answering.
pub fn applies(stdin: &HookStdin, role: Option<BrigadeRole>, pane: &PaneEnv) -> Option<HookEvent> {
    pane.launched_at_ms?;
    let conversation = stdin.conversation_id.as_deref()?;
    let role = role?;
    if role.waits_in_agy_hook() {
        if stdin.root_conversation_id.as_deref() != Some(conversation)
            || pane
                .conversation
                .as_deref()
                .is_some_and(|id| id != conversation)
        {
            return None;
        }
    } else {
        if stdin.event == Some(HookEvent::PostInvocation) {
            return None;
        }
        if pane.conversation.as_deref() != Some(conversation) {
            return None;
        }
    }
    stdin.event
}

/// What has been recorded about this member, kept between hook processes. `None`
/// in a field is "no record": a member no hook has answered.
///
/// `briefing_hash` is what banto said, not proof that the conversation still holds
/// it. Whether a `systemMessage` survives agy's compaction has not been measured.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HookMarks {
    /// When the briefing was last judged, in Unix milliseconds: said, or found to
    /// be what had been said already.
    pub briefed_at_ms: Option<i64>,
    /// The conversation that briefing was said into.
    pub conversation: Option<String>,
    /// [`fingerprint`] of the briefing as it was then.
    pub briefing_hash: Option<String>,
    /// The newest unread message the "mail is waiting" line was last said for.
    /// A bundle is named by its newest message (`UnseenBatch::newest`), and a
    /// bundle is new when that is past this.
    pub nudged_id: Option<i64>,
}

/// Whether this launch has yet to judge the briefing: it was not judged at all,
/// or last before the pane started. The shell asks this before it renders the
/// briefing, so a launch that is judged pays for no rendering on every model call.
pub fn briefing_due(marks: &HookMarks, launched_at_ms: i64) -> bool {
    !marks
        .briefed_at_ms
        .is_some_and(|judged| judged >= launched_at_ms)
}

/// What one firing found out from the store and the briefing renderer.
#[derive(Debug, Clone, Copy)]
pub struct Facts<'a> {
    /// This member's briefing as it renders now, given only when
    /// [`briefing_due`] said so.
    pub briefing: Option<&'a str>,
    /// The newest unread message addressed to this member, `0` for none
    /// (`UnseenBatch::newest`).
    pub unseen_newest: i64,
    /// The newest waiter of this member is one that holds a `Stop` open
    /// (`Store::hold_armed`). Read on `PreInvocation` only.
    pub hold_armed: bool,
    /// The Brigade has a member that can still report to this one: a Worker, a
    /// Goinkyo or a Planner. Read on `Stop` only.
    pub others_can_report: bool,
    /// [`HookStdin::execution_num`].
    pub execution_num: Option<i64>,
    /// The idle status supplied by the hook.
    pub fully_idle: Option<bool>,
}

/// What a briefing mark records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BriefingMark {
    pub conversation: String,
    pub hash: String,
    pub at_ms: i64,
}

/// What one firing asks the shell to record, all of it in one write: a briefing
/// recorded and a line that failed to be would leave the model briefed and the
/// record saying otherwise. Empty when everything is as it was.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarkWrite {
    pub briefing: Option<BriefingMark>,
    pub nudged_id: Option<i64>,
}

impl MarkWrite {
    pub fn is_empty(&self) -> bool {
        self.briefing.is_none() && self.nudged_id.is_none()
    }
}

/// What a firing answers and what it asks the shell to record. The shell records
/// first and answers after: an answer given and not recorded would be given again
/// on the next call, which is the pile-up the marks exist to stop, so a record
/// that fails turns the answer into `{}`.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    /// The JSON the hook prints. For a `Stop` that [`Self::wait`] holds open, what
    /// it prints when the wait cannot be started.
    pub output: Value,
    pub write: MarkWrite,
    /// A `PreInvocation` that finds a waiter holding a `Stop` open ends it: the
    /// model is being called, so it is not waiting any more, and the tile must not
    /// go on saying so. Written only when `Facts::hold_armed`, so the common call
    /// takes no write lock.
    pub end_hold: bool,
    /// The `Stop` is to be held open until mail arrives or the hold is ended
    /// ([`wake_answer`]).
    pub wait: bool,
}

/// The most times agy continues one turn from a `Stop` hook: the 11th `continue` is
/// ignored, `Stop` is called again and nothing in its stdin says so (measured
/// 2026-12-10, `lab-report-11.md`). A `Stop` that arrives with `executionNum` at
/// this is the last one a wait can still end with a `continue`, so it does not
/// start one: the wait would end in `{}` at best.
pub const MAX_CONTINUATIONS: i64 = 10;

/// What the `Stop` hook may take, in seconds, as `hooks.json` asks agy for
/// (`timeout`). 24 hours. agy held a wait for 10 320 s with this value and did not
/// cut it (the observation ended with a restart of the machine); that it holds one
/// for all 86 400 s was not measured, which is why the waiter ends itself a
/// [`WAIT_MARGIN_SECS`] sooner and why a cut that comes earlier is survivable
/// (`docs/requirements/agy-data-sources-observed-2026-12-08.md`, "A Stop hook that
/// waits").
pub const STOP_TIMEOUT_SECS: u64 = 86_400;

/// How much sooner than [`STOP_TIMEOUT_SECS`] the waiter ends itself, so that the
/// answer agy reads is the waiter's own `{}` and not what agy returns after it has
/// cut the wait (it ends the turn then, and leaves the hook's process running).
pub const WAIT_MARGIN_SECS: u64 = 60;

/// How often the waiter asks the store whether it has been woken or ended. The
/// Claude waiter's own rate; a wake measured to reach the model in under 0.3 s
/// after the release, so a slower poll would be most of that.
pub const WAIT_POLL_MS: u64 = 250;

/// How long the waiter waits before it ends itself: the last resort when nothing
/// else ended the hold. Measured on a clock from the hook's start, not counted in
/// polls: every lap is its sleep plus the poll, and a count of laps, however it
/// was rounded, falls short of the time by what each lap adds (0.253 ms per
/// 250 ms sleep measured on Windows, which over a day eats the whole margin and
/// leaves a waiter that agy has already given up on).
pub const WAIT_SECS: u64 = STOP_TIMEOUT_SECS - WAIT_MARGIN_SECS;
// That the waiter ends before agy's timeout is a compile-time fact, not a test.
const _: () = assert!(WAIT_SECS > 0 && WAIT_SECS < STOP_TIMEOUT_SECS);

/// The answer of a waiter that was woken by mail: `continue` with the one line,
/// and the cursor moved to the bundle it names. `None` when nothing is unread,
/// in which case the wake was for something already read and the wait goes on.
pub fn wake_answer(unseen_newest: i64) -> Option<Outcome> {
    (unseen_newest > 0).then(|| Outcome {
        output: json!({"decision": "continue", "reason": RELAY_NUDGE_LINE}),
        write: MarkWrite {
            briefing: None,
            nudged_id: Some(unseen_newest),
        },
        end_hold: false,
        wait: false,
    })
}

/// Worker hook action, before the shell performs the fenced store operations.
#[derive(Debug, PartialEq, Eq)]
pub enum WorkerAction {
    Nothing,
    NudgePost(i64),
    NudgeStop(i64),
    WaitPost,
    WaitStop,
}

pub struct WorkerFacts<'a> {
    pub idle: Option<&'a crate::agy_idle::Decision>,
    pub newest: i64,
    pub nudged: i64,
    pub stop_nudged: i64,
    pub no_recatch: bool,
    pub fully_idle: Option<bool>,
    pub execution: Option<i64>,
    pub reason: Option<&'a str>,
}

pub fn worker_action(event: HookEvent, facts: WorkerFacts<'_>) -> WorkerAction {
    let WorkerFacts {
        idle,
        newest,
        nudged,
        stop_nudged,
        no_recatch,
        fully_idle,
        execution,
        reason,
    } = facts;
    use crate::agy_idle::Decision;
    match event {
        HookEvent::PostInvocation => {
            if matches!(idle, Some(Decision::ToolCallTurn | Decision::TurnContinues)) {
                WorkerAction::Nothing
            } else if newest > nudged {
                WorkerAction::NudgePost(newest)
            } else if matches!(idle, Some(Decision::Idle)) {
                WorkerAction::WaitPost
            } else {
                WorkerAction::Nothing
            }
        }
        HookEvent::Stop => {
            if fully_idle == Some(false) || no_recatch {
                return WorkerAction::Nothing;
            }
            let normal = reason.is_none_or(|r| r == "NO_TOOL_CALL");
            if !normal && execution != Some(0) {
                return WorkerAction::Nothing;
            }
            if newest > stop_nudged && execution.is_some_and(|n| n < MAX_CONTINUATIONS) {
                WorkerAction::NudgeStop(newest)
            } else if normal && newest == 0 && execution.is_some_and(|n| n < MAX_CONTINUATIONS) {
                WorkerAction::WaitStop
            } else {
                WorkerAction::Nothing
            }
        }
        HookEvent::PreInvocation => WorkerAction::Nothing,
    }
}

pub fn post_nudge() -> Value {
    json!({"terminationBehavior": "force_continue", "injectSteps": [system_message(RELAY_NUDGE_LINE)]})
}

/// A stable 64-bit FNV-1a of `text`, in hex. Not `DefaultHasher`: its output is
/// not promised across Rust versions, and a changed fingerprint is a briefing said
/// twice.
pub fn fingerprint(text: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn system_message(text: &str) -> Value {
    // Nested: `systemMessage` in the step holds an object whose `systemMessage`
    // is the text. A bare string there is `userMessage`'s shape, not this one (agy's
    // hooks page); the nested form was measured to reach the model
    // (the observed-data document, "Hooks, injected steps and tool approval").
    json!({"systemMessage": {"systemMessage": text}})
}

/// The answer of one firing, for `conversation` as the pane named it (already
/// matched by [`applies`]) at `now_ms`.
///
/// - `PreInvocation`: when `facts.briefing` is given, the briefing unless this
///   conversation was already told exactly this text (then only the time moves),
///   and [`RELAY_NUDGE_LINE`] when the newest unread message is past the last one
///   it was said for. Never the messages themselves: reading them is
///   `check_messages`, which advances the cursor, and the model is the one that
///   must call it.
/// - `Stop`: `continue` with the same line under the same condition, and otherwise
///   `{}` or, when `Outcome::wait` is set, a wait the shell holds open
///   ([`wake_answer`]). Once per bundle, like the other: a model that ignores the
///   line is for the notice to answer, and continuing it again up to agy's own
///   limit ([`MAX_CONTINUATIONS`]) would spend the account's quota to say the same
///   line. It shares the mark with `PreInvocation`, so the invocation a
///   continuation starts does not say it again.
pub fn decide(
    event: HookEvent,
    conversation: &str,
    now_ms: i64,
    facts: Facts<'_>,
    marks: &HookMarks,
) -> Outcome {
    if event == HookEvent::PostInvocation
        || (event == HookEvent::Stop && facts.fully_idle == Some(false))
    {
        return Outcome {
            output: json!({}),
            write: MarkWrite::default(),
            end_hold: false,
            wait: false,
        };
    }
    let mut write = MarkWrite::default();
    let mut steps = Vec::new();
    let nudge = facts.unseen_newest > marks.nudged_id.unwrap_or(0);
    if nudge {
        write.nudged_id = Some(facts.unseen_newest);
    }

    if event == HookEvent::PreInvocation {
        if let Some(briefing) = facts.briefing {
            let hash = fingerprint(briefing);
            let already_said = marks.conversation.as_deref() == Some(conversation)
                && marks.briefing_hash.as_deref() == Some(hash.as_str());
            if !already_said {
                steps.push(system_message(briefing));
            }
            write.briefing = Some(BriefingMark {
                conversation: conversation.to_string(),
                hash,
                at_ms: now_ms,
            });
        }
        if nudge {
            steps.push(system_message(RELAY_NUDGE_LINE));
        }
    }

    let output = match event {
        HookEvent::PreInvocation if steps.is_empty() => json!({}),
        HookEvent::PreInvocation => json!({"injectSteps": steps}),
        HookEvent::Stop if nudge => json!({"decision": "continue", "reason": RELAY_NUDGE_LINE}),
        HookEvent::Stop | HookEvent::PostInvocation => json!({}),
    };
    // Unread mail that was already said is not waited on either: the model had its
    // line and went idle, which is the notice of `agy_notice`, not a turn
    // to hold open. A member nobody can report to would wait for nothing.
    let wait = event == HookEvent::Stop
        && facts.unseen_newest == 0
        && facts.others_can_report
        && facts.execution_num.is_some_and(|n| n < MAX_CONTINUATIONS);
    Outcome {
        output,
        write,
        end_hold: event == HookEvent::PreInvocation && facts.hold_armed,
        wait,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const CONVERSATION: &str = "11111111-2222-3333-4444-555555555555";
    const LAUNCHED: i64 = 1_000;
    const NOW: i64 = 2_000;

    fn facts(briefing: Option<&str>, unseen_newest: i64) -> Facts<'_> {
        Facts {
            briefing,
            unseen_newest,
            hold_armed: false,
            others_can_report: false,
            execution_num: Some(0),
            fully_idle: None,
        }
    }

    fn texts(output: &Value) -> Vec<String> {
        output["injectSteps"]
            .as_array()
            .map(|steps| {
                steps
                    .iter()
                    .map(|step| step["systemMessage"]["systemMessage"].as_str().unwrap())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }

    fn pre(briefing: Option<&str>, newest: i64, marks: &HookMarks) -> Outcome {
        decide(
            HookEvent::PreInvocation,
            CONVERSATION,
            NOW,
            facts(briefing, newest),
            marks,
        )
    }

    fn stop(newest: i64, marks: &HookMarks) -> Outcome {
        decide(
            HookEvent::Stop,
            CONVERSATION,
            NOW,
            facts(None, newest),
            marks,
        )
    }

    /// The marks as the shell would leave them after `write`.
    fn applied(marks: &HookMarks, write: &MarkWrite) -> HookMarks {
        let mut next = marks.clone();
        if let Some(briefing) = &write.briefing {
            next.briefed_at_ms = Some(briefing.at_ms);
            next.conversation = Some(briefing.conversation.clone());
            next.briefing_hash = Some(briefing.hash.clone());
        }
        if let Some(id) = write.nudged_id {
            next.nudged_id = Some(id);
        }
        next
    }

    fn briefed(text: &str) -> HookMarks {
        HookMarks {
            briefed_at_ms: Some(1_500),
            conversation: Some(CONVERSATION.to_string()),
            briefing_hash: Some(fingerprint(text)),
            nudged_id: None,
        }
    }

    #[test]
    fn an_unread_message_is_nudged_after_not_idle_and_not_after_a_turn_that_goes_on() {
        use crate::agy_idle::Decision;
        let facts = |idle| WorkerFacts {
            idle,
            newest: 5,
            nudged: 0,
            stop_nudged: 0,
            no_recatch: false,
            fully_idle: None,
            execution: Some(0),
            reason: None,
        };
        assert_eq!(
            worker_action(
                HookEvent::PostInvocation,
                facts(Some(&Decision::NotIdle("unknown transcript type")))
            ),
            WorkerAction::NudgePost(5)
        );
        assert_eq!(
            worker_action(
                HookEvent::PostInvocation,
                facts(Some(&Decision::TurnContinues))
            ),
            WorkerAction::Nothing
        );
    }

    #[test]
    fn worker_actions_follow_post_and_stop_priority() {
        use crate::agy_idle::Decision;
        let facts =
            |idle, newest, nudged, stop_nudged, no_recatch, execution, reason| WorkerFacts {
                idle,
                newest,
                nudged,
                stop_nudged,
                no_recatch,
                fully_idle: None,
                execution,
                reason,
            };
        assert_eq!(
            worker_action(
                HookEvent::PostInvocation,
                facts(Some(&Decision::ToolCallTurn), 5, 0, 0, false, Some(0), None)
            ),
            WorkerAction::Nothing
        );
        // The turn goes on after an empty response: neither a hold nor a nudge in
        // front of agy's own retry, even with mail unread.
        assert_eq!(
            worker_action(
                HookEvent::PostInvocation,
                facts(
                    Some(&Decision::TurnContinues),
                    5,
                    0,
                    0,
                    false,
                    Some(0),
                    None
                )
            ),
            WorkerAction::Nothing
        );
        assert_eq!(
            worker_action(
                HookEvent::PostInvocation,
                facts(
                    Some(&Decision::TurnContinues),
                    0,
                    0,
                    0,
                    false,
                    Some(0),
                    None
                )
            ),
            WorkerAction::Nothing
        );
        assert_eq!(
            worker_action(
                HookEvent::PostInvocation,
                facts(Some(&Decision::Idle), 5, 0, 0, false, Some(0), None)
            ),
            WorkerAction::NudgePost(5)
        );
        assert_eq!(
            worker_action(
                HookEvent::PostInvocation,
                facts(Some(&Decision::Idle), 0, 0, 0, false, Some(0), None)
            ),
            WorkerAction::WaitPost
        );
        assert_eq!(
            worker_action(
                HookEvent::PostInvocation,
                facts(
                    Some(&Decision::NotIdle("unknown")),
                    0,
                    0,
                    0,
                    false,
                    Some(0),
                    None
                )
            ),
            WorkerAction::Nothing
        );
        assert_eq!(
            worker_action(HookEvent::Stop, facts(None, 5, 5, 0, false, Some(0), None)),
            WorkerAction::NudgeStop(5)
        );
        assert_eq!(
            worker_action(HookEvent::Stop, facts(None, 5, 5, 0, true, Some(0), None)),
            WorkerAction::Nothing
        );
        assert_eq!(
            worker_action(HookEvent::Stop, facts(None, 5, 5, 5, false, Some(0), None)),
            WorkerAction::Nothing
        );
        assert_eq!(
            worker_action(
                HookEvent::Stop,
                facts(None, 5, 0, 0, false, Some(1), Some("ERROR"))
            ),
            WorkerAction::Nothing
        );
        assert_eq!(
            worker_action(
                HookEvent::Stop,
                facts(None, 5, 0, 0, false, Some(0), Some("ERROR"))
            ),
            WorkerAction::NudgeStop(5)
        );
        assert_eq!(
            worker_action(HookEvent::Stop, facts(None, 0, 0, 0, false, Some(10), None)),
            WorkerAction::Nothing
        );
        assert_eq!(
            worker_action(HookEvent::Stop, facts(None, 0, 0, 0, false, Some(0), None)),
            WorkerAction::WaitStop
        );
    }

    #[test]
    fn a_command_line_is_the_quoted_path_and_the_subcommand() {
        assert_eq!(
            command_line(
                Path::new(r"C:\Program Files (x86)\a&b\banto.exe"),
                "_agy_hook"
            ),
            Some(r#""C:\Program Files (x86)\a&b\banto.exe" _agy_hook"#.to_string())
        );
    }

    #[test]
    fn a_path_that_could_end_the_quoting_early_is_not_carried() {
        for bad in ["", "C:\\a\"b\\banto.exe", "C:\\a\nb\\banto.exe"] {
            assert_eq!(command_line(Path::new(bad), "_agy_mcp"), None, "{bad:?}");
        }
        assert_eq!(
            pane_env(AgyShell::Cmd, Path::new("C:\\a\"b"), CONVERSATION, LAUNCHED),
            None
        );
    }

    #[test]
    fn a_pane_gets_both_command_lines_its_conversation_and_its_launch_time() {
        let env = pane_env(
            AgyShell::Cmd,
            &PathBuf::from(r"C:\b anto\banto.exe"),
            CONVERSATION,
            1234,
        )
        .unwrap();
        assert_eq!(
            env,
            vec![
                (
                    "BANTO_AGY_HOOK".to_string(),
                    r#""C:\b anto\banto.exe" _agy_hook"#.to_string()
                ),
                (
                    "BANTO_AGY_MCP".to_string(),
                    r#""C:\b anto\banto.exe" _agy_mcp"#.to_string()
                ),
                (
                    "BANTO_AGY_CONVERSATION".to_string(),
                    CONVERSATION.to_string()
                ),
                ("BANTO_AGY_LAUNCHED_AT_MS".to_string(), "1234".to_string()),
            ]
        );
    }

    #[test]
    fn a_fresh_pane_gets_commands_without_a_conversation() {
        let env = pane_env(AgyShell::Cmd, Path::new("banto"), "", LAUNCHED).unwrap();
        assert_eq!(env.len(), 3);
        assert!(!env.iter().any(|(key, _)| key == ENV_AGY_CONVERSATION));
        assert_eq!(
            pane_env(AgyShell::Cmd, Path::new("banto"), "a\nb", LAUNCHED),
            None
        );
    }

    #[test]
    fn the_pane_environment_is_read_back_from_what_pane_env_sets() {
        let env = pane_env(AgyShell::Cmd, Path::new("banto"), CONVERSATION, 77).unwrap();
        let read = PaneEnv::read(|key| {
            env.iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.clone())
        });
        assert_eq!(
            read,
            PaneEnv {
                conversation: Some(CONVERSATION.to_string()),
                launched_at_ms: Some(77)
            }
        );
        let odd = PaneEnv::read(|key| match key {
            ENV_AGY_CONVERSATION => Some(String::new()),
            ENV_AGY_LAUNCHED_AT_MS => Some("soon".to_string()),
            _ => None,
        });
        assert_eq!(odd, PaneEnv::default());
    }

    #[test]
    fn the_allow_rule_names_the_registered_server_and_is_one_compact_argument() {
        let settings = allow_settings();
        assert_eq!(settings, r#"{"permissions":{"allow":["mcp(banto/*)"]}}"#);
        assert!(!settings.contains(char::is_whitespace));
        assert_eq!(MCP_SERVER_NAME, "banto");
    }

    #[test]
    fn the_read_only_settings_add_the_one_deny_to_the_allow_rule_and_leave_the_others_alone() {
        let settings = read_only_settings();
        assert_eq!(
            settings,
            r#"{"permissions":{"allow":["mcp(banto/*)"],"deny":["write_file(*)"]}}"#
        );
        assert!(!settings.contains(char::is_whitespace));
        // The Director's and the Worker's value does not move.
        assert_eq!(
            allow_settings(),
            r#"{"permissions":{"allow":["mcp(banto/*)"]}}"#
        );
    }

    #[test]
    fn the_variable_names_are_what_the_registration_reads() {
        // `banto agy install` writes these two names into agy's own files, so a
        // rename here strands every installed registration.
        assert_eq!(ENV_AGY_MCP, "BANTO_AGY_MCP");
        assert_eq!(ENV_AGY_HOOK, "BANTO_AGY_HOOK");
        assert!(HOOK_CMD.contains("%BANTO_AGY_HOOK%"));
        assert!(HOOK_CMD.contains("if defined BANTO_AGY_HOOK"));
    }

    #[test]
    fn the_hook_script_is_a_crlf_batch_file_that_never_fails() {
        assert!(HOOK_CMD.lines().count() > 5);
        assert!(!HOOK_CMD.replace("\r\n", "").contains('\n'), "a bare LF");
        // Both ways out are exit code 0 with `{}` printed when banto could not
        // answer.
        assert!(HOOK_CMD.contains("echo {}"));
        assert!(HOOK_CMD.trim_end().ends_with("exit /b 0"));
        assert!(HOOK_CMD.contains("findstr /r \"^\" >nul"));
    }

    #[test]
    fn the_hooks_are_pre_post_and_stop_and_nothing_else() {
        let hooks: Value = serde_json::from_str(HOOKS_JSON).unwrap();
        let events: Vec<&String> = hooks["banto"].as_object().unwrap().keys().collect();
        assert_eq!(events, ["PostInvocation", "PreInvocation", "Stop"]);
        for event in ["PostInvocation", "PreInvocation", "Stop"] {
            assert_eq!(
                hooks["banto"][event][0]["command"], r"scripts\hook.cmd",
                "{event}"
            );
        }
    }

    #[test]
    fn the_manifest_carries_the_mark_uninstall_looks_for() {
        assert!(is_banto_manifest(PLUGIN_JSON));
        let manifest: Value = serde_json::from_str(PLUGIN_JSON).unwrap();
        assert_eq!(manifest["name"], PLUGIN_NAME);
        assert!(!is_banto_manifest(
            r#"{"name":"banto","description":"mine"}"#
        ));
        assert!(!is_banto_manifest(
            r#"{"name":"other","description":"banto brigade hooks for agy"}"#
        ));
        assert!(!is_banto_manifest(r#"{"name":"banto"}"#));
        assert!(!is_banto_manifest("not json"));
        assert!(!is_banto_manifest(""));
    }

    #[test]
    fn post_invocation_never_consumes_mail_or_changes_a_hold() {
        let stdin = parse_stdin(
            &json!({"hookEventName": "PostInvocation", "conversationId": CONVERSATION}),
        );
        assert_eq!(stdin.event, Some(HookEvent::PostInvocation));
        for role in [
            None,
            Some(BrigadeRole::Director),
            Some(BrigadeRole::Worker),
            Some(BrigadeRole::Goinkyo),
            Some(BrigadeRole::Planner),
        ] {
            assert_eq!(applies(&stdin, role, &pane()), None, "{role:?}");
        }
        for unread in [0, 5] {
            let f = Facts {
                hold_armed: true,
                others_can_report: true,
                fully_idle: Some(false),
                ..facts(Some("briefing"), unread)
            };
            let out = decide(
                HookEvent::PostInvocation,
                CONVERSATION,
                NOW,
                f,
                &HookMarks::default(),
            );
            assert_eq!(out.output, json!({}));
            assert!(out.write.is_empty());
            assert!(!out.end_hold && !out.wait);
        }
    }

    #[test]
    fn non_idle_stop_leaves_mail_and_hold_untouched() {
        for unseen in [0, 5] {
            let f = Facts {
                unseen_newest: unseen,
                others_can_report: true,
                hold_armed: true,
                fully_idle: Some(false),
                ..facts(None, unseen)
            };
            let out = decide(HookEvent::Stop, CONVERSATION, NOW, f, &HookMarks::default());
            assert_eq!(out.output, json!({}));
            assert!(out.write.is_empty());
            assert!(!out.end_hold && !out.wait);
        }
        for idle in [None, Some(true)] {
            let f = Facts {
                others_can_report: true,
                fully_idle: idle,
                ..facts(None, 0)
            };
            assert!(decide(HookEvent::Stop, CONVERSATION, NOW, f, &HookMarks::default()).wait);
            let f = Facts {
                fully_idle: idle,
                ..facts(None, 5)
            };
            assert_eq!(
                decide(HookEvent::Stop, CONVERSATION, NOW, f, &HookMarks::default()).output["decision"],
                "continue"
            );
        }
        let f = Facts {
            fully_idle: Some(false),
            hold_armed: true,
            ..facts(None, 5)
        };
        let out = decide(
            HookEvent::PreInvocation,
            CONVERSATION,
            NOW,
            f,
            &HookMarks::default(),
        );
        assert!(out.end_hold);
        assert_eq!(out.write.nudged_id, Some(5));
        assert!(out.output.get("injectSteps").is_some());
    }

    #[test]
    fn fully_idle_parses_only_booleans() {
        for value in [json!("false"), json!(0), Value::Null, json!([])] {
            assert_eq!(parse_stdin(&json!({"fullyIdle": value})).fully_idle, None);
        }
        assert_eq!(parse_stdin(&json!({})).fully_idle, None);
        assert_eq!(
            parse_stdin(&json!({"fullyIdle": false})).fully_idle,
            Some(false)
        );
        assert_eq!(
            parse_stdin(&json!({"fullyIdle": true})).fully_idle,
            Some(true)
        );
    }

    /// A `Stop` of a turn continued `execution_num` times before, in a Brigade
    /// with `others` members that can report, with `unseen` newest unread.
    fn stop_with(unseen: i64, others: bool, execution_num: Option<i64>) -> Outcome {
        decide(
            HookEvent::Stop,
            CONVERSATION,
            NOW,
            Facts {
                briefing: None,
                unseen_newest: unseen,
                hold_armed: false,
                others_can_report: others,
                execution_num,
                fully_idle: None,
            },
            &HookMarks::default(),
        )
    }

    #[test]
    fn a_stop_with_nothing_unread_and_someone_to_hear_from_waits() {
        let outcome = stop_with(0, true, Some(0));
        assert!(outcome.wait);
        // What it prints if the wait cannot be started.
        assert_eq!(outcome.output, json!({}));
        assert!(outcome.write.is_empty());
        assert!(!outcome.end_hold);
        assert!(stop_with(0, true, Some(MAX_CONTINUATIONS - 1)).wait);
    }

    #[test]
    fn a_stop_does_not_wait_when_waiting_could_not_end_in_a_continue() {
        // Unread mail: the T4 continue, once, and not a wait.
        let unread = stop_with(5, true, Some(0));
        assert!(!unread.wait);
        assert_eq!(unread.output["decision"], "continue");
        // Unread mail that was already said: no continue, no wait.
        let marks = HookMarks {
            nudged_id: Some(5),
            ..HookMarks::default()
        };
        let said = decide(
            HookEvent::Stop,
            CONVERSATION,
            NOW,
            Facts {
                briefing: None,
                unseen_newest: 5,
                hold_armed: false,
                others_can_report: true,
                execution_num: Some(0),
                fully_idle: None,
            },
            &marks,
        );
        assert!(!said.wait);
        assert_eq!(said.output, json!({}));
        // Nobody who could report.
        assert!(!stop_with(0, false, Some(0)).wait);
        // The cap: the 11th continue is ignored, so there is nothing to wait for.
        assert!(!stop_with(0, true, Some(MAX_CONTINUATIONS)).wait);
        assert!(!stop_with(0, true, Some(MAX_CONTINUATIONS + 3)).wait);
        // A count agy did not send is not guessed.
        assert!(!stop_with(0, true, None).wait);
    }

    #[test]
    fn only_a_stop_waits_and_only_a_pre_invocation_ends_a_hold() {
        let facts = Facts {
            briefing: None,
            unseen_newest: 0,
            hold_armed: true,
            others_can_report: true,
            execution_num: Some(0),
            fully_idle: None,
        };
        let pre = decide(
            HookEvent::PreInvocation,
            CONVERSATION,
            NOW,
            facts,
            &HookMarks::default(),
        );
        assert!(pre.end_hold && !pre.wait);
        assert_eq!(pre.output, json!({}));
        let stop = decide(
            HookEvent::Stop,
            CONVERSATION,
            NOW,
            facts,
            &HookMarks::default(),
        );
        assert!(stop.wait && !stop.end_hold);
        // No hold armed: nothing to end, so no write for the model call to wait on.
        assert!(!pre_with_no_hold().end_hold);
    }

    fn pre_with_no_hold() -> Outcome {
        decide(
            HookEvent::PreInvocation,
            CONVERSATION,
            NOW,
            Facts {
                hold_armed: false,
                ..facts(None, 0)
            },
            &HookMarks::default(),
        )
    }

    #[test]
    fn a_woken_waiter_continues_with_the_line_and_moves_the_cursor() {
        let outcome = wake_answer(9).unwrap();
        assert_eq!(
            outcome.output,
            json!({"decision": "continue", "reason": RELAY_NUDGE_LINE})
        );
        assert_eq!(outcome.write.nudged_id, Some(9));
        assert!(!outcome.wait && !outcome.end_hold);
        assert!(wake_answer(0).is_none(), "a wake for mail already read");
    }

    #[test]
    fn the_stop_timeout_in_hooks_json_is_the_constant() {
        let hooks: Value = serde_json::from_str(HOOKS_JSON).unwrap();
        assert_eq!(hooks["banto"]["Stop"][0]["timeout"], STOP_TIMEOUT_SECS);
        assert_eq!(
            hooks["banto"]["PostInvocation"][0]["timeout"],
            STOP_TIMEOUT_SECS
        );
        assert!(
            hooks["banto"]["PreInvocation"][0].get("timeout").is_none(),
            "a model call must not be given hours"
        );
    }

    #[test]
    fn the_sh_hooks_json_has_the_same_events_and_timeout_and_runs_the_script_through_sh() {
        let hooks: Value = serde_json::from_str(HOOKS_JSON_SH).unwrap();
        let events: Vec<&String> = hooks["banto"].as_object().unwrap().keys().collect();
        assert_eq!(events, ["PostInvocation", "PreInvocation", "Stop"]);
        for event in ["PostInvocation", "PreInvocation", "Stop"] {
            // Through `sh`, so no execute bit and no shebang is needed.
            assert_eq!(
                hooks["banto"][event][0]["command"], "/bin/sh scripts/hook.sh",
                "{event}"
            );
            assert_eq!(hooks["banto"][event][0]["type"], "command");
        }
        assert_eq!(hooks["banto"]["Stop"][0]["timeout"], STOP_TIMEOUT_SECS);
        assert_eq!(
            hooks["banto"]["PostInvocation"][0]["timeout"],
            STOP_TIMEOUT_SECS
        );
        assert!(hooks["banto"]["PreInvocation"][0].get("timeout").is_none());
    }

    #[test]
    fn the_sh_hook_script_is_lf_posix_sh_that_never_fails_and_never_execs() {
        assert!(!HOOK_SH.contains('\r'), "a CR");
        assert!(HOOK_SH.starts_with("#!/bin/sh\n"));
        assert!(HOOK_SH.ends_with("exit 0\n"));
        // The variable is quoted where it is run, and tested with `-n`, not read bare.
        assert!(HOOK_SH.contains("[ -n \"${BANTO_AGY_HOOK-}\" ]"));
        assert!(HOOK_SH.contains("\"$BANTO_AGY_HOOK\" _agy_hook 2>/dev/null && exit 0"));
        assert!(HOOK_SH.contains("echo '{}'"));
        assert!(HOOK_SH.contains("cat >/dev/null"));
        // Something has to be left to say `{}` when banto cannot be started.
        assert!(!HOOK_SH.contains("exec "));
        // Nothing evaluated.
        assert!(!HOOK_SH.contains("eval"));
        // The names it reads and the subcommand it runs are the constants'.
        assert!(HOOK_SH.contains(ENV_AGY_HOOK));
        assert!(HOOK_SH.contains(SUBCOMMAND_HOOK));
    }

    #[test]
    fn each_shell_names_its_own_script_and_files() {
        assert_eq!(AgyShell::Cmd.hook_script_name(), "hook.cmd");
        assert_eq!(AgyShell::Sh.hook_script_name(), "hook.sh");
        assert_eq!(AgyShell::Cmd.hook_script(), HOOK_CMD);
        assert_eq!(AgyShell::Sh.hook_script(), HOOK_SH);
        assert_eq!(AgyShell::Cmd.hooks_json(), HOOKS_JSON);
        assert_eq!(AgyShell::Sh.hooks_json(), HOOKS_JSON_SH);
        assert_ne!(HOOKS_JSON, HOOKS_JSON_SH);
        // Each hooks.json names the script of its own shell.
        assert!(HOOKS_JSON.contains("hook.cmd") && !HOOKS_JSON.contains("hook.sh"));
        assert!(HOOKS_JSON_SH.contains("hook.sh") && !HOOKS_JSON_SH.contains("hook.cmd"));
    }

    #[test]
    fn a_variable_for_sh_is_the_bare_path_whatever_is_in_it() {
        for exe in [
            "/usr/local/bin/banto",
            "/Users/some one/ban to/banto",
            "/tmp/a$b`c'd\"e/banto",
            "/tmp/(x)&y;z/banto",
            "/tmp/new\nline/banto",
        ] {
            assert_eq!(
                AgyShell::Sh.variable_value(Path::new(exe), SUBCOMMAND_HOOK),
                Some(exe.to_string()),
                "{exe:?}"
            );
        }
        // The same path `cmd` cannot carry: a quote would end its quoting early.
        assert_eq!(
            AgyShell::Cmd.variable_value(Path::new("/tmp/a\"b/banto"), SUBCOMMAND_HOOK),
            None
        );
    }

    #[test]
    fn a_variable_for_sh_is_refused_only_when_empty_or_not_utf_8() {
        assert_eq!(
            AgyShell::Sh.variable_value(Path::new(""), SUBCOMMAND_HOOK),
            None
        );
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let bytes = std::ffi::OsStr::from_bytes(b"/tmp/\xff/banto");
            assert_eq!(
                AgyShell::Sh.variable_value(Path::new(bytes), SUBCOMMAND_MCP),
                None
            );
        }
    }

    #[test]
    fn a_pane_for_sh_gets_the_path_in_both_variables_and_the_same_other_two() {
        let env = pane_env(
            AgyShell::Sh,
            Path::new("/Users/a b/banto"),
            CONVERSATION,
            1234,
        )
        .unwrap();
        assert_eq!(
            env,
            vec![
                ("BANTO_AGY_HOOK".to_string(), "/Users/a b/banto".to_string()),
                ("BANTO_AGY_MCP".to_string(), "/Users/a b/banto".to_string()),
                (
                    "BANTO_AGY_CONVERSATION".to_string(),
                    CONVERSATION.to_string()
                ),
                ("BANTO_AGY_LAUNCHED_AT_MS".to_string(), "1234".to_string()),
            ]
        );
        // A conversation id that cannot be carried is refused in either shape.
        for shell in [AgyShell::Cmd, AgyShell::Sh] {
            let env = pane_env(shell, Path::new("/banto"), "", LAUNCHED).unwrap();
            assert_eq!(env.len(), 3);
            assert!(!env.iter().any(|(key, _)| key == ENV_AGY_CONVERSATION));
            assert_eq!(pane_env(shell, Path::new("/banto"), "a\nb", LAUNCHED), None);
        }
    }

    #[test]
    fn plugin_version_pins_the_files_for_both_shells() {
        assert_eq!(PLUGIN_VERSION, "1.1.0");
        assert_eq!(fingerprint(PLUGIN_JSON), "fed6969ae3b88bff");
        assert_eq!(fingerprint(HOOKS_JSON), "8a2cda99496b6887");
        assert_eq!(fingerprint(HOOK_CMD), "473c0a0e8d8b517c");
        assert_eq!(fingerprint(HOOKS_JSON_SH), "ed90204aa7238725");
        assert_eq!(fingerprint(HOOK_SH), "e1d1d203b4b4253f");
        let manifest: Value = serde_json::from_str(PLUGIN_JSON).unwrap();
        assert_eq!(manifest["version"], PLUGIN_VERSION);
    }

    #[test]
    fn stdin_is_read_leniently() {
        let stdin = parse_stdin(&json!({
            "hookEventName": "PreInvocation",
            "conversationId": CONVERSATION,
            "rootConversationId": "someone-else",
            "invocationNum": 3,
        }));
        assert_eq!(stdin.event, Some(HookEvent::PreInvocation));
        assert_eq!(stdin.conversation_id.as_deref(), Some(CONVERSATION));
        assert_eq!(stdin.execution_num, None);
        let stdin = parse_stdin(
            &json!({"hookEventName": "Stop", "conversationId": CONVERSATION, "executionNum": 4}),
        );
        assert_eq!(stdin.event, Some(HookEvent::Stop));
        assert_eq!(stdin.execution_num, Some(4));
        let stdin = parse_stdin(&json!({"hookEventName": "Stop", "executionNum": "4"}));
        assert_eq!(stdin.execution_num, None);

        for odd in [
            json!({"hookEventName": "PreToolUse"}),
            json!({"hookEventName": 7, "conversationId": 7}),
            json!([]),
            Value::Null,
        ] {
            let stdin = parse_stdin(&odd);
            assert_eq!(stdin.event, None, "{odd}");
            assert_eq!(stdin.conversation_id, None, "{odd}");
        }
    }

    fn stdin_of(event: HookEvent, conversation: &str) -> HookStdin {
        HookStdin {
            event: Some(event),
            conversation_id: Some(conversation.to_string()),
            root_conversation_id: Some(conversation.to_string()),
            transcript_path: None,
            artifact_directory_path: None,
            termination_reason: None,
            execution_num: Some(0),
            fully_idle: None,
        }
    }

    fn pane() -> PaneEnv {
        PaneEnv {
            conversation: Some(CONVERSATION.to_string()),
            launched_at_ms: Some(LAUNCHED),
        }
    }

    #[test]
    fn a_hook_answers_only_a_director_in_the_conversation_its_pane_opened() {
        let stdin = stdin_of(HookEvent::Stop, CONVERSATION);
        let director = Some(BrigadeRole::Director);
        assert_eq!(applies(&stdin, director, &pane()), Some(HookEvent::Stop));
        // A sub-agent, or a conversation the pane moved on to.
        assert_eq!(
            applies(&stdin_of(HookEvent::Stop, "another"), director, &pane()),
            None
        );
        // A pane that said nothing, or not all of it.
        assert_eq!(applies(&stdin, director, &PaneEnv::default()), None);
        let no_launch = PaneEnv {
            launched_at_ms: None,
            ..pane()
        };
        assert_eq!(applies(&stdin, director, &no_launch), None);
        let no_conversation = PaneEnv {
            conversation: None,
            ..pane()
        };
        assert_eq!(applies(&stdin, director, &no_conversation), None);
        // Not a Director.
        assert_eq!(applies(&stdin, None, &pane()), None);
        // Stdin that did not say which conversation, or which event.
        let no_id = HookStdin {
            event: Some(HookEvent::Stop),
            conversation_id: None,
            root_conversation_id: None,
            transcript_path: None,
            artifact_directory_path: None,
            termination_reason: None,
            execution_num: None,
            fully_idle: None,
        };
        assert_eq!(applies(&no_id, director, &pane()), None);
        let no_event = HookStdin {
            event: None,
            conversation_id: Some(CONVERSATION.to_string()),
            root_conversation_id: None,
            transcript_path: None,
            artifact_directory_path: None,
            termination_reason: None,
            execution_num: None,
            fully_idle: None,
        };
        assert_eq!(applies(&no_event, director, &pane()), None);
    }

    #[test]
    fn hooks_of_every_member_that_waits_require_the_root_and_match_a_resumed_pane() {
        for role in BrigadeRole::ALL
            .into_iter()
            .filter(|role| role.waits_in_agy_hook())
        {
            hook_requires_the_root_and_matches_a_resumed_pane(Some(role));
        }
    }

    #[test]
    fn the_roles_that_wait_in_the_hook_are_the_worker_the_goinkyo_and_the_planner() {
        let waiting: Vec<_> = BrigadeRole::ALL
            .into_iter()
            .filter(|role| role.waits_in_agy_hook())
            .collect();
        assert_eq!(
            waiting,
            [
                BrigadeRole::Worker,
                BrigadeRole::Goinkyo,
                BrigadeRole::Planner
            ]
        );
        assert_eq!(
            BrigadeRole::of_member_token("director"),
            Some(BrigadeRole::Director)
        );
        assert_eq!(
            BrigadeRole::of_member_token("goinkyo"),
            Some(BrigadeRole::Goinkyo)
        );
        assert_eq!(
            BrigadeRole::of_member_token("planner"),
            Some(BrigadeRole::Planner)
        );
        assert_eq!(
            BrigadeRole::of_member_token("worker-12"),
            Some(BrigadeRole::Worker)
        );
        assert_eq!(BrigadeRole::of_member_token("worker-"), None);
        assert_eq!(BrigadeRole::of_member_token("someone"), None);
    }

    fn hook_requires_the_root_and_matches_a_resumed_pane(worker: Option<BrigadeRole>) {
        let root = stdin_of(HookEvent::PreInvocation, CONVERSATION);
        let fresh = PaneEnv {
            conversation: None,
            launched_at_ms: Some(LAUNCHED),
        };
        assert_eq!(
            applies(&root, worker, &fresh),
            Some(HookEvent::PreInvocation)
        );
        assert_eq!(
            applies(&root, worker, &pane()),
            Some(HookEvent::PreInvocation)
        );
        let mut child = root.clone();
        child.conversation_id = Some("child".into());
        assert_eq!(applies(&child, worker, &fresh), None);
        let mut missing = root.clone();
        missing.root_conversation_id = None;
        assert_eq!(applies(&missing, worker, &fresh), None);
        let wrong_pane = PaneEnv {
            conversation: Some("other".into()),
            ..fresh.clone()
        };
        assert_eq!(applies(&root, worker, &wrong_pane), None);
        assert_eq!(applies(&root, worker, &PaneEnv::default()), None);
    }

    #[test]
    fn root_conversation_id_is_parsed_leniently() {
        for (value, expected) in [
            (json!("root"), Some("root")),
            (json!(null), None),
            (json!(4), None),
        ] {
            let parsed = parse_stdin(&json!({"rootConversationId": value}));
            assert_eq!(parsed.root_conversation_id.as_deref(), expected);
        }
        assert_eq!(parse_stdin(&json!({})).root_conversation_id, None);
    }

    #[test]
    fn the_briefing_is_due_until_it_is_judged_in_this_launch() {
        let mut marks = HookMarks::default();
        assert!(briefing_due(&marks, LAUNCHED), "never judged");
        marks.briefed_at_ms = Some(LAUNCHED - 1);
        assert!(
            briefing_due(&marks, LAUNCHED),
            "judged by an earlier launch"
        );
        marks.briefed_at_ms = Some(LAUNCHED);
        assert!(
            !briefing_due(&marks, LAUNCHED),
            "the same millisecond counts"
        );
        marks.briefed_at_ms = Some(LAUNCHED + 5);
        assert!(!briefing_due(&marks, LAUNCHED));
    }

    #[test]
    fn the_first_pre_invocation_says_the_briefing_as_a_system_message_and_records_it() {
        let outcome = pre(Some("you are the director"), 0, &HookMarks::default());
        assert_eq!(
            outcome.output,
            json!({"injectSteps": [{"systemMessage": {"systemMessage": "you are the director"}}]})
        );
        assert_eq!(
            outcome.write,
            MarkWrite {
                briefing: Some(BriefingMark {
                    conversation: CONVERSATION.to_string(),
                    hash: fingerprint("you are the director"),
                    at_ms: NOW,
                }),
                nudged_id: None,
            }
        );
    }

    #[test]
    fn a_launch_that_was_judged_says_and_writes_nothing_without_unread_mail() {
        // The shell gives no briefing once `briefing_due` is false.
        let marks = briefed("b");
        for _ in 0..3 {
            let outcome = pre(None, 0, &marks);
            assert_eq!(outcome.output, json!({}));
            assert!(
                outcome.write.is_empty(),
                "nothing is written per model call"
            );
        }
    }

    #[test]
    fn the_same_conversation_and_text_in_a_new_launch_only_move_the_time_on() {
        let outcome = pre(
            Some("you are the director"),
            0,
            &briefed("you are the director"),
        );
        assert_eq!(outcome.output, json!({}));
        let briefing = outcome.write.briefing.unwrap();
        assert_eq!(briefing.at_ms, NOW);
        assert_eq!(briefing.hash, fingerprint("you are the director"));
    }

    #[test]
    fn a_new_wording_in_a_new_launch_is_said_again() {
        let outcome = pre(
            Some("roster: worker-1, worker-2"),
            0,
            &briefed("roster: worker-1"),
        );
        assert_eq!(texts(&outcome.output), ["roster: worker-1, worker-2"]);
        assert_eq!(
            outcome.write.briefing.unwrap().hash,
            fingerprint("roster: worker-1, worker-2")
        );
    }

    #[test]
    fn a_new_conversation_is_briefed_even_when_the_text_is_unchanged() {
        let mut marks = briefed("you are the director");
        marks.conversation = Some("an-earlier-conversation".to_string());
        let outcome = pre(Some("you are the director"), 0, &marks);
        assert_eq!(texts(&outcome.output), ["you are the director"]);
        assert_eq!(
            outcome.write.briefing.unwrap().conversation,
            CONVERSATION,
            "recorded against the conversation it was said into"
        );
    }

    #[test]
    fn mail_is_announced_once_per_bundle_and_never_by_its_text() {
        let marks = briefed("b");
        let outcome = pre(None, 5, &marks);
        assert_eq!(texts(&outcome.output), [RELAY_NUDGE_LINE]);
        assert!(!outcome.output.to_string().contains("message body"));
        assert_eq!(
            outcome.write,
            MarkWrite {
                briefing: None,
                nudged_id: Some(5)
            }
        );
        let announced = applied(&marks, &outcome.write);

        // The model calls the invocation hook again in the same turn: quiet.
        let again = pre(None, 5, &announced);
        assert_eq!(again.output, json!({}));
        assert!(again.write.is_empty());

        // It reads the mail, then a new message arrives: a bundle of its own.
        let later = pre(None, 8, &announced);
        assert_eq!(texts(&later.output), [RELAY_NUDGE_LINE]);
        assert_eq!(later.write.nudged_id, Some(8));
    }

    #[test]
    fn a_mark_that_is_ahead_of_the_mail_never_says_the_line_again() {
        // The cursor only moves forward: a message id at or below what was said
        // for (the mail was read and the queue trimmed, say) is not a new bundle.
        let mut marks = briefed("b");
        marks.nudged_id = Some(9);
        for newest in [0, 4, 9] {
            let outcome = pre(None, newest, &marks);
            assert_eq!(outcome.output, json!({}), "{newest}");
            assert!(outcome.write.is_empty(), "{newest}");
            assert_eq!(stop(newest, &marks).output, json!({}), "{newest}");
        }
    }

    #[test]
    fn the_briefing_and_the_line_go_in_together_in_one_write() {
        let outcome = pre(Some("b"), 4, &HookMarks::default());
        assert_eq!(texts(&outcome.output), ["b", RELAY_NUDGE_LINE]);
        assert!(outcome.write.briefing.is_some());
        assert_eq!(outcome.write.nudged_id, Some(4));
    }

    #[test]
    fn stop_continues_once_per_bundle() {
        let marks = briefed("b");
        let outcome = stop(6, &marks);
        assert_eq!(
            outcome.output,
            json!({"decision": "continue", "reason": RELAY_NUDGE_LINE})
        );
        assert_eq!(outcome.write.nudged_id, Some(6));
        assert_eq!(outcome.write.briefing, None);

        // The invocation the continuation starts must not say it twice, and the
        // next Stop with the mail still unread lets the turn end: ignoring the
        // line is for the wake of an idle member to answer, not a loop up to
        // agy's limit.
        let marks = applied(&marks, &outcome.write);
        assert_eq!(pre(None, 6, &marks).output, json!({}));
        let again = stop(6, &marks);
        assert_eq!(again.output, json!({}));
        assert!(again.write.is_empty());

        // A newer message is a bundle of its own.
        assert_eq!(stop(7, &marks).output["decision"], "continue");
    }

    #[test]
    fn stop_allows_the_stop_when_nothing_is_unread() {
        let outcome = stop(0, &HookMarks::default());
        assert_eq!(outcome.output, json!({}));
        assert!(outcome.write.is_empty());
    }

    #[test]
    fn the_fingerprint_is_stable_and_tells_wordings_apart() {
        assert_eq!(fingerprint(""), "cbf29ce484222325");
        assert_eq!(fingerprint("a"), "af63dc4c8601ec8c");
        assert_ne!(fingerprint("roster: a"), fingerprint("roster: b"));
        assert_eq!(fingerprint("x").len(), 16);
    }
}
