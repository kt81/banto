//! What a sync does with each memory: the three revisions of an id (the base,
//! this machine's, the repository's) compared, and the changes that follow.
//!
//! Nothing here reads a clock or draws a random number, so the same three maps
//! give the same answer: the confirmation code rests on that, and so does
//! running again after an interrupted sync.

use std::collections::{BTreeMap, BTreeSet};

use sha2::{Digest, Sha256};

use super::{Change, Found, Revisions, Side};
use crate::memory::id::{compute_revision, generate_id};
use crate::memory::note::{Memory, parse_memory, split_front_matter};
use crate::memory::time::parse_rfc3339_utc;

const CONFLICT_TAG: &str = "sync-conflict";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    /// What the list shows, sorted by title then id.
    pub items: Vec<Item>,
    /// In the order to carry out: new files, then overwrites, then removals. A
    /// conflict copy is a new file, so it is written before its original is
    /// overwritten. An original whose copy could not be written must be left.
    pub local: Vec<Change>,
    pub remote: Vec<Change>,
    /// The base once every change has taken place. See
    /// [`Decision::base_to_record`] for when some did not.
    pub base_after: Revisions,
    /// The stored base is not to be trusted and must be removed before anything
    /// is written here. This machine held nothing, so the base was not used;
    /// were it still on disk when a sync stops half way, the next one would find
    /// some memories here and read every other one as deleted.
    pub drop_base_first: bool,
}

impl Decision {
    /// The base to record when the local changes to `skipped` ids were not made
    /// (a session changed the file after it was read): those ids keep what
    /// `before` had. Recording `base_after` for them would have the next sync
    /// send the newer local text over the other side's change.
    pub fn base_to_record(&self, before: &Revisions, skipped: &BTreeSet<String>) -> Revisions {
        let mut base = self.base_after.clone();
        for id in skipped {
            match before.get(id).filter(|_| !self.drop_base_first) {
                Some(revision) => base.insert(id.clone(), revision.clone()),
                None => base.remove(id),
            };
        }
        base
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    /// `None` when neither side's file can be read as a memory.
    pub title: Option<String>,
    /// This machine holds a file under the id as the list is made.
    pub here: bool,
    pub kind: ItemKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemKind {
    SendNew,
    SendChanged,
    ReceiveNew,
    ReceiveChanged,
    RemoveHere,
    /// `now_local_only`: the memory stays on this machine, marked since it was
    /// sent. Otherwise it was deleted here.
    RemoveThere {
        now_local_only: bool,
    },
    /// The repository's text keeps the id and this machine's becomes `copy`.
    Conflict {
        copy: String,
    },
    /// Only the dates differ: the repository's file replaces this machine's.
    DatesOnly,
    Stopped {
        secret: &'static str,
    },
    LeftAlone(Reason),
}

/// Why an id is neither sent nor received. It keeps its base entry, but for
/// [`Reason::LocalOnly`], which has none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    UnreadableHere,
    UnreadableThere,
    /// Another id differs from this one in ASCII case only.
    CaseClash,
    /// `local_only` here and no file there.
    LocalOnly,
    /// `local_only` here with no base, and the repository holds a different
    /// text under the id.
    LocalOnlyButThere,
    /// Sent, then marked `local_only` here, and changed there since.
    LocalOnlyChangedThere,
    /// The repository's file itself says `local_only`.
    LocalOnlyThere,
    /// The id the conflict copy would take holds something that will not stay.
    CopyInTheWay {
        copy: String,
    },
    /// This machine's file cannot be written out again as a copy of itself.
    CopyUnmade,
}

/// What is under one id on one side.
enum State<'a> {
    Absent,
    Unreadable,
    Held(Box<Held<'a>>),
}

struct Held<'a> {
    raw: &'a [u8],
    revision: String,
    memory: Memory,
}

impl<'a> State<'a> {
    fn of(id: &str, side: &'a Side) -> Self {
        match side.get(id) {
            None => Self::Absent,
            Some(Found::Unreadable) => Self::Unreadable,
            Some(Found::File(raw)) => match parse_memory(id, raw) {
                Ok(memory) => Self::Held(Box::new(Held {
                    raw,
                    revision: compute_revision(raw),
                    memory,
                })),
                Err(_) => Self::Unreadable,
            },
        }
    }

    fn held(&self) -> Option<&Held<'a>> {
        match self {
            Self::Held(held) => Some(held),
            _ => None,
        }
    }
}

/// One row of the table.
enum Step {
    /// Gone from both.
    Forget,
    /// `local_only` here and nothing there. A base it had is forgotten, and the
    /// item is the same before and after that is recorded: it is recorded
    /// before the person is asked.
    NotThere,
    Alike,
    Send {
        new: bool,
    },
    Receive {
        new: bool,
    },
    RemoveHere,
    RemoveThere {
        now_local_only: bool,
    },
    DatesOnly,
    Conflict,
    Leave(Reason),
}

fn step(local: &State, remote: &State, base: Option<&String>) -> Step {
    use State::{Absent, Held as On, Unreadable};
    if matches!(local, Unreadable) {
        return Step::Leave(Reason::UnreadableHere);
    }
    if matches!(remote, Unreadable) {
        return Step::Leave(Reason::UnreadableThere);
    }
    if remote.held().is_some_and(|r| r.memory.front.local_only) {
        return Step::Leave(Reason::LocalOnlyThere);
    }
    if let Some(l) = local.held()
        && l.memory.front.local_only
    {
        return match (base, remote.held()) {
            (_, None) => Step::NotThere,
            // No base does not mean never sent: a run stopped after its push
            // writes none, and a record can be lost.
            (None, Some(r)) if same_apart_from_the_mark(l, r) => Step::RemoveThere {
                now_local_only: true,
            },
            (None, Some(_)) => Step::Leave(Reason::LocalOnlyButThere),
            (Some(base), Some(r)) if r.revision == *base => Step::RemoveThere {
                now_local_only: true,
            },
            (Some(_), Some(_)) => Step::Leave(Reason::LocalOnlyChangedThere),
        };
    }
    let is_base = |held: &Held| base.is_some_and(|base| *base == held.revision);
    match (local, remote) {
        (On(l), Absent) if is_base(l) => Step::RemoveHere,
        (On(_), Absent) => Step::Send {
            new: base.is_none(),
        },
        (Absent, On(r)) if is_base(r) => Step::RemoveThere {
            now_local_only: false,
        },
        (Absent, On(_)) => Step::Receive {
            new: base.is_none(),
        },
        (On(l), On(r)) if l.revision == r.revision => Step::Alike,
        (On(_), On(r)) if is_base(r) => Step::Send { new: false },
        (On(l), On(_)) if is_base(l) => Step::Receive { new: false },
        (On(l), On(r)) if differ_in_dates_only(l, r) => Step::DatesOnly,
        (On(_), On(_)) => Step::Conflict,
        (Absent, Absent) => Step::Forget,
        (Unreadable, _) | (_, Unreadable) => unreachable!("left alone above"),
    }
}

/// The front matter as a table, which keeps the keys banto does not know: a
/// file differing in one of those is not the same memory with other dates.
fn front_table(raw: &[u8]) -> Option<(toml::Table, &str)> {
    let (front, body) = split_front_matter(std::str::from_utf8(raw).ok()?)?;
    Some((toml::from_str(front).ok()?, body))
}

/// The file's table and body less what a sync does not count: the dates, and a
/// default that may be written out or left out.
fn essence(held: &Held) -> Option<(toml::Table, String)> {
    let (mut table, body) = front_table(held.raw)?;
    table.remove("created_at");
    table.remove("updated_at");
    if !held.memory.front.local_only {
        table.remove("local_only");
    }
    if held.memory.front.tags.is_empty() {
        table.remove("tags");
    }
    Some((table, body.to_string()))
}

fn differ_in_dates_only(local: &Held, remote: &Held) -> bool {
    essence(local).is_some_and(|l| essence(remote) == Some(l))
}

/// Whether `there` is `marked` as it was before `local_only` was put on it.
fn same_apart_from_the_mark(marked: &Held, there: &Held) -> bool {
    essence(marked).is_some_and(|(mut table, body)| {
        table.remove("local_only");
        essence(there) == Some((table, body))
    })
}

/// The id a conflict copy takes, from the original's id and the text it saves:
/// the same conflict found again gives the same copy.
fn copy_id(original: &str, local: &Held) -> String {
    let ms = parse_rfc3339_utc(&local.memory.front.updated_at)
        .and_then(|(nanos, _)| u64::try_from(nanos.div_euclid(1_000_000)).ok())
        .unwrap_or(0);
    let digest = Sha256::new()
        .chain_update(original)
        .chain_update([0])
        .chain_update(local.raw)
        .finalize();
    let mut entropy = [0; 10];
    entropy.copy_from_slice(&digest[..10]);
    generate_id(ms, entropy)
}

/// The local file again under `copy`, saying what it is. `None` if what comes
/// out does not read back as written: a hand-written value can hold a line of
/// `+++`, which would end the front matter early.
fn conflict_copy(original: &str, copy: &str, local: &Held) -> Option<Vec<u8>> {
    let front = &local.memory.front;
    let title = format!("{} (conflict copy)", front.title);
    let description = format!("Conflict copy of memory {original}. {}", front.description);
    let mut tags = front.tags.clone();
    if !tags.iter().any(|t| t.eq_ignore_ascii_case(CONFLICT_TAG)) {
        tags.push(CONFLICT_TAG.to_string());
    }
    let (mut table, body) = front_table(local.raw)?;
    table.insert("id".into(), copy.into());
    table.insert("title".into(), title.clone().into());
    table.insert("description".into(), description.clone().into());
    table.insert("tags".into(), tags.clone().into());
    let text = format!("+++\n{}+++\n{body}", toml::to_string(&table).ok()?);
    let read = parse_memory(copy, text.as_bytes()).ok()?;
    (read.front.title == title
        && read.front.description == description
        && read.front.tags == tags
        && read.body == body)
        .then(|| text.into_bytes())
}

/// Whether an id that some side holds ends this sync with a memory on this
/// machine, `local` being what it holds here now.
fn stays_here(local: &State, step: &Step) -> bool {
    match step {
        Step::Leave(Reason::UnreadableHere | Reason::UnreadableThere) | Step::RemoveHere => false,
        Step::Receive { .. } => true,
        _ => local.held().is_some(),
    }
}

/// Ids whose spelling another id, on either side, shares but for ASCII case.
/// A volume that folds case cannot hold both, so every platform refuses them.
fn case_clashes<'a>(local: &'a Side, remote: &'a Side) -> BTreeSet<&'a str> {
    let mut spellings: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
    for id in local.keys().chain(remote.keys()) {
        spellings
            .entry(id.to_ascii_lowercase())
            .or_default()
            .insert(id);
    }
    spellings
        .into_values()
        .filter(|same| same.len() > 1)
        .flatten()
        .collect()
}

/// `secret` names what a file holds that must not be sent, never the value.
pub fn decide(
    local: &Side,
    remote: &Side,
    base: &Revisions,
    secret: &dyn Fn(&[u8]) -> Option<&'static str>,
) -> Decision {
    let drop_base_first = local.is_empty() && !base.is_empty();
    let nothing = Revisions::new();
    let base = if local.is_empty() { &nothing } else { base };

    let clashes = case_clashes(local, remote);
    let ids: BTreeSet<&str> = local
        .keys()
        .chain(remote.keys())
        .chain(base.keys())
        .map(String::as_str)
        .collect();
    let rows: BTreeMap<&str, (State, State, Step)> = ids
        .into_iter()
        .map(|id| {
            let (l, r) = (State::of(id, local), State::of(id, remote));
            let step = if clashes.contains(id) {
                Step::Leave(Reason::CaseClash)
            } else {
                step(&l, &r, base.get(id))
            };
            (id, (l, r, step))
        })
        .collect();

    let mut decision = Decision {
        items: Vec::new(),
        local: Vec::new(),
        remote: Vec::new(),
        base_after: base.clone(),
        drop_base_first,
    };
    let mut copies = Revisions::new();

    for (&id, (l, r, step)) in &rows {
        let (here, there) = (l.held(), r.held());
        // A change to make on one side: `now` is what it holds, `then` what it
        // is to hold.
        let change = |now: Option<&Held>, then: Option<&Held>| Change {
            id: id.to_string(),
            expect: now.map(|held| held.revision.clone()),
            then: then.map(|held| held.raw.to_vec()),
        };
        // The base entry the id has once the changes are made; `None` in the
        // outer option leaves it as it was.
        let mut entry: Option<Option<String>> = None;
        let title_of = |held: Option<&Held>| held.map(|held| held.memory.front.title.clone());
        let mut title = title_of(here).or_else(|| title_of(there));
        let stopped = |held: &Held| secret(held.raw).map(|secret| ItemKind::Stopped { secret });

        let kind = match step {
            Step::Forget => {
                entry = Some(None);
                None
            }
            Step::NotThere => {
                entry = Some(None);
                Some(ItemKind::LeftAlone(Reason::LocalOnly))
            }
            Step::Alike => {
                entry = Some(here.map(|held| held.revision.clone()));
                None
            }
            Step::Send { new } => {
                let sent = here.expect("sent from here");
                Some(stopped(sent).unwrap_or_else(|| {
                    decision.remote.push(change(there, here));
                    entry = Some(Some(sent.revision.clone()));
                    if *new {
                        ItemKind::SendNew
                    } else {
                        ItemKind::SendChanged
                    }
                }))
            }
            Step::Receive { new } => {
                decision.local.push(change(here, there));
                entry = Some(there.map(|held| held.revision.clone()));
                title = title_of(there);
                Some(if *new {
                    ItemKind::ReceiveNew
                } else {
                    ItemKind::ReceiveChanged
                })
            }
            Step::RemoveHere => {
                decision.local.push(change(here, None));
                entry = Some(None);
                Some(ItemKind::RemoveHere)
            }
            Step::RemoveThere { now_local_only } => {
                decision.remote.push(change(there, None));
                entry = Some(None);
                Some(ItemKind::RemoveThere {
                    now_local_only: *now_local_only,
                })
            }
            Step::DatesOnly => {
                decision.local.push(change(here, there));
                entry = Some(there.map(|held| held.revision.clone()));
                Some(ItemKind::DatesOnly)
            }
            Step::Conflict => {
                let original = here.expect("a conflict has both");
                let copy = copy_id(id, original);
                // What the copy's id already holds is its own row of the
                // table, and the original is written over only if that row
                // ends with a memory there on this machine.
                let existing = rows
                    .get(copy.as_str())
                    .filter(|(l, r, _)| !matches!((l, r), (State::Absent, State::Absent)));
                let in_the_way = || {
                    Err(ItemKind::LeftAlone(Reason::CopyInTheWay {
                        copy: copy.clone(),
                    }))
                };
                let resolved = match existing {
                    Some((l, _, step)) if stays_here(l, step) => Ok(None),
                    Some(_) => in_the_way(),
                    // A volume that folds case would not take the new file.
                    None if rows.keys().any(|other| other.eq_ignore_ascii_case(&copy)) => {
                        in_the_way()
                    }
                    None => match conflict_copy(id, &copy, original) {
                        None => Err(ItemKind::LeftAlone(Reason::CopyUnmade)),
                        Some(bytes) => match secret(&bytes) {
                            Some(secret) => Err(ItemKind::Stopped { secret }),
                            None => Ok(Some(bytes)),
                        },
                    },
                };
                Some(match resolved {
                    Err(left) => left,
                    Ok(written) => {
                        if let Some(bytes) = written {
                            copies.insert(copy.clone(), compute_revision(&bytes));
                            let new = Change {
                                id: copy.clone(),
                                expect: None,
                                then: Some(bytes),
                            };
                            decision.local.push(new.clone());
                            decision.remote.push(new);
                        }
                        decision.local.push(change(here, there));
                        entry = Some(there.map(|held| held.revision.clone()));
                        ItemKind::Conflict { copy }
                    }
                })
            }
            Step::Leave(reason) => Some(ItemKind::LeftAlone(reason.clone())),
        };

        match entry {
            Some(Some(revision)) => {
                decision.base_after.insert(id.to_string(), revision);
            }
            Some(None) => {
                decision.base_after.remove(id);
            }
            None => {}
        }
        if let Some(kind) = kind {
            decision.items.push(Item {
                id: id.to_string(),
                title,
                here: local.contains_key(id),
                kind,
            });
        }
    }

    // After the rows, so that no row of an id in neither side undoes it.
    decision.base_after.extend(copies);
    let order = |change: &Change| match (&change.expect, &change.then) {
        (None, _) => 0,
        (Some(_), Some(_)) => 1,
        (Some(_), None) => 2,
    };
    for changes in [&mut decision.local, &mut decision.remote] {
        changes.sort_by(|a, b| (order(a), &a.id).cmp(&(order(b), &b.id)));
    }
    decision
        .items
        .sort_by(|a, b| (&a.title, &a.id).cmp(&(&b.title, &b.id)));
    decision
}

#[cfg(test)]
mod tests;
