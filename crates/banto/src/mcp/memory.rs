//! The shared memory on banto's MCP server: the five tools' schemas, the calls,
//! who may make them, and what `initialize.instructions` says of them. What a
//! request may ask and what is answered is `banto_core::memory::tools`; the
//! files are `banto_io::memory`.

use std::io::{self, Write};

use serde_json::{Value, json};

use banto_core::memory::tools::ForgetRequest;
use banto_core::model::BrigadeRole;
use banto_io::memory::{ProjectMemory, StoreError};

use super::brigade::{ServerContext, live_membership};
use super::{tool_error, tool_text};

const LIST: &str = "memory_list";
const SEARCH: &str = "memory_search";
const READ: &str = "memory_read";
const SAVE: &str = "memory_save";
const FORGET: &str = "memory_forget";

// Codex shows a session nothing of an MCP server but the first line of its
// instructions, cut at 250 characters, so each of these is that one line
// (`docs/notes/memory-mcp-spike-2026-12-22.md`). The same note: Claude Code
// does not send changed instructions to a resumed session, so keep the words
// stable.

const INSTRUCTIONS_READ_WRITE: &str = "banto shared memory for this project: memory_search, \
    memory_list, memory_read, memory_save, memory_forget. Search it before you start; save facts \
    a later session will need, not session chatter.";

const INSTRUCTIONS_READ_ONLY: &str = "banto shared memory for this project (read-only for you): \
    memory_search, memory_list, memory_read. Search it before you start; ask your Director to \
    save what should be kept.";

/// agy's, which every pane shares, so it is true of any caller.
pub(super) const AGY_INSTRUCTIONS: &str = "banto shared memory for this project: memory_search, \
    memory_list, memory_read; memory_save and memory_forget except for a brigade Worker, Goinkyo \
    or Planner. Search it before you start; save only durable facts.";

/// What a caller may do with its project's memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Grant {
    ReadWrite,
    ReadOnly,
}

impl Grant {
    /// Whether the memory tool `name` is among what this allows.
    pub(super) fn allows(self, name: &str) -> bool {
        self == Self::ReadWrite || !matches!(name, SAVE | FORGET)
    }
}

pub(super) fn is_memory_tool(name: &str) -> bool {
    matches!(name, LIST | SEARCH | READ | SAVE | FORGET)
}

/// A brigade member's grant and memory, from the store as it is now. A member
/// the store does not show is refused outright: a dismissed Worker's process
/// outlives its row.
pub(super) fn brigade_grant<'m>(
    ctx: &ServerContext,
    memory: Option<&'m ProjectMemory>,
) -> Result<(Grant, &'m ProjectMemory), String> {
    let role = match live_membership(ctx) {
        Ok(Some((_, _, role))) => role,
        Ok(None) => {
            return Err(
                "this session is not (or is no longer) part of a brigade, so the shared memory \
                 is not available to it."
                    .to_string(),
            );
        }
        Err(err) => {
            return Err(format!(
                "failed to resolve brigade membership, so the shared memory is not available: \
                 {err}"
            ));
        }
    };
    let memory = memory.ok_or(
        "shared memory is not available for this brigade (disabled in config, or its directory \
         has none).",
    )?;
    let grant = match role {
        BrigadeRole::Director => Grant::ReadWrite,
        BrigadeRole::Worker | BrigadeRole::Goinkyo | BrigadeRole::Planner => Grant::ReadOnly,
    };
    Ok((grant, memory))
}

pub(super) fn read_only_refusal(name: &str) -> String {
    format!(
        "{name} is not for this role: in a brigade only the Director changes the shared memory. \
         Tell the Director what should be saved or forgotten."
    )
}

pub(super) fn instructions(grant: Grant) -> &'static str {
    match grant {
        Grant::ReadWrite => INSTRUCTIONS_READ_WRITE,
        Grant::ReadOnly => INSTRUCTIONS_READ_ONLY,
    }
}

/// The `tools/list` entries `grant` allows. None is `alwaysLoad`: a memory tool
/// is looked for when it is wanted.
pub(super) fn schemas(grant: Grant) -> Vec<Value> {
    let annotations = |read_only: bool, destructive: bool| {
        json!({
            "readOnlyHint": read_only,
            "destructiveHint": destructive,
            "idempotentHint": read_only,
            "openWorldHint": false,
        })
    };
    let limit = |default: usize, max: usize| {
        json!({
            "type": "integer", "minimum": 1,
            "description": format!("Optional. At most this many; default {default}, at most {max}."),
        })
    };
    let tools = [
        json!({
            "name": LIST,
            "description": "List this project's shared memories, newest first, without their \
                            content: id, title, description, tags, updated_at, revision. \
                            `next_cursor` in the answer means there are more: pass it as \
                            `cursor`. Read content with memory_read.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "cursor": {
                        "type": "string",
                        "description": "Optional. The `next_cursor` of the answer before.",
                    },
                    "limit": limit(50, 200),
                },
                "additionalProperties": false,
            },
            "annotations": annotations(true, false),
        }),
        json!({
            "name": SEARCH,
            "description": "Search this project's shared memories; give `query`, `tags` or both. \
                            Every word of `query` must appear in the title, tags, description or \
                            content (ASCII case ignored), and a memory must have all of `tags`. \
                            Answers metadata with a short snippet, best first; `truncated` means \
                            hits were left out for size, so narrow the search.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "tags": { "type": "array", "items": { "type": "string" } },
                    "limit": limit(20, 50),
                },
                "additionalProperties": false,
            },
            "annotations": annotations(true, false),
        }),
        json!({
            "name": READ,
            "description": "Read memories whole by id: content and revision. Ids not read for \
                            lack of room are in `unread_ids`: ask for them again. `missing` and \
                            `corrupt` name ids with no readable file. An item with a `warning` \
                            was cut: do not save it back.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "ids": {
                        "type": "array", "items": { "type": "string" },
                        "minItems": 1, "maxItems": 50,
                    },
                },
                "required": ["ids"],
                "additionalProperties": false,
            },
            "annotations": annotations(true, false),
        }),
        json!({
            "name": SAVE,
            "description": "Save one memory: a durable fact about this project that a later \
                            session will need. Never a secret. Omit `id` and `expected_revision` \
                            to create one. To change one, memory_read it first and pass its `id`, \
                            and its `revision` as `expected_revision`; `title`, `description` and \
                            `content` replace the old ones whole, and omitted `tags` and \
                            `local_only` stay as they were. If refused because it changed, read \
                            it again and redo the edit. Not for a brigade Worker, Goinkyo or \
                            Planner.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Only to change a memory." },
                    "expected_revision": {
                        "type": "string", "description": "Only to change a memory.",
                    },
                    "title": {
                        "type": "string", "maxLength": 200, "description": "One line.",
                    },
                    "description": {
                        "type": "string", "maxLength": 500,
                        "description": "One line: what a reader needs to decide to read it.",
                    },
                    "content": {
                        "type": "string",
                        "description": "Markdown, at most 24,000 bytes of UTF-8.",
                    },
                    "tags": {
                        "type": "array", "maxItems": 20,
                        "items": { "type": "string", "maxLength": 50 },
                    },
                    "local_only": {
                        "type": "boolean",
                        "description": "True only for a memory that must not leave this \
                                        machine. Being about this machine or the user is \
                                        not a reason by itself.",
                    },
                },
                "required": ["title", "description", "content"],
                "additionalProperties": false,
            },
            "annotations": annotations(false, false),
        }),
        json!({
            "name": FORGET,
            "description": "Delete one memory for good. memory_read it first and pass its \
                            `revision` as `expected_revision`; if it changed since, nothing is \
                            deleted. Not for a brigade Worker, Goinkyo or Planner.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string" },
                    "expected_revision": { "type": "string" },
                },
                "required": ["id", "expected_revision"],
                "additionalProperties": false,
            },
            "annotations": annotations(false, true),
        }),
    ];
    tools
        .into_iter()
        .filter(|tool| grant.allows(tool["name"].as_str().unwrap_or("")))
        .collect()
}

/// Run the memory tool `name`. Whether the caller may has been decided already.
pub(super) fn call(memory: &ProjectMemory, name: &str, msg: &Value) -> Value {
    let arguments = match msg.pointer("/params/arguments") {
        Some(arguments) if !arguments.is_null() => arguments.clone(),
        _ => json!({}),
    };
    macro_rules! request {
        () => {
            match serde_json::from_value(arguments) {
                Ok(request) => request,
                Err(err) => return tool_error(&format!("invalid arguments for {name}: {err}")),
            }
        };
    }
    // The core measures an answer as `to_string` writes it.
    let answer = match name {
        LIST => memory.list(&request!()).map(|a| serde_json::to_string(&a)),
        SEARCH => memory
            .search(&request!())
            .map(|a| serde_json::to_string(&a)),
        READ => memory.read(&request!()).map(|a| serde_json::to_string(&a)),
        SAVE => memory.save(request!()).map(|a| serde_json::to_string(&a)),
        FORGET => {
            let request: ForgetRequest = request!();
            memory
                .forget(&request)
                .map(|()| Ok(json!({ "deleted": true, "id": request.id }).to_string()))
        }
        other => return tool_error(&format!("unknown tool: {other}")),
    };
    match answer {
        Ok(Ok(text)) => tool_text(text, false),
        Ok(Err(err)) => tool_error(&format!("{name}: the answer could not be written: {err}")),
        Err(err) => tool_error(&refusal(err)),
    }
}

/// What the calling agent is told of a failure. The store's own words for a
/// fault of this machine name paths on it, so those go to stderr only.
fn refusal(err: StoreError) -> String {
    let told = match &err {
        StoreError::Memory(err) => return err.to_string(),
        StoreError::LockTimeout(_) => {
            return "the shared memory is locked by another process; try again.".to_string();
        }
        StoreError::Io { source, .. } => format!(
            "the shared memory could not be read or written on this machine ({}).",
            source.kind()
        ),
        _ => "the shared memory could not be used on this machine.".to_string(),
    };
    let _ = writeln!(io::stderr(), "banto: shared memory: {err}");
    told
}

#[cfg(test)]
mod tests {
    use super::super::brigade::BRIGADE_TOOLS;
    use super::super::{
        BrigadeServer, GoinkyoPolicy, Identity, MemberDirs, Scope, Server, TransportKind,
        handle_line, project_memory,
    };
    use super::*;
    use banto_io::claude_home::ClaudeHome;
    use banto_io::data_dir::DataDir;
    use banto_io::store::Store;
    use std::path::PathBuf;
    use tempfile::TempDir;

    const PROJECT: &str = "01ARZ3NDEKTSV4RRFFQ69G5FAV";
    const ALL_FIVE: [&str; 5] = [LIST, SEARCH, READ, SAVE, FORGET];
    const READING: [&str; 3] = [LIST, SEARCH, READ];
    const OTHER_ROLES: [(&str, BrigadeRole); 3] = [
        ("worker-1", BrigadeRole::Worker),
        ("goinkyo", BrigadeRole::Goinkyo),
        ("planner", BrigadeRole::Planner),
    ];

    fn memory() -> (TempDir, ProjectMemory) {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = DataDir::new(dir.path().to_path_buf());
        let memory = project_memory(Some(&data_dir), PROJECT).unwrap();
        (dir, memory)
    }

    /// A brigade of one member of each role, spoken to by `token`.
    fn context(token: &str) -> ServerContext {
        let mut store = Store::open_in_memory().unwrap();
        store
            .add_brigade_member(1, "director", BrigadeRole::Director, None)
            .unwrap();
        for (token, role) in OTHER_ROLES {
            store.add_brigade_member(1, token, role, None).unwrap();
        }
        ServerContext::new(BrigadeServer {
            store,
            identity: Identity {
                session: None,
                brigade: Some(1),
                member: Some(token.to_string()),
                role: None,
            },
            claude_home: ClaudeHome::new(PathBuf::from("/nonexistent")),
            codex_home: None,
            dirs: MemberDirs::default(),
            goinkyo_policy: GoinkyoPolicy::default(),
            message_log: None,
        })
    }

    fn standalone(memory: ProjectMemory) -> Server<'static> {
        Server {
            transport: TransportKind::Standard,
            scope: Scope::Standalone(memory),
        }
    }

    fn member(ctx: &mut ServerContext, memory: Option<ProjectMemory>) -> Server<'_> {
        Server {
            transport: TransportKind::Standard,
            scope: Scope::Brigade { ctx, memory },
        }
    }

    fn ask(server: &mut Server<'_>, method: &str, params: Value) -> Value {
        let line = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let response = handle_line(&line.to_string(), server).expect("a reply");
        serde_json::from_str::<Value>(&response).unwrap()["result"].clone()
    }

    /// Whether the call was refused, and its text.
    fn call_tool(server: &mut Server<'_>, name: &str, arguments: Value) -> (bool, String) {
        let result = ask(
            server,
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        );
        (
            result["isError"].as_bool().unwrap(),
            result["content"][0]["text"].as_str().unwrap().to_string(),
        )
    }

    fn succeed(server: &mut Server<'_>, name: &str, arguments: Value) -> Value {
        let (refused, text) = call_tool(server, name, arguments);
        assert!(!refused, "{name}: {text}");
        serde_json::from_str(&text).unwrap()
    }

    fn listed(server: &mut Server<'_>) -> Vec<String> {
        ask(server, "tools/list", json!({}))["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap().to_string())
            .collect()
    }

    fn told(server: &mut Server<'_>) -> Option<String> {
        ask(server, "initialize", json!({}))["instructions"]
            .as_str()
            .map(str::to_string)
    }

    fn brigade_and(memory_tools: &[&str]) -> Vec<String> {
        BRIGADE_TOOLS
            .iter()
            .chain(memory_tools)
            .map(|name| name.to_string())
            .collect()
    }

    fn a_memory() -> Value {
        json!({
            "title": "Synthetic title",
            "description": "Synthetic description",
            "content": "Synthetic body about the frobnicator.",
            "tags": ["synthetic"],
        })
    }

    #[test]
    fn the_five_tools_round_trip_over_json_rpc() {
        let (_dir, memory) = memory();
        let mut server = standalone(memory);
        assert_eq!(succeed(&mut server, LIST, json!({}))["items"], json!([]));

        let saved = succeed(&mut server, SAVE, a_memory());
        let id = saved["id"].as_str().unwrap().to_string();
        let first = saved["revision"].as_str().unwrap().to_string();

        let read = succeed(&mut server, READ, json!({ "ids": [id] }));
        assert_eq!(read["items"][0]["content"], a_memory()["content"]);
        assert_eq!(read["items"][0]["revision"], first.as_str());
        let found = succeed(&mut server, SEARCH, json!({ "query": "frobnicator" }));
        assert_eq!(found["items"][0]["id"], id.as_str());
        let listing = succeed(&mut server, LIST, json!({ "limit": 10 }));
        assert_eq!(listing["items"][0]["id"], id.as_str());

        let mut update = a_memory();
        update["id"] = json!(id);
        update["expected_revision"] = json!(first);
        update["content"] = json!("Changed synthetic body.");
        let second = succeed(&mut server, SAVE, update.clone())["revision"]
            .as_str()
            .unwrap()
            .to_string();
        assert_ne!(first, second);

        // A stale revision is refused with the current one, for save and forget.
        let stale = json!({ "id": id, "expected_revision": first });
        for (name, arguments) in [(SAVE, update), (FORGET, stale)] {
            let (refused, text) = call_tool(&mut server, name, arguments);
            assert!(refused && text.contains(&second), "{name}: {text}");
        }

        let forgotten = succeed(
            &mut server,
            FORGET,
            json!({ "id": id, "expected_revision": second }),
        );
        assert_eq!(forgotten, json!({ "deleted": true, "id": id }));
        let gone = succeed(&mut server, READ, json!({ "ids": [id] }));
        assert_eq!(gone["missing"], json!([id]));
    }

    #[test]
    fn arguments_that_do_not_fit_are_refused_in_words() {
        let (_dir, memory) = memory();
        let mut server = standalone(memory);
        for (name, arguments) in [
            (READ, json!({})),
            (SAVE, json!({ "title": "t" })),
            (FORGET, json!({ "id": "x" })),
            (LIST, json!({ "limit": "ten" })),
        ] {
            let (refused, text) = call_tool(&mut server, name, arguments);
            assert!(
                refused && text.starts_with(&format!("invalid arguments for {name}")),
                "{text}"
            );
        }
        let (refused, text) = call_tool(&mut server, LIST, Value::Null);
        assert!(!refused, "{text}");
        let (refused, text) = call_tool(&mut server, SEARCH, json!({}));
        assert!(refused, "{text}");
    }

    #[test]
    fn a_fault_of_the_machine_is_told_without_its_paths() {
        let (dir, memory) = memory();
        // A file where the directory of memories has to go.
        std::fs::write(dir.path().join("memories"), "in the way").unwrap();
        let mut server = standalone(memory);
        let (refused, text) = call_tool(&mut server, SAVE, a_memory());
        assert!(refused, "{text}");
        assert!(
            !text.contains(&*dir.path().to_string_lossy()) && !text.contains(PROJECT),
            "{text}"
        );
    }

    #[test]
    fn a_standalone_server_has_the_memory_alone() {
        let (_dir, memory) = memory();
        let mut server = standalone(memory);
        assert_eq!(listed(&mut server), ALL_FIVE);
        assert_eq!(told(&mut server).as_deref(), Some(INSTRUCTIONS_READ_WRITE));
        for name in BRIGADE_TOOLS {
            let (refused, text) = call_tool(&mut server, name, json!({}));
            assert!(refused && text.contains("in no brigade"), "{name}: {text}");
        }
        let (refused, text) = call_tool(&mut server, "nothing", json!({}));
        assert!(refused && text.contains("unknown tool"), "{text}");
    }

    #[test]
    fn a_director_reads_and_writes() {
        let (_dir, memory) = memory();
        let mut ctx = context("director");
        let mut server = member(&mut ctx, Some(memory));
        assert_eq!(listed(&mut server), brigade_and(&ALL_FIVE));
        assert_eq!(told(&mut server).as_deref(), Some(INSTRUCTIONS_READ_WRITE));
        let saved = succeed(&mut server, SAVE, a_memory());
        succeed(&mut server, LIST, json!({}));
        succeed(&mut server, SEARCH, json!({ "tags": ["synthetic"] }));
        succeed(&mut server, READ, json!({ "ids": [saved["id"]] }));
        succeed(
            &mut server,
            FORGET,
            json!({ "id": saved["id"], "expected_revision": saved["revision"] }),
        );
    }

    #[test]
    fn the_other_roles_only_read() {
        for (token, _) in OTHER_ROLES {
            let (_dir, memory) = memory();
            let saved = succeed(&mut standalone(memory.clone()), SAVE, a_memory());
            let mut ctx = context(token);
            let mut server = member(&mut ctx, Some(memory.clone()));
            assert_eq!(listed(&mut server), brigade_and(&READING), "{token}");
            assert_eq!(
                told(&mut server).as_deref(),
                Some(INSTRUCTIONS_READ_ONLY),
                "{token}"
            );
            succeed(&mut server, LIST, json!({}));
            succeed(&mut server, SEARCH, json!({ "query": "frobnicator" }));
            succeed(&mut server, READ, json!({ "ids": [saved["id"]] }));
            let forget = json!({ "id": saved["id"], "expected_revision": saved["revision"] });
            for (name, arguments) in [(SAVE, a_memory()), (FORGET, forget)] {
                let (refused, text) = call_tool(&mut server, name, arguments);
                assert!(
                    refused && text.contains("only the Director"),
                    "{token} {name}: {text}"
                );
            }
            let left = memory.list(&Default::default()).unwrap().items;
            assert_eq!(left.len(), 1, "{token}: nothing was written or deleted");
        }
    }

    #[test]
    fn a_member_no_longer_in_the_brigade_gets_no_memory_tool() {
        let (_dir, memory) = memory();
        let mut ctx = context("worker-1");
        ctx.store.remove_brigade_member(1, "worker-1").unwrap();
        let mut server = member(&mut ctx, Some(memory));
        assert_eq!(listed(&mut server), brigade_and(&[]));
        assert_eq!(told(&mut server), None);
        for name in ALL_FIVE {
            let (refused, text) = call_tool(&mut server, name, a_memory());
            assert!(
                refused && text.contains("no longer) part of a brigade"),
                "{name}: {text}"
            );
        }
    }

    #[test]
    fn a_member_whose_project_has_no_memory_gets_no_memory_tool() {
        for token in ["director", "worker-1"] {
            let mut ctx = context(token);
            let mut server = member(&mut ctx, None);
            assert_eq!(listed(&mut server), brigade_and(&[]), "{token}");
            assert_eq!(told(&mut server), None, "{token}");
            for name in ALL_FIVE {
                let (refused, text) = call_tool(&mut server, name, a_memory());
                assert!(
                    refused && text.contains("shared memory is not available"),
                    "{name}: {text}"
                );
            }
        }
    }

    const AGY: TransportKind = TransportKind::Agy {
        advertise_memory: true,
    };

    #[test]
    fn agy_is_listed_and_told_the_same_whoever_asks() {
        let all = brigade_and(&ALL_FIVE);
        assert_eq!(all.len(), 23);
        let (_dir, memory) = memory();
        let mut alone = standalone(memory.clone());
        alone.transport = AGY;
        assert_eq!(listed(&mut alone), all);
        assert_eq!(told(&mut alone).as_deref(), Some(AGY_INSTRUCTIONS));
        for (token, memory) in [
            ("director", Some(memory.clone())),
            ("worker-1", Some(memory.clone())),
            ("worker-1", None),
            ("nobody", Some(memory.clone())),
        ] {
            let mut ctx = context(token);
            let mut server = member(&mut ctx, memory);
            server.transport = AGY;
            assert_eq!(listed(&mut server), all, "{token}");
            assert_eq!(
                told(&mut server).as_deref(),
                Some(AGY_INSTRUCTIONS),
                "{token}"
            );
        }
        // Listed is not allowed.
        let mut ctx = context("worker-1");
        let mut server = member(&mut ctx, Some(memory));
        server.transport = AGY;
        let (refused, text) = call_tool(&mut server, SAVE, a_memory());
        assert!(refused, "{text}");
    }

    #[test]
    fn the_instructions_are_one_line_that_codex_does_not_cut() {
        for (text, named) in [
            (INSTRUCTIONS_READ_WRITE, &ALL_FIVE[..]),
            (AGY_INSTRUCTIONS, &ALL_FIVE[..]),
            (INSTRUCTIONS_READ_ONLY, &READING[..]),
        ] {
            let first = text.lines().find(|line| !line.trim().is_empty()).unwrap();
            assert!(first.chars().count() <= 250, "{first}");
            for name in named {
                assert!(first.contains(name), "{name}: {first}");
            }
        }
        assert!(!INSTRUCTIONS_READ_ONLY.contains(SAVE));
        assert!(!INSTRUCTIONS_READ_ONLY.contains(FORGET));
    }

    #[test]
    fn each_memory_tool_is_annotated_and_none_is_always_loaded() {
        let tools = schemas(Grant::ReadWrite);
        let names: Vec<&str> = tools
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ALL_FIVE);
        for (tool, (read_only, destructive, idempotent)) in tools.iter().zip([
            (true, false, true),
            (true, false, true),
            (true, false, true),
            (false, false, false),
            (false, true, false),
        ]) {
            assert_eq!(
                tool["annotations"],
                json!({
                    "readOnlyHint": read_only,
                    "destructiveHint": destructive,
                    "idempotentHint": idempotent,
                    "openWorldHint": false,
                }),
                "{}",
                tool["name"]
            );
            assert!(tool.get("_meta").is_none(), "{}", tool["name"]);
            assert_eq!(tool["inputSchema"]["additionalProperties"], false);
        }
        let (_dir, memory) = memory();
        let mut ctx = context("director");
        let mut server = member(&mut ctx, Some(memory));
        let loaded: Vec<Value> = ask(&mut server, "tools/list", json!({}))["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|tool| tool.pointer("/_meta/anthropic~1alwaysLoad").is_some())
            .map(|tool| tool["name"].clone())
            .collect();
        assert_eq!(loaded, [json!("send_to_peer"), json!("check_messages")]);
    }
}
