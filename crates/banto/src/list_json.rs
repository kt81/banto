//! `banto list --json`: the session list as a program reads it.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::Result;
use banto_core::listing;
use banto_core::model::AgentKind;
use banto_core::status::AgeThresholds;
use banto_io::claude_home::ClaudeHome;
use banto_io::codex_home::CodexHome;

use crate::ledger_cli::{self, Done, EXIT_REFUSED, Opened};

const COMMAND: &str = "banto list --json";

pub(crate) fn build(
    db_path: &Path,
    claude_home: &ClaudeHome,
    codex_home: Option<&CodexHome>,
    thresholds: &AgeThresholds,
    enabled: &BTreeSet<AgentKind>,
) -> Result<Done> {
    let store = match ledger_cli::open(COMMAND, db_path)? {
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
    let listed = listing::listed(&snapshot.rows, &snapshot.facts);
    Ok(Done::Stdout(listing::to_json(db_path, &listed)))
}
