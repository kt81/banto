//! `banto archive <id>...` and `banto unarchive <id>...`: the list's `d` key for
//! a program.
//!
//! The order is the one that keeps a refusal free: settle the ids (read the list
//! and the store, check every id against it), and only then write, all of them in
//! one `BEGIN IMMEDIATE` transaction. A call that names one id the list does not
//! show writes nothing for any of them.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context, Result};
use banto_core::archiving;
use banto_core::model::{AgentKind, SessionId};
use banto_core::status::AgeThresholds;
use banto_io::claude_home::ClaudeHome;
use banto_io::codex_home::CodexHome;

use crate::ledger_cli::{self, Done, EXIT_REFUSED, EXIT_UNLISTED, Opened};

#[derive(Clone, Copy)]
pub(crate) enum Direction {
    Archive,
    Unarchive,
}

impl Direction {
    fn command(self) -> &'static str {
        match self {
            Direction::Archive => "banto archive",
            Direction::Unarchive => "banto unarchive",
        }
    }
}

/// `ids` are each once ([`archiving::request`], [`archiving::ids_from_stdin`]).
/// None at all is a call that changes nothing and says so: a pipeline whose
/// filter matched nothing selected nothing, and that is not a failure.
pub(crate) fn run(
    direction: Direction,
    ids: &[String],
    db_path: &Path,
    claude_home: &ClaudeHome,
    codex_home: Option<&CodexHome>,
    thresholds: &AgeThresholds,
    enabled: &BTreeSet<AgentKind>,
) -> Result<Done> {
    let command = direction.command();
    let mut store = match ledger_cli::open(command, db_path)? {
        Opened::Ready(store) => store,
        Opened::Refused(message) => {
            return Ok(Done::Refused {
                message,
                code: EXIT_REFUSED,
            });
        }
    };
    let snapshot = ledger_cli::snapshot(
        &store,
        db_path,
        claude_home,
        codex_home,
        thresholds,
        enabled,
    )?;
    let unlisted = archiving::unlisted(ids, &snapshot.rows, &snapshot.facts.hidden);
    if !unlisted.is_empty() {
        return Ok(Done::Refused {
            message: archiving::refuse_unlisted(command, &unlisted),
            code: EXIT_UNLISTED,
        });
    }

    let session_ids: Vec<SessionId> = ids.iter().cloned().map(SessionId).collect();
    let changed = if session_ids.is_empty() {
        Vec::new()
    } else {
        match direction {
            Direction::Archive => store.archive_sessions(&session_ids),
            Direction::Unarchive => store.unarchive_sessions(&session_ids),
        }
        .with_context(|| format!("could not write {}", db_path.display()))?
    };
    Ok(Done::Stdout(archiving::outcome_json(
        db_path, ids, &changed,
    )))
}
