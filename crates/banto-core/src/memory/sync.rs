//! The rules of `banto memory sync`: one project's memories on this machine and
//! in a folder of a Git repository, compared with what the two last held alike.
//! `banto_io::memory` reads both sides and carries out what is decided here.
//!
//! - [`decide`] what to send, receive, remove, copy or leave alone
//! - [`base`] the record of what was last alike, as it is kept on disk
//! - [`marker`] the file that says a repository is banto's, and its format
//! - [`namespace`] the project's folder in the repository, from its `origin`
//! - [`secrets`] what must not be sent
//! - [`text`] the list a person approves, and its confirmation code

use std::collections::BTreeMap;

pub mod base;
pub mod decide;
pub mod marker;
pub mod namespace;
pub mod secrets;
pub mod text;

/// What one side has under a memory's name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// The file's bytes, which may still not be a memory.
    File(Vec<u8>),
    /// Something is there that banto does not read: a link, or a file the
    /// system refused to open.
    Unreadable,
}

/// One side's memories: the file names less `.md`, as that side spells them.
pub type Side = BTreeMap<String, Found>;

/// The revision each memory had when both sides were last seen to hold it alike.
pub type Revisions = BTreeMap<String, String>;

/// One file to write or remove, on either side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub id: String,
    /// The revision there when this was decided; `None` if nothing was. A side
    /// that holds something else by now is not changed.
    pub expect: Option<String>,
    /// The bytes to be there afterwards; `None` removes the file.
    pub then: Option<Vec<u8>>,
}
