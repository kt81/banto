//! `banto setup`, answered at its prompts in a PTY. It starts no agent and no
//! `crit`, so empty files on `PATH` stand in for them: all it asks of a program
//! is that it is there.
//!
//! banto throws away what was typed before a question, so each answer goes only
//! once its question is the last thing on the screen.

use banto_core::model::PtyExitReason;

#[cfg(windows)]
use crate::driver::heed_ctrl_c;
use crate::driver::{Key, Place, Ui};
use crate::env::{AGY_FOLLOWS_HOME, Agents, Sandbox};

const PROGRAMS: [&str; 4] = ["claude", "codex", "agy", "crit"];
const MODEL: &str = "e2e-worker-model-7301";
const REPOSITORY: &str = "https://example.invalid/e2e/memory-7302.git";

/// A config file written by hand: comments, spacing, and keys `setup` never asks
/// about.
const BY_HAND: &str = r#"# my banto config, e2e 7303
agents = "claude,codex"   # two of them
default_agent = "claude"

[brigade]
workers = 2   # not asked about
worker_agent = "inherit"   # e2e trailing 7304
relay = "manual"

[activity]
today_hours = 12

[memory]
enabled = false
"#;

/// A world whose `PATH` starts with a stand-in for each agent and for `crit`, so
/// that what is found, and so the numbers of the choices, are the same on a
/// machine that has the real ones.
fn with_stand_ins() -> Sandbox {
    let mut sandbox = Sandbox::new();
    let dir = sandbox.root().join("stand-ins");
    std::fs::create_dir_all(&dir).expect("create the stand-ins' folder");
    let extension = if cfg!(windows) { ".exe" } else { "" };
    for program in PROGRAMS {
        std::fs::write(dir.join(format!("{program}{extension}")), "").expect("write a stand-in");
    }
    sandbox.put_on_path(dir);
    sandbox
}

/// A world with a hand-written config file.
pub fn world() -> Sandbox {
    let sandbox = with_stand_ins();
    std::fs::write(sandbox.config(), BY_HAND).expect("write the config file");
    sandbox
}

#[test]
fn setup_writes_a_new_file_and_the_new_session_screen_opens_on_its_agent() {
    let sandbox = with_stand_ins();
    std::fs::remove_file(sandbox.config()).expect("remove the world's config file");

    let mut ui = Ui::start_command(&sandbox, &["setup"]);
    ui.wait_for("the first question", |screen| {
        asked(screen, "Which agent do you use most?", "Choice [claude]:")
    });
    let shown = unwrapped(&ui.text());
    assert!(
        shown.contains(&unwrapped("config.toml (new) Agents:")),
        "{}",
        ui.text()
    );
    for program in &PROGRAMS[..3] {
        let path = sandbox.root().join("stand-ins").join(program);
        assert!(
            shown.contains(&unwrapped(&path.display().to_string())),
            "{}",
            ui.text()
        );
    }

    // By its number, which is what the stand-ins hold still.
    answer(
        &mut ui,
        "2",
        "Which agent should a Worker be?",
        "[inherit]:",
    );
    answer(
        &mut ui,
        "",
        "Customize the Worker, Goinkyo and Planner?",
        "[y/N]",
    );
    answer(
        &mut ui,
        "y",
        "Worker model (Codex, used when the Director is Codex).",
        "]:",
    );
    answer(&mut ui, MODEL, "Worker effort (Codex", "]:");
    answer(&mut ui, "", "Which agent should the Goinkyo", "[inherit]:");
    answer(&mut ui, "", "Goinkyo model (Codex", "]:");
    answer(&mut ui, "", "Goinkyo effort (Codex", "]:");
    answer(&mut ui, "", "consult the Goinkyo", "[design]:");
    answer(&mut ui, "", "Which agent should the Planner", "[inherit]:");
    answer(&mut ui, "", "Planner model (Codex", "]:");
    answer(&mut ui, "", "Planner effort (Codex", "]:");
    answer(&mut ui, "", "open a Planner on its own?", "[auto]:");
    answer(&mut ui, "", "Use shared memory?", "[y/N]");
    answer(
        &mut ui,
        "y",
        "Sync repository (optional).",
        "Git URL [none]:",
    );
    answer(&mut ui, REPOSITORY, "Review plans with crit?", "[y/N]");
    answer(&mut ui, "y", "Write it?", "[Y/n]");
    assert!(!sandbox.config().exists(), "written before the answer");
    send_line(&mut ui, "");
    let exit = ui.wait_to_exit("what is left to do by hand", |screen| {
        unwrapped(screen).contains(&unwrapped("To move older memories in"))
    });
    assert_eq!(exit, PtyExitReason::Code(0));

    let written = std::fs::read_to_string(sandbox.config()).expect("the file setup wrote");
    assert_eq!(written, expected_new_file());

    // The written file is what banto starts on. Where no variable moves agy's
    // home, listing agy would read the operator's own (`env::AGY_FOLLOWS_HOME`).
    if !AGY_FOLLOWS_HOME {
        sandbox.set_agents(&Agents {
            listed: "claude,codex",
            binaries: Vec::new(),
        });
    }
    let mut ui = Ui::start(&sandbox);
    ui.press(
        Place::List,
        Key::Char('n'),
        "the new-session screen on Codex",
        |screen| screen.contains("New Session \u{2014} cwd \u{2014} Codex "),
    );
    ui.press_when(
        "the new-session screen",
        |screen| screen.contains("New Session"),
        Key::Esc,
        "the list again",
        |screen| !screen.contains("New Session"),
    );
    let exit = ui.press_to_exit(Place::List, Key::Char('q'));
    assert_eq!(exit, PtyExitReason::Code(0));
}

fn expected_new_file() -> String {
    format!(
        r#"# Written by `banto setup`.
# Every key is optional. All of them are described at
# https://github.com/kt81/banto/blob/main/docs/configuration.md

default_agent = "codex"

[brigade]
worker_agent = "inherit"
goinkyo_agent = "inherit"
goinkyo_consult = "design"
planner_agent = "inherit"
planner = "auto"
plan_reviewer = "crit"

[brigade.codex]
worker_model = "{MODEL}"

[memory]
enabled = true
sync_repository = "{REPOSITORY}"
"#
    )
}

#[test]
fn setup_leaves_a_file_alone_on_enter_and_rewrites_only_the_line_answered() {
    let sandbox = world();
    let config = sandbox.config();

    // Enter at every question: five of them, and no more.
    let mut ui = Ui::start_command(&sandbox, &["setup"]);
    ui.wait_for("the first question", |screen| {
        asked(screen, "Which agent do you use most?", "Choice [claude]:")
    });
    answer(&mut ui, "", "Which agent should a Worker be?", "[inherit]:");
    answer(&mut ui, "", "Customize the Worker", "[y/N]");
    answer(&mut ui, "", "Use shared memory?", "[y/N]");
    answer(&mut ui, "", "Review plans with crit?", "[y/N]");
    send_line(&mut ui, "");
    let exit = ui.wait_to_exit("that nothing changes", |screen| {
        screen.contains("Nothing to change.")
    });
    assert_eq!(exit, PtyExitReason::Code(0));
    let read = || std::fs::read_to_string(&config).expect("read the config file");
    assert_eq!(read(), BY_HAND);

    // One answer changes.
    let mut ui = Ui::start_command(&sandbox, &["setup"]);
    ui.wait_for("the first question", |screen| {
        asked(screen, "Which agent do you use most?", "Choice [claude]:")
    });
    answer(&mut ui, "", "Which agent should a Worker be?", "[inherit]:");
    answer(&mut ui, "codex", "Customize the Worker", "[y/N]");
    answer(&mut ui, "", "Use shared memory?", "[y/N]");
    answer(&mut ui, "", "Review plans with crit?", "[y/N]");
    answer(&mut ui, "", "Write it?", "[Y/n]");
    let shown = ui.text();
    assert!(
        shown.contains("[brigade] worker_agent: \"inherit\" -> \"codex\""),
        "{shown}"
    );
    assert_eq!(shown.matches(" -> ").count(), 1, "{shown}");
    send_line(&mut ui, "y");
    let exit = ui.wait_to_exit("that the file was written", |screen| {
        unwrapped(screen).contains(&unwrapped("Restart banto to use it."))
    });
    assert_eq!(exit, PtyExitReason::Code(0));
    let changed = BY_HAND.replace("worker_agent = \"inherit\"", "worker_agent = \"codex\"");
    assert_ne!(changed, BY_HAND);
    assert_eq!(read(), changed);
}

const FIRST: (&str, &str) = ("Which agent do you use most?", "Choice [claude]:");

/// A full-width character, one Backspace, then the answer: the answer is the
/// answer, and on screen it stands where the character did.
fn retype_after_full_width(ui: &mut Ui) {
    ui.wait_for("the first question", |screen| {
        asked(screen, FIRST.0, FIRST.1)
    });
    ui.tap(Key::Char('\u{3042}'));
    ui.wait_for("the full-width character", |screen| {
        screen.contains('\u{3042}')
    });
    ui.tap(Key::Backspace);
    for c in "codex".chars() {
        ui.tap(Key::Char(c));
    }
    ui.wait_for("the answer directly after the prompt", |screen| {
        screen.trim_end().ends_with("Choice [claude]: codex")
    });
    ui.tap(Key::Enter);
    ui.wait_for("the question after it", |screen| {
        asked(screen, "Which agent should a Worker be?", "[inherit]:")
    });
}

/// banto's `setup` run by a shell script, which is to reach it as `"$0" "$@"`.
#[cfg(unix)]
fn start_in_shell(sandbox: &Sandbox, script: &str) -> Ui {
    let mut argv = vec![
        "/bin/sh".to_string(),
        "-c".to_string(),
        script.to_string(),
        env!("CARGO_BIN_EXE_banto").to_string(),
    ];
    argv.extend(sandbox.banto_args());
    argv.push("setup".to_string());
    let env = sandbox.child_env();
    Ui::start_with(&argv, &sandbox.work(), &env.set, &env.remove_refs())
}

#[test]
fn one_backspace_takes_a_full_width_character_back() {
    let sandbox = world();
    let mut ui = Ui::start_command(&sandbox, &["setup"]);
    retype_after_full_width(&mut ui);
}

/// The same where the terminal is not told its input is UTF-8, and then a byte
/// that is no UTF-8 at all.
#[cfg(unix)]
#[test]
fn one_backspace_takes_a_full_width_character_back_without_iutf8() {
    let sandbox = world();
    let mut ui = start_in_shell(&sandbox, "stty -iutf8 && exec \"$0\" \"$@\"");
    retype_after_full_width(&mut ui);
    ui.send_bytes(b"\xff");
    answer(&mut ui, "", "Customize the Worker", "[y/N]");
}

#[test]
fn a_line_sent_with_the_answer_does_not_answer_the_next_question() {
    let sandbox = world();
    let mut ui = Ui::start_command(&sandbox, &["setup"]);
    ui.wait_for("the first question", |screen| {
        asked(screen, FIRST.0, FIRST.1)
    });
    ui.send_bytes(b"codex\rcodex\r");
    ui.wait_for("the second question", |screen| {
        screen.contains("Which agent should a Worker be?")
    });
    ui.pump_for(std::time::Duration::from_millis(500));
    let shown = ui.text();
    assert!(
        asked(&shown, "Which agent should a Worker be?", "[inherit]:"),
        "{shown}"
    );
}

/// Under Unix banto reads Ctrl+C as a key, ends by itself and leaves the terminal as it
/// was; on Windows the console ends the program.
#[test]
fn ctrl_c_at_a_question_writes_nothing() {
    let sandbox = with_stand_ins();
    std::fs::remove_file(sandbox.config()).expect("remove the world's config file");
    #[cfg(unix)]
    let mut ui = start_in_shell(&sandbox, "\"$0\" \"$@\"; echo \"status=$?\"; stty -a");
    #[cfg(windows)]
    heed_ctrl_c();
    #[cfg(not(unix))]
    let mut ui = Ui::start_command(&sandbox, &["setup"]);
    ui.wait_for("the first question", |screen| {
        asked(screen, FIRST.0, FIRST.1)
    });
    ui.tap(Key::Ctrl('c'));
    #[cfg(unix)]
    {
        let exit = ui.wait_to_exit("that it was cancelled", |screen| {
            screen.contains("Cancelled. Nothing was written.")
        });
        let shown = ui.text();
        assert_eq!(exit, PtyExitReason::Code(0), "{shown}");
        assert!(shown.contains("status=3"), "{shown}");
        for mode in ["icanon", "echo"] {
            assert!(shown.split_whitespace().any(|word| word == mode), "{shown}");
        }
    }
    #[cfg(not(unix))]
    {
        let exit = ui.wait_to_exit("an exit", |_| true);
        assert_ne!(exit, PtyExitReason::Code(0), "{}", ui.text());
    }
    assert!(!sandbox.config().exists());
}

#[cfg(windows)]
#[test]
fn ctrl_z_at_a_question_cancels() {
    let sandbox = with_stand_ins();
    std::fs::remove_file(sandbox.config()).expect("remove the world's config file");
    let mut ui = Ui::start_command(&sandbox, &["setup"]);
    ui.wait_for("the first question", |screen| {
        asked(screen, FIRST.0, FIRST.1)
    });
    ui.send_bytes(b"\x1a");
    let exit = ui.wait_to_exit("that it was cancelled", |screen| {
        screen.contains("Cancelled. Nothing was written.")
    });
    assert_eq!(exit, PtyExitReason::Code(3), "{}", ui.text());
    assert!(!sandbox.config().exists());
}

/// Whether the last thing on the screen is the question holding `intro`, waiting
/// at `prompt`. A question is set off by a blank line, and the answered ones stay
/// above it.
fn asked(screen: &str, intro: &str, prompt: &str) -> bool {
    let lines: Vec<&str> = screen.lines().map(str::trim_end).collect();
    let screen = lines.join("\n");
    let screen = screen.trim_end();
    let question = screen.rsplit("\n\n").next().unwrap_or_default();
    question.contains(intro) && screen.ends_with(prompt)
}

/// `text` without its line breaks and spaces. A line that holds a path wraps at
/// the pane's width, at a place that depends on how long this machine's
/// temporary directory is.
fn unwrapped(text: &str) -> String {
    text.split_whitespace().collect()
}

fn send_line(ui: &mut Ui, line: &str) {
    for c in line.chars() {
        ui.tap(Key::Char(c));
    }
    ui.tap(Key::Enter);
}

/// Types `line` at the question on screen and waits for the one `intro` and
/// `prompt` name.
fn answer(ui: &mut Ui, line: &str, intro: &str, prompt: &str) {
    send_line(ui, line);
    ui.wait_for(&format!("the question \"{intro}\" at {prompt}"), |screen| {
        asked(screen, intro, prompt)
    });
}
