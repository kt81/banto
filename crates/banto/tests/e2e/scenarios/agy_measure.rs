//! MEASUREMENT ONLY, on the `e2e/agy-measure` branch, never on main: the real agy in a
//! banto pane, against the stub the workflow's script (`.github/agy-measure/measure.py`)
//! serves on the runner's loopback. It records screens and the list, and asserts only at
//! the end, so that one run says as much as it can about where a step stopped.
//!
//! agy has no setting that moves its home, so this runs in the runner's own home (a
//! disposable one), and it refuses to start anywhere else.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};

use crate::driver::{Key, Ui};
use crate::env::Sandbox;
use crate::panes;

const REPLY: &str = "stub-agy-turn-ok";

fn need(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
}

struct Notes(PathBuf);

impl Notes {
    fn say(&self, text: &str) {
        eprintln!("{text}");
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.0)
            .expect("open the notes file");
        writeln!(file, "{text}").expect("write the notes file");
    }

    fn screen(&self, label: &str, ui: &Ui) {
        self.say(&format!(
            "--- screen: {label} ---\n{}\n--- end ---",
            ui.text()
        ));
    }
}

fn stub_requests(out: &Path) -> usize {
    std::fs::read_to_string(out.join("stub.jsonl"))
        .map(|text| {
            text.lines()
                .filter(|line| line.contains("\"method\""))
                .count()
        })
        .unwrap_or(0)
}

/// agy's `settings.json` in the runner's home: the provider (the documented way to turn the
/// API-key mode on) and the folder trusted, so that no trust question stands in the way.
fn prepare_settings(work: &Path) {
    let home = PathBuf::from(if cfg!(windows) {
        need("USERPROFILE")
    } else {
        need("HOME")
    });
    let file = home
        .join(".gemini")
        .join("antigravity-cli")
        .join("settings.json");
    let mut settings: Value = std::fs::read_to_string(&file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| json!({}));
    let mut trusted = vec![work.display().to_string()];
    if let Ok(real) = work.canonicalize() {
        trusted.push(real.display().to_string());
    }
    settings["modelProvider"] = json!("gemini");
    settings["trustedWorkspaces"] = json!(trusted);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, serde_json::to_string_pretty(&settings).unwrap()).unwrap();
}

#[test]
#[ignore = "measurement on a GitHub runner only"]
fn agy_in_a_pane_takes_one_turn_against_the_stub() {
    assert!(
        std::env::var("GITHUB_ACTIONS").as_deref() == Ok("true")
            && std::env::var("RUNNER_ENVIRONMENT").as_deref() == Ok("github-hosted"),
        "refusing: this measurement runs only on a GitHub-hosted runner"
    );
    let out = PathBuf::from(need("BANTO_AGY_MEASURE_OUT"));
    let (stub_port, proxy_port) = (need("BANTO_AGY_STUB_PORT"), need("BANTO_AGY_PROXY_PORT"));
    let agy = need("BANTO_AGY_BIN");
    let notes = Notes(out.join("banto-pane.txt"));

    let sandbox = Sandbox::new();
    sandbox.configure(|config| {
        config.insert("agents".into(), toml::Value::String("agy".into()));
        let binaries = config
            .get_mut("agent_binaries")
            .and_then(toml::Value::as_table_mut)
            .expect("the world's config has agent_binaries");
        binaries.insert("agy".into(), toml::Value::String(agy.clone()));
    });
    prepare_settings(&sandbox.work());

    // The world's variables, except that the home is the runner's own: agy takes its home
    // from the environment, banto from the system, and only the runner's is the same place
    // for both on Windows.
    let env = sandbox.child_env();
    let mut set: Vec<(String, String)> = env.set.clone();
    for name in ["HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA"] {
        if let Ok(value) = std::env::var(name) {
            set.retain(|(have, _)| !have.eq_ignore_ascii_case(name));
            set.push((name.to_string(), value));
        }
    }
    let proxy = format!("http://127.0.0.1:{proxy_port}");
    for (name, value) in [
        ("GEMINI_API_KEY", "dummy-key-for-the-stub".to_string()),
        (
            "GOOGLE_GEMINI_BASE_URL",
            format!("http://127.0.0.1:{stub_port}"),
        ),
        ("HTTP_PROXY", proxy.clone()),
        ("HTTPS_PROXY", proxy.clone()),
        ("http_proxy", proxy.clone()),
        ("https_proxy", proxy),
        ("NO_PROXY", "127.0.0.1,localhost".to_string()),
    ] {
        set.push((name.to_string(), value));
    }
    let mut argv = vec![env!("CARGO_BIN_EXE_banto").to_string()];
    argv.extend(sandbox.banto_args());

    let mut ui = Ui::start_with(&argv, &sandbox.work(), &set, &env.remove_refs());
    let listed = ui.wait_soft(Duration::from_secs(40), |s| s.contains("Enter open"));
    notes.say(&format!("the list came up: {listed}"));
    notes.screen("list", &ui);

    ui.tap(Key::Char('n'));
    ui.pump_for(Duration::from_secs(2));
    notes.screen("after n", &ui);
    ui.tap_text(&sandbox.work().display().to_string());
    ui.pump_for(Duration::from_secs(1));
    notes.screen("cwd typed", &ui);
    ui.tap(Key::Char('\r'));
    ui.pump_for(Duration::from_secs(15));
    notes.screen("agy launched", &ui);
    notes.say(&format!("pane log: {:?}", panes::kinds(&sandbox)));

    // agy's first-run questions (colour scheme, then the terms) stand in front of the
    // prompt, and a runner's home has never answered them. The terms page has a checkbox
    // row and a button row: Enter on the checkbox toggles it, Down moves to the buttons
    // with the cursor on Previous, which goes back. The way to Done is found by trying keys
    // in turn, writing down what each did.
    let way_to_done: [(&str, Key); 3] = [
        ("Right", Key::Seq(b"\x1b[C")),
        ("Tab", Key::Char('\t')),
        ("Down", Key::Seq(b"\x1b[B")),
    ];
    let mut tried = 0;
    for round in 0..16 {
        let screen = ui.text();
        if !screen.contains("Navigate") {
            break;
        }
        let on_buttons = screen.contains("enter Confirm");
        // The focused button loses its brackets and gets a ">" before it.
        let on_done = screen.lines().any(|line| {
            line.contains("Previous") && line.contains("Done") && !line.contains("[Done]")
        });
        if screen.contains("color scheme") {
            notes.say(&format!("onboarding {round}: colour scheme, Enter"));
            ui.tap(Key::Char('\r'));
        } else if on_buttons && on_done {
            notes.say(&format!("onboarding {round}: cursor on Done, Enter"));
            ui.tap(Key::Char('\r'));
        } else if on_buttons {
            let (name, key) = way_to_done[tried % way_to_done.len()];
            tried += 1;
            notes.say(&format!("onboarding {round}: on the buttons, {name}"));
            ui.tap(key);
        } else {
            notes.say(&format!("onboarding {round}: terms, Down to the buttons"));
            ui.tap(Key::Seq(b"\x1b[B"));
        }
        ui.pump_for(Duration::from_secs(2));
        notes.screen(&format!("onboarding after round {round}"), &ui);
    }
    notes.say(&format!(
        "onboarding finished: {}",
        !ui.text().contains("Navigate")
    ));

    ui.tap_text("say anything");
    ui.pump_for(Duration::from_secs(1));
    ui.tap(Key::Char('\r'));
    let answered = ui.wait_soft(Duration::from_secs(90), |s| s.contains(REPLY));
    notes.say(&format!(
        "the stub's reply is on screen: {answered}; stub requests: {}",
        stub_requests(&out)
    ));
    ui.pump_for(Duration::from_secs(8));
    notes.screen("after the turn", &ui);

    // banto's own reading of the conversation, outside the UI: the list a script gets.
    let mut list = std::process::Command::new(env!("CARGO_BIN_EXE_banto"));
    list.env_clear().envs(set.iter().cloned());
    list.args(sandbox.banto_args())
        .args(["list", "--json"])
        .current_dir(sandbox.work());
    let output = list.output().expect("run banto list --json");
    notes.say(&format!(
        "banto list --json: exit {:?}, stderr: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr).trim()
    ));
    std::fs::write(out.join("list.json"), &output.stdout).unwrap();
    notes.say(&format!(
        "pane log at the end: {:?}",
        panes::kinds(&sandbox)
    ));

    assert!(answered, "the stub's reply never reached the pane");
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("agy"), "banto list --json has no agy row");
}
