//! What banto does by itself when it starts.

use banto_core::model::PtyExitReason;

use crate::driver::{Key, Place, Ui};
use crate::env::Sandbox;
use crate::{panes, seed};

const DIRECTOR_ID: &str = "e2e00000-0000-4000-8000-000000000021";
const DIRECTOR_TITLE: &str = "e2e startup director 3185";

/// The kinds of `panes.log` line that say an agent's pane was opened, or tried
/// to be: banto's command to open one, the trust review it opens for Codex, and
/// the answer of the spawn.
const PANE_OPENING: &[&str] = &[
    "OpenEmbedded",
    "OpenCodexTrustPane",
    "Spawned",
    "SpawnFailed",
];

/// A banto started over a database that has a brigade does not open a pane for
/// any of its members by itself. A pane is a running agent: in a throwaway world
/// that is a Claude asking to be logged in, and in the operator's own it is a
/// second copy of a session already running. A brigade is opened when the operator
/// opens it (`B`, or `Enter` on its Director).
///
/// What is looked at, and why: `panes.log`, which the UI writes for every pane it
/// opens or tries to open, `OpenEmbedded` before any spawn, so that no pane exists
/// without a line there; and the brigade's member rows, which hold the session a
/// pane would be opened for and which an opened brigade changes. Neither depends on
/// which path would open a pane, which is the point: this was seen once, in a
/// throwaway banto, and no change fixed it, so the check is on the effect and not
/// on a cause. The agent binaries point at nothing (`env.rs`), so even a pane
/// opened here could not start a real agent; it would show as `SpawnFailed`.
///
/// The log is shown to be read at all by its `start` line, which the UI writes
/// when it comes up: without it an empty result could be a log that is not there.
#[test]
fn banto_opens_no_agent_pane_by_itself() {
    let sandbox = Sandbox::new();
    sandbox.configure(|config| {
        config.insert("agents".into(), toml::Value::String("claude".into()));
    });
    let director = seed::claude_session(&sandbox, DIRECTOR_ID, DIRECTOR_TITLE);
    let (brigade, members_before) = {
        let mut store = seed::store(&sandbox);
        let brigade = seed::brigade(&mut store, "e2e startup brigade", &director);
        seed::plan_draft(&mut store, brigade, "e2e startup plan", "e2e startup body");
        (brigade, members(&store, brigade))
    };

    let mut ui = Ui::start(&sandbox);
    ui.wait_for("the seeded Director in the list", |screen| {
        Place::List.shown(screen) && screen.contains(DIRECTOR_TITLE)
    });
    // Nothing to wait for: an absence. banto's own periodic work (its one-second
    // tick, the reads that follow a first frame) is what would open a pane, so the
    // list is left to run through several of them before the log is read.
    std::thread::sleep(std::time::Duration::from_secs(4));
    assert_eq!(
        panes::lines_of(&sandbox, "start").len(),
        1,
        "banto's pane log has no start line: {:?}",
        panes::kinds(&sandbox)
    );
    let opened: Vec<String> = panes::kinds(&sandbox)
        .into_iter()
        .filter(|kind| PANE_OPENING.contains(&kind.as_str()))
        .collect();
    assert!(
        opened.is_empty(),
        "banto opened a pane by itself: {opened:?}\n{:?}",
        panes::kinds(&sandbox)
    );

    let exit = ui.press_to_exit(Place::List, Key::Char('q'));
    assert_eq!(exit, PtyExitReason::Code(0));
    let store = seed::store(&sandbox);
    assert_eq!(
        members(&store, brigade),
        members_before,
        "banto changed the brigade's members by itself"
    );
}

/// The brigade's members as the roster holds them: the token, the role and the
/// session each is bound to.
fn members(store: &banto_io::store::Store, brigade: banto_core::model::BrigadeId) -> Vec<String> {
    store
        .brigade_members(brigade)
        .expect("read the roster")
        .into_iter()
        .map(|member| {
            format!(
                "{:?} {:?} {:?}",
                member.token,
                member.role,
                member.session_id.map(|id| id.0)
            )
        })
        .collect()
}

/// The check above can fail: with the Director opened by hand (`Enter` on its row),
/// the log has a line of the kinds it says are absent. The agent binary is a path
/// that does not exist, so the pane does not start; the attempt is what is logged.
#[test]
fn opening_the_director_by_hand_is_logged_as_a_pane_opening() {
    let sandbox = Sandbox::new();
    sandbox.configure(|config| {
        config.insert("agents".into(), toml::Value::String("claude".into()));
    });
    let director = seed::claude_session(&sandbox, DIRECTOR_ID, DIRECTOR_TITLE);
    {
        let mut store = seed::store(&sandbox);
        seed::brigade(&mut store, "e2e startup brigade", &director);
    }

    let mut ui = Ui::start(&sandbox);
    ui.wait_for("the seeded Director in the list", |screen| {
        Place::List.shown(screen) && screen.contains(DIRECTOR_TITLE)
    });
    // `Key` has no Enter; a terminal sends it as a carriage return.
    ui.press(
        Place::List,
        Key::Char('\r'),
        "a pane opening in banto's log",
        |_| {
            panes::kinds(&sandbox)
                .iter()
                .any(|kind| PANE_OPENING.contains(&kind.as_str()))
        },
    );
}
