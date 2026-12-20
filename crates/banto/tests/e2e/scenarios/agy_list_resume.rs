//! A conversation of agy's in banto's list: listed once it exists, read as open for
//! as long as an agy holds it and as time since when it does not (a graceful end and
//! `kill -9` alike), resumed from the list in a pane, and refused a second resume
//! while it is open. The list is read twice over: by `banto list --json`, which is
//! the same snapshot as the screen's rows, and by the screen's own refusal.
//!
//! agy runs only from a copy inside the world, against the stand-in model (`agy.rs`).
//! The conversation is made by an agy the scenario starts in a PTY of its own, not
//! in one of banto's panes; the resume in the pane is banto's own launch.

use std::time::{Duration, Instant};

use banto_core::model::PtyExitReason;

use crate::agy::{self, Trail};
use crate::driver::{Key, Place, Ui};
use crate::env::{Agents, Sandbox};
use crate::stub::{Api, Reply, RequestKind, Rule, Stub, When};

const SEED_PROMPT: &str = "e2e agy list resume 7281";
const SEED_REPLY: &str = "e2e-agy-list-seed-reply-3345";

/// How long the list is given to follow agy: the lock is read on a tick and a
/// closed agy's lock is released by the kernel at once.
const FOLLOW: Duration = Duration::from_secs(30);

#[test]
fn an_agy_conversation_is_open_in_the_list_while_agy_holds_it_and_can_be_resumed_once() {
    let Some(exe) = agy::find() else {
        return;
    };
    let stub = Stub::start().expect("start the stand-in model endpoint");
    let _trail = Trail(&stub);
    stub.add_rule(Rule::new(
        When::default()
            .api(Api::Gemini)
            .kind(RequestKind::Auxiliary)
            .anywhere_contains(SEED_PROMPT),
        Reply::text(SEED_PROMPT),
    ));
    stub.add_rule(Rule::new(
        When::default().api(Api::Gemini).fresh_contains(SEED_PROMPT),
        Reply::text(SEED_REPLY),
    ));

    let mut sandbox = Sandbox::new();
    let agy_exe = agy::prepare(&mut sandbox, &stub, &exe);
    sandbox.set_agents(&Agents {
        listed: "agy",
        binaries: vec![("agy", agy_exe.clone())],
    });
    agy::install(&sandbox);

    // banto first: the database `list --json` reads is the one the UI creates.
    let mut ui = Ui::start(&sandbox);
    ui.wait_for("the list", |screen| Place::List.shown(screen));

    // The conversation is made by an agy that stays open.
    let (mut made_in, seed) =
        agy::open_conversation(&sandbox, &agy_exe, &stub, SEED_PROMPT, SEED_REPLY);
    let activity = wait_for_activity(&mut ui, &sandbox, &seed, "open while agy holds it", |a| {
        agy::is_open(a)
    });
    println!("held by agy: activity {activity:?}");
    ui.wait_for("the conversation in the screen's list", |screen| {
        Place::List.shown(screen) && screen.contains(SEED_PROMPT)
    });

    // A resume of what is open is refused, and no pane opens.
    ui.press(
        Place::List,
        Key::Enter,
        "the refusal to resume an open conversation",
        |screen| screen.contains("already running elsewhere"),
    );
    // The refusal replaces the bar's key hints, so the list is judged by the right half
    // still having no pane in it.
    assert!(
        ui.text().contains("Select a session and press Enter."),
        "a pane opened on an open conversation:\n{}",
        ui.text()
    );

    // A graceful end: the list gives the time since.
    made_in.type_line("/exit");
    let ended = wait_for_activity(&mut ui, &sandbox, &seed, "closed after /exit", |a| {
        !agy::is_open(a)
    });
    println!("after /exit: activity {ended:?}");
    drop(made_in);

    // The resume from the list opens a pane, and the list reads it as open again.
    let resumed_at = Instant::now();
    ui.press(
        Place::List,
        Key::Enter,
        "the conversation resumed in a pane",
        |screen| Place::Pane.shown(screen),
    );
    let activity = wait_for_activity(&mut ui, &sandbox, &seed, "open in banto's pane", |a| {
        agy::is_open(a)
    });
    println!("held by banto's pane: activity {activity:?}");

    // `kill -9` of that agy: nothing closed it, and the list still stops saying open.
    ui.let_agents_age(resumed_at);
    agy::kill_9(&agy_exe);
    let killed = wait_for_activity(&mut ui, &sandbox, &seed, "closed after kill -9", |a| {
        !agy::is_open(a)
    });
    println!("after kill -9: activity {killed:?}");

    if Place::Pane.shown(&ui.text()) {
        ui.press(Place::Pane, Key::F(2), "the list with the keys", |screen| {
            Place::List.shown(screen)
        });
    }
    let (asked, exit) = ui.quit_answering(Place::List, Key::Char('q'));
    println!("banto's quit question: {asked:?}");
    assert_eq!(exit, PtyExitReason::Code(0));
    println!("{}", stub.describe_unscripted());
    agy::refuse_model_api_hits(&stub);
}

/// Polls the list for the conversation's activity until `done` holds, keeping the
/// UI's screen read meanwhile.
fn wait_for_activity(
    ui: &mut Ui,
    sandbox: &Sandbox,
    session: &banto_core::model::SessionId,
    what: &str,
    done: impl Fn(&str) -> bool,
) -> String {
    let deadline = Instant::now() + FOLLOW;
    let mut last = None;
    loop {
        last = agy::activity_of(sandbox, session).or(last);
        if let Some(activity) = &last
            && done(activity)
        {
            return activity.clone();
        }
        assert!(
            Instant::now() < deadline,
            "the list never showed the conversation {what}; last activity {last:?}\n{}",
            ui.text()
        );
        ui.pump_for(Duration::from_millis(500));
    }
}
