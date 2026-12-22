//! The shared memory of a session outside any brigade, on each real agent
//! against the stand-in model: off unless the config says otherwise; on, a
//! memory is saved, found, read and forgotten with no approval asked for; and a
//! pane that cannot have it opens all the same and the status line says why.

use std::path::Path;
use std::time::Instant;

use banto_core::engine::MemoryUnavailable;
use banto_core::model::PtyExitReason;
use serde_json::json;

use crate::agy::{self, Trail};
use crate::claude;
use crate::codex;
use crate::driver::{Key, Place, Ui};
use crate::env::{Agents, Sandbox};
use crate::memory::{self, NOTICE, Script};
use crate::stub::{Api, Reply, RequestKind, Rule, Stub, When};

/// How long an agent's first screen is given to finish setting up its input
/// after it shows: characters typed before are lost.
const SETTLE: std::time::Duration = std::time::Duration::from_secs(3);

/// What each agent draws once its input box takes keys.
const AGY_INPUT: &str = "? for shortcuts";

fn claude_ready(ui: &mut Ui) {
    ui.wait_for("Claude's input box in the pane", |screen| {
        Place::Pane.shown(screen) && claude::input_box(screen)
    });
    ui.pump_for(SETTLE);
}

fn input_ready(ui: &mut Ui, mark: &str) {
    ui.wait_for("the agent's input in the pane", |screen| {
        Place::Pane.shown(screen) && screen.contains(mark)
    });
    ui.pump_for(SETTLE);
}

fn quit(ui: &mut Ui, opened: Instant) {
    ui.let_agents_age(opened);
    ui.press(Place::Pane, Key::F(2), "the list with the keys", |screen| {
        Place::List.shown(screen)
    });
    let (_, exit) = ui.quit_answering(Place::List, Key::Char('q'));
    assert_eq!(exit, PtyExitReason::Code(0));
}

/// Nothing of the memory is on disk: no memory, no project registered for one,
/// no server config written for a pane.
fn assert_nothing_written(sandbox: &Sandbox) {
    for written in [
        sandbox.data().join("memories"),
        sandbox.data().join("mcp").join("standalone"),
    ] {
        assert!(!written.exists(), "{} exists", written.display());
    }
}

/// The marker for a request that names a tool of banto's server anywhere. Not
/// read off the offered tools: Claude Code lists a memory tool by name in the
/// conversation and leaves its schema out until it is looked for.
const BANTO_TOOL: &str = "a tool of banto's";

fn watch_banto_tools(stub: &Stub) {
    stub.watch_marker(BANTO_TOOL, "mcp__banto__");
}

/// Fails when the request `rule` answered names a tool of banto's.
fn assert_no_banto_tool(stub: &Stub, rule: usize) {
    let records = stub.records();
    let turn = records
        .iter()
        .find(|r| r.rule == Some(rule))
        .expect("the turn reached the stub");
    assert!(
        !turn.any_markers.iter().any(|marker| marker == BANTO_TOOL),
        "the request names a tool of banto's"
    );
}

fn claude_world(stub: &Stub, claude_exe: &Path) -> Sandbox {
    let mut sandbox = Sandbox::new();
    claude::prepare(&mut sandbox, stub);
    sandbox.set_agents(&Agents {
        binaries: vec![("claude", claude_exe.to_path_buf())],
        ..Agents::default()
    });
    sandbox
}

#[test]
fn a_config_that_says_nothing_of_the_memory_opens_a_claude_with_none() {
    let Some(claude_exe) = claude::find() else {
        return;
    };
    const PROMPT: &str = "e2e memory off prompt 6041";
    const REPLY: &str = "e2e-memory-off-reply-2290";
    let stub = Stub::start().expect("start the stub");
    watch_banto_tools(&stub);
    let _trail = Trail(&stub);
    let mut script = Script::new(&stub);
    let turn = script.add(Rule::new(
        When::default().api(Api::Messages).fresh_contains(PROMPT),
        Reply::text(REPLY),
    ));
    let sandbox = claude_world(&stub, &claude_exe);

    let mut ui = Ui::start(&sandbox);
    let opened = Instant::now();
    memory::open_new_session(&mut ui, &sandbox.work());
    // The notice would come with the pane's opening, so it is looked for while
    // the pane settles and not only once.
    ui.wait_for("Claude's input in the pane", |screen| {
        assert!(!screen.contains(NOTICE), "{screen}");
        Place::Pane.shown(screen) && claude::input_box(screen)
    });
    ui.pump_for(SETTLE);
    ui.type_line(PROMPT);
    ui.wait_for("the reply in the pane", |screen| {
        assert!(!screen.contains(NOTICE), "{screen}");
        screen.contains(REPLY)
    });
    assert_no_banto_tool(&stub, turn);
    assert_nothing_written(&sandbox);

    quit(&mut ui, opened);
    assert!(stub.proxy_hits().is_empty(), "{:?}", stub.proxy_hits());
}

/// The arguments of the Claude process running in `cwd` that resumed `id`. Only
/// a process whose working directory is in the world is read: this machine runs
/// other Claudes, whose command lines are not a scenario's business.
#[cfg(target_os = "linux")]
fn resumed_claude_args(cwd: &Path, id: &str) -> Vec<Vec<String>> {
    let cwd = crate::env::full_path(cwd);
    std::fs::read_dir("/proc")
        .expect("read /proc")
        .flatten()
        .filter(|process| std::fs::read_link(process.path().join("cwd")).is_ok_and(|at| at == cwd))
        .filter_map(|process| std::fs::read(process.path().join("cmdline")).ok())
        .map(|line| {
            line.split(|byte| *byte == 0)
                .map(|arg| String::from_utf8_lossy(arg).into_owned())
                .collect::<Vec<_>>()
        })
        .filter(|args| args.windows(2).any(|pair| pair == ["--resume", id]))
        .collect()
}

#[test]
fn a_resumed_claude_outside_a_brigade_saves_finds_reads_and_forgets_a_memory() {
    let Some(claude_exe) = claude::find() else {
        return;
    };
    const SOURCE_PROMPT: &str = "e2e memory source prompt 4471";
    const SOURCE_REPLY: &str = "e2e-memory-source-reply-9032";
    let stub = Stub::start().expect("start the stub");
    watch_banto_tools(&stub);
    let _trail = Trail(&stub);
    let mut script = Script::new(&stub);
    script.add(
        Rule::new(
            When::default()
                .api(Api::Messages)
                .fresh_contains(SOURCE_PROMPT),
            Reply::text(SOURCE_REPLY),
        )
        .once(),
    );
    let sandbox = claude_world(&stub, &claude_exe);
    memory::enable(&sandbox);
    let source = claude::session_from_one_turn(&sandbox, &claude_exe, SOURCE_PROMPT, SOURCE_REPLY);

    let mut ui = Ui::start(&sandbox);
    ui.wait_for("the source session in the list", |screen| {
        Place::List.shown(screen) && screen.contains("e2e memory source")
    });
    let opened = Instant::now();
    ui.press(Place::List, Key::Enter, "the resumed pane", |screen| {
        assert!(!screen.contains(NOTICE), "{screen}");
        Place::Pane.shown(screen)
    });
    claude_ready(&mut ui);
    memory::round_trip(&mut ui, &sandbox, &mut script, Api::Messages, "claude-5193");
    assert!(
        stub.records()
            .iter()
            .any(|r| r.any_markers.iter().any(|marker| marker == BANTO_TOOL)),
        "no request named a tool of banto's, so the two panes without one prove nothing"
    );

    #[cfg(target_os = "linux")]
    {
        let processes = resumed_claude_args(&sandbox.work(), &source.0);
        let [args] = processes.as_slice() else {
            panic!("{} resumed Claudes in the world, not one", processes.len());
        };
        assert!(args.iter().any(|arg| arg == "--mcp-config"));
        assert!(args.iter().any(|arg| arg == "--allowedTools"));
        // Outside a brigade the session keeps the system prompt it was made with.
        assert!(!args.iter().any(|arg| arg == "--system-prompt-snapshot"));
    }
    #[cfg(not(target_os = "linux"))]
    let _ = source;

    quit(&mut ui, opened);
    assert!(stub.proxy_hits().is_empty(), "{:?}", stub.proxy_hits());
}

#[test]
fn a_new_codex_outside_a_brigade_saves_finds_reads_and_forgets_a_memory() {
    let Some(codex) = codex::find() else {
        return;
    };
    let stub = Stub::start().expect("start the stub");
    let _trail = Trail(&stub);
    let mut script = Script::new(&stub);
    let mut sandbox = Sandbox::new();
    codex::prepare(&mut sandbox, &stub);
    sandbox.set_agents(&Agents {
        listed: "codex",
        binaries: vec![("codex", codex.clone())],
    });
    memory::enable(&sandbox);

    let mut ui = Ui::start(&sandbox);
    let opened = Instant::now();
    memory::open_new_session(&mut ui, &sandbox.work());
    input_ready(&mut ui, codex::MODEL);
    memory::round_trip(&mut ui, &sandbox, &mut script, Api::Responses, "codex-7720");

    quit(&mut ui, opened);
    let unknown = codex::unknown_hosts(&stub);
    assert!(
        unknown.is_empty(),
        "a destination Codex did not use before: {unknown:?}"
    );
}

#[test]
fn a_new_agy_outside_a_brigade_saves_finds_reads_and_forgets_a_memory() {
    let Some(exe) = agy::find() else {
        return;
    };
    let stub = Stub::start().expect("start the stub");
    let _trail = Trail(&stub);
    let mut script = Script::new(&stub);
    let mut sandbox = Sandbox::new();
    let agy_exe = agy::prepare(&mut sandbox, &stub, &exe);
    sandbox.set_agents(&Agents {
        listed: "agy",
        binaries: vec![("agy", agy_exe)],
    });
    memory::enable(&sandbox);
    agy::install(&sandbox);

    let mut ui = Ui::start(&sandbox);
    let opened = Instant::now();
    memory::open_new_session(&mut ui, &sandbox.work());
    input_ready(&mut ui, AGY_INPUT);
    memory::round_trip(&mut ui, &sandbox, &mut script, Api::Gemini, "agy-3086");

    quit(&mut ui, opened);
    agy::refuse_model_api_hits(&stub);
}

/// The home directory, with no `.git`, never has a memory. It is the case a
/// person meets by starting an agent where the terminal opened.
// The home banto excludes is the one Windows records for the account
// (`dirs::home_dir`), which no environment variable moves, so a world's home is
// an ordinary directory to it, and the operator's real home is not to be worked
// in. What is left untested there is the pane itself: its notice, its missing
// tools and that nothing is registered. That the real home is excluded is
// tested in `crates/banto-io/tests/memory.rs`.
#[test]
#[cfg_attr(
    windows,
    ignore = "a world cannot move the home directory Windows gives banto"
)]
fn a_claude_in_the_home_directory_opens_without_the_memory_and_says_why() {
    let Some(claude_exe) = claude::find() else {
        return;
    };
    const PROMPT: &str = "e2e memory home prompt 1187";
    const REPLY: &str = "e2e-memory-home-reply-6604";
    let stub = Stub::start().expect("start the stub");
    watch_banto_tools(&stub);
    let _trail = Trail(&stub);
    let mut script = Script::new(&stub);
    let turn = script.add(Rule::new(
        When::default().api(Api::Messages).fresh_contains(PROMPT),
        Reply::text(REPLY),
    ));
    let sandbox = claude_world(&stub, &claude_exe);
    memory::enable(&sandbox);
    // Trusted as the work folder is (`claude::prepare`), so that the pane stops
    // at no dialog.
    let config = sandbox.claude_home().join(".claude.json");
    let mut claude_json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&config).expect("read .claude.json"))
            .expect("parse .claude.json");
    let home = sandbox.home().to_string_lossy().replace('\\', "/");
    claude_json["projects"][home] = json!({ "hasTrustDialogAccepted": true });
    std::fs::write(&config, claude_json.to_string()).expect("write .claude.json");

    let mut ui = Ui::start(&sandbox);
    let opened = Instant::now();
    let notice = MemoryUnavailable::DirectoryExcluded.notice();
    memory::ask_new_session(&mut ui, &sandbox.home());
    // The notice takes the status line, where the pane's key hints otherwise are.
    ui.wait_for("why the new pane has no memory", |screen| {
        screen.contains(notice)
    });
    claude_ready(&mut ui);
    ui.type_line(PROMPT);
    ui.wait_for("the reply in the pane", |screen| screen.contains(REPLY));
    assert_no_banto_tool(&stub, turn);
    assert_nothing_written(&sandbox);

    quit(&mut ui, opened);
    assert!(stub.proxy_hits().is_empty(), "{:?}", stub.proxy_hits());
}

#[test]
fn an_agy_with_no_install_opens_without_the_memory_and_says_why() {
    let Some(exe) = agy::find() else {
        return;
    };
    const SEED_PROMPT: &str = "e2e agy bare 8830";
    const SEED_REPLY: &str = "e2e-agy-bare-reply-1542";
    let stub = Stub::start().expect("start the stub");
    let _trail = Trail(&stub);
    let mut script = Script::new(&stub);
    // agy's title for the conversation, which the list shows.
    script.add(Rule::new(
        When::default()
            .api(Api::Gemini)
            .kind(RequestKind::Auxiliary)
            .anywhere_contains(SEED_PROMPT),
        Reply::text(SEED_PROMPT),
    ));
    script.add(Rule::new(
        When::default().api(Api::Gemini).fresh_contains(SEED_PROMPT),
        Reply::text(SEED_REPLY),
    ));
    let mut sandbox = Sandbox::new();
    let agy_exe = agy::prepare(&mut sandbox, &stub, &exe);
    sandbox.set_agents(&Agents {
        listed: "agy",
        binaries: vec![("agy", agy_exe.clone())],
    });
    memory::enable(&sandbox);
    agy::session_from_one_turn(&sandbox, &agy_exe, &stub, SEED_PROMPT, SEED_REPLY);

    let mut ui = Ui::start(&sandbox);
    ui.wait_for("the conversation agy made, in the list", |screen| {
        Place::List.shown(screen) && screen.contains(SEED_PROMPT)
    });
    let opened = Instant::now();
    let notice = MemoryUnavailable::AgyNotInstalled.notice();
    // The notice takes the status line, where the pane's key hints otherwise are.
    ui.press(Place::List, Key::Enter, "why it has no memory", |screen| {
        screen.contains(notice)
    });
    ui.wait_for("the resumed pane with the keys", |screen| {
        Place::Pane.shown(screen) && screen.contains(SEED_REPLY)
    });
    assert_nothing_written(&sandbox);

    quit(&mut ui, opened);
    agy::refuse_model_api_hits(&stub);
}
