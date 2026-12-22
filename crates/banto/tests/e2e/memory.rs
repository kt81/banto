//! What the shared-memory scenarios share: turning the setting on, reading the
//! memory files a turn left, and the stand-in model's script for a session that
//! saves a memory, finds it, reads it and forgets it.

use std::path::{Path, PathBuf};

use banto_core::memory::id::compute_revision;
use serde_json::json;

use crate::driver::{Key, Place, Ui};
use crate::env::Sandbox;
use crate::stub::{Api, Reply, Rule, Stub, When};

/// What a pane's status line says when it was opened without the memory
/// (`MemoryUnavailable::notice`), whatever the reason.
pub const NOTICE: &str = "without shared memory";

/// The title of banto's dialog for `n`.
const NEW_SESSION: &str = " New Session \u{2014} cwd ";

/// `[memory] enabled = true` in the world's config, the rest left as it is.
pub fn enable(sandbox: &Sandbox) {
    sandbox.configure(|table| {
        let mut memory = toml::Table::new();
        memory.insert("enabled".to_string(), toml::Value::Boolean(true));
        table.insert("memory".to_string(), toml::Value::Table(memory));
    });
}

/// Every memory file in the world's data directory, of any project.
pub fn files(sandbox: &Sandbox) -> Vec<PathBuf> {
    let projects = sandbox.data().join("memories").join("projects");
    let Ok(projects) = std::fs::read_dir(projects) else {
        return Vec::new();
    };
    projects
        .flatten()
        .flat_map(|project| std::fs::read_dir(project.path()).into_iter().flatten())
        .flatten()
        .map(|file| file.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "md"))
        .collect()
}

/// The one memory in the world: its id, its file and its revision, which a
/// scripted `memory_read` and `memory_forget` have to name.
pub fn only(sandbox: &Sandbox) -> (String, PathBuf, String) {
    let files = files(sandbox);
    let [file] = files.as_slice() else {
        panic!("{} memory files, not one", files.len());
    };
    let id = file
        .file_stem()
        .expect("a memory file has a name")
        .to_string_lossy()
        .into_owned();
    let bytes = std::fs::read(file).expect("read the memory file");
    (id, file.clone(), compute_revision(&bytes))
}

/// Fails when an agent's pane asks the operator about a tool: no scenario
/// answers one, and using the memory must not stop at one.
pub fn refuse_question(screen: &str) {
    for asks in [
        // Claude Code, Codex and agy, in that order. The second is what Claude
        // Code asks in auto mode of a tool that no rule allows, when the model's
        // server cannot check it, as the stand-in cannot.
        "Do you want to proceed?",
        "Auto mode can't check actions",
        "Allow the banto MCP server",
        "> 1. Yes",
    ] {
        assert!(
            !screen.contains(asks),
            "an agent asked before running a tool\n--- screen ---\n{screen}\n--- end of screen ---"
        );
    }
}

/// `n` on the list, and `cwd` typed into banto's dialog: asks for a new session
/// of the listed product there.
pub fn ask_new_session(ui: &mut Ui, cwd: &Path) {
    ui.press(
        Place::List,
        Key::Char('n'),
        "the new-session dialog",
        |screen| screen.contains(NEW_SESSION),
    );
    ui.type_line(&cwd.display().to_string());
}

/// [`ask_new_session`], then waits for the pane to have the keys.
pub fn open_new_session(ui: &mut Ui, cwd: &Path) {
    ask_new_session(ui, cwd);
    ui.wait_for("the new session's pane with the keys", |screen| {
        assert!(!screen.contains(NOTICE), "{screen}");
        Place::Pane.shown(screen) && !screen.contains(NEW_SESSION)
    });
}

/// The stand-in's rules, added while a scenario runs, each known afterwards by
/// the index the stub records for a request it answered.
pub struct Script<'a> {
    stub: &'a Stub,
    added: usize,
}

impl<'a> Script<'a> {
    pub fn new(stub: &'a Stub) -> Script<'a> {
        Script { stub, added: 0 }
    }

    /// Adds `rule` and returns its index.
    pub fn add(&mut self, rule: Rule) -> usize {
        self.stub.add_rule(rule);
        self.added += 1;
        self.added - 1
    }

    pub fn answered(&self, rule: usize) -> bool {
        self.stub.records().iter().any(|r| r.rule == Some(rule))
    }

    /// Waits until the agent has sent the request `rule` answers.
    pub fn wait(&self, ui: &mut Ui, rule: usize, what: &str) {
        ui.wait_for(what, |screen| {
            refuse_question(screen);
            self.answered(rule)
        });
    }
}

/// A round trip through the four tools that change or show a memory, typed into
/// the pane that has the keys: `memory_save` in one turn; `memory_search`,
/// `memory_read` and `memory_forget` in the next. Each step's request is the
/// agent handing back the result of the one before, so a tool that was refused,
/// or waits for an approval, ends the chain there.
pub fn round_trip(ui: &mut Ui, sandbox: &Sandbox, script: &mut Script<'_>, api: Api, tag: &str) {
    let save_prompt = format!("e2e save the fact {tag}");
    let recall_prompt = format!("e2e recall the fact {tag}");
    let keyword = format!("keyword-{tag}");
    let content = format!("e2e-fact-content-{tag}");
    let saved_reply = format!("e2e-saved-{tag}");
    let done_reply = format!("e2e-forgot-{tag}");
    let asked = || When::default().api(api);
    let result = || asked().fresh_tool_result(true);

    let save = script.add(
        Rule::new(
            asked()
                .fresh_contains(&save_prompt)
                .fresh_tool_result(false),
            Reply::mcp_tool(
                "banto",
                "memory_save",
                json!({
                    "title": format!("e2e fact {keyword}"),
                    "description": "A synthetic fact of a scenario.",
                    "content": content,
                }),
            ),
        )
        .once(),
    );
    let saved = script.add(
        Rule::new(
            result()
                .anywhere_contains(&save_prompt)
                .fresh_contains("updated_at"),
            Reply::text(&saved_reply),
        )
        .once(),
    );
    ui.type_line(&save_prompt);
    script.wait(ui, save, "the turn that saves, calling memory_save");
    script.wait(ui, saved, "the answer of memory_save back at the model");

    let (id, file, revision) = only(sandbox);
    let search = script.add(
        Rule::new(
            asked()
                .fresh_contains(&recall_prompt)
                .fresh_tool_result(false),
            Reply::mcp_tool("banto", "memory_search", json!({ "query": keyword })),
        )
        .once(),
    );
    let found = script.add(
        Rule::new(
            result().fresh_contains(&id),
            Reply::mcp_tool("banto", "memory_read", json!({ "ids": [id] })),
        )
        .once(),
    );
    let read = script.add(
        Rule::new(
            result().fresh_contains(&content),
            Reply::mcp_tool(
                "banto",
                "memory_forget",
                json!({ "id": id, "expected_revision": revision }),
            ),
        )
        .once(),
    );
    let forgot =
        script.add(Rule::new(result().fresh_contains("deleted"), Reply::text(&done_reply)).once());
    // The reply on the screen is the end of the turn: the next line typed into a
    // turn still running would be queued, not asked.
    ui.wait_for("the reply that ends the saving turn", |screen| {
        screen.contains(&saved_reply)
    });
    ui.type_line(&recall_prompt);
    script.wait(ui, search, "the turn that recalls, calling memory_search");
    script.wait(ui, found, "memory_search naming the saved memory");
    script.wait(ui, read, "memory_read holding what was saved");
    script.wait(ui, forgot, "memory_forget saying it deleted");
    ui.wait_for("the reply that ends the recalling turn", |screen| {
        screen.contains(&done_reply)
    });
    assert!(!file.exists(), "the forgotten memory's file is still there");
}
