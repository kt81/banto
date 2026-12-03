//! What `banto list --json`, `banto archive` and `banto unarchive` share: opening
//! the database the way `_mcp` does, reading the session list once, and how a
//! call ends.
//!
//! The decisions (which rows, what a refusal says) are `banto_core::listing` and
//! `banto_core::archiving`; this is the I/O around them.

use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use anyhow::{Context, Result};
use banto_core::consultation;
use banto_core::listing::{self, Facts};
use banto_core::model::{AgentKind, SessionRow};
use banto_core::status::AgeThresholds;
use banto_io::claude_home::ClaudeHome;
use banto_io::codex_home::CodexHome;
use banto_io::store::{SCHEMA_VERSION, Store, StoreError};

use crate::session;

/// The database is not one this build can use as it stands: missing, or at
/// another schema. A program reads it as "run the UI's banto". 1 is every other
/// failure and clap's own usage errors are 2.
pub(crate) const EXIT_REFUSED: i32 = 3;

/// The call named ids the session list does not show, and nothing was written.
/// Separate from [`EXIT_REFUSED`]: that one is about where the command ran, this
/// one about what it was told.
pub(crate) const EXIT_UNLISTED: i32 = 4;

/// How a call ends.
pub(crate) enum Done {
    /// The whole standard output.
    Stdout(String),
    /// The whole standard error; the standard output stays empty.
    Refused { message: String, code: i32 },
}

impl Done {
    pub(crate) fn finish(self) -> Result<()> {
        match self {
            Done::Stdout(text) => {
                use std::io::Write;
                std::io::stdout()
                    .write_all(text.as_bytes())
                    .context("failed to write the answer")
            }
            Done::Refused { message, code } => {
                eprintln!("{message}");
                std::process::exit(code);
            }
        }
    }
}

pub(crate) enum Opened {
    Ready(Store),
    Refused(String),
}

/// Opens the database with [`Store::open_current`], so a call never creates it,
/// never migrates it and takes no instance lock: it can run beside the UI.
/// `command` is what the operator typed, for the words of a refusal.
pub(crate) fn open(command: &str, db_path: &Path) -> Result<Opened> {
    if !db_path.exists() {
        return Ok(Opened::Refused(listing::refuse_missing_database(
            command, db_path,
        )));
    }
    match Store::open_current(db_path) {
        Ok(store) => Ok(Opened::Ready(store)),
        Err(StoreError::SchemaMismatch { found }) => Ok(Opened::Refused(listing::refuse_schema(
            command,
            db_path,
            found,
            SCHEMA_VERSION,
        ))),
        Err(err) => Err(err).with_context(|| format!("could not open {}", db_path.display())),
    }
}

/// The session list as the UI builds it at startup, with archived sessions
/// still in it: the rows (Codex's own archived ones already dropped) and what
/// the store says about them.
pub(crate) struct Snapshot {
    pub(crate) rows: Vec<SessionRow>,
    pub(crate) facts: Facts,
}

/// Reads the list. A store read that fails is an error, never an empty answer.
pub(crate) fn snapshot(
    store: &Store,
    db_path: &Path,
    claude_home: &ClaudeHome,
    codex_home: Option<&CodexHome>,
    thresholds: &AgeThresholds,
    enabled: &BTreeSet<AgentKind>,
) -> Result<Snapshot> {
    // Discovery first and the store after, as the UI's reload does.
    let mut metas = session::discover_all(claude_home, codex_home, enabled, None)
        .context("failed to read sessions")?;
    let ledger = store
        .read_ledger()
        .with_context(|| format!("could not read {}", db_path.display()))?;

    consultation::apply_titles(
        &mut metas,
        &ledger.consultation_titles,
        &ledger.planner_titles,
    );
    let rows = session::rows_from_metas(metas, claude_home, codex_home, thresholds);
    let archived: HashSet<String> = ledger.archived.into_iter().map(|id| id.0).collect();
    let rows = listing::mark_archived(rows, &archived);

    let groups = listing::groups_by_name(ledger.groups);
    let facts = Facts {
        hidden: ledger.hidden.into_iter().map(|id| id.0).collect(),
        directors: ledger.directors.into_iter().map(|id| id.0).collect(),
        pinned: ledger.pinned.into_iter().map(|id| id.0).collect(),
        session_group: listing::session_groups(&groups, &ledger.group_members),
        groups,
    };
    Ok(Snapshot { rows, facts })
}
