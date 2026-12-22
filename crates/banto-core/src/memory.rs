//! The shared memory's pure rules: what a memory file holds, which project a
//! directory belongs to, and what the five `memory_*` tools answer. Files,
//! locks and entropy are the caller's; time and randomness arrive as arguments
//! (`docs/DISCIPLINE.md` §3).
//!
//! - [`id`] memory and project ids, and a file's revision
//! - [`time`] the timestamps a memory carries
//! - [`note`] a memory file: TOML front matter and a Markdown body
//! - [`project`] path rules, `.git` files, exclusions and `projects.toml`
//! - [`tools`] the five tools' requests, answers and size budget
//! - [`report`] the text `banto memory list` and `search` print
//! - [`sync`] what `banto memory sync` would do, decided and worded

pub mod id;
pub mod note;
pub mod project;
pub mod report;
pub mod sync;
pub mod time;
pub mod tools;

/// Why a memory tool refused. The text is read by the agent that called, so it
/// says what to do next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemoryError {
    InvalidInput(String),
    InvalidId {
        id: String,
    },
    NotFound {
        id: String,
    },
    RevisionMismatch {
        current_revision: Option<String>,
    },
    /// The file is there but cannot be parsed. It is left alone: overwriting it
    /// would throw away whatever a person wrote into it.
    CorruptExisting {
        id: String,
    },
}

impl std::fmt::Display for MemoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidInput(message) => f.write_str(message),
            Self::InvalidId { id } => write!(
                f,
                "invalid memory id {id:?}: use 1 to 64 of A-Z, a-z, 0-9, '_' or '-', \
                 and not a Windows device name"
            ),
            Self::NotFound { id } => write!(f, "no memory has the id {id}"),
            Self::RevisionMismatch { current_revision } => match current_revision {
                Some(revision) => write!(
                    f,
                    "the memory changed since you read it (current revision: {revision}); \
                     read it again with memory_read, then retry"
                ),
                None => f.write_str("the memory no longer exists; check with memory_list"),
            },
            Self::CorruptExisting { id } => write!(
                f,
                "the file of memory {id} cannot be parsed, so it was left as it is; \
                 it has to be fixed or removed by hand"
            ),
        }
    }
}

impl std::error::Error for MemoryError {}
