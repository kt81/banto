//! A brigade member's own MCP server, `banto _mcp`, started from the config
//! banto wrote for that member and called over stdio: how a scenario puts a
//! message into a brigade without typing into an agent's prompt. The server is
//! the one the member's agent runs, with the same identity; this is a second
//! copy of it, as a second tool call from that member would be.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use banto_core::model::BrigadeId;
use serde_json::{Value, json};

use crate::env::Sandbox;

/// How long the server has to answer. It answers from the database at once.
const ANSWER_LIMIT: Duration = Duration::from_secs(30);

/// The config banto writes for `member` of `brigade` when it opens the
/// member's pane.
pub fn member_config(sandbox: &Sandbox, brigade: BrigadeId, member: &str) -> PathBuf {
    sandbox
        .data()
        .join("mcp")
        .join(format!("{brigade}-{member}.json"))
}

/// The command and arguments `config` starts the member's server with.
pub fn server_command(config: &Path) -> (String, Vec<String>) {
    let text = std::fs::read_to_string(config)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", config.display()));
    let parsed: Value = serde_json::from_str(&text).expect("a member config is JSON");
    let server = &parsed["mcpServers"]["banto"];
    let command = server["command"]
        .as_str()
        .expect("the server has a command")
        .to_string();
    let args = server["args"]
        .as_array()
        .expect("the server has arguments")
        .iter()
        .map(|arg| arg.as_str().expect("arguments are strings").to_string())
        .collect();
    (command, args)
}

/// Calls `tool` with `arguments` on the server `config` starts, in the world's
/// environment, and returns the call's result: its text, and whether the
/// server called it an error.
pub fn call_tool(sandbox: &Sandbox, config: &Path, tool: &str, arguments: Value) -> (String, bool) {
    let (command, args) = server_command(config);
    let mut child = Command::new(&command)
        .args(&args)
        .env_clear()
        .envs(sandbox.vars())
        .current_dir(sandbox.work())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap_or_else(|error| panic!("cannot start {command}: {error}"));
    let mut input = child.stdin.take().expect("piped stdin");
    let output = child.stdout.take().expect("piped stdout");
    let (lines, answers) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(output).lines() {
            let Ok(line) = line else { return };
            if lines.send(line).is_err() {
                return;
            }
        }
    });
    let requests = [
        json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "banto-e2e", "version": "0"},
        }}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
            "name": tool,
            "arguments": arguments,
        }}),
    ];
    for request in requests {
        writeln!(input, "{request}").expect("write to the MCP server");
    }
    input.flush().expect("flush the MCP server's input");
    let result = loop {
        let line = answers
            .recv_timeout(ANSWER_LIMIT)
            .unwrap_or_else(|_| panic!("{tool}: no answer within {ANSWER_LIMIT:?}"));
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if message["id"] == json!(1) {
            break message;
        }
    };
    // End of input ends the server.
    drop(input);
    let _ = child.wait();
    let result = &result["result"];
    let text = result["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|part| part["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    (text, result["isError"] == json!(true))
}
