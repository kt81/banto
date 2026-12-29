//! The session list's search (`/`): Enter opens the hit and ends the search, Esc
//! ends it on the hit, and so does the focus leaving the list, so that no key meant
//! for a pane lands in the query.
//!
//! The pane's program is a stand-in that says which session it was started for
//! and reads lines for ever, so that what is typed at it is echoed by the
//! terminal. It is compiled, not a script, to run on the three OSes.

use std::process::Command;

use crate::driver::{Key, LIMIT, Place, Ui};
use crate::env::{Agents, Sandbox};
use crate::seed;

const ALPHA_ID: &str = "e2e00000-0000-4000-8000-000000000071";
const BRAVO_ID: &str = "e2e00000-0000-4000-8000-000000000072";
const HERON_ID: &str = "e2e00000-0000-4000-8000-000000000073";
const ALPHA: &str = "alpha walrus 7101";
const BRAVO: &str = "bravo walrus 7102";
const HERON: &str = "coral heron 7103";
const SESSIONS: [(&str, &str); 3] = [(ALPHA_ID, ALPHA), (BRAVO_ID, BRAVO), (HERON_ID, HERON)];

/// The list's title when no search is open.
const PLAIN_TITLE: &str = "banto \u{b7} waiting";
const DOWN: &[u8] = b"\x1b[B";

const STANDIN: &str = r#"
use std::io::BufRead;

fn main() {
    let session = std::env::args().find(|arg| arg.starts_with("e2e0")).unwrap_or_default();
    println!("standin-ready {session}");
    for _ in std::io::stdin().lock().lines() {}
}
"#;

pub fn world() -> Sandbox {
    let sandbox = Sandbox::new();
    for (id, title) in SESSIONS {
        seed::claude_session(&sandbox, id, title);
    }
    let dir = sandbox.tmp().join("standin-agent");
    std::fs::create_dir_all(&dir).expect("create the stand-in's folder");
    let source = dir.join("standin.rs");
    std::fs::write(&source, STANDIN).expect("write the stand-in");
    let exe = dir.join(if cfg!(windows) {
        "claude.exe"
    } else {
        "claude"
    });
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let status = Command::new(&rustc)
        .args(["--edition", "2024", "-o"])
        .arg(&exe)
        .arg(&source)
        .status()
        .unwrap_or_else(|error| panic!("cannot run {rustc:?} to build the stand-in: {error}"));
    assert!(status.success(), "the stand-in did not build");
    sandbox.set_agents(&Agents {
        listed: "claude",
        binaries: vec![("claude", exe)],
    });
    sandbox
}

/// The rows inside the list's box, without the summary below it or a pane beside
/// it, both of which also name sessions.
fn list_rows(screen: &str) -> Vec<&str> {
    screen
        .lines()
        .skip(1)
        .take_while(|line| line.starts_with('\u{2502}'))
        .filter_map(|line| line.split('\u{2502}').nth(1))
        .collect()
}

fn list_title(screen: &str) -> &str {
    let first = screen.lines().next().unwrap_or_default();
    first.split('\u{2510}').next().unwrap_or_default()
}

fn lists(screen: &str, title: &str) -> bool {
    list_rows(screen).iter().any(|row| row.contains(title))
}

/// No query in the title, and every session back.
fn search_is_over(screen: &str) -> bool {
    list_title(screen).contains(PLAIN_TITLE)
        && SESSIONS.iter().all(|(_, title)| lists(screen, title))
}

fn selected(ui: &Ui, title: &str) -> bool {
    ui.reversed_runs().iter().any(|run| run.contains(title))
}

fn started(sandbox: &Sandbox) -> Ui {
    let mut ui = Ui::start(sandbox);
    ui.wait_for("the three sessions in the list", |screen| {
        Place::List.shown(screen) && search_is_over(screen)
    });
    ui
}

/// `/` and then `query`, a key at a time, each once the title shows the last.
fn search(ui: &mut Ui, query: &str) {
    ui.press(Place::List, Key::Char('/'), "an empty query", |screen| {
        list_title(screen).contains("/ ")
    });
    let mut typed = String::new();
    for c in query.chars() {
        typed.push(c);
        let title = format!("/ {typed}");
        ui.tap(Key::Char(c));
        ui.wait_for(&format!("the query {title:?}"), |screen| {
            list_title(screen).contains(&title)
        });
    }
}

/// `text` typed into the pane, each key once the last is echoed there: at the
/// start of a line inside the pane's frame, which begins where the list's ends.
fn types_into_pane(ui: &mut Ui, text: &str) {
    let mut typed = String::new();
    for c in text.chars() {
        typed.push(c);
        ui.tap(Key::Char(c));
        ui.wait_for(&format!("{typed:?} in the pane's input"), |screen| {
            screen.lines().any(|line| {
                line.split("\u{2502}\u{2502}")
                    .nth(1)
                    .is_some_and(|pane| pane.starts_with(&typed))
            })
        });
    }
}

/// The pane of the session the list starts on, then the list again.
fn with_a_pane_open(ui: &mut Ui) {
    ui.press(Place::List, Key::Enter, "a pane", |screen| {
        Place::Pane.shown(screen) && screen.contains("standin-ready e2e0")
    });
    ui.press_when(
        "the pane",
        |screen| Place::Pane.shown(screen),
        Key::F(2),
        "the list",
        |screen| Place::List.shown(screen),
    );
}

fn quit(mut ui: Ui) {
    ui.press_when(
        "the pane",
        |screen| Place::Pane.shown(screen),
        Key::F(2),
        "the list",
        |screen| Place::List.shown(screen),
    );
    ui.quit_answering(Place::List, Key::Char('q'));
}

#[test]
fn one_enter_opens_the_hit_and_ends_the_search() {
    let sandbox = world();
    let mut ui = started(&sandbox);

    search(&mut ui, "heron");
    ui.wait_for("the one hit alone", |screen| {
        lists(screen, HERON) && !lists(screen, ALPHA) && !lists(screen, BRAVO)
    });
    ui.tap(Key::Enter);
    let ready = format!("standin-ready {HERON_ID}");
    ui.wait_for(
        "the hit's pane with the keys and the search over",
        |screen| Place::Pane.shown(screen) && screen.contains(&ready) && search_is_over(screen),
    );
    types_into_pane(&mut ui, "qz1");

    quit(ui);
}

#[test]
fn going_back_to_the_pane_by_f2_ends_the_search() {
    let sandbox = world();
    let mut ui = started(&sandbox);
    with_a_pane_open(&mut ui);

    search(&mut ui, "walrus");
    ui.tap(Key::F(2));
    ui.wait_for("the pane with the keys and the search over", |screen| {
        Place::Pane.shown(screen) && search_is_over(screen)
    });
    types_into_pane(&mut ui, "qz2");

    quit(ui);
}

#[test]
fn clicking_the_pane_ends_the_search() {
    let sandbox = world();
    let mut ui = started(&sandbox);
    with_a_pane_open(&mut ui);

    search(&mut ui, "walrus");
    // A left press and release well inside the pane, in SGR mouse form.
    ui.send_bytes(b"\x1b[<0;100;10M\x1b[<0;100;10m");
    ui.wait_for("the pane with the keys and the search over", |screen| {
        Place::Pane.shown(screen) && search_is_over(screen)
    });
    types_into_pane(&mut ui, "qz3");

    quit(ui);
}

#[test]
fn esc_ends_the_search_on_the_hit_and_does_not_quit() {
    let sandbox = world();
    let mut ui = started(&sandbox);

    search(&mut ui, "walrus");
    ui.wait_for("the two hits alone", |screen| {
        lists(screen, ALPHA) && lists(screen, BRAVO) && !lists(screen, HERON)
    });
    // Which of the two the list puts second is not this scenario's business.
    let screen = ui.text();
    let rows = list_rows(&screen);
    let at = |title: &str| rows.iter().position(|row| row.contains(title));
    let (second, second_id) = if at(ALPHA) < at(BRAVO) {
        (BRAVO, BRAVO_ID)
    } else {
        (ALPHA, ALPHA_ID)
    };
    ui.send_bytes(DOWN);
    wait_selected(&mut ui, second, "the second hit selected, the box open");

    ui.tap(Key::Esc);
    ui.wait_for("the full list, banto still up", |screen| {
        Place::List.shown(screen) && search_is_over(screen) && !screen.contains("Esc again")
    });
    wait_selected(
        &mut ui,
        second,
        "the selection still on the hit after the search",
    );
    let ready = format!("standin-ready {second_id}");
    ui.press(Place::List, Key::Enter, "the hit's pane", |screen| {
        Place::Pane.shown(screen) && screen.contains(&ready)
    });

    quit(ui);
}

/// [`Ui::wait_for`] judges text, and the selection is a reversed row.
fn wait_selected(ui: &mut Ui, title: &str, what: &str) {
    let until = std::time::Instant::now() + LIMIT;
    while !selected(ui, title) {
        assert!(
            std::time::Instant::now() < until,
            "{what}: reversed {:?}\n{}",
            ui.reversed_runs(),
            ui.text()
        );
        ui.pump_for(std::time::Duration::from_millis(50));
    }
}
