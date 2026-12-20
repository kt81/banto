//! agy can end up holding a conversation banto does not know it holds: it makes one
//! at `/rename` before any prompt, and it moves between conversations inside one
//! pane (`/new`, `/resume`). Each scenario starts the conversation in a pane of
//! banto's (`n`) and asks what banto then lets the operator do with its row:
//!
//! - a pane renamed before its first line is joined to its conversation once the
//!   turn is done, so `B` forms a Brigade and the Director's pane can be entered;
//! - the same with a Worker model agy does not know, typed in the picker;
//! - a Brigade turned away because agy has not trusted the folder leaves the
//!   Director's pane running;
//! - a row whose conversation a pane switched to is refused, with the pane that may
//!   hold it marked and brought forward, until that pane is closed.
//!
//! agy runs only from a copy inside the world, against the stand-in model
//! (`agy.rs`). The refusal's own words are matched on the parts that do not move
//! with its wording: `is open in agy` and `unidentified`.

use std::path::Path;
use std::time::{Duration, Instant};

use banto_core::model::{PtyExitReason, SessionId};
use banto_io::agy_home::AgyHome;
use banto_io::agy_presence::{FileLockPresence, read_presence};

use crate::agy::{self, Trail};
use crate::brigade::Brigade;
use crate::driver::{Key, Place, Ui};
use crate::env::{Agents, Sandbox};
use crate::panes;
use crate::stub::{Api, Reply, RequestKind, Rule, Stub, When};

const FIRST_LINE: &str = "alpha e2e agy holder first 4417";
const FIRST_REPLY: &str = "e2e-holder-first-reply-5520";
const SECOND_LINE: &str = "bravo e2e agy holder second 8820";
const SECOND_REPLY: &str = "e2e-holder-second-reply-1307";
const OTHER_LINE: &str = "charlie e2e agy holder elsewhere 1093";
const OTHER_REPLY: &str = "e2e-holder-elsewhere-reply-6642";
const RENAMED: &str = "e2e-renamed-session";

/// How long banto and agy are given for what takes a turn of agy's, an index row or
/// a pane to start.
const SLOW: Duration = Duration::from_secs(60);
/// How many panes a scenario may start for one that reads agy's index cleanly.
/// How long the stand-in holds the first turn of scenario a open.
const TURN_HELD: Duration = Duration::from_secs(5);
const START_ATTEMPTS: usize = 3;

/// Prints banto's own record of its panes when the scenario fails, and only then:
/// which pane was opened, joined to which conversation, ended or refused, and when.
/// What the screen cannot say of a pane that never got its conversation.
struct PanesTrail<'a>(&'a Sandbox);

impl Drop for PanesTrail<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("--- panes.log ---");
            for line in panes::lines(self.0) {
                eprintln!("{line}");
            }
            eprintln!("--- end of panes.log ---");
            let home = AgyHome::in_gemini_home(&self.0.home().join(".gemini"));
            eprintln!("--- presence ---");
            for entry in std::fs::read_dir(home.presence_dir())
                .into_iter()
                .flatten()
                .flatten()
            {
                let name = entry.file_name().to_string_lossy().into_owned();
                let id = name.trim_end_matches(".lock");
                let reading = read_presence(&home, id, &FileLockPresence);
                eprintln!("{name}: {reading:?}");
            }
            eprintln!("--- end of presence ---");
        }
    }
}

/// One scenario's world: the sandbox with agy installed in it, and agy's copy.
struct World {
    sandbox: Sandbox,
    agy: std::path::PathBuf,
}

/// Teaches the stub the lines a scenario types: agy names a conversation from a side
/// request to a small model (what the list then shows), and the turn itself.
fn script(stub: &Stub, turns: &[(&str, &str)]) {
    for (line, reply) in turns {
        script_held(stub, line, reply, Duration::ZERO);
    }
}

/// [`script`] for one line whose turn stays open for `hold` before the stand-in
/// answers it.
fn script_held(stub: &Stub, line: &str, reply: &str, hold: Duration) {
    stub.add_rule(Rule::new(
        When::default()
            .api(Api::Gemini)
            .kind(RequestKind::Auxiliary)
            .anywhere_contains(line),
        Reply::text(line),
    ));
    stub.add_rule(
        Rule::new(
            When::default().api(Api::Gemini).fresh_contains(line),
            Reply::text(reply),
        )
        .delayed(hold),
    );
}

/// A world with agy installed. `picker` sets `[brigade] worker_agent = "select"`,
/// which makes `B` ask for the Workers' model before it forms.
fn world(stub: &Stub, exe: &Path, picker: bool) -> World {
    let mut sandbox = Sandbox::new();
    let agy = agy::prepare(&mut sandbox, stub, exe);
    sandbox.set_agents(&Agents {
        listed: "agy",
        binaries: vec![("agy", agy.clone())],
    });
    agy::install(&sandbox);
    if picker {
        sandbox.configure(|config| {
            let mut brigade = toml::Table::new();
            brigade.insert("workers".to_string(), toml::Value::Integer(1));
            brigade.insert(
                "worker_agent".to_string(),
                toml::Value::String("select".to_string()),
            );
            config.insert("brigade".to_string(), toml::Value::Table(brigade));
        });
    }
    World { sandbox, agy }
}

/// The ids of agy's rows in `banto list --json`, in the list's own order.
fn agy_rows(sandbox: &Sandbox) -> Vec<(String, String)> {
    agy::listed(sandbox)
        .into_iter()
        .filter(|row| row["agent"] == "agy")
        .map(|row| {
            (
                row["id"].as_str().unwrap_or_default().to_string(),
                row["title"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

fn agy_ids(sandbox: &Sandbox) -> Vec<String> {
    agy_rows(sandbox).into_iter().map(|(id, _)| id).collect()
}

/// The conversation that is in the list now and was not in `before`.
fn wait_for_new_row(ui: &mut Ui, sandbox: &Sandbox, before: &[String]) -> SessionId {
    let deadline = Instant::now() + SLOW;
    loop {
        if let Some(id) = agy_ids(sandbox).into_iter().find(|id| !before.contains(id)) {
            return SessionId(id);
        }
        assert!(
            Instant::now() < deadline,
            "no new agy conversation in the list\n{}",
            ui.text()
        );
        ui.pump_for(Duration::from_secs(1));
    }
}

/// `n` in the work folder: a pane with a bare agy in it, then `rename` if given, then
/// `line`, until its `reply` is in the pane and the conversation is in the list.
fn new_session(ui: &mut Ui, w: &World, rename: Option<&str>, line: &str, reply: &str) -> SessionId {
    let before = agy_ids(&w.sandbox);
    for attempt in 1..=START_ATTEMPTS {
        let holes = panes::lines_of(&w.sandbox, "AgyIndexUnreadable").len();
        ui.press(
            Place::List,
            Key::Char('n'),
            "the new-session dialog",
            |screen| screen.contains(" New Session "),
        );
        ui.type_line(&w.sandbox.work().display().to_string());
        ui.wait_for_within(SLOW, "a pane with the keys", |screen| {
            Place::Pane.shown(screen)
        });
        // Seconds after its first draw agy's input is still being set up, and
        // characters typed into it are lost (measured with agy 1.6.1).
        ui.pump_for(Duration::from_secs(8));
        agy::refuse_approval(&ui.text(), "the new session started");
        // A read of agy's index that failed while agy was still making it (seen on
        // both runners about 0.3 s after the pane started) leaves the pane with a
        // hole in what it knows of the index, and a pane with a hole binds nothing
        // (`banto_core::agy_bind`, rule 2). A pane like that is not what these
        // scenarios are about: end it before it has a conversation and start
        // another.
        if panes::lines_of(&w.sandbox, "AgyIndexUnreadable").len() == holes {
            break;
        }
        assert!(
            attempt < START_ATTEMPTS,
            "{START_ATTEMPTS} new panes in a row read agy's index as unreadable at their start\n{}",
            ui.text()
        );
        println!(
            "attempt {attempt}: the pane's first read of agy's index failed; starting another"
        );
        end_pane(ui);
    }
    if let Some(name) = rename {
        ui.type_line(&format!("/rename {name}"));
        ui.pump_for(Duration::from_secs(5));
    }
    ui.type_line(line);
    ui.wait_for_within(SLOW, "the stand-in's reply in the pane", |screen| {
        agy::refuse_approval(screen, "answering the first line");
        screen.contains(reply)
    });
    wait_for_new_row(ui, &w.sandbox, &before)
}

/// The pane with the keys ended with the prefix and `x`, and the list back.
fn end_pane(ui: &mut Ui) {
    ui.tap(Key::Ctrl('b'));
    ui.press_when(
        "the pane's prefix",
        |_| true,
        Key::Char('x'),
        "the question about ending the pane",
        |screen| screen.contains("End Session") && screen.contains("Enter end"),
    );
    ui.tap(Key::Enter);
    ui.wait_for_within(SLOW, "the pane gone", |screen| !Place::Pane.shown(screen));
    ui.pump_for(Duration::from_secs(5));
}

/// Until banto has joined the pane to the conversation it made (a `RekeyPty` for it
/// in panes.log): from then on the pane is the conversation's own, and `B` on its
/// row reopens it.
fn wait_for_binding(ui: &mut Ui, sandbox: &Sandbox, id: &SessionId) {
    ui.wait_for_within(
        SLOW,
        &format!("the pane joined to the conversation {}", id.0),
        |_| {
            panes::lines_of(sandbox, "RekeyPty")
                .iter()
                .any(|line| line.contains(&id.0))
        },
    );
}

/// The keys on the list: from a pane `F2` leaves it, and from the list `F2` would
/// move them into the staged pane, so it is pressed only where a pane has them.
fn keys_on_list(ui: &mut Ui) {
    if Place::Pane.shown(&ui.text()) {
        ui.tap(Key::F(2));
    }
    ui.wait_for("the list with the keys", |screen| Place::List.shown(screen));
}

/// The list with `id`'s row selected: by its place in `banto list --json`, which is
/// the list's own order with nothing pinned or grouped, and checked by the row's
/// title being drawn reversed.
fn select_row(ui: &mut Ui, sandbox: &Sandbox, id: &SessionId) {
    keys_on_list(ui);
    let rows = agy::listed(sandbox);
    let at = rows
        .iter()
        .position(|row| row["id"] == id.0.as_str())
        .unwrap_or_else(|| panic!("{} is not in the list", id.0));
    let title: String = rows[at]["title"]
        .as_str()
        .unwrap_or_default()
        .chars()
        .take(12)
        .collect();
    for _ in 0..rows.len() {
        ui.tap(Key::Char('k'));
        ui.pump_for(Duration::from_millis(150));
    }
    for _ in 0..at {
        ui.tap(Key::Char('j'));
        ui.pump_for(Duration::from_millis(150));
    }
    ui.pump_for(Duration::from_millis(500));
    let selected = ui.reversed_runs();
    assert!(
        selected.iter().any(|run| run.contains(&title)),
        "the row of {} (title starting {title:?}) is not the selected one; reversed runs {selected:?}\n{}",
        id.0,
        ui.text()
    );
}

/// What `B` leaves behind in a world, read after the keys were sent.
struct Pressed {
    /// The line count of panes.log at `B`: what the pane log says since is the
    /// formation's.
    log: usize,
    at: Instant,
}

/// `B` on `director`'s row. The dialogs that come are answered in the order they
/// come: the question whether to reopen the Director's pane with Enter, and the
/// Workers' picker, when there is one, with `model`. `done` ends the wait for what
/// `B` comes to.
fn press_b(
    ui: &mut Ui,
    w: &World,
    director: &SessionId,
    model: Option<&str>,
    what: &str,
    mut done: impl FnMut(&str) -> bool,
) -> Pressed {
    select_row(ui, &w.sandbox, director);
    let pressed = Pressed {
        log: panes::lines(&w.sandbox).len(),
        at: Instant::now(),
    };
    ui.tap(Key::Char('B'));
    let deadline = Instant::now() + SLOW;
    let mut picked = false;
    loop {
        let screen = ui.text();
        if done(&screen) {
            return pressed;
        }
        if screen.contains("Reopen Director") {
            ui.tap(Key::Enter);
            // Gone before anything else is sent: a second Enter would reach the list.
            ui.wait_for("the reopen question gone", |screen| {
                !screen.contains("Reopen Director")
            });
            continue;
        }
        if let Some(model) = model
            && !picked
            && screen.contains(" New Brigade ")
        {
            assert!(
                screen.contains("Workers \u{2014} agy"),
                "the Workers' picker is not on agy\n{screen}"
            );
            for _ in 0..40 {
                ui.tap(Key::Backspace);
                ui.pump_for(Duration::from_millis(30));
            }
            ui.type_line(model);
            picked = true;
            continue;
        }
        assert!(
            Instant::now() < deadline,
            "not on screen after {SLOW:?}: {what}\n{screen}"
        );
        ui.pump_for(Duration::from_millis(100));
    }
}

/// `B` on a Director's row until the database holds the Brigade.
fn form_brigade(ui: &mut Ui, w: &World, director: &SessionId, model: Option<&str>) -> Brigade {
    let mut found = None;
    let at = Instant::now();
    press_b(
        ui,
        w,
        director,
        model,
        "a Brigade under the Director in the database",
        |_| {
            if found.is_none() {
                found = Brigade::find(&w.sandbox, director, at);
            }
            found.is_some()
        },
    );
    // The keys move to a pane once the formation has put its panes up; a key sent
    // before would still reach the list (`Brigade::form` waits for the same).
    ui.wait_for("the keys moved to a pane", |screen| {
        Place::Pane.shown(screen)
    });
    found.expect("the wait ends only with a Brigade")
}

/// Enter on the Director's row in the list: the conversation is in a pane with the
/// keys, with what was typed in it, and banto refused nothing.
fn enter_directors_pane(ui: &mut Ui, w: &World, director: &SessionId, line: &str) {
    select_row(ui, &w.sandbox, director);
    let from = panes::lines(&w.sandbox).len();
    ui.tap(Key::Enter);
    // A refusal is on the status line for a few seconds only, so it is looked for
    // while the open is still out.
    let until = Instant::now() + Duration::from_secs(4);
    while Instant::now() < until {
        ui.pump_for(Duration::from_millis(250));
        let screen = ui.text();
        assert!(
            !screen.contains("failed to open") && !screen.contains("running elsewhere"),
            "banto refused to open the Director's conversation\n{screen}"
        );
    }
    ui.wait_for_within(SLOW, "the conversation in a pane with the keys", |screen| {
        agy::refuse_approval(screen, "the Director's conversation opened");
        Place::Pane.shown(screen) && screen.contains(&format!("> {line}"))
    });
    let failed: Vec<String> = panes::lines(&w.sandbox)
        .into_iter()
        .skip(from)
        .filter(|entry| entry.contains("SpawnFailed") && entry.contains(&director.0))
        .collect();
    assert!(
        failed.is_empty(),
        "the open of the Director's conversation failed: {failed:?}"
    );
}

/// Quit banto from wherever the keys are; its question about the panes is answered.
fn quit(ui: &mut Ui) {
    keys_on_list(ui);
    let (asked, exit) = ui.quit_answering(Place::List, Key::Char('q'));
    println!("banto's quit question: {asked:?}");
    assert_eq!(exit, PtyExitReason::Code(0));
}

/// `line` typed into the pane that has the keys (the keys go there first if the list
/// has them), and `pause` for agy to take it.
fn in_pane(ui: &mut Ui, line: &str, pause: Duration) {
    if !Place::Pane.shown(&ui.text()) {
        ui.tap(Key::F(2));
        ui.wait_for("a pane with the keys", |screen| Place::Pane.shown(screen));
    }
    ui.type_line(line);
    ui.pump_for(pause);
}

/// A refused row: the status line says the row is open in agy and the pane that may
/// hold it is marked unidentified, that pane has the keys, and no Brigade was written.
fn expect_refusal(ui: &mut Ui, w: &World, row: &SessionId, key: Key, what: &str) {
    select_row(ui, &w.sandbox, row);
    ui.tap(key);
    ui.wait_for_within(SLOW, what, |screen| {
        screen.contains("is open in agy") && screen.contains("marked unidentified")
    });
    // The refusal brings the pane forward with the keys; while it is up it covers the
    // key hints, so the pane is judged once it has let go.
    ui.wait_for_within(
        SLOW,
        "the pane that may hold the row has the keys",
        |screen| Place::Pane.shown(screen),
    );
    assert!(
        Brigade::find(&w.sandbox, row, Instant::now()).is_none(),
        "a Brigade was formed on a row that is open in another pane"
    );
}

/// The Director's own conversation is never ended by a failed formation: nothing hung
/// its pane up, killed it or saw it exit since `B`.
fn assert_pane_kept(ui: &Ui, w: &World, director: &SessionId, since: usize) {
    let ended: Vec<String> = panes::lines(&w.sandbox)
        .into_iter()
        .skip(since)
        .filter(|entry| {
            ["HangUpPty", "KillPty", "PtyExited"]
                .iter()
                .any(|kind| entry.split_whitespace().nth(3) == Some(kind))
                && entry.contains(&director.0)
        })
        .collect();
    assert!(
        ended.is_empty(),
        "the Director's pane was ended since B: {ended:?}\n{}",
        ui.text()
    );
    assert!(
        ui.text().contains(&format!("> {FIRST_LINE}")),
        "the Director's conversation is no longer on screen\n{}",
        ui.text()
    );
}

/// A pane renamed before its first line: agy makes the conversation at `/rename`,
/// before the pane has reported a prompt, so nothing joins them at once. Once the turn
/// is done the pane is joined, `B` forms a Brigade on the row, and the Director's pane
/// can be entered from the list.
#[test]
fn agy_a_pane_renamed_before_its_first_line_forms_a_brigade_and_its_director_opens() {
    let Some(exe) = agy::find() else {
        return;
    };
    let stub = Stub::start().expect("start the stand-in model endpoint");
    let _trail = Trail(&stub);
    // The turn stays open for seconds, so that the first read that finds the row open
    // falls between the turn's start and its end (seen on a runner, where it fell
    // there by chance): the binding then has to come from the turn's end, with no
    // read after it that differs.
    script_held(&stub, FIRST_LINE, FIRST_REPLY, TURN_HELD);
    let w = world(&stub, &exe, false);
    let _panes = PanesTrail(&w.sandbox);

    let mut ui = Ui::start(&w.sandbox);
    ui.wait_for("the list", |screen| Place::List.shown(screen));
    let director = new_session(&mut ui, &w, Some(RENAMED), FIRST_LINE, FIRST_REPLY);
    wait_for_binding(&mut ui, &w.sandbox, &director);

    let brigade = form_brigade(&mut ui, &w, &director, None);
    let _members = agy::MembersTrail(&brigade);
    assert_eq!(
        brigade.session_of(&mut ui, banto_core::model::DIRECTOR_TOKEN),
        director
    );
    enter_directors_pane(&mut ui, &w, &director, FIRST_LINE);

    ui.let_agents_age(brigade.formed_at);
    quit(&mut ui);
    println!("{}", stub.describe_unscripted());
    agy::refuse_model_api_hits(&stub);
}

/// The Workers' model typed in the picker is one agy does not know. Whether agy then
/// takes the Worker or not, the Brigade is written and the Director's conversation
/// opens from the list.
#[test]
fn agy_an_unknown_worker_model_leaves_the_directors_conversation_openable() {
    let Some(exe) = agy::find() else {
        return;
    };
    let stub = Stub::start().expect("start the stand-in model endpoint");
    let _trail = Trail(&stub);
    script(&stub, &[(FIRST_LINE, FIRST_REPLY)]);
    let w = world(&stub, &exe, true);
    let _panes = PanesTrail(&w.sandbox);

    let mut ui = Ui::start(&w.sandbox);
    ui.wait_for("the list", |screen| Place::List.shown(screen));
    let director = new_session(&mut ui, &w, None, FIRST_LINE, FIRST_REPLY);
    wait_for_binding(&mut ui, &w.sandbox, &director);

    let brigade = form_brigade(&mut ui, &w, &director, Some("helium"));
    let _members = agy::MembersTrail(&brigade);
    enter_directors_pane(&mut ui, &w, &director, FIRST_LINE);

    ui.let_agents_age(brigade.formed_at);
    quit(&mut ui);
    println!("{}", stub.describe_unscripted());
    agy::refuse_model_api_hits(&stub);
}

/// A folder agy has not trusted: the Brigade is refused and the Director's pane, which
/// `B` asked to reopen, is not touched.
#[test]
fn agy_a_brigade_refused_for_an_untrusted_folder_leaves_the_directors_pane_running() {
    let Some(exe) = agy::find() else {
        return;
    };
    let stub = Stub::start().expect("start the stand-in model endpoint");
    let _trail = Trail(&stub);
    script(&stub, &[(FIRST_LINE, FIRST_REPLY)]);
    let w = world(&stub, &exe, false);
    let _panes = PanesTrail(&w.sandbox);

    let mut ui = Ui::start(&w.sandbox);
    ui.wait_for("the list", |screen| Place::List.shown(screen));
    let director = new_session(&mut ui, &w, None, FIRST_LINE, FIRST_REPLY);
    wait_for_binding(&mut ui, &w.sandbox, &director);

    // The folder stops being trusted after agy started in it. banto reads the file
    // before it reopens the Director's pane.
    agy::set_trusted(&w.sandbox, &[]);
    let pressed = press_b(
        &mut ui,
        &w,
        &director,
        None,
        "the refusal for the untrusted folder",
        |screen| screen.contains("has not trusted this workspace"),
    );
    // Long enough for a hang-up that came late to have shown.
    ui.pump_for(Duration::from_secs(10));
    assert!(
        Brigade::find(&w.sandbox, &director, pressed.at).is_none(),
        "a Brigade was written in a folder agy has not trusted"
    );
    assert_pane_kept(&ui, &w, &director, pressed.log);

    quit(&mut ui);
    println!("{}", stub.describe_unscripted());
    agy::refuse_model_api_hits(&stub);
}

/// agy moved to a new conversation inside the pane banto opened (`/new`): the new row
/// is open in agy and banto has no pane under its id. Enter and `B` on it are refused,
/// naming the pane that may hold it, which comes forward; closing that pane frees the
/// row, and Enter then opens it.
#[test]
fn agy_a_conversation_a_pane_switched_to_is_refused_until_that_pane_is_closed() {
    let Some(exe) = agy::find() else {
        return;
    };
    let stub = Stub::start().expect("start the stand-in model endpoint");
    let _trail = Trail(&stub);
    script(
        &stub,
        &[(FIRST_LINE, FIRST_REPLY), (SECOND_LINE, SECOND_REPLY)],
    );
    let w = world(&stub, &exe, false);
    let _panes = PanesTrail(&w.sandbox);

    let mut ui = Ui::start(&w.sandbox);
    ui.wait_for("the list", |screen| Place::List.shown(screen));
    let first = new_session(&mut ui, &w, None, FIRST_LINE, FIRST_REPLY);
    wait_for_binding(&mut ui, &w.sandbox, &first);

    let before = agy_ids(&w.sandbox);
    in_pane(&mut ui, "/new", Duration::from_secs(6));
    in_pane(&mut ui, SECOND_LINE, Duration::from_secs(5));
    ui.wait_for_within(SLOW, "the second conversation's reply", |screen| {
        agy::refuse_approval(screen, "answering the second line");
        screen.contains(SECOND_REPLY)
    });
    let second = wait_for_new_row(&mut ui, &w.sandbox, &before);
    // The lock agy takes for the turn is read on a tick.
    ui.pump_for(Duration::from_secs(8));

    expect_refusal(
        &mut ui,
        &w,
        &second,
        Key::Enter,
        "Enter refused for the switched conversation",
    );
    expect_refusal(
        &mut ui,
        &w,
        &second,
        Key::Char('B'),
        "B refused for the switched conversation",
    );

    // The refusal gave the pane the keys: end it with the prefix and x.
    end_pane(&mut ui);

    select_row(&mut ui, &w.sandbox, &second);
    ui.tap(Key::Enter);
    ui.wait_for_within(
        SLOW,
        "the second conversation reopened in a pane",
        |screen| {
            agy::refuse_approval(screen, "the second conversation reopened");
            Place::Pane.shown(screen) && screen.contains(&format!("> {SECOND_LINE}"))
        },
    );

    quit(&mut ui);
    println!("{}", stub.describe_unscripted());
    agy::refuse_model_api_hits(&stub);
}

/// `/resume` of a conversation made in another folder, inside the pane banto opened:
/// that row is open in agy under no pane of its own, and Enter on it is refused.
#[test]
fn agy_a_conversation_resumed_in_a_pane_from_another_folder_is_refused() {
    let Some(exe) = agy::find() else {
        return;
    };
    let stub = Stub::start().expect("start the stand-in model endpoint");
    let _trail = Trail(&stub);
    script(
        &stub,
        &[
            (FIRST_LINE, FIRST_REPLY),
            (SECOND_LINE, SECOND_REPLY),
            (OTHER_LINE, OTHER_REPLY),
        ],
    );
    let w = world(&stub, &exe, false);
    let _panes = PanesTrail(&w.sandbox);
    let elsewhere = w.sandbox.root().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).expect("create the other folder");
    agy::set_trusted(&w.sandbox, &[&w.sandbox.work(), &elsewhere]);

    let mut ui = Ui::start(&w.sandbox);
    ui.wait_for("the list", |screen| Place::List.shown(screen));
    // The other conversation is made first, by an agy of the scenario's, which ends
    // before the pane's agy resumes it.
    let (mut made_in, other) = agy::open_conversation_in(
        &w.sandbox,
        &elsewhere,
        &w.agy,
        &stub,
        OTHER_LINE,
        OTHER_REPLY,
    );
    made_in.type_line("/exit");
    let deadline = Instant::now() + SLOW;
    while agy::activity_of(&w.sandbox, &other).is_some_and(|activity| agy::is_open(&activity)) {
        assert!(
            Instant::now() < deadline,
            "the other conversation is still open after /exit\n{}",
            ui.text()
        );
        ui.pump_for(Duration::from_millis(500));
    }
    drop(made_in);

    let first = new_session(&mut ui, &w, None, FIRST_LINE, FIRST_REPLY);
    wait_for_binding(&mut ui, &w.sandbox, &first);

    let short: String = other.0.chars().take(8).collect();
    in_pane(&mut ui, &format!("/resume {short}"), Duration::from_secs(8));
    ui.wait_for_within(
        SLOW,
        "the other conversation's history in the pane",
        |screen| {
            agy::refuse_approval(screen, "resuming the other conversation");
            screen.contains(OTHER_REPLY)
        },
    );
    // A line in it, so that agy takes the lock for the conversation it moved to.
    in_pane(&mut ui, SECOND_LINE, Duration::from_secs(8));
    expect_refusal(
        &mut ui,
        &w,
        &other,
        Key::Enter,
        "Enter refused for the conversation resumed from another folder",
    );

    quit(&mut ui);
    println!("{}", stub.describe_unscripted());
    agy::refuse_model_api_hits(&stub);
}
