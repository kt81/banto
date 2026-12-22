use std::path::Path;

use super::*;
use crate::memory::note::{FrontMatter, format_memory};
use crate::memory::sync::decide::decide;
use crate::memory::sync::{Found, Revisions, Side};

const URL: &str = "git@github.com:someone/memories.git";
const FOLDER: &str = "github.com/someone/project";

fn file(id: &str, title: &str, body: &str, day: u32, local_only: bool) -> Found {
    let front = FrontMatter {
        id: id.to_string(),
        title: title.to_string(),
        description: "d".to_string(),
        created_at: "2026-12-01T00:00:00.000Z".to_string(),
        updated_at: format!("2026-12-{day:02}T00:00:00.000Z"),
        tags: Vec::new(),
        local_only,
    };
    Found::File(format_memory(&front, body).unwrap().into_bytes())
}

fn plain_file(id: &str, title: &str, body: &str) -> Found {
    file(id, title, body, 2, false)
}

fn side(files: &[(&str, Found)]) -> Side {
    files
        .iter()
        .map(|(id, found)| (id.to_string(), found.clone()))
        .collect()
}

fn base(files: &[(&str, Found)]) -> Revisions {
    files
        .iter()
        .map(|(id, found)| match found {
            Found::File(bytes) => (id.to_string(), crate::memory::id::compute_revision(bytes)),
            Found::Unreadable => panic!(),
        })
        .collect()
}

fn secret(bytes: &[u8]) -> Option<&'static str> {
    bytes
        .windows(6)
        .any(|w| w == b"SECRET")
        .then_some("GitHub token")
}

const DIR: &str = "/data/memories/projects/P";

fn dir() -> &'static Path {
    Path::new(DIR)
}

fn listing(decision: &Decision, remote_count: usize, write_marker: bool) -> Listing<'_> {
    Listing {
        repository: URL,
        namespace: FOLDER,
        remote_count,
        write_marker,
        decision,
    }
}

fn first_send() -> Decision {
    let local = side(&[
        ("n1", plain_file("n1", "Build with cargo", "a")),
        ("n2", plain_file("n2", "Release steps", "b")),
    ]);
    decide(&local, &Side::new(), &Revisions::new(), &secret)
}

/// Every group at least once.
fn mixed() -> Decision {
    let old = |id: &str, title: &str| plain_file(id, title, "old");
    let new = |id: &str, title: &str| file(id, title, "new", 3, false);
    let other = |id: &str, title: &str| file(id, title, "other", 4, false);
    let agreed: Vec<(&str, Found)> = [
        ("changed-here", "Changed here"),
        ("changed-there", "Changed there"),
        ("deleted-here", "Deleted here"),
        ("deleted-there", "Deleted there"),
        ("late", "Marked later"),
        ("both", "Changed on both"),
    ]
    .map(|(id, title)| (id, old(id, title)))
    .into();
    let local = side(&[
        ("sent", new("sent", "Only here")),
        ("changed-here", new("changed-here", "Changed here")),
        ("changed-there", old("changed-there", "Changed there")),
        ("deleted-there", old("deleted-there", "Deleted there")),
        ("late", file("late", "Marked later", "old", 5, true)),
        ("both", new("both", "Changed on both")),
        ("dates", file("dates", "Dates", "same", 6, false)),
        ("token", new("token", "Has a SECRET")),
        ("kept", file("kept", "Never sent", "x", 2, true)),
        ("broken", Found::File(b"no front matter".to_vec())),
    ]);
    let remote = side(&[
        ("received", new("received", "Only there")),
        ("changed-here", old("changed-here", "Changed here")),
        ("changed-there", new("changed-there", "Changed there")),
        ("deleted-here", old("deleted-here", "Deleted here")),
        ("late", old("late", "Marked later")),
        ("both", other("both", "Changed on both")),
        ("dates", file("dates", "Dates", "same", 7, false)),
    ]);
    decide(&local, &remote, &base(&agreed), &secret)
}

#[test]
fn a_first_send_reads_as_this() {
    let decision = first_send();
    let text = list_text(&listing(&decision, 0, true), dir());
    assert_eq!(
        text,
        format!(
            "Repository: {URL}\n\
             Folder: {FOLDER} (new)\n\
             Memories here: {DIR}\n\
             The repository is empty: the file that marks it as banto's will be written too.\n\
             \n\
             Send, new (2):\n  \
             Build with cargo  n1.md\n  \
             Release steps  n2.md\n\
             \n\
             In all: 2 new to send.\n"
        )
    );
}

#[test]
fn a_mixed_list_has_every_group_in_order_with_its_count() {
    let decision = mixed();
    let text = list_text(&listing(&decision, 7, false), dir());
    let copy = decision
        .items
        .iter()
        .find_map(|item| match &item.kind {
            ItemKind::Conflict { copy } => Some(copy.clone()),
            _ => None,
        })
        .unwrap();
    let expected = format!(
        "Repository: {URL}
Folder: {FOLDER} (holds 7 memories)
Memories here: {DIR}

Send, new (1):
  Only here  sent.md

Send, changed (1):
  Changed here  changed-here.md

Receive, new (1):
  Only there  (in the repository only)

Receive, changed (1):
  Changed there  changed-there.md

Remove here (deleted elsewhere; the repository's history keeps the old text) (1):
  Deleted there  deleted-there.md

Remove from the repository (its history keeps the old text) (2):
  Deleted here  (in the repository only)
  Marked later  late.md  [now local_only: stays on this machine]

Conflicts (changed on both sides; both texts are kept) (1):
  Changed on both  both.md  [the repository's text stays under this id; this machine's becomes a new memory, {copy}]

Only the dates differ (the repository's file replaces the one here) (1):
  Dates  dates.md

Not sent: holds what looks like a secret (1):
  Has a SECRET  token.md  [GitHub token: rewrite the memory without it, then sync again]

Left alone (2):
  (no readable title, id broken)  broken.md  [the file here cannot be read as a memory (broken front matter, a link, or an ending other than lower-case .md); fix, rename or remove it]
  Never sent  kept.md  [marked local_only, so not sent; take the mark off to send it]

In all: 1 new to send, 1 changed to send, 1 new to receive, 1 changed to receive, 1 to remove here, 2 to remove from the repository, 1 in conflict, 1 differing in dates only, 1 stopped as a secret, 2 left alone.
",
    );
    assert_eq!(text, expected);
}

#[test]
fn nothing_to_change_is_one_line_and_what_was_left_alone() {
    let same = side(&[("n1", plain_file("n1", "Same", "a"))]);
    let alike = decide(&same, &same, &Revisions::new(), &secret);
    let listing_of_alike = listing(&alike, 1, false);
    assert!(listing_of_alike.changes_nothing());
    assert_eq!(
        list_text(&listing_of_alike, dir()),
        format!("Nothing to change: this project's memories and {FOLDER} in {URL} are alike.\n")
    );

    let mut local = same.clone();
    local.insert("kept".to_string(), file("kept", "Never sent", "x", 2, true));
    let kept = decide(&local, &same, &Revisions::new(), &secret);
    assert_eq!(
        list_text(&listing(&kept, 1, false), dir()),
        format!(
            "Nothing to change: this project's memories and {FOLDER} in {URL} are alike, except \
             for these:\nMemories here: {DIR}\n\nLeft alone (1):\n  Never sent  kept.md  [marked \
             local_only, so not sent; take the mark off to send it]\n"
        )
    );
}

#[test]
fn what_a_file_or_the_config_holds_cannot_drive_the_terminal() {
    let title = "a\u{202E}b";
    let local = side(&[("n1", plain_file("n1", title, "x"))]);
    let decision = decide(&local, &Side::new(), &Revisions::new(), &secret);
    let listing = Listing {
        repository: "https://user:hunter2@host/\x1b[2J",
        namespace: "f\x07",
        remote_count: 0,
        write_marker: false,
        decision: &decision,
    };
    let text = list_text(&listing, Path::new("/d\x1b]0;x"));
    assert!(!text.contains("hunter2"), "{text}");
    assert!(
        !text
            .chars()
            .any(|c| (c.is_control() && c != '\n') || c == '\u{202E}'),
        "{text:?}"
    );
    assert!(!stale_code("\x1b").contains('\x1b'));
}

#[test]
fn every_reason_says_something_of_its_own() {
    let reasons = [
        Reason::UnreadableHere,
        Reason::UnreadableThere,
        Reason::CaseClash,
        Reason::LocalOnly,
        Reason::LocalOnlyButThere,
        Reason::LocalOnlyChangedThere,
        Reason::LocalOnlyThere,
        Reason::CopyInTheWay {
            copy: "C".to_string(),
        },
        Reason::CopyUnmade,
    ];
    let texts: std::collections::BTreeSet<String> = reasons
        .iter()
        .map(|reason| reason_text(reason, "n1"))
        .collect();
    assert_eq!(texts.len(), reasons.len());
}

#[test]
fn the_code_is_twelve_hex_digits_and_the_same_for_the_same_list() {
    let (one, two) = (mixed(), mixed());
    let code = confirmation_code(&listing(&one, 7, false));
    assert_eq!(code.len(), 12);
    assert!(code.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(code, confirmation_code(&listing(&two, 7, false)));
    assert!(
        ask_through_the_agent(&code, "banto --data-dir /d")
            .contains(&format!("banto --data-dir /d memory sync --yes {code}"))
    );
}

#[test]
fn the_code_changes_with_anything_the_list_stands_for() {
    let decision = mixed();
    let code = confirmation_code(&listing(&decision, 7, false));
    let same_shape = listing(&decision, 7, false);
    for other in [
        Listing {
            repository: "git@github.com:someone/other.git",
            ..same_shape
        },
        Listing {
            namespace: "other",
            ..same_shape
        },
        Listing {
            write_marker: true,
            ..same_shape
        },
    ] {
        assert_ne!(confirmation_code(&other), code, "{other:?}");
    }
    type Edit = fn(&mut Decision);
    let edits: [(&str, Edit); 9] = [
        ("a byte sent", |d| {
            d.remote[0].then.as_mut().unwrap().push(b'.')
        }),
        ("a byte received", |d| {
            d.local[0].then.as_mut().unwrap().push(b'.')
        }),
        ("an id", |d| d.remote[0].id.push('x')),
        ("an expected revision", |d| {
            d.local[0].expect = Some("other".to_string())
        }),
        ("a removal for an empty file", |d| {
            let change = d.remote.iter_mut().find(|c| c.then.is_none()).unwrap();
            change.then = Some(Vec::new());
        }),
        ("a change moved to the other side", |d| {
            let change = d.local.remove(0);
            d.remote.insert(0, change);
        }),
        ("a title", |d| d.items[0].title = Some("else".to_string())),
        ("a kind", |d| d.items[0].kind = ItemKind::DatesOnly),
        ("an item less", |d| {
            d.items.pop();
        }),
    ];
    for (what, edit) in edits {
        let mut edited = decision.clone();
        edit(&mut edited);
        assert_ne!(
            confirmation_code(&listing(&edited, 7, false)),
            code,
            "{what}"
        );
    }
}

#[test]
fn a_title_that_holds_a_secret_is_named_by_its_kind_alone() {
    let title = "key ghp_abcdefghij0123456789ABCDEFGHIJ012345";
    let local = side(&[("n1", plain_file("n1", title, "x"))]);
    let remote = side(&[("n2", plain_file("n2", title, "y"))]);
    let shown = shown_title(title);
    assert_eq!(
        shown,
        "(title hidden, it holds what looks like a secret: GitHub token)"
    );
    let decision = decide(&local, &remote, &Revisions::new(), &|_| None);
    let text = list_text(&listing(&decision, 1, false), Path::new("memories"));
    assert_eq!(text.matches(&shown).count(), 2, "{text}");
    assert!(!text.contains("ghp_"), "{text}");
}
