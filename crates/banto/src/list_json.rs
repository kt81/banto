//! `banto list --json`: the session list as a program reads it.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::Result;
use banto_core::listing;
use banto_core::model::AgentKind;
use banto_core::status::AgeThresholds;

use crate::ledger_cli::{self, Done, EXIT_REFUSED, EXIT_UNREADABLE, Homes, Opened};

const COMMAND: &str = "banto list --json";

pub(crate) fn build(
    db_path: &Path,
    homes: &Homes,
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
    let snapshot = ledger_cli::snapshot(&store, db_path, homes, thresholds, enabled)?;
    let listed = listing::listed(&snapshot.rows, &snapshot.facts);
    let json = listing::to_json(db_path, &listed);
    // The readable products are the answer, whole and well formed; what is
    // missing is said on standard error and in the exit status.
    if snapshot.unreadable.is_empty() {
        Ok(Done::Stdout(json))
    } else {
        Ok(Done::Partial {
            stdout: json,
            notice: listing::unreadable_notice(COMMAND, &snapshot.unreadable),
            code: EXIT_UNREADABLE,
        })
    }
}
