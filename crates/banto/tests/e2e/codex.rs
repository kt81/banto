//! The real Codex in a scenario's world, talking to the stub: its config and the
//! world's environment, and a session made by one turn of it, for a scenario to
//! form a brigade from. The `CODEX_HOME` holds no hook trust record, so banto
//! meets this Codex as the operator meets one the first time.

use std::path::{Path, PathBuf};

use banto_core::model::SessionId;
use banto_io::codex_home::CodexHome;
use banto_io::provider::SessionProvider;
use banto_io::provider::codex::CodexProvider;

use crate::env::Sandbox;
use crate::real_agents::{command, find_executable, report, run, skip_or_fail};
use crate::stub::{ProxyHit, Stub};

/// The Codex executable on this process's `PATH`, or `None` after saying it is
/// skipped (a failure where `BANTO_E2E_REQUIRE` names it).
pub fn find() -> Option<PathBuf> {
    let found = find_executable("codex");
    if found.is_none() {
        skip_or_fail("codex", "no codex executable on PATH");
    }
    found
}

/// Points Codex at the stub as its only model provider, and everything that
/// honours a proxy at the stub's refusing one. banto hands its own environment
/// to its panes, so this reaches the Codex a brigade starts as well.
pub fn prepare(sandbox: &mut Sandbox, stub: &Stub) {
    let windows_sandbox = if cfg!(windows) {
        // Without it a sandbox dialog follows the first turn (measured once).
        "[windows]\nsandbox = \"unelevated\"\n"
    } else {
        ""
    };
    std::fs::write(
        sandbox.codex_home().join("config.toml"),
        format!(
            "model = \"stub-model\"\nmodel_provider = \"stub\"\n\n\
             [model_providers.stub]\nname = \"Stub\"\nbase_url = \"{}\"\nwire_api = \"responses\"\n\n{windows_sandbox}",
            stub.openai_base_url()
        ),
    )
    .expect("write Codex's config.toml");
    sandbox.route_through_proxy(&stub.proxy_url());
}

/// One turn of `codex exec <prompt>` in the world's work folder, and the session
/// it left, as banto's own reader of a `CODEX_HOME` finds it. The turn must print
/// `reply`, which the scenario scripted.
pub fn session_from_one_turn(
    sandbox: &Sandbox,
    codex: &Path,
    stub: &Stub,
    prompt: &str,
    reply: &str,
) -> SessionId {
    let mut turn = command(sandbox, codex);
    turn.args(["exec", "--skip-git-repo-check", prompt]);
    let outcome = run(turn);
    let why = report(&outcome, stub);
    assert_eq!(outcome.code, Some(0), "{why}");
    assert!(outcome.stdout.contains(reply), "{why}");
    let sessions = CodexProvider::new(CodexHome::new(sandbox.codex_home()))
        .discover()
        .expect("read the world's CODEX_HOME");
    assert_eq!(
        sessions.len(),
        1,
        "one turn left {} sessions\n{why}",
        sessions.len()
    );
    sessions[0].id.clone()
}

/// Hosts Codex 0.178.0 reaches for without logging in, besides the stub
/// (measured 2026-12-19 through the refusing proxy: update/feature lookups).
/// Refused, so a turn ends fine; a host not in this list is a new thing a
/// release started doing, and worth a look because CI egress is public.
const KNOWN_HOSTS: &[&str] = &[
    "github.com:443",
    "api.github.com:443",
    "raw.githubusercontent.com:443",
    "chatgpt.com:443",
    "ab.chatgpt.com:443",
];

/// The proxy's hits whose destination is not in [`KNOWN_HOSTS`].
pub fn unknown_hosts(stub: &Stub) -> Vec<ProxyHit> {
    stub.proxy_hits()
        .into_iter()
        .filter(|hit| !KNOWN_HOSTS.contains(&hit.target.as_str()))
        .collect()
}
