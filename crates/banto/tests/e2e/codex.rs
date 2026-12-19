//! The real Codex in a scenario's world, talking to the stub: its config and the
//! world's environment, a session made by one turn of it, for a scenario to
//! form a brigade from, and the trust step banto asks for first. The
//! `CODEX_HOME` holds no hook trust record, so banto meets this Codex as the
//! operator meets one the first time.

use std::path::{Path, PathBuf};
use std::time::Duration;

use banto_core::model::SessionId;
use banto_io::codex_home::CodexHome;
use banto_io::codex_trust::{HookTrustState, hook_trust_state};
use banto_io::provider::SessionProvider;
use banto_io::provider::codex::CodexProvider;

use crate::driver::{Key, Place, Ui};
use crate::env::Sandbox;
use crate::real_agents::{command, find_executable, report, run, run_within, skip_or_fail};
use crate::stub::{ProxyHit, Stub};

/// The first message banto gives a Codex Worker in its launch's argv
/// (`launch::AgentLaunch`), which is not typed by anything: its first turn, in
/// which the hook hands over the briefing.
pub const WORKER_FIRST_PROMPT: &str = "This pane just started as a brigade member";

/// The model the world's `config.toml` names. Codex shows it on the line under its
/// input box.
pub const MODEL: &str = "stub-model";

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
            "model = \"{MODEL}\"\nmodel_provider = \"stub\"\n\n\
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

/// The first launch's trust step, as the operator takes it: `B` on the list's
/// selected session meets banto's trust modal instead of a Brigade, Enter opens
/// the trust pane (Codex's own startup, `codex_trust::trust_argv`), Codex's
/// "Hooks need review" is answered "Trust all and continue", and the pane is
/// ended with banto's keys (nothing is typed into Codex's input). Ends with the
/// trust in `home`'s config and the keys back on the list, where the next `B`
/// forms the Brigade.
pub fn trust_hook_in_trust_pane(ui: &mut Ui, sandbox: &Sandbox, codex: &Path, home: &CodexHome) {
    // First `B`: banto does not form the Brigade; it asks to open the trust pane.
    const MODAL: &str = "Codex Hook Trust";
    ui.press(
        Place::List,
        Key::Char('B'),
        "banto's Codex hook trust modal",
        |screen| screen.contains(MODAL),
    );

    // Codex draws its input first and the hook review a moment later (measured:
    // 143 ms and 206-268 ms after the pane opened), so a wait for "the review or
    // the input" ends on the input and misses the question. The home has no trust
    // record, so the review is waited for; a Codex that no longer asks fails
    // here, which is the first launch no longer being the one this scenario
    // exercises.
    //
    // A Codex that rejects banto's hook override (an unknown field in it) prints
    // why and exits within a second, and banto drops the pane with it. Where the
    // exit reaches banto in the same pass as the output (Linux and macOS, measured
    // in CI: 0-1 ms apart), the pane's last output is thrown away before a frame
    // shows it, so the words cannot be read from the screen; only on Windows do
    // they get one frame. When this fails, Codex is started again by itself for
    // them ([`codex_words_on_the_override`]).
    const DIALOG: &str = "Hooks need review";
    ui.press_when(
        "banto's Codex hook trust modal",
        |screen| screen.contains(MODAL),
        Key::Enter,
        "Codex's hook review, or the end of the trust pane",
        |screen| screen.contains(DIALOG) || screen.contains("session ended:"),
    );
    let screen = ui.text();
    assert!(
        screen.contains(DIALOG),
        "the trust pane ended before Codex asked about the hook.\nbanto said: {}\n{}",
        screen
            .lines()
            .find(|line| line.contains("session ended:"))
            .unwrap_or("(nothing)")
            .trim(),
        codex_words_on_the_override(sandbox, codex)
    );
    // `2` moves the selection to "Trust all and continue"; Enter takes it. The
    // answer is judged by the record banto reads before it forms a Brigade.
    const TRUST_ALL: &str = "\u{203a} 2. Trust all and continue";
    ui.press_when(
        "Codex's hook review",
        |screen| screen.contains(DIALOG),
        Key::Char('2'),
        "the selection on \"Trust all and continue\"",
        |screen| screen.contains(TRUST_ALL),
    );
    ui.press_when(
        "the selection on \"Trust all and continue\"",
        |screen| screen.contains(TRUST_ALL),
        Key::Enter,
        "the review gone and the trust in Codex's config",
        |screen| !screen.contains(DIALOG) && hook_trust_state(home) == HookTrustState::Primed,
    );

    // End the trust pane with banto's keys: the prefix chord, `x`, and Enter on
    // its confirmation, after which the keys are back on the list.
    const PREFIX_ARMED: &str = "prefix: Esc cancel";
    const END_SESSION: &str = "End Session";
    ui.press(
        Place::Pane,
        Key::Ctrl('b'),
        "the prefix chord armed",
        |screen| screen.contains(PREFIX_ARMED),
    );
    ui.press_when(
        "the prefix chord armed",
        |screen| screen.contains(PREFIX_ARMED),
        Key::Char('x'),
        "the end-session confirmation",
        |screen| screen.contains(END_SESSION),
    );
    ui.press_when(
        "the end-session confirmation",
        |screen| screen.contains(END_SESSION),
        Key::Enter,
        "the list with the keys, the trust pane ended",
        |screen| Place::List.shown(screen),
    );
}

/// How long Codex gets, started by itself, to say what it thinks of the
/// override. A config error is a matter of a second; a Codex that accepts it and
/// starts its TUI on a pipe may not come back, which is not an answer either.
const WORDS_LIMIT: Duration = Duration::from_secs(10);

/// The longest stretch of one stream kept for a failure message: a line of
/// Codex's own words, not a dump of whatever else the process wrote.
const WORDS_KEPT: usize = 600;

/// What a Codex that is handed banto's hook override says to it, for the
/// message of a trust pane that ended too early. Not part of the judgement: the
/// scenario has failed already, on banto's own status. Codex runs here as it
/// does in the pane, in the scenario's world (its `CODEX_HOME`, its allow-listed
/// environment, the refusing proxy), but on pipes, since the pane's own output
/// is gone from banto's screen by the time anyone looks.
fn codex_words_on_the_override(sandbox: &Sandbox, codex: &Path) -> String {
    const HOW: &str = "Codex's own words, not read from banto's screen (which may have dropped them): Codex started again by itself with the same -c argument";
    let Some(hook) = banto_hook_override(Path::new(env!("CARGO_BIN_EXE_banto"))) else {
        return format!(
            "{HOW}: not done, because the argument could not be rebuilt from launch.rs"
        );
    };
    let mut cmd = command(sandbox, codex);
    cmd.args(["-c", &hook]);
    let outcome = run_within(cmd, WORDS_LIMIT);
    let ended = match outcome.code {
        Some(code) => format!("exit code {code}"),
        None => format!(
            "(no exit within {} s, so it was stopped)",
            WORDS_LIMIT.as_secs()
        ),
    };
    format!(
        "{HOW}: {ended}\nstdout: {}\nstderr: {}",
        kept(&outcome.stdout),
        kept(&outcome.stderr)
    )
}

/// One stream for a failure message: no control characters but line breaks,
/// the first [`WORDS_KEPT`] characters, and a mark where it was cut.
fn kept(stream: &str) -> String {
    let clean: String = stream
        .trim()
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect();
    if clean.is_empty() {
        return "(nothing)".to_string();
    }
    match clean.char_indices().nth(WORDS_KEPT) {
        Some((at, _)) => format!("{}... (cut)", &clean[..at]),
        None => clean,
    }
}

/// The `-c` argument banto gives the trust pane's Codex
/// (`launch::session_start_hook_override`, which the binary does not export), read
/// from the line of `launch.rs` that holds its format string. A copy of the
/// string written out here would go on passing the day the real one drifted,
/// which is the one case this message is for. `None` when the line is not
/// found in the shape this expects.
fn banto_hook_override(banto: &Path) -> Option<String> {
    const SOURCE: &str = include_str!("../../src/launch.rs");
    let line = SOURCE
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("\"hooks.SessionStart=[{{"))?;
    let format_string = line.strip_prefix('"')?.strip_suffix('"')?;
    let command = format!("{} _hook", banto.to_string_lossy().replace('\\', "/"));
    Some(
        format_string
            .replace("{{", "{")
            .replace("}}", "}")
            .replace("\\\"", "\"")
            .replace("{command}", &command),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_override_is_rebuilt_from_the_line_in_launch_rs() {
        // The field names and values are not pinned: they are what a scenario
        // run against a changed launch.rs is there to see.
        let hook = banto_hook_override(Path::new(r"C:\x\banto.exe")).expect("the line is found");
        assert!(hook.starts_with("hooks.SessionStart=["), "{hook}");
        assert!(hook.contains(r#"command="C:/x/banto.exe _hook""#), "{hook}");
        for left_over in ["{{", "}}", "{command}"] {
            assert!(!hook.contains(left_over), "{left_over} left in {hook}");
        }
    }

    #[test]
    fn a_stream_is_cleaned_and_cut_for_a_message() {
        assert_eq!(kept("  \u{1b}[2Jhi\r\n"), "[2Jhi");
        assert_eq!(kept(""), "(nothing)");
        let long = "x".repeat(WORDS_KEPT + 5);
        assert_eq!(kept(&long), format!("{}... (cut)", "x".repeat(WORDS_KEPT)));
    }
}
