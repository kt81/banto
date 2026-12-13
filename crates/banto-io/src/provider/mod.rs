//! Session discovery and parsing.
//!
//! [`SessionProvider`] abstracts the agent product whose sessions we index:
//! Claude Code ([`claude_code`], tolerant JSONL parsing), Codex
//! ([`codex`], a sqlite index) and agy ([`agy`], a sqlite index).
//!
//! [`cache`] memoizes the first one's parsing across reloads. It is not part
//! of the trait: Codex discovery reads a sqlite index rather than parsing
//! every session's text, and costs a couple of milliseconds for the whole
//! set, so there is nothing there worth remembering.

pub mod agy;
pub mod cache;
pub mod claude_code;
pub mod codex;

use std::path::Path;
use std::time::SystemTime;

use crate::file_identity::DirectorySpellings;
use banto_core::model::{AgentKind, SessionId, SessionMeta};

/// A source of sessions (Claude Code today, other agents later).
pub trait SessionProvider {
    /// Which [`AgentKind`] this provider discovers sessions for.
    fn name(&self) -> AgentKind;

    /// Enumerate all sessions under this provider.
    ///
    /// Tolerant by contract: unreadable files, unknown record types and
    /// malformed lines are skipped, never turned into errors. Only a
    /// completely inaccessible provider root is an error.
    fn discover(&self) -> Result<Vec<SessionMeta>, ProviderError>;

    /// Find every session this provider created or updated for `cwd` at or
    /// after `since`, sorted oldest-first by mtime (ties broken by id).
    ///
    /// Used to discover the session id(s) assigned to a `claude` process
    /// that was launched without a known session id (e.g. banto's "new
    /// session" flow, or several auto-spawned brigade Workers landing in the
    /// same cwd at once). Matching is done on the `cwd` recorded *inside*
    /// each candidate file's head record, not by decoding the project
    /// directory name: Claude's cwd-to-directory-name encoding is lossy
    /// (`:`, `\`, `/`, and `.` all collapse to `-`), so a renamed project can
    /// leave files with different recorded cwd values in the same directory.
    /// The recorded cwd is compared with [`DirectorySpellings::names`], not with
    /// `==`: an agent reports a symlink's target, the case it was typed in, or
    /// Codex's `\\?\` canonical form. That is a text comparison, so a recorded
    /// path on a share that is down costs nothing.
    ///
    /// `since` is compared against each file's filesystem mtime, which can
    /// have coarse resolution; callers should capture `since` a moment
    /// *before* launching the new session so a file created in the same
    /// clock tick is not missed. An mtime says when a session was last written,
    /// not when it began, so the Claude Code provider also requires the first
    /// dated record of the transcript to be at or after `since`, and offers no
    /// file whose head has none it can read.
    ///
    /// Read-only: unreadable or broken files are skipped, and a missing
    /// `projects` directory yields an empty result.
    ///
    /// Callers needing to disambiguate a batch (several new sessions
    /// launched into the same cwd around the same instant) should fetch
    /// every match once via this method and assign candidates to pending
    /// entries themselves, excluding ids already claimed elsewhere — see
    /// [`Self::find_new_session`] for the single-best case.
    ///
    /// Asked again and again about one directory (discovery polls every pass),
    /// build its [`DirectorySpellings`] once and use
    /// [`Self::find_new_sessions_in`]; this form does that for a single ask.
    fn find_new_sessions(&self, cwd: &Path, since: SystemTime) -> Vec<SessionId> {
        self.find_new_sessions_in(&DirectorySpellings::of(cwd), since)
    }

    /// [`Self::find_new_sessions`] for a spawn directory whose spellings are
    /// already known: the one method an implementation provides.
    fn find_new_sessions_in(
        &self,
        spawned: &DirectorySpellings,
        since: SystemTime,
    ) -> Vec<SessionId>;

    /// Find the single most-recently created/updated session for `cwd` at or
    /// after `since` — the newest element of [`Self::find_new_sessions`]
    /// (same id tie-break). Collides when several sessions land in the same
    /// cwd at once — see [`Self::find_new_sessions`] for that scenario and
    /// the batch alternative.
    fn find_new_session(&self, cwd: &Path, since: SystemTime) -> Option<SessionId> {
        self.find_new_sessions(cwd, since).pop()
    }
}

/// Errors that abort discovery entirely (per-file/per-row problems are
/// skipped).
#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    #[error("provider root not accessible: {0}")]
    Io(#[from] std::io::Error),
    /// A provider database exists but could not be opened or queried — e.g.
    /// corrupt, or locked in a way the read-only open path doesn't tolerate.
    /// A database that simply does not exist yet (Codex never run) is not
    /// this: [`codex`] degrades that to an empty result, the same way
    /// [`claude_code`] degrades a missing `projects/` directory.
    #[error("provider database not accessible: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// agy's conversation index is there and could not be used. Its own text is
    /// the reason the operator reads, so it is not wrapped in another sentence.
    #[error("{0}")]
    Agy(#[from] crate::agy_index::AgyIndexError),
}
