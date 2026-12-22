//! banto's MCP server, one for every pane it hosts: the Brigade tools
//! ([`brigade`]) and the shared memory's ([`memory`]).
//!
//! Which of the two a process serves is its [`ServerMode`], fixed from how it
//! was started. A standalone pane's server has the memory alone and needs only
//! the data directory: it opens no store and resolves no agent home. A brigade
//! member's has both, over the store.
//!
//! Claude Code and Codex are pointed at `banto _mcp …` by a config banto writes
//! for the member (nothing goes under `~/.claude`, invariant 1); agy runs
//! `banto _agy_mcp` from its one registration (see [`TransportKind`]).
//! Transport was validated end to end against real Claude Code — see
//! `docs/notes/mcp-spike.md`.
//!
//! Transport detail: MCP stdio — newline-delimited JSON-RPC 2.0 on stdin/stdout
//! (no Content-Length framing). Requests carry an `id` and get a response;
//! notifications (no `id`) get none. Nothing but valid MCP messages may go to
//! stdout, so diagnostics go to stderr.

mod brigade;
mod memory;

use std::ffi::OsString;
use std::io::{self, BufRead, Write};

use anyhow::Result;
use serde_json::{Value, json};

use banto_io::brigade_log::BrigadeLog;
use banto_io::claude_home::ClaudeHome;
use banto_io::codex_home::CodexHome;
use banto_io::data_dir::DataDir;
use banto_io::memory::ProjectMemory;
use banto_io::store::Store;

use self::brigade::ServerContext;
#[cfg(test)]
pub(crate) use self::brigade::goinkyo_request_path;
pub(crate) use self::brigade::{
    GATE_TOOL, GoinkyoPolicy, Identity, MemberDirs, log_banto_notice, message_log_for,
};
use self::memory::Grant;

/// The name banto's server goes by in a member's MCP config: the `server` a hook
/// addresses and the `mcp__banto__` prefix of every tool the model sees.
pub(crate) const SERVER_NAME: &str = "banto";

/// Where `_agy_mcp`, which takes no argument, reads the project whose memory it
/// serves. `_mcp` takes `--project-id`.
pub(crate) const ENV_MEMORY_PROJECT_ID: &str = "BANTO_MEMORY_PROJECT_ID";

/// Set on an agy member's pane while `[memory] enabled` is on, so that every
/// member's `_agy_mcp` lists the same tools whether or not its own directory has
/// a memory ([`TransportKind::Agy`]).
pub(crate) const ENV_MEMORY_ENABLED: &str = "BANTO_MEMORY_ENABLED";

/// Which server this process is. Fixed from its arguments or environment and
/// never read off the store: a dismissed Worker's membership lookup comes back
/// empty, and taking that for "standalone" would hand it the right to write.
pub(crate) enum ServerMode {
    /// A pane outside any brigade.
    Standalone { project_id: String },
    /// A brigade member's. `project_id` is `None` when the member's directory
    /// has no shared memory.
    Brigade {
        identity: Identity,
        project_id: Option<String>,
    },
}

impl ServerMode {
    /// `_mcp`'s: standalone only when it names a project and no member.
    pub(crate) fn from_flags(identity: Identity, project_id: Option<String>) -> Self {
        let anyone =
            identity.brigade.is_some() || identity.member.is_some() || identity.session.is_some();
        match project_id {
            Some(project_id) if !anyone => Self::Standalone { project_id },
            project_id => Self::Brigade {
                identity,
                project_id,
            },
        }
    }

    /// `_agy_mcp`'s. An empty variable counts as unset. A member variable that
    /// is set but unreadable still means a brigade member: reading the variables
    /// as `OsString` is what keeps one that is not UTF-8 from looking absent,
    /// which would hand a member the standalone pane's writes.
    pub(crate) fn from_env(get: impl Fn(&str) -> Option<OsString>) -> Self {
        let set = |key: &str| get(key).filter(|value| !value.is_empty());
        let member = set("BANTO_BRIGADE").is_some() || set("BANTO_MEMBER").is_some();
        let get = |key: &str| set(key).and_then(|value| value.into_string().ok());
        match get(ENV_MEMORY_PROJECT_ID) {
            Some(project_id) if !member => Self::Standalone { project_id },
            project_id => {
                let from_env = crate::hook::read_identity(get);
                Self::Brigade {
                    identity: Identity {
                        session: None,
                        brigade: from_env.brigade_id,
                        member: from_env.token,
                        role: from_env.role,
                    },
                    project_id,
                }
            }
        }
    }
}

/// How the client was registered, which decides whether what it lists may
/// depend on who asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TransportKind {
    /// `_mcp`: a config per pane, so the list and the instructions follow the
    /// mode and the live role.
    Standard,
    /// `_agy_mcp`: agy keeps one copy of banto's tool files for every pane, and
    /// a server listing fewer tools deletes the others' from under them
    /// (`docs/notes/memory-mcp-spike-2026-12-22.md`), so what it lists cannot
    /// follow the caller and only `tools/call` tells callers apart. With the
    /// memory on it lists everything; with it off, the Brigade tools and no
    /// instructions, as a banto without the memory did.
    Agy { advertise_memory: bool },
}

impl TransportKind {
    /// `_agy_mcp`'s, from the mode and environment it was started with. A server
    /// with a project to serve was started by a banto that has the memory on.
    pub(crate) fn agy(mode: &ServerMode, get: impl Fn(&str) -> Option<OsString>) -> Self {
        let has_project = matches!(
            mode,
            ServerMode::Standalone { .. }
                | ServerMode::Brigade {
                    project_id: Some(_),
                    ..
                }
        );
        Self::Agy {
            advertise_memory: has_project
                || get(ENV_MEMORY_ENABLED).is_some_and(|value| !value.is_empty()),
        }
    }
}

/// What a brigade member's server runs on: its identity, the store, and what
/// the parent banto resolved for it.
pub(crate) struct BrigadeServer {
    pub(crate) store: Store,
    pub(crate) identity: Identity,
    pub(crate) claude_home: ClaudeHome,
    pub(crate) codex_home: Option<CodexHome>,
    pub(crate) dirs: MemberDirs,
    pub(crate) goinkyo_policy: GoinkyoPolicy,
    pub(crate) message_log: Option<BrigadeLog>,
}

/// The memory of `project_id` under `data_dir`, or why there is none. Touches
/// no file.
pub(crate) fn project_memory(
    data_dir: Option<&DataDir>,
    project_id: &str,
) -> Result<ProjectMemory, String> {
    let data_dir =
        data_dir.ok_or("banto has no data directory here, so there is no shared memory")?;
    ProjectMemory::open(data_dir, project_id)
        .map_err(|err| format!("the shared memory is not available: {err}"))
}

/// One process's server, as far as `tools/call` and the listings need it.
struct Server<'a> {
    transport: TransportKind,
    scope: Scope<'a>,
}

enum Scope<'a> {
    Standalone(ProjectMemory),
    Brigade {
        ctx: &'a mut ServerContext,
        memory: Option<ProjectMemory>,
    },
}

impl Server<'_> {
    /// What the caller may do with the memory now: a brigade member's role is
    /// read from the store at every call.
    fn grant(&self) -> Option<Grant> {
        match &self.scope {
            Scope::Standalone(_) => Some(Grant::ReadWrite),
            Scope::Brigade { ctx, memory } => memory::brigade_grant(ctx, memory.as_ref())
                .ok()
                .map(|(grant, _)| grant),
        }
    }

    fn instructions(&self) -> Option<&'static str> {
        match self.transport {
            TransportKind::Agy { advertise_memory } => {
                advertise_memory.then_some(memory::AGY_INSTRUCTIONS)
            }
            TransportKind::Standard => self.grant().map(memory::instructions),
        }
    }

    fn tools_list(&self) -> Value {
        match (self.transport, &self.scope) {
            (TransportKind::Agy { advertise_memory }, _) => {
                listing(true, advertise_memory.then_some(Grant::ReadWrite))
            }
            (TransportKind::Standard, Scope::Standalone(_)) => listing(false, self.grant()),
            (TransportKind::Standard, Scope::Brigade { .. }) => listing(true, self.grant()),
        }
    }

    /// `tools/call`: the one place that decides who may call what. A listing
    /// only advertises; agy forwards a call to a tool it was never shown.
    fn call(&mut self, msg: &Value) -> Value {
        let name = msg
            .pointer("/params/name")
            .and_then(Value::as_str)
            .unwrap_or("");
        match &mut self.scope {
            Scope::Standalone(memory) => {
                if memory::is_memory_tool(name) {
                    memory::call(memory, name, msg)
                } else if brigade::BRIGADE_TOOLS.contains(&name) {
                    tool_error(&format!(
                        "{name} is a brigade tool, and this session is in no brigade."
                    ))
                } else {
                    tool_error(&format!("unknown tool: {name}"))
                }
            }
            Scope::Brigade { ctx, memory } => {
                if !memory::is_memory_tool(name) {
                    return brigade::tools_call_result(ctx, msg);
                }
                match memory::brigade_grant(ctx, memory.as_ref()) {
                    Ok((grant, memory)) if grant.allows(name) => memory::call(memory, name, msg),
                    Ok(_) => tool_error(&memory::read_only_refusal(name)),
                    Err(reason) => tool_error(&reason),
                }
            }
        }
    }
}

/// The `tools/list` result: the Brigade tools if `brigade`, and the memory tools
/// `grant` allows.
fn listing(brigade: bool, grant: Option<Grant>) -> Value {
    let mut tools = Vec::new();
    if brigade && let Some(listed) = brigade::tools_list_result()["tools"].as_array() {
        tools.extend(listed.iter().cloned());
    }
    if let Some(grant) = grant {
        tools.extend(memory::schemas(grant));
    }
    json!({ "tools": tools })
}

/// Run a brigade member's server on stdio until the client closes the
/// connection (EOF on stdin).
pub(crate) fn run_stdio_server(
    server: BrigadeServer,
    transport: TransportKind,
    memory: Option<ProjectMemory>,
) -> Result<()> {
    let mut ctx = ServerContext::new(server);
    let mut server = Server {
        transport,
        scope: Scope::Brigade {
            ctx: &mut ctx,
            memory,
        },
    };
    serve_stdio(|line| handle_line(line, &mut server))
}

/// Run a standalone pane's server: the memory alone, with no store.
pub(crate) fn run_standalone_server(
    transport: TransportKind,
    data_dir: Option<&DataDir>,
    project_id: &str,
) -> Result<()> {
    let memory = match project_memory(data_dir, project_id) {
        Ok(memory) => memory,
        Err(reason) => {
            let mode = ServerMode::Standalone {
                project_id: project_id.to_string(),
            };
            return run_refusing_server(&reason, transport, &mode);
        }
    };
    let mut server = Server {
        transport,
        scope: Scope::Standalone(memory),
    };
    serve_stdio(|line| handle_line(line, &mut server))
}

/// What the server answers when it cannot serve: the handshake and the tool
/// list as usual, and every tool call an error saying why. Exiting instead
/// would show the agent only a server that failed to start, with none of the
/// words that tell the operator what to do (`Store::open_current`'s refusal,
/// "banto was replaced on disk; restart banto").
pub(crate) fn run_refusing_server(
    reason: &str,
    transport: TransportKind,
    mode: &ServerMode,
) -> Result<()> {
    serve_stdio(|line| handle_refusing_line(line, reason, transport, mode))
}

fn serve_stdio(mut handle: impl FnMut(&str) -> Option<String>) -> Result<()> {
    let stdin = io::stdin();
    let mut reader = stdin.lock();
    let stdout = io::stdout();
    let mut writer = stdout.lock();

    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(response) = handle(trimmed) {
            writer.write_all(response.as_bytes())?;
            writer.write_all(b"\n")?;
            writer.flush()?;
        }
    }
    Ok(())
}

/// [`handle_line`] for a server that cannot serve: see [`run_refusing_server`].
fn handle_refusing_line(
    line: &str,
    reason: &str,
    transport: TransportKind,
    mode: &ServerMode,
) -> Option<String> {
    respond(line, |method, msg| match method {
        "initialize" => {
            let advertised = transport
                == TransportKind::Agy {
                    advertise_memory: true,
                };
            let instructions = advertised.then_some(memory::AGY_INSTRUCTIONS);
            Some(initialize_result(msg, instructions))
        }
        "tools/list" => Some(match (transport, mode) {
            (TransportKind::Agy { advertise_memory }, _) => {
                listing(true, advertise_memory.then_some(Grant::ReadWrite))
            }
            (TransportKind::Standard, ServerMode::Standalone { .. }) => {
                listing(false, Some(Grant::ReadWrite))
            }
            (TransportKind::Standard, ServerMode::Brigade { .. }) => listing(true, None),
        }),
        "tools/call" => Some(tool_error(reason)),
        _ => None,
    })
}

/// Handle one JSON-RPC message line, returning the response line to write back
/// (or `None` for notifications and unparseable input, which get no reply).
fn handle_line(line: &str, server: &mut Server<'_>) -> Option<String> {
    respond(line, |method, msg| match method {
        "initialize" => Some(initialize_result(msg, server.instructions())),
        "tools/list" => Some(server.tools_list()),
        "tools/call" => Some(server.call(msg)),
        _ => None,
    })
}

/// The JSON-RPC envelope around `answer`, which returns `None` for a method it
/// does not know.
fn respond(line: &str, answer: impl FnOnce(&str, &Value) -> Option<Value>) -> Option<String> {
    let msg: Value = serde_json::from_str(line).ok()?;
    let method = msg.get("method").and_then(Value::as_str)?;

    // Notifications carry no id and are never answered.
    let id = match msg.get("id") {
        Some(id) if !id.is_null() => id.clone(),
        _ => return None,
    };

    if method == "ping" {
        return Some(success_response(id, json!({})));
    }
    Some(match answer(method, &msg) {
        Some(result) => success_response(id, result),
        None => error_response(id, -32601, &format!("method not found: {method}")),
    })
}

/// `initialize`: advertise tool support and echo the client's requested
/// protocol version (falling back to a known one) so version negotiation just
/// works. `instructions` is what the model is told of the server before it has
/// loaded any tool.
fn initialize_result(msg: &Value, instructions: Option<&str>) -> Value {
    let version = msg
        .pointer("/params/protocolVersion")
        .and_then(Value::as_str)
        .unwrap_or("2024-11-05");
    let mut result = json!({
        "protocolVersion": version,
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": { "name": SERVER_NAME, "version": env!("CARGO_PKG_VERSION") },
    });
    if let Some(instructions) = instructions {
        result["instructions"] = Value::from(instructions);
    }
    result
}

fn tool_text(text: String, is_error: bool) -> Value {
    json!({ "content": [ { "type": "text", "text": text } ], "isError": is_error })
}

fn tool_error(text: &str) -> Value {
    tool_text(text.to_string(), true)
}

fn success_response(id: Value, result: Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string()
}

fn error_response(id: Value, code: i64, message: &str) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use banto_core::model::BrigadeRole;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let pairs: Vec<(String, OsString)> = pairs
            .iter()
            .map(|(key, value)| (key.to_string(), OsString::from(value)))
            .collect();
        move |key| {
            pairs
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.clone())
        }
    }

    fn identity(session: Option<&str>, brigade: Option<i64>, member: Option<&str>) -> Identity {
        Identity {
            session: session.map(str::to_string),
            brigade,
            member: member.map(str::to_string),
            role: None,
        }
    }

    #[test]
    fn mcp_is_standalone_only_with_a_project_and_no_word_of_a_member() {
        let standalone = ServerMode::from_flags(identity(None, None, None), Some("P1".to_string()));
        assert!(matches!(standalone, ServerMode::Standalone { project_id } if project_id == "P1"));
        for who in [
            identity(Some("s"), None, None),
            identity(None, Some(1), None),
            identity(None, None, Some("worker-1")),
        ] {
            assert!(matches!(
                ServerMode::from_flags(who, Some("P1".to_string())),
                ServerMode::Brigade {
                    project_id: Some(_),
                    ..
                }
            ));
        }
        assert!(matches!(
            ServerMode::from_flags(identity(None, None, None), None),
            ServerMode::Brigade {
                project_id: None,
                ..
            }
        ));
    }

    #[cfg(unix)]
    #[test]
    fn a_member_variable_that_is_not_utf8_still_means_a_brigade_member() {
        use std::os::unix::ffi::OsStringExt;
        for member in ["BANTO_BRIGADE", "BANTO_MEMBER"] {
            let mode = ServerMode::from_env(|key| match key {
                key if key == member => Some(OsString::from_vec(vec![0xff])),
                ENV_MEMORY_PROJECT_ID => Some(OsString::from("P1")),
                _ => None,
            });
            assert!(matches!(mode, ServerMode::Brigade { .. }), "{member}");
        }
    }

    #[test]
    fn agy_mcp_is_standalone_only_with_a_project_and_no_member_variable() {
        let standalone = ServerMode::from_env(env(&[(ENV_MEMORY_PROJECT_ID, "P1")]));
        assert!(matches!(standalone, ServerMode::Standalone { project_id } if project_id == "P1"));
        // A set but unreadable brigade is still a member, not a standalone pane.
        for member in [
            ("BANTO_BRIGADE", "1"),
            ("BANTO_BRIGADE", "not-a-number"),
            ("BANTO_MEMBER", "worker-1"),
        ] {
            assert!(
                matches!(
                    ServerMode::from_env(env(&[member, (ENV_MEMORY_PROJECT_ID, "P1")])),
                    ServerMode::Brigade { .. }
                ),
                "{member:?}"
            );
        }
        for nothing in [&[][..], &[(ENV_MEMORY_PROJECT_ID, "")][..]] {
            assert!(matches!(
                ServerMode::from_env(env(nothing)),
                ServerMode::Brigade {
                    project_id: None,
                    ..
                }
            ));
        }
        let ServerMode::Brigade {
            identity,
            project_id,
        } = ServerMode::from_env(env(&[
            ("BANTO_BRIGADE", "3"),
            ("BANTO_MEMBER", "worker-1"),
            ("BANTO_ROLE", "worker"),
        ]))
        else {
            panic!("a member is not standalone");
        };
        assert_eq!(identity.brigade, Some(3));
        assert_eq!(identity.member.as_deref(), Some("worker-1"));
        assert_eq!(identity.role, Some(BrigadeRole::Worker));
        assert_eq!(project_id, None);
    }

    #[test]
    fn agy_lists_the_memory_only_where_the_banto_that_started_it_has_it_on() {
        let advertised = |variables: &[(&str, &str)]| {
            let mode = ServerMode::from_env(env(variables));
            TransportKind::agy(&mode, env(variables))
                == TransportKind::Agy {
                    advertise_memory: true,
                }
        };
        let member = ("BANTO_MEMBER", "worker-1");
        let project = (ENV_MEMORY_PROJECT_ID, "P1");
        assert!(advertised(&[project]));
        assert!(advertised(&[member, project]));
        assert!(advertised(&[member, (ENV_MEMORY_ENABLED, "1")]));
        assert!(!advertised(&[member]));
        assert!(!advertised(&[member, (ENV_MEMORY_ENABLED, "")]));
        assert!(!advertised(&[]));
    }

    #[test]
    fn a_server_that_cannot_serve_still_answers_and_gives_the_reason_to_every_tool_call() {
        let reason = "banto was replaced on disk; restart banto";
        let brigade = ServerMode::from_flags(identity(None, Some(1), Some("director")), None);
        let standalone = ServerMode::from_flags(identity(None, None, None), Some("P".to_string()));
        let agy = TransportKind::Agy {
            advertise_memory: true,
        };
        let agy_without = TransportKind::Agy {
            advertise_memory: false,
        };
        for (transport, mode, listed) in [
            (TransportKind::Standard, &brigade, 18),
            (TransportKind::Standard, &standalone, 5),
            (agy, &brigade, 23),
            (agy, &standalone, 23),
            (agy_without, &brigade, 18),
        ] {
            let answer = |request: Value| -> Value {
                let line = handle_refusing_line(&request.to_string(), reason, transport, mode)
                    .expect("a reply");
                serde_json::from_str(&line).unwrap()
            };
            let init = answer(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}));
            assert!(
                init["result"]["capabilities"]["tools"].is_object(),
                "{init}"
            );
            assert_eq!(
                init["result"]["instructions"].as_str(),
                (transport == agy).then_some(memory::AGY_INSTRUCTIONS)
            );
            let list = answer(json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}));
            assert_eq!(list["result"]["tools"].as_array().unwrap().len(), listed);
            for name in ["send_to_peer", "memory_save"] {
                let call = answer(json!({"jsonrpc":"2.0","id":3,"method":"tools/call",
                    "params":{"name":name,"arguments":{}}}));
                assert_eq!(call["result"]["isError"], true);
                assert_eq!(call["result"]["content"][0]["text"], reason);
            }
            let notification = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
            assert!(handle_refusing_line(notification, reason, transport, mode).is_none());
        }
    }

    #[test]
    fn a_project_memory_needs_a_data_directory_and_an_id_that_can_be_a_file_name() {
        let dir = DataDir::new(std::env::temp_dir().join("banto-mcp-unused"));
        assert!(project_memory(Some(&dir), "01ARZ3NDEKTSV4RRFFQ69G5FAV").is_ok());
        assert!(project_memory(None, "01ARZ3NDEKTSV4RRFFQ69G5FAV").is_err());
        for id in ["", "..", "a/b", "CON"] {
            assert!(project_memory(Some(&dir), id).is_err(), "{id:?}");
        }
    }
}
