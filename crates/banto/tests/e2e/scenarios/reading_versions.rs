//! The reading screen (F5) on a Plan that has more than one version.

use banto_core::model::PtyExitReason;

use crate::driver::{Key, Place, Ui};
use crate::env::Sandbox;
use crate::{plans, seed};

const DIRECTOR_ID: &str = "e2e00000-0000-4000-8000-000000000031";
const DIRECTOR_TITLE: &str = "e2e versions director 6619";
const PLAN_TITLE: &str = "e2e versions plan 4471";

/// A sandbox with a brigade whose Director is in the list and whose Plan `build`
/// has put through its versions.
fn world(build: impl FnOnce(&mut banto_io::store::Store, banto_core::model::BrigadeId)) -> Sandbox {
    let sandbox = Sandbox::new();
    let director = seed::claude_session(&sandbox, DIRECTOR_ID, DIRECTOR_TITLE);
    let mut store = seed::store(&sandbox);
    let brigade = seed::brigade(&mut store, "e2e versions brigade", &director);
    build(&mut store, brigade);
    sandbox
}

/// Version 1 approved by the operator, versions 2 and 3 released by the Planner.
pub fn released_world() -> Sandbox {
    world(|store, brigade| {
        seed::plan_draft(store, brigade, PLAN_TITLE, "e2e released body one");
        plans::approve(store, brigade, 1);
        plans::draft(
            store,
            brigade,
            "e2e released body two",
            "e2e released summary two",
        );
        plans::release(store, brigade);
        plans::draft(
            store,
            brigade,
            "e2e released body three",
            "e2e released summary three",
        );
        plans::release(store, brigade);
    })
}

/// Version 1 approved, and a draft of version 2 that changes one line of it.
pub fn diff_world() -> Sandbox {
    world(|store, brigade| {
        seed::plan_draft(
            store,
            brigade,
            PLAN_TITLE,
            "e2e diff keeps this line\ne2e diff old line\ne2e diff last line",
        );
        plans::approve(store, brigade, 1);
        plans::draft(
            store,
            brigade,
            "e2e diff keeps this line\ne2e diff new line\ne2e diff last line",
            "e2e diff summary two",
        );
    })
}

/// Version 1 approved, and a draft of version 2 with the same body.
pub fn same_world() -> Sandbox {
    world(|store, brigade| {
        seed::plan_draft(store, brigade, PLAN_TITLE, "e2e same body 9027");
        plans::approve(store, brigade, 1);
        plans::draft(store, brigade, "e2e same body 9027", "e2e same summary two");
    })
}

/// Starts banto, opens the reading screen and waits until every string of `until`
/// is on it. A scenario judges the whole screen afterwards, so one line that is
/// drawn early is not a sign the rest is: a runner that hands banto's frame over
/// in pieces (macOS did, once) shows the first line and not the lines below it.
fn read(sandbox: &Sandbox, until: &[&str]) -> Ui {
    let mut ui = Ui::start(sandbox);
    ui.wait_for("the seeded Director in the list", |screen| {
        Place::List.shown(screen) && screen.contains(DIRECTOR_TITLE)
    });
    ui.press(
        Place::List,
        Key::F(5),
        "the Plan on the reading screen",
        |screen| Place::Reading.shown(screen) && until.iter().all(|line| screen.contains(line)),
    );
    ui
}

fn leave(mut ui: Ui) {
    ui.press(Place::Reading, Key::Esc, "the list again", |screen| {
        Place::List.shown(screen)
    });
    assert_eq!(
        ui.press_to_exit(Place::List, Key::Char('q')),
        PtyExitReason::Code(0)
    );
}

/// Version 1 the operator approved, versions 2 and 3 the Planner released on its
/// own: the screen says version 3 is in force and lists what was released since
/// version 1, each with the summary the Planner wrote, and draws the body of the
/// version in force.
#[test]
fn f5_lists_what_the_planner_released_since_the_operator_approved() {
    let sandbox = released_world();
    let expected = [
        PLAN_TITLE,
        "In force, version 3",
        "released by the Planner",
        "Released by the Planner since you approved version 1:",
        "v2 \u{2014} e2e released summary two",
        "v3 \u{2014} e2e released summary three",
        "e2e released body three",
    ];
    let ui = read(&sandbox, &expected);
    let screen = ui.text();
    for expected in expected {
        assert!(
            screen.contains(expected),
            "the screen lacks {expected:?}:\n{screen}"
        );
    }
    // Version 1 is the one the operator approved, so it is the list's heading and
    // no row of it; and the list is drawn once.
    assert!(
        !screen.contains("v1 \u{2014}"),
        "version 1 is listed:\n{screen}"
    );
    assert_eq!(
        screen.matches("Released by the Planner since").count(),
        1,
        "{screen}"
    );
    leave(ui);
}

/// A draft above the version in force: the screen shows what approving it would
/// change, the lines the draft removes and adds, ahead of the draft's whole body.
#[test]
fn f5_shows_what_the_draft_changes_in_the_version_in_force() {
    let sandbox = diff_world();
    let expected = [
        "Changes from version 1 in force:",
        "In force, version 1",
        "Body not shown while a draft awaits approval.",
        "Draft, version 2 \u{2014} awaits your approval",
        "e2e diff summary two",
        "- e2e diff old line",
        "+ e2e diff new line",
        "Version 2 in full:",
    ];
    let ui = read(&sandbox, &expected);
    let screen = ui.text();
    for expected in expected {
        assert!(
            screen.contains(expected),
            "the screen lacks {expected:?}:\n{screen}"
        );
    }
    leave(ui);
}

/// A draft whose body is the version in force's, which the screen says in a line
/// and does not draw as a change.
#[test]
fn f5_says_when_the_draft_has_the_body_in_force() {
    let sandbox = same_world();
    // What is judged is an absence, so the wait is for the draft's whole block: a
    // frame that has not drawn it yet cannot pass for one that left the diff out.
    let ui = read(
        &sandbox,
        &[
            "In force, version 1",
            "Draft, version 2 \u{2014} awaits your approval",
            "e2e same summary two",
            "Body is the same as version 1 in force.",
        ],
    );
    let screen = ui.text();
    assert!(!screen.contains("Changes from version"), "{screen}");
    leave(ui);
}
