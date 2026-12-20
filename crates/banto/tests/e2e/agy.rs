//! The real agy in a scenario's world, talking to the stub: its executable inside
//! the world, the files that keep its first-run pages away, the environment that
//! sends it to the stub, `banto agy install`, and a conversation made by one turn
//! of it, for a scenario to form a brigade from.
//!
//! agy has no variable that moves its home (`~/.gemini`), so a world holds it only
//! where the world's `HOME` is enough ([`crate::env::AGY_FOLLOWS_HOME`]: macOS and
//! Linux). It starts from a path a variable names ([`EXE_VAR`]) and never from
//! `PATH`, and from a copy inside the world: agy writes next to its executable
//! (`.update_test<digits>`), and a copy is the one thing it may write beside.
//!
//! Nothing here answers an approval screen. agy asks before it runs a shell
//! command and for nothing the scenarios use, so a screen that asks is a scenario
//! that reached for a tool it should not: red (`refuse_approval`).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use banto_core::model::SessionId;
use banto_io::agy_home::AgyHome;
use banto_io::provider::SessionProvider;
use banto_io::provider::agy::AgyProvider;
use serde_json::json;

use crate::driver::Ui;
use crate::env::{AGY_FOLLOWS_HOME, Sandbox};
use crate::real_agents::skip_or_fail;
use crate::stub::Stub;

/// The variable that names the agy executable. The only way a scenario finds one.
pub const EXE_VAR: &str = "BANTO_E2E_AGY";

/// What agy shows on the line that asks before a tool runs. A screen with it is
/// an approval question (measured with agy 1.6.1: `> 1. Yes` is the first answer).
const APPROVAL: &str = "> 1. Yes";

/// How long agy gets to start and show its input, and to answer one turn.
const START_LIMIT: Duration = Duration::from_secs(60);
const TURN_LIMIT: Duration = Duration::from_secs(60);

/// The first line banto gives an agy Worker in its launch (`launch::AGY_WORKER_FIRST_PROMPT`),
/// typed into agy by `-i`: its first turn, in which the hook hands over the briefing.
pub const WORKER_FIRST_PROMPT: &str = "Check your banto briefing and wait for work.";

/// The first line of an agy Planner (`launch::AGY_PLANNER_FIRST_PROMPT`): the one
/// line in the Planner's history that no other member of a brigade has.
pub const PLANNER_FIRST_PROMPT: &str =
    "Read the request file named in your banto briefing, then start planning.";

/// The first line of an agy Goinkyo (`launch::AGY_GOINKYO_FIRST_PROMPT`).
pub const GOINKYO_FIRST_PROMPT: &str =
    "Read the request file named in your banto briefing, then answer it.";

/// What banto's own rows say of the members, printed when the scenario fails.
pub struct MembersTrail<'a>(pub &'a crate::brigade::Brigade);

impl Drop for MembersTrail<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!(
                "--- the members' rows ---\n{}",
                self.0.describe_agy_members()
            );
        }
    }
}

/// What a scenario may see of agy's own connections: agy reaches for a telemetry
/// host and its updater whatever the scenario does, and the refusing proxy answers
/// them (measured: `play.googleapis.com`, `www.gstatic.com`, the updater). What it
/// must not reach is the model API itself, which would mean its base URL was not
/// the stand-in's.
pub fn refuse_model_api_hits(stub: &Stub) {
    let hits = stub.proxy_hits();
    println!(
        "agy's own connections the proxy refused: {} ({:?})",
        hits.len(),
        {
            let mut hosts: Vec<String> = hits.iter().map(|hit| hit.target.clone()).collect();
            hosts.sort();
            hosts.dedup();
            hosts
        }
    );
    for hit in &hits {
        assert!(
            !hit.target.contains("generativelanguage") && !hit.target.contains("aiplatform"),
            "agy went to the model API itself: {hit:?}"
        );
    }
}

/// Prints what the stub took when the scenario fails, and only then: one line a
/// request, with what each was answered (a label of the scripted reply) and which
/// watched markers it carried. No request text, because a CI log is public; the
/// reply text is the scenario's own. Declare it right after the stub.
pub struct Trail<'a>(pub &'a Stub);

impl Drop for Trail<'_> {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            return;
        }
        eprintln!("--- the stub's requests ---");
        for r in self.0.records() {
            eprintln!(
                "#{} {} {} {:?} {}B tools={} fresh_tool_result={} rule={:?} answered={} markers={:?}",
                r.n,
                r.method,
                r.path,
                r.kind,
                r.body_len,
                r.tools.len(),
                r.fresh_has_tool_result,
                r.rule,
                r.answered,
                r.any_markers,
            );
        }
        eprintln!("proxy hits: {:?}", self.0.proxy_hits());
        eprintln!("--- end of the stub's requests ---");
    }
}

/// The agy executable the variable names, or `None` after saying the scenario is
/// skipped (a failure where `BANTO_E2E_REQUIRE` names agy).
pub fn find() -> Option<PathBuf> {
    if !AGY_FOLLOWS_HOME {
        skip_or_fail(
            "agy",
            "on this OS nothing set in a world moves agy's home, so it would read the operator's own",
        );
        return None;
    }
    let Some(path) = std::env::var_os(EXE_VAR).map(PathBuf::from) else {
        skip_or_fail("agy", &format!("{EXE_VAR} names no agy executable"));
        return None;
    };
    if !path.is_file() {
        skip_or_fail(
            "agy",
            &format!("{EXE_VAR} names {}, which is no file", path.display()),
        );
        return None;
    }
    Some(path)
}

/// Makes the world hold agy: the executable copied in, the first-run pages
/// and the workspace trust seeded, the key and the address of the stub, and
/// the refusing proxy for everything else agy reaches for. Returns the copy.
pub fn prepare(sandbox: &mut Sandbox, stub: &Stub, exe: &Path) -> PathBuf {
    if !AGY_FOLLOWS_HOME {
        panic!("agy is not run in a world on this OS");
    }
    let dir = sandbox.root().join("agy-bin");
    std::fs::create_dir_all(&dir).expect("create the folder agy's copy goes in");
    let copy = dir.join("agy");
    std::fs::copy(exe, &copy).expect("copy agy into the world");

    let state = sandbox.home().join(".gemini").join("antigravity-cli");
    // The three flags agy itself wrote at the end of its first run (measured with
    // agy 1.6.1 on macOS: with this file the first-run pages stayed away 3 times
    // in 3, and no key in `settings.json` was needed for that). The terms screen
    // is not passed by a scenario: it is skipped, so a green run says nothing
    // about it.
    write_json(
        &state.join("cache").join("onboarding.json"),
        &json!({
            "consumerOnboardingComplete": true,
            "enterpriseOnboardingComplete": false,
            "onboardingComplete": true,
        }),
    );
    let work = sandbox.work();
    let mut trusted = vec![work.display().to_string()];
    if let Ok(real) = work.canonicalize() {
        let real = real.display().to_string();
        if !trusted.contains(&real) {
            trusted.push(real);
        }
    }
    write_json(
        &state.join("settings.json"),
        &json!({"modelProvider": "gemini", "trustedWorkspaces": trusted}),
    );

    // API-key mode against the stub: the key is not one, and no sign-in is made.
    sandbox.set_var("GEMINI_API_KEY", "dummy-key-for-the-stub");
    sandbox.set_var("GOOGLE_GEMINI_BASE_URL", stub.gemini_base_url());
    sandbox.route_through_proxy(&stub.proxy_url());
    copy
}

/// The folders agy's `settings.json` trusts from now on, and no others, with the
/// canonical spelling of each beside it (a temporary directory may be a link).
/// agy reads the file when it starts, so a pane opened after this one sees it. The
/// rest of the file is left as it is.
pub fn set_trusted(sandbox: &Sandbox, folders: &[&Path]) {
    let file = sandbox
        .home()
        .join(".gemini")
        .join("antigravity-cli")
        .join("settings.json");
    let mut settings: serde_json::Value = std::fs::read_to_string(&file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| json!({}));
    let mut trusted: Vec<String> = Vec::new();
    for folder in folders {
        let mut spellings = vec![folder.display().to_string()];
        if let Ok(real) = folder.canonicalize() {
            spellings.push(real.display().to_string());
        }
        for spelling in spellings {
            if !trusted.contains(&spelling) {
                trusted.push(spelling);
            }
        }
    }
    settings["trustedWorkspaces"] = json!(trusted);
    write_json(&file, &settings);
}

fn write_json(path: &Path, value: &serde_json::Value) {
    std::fs::create_dir_all(path.parent().expect("a file has a folder"))
        .expect("create the folder of agy's file");
    std::fs::write(path, serde_json::to_string_pretty(value).unwrap())
        .unwrap_or_else(|error| panic!("cannot write {}: {error}", path.display()));
}

/// `banto agy <action>` in the world, with the world's configuration and
/// environment, and its output. The only place a scenario writes inside the
/// world's `~/.gemini`: by banto's own command, never by hand.
fn banto_agy(sandbox: &Sandbox, action: &str) -> (Option<i32>, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_banto"))
        .env_clear()
        .envs(sandbox.vars())
        .args(sandbox.banto_args())
        .args(["agy", action])
        .current_dir(sandbox.work())
        .output()
        .expect("run banto agy");
    (
        output.status.code(),
        format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ),
    )
}

/// What the operator does once by hand (`banto agy install`) and then looks at
/// (`banto agy check`), in the world. Both must end well: a scenario that goes
/// on with agy unregistered would fail much later and say less.
pub fn install(sandbox: &Sandbox) {
    for action in ["install", "check"] {
        let (code, said) = banto_agy(sandbox, action);
        println!("$ banto agy {action}: exit {code:?}\n{said}");
        assert_eq!(code, Some(0), "banto agy {action} failed:\n{said}");
    }
}

/// Fails when the screen asks before running a tool. Nothing here answers it.
pub fn refuse_approval(screen: &str, what: &str) {
    assert!(
        !screen.contains(APPROVAL),
        "agy asked for approval while {what}; a scenario never answers it, so it reached for a tool it must not\n\
         --- screen ---\n{screen}\n--- end of screen ---"
    );
}

/// What the operator does when they take agy away again: `banto agy uninstall`, and
/// then `banto agy check`, which must say the install is gone and exit with a
/// failure. The mirror of [`install`].
pub fn uninstall(sandbox: &Sandbox) {
    let (code, said) = banto_agy(sandbox, "uninstall");
    println!("$ banto agy uninstall: exit {code:?}\n{said}");
    assert_eq!(code, Some(0), "banto agy uninstall failed:\n{said}");
    let (code, said) = banto_agy(sandbox, "check");
    println!("$ banto agy check (after uninstall): exit {code:?}\n{said}");
    assert_ne!(code, Some(0), "banto agy check still says ready:\n{said}");
    assert!(
        said.contains("Not ready"),
        "banto agy check does not say what is missing:\n{said}"
    );
}

/// `banto list --json` in the world, as a program reads it: the sessions' rows.
pub fn listed(sandbox: &Sandbox) -> Vec<serde_json::Value> {
    let output = Command::new(env!("CARGO_BIN_EXE_banto"))
        .env_clear()
        .envs(sandbox.vars())
        .args(sandbox.banto_args())
        .args(["list", "--json"])
        .current_dir(sandbox.work())
        .output()
        .expect("run banto list --json");
    let text = String::from_utf8_lossy(&output.stdout);
    let document: serde_json::Value = serde_json::from_str(&text).unwrap_or_else(|error| {
        panic!(
            "banto list --json: {error}\nexit {:?}\nstdout: {text}\nstderr: {}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        )
    });
    document["sessions"]
        .as_array()
        .expect("sessions is a list")
        .clone()
}

/// The `activity` the list gives `session` now (`alive`, `busy`, `waiting`, `today`,
/// `week`, `older`), or `None` while the list has no such row.
pub fn activity_of(sandbox: &Sandbox, session: &SessionId) -> Option<String> {
    listed(sandbox)
        .into_iter()
        .find(|row| row["id"] == session.0.as_str())
        .and_then(|row| row["activity"].as_str().map(str::to_string))
}

/// Whether the list reads the conversation as open now: any activity of a process,
/// as opposed to the ones that count the time since it was last touched.
pub fn is_open(activity: &str) -> bool {
    matches!(activity, "alive" | "busy" | "waiting")
}

/// `kill -9` of every process whose command line holds `agy`'s path: the copy a
/// world owns is the only agy that has that path, so nothing else is reached.
pub fn kill_9(agy: &Path) {
    let status = Command::new("pkill")
        .args(["-9", "-f"])
        .arg(agy)
        .status()
        .expect("run pkill");
    println!("pkill -9 -f {}: {status}", agy.display());
}

/// One turn of agy itself in the world's work folder: it is started in a PTY,
/// `prompt` is typed into its input, and the turn must show `reply`. Returns the
/// conversation it left, as banto's own reader of agy's index finds it.
pub fn session_from_one_turn(
    sandbox: &Sandbox,
    agy: &Path,
    stub: &Stub,
    prompt: &str,
    reply: &str,
) -> SessionId {
    open_conversation(sandbox, agy, stub, prompt, reply).1
}

/// [`session_from_one_turn`] that leaves agy open: the PTY it runs in, and the
/// conversation. Dropping the PTY ends agy.
pub fn open_conversation(
    sandbox: &Sandbox,
    agy: &Path,
    stub: &Stub,
    prompt: &str,
    reply: &str,
) -> (Ui, SessionId) {
    open_conversation_in(sandbox, &sandbox.work(), agy, stub, prompt, reply)
}

/// [`open_conversation`] in `folder`, which agy must trust ([`set_trusted`]) or it
/// asks about it before taking a line. The index must hold no other conversation
/// yet: the one this leaves is found as the only one.
pub fn open_conversation_in(
    sandbox: &Sandbox,
    folder: &Path,
    agy: &Path,
    stub: &Stub,
    prompt: &str,
    reply: &str,
) -> (Ui, SessionId) {
    let env = sandbox.child_env();
    let argv = vec![agy.display().to_string()];
    let mut ui = Ui::start_with(&argv, folder, &env.set, &env.remove_refs());
    ui.wait_for_within(START_LIMIT, "agy's input", |screen| {
        refuse_approval(screen, "starting");
        screen.contains('>')
    });
    // Seconds after the first draw, the input is still being set up; characters
    // typed into it before are lost (measured with agy 1.6.1).
    ui.pump_for(Duration::from_secs(3));
    ui.type_line(prompt);
    ui.wait_for_within(TURN_LIMIT, "agy's reply to the first line", |screen| {
        refuse_approval(screen, "answering the first line");
        screen.contains(reply)
    });
    // The index row is written some time after the reply is on the screen.
    ui.pump_for(Duration::from_secs(3));
    let provider = AgyProvider::new(AgyHome::in_gemini_home(&sandbox.home().join(".gemini")));
    let deadline = Instant::now() + TURN_LIMIT;
    loop {
        let sessions = provider.discover().unwrap_or_default();
        match sessions.as_slice() {
            [one] => return (ui, one.id.clone()),
            [] if Instant::now() < deadline => ui.pump_for(Duration::from_millis(500)),
            other => panic!(
                "one turn left {} conversations in agy's index\n{}\nstub: {}",
                other.len(),
                ui.text(),
                stub.describe_unscripted()
            ),
        }
    }
}
