//! What a scenario's banto finds when it starts: synthetic sessions in the
//! sandbox's agent homes and rows in its database, written through banto's own
//! store (`banto_io::store::Store`) so that they are rows banto itself could
//! have written. Everything here is made up; nothing is copied from a real
//! session.

use banto_core::model::{AgentKind, BrigadeId, DIRECTOR_TOKEN, PLANNER_TOKEN, SessionId};
use banto_core::progress::{Progress, ProgressTask, TaskState};
use banto_io::store::{OpenedPlanner, PlanWritten, Store};

use crate::env::Sandbox;

/// A Claude Code session, as the one line that names it: the reader takes a
/// session's title from its `custom-title` record.
pub fn claude_session(sandbox: &Sandbox, id: &str, title: &str) -> SessionId {
    let project = sandbox.claude_home().join("projects").join("e2e-work");
    std::fs::create_dir_all(&project).expect("create the session's project folder");
    let record = serde_json::json!({ "type": "custom-title", "customTitle": title });
    std::fs::write(project.join(format!("{id}.jsonl")), format!("{record}\n"))
        .expect("write the synthetic session");
    SessionId(id.to_string())
}

pub fn store(sandbox: &Sandbox) -> Store {
    Store::open(&sandbox.db()).expect("open the sandbox's database")
}

/// A brigade with `director` as its Director, the way `B` forms one.
pub fn brigade(store: &mut Store, name: &str, director: &SessionId) -> BrigadeId {
    store
        .create_brigade_with_director(name, DIRECTOR_TOKEN, director, AgentKind::ClaudeCode)
        .expect("form the brigade")
}

/// The brigade's Progress, as its Director writes it: `stage` and one task.
pub fn progress(store: &mut Store, brigade: BrigadeId, stage: &str, task: &str) {
    let progress = Progress {
        stage: stage.to_string(),
        tasks: vec![ProgressTask {
            id: task.to_string(),
            state: TaskState::Doing,
            note: String::new(),
            outside_plan: false,
        }],
    };
    store
        .set_progress(brigade, DIRECTOR_TOKEN, &progress)
        .expect("write the Progress")
        .expect("the Director writes the Progress");
}

/// A Plan in draft: the Director opens a Planner, which writes its first draft.
/// The Planner is a row with no session; banto starts one only for a brigade
/// whose Director is in a pane, which a scenario's seeded brigade is not.
pub fn plan_draft(store: &mut Store, brigade: BrigadeId, title: &str, body: &str) {
    let opened = store
        .open_planner(
            brigade,
            DIRECTOR_TOKEN,
            title,
            "A synthetic request.",
            AgentKind::ClaudeCode,
        )
        .expect("open the Planner");
    assert!(
        matches!(opened, OpenedPlanner::Opened { .. }),
        "the Planner did not open: {opened:?}"
    );
    let written = store
        .write_plan(brigade, PLANNER_TOKEN, body, "A synthetic draft.", None)
        .expect("write the draft");
    assert!(
        matches!(written, PlanWritten::Written { .. }),
        "the draft was not written: {written:?}"
    );
}

/// The bodies of the messages waiting in the brigade's queue, oldest first: what
/// banto and the members have written for each other, whether a pane has read it
/// or not. A seeded brigade has no panes, so nothing here is ever taken from it.
pub fn queued_messages(sandbox: &Sandbox) -> Vec<String> {
    let db = rusqlite::Connection::open_with_flags(
        sandbox.db(),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .expect("open the UI's database");
    db.busy_timeout(std::time::Duration::from_secs(5))
        .expect("wait for the UI's writes");
    let mut query = db
        .prepare("SELECT body FROM brigade_messages ORDER BY rowid")
        .expect("prepare the read");
    query
        .query_map([], |row| row.get::<_, String>(0))
        .expect("read the messages")
        .collect::<Result<_, _>>()
        .expect("read a message")
}
