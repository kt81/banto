//! A review that goes on in crit after the operator rejected a version: banto has to
//! hear the operator's next Finish in the same tab, though the `crit plan` client that
//! was waiting for the first one is gone.
//!
//! The case that was lost: the operator rejects a version in crit with comments, banto
//! tells the Planner, and the operator approves in the same tab. `crit plan` had
//! ended with `approved: false`, nothing was waiting on crit any more, and the Finish
//! with the approval was heard by nobody, so the Plan stayed a draft (`ListenCrit`
//! is what listens now). The stand-in's daemon part outlives `plan` as the real one
//! does (`crit_standin.rs`), and says how many heard each Finish: a Finish that
//! reached nobody is what these scenarios exist to catch, so each one asks
//! [`heard_by_banto`] before it judges the Plan.

use banto_core::model::{BrigadeId, PtyExitReason};

use crate::crit::{Call, CritStandIn};
use crate::driver::{Key, Place, Ui};
use crate::env::Sandbox;
use crate::{panes, plans, seed};

const DIRECTOR_ID: &str = "e2e00000-0000-4000-8000-000000000051";
const DIRECTOR_TITLE: &str = "e2e listener director 3158";
const PLAN_TITLE: &str = "e2e listener plan 7724";
const BODY_ONE: &str = "e2e listener plan body one 6041";
const BODY_TWO: &str = "e2e listener plan body two 2987";
const COMMENT: &str = "e2e listener operator comment 8615";

/// A brigade with a Plan in draft, and the stand-in `crit` with its daemon part.
fn world() -> (Sandbox, CritStandIn, BrigadeId) {
    let mut sandbox = Sandbox::new();
    let crit = CritStandIn::install_with_daemon(&mut sandbox);
    let director = seed::claude_session(&sandbox, DIRECTOR_ID, DIRECTOR_TITLE);
    let mut store = seed::store(&sandbox);
    let brigade = seed::brigade(&mut store, "e2e listener brigade", &director);
    seed::plan_draft(&mut store, brigade, PLAN_TITLE, BODY_ONE);
    (sandbox, crit, brigade)
}

/// Starts banto, opens the reading screen and presses `o`: crit is on version 1,
/// and the stand-in's client is waiting for the operator's Finish.
fn review_started(sandbox: &Sandbox, crit: &CritStandIn) -> Ui {
    let mut ui = Ui::start(sandbox);
    ui.wait_for("the seeded Director in the list", |screen| {
        Place::List.shown(screen) && screen.contains(DIRECTOR_TITLE)
    });
    ui.press(
        Place::List,
        Key::F(5),
        "the Plan on the reading screen",
        |screen| Place::Reading.shown(screen) && screen.contains(BODY_ONE),
    );
    ui.press(
        Place::Reading,
        Key::Char('o'),
        "crit started on the draft",
        |_| crit.count("plan") == 1,
    );
    crit.wait_for_client();
    ui
}

/// The operator rejects version 1 in the browser, with a comment, and banto has
/// told the Planner: the comments are read last of what banto does with a
/// rejection, so by then it has done the rest.
fn rejected(ui: &mut Ui, sandbox: &Sandbox, crit: &CritStandIn) {
    crit.set_comments(&[COMMENT]);
    crit.finish(false);
    ui.wait_for("the comments sent to the Planner", |_| {
        seed::queued_messages(sandbox)
            .iter()
            .any(|message| message.contains("did not approve"))
    });
    assert_eq!(
        crit.finishes(),
        ["finish approved=false plan_clients=1 listeners=0"],
        "the rejection went to the `plan` client alone: {:?}",
        crit.events()
    );
}

/// The operator's second Finish, and who of banto's heard it: the daemon says how many
/// requests it answered. A Finish nobody heard cannot approve anything, so
/// the scenario stops there and says so, and not at a screen that never changes.
fn heard_by_banto(crit: &CritStandIn, approved: bool) {
    crit.finish(approved);
    let deadline = std::time::Instant::now() + crate::driver::LIMIT;
    while crit.finishes().len() < 2 {
        assert!(
            std::time::Instant::now() < deadline,
            "the daemon never took the second Finish: {:?}",
            crit.events()
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(
        crit.finishes()[1],
        format!("finish approved={approved} plan_clients=0 listeners=1"),
        "the operator's second Finish was heard by nobody: banto was not waiting for crit \
         after the first (events {:?}, calls {:?})",
        crit.events(),
        crit.calls()
    );
}

fn subs(crit: &CritStandIn) -> Vec<String> {
    crit.calls()
        .into_iter()
        .map(|Call { sub, .. }| sub)
        .collect()
}

fn leave(mut ui: Ui, crit: &CritStandIn) {
    ui.press(Place::Reading, Key::Esc, "the list again", |screen| {
        Place::List.shown(screen)
    });
    assert_eq!(
        ui.press_to_exit(Place::List, Key::Char('q')),
        PtyExitReason::Code(0)
    );
    crit.assert_none_left();
}

/// Reject, then approve in the same tab: the Plan is approved.
#[test]
fn an_approval_after_a_rejection_in_the_same_tab_approves_the_plan() {
    let (sandbox, crit, brigade) = world();
    let mut ui = review_started(&sandbox, &crit);
    rejected(&mut ui, &sandbox, &crit);

    heard_by_banto(&crit, true);
    ui.wait_for("version 1 in force, approved in crit", |screen| {
        screen.contains("In force, version 1")
    });
    let store = seed::store(&sandbox);
    let view = store
        .open_plan_view(brigade)
        .expect("read the Plan")
        .expect("the Plan is open");
    assert_eq!(view.in_force.map(|version| version.version), Some(1));
    assert!(view.pending.is_none());
    // banto stops crit's daemon once the Plan is decided, and starts nothing else.
    ui.wait_for("crit stopped", |_| crit.count("stop") >= 1);
    assert_eq!(crit.count("plan"), 1, "{:?}", crit.calls());
    leave(ui, &crit);
}

/// Reject; the Planner writes version 2. Nothing waits for the operator's Finish and
/// the comments are read, so banto moves the open tab on by itself: one more `plan`,
/// with `--no-open` (a second tab would be a new window in the operator's browser),
/// on the file of version 2, and no `stop` between the two. No key is pressed.
/// What the operator then approves is version 2.
#[test]
fn a_new_draft_after_a_rejection_moves_the_open_tab_on_without_a_key() {
    let (sandbox, crit, brigade) = world();
    let mut ui = review_started(&sandbox, &crit);
    rejected(&mut ui, &sandbox, &crit);

    let mut store = seed::store(&sandbox);
    let two = plans::draft(&mut store, brigade, BODY_TWO, "e2e listener summary two");
    assert_eq!(two, 2);
    ui.wait_for("a second `plan` with no key pressed", |_| {
        crit.count("plan") == 2
    });
    let calls = crit.calls();
    let plans_called: Vec<&Call> = calls.iter().filter(|call| call.sub == "plan").collect();
    assert!(
        !plans_called[0].args.iter().any(|arg| arg == "--no-open"),
        "the first round is the operator's own `o`: {:?}",
        plans_called[0].args
    );
    let second = plans_called[1];
    assert_eq!(
        second.args,
        [
            "plan",
            "--name",
            second.args[2].as_str(),
            "--no-open",
            "v2.md"
        ],
        "the followed round opens no tab, on the file of version 2"
    );
    assert!(
        crit.plan_file_of(second.pid).contains(BODY_TWO),
        "crit was given a file without the new draft"
    );
    assert_eq!(
        crit.count("stop"),
        0,
        "the daemon was stopped, so the tab is a new one: {:?}",
        crit.calls()
    );
    crit.wait_for_client();
    let starts = panes::lines_of(&sandbox, "CritStart");
    assert_eq!(starts.len(), 2, "{starts:?}");
    assert!(
        starts[1].contains("version=2") && starts[1].contains("follow=yes"),
        "{starts:?}"
    );
    assert!(!starts[0].contains("follow=yes"), "{starts:?}");
    // The same draft asks for nothing more, however long banto looks at it.
    std::thread::sleep(std::time::Duration::from_millis(2500));
    assert_eq!(crit.count("plan"), 2, "{:?}", crit.calls());

    // An approval some time into the round is for version 2, the version the tab shows.
    crit.finish(true);
    ui.wait_for("version 2 in force, approved in crit", |screen| {
        screen.contains("In force, version 2")
    });
    let view = store
        .open_plan_view(brigade)
        .expect("read the Plan")
        .expect("the Plan is open");
    assert_eq!(view.in_force.map(|version| version.version), Some(2));
    leave(ui, &crit);
}

/// A new draft before the operator's first Finish does not move the tab: the page
/// stays as the operator reads it, banto says what crit and the draft are, and the
/// Finish that comes is for the version crit showed. Approved, it approves nothing
/// (the draft is newer), and `o` then starts crit on version 2.
#[test]
fn a_new_draft_before_the_first_finish_leaves_the_tab_and_an_approval_approves_nothing() {
    let (sandbox, crit, brigade) = world();
    let mut ui = review_started(&sandbox, &crit);

    let mut store = seed::store(&sandbox);
    let two = plans::draft(&mut store, brigade, BODY_TWO, "e2e listener summary two");
    assert_eq!(two, 2);
    ui.wait_for("what crit shows and what the draft is", |screen| {
        screen.contains("crit is version 1, the draft is version 2")
    });
    // Long enough for several ticks, each of which would have moved a tab that may
    // be moved.
    std::thread::sleep(std::time::Duration::from_millis(2500));
    assert_eq!(
        crit.count("plan"),
        1,
        "banto moved a tab the operator is reading: {:?}",
        crit.calls()
    );
    assert_eq!(crit.count("stop"), 0, "{:?}", crit.calls());
    assert_eq!(panes::lines_of(&sandbox, "CritSuperseded").len(), 1);

    crit.finish(true);
    ui.wait_for("the refusal of the old version", |screen| {
        screen.contains("approved version 1 in crit, but banto did not approve it")
    });
    let view = store
        .open_plan_view(brigade)
        .expect("read the Plan")
        .expect("the Plan is open");
    assert!(
        view.in_force.is_none(),
        "version 1 is in force: {:?}",
        view.in_force
    );
    assert_eq!(view.pending.map(|version| version.version), Some(2));

    ui.press(
        Place::Reading,
        Key::Char('o'),
        "crit started on version 2",
        |_| crit.count("plan") == 2,
    );
    let calls = crit.calls();
    let second = calls
        .iter()
        .filter(|call| call.sub == "plan")
        .nth(1)
        .expect("the second plan call");
    assert_eq!(
        second.args.last().map(String::as_str),
        Some("v2.md"),
        "{:?}",
        second.args
    );
    assert!(
        crit.plan_file_of(second.pid).contains(BODY_TWO),
        "crit was given a file without the new draft"
    );
    assert_eq!(panes::lines_of(&sandbox, "CritStart").len(), 2);
    leave(ui, &crit);
}

/// A crit whose daemon says another `api_version` is one banto cannot listen to:
/// the rejection is still read and the Planner told, then the daemon is stopped and
/// the screen says each round opens in a new tab.
#[test]
fn a_crit_banto_cannot_listen_to_is_stopped_after_the_rejection_is_read() {
    let (sandbox, crit, _) = world();
    crit.set_api_version(2);
    let mut ui = review_started(&sandbox, &crit);

    crit.set_comments(&[COMMENT]);
    crit.finish(false);
    ui.wait_for("the comments sent to the Planner", |_| {
        seed::queued_messages(&sandbox)
            .iter()
            .any(|message| message.contains("did not approve"))
    });
    ui.wait_for("crit stopped", |_| crit.count("stop") >= 1);
    let subs = subs(&crit);
    let at = |sub: &str| subs.iter().position(|one| one == sub);
    assert!(
        at("comments") < at("stop") && at("comments").is_some(),
        "`comments` has to come before `stop`: {:?}",
        crit.calls()
    );
    ui.wait_for("the note that each round opens in a new tab", |screen| {
        screen.contains("cannot be listened to") && screen.contains("each round of this review")
    });
    assert_eq!(subs.iter().filter(|sub| *sub == "plan").count(), 1);
    leave(ui, &crit);
}

/// `crit stop` run from outside while the client waits is not a rejection: the client
/// ends with exit 0 and `approved: false` all the same, and only `status` says the
/// daemon is gone. Nothing is read and nothing is sent to the Planner, the screen
/// says crit was stopped, and `o` opens the draft again.
#[test]
fn a_crit_stopped_from_outside_is_not_a_rejection() {
    let (sandbox, crit, _) = world();
    let mut ui = review_started(&sandbox, &crit);

    crit.set_comments(&[COMMENT]);
    crit.stop_from_outside();
    ui.wait_for("the note that crit was stopped", |screen| {
        screen.contains("stopped before a verdict")
    });
    assert_eq!(
        crit.events(),
        ["stopped from outside plan_clients=1"],
        "the stand-in's daemon was not the one stopped"
    );
    assert_eq!(crit.count("comments"), 0, "{:?}", crit.calls());
    assert!(
        seed::queued_messages(&sandbox)
            .iter()
            .all(|message| !message.contains("did not approve")),
        "the Planner was told of a rejection: {:?}",
        seed::queued_messages(&sandbox)
    );

    // `o` starts the review again, on a daemon of its own.
    ui.press(
        Place::Reading,
        Key::Char('o'),
        "crit started again on the draft",
        |_| crit.count("plan") == 2,
    );
    crit.wait_for_client();
    leave(ui, &crit);
}

/// The same stop in the order the real crit was measured to have: the client ends
/// first and `status` still says a daemon runs for about 200ms, with the health check
/// taking the connection and not answering. banto settles on `status` for a second
/// before it believes either, so the result is the one of a stop that was seen at once.
#[test]
fn a_crit_that_is_still_called_running_just_after_its_stop_is_waited_out() {
    let (sandbox, crit, _) = world();
    let mut ui = review_started(&sandbox, &crit);

    crit.set_comments(&[COMMENT]);
    crit.silence_health();
    crit.stop_from_outside_late();
    ui.wait_for("the note that crit was stopped", |screen| {
        screen.contains("stopped before a verdict")
    });
    assert_eq!(crit.count("comments"), 0, "{:?}", crit.calls());
    assert_eq!(
        crit.count("stop"),
        0,
        "banto stopped a crit that was gone: {:?}",
        crit.calls()
    );
    assert!(
        seed::queued_messages(&sandbox)
            .iter()
            .all(|message| !message.contains("did not approve")),
        "the Planner was told of a rejection: {:?}",
        seed::queued_messages(&sandbox)
    );
    leave(ui, &crit);
}

/// A daemon that stays running and does not answer is neither proven alive nor gone:
/// nothing it holds is believed, nothing is sent to the Planner, and it is stopped.
#[test]
fn a_daemon_that_does_not_answer_is_stopped_and_believed_in_nothing() {
    let (sandbox, crit, _) = world();
    let mut ui = review_started(&sandbox, &crit);

    crit.set_comments(&[COMMENT]);
    crit.silence_health();
    crit.finish(false);
    ui.wait_for("the note that crit did not answer", |screen| {
        screen.contains("crit did not answer")
    });
    // The note is on screen when banto decides; the `stop` it asks for follows.
    ui.wait_for("crit stopped", |_| crit.count("stop") >= 1);
    assert_eq!(crit.count("comments"), 0, "{:?}", crit.calls());
    assert_eq!(crit.count("stop"), 1, "{:?}", crit.calls());
    assert!(
        seed::queued_messages(&sandbox)
            .iter()
            .all(|message| !message.contains("did not approve")),
        "the Planner was told of a rejection: {:?}",
        seed::queued_messages(&sandbox)
    );
    leave(ui, &crit);
}
