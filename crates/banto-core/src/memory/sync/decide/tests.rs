//! One test per row of the Plan's table, named `row_<base>_<here>_<there>`,
//! then the rules under it, a walk over every combination, and the losses the
//! Plan says must not happen.

use super::*;
use crate::memory::note::{FrontMatter, format_memory};

const ID: &str = "m1";
/// Kept on both sides so that this machine is never empty by accident.
const OTHER: &str = "other";
const SECRET_MARK: &str = "SECRET";

fn no_secret_but_the_mark(bytes: &[u8]) -> Option<&'static str> {
    bytes
        .windows(SECRET_MARK.len())
        .any(|window| window == SECRET_MARK.as_bytes())
        .then_some("test token")
}

fn front(id: &str, day: u32) -> FrontMatter {
    FrontMatter {
        id: id.to_string(),
        title: format!("title of {id}"),
        description: "What it is".to_string(),
        created_at: "2026-12-01T00:00:00.000Z".to_string(),
        updated_at: format!("2026-12-{day:02}T00:00:00.000Z"),
        tags: vec!["t".to_string()],
        local_only: false,
    }
}

fn file(front: &FrontMatter, body: &str) -> Vec<u8> {
    format_memory(front, body).unwrap().into_bytes()
}

fn memory(id: &str, body: &str) -> Found {
    Found::File(file(&front(id, 2), body))
}

fn dated(id: &str, body: &str, day: u32) -> Found {
    Found::File(file(&front(id, day), body))
}

fn local_only(id: &str, body: &str) -> Found {
    let mut front = front(id, 3);
    front.local_only = true;
    Found::File(file(&front, body))
}

fn rev(found: &Found) -> String {
    match found {
        Found::File(bytes) => compute_revision(bytes),
        Found::Unreadable => panic!("unreadable"),
    }
}

/// A side holding the bystander and, if given, the memory under test.
fn side(found: Option<Found>) -> Side {
    let mut side = Side::from([(OTHER.to_string(), memory(OTHER, "other"))]);
    side.extend(found.map(|found| (ID.to_string(), found)));
    side
}

fn base_of(found: Option<&Found>) -> Revisions {
    let mut base = Revisions::from([(OTHER.to_string(), rev(&memory(OTHER, "other")))]);
    base.extend(found.map(|found| (ID.to_string(), rev(found))));
    base
}

fn run(local: &Side, remote: &Side, base: &Revisions) -> Decision {
    decide(local, remote, base, &no_secret_but_the_mark)
}

/// Makes the changes, checking what each expects, as the caller does.
fn carry_out(side: &mut Side, changes: &[Change]) {
    for change in changes {
        let now = side.get(&change.id).map(rev);
        assert_eq!(now, change.expect, "{}", change.id);
        match &change.then {
            Some(bytes) => side.insert(change.id.clone(), Found::File(bytes.clone())),
            None => side.remove(&change.id),
        };
    }
}

struct Outcome {
    decision: Decision,
    local: Side,
    remote: Side,
}

fn sync(local: &Side, remote: &Side, base: &Revisions) -> Outcome {
    let decision = run(local, remote, base);
    let (mut local, mut remote) = (local.clone(), remote.clone());
    carry_out(&mut remote, &decision.remote);
    carry_out(&mut local, &decision.local);
    Outcome {
        decision,
        local,
        remote,
    }
}

fn kind_of(decision: &Decision, id: &str) -> Option<ItemKind> {
    decision
        .items
        .iter()
        .find(|item| item.id == id)
        .map(|item| item.kind.clone())
}

/// What one row gives for the memory under test.
struct Row {
    outcome: Outcome,
    kind: Option<ItemKind>,
    local: Option<Found>,
    remote: Option<Found>,
    base: Option<String>,
}

fn row(base: Option<Found>, local: Option<Found>, remote: Option<Found>) -> Row {
    let outcome = sync(&side(local), &side(remote), &base_of(base.as_ref()));
    Row {
        kind: kind_of(&outcome.decision, ID),
        local: outcome.local.get(ID).cloned(),
        remote: outcome.remote.get(ID).cloned(),
        base: outcome.decision.base_after.get(ID).cloned(),
        outcome,
    }
}

impl Row {
    fn untouched(&self) -> bool {
        let names_it = |changes: &[Change]| changes.iter().any(|change| change.id == ID);
        !names_it(&self.outcome.decision.local) && !names_it(&self.outcome.decision.remote)
    }

    /// The conflict copy this row's item names, as each side ended with it.
    fn copy(&self) -> (String, Vec<u8>) {
        let Some(ItemKind::Conflict { copy }) = &self.kind else {
            panic!("{:?}", self.kind);
        };
        let Some(Found::File(bytes)) = self.outcome.local.get(copy) else {
            panic!("no copy here");
        };
        assert_eq!(self.outcome.remote[copy], Found::File(bytes.clone()));
        assert_eq!(
            self.outcome.decision.base_after[copy],
            compute_revision(bytes)
        );
        (copy.clone(), bytes.clone())
    }
}

fn a() -> Option<Found> {
    Some(memory(ID, "alpha"))
}
fn b() -> Option<Found> {
    Some(dated(ID, "bravo", 4))
}
fn c() -> Option<Found> {
    Some(dated(ID, "charlie", 5))
}

#[test]
fn row_none_present_absent_is_sent() {
    let row = row(None, a(), None);
    assert_eq!(row.kind, Some(ItemKind::SendNew));
    assert_eq!(row.remote, a());
    assert_eq!(row.base, a().map(|f| rev(&f)));
}

#[test]
fn row_none_absent_present_is_received() {
    let row = row(None, None, a());
    assert_eq!(row.kind, Some(ItemKind::ReceiveNew));
    assert_eq!(row.local, a());
    assert_eq!(row.base, a().map(|f| rev(&f)));
}

#[test]
fn row_none_same_bytes_only_records_the_base() {
    let row = row(None, a(), a());
    assert_eq!(row.kind, None);
    assert!(row.untouched());
    assert_eq!(row.base, a().map(|f| rev(&f)));
}

#[test]
fn row_none_different_bytes_is_a_conflict() {
    let row = row(None, b(), c());
    assert_eq!(row.local, c());
    assert_eq!(row.remote, c());
    assert_eq!(row.base, c().map(|f| rev(&f)));
    let (copy, bytes) = row.copy();
    assert!(
        String::from_utf8(bytes).unwrap().ends_with("\nbravo"),
        "{copy}"
    );
}

#[test]
fn row_base_changed_base_is_sent() {
    let row = row(a(), b(), a());
    assert_eq!(row.kind, Some(ItemKind::SendChanged));
    assert_eq!(row.remote, b());
    assert_eq!(row.base, b().map(|f| rev(&f)));
}

#[test]
fn row_base_base_changed_is_received() {
    let row = row(a(), a(), b());
    assert_eq!(row.kind, Some(ItemKind::ReceiveChanged));
    assert_eq!(row.local, b());
    assert_eq!(row.base, b().map(|f| rev(&f)));
}

#[test]
fn row_base_changed_to_the_same_only_records_the_base() {
    let row = row(a(), b(), b());
    assert_eq!(row.kind, None);
    assert!(row.untouched());
    assert_eq!(row.base, b().map(|f| rev(&f)));
}

#[test]
fn row_base_changed_differently_is_a_conflict() {
    let row = row(a(), b(), c());
    assert_eq!((&row.local, &row.remote), (&c(), &c()));
    let (_, bytes) = row.copy();
    assert!(String::from_utf8(bytes).unwrap().ends_with("\nbravo"));
}

#[test]
fn row_base_deleted_base_is_removed_there() {
    let row = row(a(), None, a());
    assert_eq!(
        row.kind,
        Some(ItemKind::RemoveThere {
            now_local_only: false
        })
    );
    assert_eq!((row.remote, row.base), (None, None));
}

#[test]
fn row_base_base_deleted_is_removed_here() {
    let row = row(a(), a(), None);
    assert_eq!(row.kind, Some(ItemKind::RemoveHere));
    assert_eq!((row.local, row.base), (None, None));
}

#[test]
fn row_base_deleted_changed_is_received() {
    let row = row(a(), None, b());
    assert_eq!(row.kind, Some(ItemKind::ReceiveChanged));
    assert_eq!(row.local, b());
    assert_eq!(row.base, b().map(|f| rev(&f)));
}

#[test]
fn row_base_changed_deleted_is_sent() {
    let row = row(a(), b(), None);
    assert_eq!(row.kind, Some(ItemKind::SendChanged));
    assert_eq!(row.remote, b());
    assert_eq!(row.base, b().map(|f| rev(&f)));
}

#[test]
fn row_base_deleted_deleted_drops_the_base() {
    let row = row(a(), None, None);
    assert_eq!(row.kind, None);
    assert!(row.untouched());
    assert_eq!(row.base, None);
}

#[test]
fn row_base_late_local_only_base_is_removed_there_and_kept_here() {
    let marked = Some(local_only(ID, "alpha"));
    let row = row(a(), marked.clone(), a());
    assert_eq!(
        row.kind,
        Some(ItemKind::RemoveThere {
            now_local_only: true
        })
    );
    assert_eq!((row.local, row.remote, row.base), (marked, None, None));
}

#[test]
fn row_base_late_local_only_changed_is_left_alone_and_reported() {
    let marked = Some(local_only(ID, "alpha"));
    let row = row(a(), marked.clone(), b());
    assert_eq!(
        row.kind,
        Some(ItemKind::LeftAlone(Reason::LocalOnlyChangedThere))
    );
    assert!(row.untouched());
    assert_eq!(row.base, a().map(|f| rev(&f)));
}

#[test]
fn late_local_only_with_nothing_there_forgets_the_base_and_is_then_listed() {
    let marked = Some(local_only(ID, "alpha"));
    let first = row(a(), marked.clone(), None);
    assert_eq!(first.kind, Some(ItemKind::LeftAlone(Reason::LocalOnly)));
    assert_eq!(first.base, None);
    assert!(first.untouched());
    let second = run(
        &first.outcome.local,
        &first.outcome.remote,
        &first.outcome.decision.base_after,
    );
    assert_eq!(
        kind_of(&second, ID),
        Some(ItemKind::LeftAlone(Reason::LocalOnly))
    );
}

#[test]
fn local_only_with_no_base_and_no_like_text_there_is_left_alone() {
    let cases = [
        (None, Reason::LocalOnly),
        (b(), Reason::LocalOnlyButThere),
        (Some(Found::Unreadable), Reason::UnreadableThere),
    ];
    for (there, reason) in cases {
        let row = row(None, Some(local_only(ID, "private")), there.clone());
        assert_eq!(row.kind, Some(ItemKind::LeftAlone(reason)), "{there:?}");
        assert!(row.untouched());
        assert_eq!(row.base, None);
    }
}

/// The repository holds `there`, and no record of it was ever written here or
/// the record is gone.
fn marked_with_no_base(marked: Found, there: Found) -> Row {
    row(None, Some(marked), Some(there))
}

fn assert_taken_back(row: &Row, marked: Found) {
    assert_eq!(
        row.kind,
        Some(ItemKind::RemoveThere {
            now_local_only: true
        })
    );
    assert_eq!(row.local, Some(marked));
    assert_eq!((&row.remote, &row.base), (&None, &None));
}

#[test]
fn a_memory_marked_after_a_run_stopped_behind_its_push_is_removed_there() {
    let sent = sync(&side(a()), &side(None), &base_of(None));
    // Stopped here: the push was made and no base was written for the id.
    let marked = local_only(ID, "alpha");
    let row = marked_with_no_base(marked.clone(), sent.remote[ID].clone());
    assert_taken_back(&row, marked);
}

#[test]
fn a_memory_marked_after_its_base_was_lost_is_removed_there() {
    // The mark written by hand, the dates and a default left as they were.
    let Found::File(bytes) = memory(ID, "alpha") else {
        unreachable!()
    };
    let text = String::from_utf8(bytes).unwrap();
    let by_hand = text.replacen("+++\n", "+++\nlocal_only = true\n", 1);
    let by_hand = by_hand.replace("local_only = false\n", "");
    for marked in [Found::File(by_hand.into_bytes()), local_only(ID, "alpha")] {
        let row = marked_with_no_base(marked.clone(), memory(ID, "alpha"));
        assert_taken_back(&row, marked);
    }
}

#[test]
fn a_file_there_that_says_local_only_is_left_alone() {
    for here in [None, a(), Some(local_only(ID, "bravo"))] {
        let row = row(a(), here, Some(local_only(ID, "charlie")));
        assert_eq!(row.kind, Some(ItemKind::LeftAlone(Reason::LocalOnlyThere)));
        assert!(row.untouched());
        assert_eq!(row.base, a().map(|f| rev(&f)));
    }
}

#[test]
fn a_difference_of_dates_alone_takes_the_file_there() {
    for base in [None, c()] {
        let there = Some(dated(ID, "alpha", 9));
        let row = row(base, a(), there.clone());
        assert_eq!(row.kind, Some(ItemKind::DatesOnly));
        assert_eq!((&row.local, &row.remote), (&there, &there));
        assert_eq!(row.base, there.map(|f| rev(&f)));
        assert!(row.outcome.decision.remote.is_empty());
    }
}

/// A hand-written file: the keys as a person typed them.
fn typed(extra: &str, day: u32) -> Option<Found> {
    Some(Found::File(
        format!(
            "+++\nid = \"{ID}\"\ntitle = \"T\"\ndescription = \"D\"\n\
             created_at = \"x\"\nupdated_at = \"2026-12-{day:02}T00:00:00Z\"\n{extra}+++\nbody"
        )
        .into_bytes(),
    ))
}

#[test]
fn a_default_written_out_or_left_out_is_no_difference() {
    let row = row(
        None,
        typed("local_only = false\ntags = []\n", 2),
        typed("", 3),
    );
    assert_eq!(row.kind, Some(ItemKind::DatesOnly));
}

#[test]
fn a_key_banto_does_not_know_is_a_difference_and_survives_in_the_copy() {
    let row = row(None, typed("mood = \"fine\"\n", 2), typed("", 3));
    let (_, bytes) = row.copy();
    assert!(
        String::from_utf8(bytes)
            .unwrap()
            .contains("mood = \"fine\"")
    );
}

#[test]
fn a_file_that_does_not_parse_is_unreadable() {
    let broken = Some(Found::File(b"no front matter".to_vec()));
    for (here, there, reason) in [
        (broken.clone(), b(), Reason::UnreadableHere),
        (b(), broken.clone(), Reason::UnreadableThere),
        (Some(Found::Unreadable), None, Reason::UnreadableHere),
        (None, Some(Found::Unreadable), Reason::UnreadableThere),
        (broken.clone(), broken.clone(), Reason::UnreadableHere),
    ] {
        for base in [None, a()] {
            let row = row(base.clone(), here.clone(), there.clone());
            assert_eq!(row.kind, Some(ItemKind::LeftAlone(reason.clone())));
            assert!(row.untouched());
            assert_eq!(row.base, base.map(|f| rev(&f)));
        }
    }
}

#[test]
fn a_memory_holding_a_secret_is_not_sent_and_keeps_its_base() {
    let secret = Some(dated(ID, "a SECRET", 4));
    for (base, there) in [(None, None), (a(), a()), (a(), None)] {
        let row = row(base.clone(), secret.clone(), there.clone());
        assert_eq!(
            row.kind,
            Some(ItemKind::Stopped {
                secret: "test token"
            })
        );
        assert!(row.untouched());
        assert_eq!(row.remote, there);
        assert_eq!(row.base, base.map(|f| rev(&f)));
    }
}

#[test]
fn a_conflict_whose_copy_holds_a_secret_is_left_whole() {
    let row = row(a(), Some(dated(ID, "a SECRET", 4)), c());
    assert!(matches!(row.kind, Some(ItemKind::Stopped { .. })));
    assert!(row.untouched());
    assert_eq!(row.outcome.decision.local, []);
    assert_eq!(row.outcome.decision.remote, []);
    assert_eq!(row.base, a().map(|f| rev(&f)));
}

#[test]
fn ids_that_differ_in_case_only_are_all_left_alone() {
    let upper = "M1";
    let (mut local, mut remote) = (side(a()), side(None));
    remote.insert(upper.to_string(), memory(upper, "bravo"));
    let across = run(&local, &remote, &base_of(a().as_ref()));
    local.insert(upper.to_string(), memory(upper, "bravo"));
    let within = run(&local, &side(None), &base_of(a().as_ref()));
    for decision in [across, within] {
        for id in [ID, upper] {
            assert_eq!(
                kind_of(&decision, id),
                Some(ItemKind::LeftAlone(Reason::CaseClash))
            );
        }
        assert_eq!((decision.local, decision.remote), (vec![], vec![]));
        assert_eq!(decision.base_after, base_of(a().as_ref()));
    }
}

#[test]
fn an_empty_machine_reads_nothing_as_deleted_and_distrusts_its_base() {
    let remote = side(a());
    let base = base_of(a().as_ref());
    let decision = run(&Side::new(), &remote, &base);
    assert!(decision.drop_base_first);
    assert!(decision.remote.is_empty());
    assert_eq!(kind_of(&decision, ID), Some(ItemKind::ReceiveNew));
    assert_eq!(decision.base_after, base);
    assert!(!run(&Side::new(), &remote, &Revisions::new()).drop_base_first);
    assert!(!run(&remote, &remote, &base).drop_base_first);
}

#[test]
fn an_empty_machine_stopped_half_way_removes_nothing_when_run_again() {
    let remote = side(a());
    let mut base = base_of(a().as_ref());
    let first = run(&Side::new(), &remote, &base);
    // The caller drops the record, then writes one file and dies.
    if first.drop_base_first {
        base.clear();
    }
    let mut local = Side::new();
    carry_out(&mut local, &first.local[..1]);
    let second = sync(&local, &remote, &base);
    assert!(second.decision.remote.is_empty());
    assert_eq!(second.local, remote);
}

#[test]
fn a_copy_is_made_from_the_id_and_the_bytes_and_says_what_it_is() {
    let first = row(a(), b(), c());
    let (id, bytes) = first.copy();
    let again = row(None, b(), a());
    assert_eq!(again.copy(), (id.clone(), bytes.clone()));
    let memory = parse_memory(&id, &bytes).unwrap();
    assert_eq!(memory.front.title, "title of m1 (conflict copy)");
    assert_eq!(
        memory.front.description,
        "Conflict copy of memory m1. What it is"
    );
    assert_eq!(memory.front.tags, ["t", "sync-conflict"]);
    assert_eq!(memory.front.created_at, front(ID, 4).created_at);
    assert_eq!(memory.front.updated_at, front(ID, 4).updated_at);
    assert_eq!(memory.body, "bravo");
    // The time half of the id is the local file's, 2026-12-04.
    assert_eq!(id[..10], generate_id(1_796_342_400_000, [0; 10])[..10]);
    assert_ne!(row(a(), Some(dated(ID, "delta", 4)), c()).copy().0, id);
}

#[test]
fn a_copy_of_a_file_with_no_readable_time_takes_time_zero() {
    let mut front = front(ID, 4);
    front.updated_at = "last week".to_string();
    let row = row(None, Some(Found::File(file(&front, "bravo"))), c());
    assert_eq!(row.copy().0[..10], *"0000000000");
}

#[test]
fn a_long_title_is_not_cut_in_the_copy() {
    let mut front = front(ID, 4);
    front.title = "t".repeat(200);
    let row = row(None, Some(Found::File(file(&front, "bravo"))), c());
    let (id, bytes) = row.copy();
    assert_eq!(
        parse_memory(&id, &bytes).unwrap().front.title.len(),
        200 + " (conflict copy)".len()
    );
}

#[test]
fn a_copy_that_would_not_read_back_leaves_the_conflict_alone() {
    // Typed with escapes the file parses; written out again the value takes
    // several lines, and one of them would end the front matter.
    let here = typed("note = \"x\\n+++\\ny\"\n", 2);
    let row = row(None, here.clone(), typed("", 3));
    assert_eq!(row.kind, Some(ItemKind::LeftAlone(Reason::CopyUnmade)));
    assert!(row.untouched());
    assert_eq!(row.local, here);
}

/// The state after a conflict's copy was written and its original not yet.
fn half_done(copy_here: bool) -> (Side, Side, String) {
    let first = row(a(), b(), c());
    let (copy, bytes) = first.copy();
    let (mut local, mut remote) = (side(b()), side(c()));
    remote.insert(copy.clone(), Found::File(bytes.clone()));
    if copy_here {
        local.insert(copy.clone(), Found::File(bytes));
    }
    (local, remote, copy)
}

#[test]
fn a_conflict_stopped_half_way_makes_no_second_copy() {
    for copy_here in [false, true] {
        let (local, remote, copy) = half_done(copy_here);
        let again = sync(&local, &remote, &base_of(a().as_ref()));
        assert_eq!(
            kind_of(&again.decision, ID),
            Some(ItemKind::Conflict { copy: copy.clone() })
        );
        assert_eq!(again.local.len(), 3);
        assert_eq!(again.local, again.remote);
        assert_eq!(again.local.get(ID), c().as_ref());
    }
}

#[test]
fn an_unreadable_copy_leaves_the_original_alone() {
    let (mut local, remote, copy) = half_done(false);
    local.insert(copy.clone(), Found::Unreadable);
    let decision = run(&local, &remote, &base_of(a().as_ref()));
    assert_eq!(
        kind_of(&decision, ID),
        Some(ItemKind::LeftAlone(Reason::CopyInTheWay { copy }))
    );
    assert_eq!(decision.local, []);
    assert_eq!(decision.base_after.get(ID), a().map(|f| rev(&f)).as_ref());
}

/// The copy's id holds `there` in the repository and `here` on this machine.
fn conflict_with_a_copy_id_holding(here: Option<Found>, there: Found) -> (Outcome, String) {
    let (copy, _) = row(a(), b(), c()).copy();
    let (mut local, mut remote) = (side(b()), side(c()));
    remote.insert(copy.clone(), there);
    local.extend(here.map(|found| (copy.clone(), found)));
    (sync(&local, &remote, &base_of(a().as_ref())), copy)
}

#[test]
fn a_copy_that_will_not_arrive_here_leaves_the_original_alone() {
    let marked = |copy: &str| local_only(copy, "other words");
    let (copy, _) = row(a(), b(), c()).copy();
    let (outcome, copy) = conflict_with_a_copy_id_holding(None, marked(&copy));
    assert_eq!(
        kind_of(&outcome.decision, ID),
        Some(ItemKind::LeftAlone(Reason::CopyInTheWay {
            copy: copy.clone()
        }))
    );
    assert_eq!(outcome.local.get(ID), b().as_ref());

    // With a memory under the id here, which stays, this machine's text is
    // not the only one of its kind to go: the copy was made before.
    let (outcome, _) =
        conflict_with_a_copy_id_holding(Some(memory(&copy, "edited copy")), marked(&copy));
    assert!(matches!(
        kind_of(&outcome.decision, ID),
        Some(ItemKind::Conflict { .. })
    ));
}

#[test]
fn a_copy_about_to_be_removed_does_not_stand_in_for_the_local_text() {
    // The same conflict again, after the copy was deleted there.
    let (local, mut remote, copy) = half_done(true);
    let mut base = base_of(a().as_ref());
    base.insert(copy.clone(), rev(&local[&copy]));
    remote.remove(&copy);
    let first = sync(&local, &remote, &base);
    assert_eq!(first.local.get(ID), b().as_ref());
    assert_eq!(first.local.get(&copy), None);
    let second = sync(&first.local, &first.remote, &first.decision.base_after);
    assert!(second.local.contains_key(&copy));
    assert_eq!(second.local.get(ID), c().as_ref());
}

#[test]
fn changes_come_new_files_first_then_overwrites_then_removals() {
    let mut local = side(b());
    let mut remote = side(c());
    let mut base = base_of(a().as_ref());
    for (id, here) in [("a-gone", true), ("z-new", false)] {
        let found = memory(id, "alpha");
        if here {
            local.insert(id.to_string(), found.clone());
            base.insert(id.to_string(), rev(&found));
        } else {
            remote.insert(id.to_string(), found);
        }
    }
    let decision = run(&local, &remote, &base);
    let shape: Vec<(bool, bool)> = decision
        .local
        .iter()
        .map(|change| (change.expect.is_some(), change.then.is_some()))
        .collect();
    assert_eq!(
        shape,
        [(false, true), (false, true), (true, true), (true, false)]
    );
}

#[test]
fn items_are_sorted_by_title_then_id() {
    let mut local = Side::new();
    for (id, title) in [("n1", "b"), ("n2", "a"), ("n0", "b")] {
        let mut front = front(id, 2);
        front.title = title.to_string();
        local.insert(id.to_string(), Found::File(file(&front, "x")));
    }
    let ids: Vec<String> = run(&local, &Side::new(), &Revisions::new())
        .items
        .into_iter()
        .map(|item| item.id)
        .collect();
    assert_eq!(ids, ["n2", "n0", "n1"]);
}

/// Every state the walk gives each of the three.
const HERE: [&str; 7] = [
    "none",
    "a",
    "a-dated",
    "b",
    "unreadable",
    "local-only",
    "secret",
];
const THERE: [&str; 7] = ["none", "a", "a-dated", "b", "c", "unreadable", "local-only"];

fn state(name: &str) -> Option<Found> {
    match name {
        "none" => None,
        "a" => a(),
        "a-dated" => Some(dated(ID, "alpha", 8)),
        "b" => b(),
        "c" => c(),
        "unreadable" => Some(Found::Unreadable),
        "local-only" => Some(local_only(ID, "alpha")),
        "secret" => Some(dated(ID, "a SECRET", 6)),
        _ => unreachable!(),
    }
}

struct Case {
    name: String,
    local: Side,
    remote: Side,
    base: Revisions,
}

/// Each combination, with the bystander on both sides and without it.
fn every_case() -> Vec<Case> {
    let mut cases = Vec::new();
    for bystander in [true, false] {
        for base in [None, a()] {
            for here in HERE {
                for there in THERE {
                    let (mut local, mut remote) = (side(state(here)), side(state(there)));
                    let mut revisions = base_of(base.as_ref());
                    if !bystander {
                        local.remove(OTHER);
                        remote.remove(OTHER);
                        revisions.remove(OTHER);
                    }
                    cases.push(Case {
                        name: format!(
                            "base {} here {here} there {there} bystander {bystander}",
                            base.is_some()
                        ),
                        local,
                        remote,
                        base: revisions,
                    });
                }
            }
        }
    }
    cases
}

/// The body of each file, which is what must not be lost.
fn bodies(sides: &[&Side]) -> BTreeSet<String> {
    sides
        .iter()
        .flat_map(|side| side.iter())
        .filter_map(|(id, found)| match found {
            Found::File(bytes) => Some(parse_memory(id, bytes).ok()?.body),
            Found::Unreadable => None,
        })
        .collect()
}

#[test]
fn no_combination_loses_a_text_that_was_not_agreed_on() {
    for case in every_case() {
        let after = sync(&case.local, &case.remote, &case.base);
        let kept = bodies(&[&after.local, &after.remote]);
        for side in [&case.local, &case.remote] {
            for (id, found) in side {
                let Found::File(bytes) = found else { continue };
                // The revision both once agreed on may be replaced or removed.
                if case.base.get(id) == Some(&rev(found)) && !case.local.is_empty() {
                    continue;
                }
                let body = parse_memory(id, bytes).unwrap().body;
                assert!(kept.contains(&body), "{}: lost {body:?}", case.name);
            }
        }
    }
}

#[test]
fn no_combination_sends_a_local_only_or_secret_text() {
    for case in every_case() {
        for change in run(&case.local, &case.remote, &case.base).remote {
            let Some(bytes) = change.then else { continue };
            let memory = parse_memory(&change.id, &bytes).unwrap();
            assert!(!memory.front.local_only, "{}", case.name);
            assert_eq!(no_secret_but_the_mark(&bytes), None, "{}", case.name);
        }
    }
}

#[test]
fn what_is_left_alone_is_not_changed_and_keeps_its_base_entry() {
    for case in every_case() {
        let decision = run(&case.local, &case.remote, &case.base);
        for item in &decision.items {
            if !matches!(item.kind, ItemKind::LeftAlone(_) | ItemKind::Stopped { .. }) {
                continue;
            }
            assert!(
                decision
                    .local
                    .iter()
                    .chain(&decision.remote)
                    .all(|change| change.id != item.id),
                "{}",
                case.name
            );
            // Nothing there to compare with later: no base to keep.
            let forgotten = item.kind == ItemKind::LeftAlone(Reason::LocalOnly);
            let before = case
                .base
                .get(&item.id)
                .filter(|_| !case.local.is_empty() && !forgotten);
            assert_eq!(decision.base_after.get(&item.id), before, "{}", case.name);
        }
    }
}

/// The base is recorded before the person is asked, and `--yes` reads again.
#[test]
fn a_list_read_again_before_any_change_is_the_same_list() {
    for case in every_case() {
        let first = run(&case.local, &case.remote, &case.base);
        let not_yet = first
            .local
            .iter()
            .chain(&first.remote)
            .map(|change| change.id.clone())
            .collect();
        let recorded = first.base_to_record(&case.base, &not_yet);
        let again = run(&case.local, &case.remote, &recorded);
        assert_eq!(again.items, first.items, "{}", case.name);
        assert_eq!(again.local, first.local, "{}", case.name);
        assert_eq!(again.remote, first.remote, "{}", case.name);
    }
}

#[test]
fn deciding_again_after_a_sync_finds_nothing_to_do() {
    for case in every_case() {
        let first = sync(&case.local, &case.remote, &case.base);
        let again = run(&first.local, &first.remote, &first.decision.base_after);
        assert_eq!(
            (&again.local, &again.remote),
            (&vec![], &vec![]),
            "{}",
            case.name
        );
        assert!(
            again
                .items
                .iter()
                .all(|item| matches!(item.kind, ItemKind::LeftAlone(_) | ItemKind::Stopped { .. })),
            "{}: {:?}",
            case.name,
            again.items
        );
        // An empty machine that received nothing keeps no record to trust.
        if !first.local.is_empty() {
            assert_eq!(again.base_after, first.decision.base_after, "{}", case.name);
        }
    }
}

#[test]
fn a_run_stopped_after_any_change_ends_where_a_whole_run_does() {
    for case in every_case() {
        let whole = sync(&case.local, &case.remote, &case.base);
        let decision = &whole.decision;
        let mut remote = case.remote.clone();
        carry_out(&mut remote, &decision.remote);
        let mut base = case.base.clone();
        if decision.drop_base_first {
            base.clear();
        }
        // The push is one commit; the local files follow one at a time.
        for done in 0..=decision.local.len() {
            let mut local = case.local.clone();
            carry_out(&mut local, &decision.local[..done]);
            let again = sync(&local, &remote, &base);
            let name = format!("{} stopped after {done}", case.name);
            assert_eq!(again.local, whole.local, "{name}");
            assert_eq!(again.remote, whole.remote, "{name}");
        }
    }
}

/// Two machines that last agreed on `base`, syncing in the order given until
/// both have seen the other's result.
fn two_machines(
    mut here: (Side, Revisions),
    mut there: (Side, Revisions),
    mut remote: Side,
) -> [Side; 3] {
    for _ in 0..2 {
        for machine in [&mut here, &mut there] {
            let outcome = sync(&machine.0, &remote, &machine.1);
            *machine = (outcome.local, outcome.decision.base_after);
            remote = outcome.remote;
        }
    }
    [here.0, there.0, remote]
}

#[test]
fn either_machine_first_ends_with_both_holding_the_same_bytes_and_texts() {
    const PLAIN: [&str; 5] = ["none", "a", "a-dated", "b", "c"];
    for base in [None, a()] {
        for one in PLAIN {
            for two in PLAIN {
                for repository in PLAIN {
                    let base = base_of(base.as_ref());
                    let machine = |name| (side(state(name)), base.clone());
                    let ends = [
                        two_machines(machine(one), machine(two), side(state(repository))),
                        two_machines(machine(two), machine(one), side(state(repository))),
                    ];
                    let name = format!("{one} {two} {repository} base {}", base.len() > 1);
                    for [first, second, remote] in &ends {
                        assert_eq!((first, second), (remote, remote), "{name}");
                    }
                    assert_eq!(bodies(&[&ends[0][2]]), bodies(&[&ends[1][2]]), "{name}");
                }
            }
        }
    }
}

/// The Plan's first loss, in each of its four forms: the id is left alone while
/// the other side changes it, then becomes syncable, and both texts stay.
fn both_texts_after_two_syncs(left: Found, mended: Found, their: Found) {
    let base = base_of(a().as_ref());
    let first = sync(&side(Some(left)), &side(Some(their.clone())), &base);
    assert_eq!(first.decision.base_after.get(ID), base.get(ID));
    assert_eq!(first.remote.get(ID), Some(&their));
    let mut local = first.local;
    local.insert(ID.to_string(), mended.clone());
    let second = sync(&local, &first.remote, &first.decision.base_after);
    assert!(matches!(
        kind_of(&second.decision, ID),
        Some(ItemKind::Conflict { .. })
    ));
    let wanted = bodies(&[&side(Some(mended)), &side(Some(their))]);
    assert!(bodies(&[&second.local]).is_superset(&wanted));
    assert_eq!(second.local, second.remote);
}

#[test]
fn loses_nothing_after_an_unreadable_file_is_mended() {
    both_texts_after_two_syncs(Found::Unreadable, b().unwrap(), c().unwrap());
}

#[test]
fn loses_nothing_after_a_secret_is_taken_out() {
    let secret = dated(ID, "a SECRET", 6);
    both_texts_after_two_syncs(secret, b().unwrap(), c().unwrap());
}

#[test]
fn loses_nothing_after_local_only_is_unmarked() {
    both_texts_after_two_syncs(local_only(ID, "bravo"), b().unwrap(), c().unwrap());
}

#[test]
fn loses_nothing_after_a_file_changed_since_the_list() {
    let base = base_of(a().as_ref());
    let remote = side(c());
    let decision = run(&side(a()), &remote, &base);
    assert_eq!(kind_of(&decision, ID), Some(ItemKind::ReceiveChanged));
    // A session saves before the file can be written, so it is skipped.
    let local = side(b());
    let base = decision.base_to_record(&base, &BTreeSet::from([ID.to_string()]));
    assert_eq!(base.get(ID), a().map(|f| rev(&f)).as_ref());
    let second = sync(&local, &remote, &base);
    assert!(matches!(
        kind_of(&second.decision, ID),
        Some(ItemKind::Conflict { .. })
    ));
    assert!(bodies(&[&second.local]).is_superset(&bodies(&[&side(b()), &side(c())])));
}

#[test]
fn a_skipped_id_with_no_base_to_keep_gets_none() {
    let decision = run(&side(None), &side(c()), &base_of(None));
    let skipped = BTreeSet::from([ID.to_string()]);
    assert_eq!(
        decision.base_to_record(&base_of(None), &skipped),
        base_of(None)
    );
    let emptied = run(&Side::new(), &side(c()), &base_of(a().as_ref()));
    assert_eq!(
        emptied
            .base_to_record(&base_of(a().as_ref()), &skipped)
            .get(ID),
        None
    );
}
