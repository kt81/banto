//! Filesystem watching for live TUI updates (phase 3).
//!
//! Watches `<claude_home>/projects/`, `<claude_home>/sessions/`, and —
//! when a Codex home resolves — `<codex_home>/sessions/` and filtered events
//! for its `session_index.jsonl`, and — when agy is listed — two files of
//! `<gemini_home>/antigravity-cli/`, with `notify`, debouncing bursts
//! into coarse per-root change events:
//! - [`debounce`] holds the debounce/merge logic as a pure function of
//!   recorded timestamps and an injected `now`; fully unit-tested without a
//!   real clock or filesystem.
//! - [`source`] wraps the real `notify` watcher behind [`ChangeSource`], so
//!   callers (and their tests) depend on the trait rather than on `notify`
//!   directly.
//!
//! The watch of agy's index is not enough on macOS: FSEvents reports a commit to an
//! `-wal` its writer holds open only when the writer closes it, so a new
//! conversation's row can arrive about 30 s late. The shell stamps the two files on
//! its tick as well (`banto_io::agy_index::index_stamp`); see
//! `docs/requirements/agy-data-sources-observed-macos-2026-12-10.md`.
//!
//! A typical caller polls once per UI tick: drain raw changes from a
//! [`ChangeSource`] into a [`Debouncer`], then call [`Debouncer::poll`] with
//! the current time to get the roots that should trigger a re-sync.

mod debounce;
mod live;
mod source;

pub use debounce::Debouncer;
pub use live::LiveWatch;
pub use source::{ChangeSource, NotifyChangeSource, WatchError};

use std::time::SystemTime;

/// Which watched root a change was observed under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum WatchRoot {
    /// `<claude_home>/projects/`: session `.jsonl` files (provider discovery).
    Projects,
    /// `<claude_home>/sessions/`: live-state `<pid>.json` files (activity).
    Sessions,
    /// Codex rollout files or name-index changes (provider discovery).
    /// Never fires when no Codex home was resolved; excludes sqlite and log
    /// activity under the home.
    CodexSessions,
    /// agy's session index, `conversation_summaries.db`, and its write-ahead log
    /// beside it. Never fires when agy is not listed (no agy home, or not on
    /// Windows); no other file of that directory, `-shm` included, counts.
    AgySessions,
}

/// One raw, un-debounced change observed under a [`WatchRoot`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawChange {
    pub root: WatchRoot,
    pub at: SystemTime,
}
