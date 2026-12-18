//! One turn of the real Claude and the real Codex against the stand-in model,
//! without banto: the agents alone, in a throwaway home, prompt on the command
//! line (`claude -p`, `codex exec`).
//!
//! This is the check that the stub speaks what the agents expect and that the
//! preparation (onboarding, trust, provider) is enough for them to start. It
//! is also where an upstream release that stops talking to the stub is seen
//! first. The agents run in the scenarios' world (`env.rs`), with its
//! environment and nothing else.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::json;

use crate::env::Sandbox;
use crate::stub::{Api, Reply, Rule, Stub, When};

/// A turn that has not ended in this long is stuck. Far above the seconds a
/// scripted turn takes, so a slow runner does not trip it, and above the ten
/// seconds below which a Claude must not be killed (a forced exit of a young
/// one switches this machine's terminal off full-screen).
const TURN_LIMIT: Duration = Duration::from_secs(120);

const CLAUDE_REPLY: &str = "stub-claude-turn-ok";
const CODEX_REPLY: &str = "stub-codex-turn-ok";
const PROMPT: &str = "e2e smoke prompt: say anything";

/// `BANTO_E2E_REQUIRE=claude,codex` turns a missing agent from a skip into a
/// failure. CI sets it; a developer without one of them does not.
pub(crate) fn skip_or_fail(agent: &str, reason: &str) {
    let required = std::env::var("BANTO_E2E_REQUIRE").unwrap_or_default();
    if required.split(',').any(|r| r.trim() == agent) {
        panic!("{agent} is required (BANTO_E2E_REQUIRE) but: {reason}");
    }
    eprintln!("skipped: {agent}: {reason}");
}

/// The first `name` on `PATH` that is a real executable. On Windows only
/// `.exe`: an npm wrapper (`.cmd`) starts the agent through another process,
/// so the pid banto records would not be the agent's.
pub(crate) fn find_executable(name: &str) -> Option<PathBuf> {
    let file = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(&file))
        .find(|p| p.is_file())
}

/// `env_clear` leaves the child the world's variables alone: `std` hands Windows
/// an environment block of its own, which is not where the PTY host adds the
/// saved variables (`env.rs`).
pub(crate) fn command(sb: &Sandbox, exe: &Path, stub: &Stub) -> Command {
    let mut cmd = Command::new(exe);
    cmd.env_clear()
        .envs(sb.vars())
        .current_dir(sb.work())
        .stdin(Stdio::null());
    // Anything that honours a proxy goes to the stub's refusing one, which
    // records the destination; the stub itself is reached directly.
    let proxy = stub.proxy_url();
    for key in ["HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy"] {
        cmd.env(key, &proxy);
    }
    cmd.env("NO_PROXY", "127.0.0.1,localhost");
    cmd
}

pub(crate) struct Outcome {
    pub(crate) code: Option<i32>,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
}

/// Runs to the end or to `TURN_LIMIT`, then stops the process it started (by
/// its handle, which is its pid).
pub(crate) fn run(mut cmd: Command) -> Outcome {
    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let drain = |mut r: Box<dyn Read + Send>| {
        thread::spawn(move || {
            let mut s = Vec::new();
            let _ = r.read_to_end(&mut s);
            String::from_utf8_lossy(&s).into_owned()
        })
    };
    let out = drain(Box::new(child.stdout.take().unwrap()));
    let err = drain(Box::new(child.stderr.take().unwrap()));
    let started = Instant::now();
    let code = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status.code();
        }
        if started.elapsed() > TURN_LIMIT {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        thread::sleep(Duration::from_millis(50));
    };
    Outcome {
        code,
        stdout: out.join().unwrap(),
        stderr: err.join().unwrap(),
    }
}

/// Hosts Codex 0.178.0 reaches for without logging in, besides the stub
/// (measured 2026-12-19 through the refusing proxy: update/feature lookups).
/// Refused, so a turn ends fine; a host not in this list is a new thing a
/// release started doing, and worth a look because CI egress is public.
const CODEX_KNOWN_HOSTS: &[&str] = &[
    "github.com:443",
    "api.github.com:443",
    "raw.githubusercontent.com:443",
    "chatgpt.com:443",
    "ab.chatgpt.com:443",
];

fn show_records(stub: &Stub) {
    for r in stub.records() {
        eprintln!(
            "  #{} {:?} {:?} {}B tools={} answered={}",
            r.n, r.api, r.kind, r.body_len, r.tool_count, r.answered
        );
    }
}

pub(crate) fn write_codex_config(sb: &Sandbox, stub: &Stub) {
    let windows_sandbox = if cfg!(windows) {
        // Without it a sandbox dialog follows the first turn (measured once).
        "[windows]\nsandbox = \"unelevated\"\n"
    } else {
        ""
    };
    std::fs::write(
        sb.codex_home().join("config.toml"),
        format!(
            "model = \"stub-model\"\nmodel_provider = \"stub\"\n\n\
             [model_providers.stub]\nname = \"Stub\"\nbase_url = \"{}\"\nwire_api = \"responses\"\n\n{windows_sandbox}",
            stub.openai_base_url()
        ),
    )
    .unwrap();
}

pub(crate) fn report(o: &Outcome, stub: &Stub) -> String {
    format!(
        "exit {:?}\nstdout: {}\nstderr: {}\n{}\nproxy hits: {:?}",
        o.code,
        o.stdout.trim(),
        o.stderr.trim(),
        stub.describe_unscripted(),
        stub.proxy_hits()
    )
}

#[test]
fn real_claude_answers_one_scripted_turn() {
    let Some(exe) = find_executable("claude") else {
        return skip_or_fail("claude", "no claude executable on PATH");
    };
    let stub = Stub::start().unwrap();
    stub.add_rule(Rule::new(
        When::default().api(Api::Messages).fresh_contains(PROMPT),
        Reply::text(CLAUDE_REPLY),
    ));
    let sb = Sandbox::new();
    // Slash-separated: Claude compares the project key as written, and a
    // backslash key did not clear the trust dialog on Windows.
    let work_key = sb.work().to_string_lossy().replace('\\', "/");
    std::fs::write(
        sb.claude_home().join(".claude.json"),
        json!({"hasCompletedOnboarding": true,
               "projects": {work_key: {"hasTrustDialogAccepted": true}}})
        .to_string(),
    )
    .unwrap();
    let mut cmd = command(&sb, &exe, &stub);
    cmd.env("ANTHROPIC_BASE_URL", stub.anthropic_base_url())
        .env("ANTHROPIC_AUTH_TOKEN", "dummy-token-for-the-stub")
        .env("DISABLE_AUTOUPDATER", "1")
        .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
        .env("CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL", "1")
        .args(["-p", PROMPT]);
    let o = run(cmd);
    let why = report(&o, &stub);
    assert_eq!(o.code, Some(0), "{why}");
    assert!(o.stdout.contains(CLAUDE_REPLY), "{why}");
    assert!(
        stub.records().iter().any(|r| r.rule.is_some()),
        "no request reached a rule\n{why}"
    );
    show_records(&stub);
    assert!(stub.proxy_hits().is_empty(), "{why}");
}

#[test]
fn real_codex_answers_one_scripted_turn() {
    let Some(exe) = find_executable("codex") else {
        return skip_or_fail("codex", "no codex executable on PATH");
    };
    let stub = Stub::start().unwrap();
    stub.add_rule(Rule::new(
        When::default().api(Api::Responses).fresh_contains(PROMPT),
        Reply::text(CODEX_REPLY),
    ));
    let sb = Sandbox::new();
    write_codex_config(&sb, &stub);
    let mut cmd = command(&sb, &exe, &stub);
    cmd.args(["exec", "--skip-git-repo-check", PROMPT]);
    let o = run(cmd);
    let why = report(&o, &stub);
    assert_eq!(o.code, Some(0), "{why}");
    assert!(o.stdout.contains(CODEX_REPLY), "{why}");
    assert!(
        stub.records().iter().any(|r| r.rule.is_some()),
        "no request reached a rule\n{why}"
    );
    show_records(&stub);
    let unknown: Vec<_> = stub
        .proxy_hits()
        .into_iter()
        .filter(|h| !CODEX_KNOWN_HOSTS.contains(&h.target.as_str()))
        .collect();
    assert!(
        unknown.is_empty(),
        "a destination Codex did not use before: {unknown:?}\n{why}"
    );
}

/// A tool call and its result: the stub answers the first request with a call,
/// and the second request must carry the result back, which only happens if
/// the agent accepted the call as the stub worded it.
#[test]
fn real_claude_takes_a_scripted_tool_call_and_sends_back_its_result() {
    let Some(exe) = find_executable("claude") else {
        return skip_or_fail("claude", "no claude executable on PATH");
    };
    let stub = Stub::start().unwrap();
    let sb = Sandbox::new();
    std::fs::write(
        sb.work().join("note.txt"),
        "synthetic file for the tool call",
    )
    .unwrap();
    let file = sb.work().join("note.txt").to_string_lossy().into_owned();
    stub.add_rule(Rule::new(
        When::default()
            .api(Api::Messages)
            .fresh_contains(PROMPT)
            .fresh_tool_result(false),
        Reply::text("reading").and_tool("Read", json!({"file_path": file})),
    ));
    stub.add_rule(Rule::new(
        When::default()
            .api(Api::Messages)
            .fresh_tool_result(true)
            // What the tool read: a tool that failed would send a result too.
            .fresh_contains("synthetic file for the tool call"),
        Reply::text("after-the-tool"),
    ));
    let work_key = sb.work().to_string_lossy().replace('\\', "/");
    std::fs::write(
        sb.claude_home().join(".claude.json"),
        json!({"hasCompletedOnboarding": true,
               "projects": {work_key: {"hasTrustDialogAccepted": true}}})
        .to_string(),
    )
    .unwrap();
    let mut cmd = command(&sb, &exe, &stub);
    cmd.env("ANTHROPIC_BASE_URL", stub.anthropic_base_url())
        .env("ANTHROPIC_AUTH_TOKEN", "dummy-token-for-the-stub")
        .env("DISABLE_AUTOUPDATER", "1")
        .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
        .env("CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL", "1")
        .args(["-p", PROMPT]);
    let o = run(cmd);
    let why = report(&o, &stub);
    show_records(&stub);
    assert_eq!(o.code, Some(0), "{why}");
    assert!(o.stdout.contains("after-the-tool"), "{why}");
    assert!(
        stub.records().iter().any(|r| r.fresh_has_tool_result),
        "the second request carried no tool result\n{why}"
    );
}

#[test]
fn real_codex_takes_a_scripted_function_call_and_sends_back_its_output() {
    let Some(exe) = find_executable("codex") else {
        return skip_or_fail("codex", "no codex executable on PATH");
    };
    let stub = Stub::start().unwrap();
    stub.add_rule(Rule::new(
        When::default()
            .api(Api::Responses)
            .fresh_contains(PROMPT)
            .fresh_tool_result(false),
        Reply::tool("exec_command", json!({"cmd": "echo e2e-tool-ran"})),
    ));
    stub.add_rule(Rule::new(
        When::default()
            .api(Api::Responses)
            .fresh_tool_result(true)
            // What the command printed: one that found no shell on the world's
            // `PATH` (the system's directories only) would send output too.
            .fresh_contains("e2e-tool-ran"),
        Reply::text("after-the-tool"),
    ));
    let sb = Sandbox::new();
    write_codex_config(&sb, &stub);
    let mut cmd = command(&sb, &exe, &stub);
    cmd.args(["exec", "--skip-git-repo-check", PROMPT]);
    let o = run(cmd);
    let why = report(&o, &stub);
    show_records(&stub);
    assert_eq!(o.code, Some(0), "{why}");
    assert!(o.stdout.contains("after-the-tool"), "{why}");
    assert!(
        stub.records().iter().any(|r| r.fresh_has_tool_result),
        "the second request carried no tool output\n{why}"
    );
}
