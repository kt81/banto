//! The list a person approves before anything changes, and the code that ties a
//! later `--yes` to it. Titles come from files, so everything shown goes through
//! [`plain`].

use std::path::Path;

use sha2::{Digest, Sha256};

use super::Change;
use super::decide::{Decision, Item, ItemKind, Reason};
use super::namespace::display_url;
use super::secrets;
use crate::memory::report::plain;

/// What one list is about.
#[derive(Debug, Clone, Copy)]
pub struct Listing<'a> {
    /// As configured; shown without any password.
    pub repository: &'a str,
    pub namespace: &'a str,
    /// Memories the folder holds now; 0 for a folder that is not there yet.
    pub remote_count: usize,
    /// The sync will also write the repository's marker file.
    pub write_marker: bool,
    pub decision: &'a Decision,
}

impl Listing<'_> {
    /// No file on either side would change, so there is nothing to ask about.
    pub fn changes_nothing(&self) -> bool {
        self.decision.local.is_empty() && self.decision.remote.is_empty()
    }
}

fn memories(n: usize) -> String {
    format!("{n} {}", if n == 1 { "memory" } else { "memories" })
}

/// The groups in the order they are listed.
const GROUPS: usize = 10;

fn group(kind: &ItemKind) -> usize {
    match kind {
        ItemKind::SendNew => 0,
        ItemKind::SendChanged => 1,
        ItemKind::ReceiveNew => 2,
        ItemKind::ReceiveChanged => 3,
        ItemKind::RemoveHere => 4,
        ItemKind::RemoveThere { .. } => 5,
        ItemKind::Conflict { .. } => 6,
        ItemKind::DatesOnly => 7,
        ItemKind::Stopped { .. } => 8,
        ItemKind::LeftAlone(_) => 9,
    }
}

/// Each group's heading, and its name in the line of counts.
const HEADINGS: [(&str, &str); GROUPS] = [
    ("Send, new", "new to send"),
    ("Send, changed", "changed to send"),
    ("Receive, new", "new to receive"),
    ("Receive, changed", "changed to receive"),
    (
        "Remove here (deleted elsewhere; the repository's history keeps the old text)",
        "to remove here",
    ),
    (
        "Remove from the repository (its history keeps the old text)",
        "to remove from the repository",
    ),
    (
        "Conflicts (changed on both sides; both texts are kept)",
        "in conflict",
    ),
    (
        "Only the dates differ (the repository's file replaces the one here)",
        "differing in dates only",
    ),
    (
        "Not sent: holds what looks like a secret",
        "stopped as a secret",
    ),
    ("Left alone", "left alone"),
];

fn reason_text(reason: &Reason, id: &str) -> String {
    match reason {
        Reason::UnreadableHere => "the file here cannot be read as a memory (broken front \
             matter, a link, or an ending other than lower-case .md); fix, rename or remove it"
            .to_string(),
        Reason::UnreadableThere => "the file in the repository cannot be read as a memory \
             (broken front matter, a link, or an ending other than lower-case .md); fix, rename \
             or remove it there"
            .to_string(),
        Reason::CaseClash => format!(
            "another id differs from {} only in letter case; rename one of the two, file and id",
            plain(id)
        ),
        Reason::LocalOnly => "marked local_only, so not sent; take the mark off to send it".into(),
        Reason::LocalOnlyButThere => "marked local_only, but the repository has a copy: delete \
             it there, or take the mark off"
            .to_string(),
        Reason::LocalOnlyChangedThere => "marked local_only here and changed in the repository \
             since; take the mark off to have the two compared (a conflict keeps both)"
            .to_string(),
        Reason::LocalOnlyThere => "the file in the repository says local_only; take that line \
             out there"
            .to_string(),
        Reason::CopyInTheWay { copy } => format!(
            "its conflict copy would take the id {}, which is not free (a file under it cannot \
             be read, is being removed, is local_only in the repository, or spells it in other \
             letter case); sync again, and if this stays, fix, rename or remove that file",
            plain(copy)
        ),
        Reason::CopyUnmade => "it cannot be written out as a conflict copy (a value in its front \
             matter holds a line of +++); edit that value"
            .to_string(),
    }
}

/// A title as it may be shown: on one line, and not at all if it holds what
/// must not leave the machine, since the list is read by an agent too. The id
/// beside it still names the memory.
pub fn shown_title(title: &str) -> String {
    match secrets::find(title.as_bytes()) {
        Some(kind) => format!("(title hidden, it holds what looks like a secret: {kind})"),
        None => plain(title),
    }
}

fn line(item: &Item) -> String {
    let title = match &item.title {
        Some(title) => shown_title(title),
        None => format!("(no readable title, id {})", plain(&item.id)),
    };
    let place = if item.here {
        format!("{}.md", plain(&item.id))
    } else {
        "(in the repository only)".to_string()
    };
    let note = match &item.kind {
        ItemKind::RemoveThere {
            now_local_only: true,
        } => "  [now local_only: stays on this machine]".to_string(),
        ItemKind::Conflict { copy } => format!(
            "  [the repository's text stays under this id; this machine's becomes a new memory, \
             {}]",
            plain(copy)
        ),
        ItemKind::Stopped { secret } => format!(
            "  [{}: rewrite the memory without it, then sync again]",
            plain(secret)
        ),
        ItemKind::LeftAlone(reason) => format!("  [{}]", reason_text(reason, &item.id)),
        _ => String::new(),
    };
    format!("  {title}  {place}{note}\n")
}

/// The non-empty groups, a blank line before each, and their counts.
fn groups(items: &[Item]) -> (String, Vec<String>) {
    let mut text = String::new();
    let mut counts = Vec::new();
    for (at, (heading, counted)) in HEADINGS.iter().enumerate() {
        let lines: Vec<String> = items
            .iter()
            .filter(|item| group(&item.kind) == at)
            .map(line)
            .collect();
        if !lines.is_empty() {
            text.push_str(&format!(
                "\n{heading} ({}):\n{}",
                lines.len(),
                lines.concat()
            ));
            counts.push(format!("{} {counted}", lines.len()));
        }
    }
    (text, counts)
}

/// The whole list, ending in the line of counts where the question is asked.
/// Each line names its file alone; `memories_dir`, where the files are here, is
/// said once above them.
pub fn list_text(listing: &Listing, memories_dir: &Path) -> String {
    let url = plain(&display_url(listing.repository));
    let folder = plain(listing.namespace);
    let (body, counts) = groups(&listing.decision.items);
    let here = plain(&memories_dir.display().to_string());
    let here = format!("Memories here: {here}\n");
    if listing.changes_nothing() {
        let (except, here) = if body.is_empty() {
            (".", String::new())
        } else {
            (", except for these:", here)
        };
        return format!(
            "Nothing to change: this project's memories and {folder} in {url} are alike{except}\n\
             {here}{body}"
        );
    }
    let holds = match listing.remote_count {
        0 => "new".to_string(),
        n => format!("holds {}", memories(n)),
    };
    let marker = if listing.write_marker {
        "The repository is empty: the file that marks it as banto's will be written too.\n"
    } else {
        ""
    };
    format!(
        "Repository: {url}\nFolder: {folder} ({holds})\n{here}{marker}{body}\nIn all: {}.\n",
        counts.join(", ")
    )
}

/// Twelve hex digits of everything the list stands for, the bytes that would be
/// written included: the same while nothing changes, another once anything does.
pub fn confirmation_code(listing: &Listing) -> String {
    let mut hash = Sha256::new();
    // Each field with its length, so that no two lists run together alike.
    let mut field = |bytes: &[u8]| {
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(bytes);
    };
    field(listing.repository.as_bytes());
    field(listing.namespace.as_bytes());
    field(&[u8::from(listing.write_marker)]);
    let decision = listing.decision;
    for (side, changes) in [("here", &decision.local), ("there", &decision.remote)] {
        for Change { id, expect, then } in changes {
            field(side.as_bytes());
            field(id.as_bytes());
            // A revision is never empty, and a removal is not an empty file.
            field(expect.as_deref().unwrap_or("").as_bytes());
            field(&[u8::from(then.is_some())]);
            field(then.as_deref().unwrap_or_default());
        }
    }
    for item in &decision.items {
        field(format!("{item:?}").as_bytes());
    }
    hash.finalize()[..6]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// After the list, for a caller that is not a terminal and so cannot be asked.
/// `command_line` is how this call of banto was started, so that the next one
/// looks in the same places.
pub fn ask_through_the_agent(code: &str, command_line: &str) -> String {
    format!(
        "Nothing has been changed. Show this list to the user. Only after their OK, run:\n  \
         {command_line} memory sync --yes {code}\n"
    )
}

/// Before the new list, when `--yes` named a code that no longer fits.
pub fn stale_code(given: &str) -> String {
    format!(
        "The code {} does not fit what would happen now: something changed since its list was \
         made, or it was mistyped. Nothing has been changed. This is the list as it is now.\n",
        plain(given)
    )
}

#[cfg(test)]
mod tests;
