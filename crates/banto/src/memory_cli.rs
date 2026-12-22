//! `banto memory list` and `banto memory search <words>...`: what the shared
//! memory of the working directory's project holds, printed for a person.
//!
//! These two read and nothing else. They create no directory and no lock file,
//! register no project and open no database, so running one in a directory banto
//! has never seen leaves the data directory as it was. The agent that wants the
//! same information has the MCP tools; what is shared with them is the matching
//! and the order (`banto_core::memory::tools`), and what is not is the limit on
//! how much comes back: a person asked for the list, and gets all of it.
//!
//! The decisions and the text are `banto_core::memory::report`; the lookup that
//! writes nothing is `banto_io::memory`. This is the wiring between them, and
//! how a call ends.

use std::path::Path;

use banto_core::memory::report;
use banto_core::memory::tools;
use banto_io::data_dir::DataDir;
use banto_io::memory::{ProjectLookup, ProjectMemory, lookup_project};

use crate::ledger_cli::{Done, EXIT_UNREADABLE};

/// Any failure but the ones with their own number below.
pub(crate) const EXIT_FAILED: i32 = 1;

/// The call was not what the command takes: `search` with no word in it.
pub(crate) const EXIT_USAGE: i32 = 2;

/// What the operator asked for.
pub(crate) enum Action<'a> {
    List,
    /// The words as typed, joined by a space.
    Search {
        query: &'a str,
    },
}

impl Action<'_> {
    fn command(&self) -> &'static str {
        match self {
            Action::List => "banto memory list",
            Action::Search { .. } => "banto memory search",
        }
    }
}

/// Reads the memory of the project `cwd` is in and says what it holds.
///
/// `data_dir` is where the operator's banto keeps it, `None` where the platform
/// has no such place. The `[memory]` setting is not consulted: turning it off
/// leaves the memories on disk, and these commands read them as they are.
pub(crate) fn run(action: &Action, data_dir: Option<&DataDir>, cwd: &Path) -> Done {
    let command = action.command();
    let failed = |message: String| Done::Refused {
        message,
        code: EXIT_FAILED,
    };
    // Before anything is read, so that a call with nothing to search for is a
    // usage error whatever the directory holds.
    if let Action::Search { query } = action
        && query.split_whitespace().next().is_none()
    {
        return Done::Refused {
            message: format!("{command}: give at least one word to search for"),
            code: EXIT_USAGE,
        };
    }
    let Some(data_dir) = data_dir else {
        return failed(format!(
            "{command}: banto has no data directory here, so there is no shared memory"
        ));
    };
    let (root, memory) = match lookup_project(data_dir, cwd) {
        Ok(ProjectLookup::Registered { project_id, root }) => {
            match ProjectMemory::open(data_dir, &project_id) {
                Ok(memory) => (root, memory),
                Err(error) => return failed(format!("{command}: {error}")),
            }
        }
        Ok(ProjectLookup::NotRegistered { root }) => {
            return Done::Stdout(report::not_registered(&root));
        }
        Ok(ProjectLookup::Excluded(why)) => return failed(report::refuse_excluded(command, why)),
        Ok(ProjectLookup::NotADirectory) => {
            return failed(report::refuse_not_a_directory(command));
        }
        Err(error) => return failed(format!("{command}: {error}")),
    };
    let (memories, skipped) = match memory.load_all_without_writing() {
        Ok(found) => found.unwrap_or_default(),
        Err(error) => return failed(format!("{command}: {error}")),
    };
    let stdout = match action {
        Action::List => {
            report::list_text(&root, &tools::list_all(&memories), |id| memory.path_of(id))
        }
        Action::Search { query } => match tools::search_all(&memories, query) {
            Ok(hits) => {
                report::search_text(&root, query, memories.len(), &hits, |id| memory.path_of(id))
            }
            Err(error) => {
                return Done::Refused {
                    message: format!("{command}: {error}"),
                    code: EXIT_USAGE,
                };
            }
        },
    };
    if skipped == 0 {
        Done::Stdout(stdout)
    } else {
        Done::Partial {
            stdout,
            notice: report::unreadable_notice(command, memory.dir(), skipped),
            code: EXIT_UNREADABLE,
        }
    }
}
