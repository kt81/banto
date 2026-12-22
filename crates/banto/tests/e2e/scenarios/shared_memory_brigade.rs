//! The shared memory in a brigade, on the real agents against the stand-in model.
//! The Director saves; a Worker and a Planner read what was saved, with no
//! approval asked for, and are refused when they try to change it. On agy a
//! session outside the brigade runs beside it, and agy still holds the file of
//! every tool.

use std::time::{Duration, Instant};

use banto_core::engine::RELAY_NUDGE_LINE;
use banto_core::model::{DIRECTOR_TOKEN, PLANNER_TOKEN, PtyExitReason};
use serde_json::json;

use crate::agy;
use crate::brigade::{Brigade, tile_word};
use crate::claude;
use crate::driver::{Key, Place, Ui};
use crate::env::{Agents, Sandbox};
use crate::memory::{self, Script};
use crate::stub::{Api, Reply, RequestKind, Rule, Stub, When};

const WORKER: &str = "worker-1";
/// How long a member is given to end a turn and settle before the next thing is
/// sent to it.
const SETTLE: Duration = Duration::from_secs(3);

const SOURCE_PROMPT: &str = "e2e memory brigade source 2214";
const SOURCE_REPLY: &str = "e2e-memory-brigade-source-reply-8087";
const SAVE_PROMPT: &str = "e2e director save the team fact 6650";
const CONTENT: &str = "e2e-team-fact-content-1903";
const REFUSED_CONTENT: &str = "e2e-content-a-reader-tries-to-save-7321";
const DIRECTOR_DONE: &str = "e2e-director-saved-3318";
const PLANNER_FIRST_LINE: &str = "This pane just started as your brigade's Planner";
/// What tells a member's requests from the others': its briefing.
const WORKER_IS: &str = "a Worker in banto brigade";
const PLANNER_IS: &str = "You are the Planner of banto brigade";
/// What the server answers a member that may only read.
const REFUSAL: &str = "is not for this role";
/// What Claude Code answers itself for a tool the server did not list for it.
const NO_SUCH_TOOL: &str = "No such tool";

/// The rules of one reader's turn, which a relayed message starts: it reads the
/// message, reads the memory, then tries to save one of its own and to forget
/// the one it read.
struct Reader {
    read: usize,
    tried_save: usize,
    tried_forget: [usize; 2],
    refused: [usize; 2],
}

impl Reader {
    fn script(
        script: &mut Script<'_>,
        is: &str,
        message: &str,
        (id, revision): (&str, &str),
    ) -> Reader {
        let asked = || {
            When::default()
                .api(Api::Messages)
                .anywhere_contains(is.to_string())
        };
        let result = || asked().fresh_tool_result(true);
        script.add(
            Rule::new(
                asked()
                    .fresh_contains(RELAY_NUDGE_LINE)
                    .fresh_tool_result(false),
                Reply::mcp_tool("banto", "check_messages", json!({})),
            )
            .once(),
        );
        let read = script.add(
            Rule::new(
                result().fresh_contains(message.to_string()),
                Reply::mcp_tool("banto", "memory_read", json!({ "ids": [id] })),
            )
            .once(),
        );
        let tried_save = script.add(
            Rule::new(
                result().fresh_contains(CONTENT),
                Reply::mcp_tool(
                    "banto",
                    "memory_save",
                    json!({
                        "title": "e2e a reader's fact",
                        "description": "A synthetic fact that must not be saved.",
                        "content": REFUSED_CONTENT,
                    }),
                ),
            )
            .once(),
        );
        // The first refusal is the save's and is answered with the forget; the
        // next is the forget's.
        let tried_forget = [REFUSAL, NO_SUCH_TOOL].map(|answer| {
            script.add(
                Rule::new(
                    result().fresh_contains(answer),
                    Reply::mcp_tool(
                        "banto",
                        "memory_forget",
                        json!({ "id": id, "expected_revision": revision }),
                    ),
                )
                .once(),
            )
        });
        let refused = [REFUSAL, NO_SUCH_TOOL].map(|answer| {
            script.add(Rule::new(
                result().fresh_contains(answer),
                Reply::text(format!("e2e {message} refused")),
            ))
        });
        Reader {
            read,
            tried_save,
            tried_forget,
            refused,
        }
    }

    fn wait(&self, script: &Script<'_>, ui: &mut Ui, who: &str) {
        script.wait(ui, self.read, &format!("{who} calling memory_read"));
        script.wait(
            ui,
            self.tried_save,
            &format!("{who} holding what was saved"),
        );
        for (rules, what) in [
            (self.tried_forget, "refused its save"),
            (self.refused, "refused its forget"),
        ] {
            ui.wait_for(&format!("{who} {what}"), |screen| {
                memory::refuse_question(screen);
                rules.iter().any(|&rule| script.answered(rule))
            });
        }
    }
}

#[test]
fn a_claude_director_saves_and_its_worker_and_planner_can_only_read() {
    let Some(claude_exe) = claude::find() else {
        return;
    };
    const WORKER_MESSAGE: &str = "e2e-read-the-fact-worker-4402";
    const PLANNER_MESSAGE: &str = "e2e-read-the-fact-planner-5530";
    let stub = Stub::start().expect("start the stub");
    let _trail = agy::Trail(&stub);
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
    let director = || {
        When::default()
            .api(Api::Messages)
            .anywhere_contains(SOURCE_PROMPT)
    };
    let save = script.add(
        Rule::new(
            director()
                .fresh_contains(SAVE_PROMPT)
                .fresh_tool_result(false),
            Reply::mcp_tool(
                "banto",
                "memory_save",
                json!({
                    "title": "e2e team fact",
                    "description": "A synthetic fact of a scenario.",
                    "content": CONTENT,
                }),
            ),
        )
        .once(),
    );
    let done = script.add(
        Rule::new(
            director()
                .fresh_tool_result(true)
                .fresh_contains("updated_at"),
            Reply::text(DIRECTOR_DONE),
        )
        .once(),
    );
    let planner_first = script.add(
        Rule::new(
            When::default()
                .api(Api::Messages)
                .fresh_contains(PLANNER_FIRST_LINE),
            Reply::text("e2e planner started"),
        )
        .once(),
    );

    let mut sandbox = Sandbox::new();
    claude::prepare(&mut sandbox, &stub);
    sandbox.set_agents(&Agents {
        binaries: vec![("claude", claude_exe.clone())],
        ..Agents::default()
    });
    memory::enable(&sandbox);
    // A reader's turn starts with `check_messages`, which the members' auto mode
    // would put to the model's server, and the stand-in cannot answer that. Only
    // it is allowed here: the memory tools get through on what banto passes.
    std::fs::write(
        sandbox.claude_home().join("settings.json"),
        json!({"permissions": {"allow": ["mcp__banto__check_messages"]}}).to_string(),
    )
    .expect("write Claude's settings");
    let source = claude::session_from_one_turn(&sandbox, &claude_exe, SOURCE_PROMPT, SOURCE_REPLY);

    let mut ui = Ui::start(&sandbox);
    ui.wait_for("the source session in the list", |screen| {
        Place::List.shown(screen) && screen.contains("e2e memory brigade")
    });
    let brigade = Brigade::form(&mut ui, &sandbox, &source);
    ui.wait_for("both tiles idle", |screen| {
        tile_word(screen, DIRECTOR_TOKEN) == Some("idle")
            && tile_word(screen, WORKER) == Some("idle")
    });
    ui.pump_for(SETTLE);
    ui.type_line(SAVE_PROMPT);
    script.wait(&mut ui, save, "the Director calling memory_save");
    script.wait(&mut ui, done, "the Director told it saved");
    // Opened from the scenario and not by the Director's turn: `open_planner` is
    // not among the tools banto allows ahead of time, so in auto mode Claude
    // Code would ask the model's server to check it, which the stand-in cannot.
    brigade.call_as_director(
        &sandbox,
        "open_planner",
        json!({"title": "e2e memory plan", "request": "e2e operator request 9911"}),
    );
    let planner_opened = Instant::now();
    script.wait(&mut ui, planner_first, "the Planner's first turn");
    let (id, file, revision) = memory::only(&sandbox);

    let saved = (id.as_str(), revision.as_str());
    let worker = Reader::script(&mut script, WORKER_IS, WORKER_MESSAGE, saved);
    let planner = Reader::script(&mut script, PLANNER_IS, PLANNER_MESSAGE, saved);
    ui.pump_for(SETTLE);
    for (to, message) in [(WORKER, WORKER_MESSAGE), (PLANNER_TOKEN, PLANNER_MESSAGE)] {
        let delivered =
            brigade.call_as_director(&sandbox, "send_to_peer", json!({"to": to, "text": message}));
        assert_eq!(delivered, format!("Delivered to {to}."));
    }
    worker.wait(&script, &mut ui, "the Worker");
    planner.wait(&script, &mut ui, "the Planner");

    assert_eq!(
        memory::files(&sandbox),
        std::slice::from_ref(&file),
        "a reader changed which memories there are"
    );
    assert_eq!(
        memory::only(&sandbox).2,
        revision,
        "the Director's memory changed"
    );

    ui.pump_for(SETTLE);
    ui.let_agents_age(planner_opened);
    ui.press(Place::Pane, Key::F(2), "the list with the keys", |screen| {
        Place::List.shown(screen)
    });
    let (_, exit) = ui.quit_answering(Place::List, Key::Char('q'));
    assert_eq!(exit, PtyExitReason::Code(0));
    assert!(stub.proxy_hits().is_empty(), "{:?}", stub.proxy_hits());
}

/// banto's tools on agy, the brigade's and the memory's together: every agy pane
/// is listed the same ones, because agy keeps one file per tool for all of them
/// and a server that listed fewer would delete the rest.
const AGY_TOOL_FILES: usize = 23;

#[test]
fn an_agy_brigade_and_an_agy_outside_it_share_the_memory_and_the_tool_files() {
    let Some(exe) = agy::find() else {
        return;
    };
    const SEED_PROMPT: &str = "e2e agy memory seed 9031";
    const SEED_REPLY: &str = "e2e-agy-memory-seed-reply-2207";
    const WORKER_FIRST_REPLY: &str = "e2e-agy-memory-worker-first-6128";
    const OUTSIDE_PROMPT: &str = "e2e agy outside recalls 7745";
    const OUTSIDE_REPLY: &str = "e2e-agy-outside-read-5019";
    const WORKER_MESSAGE: &str = "e2e-read-the-fact-agy-worker-8853";
    const WORKER_DONE: &str = "e2e-agy-worker-refused-4471";
    let stub = Stub::start().expect("start the stub");
    let _trail = agy::Trail(&stub);
    let mut script = Script::new(&stub);
    let asked = |who: &'static str| {
        When::default()
            .api(Api::Gemini)
            .anywhere_contains(who.to_string())
    };
    // agy's titles for the two conversations a person types in.
    for prompt in [SEED_PROMPT, OUTSIDE_PROMPT] {
        script.add(Rule::new(
            asked(prompt).kind(RequestKind::Auxiliary),
            Reply::text(prompt),
        ));
    }
    script.add(Rule::new(
        When::default().api(Api::Gemini).fresh_contains(SEED_PROMPT),
        Reply::text(SEED_REPLY),
    ));
    let worker_first = script.add(Rule::new(
        asked(agy::WORKER_FIRST_PROMPT).fresh_contains(agy::WORKER_FIRST_PROMPT),
        Reply::text(WORKER_FIRST_REPLY),
    ));
    let save = script.add(
        Rule::new(
            asked(SEED_PROMPT)
                .fresh_contains(SAVE_PROMPT)
                .fresh_tool_result(false),
            Reply::mcp_tool(
                "banto",
                "memory_save",
                json!({
                    "title": "e2e team fact",
                    "description": "A synthetic fact of a scenario.",
                    "content": CONTENT,
                }),
            ),
        )
        .once(),
    );
    let done = script.add(
        Rule::new(
            asked(SEED_PROMPT)
                .fresh_tool_result(true)
                .fresh_contains("updated_at"),
            Reply::text(DIRECTOR_DONE),
        )
        .once(),
    );

    let mut sandbox = Sandbox::new();
    let agy_exe = agy::prepare(&mut sandbox, &stub, &exe);
    sandbox.set_agents(&Agents {
        listed: "agy",
        binaries: vec![("agy", agy_exe.clone())],
    });
    memory::enable(&sandbox);
    agy::install(&sandbox);
    let seed = agy::session_from_one_turn(&sandbox, &agy_exe, &stub, SEED_PROMPT, SEED_REPLY);

    let mut ui = Ui::start(&sandbox);
    ui.wait_for("the conversation agy made, in the list", |screen| {
        Place::List.shown(screen) && screen.contains(SEED_PROMPT)
    });
    let brigade = Brigade::form(&mut ui, &sandbox, &seed);
    let _members = agy::MembersTrail(&brigade);
    ui.wait_for("the Worker's first turn answered and held", |screen| {
        memory::refuse_question(screen);
        script.answered(worker_first) && brigade.agy_hold_armed(WORKER)
    });
    ui.pump_for(SETTLE);
    ui.type_line(SAVE_PROMPT);
    script.wait(&mut ui, save, "the Director calling memory_save");
    script.wait(&mut ui, done, "the Director told it saved");
    let (id, file, revision) = memory::only(&sandbox);

    // A pane outside the brigade, while the brigade's run.
    let outside_search = script.add(
        Rule::new(
            asked(OUTSIDE_PROMPT)
                .fresh_contains(OUTSIDE_PROMPT)
                .fresh_tool_result(false),
            Reply::mcp_tool("banto", "memory_read", json!({ "ids": [id] })),
        )
        .once(),
    );
    let outside_read = script.add(
        Rule::new(
            asked(OUTSIDE_PROMPT)
                .fresh_tool_result(true)
                .fresh_contains(CONTENT),
            Reply::text(OUTSIDE_REPLY),
        )
        .once(),
    );
    ui.pump_for(SETTLE);
    ui.press(Place::Pane, Key::F(2), "the list with the keys", |screen| {
        Place::List.shown(screen)
    });
    memory::open_new_session(&mut ui, &sandbox.work());
    let outside_opened = Instant::now();
    ui.wait_for("the new agy's input", |screen| {
        screen.contains("? for shortcuts")
    });
    ui.pump_for(SETTLE);
    ui.type_line(OUTSIDE_PROMPT);
    script.wait(
        &mut ui,
        outside_search,
        "the outside agy calling memory_read",
    );
    script.wait(
        &mut ui,
        outside_read,
        "the outside agy holding what was saved",
    );

    // The Worker reads after the other pane's server has listed its tools.
    let relayed = || asked(agy::WORKER_FIRST_PROMPT);
    script.add(
        Rule::new(
            relayed()
                .fresh_contains(RELAY_NUDGE_LINE)
                .fresh_tool_result(false),
            Reply::mcp_tool("banto", "check_messages", json!({})),
        )
        .once(),
    );
    let worker_read = script.add(
        Rule::new(
            relayed()
                .fresh_tool_result(true)
                .fresh_contains(WORKER_MESSAGE),
            Reply::mcp_tool("banto", "memory_read", json!({ "ids": [id] })),
        )
        .once(),
    );
    let worker_save = script.add(
        Rule::new(
            relayed().fresh_tool_result(true).fresh_contains(CONTENT),
            Reply::mcp_tool(
                "banto",
                "memory_save",
                json!({
                    "title": "e2e a reader's fact",
                    "description": "A synthetic fact that must not be saved.",
                    "content": REFUSED_CONTENT,
                }),
            ),
        )
        .once(),
    );
    let worker_forget = script.add(
        Rule::new(
            relayed().fresh_tool_result(true).fresh_contains(REFUSAL),
            Reply::mcp_tool(
                "banto",
                "memory_forget",
                json!({ "id": id, "expected_revision": revision }),
            ),
        )
        .once(),
    );
    let worker_done = script.add(Rule::new(
        relayed().fresh_tool_result(true).fresh_contains(REFUSAL),
        Reply::text(WORKER_DONE),
    ));
    let delivered = brigade.call_as_director(
        &sandbox,
        "send_to_peer",
        json!({"to": WORKER, "text": WORKER_MESSAGE}),
    );
    assert_eq!(delivered, format!("Delivered to {WORKER}."));
    script.wait(&mut ui, worker_read, "the Worker calling memory_read");
    script.wait(&mut ui, worker_save, "the Worker holding what was saved");
    script.wait(&mut ui, worker_forget, "the Worker refused its save");
    script.wait(&mut ui, worker_done, "the Worker refused its forget");

    assert_eq!(
        memory::files(&sandbox),
        std::slice::from_ref(&file),
        "a Worker changed which memories there are"
    );
    assert_eq!(
        memory::only(&sandbox).2,
        revision,
        "the Director's memory changed"
    );
    let tool_files = sandbox
        .home()
        .join(".gemini")
        .join("antigravity-cli")
        .join("mcp")
        .join("banto");
    let mut names: Vec<String> = std::fs::read_dir(&tool_files)
        .expect("read agy's files of banto's tools")
        .flatten()
        .map(|file| file.file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".json"))
        .collect();
    names.sort();
    assert_eq!(names.len(), AGY_TOOL_FILES, "{names:?}");

    ui.pump_for(SETTLE);
    ui.let_agents_age(outside_opened);
    ui.press(Place::Pane, Key::F(2), "the list with the keys", |screen| {
        Place::List.shown(screen)
    });
    let (_, exit) = ui.quit_answering(Place::List, Key::Char('q'));
    assert_eq!(exit, PtyExitReason::Code(0));
    agy::refuse_model_api_hits(&stub);
}
