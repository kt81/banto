//! One turn of the real Claude and the real Codex against the stand-in model,
//! without banto: the agents alone, in a throwaway home, prompt on the command
//! line (`claude -p`, `codex exec`).
//!
//! This is the check that the stub speaks what the agents expect and that the
//! preparation (onboarding, trust, provider) is enough for them to start. It
//! is also where an upstream release that stops talking to the stub is seen
//! first. The environment is built here from an allowlist; the harness's own
//! builder (which also refuses paths inside an agent's real home) replaces it
//! when the first scenario lands.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::json;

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
fn skip_or_fail(agent: &str, reason: &str) {
    let required = std::env::var("BANTO_E2E_REQUIRE").unwrap_or_default();
    if required.split(',').any(|r| r.trim() == agent) {
        panic!("{agent} is required (BANTO_E2E_REQUIRE) but: {reason}");
    }
    eprintln!("skipped: {agent}: {reason}");
}

/// The first `name` on `PATH` that is a real executable. On Windows only
/// `.exe`: an npm wrapper (`.cmd`) starts the agent through another process,
/// so the pid banto records would not be the agent's.
fn find_executable(name: &str) -> Option<PathBuf> {
    let file = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(&file))
        .find(|p| p.is_file())
}

/// Parent variables the agents need just to start. Everything else, above
/// all `BANTO_*`, `CLAUDE*` and `CODEX_*` of the session this runs in, is
/// left behind: a pane's environment points at the operator's real database.
const PASSED_THROUGH: &[&str] = &[
    "PATH",
    "PATHEXT",
    "SystemRoot",
    "SYSTEMROOT",
    "windir",
    "COMSPEC",
    "SystemDrive",
    "ProgramFiles",
    "ProgramFiles(x86)",
    "ProgramW6432",
    "ProgramData",
    "PROCESSOR_ARCHITECTURE",
    "NUMBER_OF_PROCESSORS",
    "OS",
    // Where Claude finds Git Bash on Windows, when it is not on a default path.
    "CLAUDE_CODE_GIT_BASH_PATH",
    "LANG",
    "LC_ALL",
    "TERM",
];

struct Sandbox {
    _dir: tempfile::TempDir,
    /// What `HOME`, `USERPROFILE`, `APPDATA`, `LOCALAPPDATA` and the temp
    /// variables point at, so nothing the agent writes outside its own home
    /// reaches the operator's.
    fake_home: PathBuf,
    agent_home: PathBuf,
    work: PathBuf,
}

impl Sandbox {
    /// Under the target directory, not the system temp: Codex warns about a
    /// `CODEX_HOME` in temp.
    fn new(agent_home_name: &str) -> Self {
        let dir = tempfile::Builder::new()
            .prefix("e2e-")
            .tempdir_in(env!("CARGO_TARGET_TMPDIR"))
            .unwrap();
        let root = dir.path().to_path_buf();
        let (fake_home, agent_home, work) = (
            root.join("home"),
            root.join(agent_home_name),
            root.join("work"),
        );
        for d in [&fake_home, &agent_home, &work] {
            std::fs::create_dir_all(d).unwrap();
        }
        Self {
            _dir: dir,
            fake_home,
            agent_home,
            work,
        }
    }

    fn command(&self, exe: &Path, stub: &Stub) -> Command {
        let mut cmd = Command::new(exe);
        cmd.env_clear().current_dir(&self.work).stdin(Stdio::null());
        for key in PASSED_THROUGH {
            if let Some(v) = std::env::var_os(key) {
                cmd.env(key, v);
            }
        }
        for key in [
            "HOME",
            "USERPROFILE",
            "APPDATA",
            "LOCALAPPDATA",
            "TEMP",
            "TMP",
            "TMPDIR",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_CACHE_HOME",
        ] {
            cmd.env(key, &self.fake_home);
        }
        // Anything that honours a proxy goes to the stub's refusing one, which
        // records the destination; the stub itself is reached directly.
        let proxy = stub.proxy_url();
        for key in ["HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy"] {
            cmd.env(key, &proxy);
        }
        cmd.env("NO_PROXY", "127.0.0.1,localhost");
        cmd
    }
}

struct Outcome {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

/// Runs to the end or to `TURN_LIMIT`, then stops the process it started (by
/// its handle, which is its pid).
fn run(mut cmd: Command) -> Outcome {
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

fn write_codex_config(sb: &Sandbox, stub: &Stub) {
    let windows_sandbox = if cfg!(windows) {
        // Without it a sandbox dialog follows the first turn (measured once).
        "[windows]\nsandbox = \"unelevated\"\n"
    } else {
        ""
    };
    std::fs::write(
        sb.agent_home.join("config.toml"),
        format!(
            "model = \"stub-model\"\nmodel_provider = \"stub\"\n\n\
             [model_providers.stub]\nname = \"Stub\"\nbase_url = \"{}\"\nwire_api = \"responses\"\n\n{windows_sandbox}",
            stub.openai_base_url()
        ),
    )
    .unwrap();
}

fn report(o: &Outcome, stub: &Stub) -> String {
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
    let sb = Sandbox::new("claude-home");
    // Slash-separated: Claude compares the project key as written, and a
    // backslash key did not clear the trust dialog on Windows.
    let work_key = sb.work.to_string_lossy().replace('\\', "/");
    std::fs::write(
        sb.agent_home.join(".claude.json"),
        json!({"hasCompletedOnboarding": true,
               "projects": {work_key: {"hasTrustDialogAccepted": true}}})
        .to_string(),
    )
    .unwrap();
    let mut cmd = sb.command(&exe, &stub);
    cmd.env("CLAUDE_CONFIG_DIR", &sb.agent_home)
        .env("ANTHROPIC_BASE_URL", stub.anthropic_base_url())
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
    let sb = Sandbox::new("codex-home");
    write_codex_config(&sb, &stub);
    let mut cmd = sb.command(&exe, &stub);
    cmd.env("CODEX_HOME", &sb.agent_home)
        .args(["exec", "--skip-git-repo-check", PROMPT]);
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
    let sb = Sandbox::new("claude-home");
    std::fs::write(sb.work.join("note.txt"), "synthetic file for the tool call").unwrap();
    let file = sb.work.join("note.txt").to_string_lossy().into_owned();
    stub.add_rule(Rule::new(
        When::default()
            .api(Api::Messages)
            .fresh_contains(PROMPT)
            .fresh_tool_result(false),
        Reply::text("reading").and_tool("Read", json!({"file_path": file})),
    ));
    stub.add_rule(Rule::new(
        When::default().api(Api::Messages).fresh_tool_result(true),
        Reply::text("after-the-tool"),
    ));
    let work_key = sb.work.to_string_lossy().replace('\\', "/");
    std::fs::write(
        sb.agent_home.join(".claude.json"),
        json!({"hasCompletedOnboarding": true,
               "projects": {work_key: {"hasTrustDialogAccepted": true}}})
        .to_string(),
    )
    .unwrap();
    let mut cmd = sb.command(&exe, &stub);
    cmd.env("CLAUDE_CONFIG_DIR", &sb.agent_home)
        .env("ANTHROPIC_BASE_URL", stub.anthropic_base_url())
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
        When::default().api(Api::Responses).fresh_tool_result(true),
        Reply::text("after-the-tool"),
    ));
    let sb = Sandbox::new("codex-home");
    write_codex_config(&sb, &stub);
    let mut cmd = sb.command(&exe, &stub);
    cmd.env("CODEX_HOME", &sb.agent_home)
        .args(["exec", "--skip-git-repo-check", PROMPT]);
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
