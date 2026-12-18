//! The reading screen (`F5`) over a brigade banto finds in its database.

use banto_core::model::PtyExitReason;

use crate::driver::{Key, Place, Ui};
use crate::env::Sandbox;
use crate::seed;

const DIRECTOR_ID: &str = "e2e00000-0000-4000-8000-000000000001";
const DIRECTOR_TITLE: &str = "e2e director 4417";
const STAGE: &str = "e2e stage 2093";
const PLAN_TITLE: &str = "e2e plan 6581";
const PLAN_BODY: &str = "e2e plan body 3306";

/// The only session in the list is a brigade's Director, so it is the row the
/// cursor starts on and `F5` reads its brigade. The brigade is not staged: its
/// Director has no pane, so no agent is started.
pub fn world() -> Sandbox {
    let sandbox = Sandbox::new();
    let director = seed::claude_session(&sandbox, DIRECTOR_ID, DIRECTOR_TITLE);
    let mut store = seed::store(&sandbox);
    let brigade = seed::brigade(&mut store, "e2e brigade", &director);
    seed::progress(&mut store, brigade, STAGE, "t1");
    seed::plan_draft(&mut store, brigade, PLAN_TITLE, PLAN_BODY);
    sandbox
}

#[test]
fn f5_reads_the_seeded_brigade_and_q_quits() {
    let sandbox = world();

    let mut ui = Ui::start(&sandbox);
    ui.wait_for("the seeded Director in the list", |screen| {
        Place::List.shown(screen) && screen.contains(DIRECTOR_TITLE)
    });
    ui.press(
        Place::List,
        Key::F(5),
        "the seeded brigade's Progress and Plan on the reading screen",
        |screen| {
            Place::Reading.shown(screen)
                && screen.contains(DIRECTOR_TITLE)
                && screen.contains(STAGE)
                && screen.contains(PLAN_TITLE)
                && screen.contains(PLAN_BODY)
        },
    );
    // `q` does nothing on the reading screen; Esc closes it.
    ui.press(Place::Reading, Key::Esc, "the list again", |screen| {
        Place::List.shown(screen)
    });
    let exit = ui.press_to_exit(Place::List, Key::Char('q'));
    assert_eq!(exit, PtyExitReason::Code(0));
}
