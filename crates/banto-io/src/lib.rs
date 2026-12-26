//! banto-io: the outside world — everything that touches a filesystem,
//! spawns a process, or talks to sqlite. `banto-core` may never depend on
//! this crate (`docs/DISCIPLINE.md` §2); this crate depends on it.
//!
//! Module map:
//! - [`agent_versions`] pull-only readers for upstream agent-version facts
//! - [`agy_home`] the root agy (the Antigravity CLI) stores its state under, plus the index and presence paths
//! - [`agy_index`] agy's conversation index (`conversation_summaries.db`), read-only, and the `file://` URI → path conversion
//! - [`agy_presence`] whether agy has a conversation open, read from its presence file without taking a lock
//! - [`agy_install`] the files and the `agy` process behind `banto agy install` / `uninstall` / `check` (the one place banto writes in agy's home)
//! - [`brigade_log`] the opt-in plain-text log of brigade messages (`[brigade] message_log`)
//! - [`claude_home`] the root Claude Code stores its state under, plus its subdirs
//! - [`claude_model`] the model and effort a Claude member last answered with (read from its own transcript)
//! - [`codex_activity`] whether a Codex session is busy or idle right now (the relay engine's Codex-side signal)
//! - [`codex_briefing`] whether a resumed Codex member already holds its brigade briefing (read from its rollout)
//! - [`codex_catalog`] the model catalog compiled into the installed Codex (`codex debug models --bundled`)
//! - [`codex_home`] the root the Codex CLI stores its state under: threads/logs db, rollout tree
//! - [`codex_liveness`] Codex session liveness via `logs_2.sqlite` (the Codex-side double-resume guard)
//! - [`codex_queue`] `codex queue`, which puts a message on a Codex session's queue without typing it into the pane
//! - [`codex_trust`] advisory-only read of whether Codex has trusted banto's own SessionStart hook
//! - [`data_dir`] banto's own data directory: where the database, MCP configs, consultation
//!   requests and message logs live, and the sweep of working files nobody owns any more
//! - [`browser`] showing an address in the operator's browser (the one address banto opens: crit's review page)
//! - [`crit`] running `crit`, the Plan reviewer the operator may configure
//! - [`crit_listen`] the ear on a crit daemon after its first Finish (`GET /api/wait-for-event`)
//! - [`config`]  loading `banto_core::config`'s types from disk
//! - [`dir_listing`] the subdirectories of one directory, for the new-session dialog's Tab
//! - [`directory_trust`] advisory-only read of whether Claude Code has trusted a given cwd (feeds one status notice, gates nothing)
//! - [`file_identity`] which directory or file a path leads to, by the filesystem's own identity rather than its spelling
//! - [`input`] raw terminal events, read and timestamped off their own thread
//! - [`instance_lock`] the exclusive lock that keeps a second banto UI off one database
//! - [`memory`] the shared memory on disk: which project a directory is, `projects.toml`, and each project's memory files
//! - [`provider`] session discovery + tolerant JSONL parsing (Claude Code) / sqlite (Codex)
//! - [`pty`]     PTY host abstraction (portable-pty-psmux)
//! - [`sqlite_ro`] read-only access to a Codex sqlite database Codex may be actively writing
//! - [`status`]  live-session state (the I/O half; bucketing is core's) — Claude Code only, deliberately
//! - [`store`]   sqlite: groups/pins/archived, brigades
//! - [`watch`]   filesystem watching (notify) for live updates

pub mod agent_versions;
pub mod agy_home;
pub mod agy_index;
pub mod agy_install;
pub mod agy_presence;
pub mod agy_trust;
pub mod brigade_log;
pub mod browser;
pub mod claude_home;
pub mod claude_model;
pub mod codex_activity;
pub mod codex_briefing;
pub mod codex_catalog;
pub mod codex_home;
pub mod codex_liveness;
pub mod codex_queue;
pub mod codex_trust;
pub mod config;
pub mod config_edit;
pub mod crit;
pub mod crit_listen;
pub mod data_dir;
pub mod dir_listing;
pub mod directory_trust;
pub mod file_identity;
pub mod input;
pub mod instance_lock;
pub mod memory;
pub mod pane_log;
pub mod provider;
pub mod pty;
pub mod sigterm;
pub(crate) mod sqlite_ro;
pub mod status;
pub mod store;
pub mod terminal_input;
pub mod wake_log;
pub mod watch;

pub mod agy_idle;
