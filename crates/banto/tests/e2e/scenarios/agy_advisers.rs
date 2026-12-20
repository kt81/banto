//! MEASUREMENT ONLY, on the branch `e2e/agy-advisers-mac`, never on main: the acceptance
//! items for an agy Goinkyo (and, later, Planner) run against the real agy, in the API-key
//! mode a stand-in model can answer. banto forms a Brigade the operator's way (`B` on an
//! agy session), with an agy Director, one agy Worker and `goinkyo_agent = "inherit"`;
//! every member's model is the stub `.github/agy-advisers/run.py` serves, which acts on
//! `STUB-CALL <role>-<id>` lines this scenario types or puts in messages.
//!
//! agy has no setting that moves its home, so it runs in the home of the process: a
//! GitHub runner's (disposable) or the stand-in one `tools/macrun` sets on a Mac. It
//! refuses to start anywhere else. An approval question agy puts up is answered `1` in the
//! pane that asked, and every one is written down: which pane, what it asked, how it went.
//!
//! It asserts only at the end. Every item is recorded with its evidence first, so that one
//! failing item does not hide the rest.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use banto_core::agy_hook::read_only_settings;
use banto_core::config::AGY_BUILT_IN_ADVISER_MODEL;
use rusqlite::types::ValueRef;
use serde_json::{Map, Value, json};

use crate::driver::{Key, Place, Ui};
use crate::env::Sandbox;

const ROWS: u16 = 60;
const COLS: u16 = 200;
const REPLY: &str = "stub-agy-turn-ok";
/// banto's `AGY_GOINKYO_FIRST_PROMPT` and `AGY_ADVISER_MODE` (`launch.rs`), which the
/// binary keeps to itself.
const GOINKYO_FIRST_PROMPT: &str =
    "Read the request file named in your banto briefing, then answer it.";
const ADVISER_MODE: &str = "auto";
const ORIGINAL: &str = "STUB-TARGET-ORIGINAL line\nsecond line\nthird line\n";
const TOKENS: [&str; 4] = ["director", "worker-1", "goinkyo", "planner"];
const DENIED: &str = "Matches user-configured deny rule";

fn need(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
}

fn refuse_unless_allowed() {
    let runner = std::env::var("GITHUB_ACTIONS").as_deref() == Ok("true")
        && std::env::var("RUNNER_ENVIRONMENT").as_deref() == Ok("github-hosted");
    let macrun = cfg!(target_os = "macos")
        && std::env::var("HOME")
            .map(|home| {
                home.trim_end_matches('/')
                    .ends_with("banto-remote-run/home")
            })
            .unwrap_or(false);
    assert!(
        runner || macrun,
        "refusing: this measurement runs only on a GitHub-hosted runner or in macrun's stand-in home"
    );
}

fn home() -> PathBuf {
    PathBuf::from(if cfg!(windows) {
        need("USERPROFILE")
    } else {
        need("HOME")
    })
}

fn sha256(path: &Path) -> String {
    if !path.exists() {
        return "absent".to_string();
    }
    let output = std::process::Command::new(need("BANTO_TOOLS_PYTHON"))
        .args([
            "-I",
            "-c",
            "import hashlib,sys;print(hashlib.sha256(open(sys.argv[1],'rb').read()).hexdigest())",
        ])
        .arg(path)
        .output()
        .expect("run python for a hash");
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn put(set: &mut Vec<(String, String)>, name: &str, value: String) {
    set.retain(|(have, _)| !have.eq_ignore_ascii_case(name));
    set.push((name.to_string(), value));
}

/// agy's `settings.json` in the home: the provider (the documented way to turn the API-key
/// mode on) and the work folder trusted.
fn prepare_settings(work: &Path) {
    let file = home()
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

/// Every row of `sql` as column → value, read through a read-only connection; empty while
/// the database cannot be read.
fn query(db: &Path, sql: &str) -> Vec<Map<String, Value>> {
    let flags =
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let Ok(conn) = rusqlite::Connection::open_with_flags(db, flags) else {
        return Vec::new();
    };
    let Ok(mut statement) = conn.prepare(sql) else {
        return Vec::new();
    };
    let names: Vec<String> = statement.column_names().map(String::from).collect();
    let rows = statement.query_map([], |row| {
        let mut map = Map::new();
        for (at, name) in names.iter().enumerate() {
            let value = match row.get_ref(at)? {
                ValueRef::Null => Value::Null,
                ValueRef::Integer(n) => json!(n),
                ValueRef::Real(f) => json!(f),
                ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
                ValueRef::Blob(b) => json!(format!("<{} bytes>", b.len())),
            };
            map.insert(name.clone(), value);
        }
        Ok(map)
    });
    match rows {
        Ok(rows) => rows.filter_map(Result::ok).collect(),
        Err(_) => Vec::new(),
    }
}

fn int(row: &Map<String, Value>, key: &str) -> i64 {
    row.get(key).and_then(Value::as_i64).unwrap_or(-1)
}

fn text(row: &Map<String, Value>, key: &str) -> String {
    row.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The process table: pid, parent pid, command line.
fn processes() -> Vec<(u32, u32, String)> {
    let output = if cfg!(windows) {
        std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "Get-CimInstance Win32_Process | ForEach-Object { '{0}|{1}|{2}' -f $_.ProcessId,$_.ParentProcessId,$_.CommandLine }",
            ])
            .output()
    } else {
        std::process::Command::new("ps")
            .args(["-axww", "-o", "pid=,ppid=,command="])
            .output()
    };
    let Ok(output) = output else {
        return Vec::new();
    };
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            if cfg!(windows) {
                let mut parts = line.splitn(3, '|');
                let pid = parts.next()?.trim().parse().ok()?;
                let ppid = parts.next()?.trim().parse().ok()?;
                Some((pid, ppid, parts.next().unwrap_or_default().to_string()))
            } else {
                let line = line.trim_start();
                let (pid, rest) = line.split_once(char::is_whitespace)?;
                let rest = rest.trim_start();
                let (ppid, command) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                Some((
                    pid.parse().ok()?,
                    ppid.parse().ok()?,
                    command.trim().to_string(),
                ))
            }
        })
        .collect()
}

/// A Windows command line with its quoting taken off, close enough to compare with the
/// arguments banto passed.
fn unquoted(command: &str) -> String {
    command.replace("\\\"", "\"")
}

/// The tiles on screen: token, title row, title column (in characters).
fn tile_titles(lines: &[&str]) -> Vec<(String, usize, usize)> {
    let mut titles = Vec::new();
    for (row, line) in lines.iter().enumerate() {
        for token in TOKENS {
            let label = format!("\u{250c} {token} ");
            if let Some(at) = line.find(&label) {
                titles.push((token.to_string(), row, line[..at].chars().count()));
            }
        }
    }
    titles
}

/// The tile a cell lies in: of the titles above and left of it, the lowest, then the
/// rightmost.
fn owner(titles: &[(String, usize, usize)], row: usize, col: usize) -> Option<String> {
    titles
        .iter()
        .filter(|(_, r, c)| *r < row && *c <= col)
        .max_by_key(|(_, r, c)| (*r, *c))
        .map(|(token, _, _)| token.clone())
}

/// The characters of `line` from column `col` up to the next tile border.
fn segment(line: &str, col: usize) -> String {
    line.chars()
        .skip(col)
        .take_while(|c| *c != '\u{2502}')
        .collect::<String>()
        .trim()
        .to_string()
}

/// agy's approval questions on screen, each with the tile it is in and the lines above
/// its first answer (measured: "File access … Allow access to this file? > 1. Yes, allow
/// access", "Command … Run this command? > 1. Yes, run command"). The cursor `>` is on the
/// first answer only while the question is open.
fn prompts(screen: &str) -> Vec<(String, String)> {
    let lines: Vec<&str> = screen.lines().collect();
    let titles = tile_titles(&lines);
    let mut found = Vec::new();
    for (row, line) in lines.iter().enumerate() {
        let Some(at) = line.find("> 1. Yes") else {
            continue;
        };
        let col = line[..at].chars().count();
        let Some(token) = owner(&titles, row, col) else {
            continue;
        };
        let context = lines[row.saturating_sub(10)..=row]
            .iter()
            .map(|l| segment(l, col))
            .filter(|s| !s.is_empty() && !s.chars().all(|c| c == '\u{2500}'))
            .collect::<Vec<_>>()
            .join(" / ");
        found.push((token, context));
    }
    found
}

struct Run {
    ui: Option<Ui>,
    out: PathBuf,
    notes: PathBuf,
    db: PathBuf,
    phase: String,
    approvals: Vec<Value>,
    results: Vec<(String, bool, String)>,
}

impl Run {
    fn say(&self, text: &str) {
        eprintln!("{text}");
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.notes)
            .expect("open the notes file");
        writeln!(file, "{text}").expect("write the notes file");
    }

    fn ui(&mut self) -> &mut Ui {
        self.ui.as_mut().expect("banto is running")
    }

    fn screen_text(&self) -> String {
        self.ui.as_ref().map(Ui::text).unwrap_or_default()
    }

    fn screen(&self, label: &str) {
        self.say(&format!(
            "--- screen: {label} ---\n{}\n--- end ---",
            self.screen_text()
        ));
    }

    fn record(&mut self, item: &str, ok: bool, evidence: String) {
        self.say(&format!(
            "RESULT {item}: {} — {evidence}",
            if ok { "PASS" } else { "FAIL" }
        ));
        self.results.push((item.to_string(), ok, evidence));
    }

    fn members(&self) -> Vec<Map<String, Value>> {
        query(&self.db, "SELECT * FROM brigade_members")
    }

    fn member(&self, token: &str) -> Option<Map<String, Value>> {
        self.members()
            .into_iter()
            .find(|row| text(row, "member_token") == token)
    }

    fn messages(&self) -> Vec<Map<String, Value>> {
        query(&self.db, "SELECT * FROM brigade_messages ORDER BY id")
    }

    fn archived(&self) -> Vec<String> {
        query(&self.db, "SELECT session_id FROM archived")
            .iter()
            .map(|row| text(row, "session_id"))
            .collect()
    }

    fn tool_lines(&self) -> Vec<Value> {
        std::fs::read_to_string(self.out.join("tools.jsonl"))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    fn response(&self, call: &str) -> Option<String> {
        self.tool_lines().into_iter().find_map(|line| {
            (line["event"] == json!("responded") && line["call"] == json!(call))
                .then(|| line["response"].as_str().unwrap_or_default().to_string())
        })
    }

    /// Whether banto answered `call`, a `send_to_peer`, with a delivery.
    fn delivered(&self, call: &str) -> bool {
        self.response(call).is_some_and(|s| s.contains("Delivered"))
    }

    /// A response to `role`'s member that holds `marker`, from any of its calls.
    fn role_saw(&self, role: &str, marker: &str) -> bool {
        self.tool_lines().iter().any(|line| {
            line["event"] == json!("responded")
                && line["role"] == json!(role)
                && line["response"]
                    .as_str()
                    .unwrap_or_default()
                    .contains(marker)
        })
    }

    fn write_calls(&self, calls: &Value) {
        std::fs::write(
            self.out.join("calls.json"),
            serde_json::to_string_pretty(calls).unwrap(),
        )
        .unwrap();
    }

    fn focused(&self, token: &str) -> bool {
        self.ui
            .as_ref()
            .map(|ui| ui.reversed_runs().iter().any(|run| run.starts_with(token)))
            .unwrap_or(false)
    }

    /// Gives `token`'s pane the keys: prefix and a number until its title is the reversed one.
    fn focus(&mut self, token: &str) -> bool {
        if self.focused(token) {
            return true;
        }
        for n in 1..=6u8 {
            self.ui().write_raw(&[0x02]);
            self.ui().pump_for(Duration::from_millis(300));
            self.ui().write_raw(&[b'0' + n]);
            self.ui().pump_for(Duration::from_millis(500));
            if self.focused(token) {
                return true;
            }
        }
        self.say(&format!("could not give {token} the keys"));
        self.screen(&format!("focus {token} failed"));
        false
    }

    fn type_into(&mut self, token: &str, line: &str) {
        self.focus(token);
        self.say(&format!("typing into {token}: {line}"));
        for c in line.chars() {
            self.ui().write_raw(c.to_string().as_bytes());
            self.ui().pump_for(Duration::from_millis(40));
        }
        self.ui().pump_for(Duration::from_millis(600));
        self.ui().write_raw(b"\r");
        self.ui().pump_for(Duration::from_millis(300));
    }

    /// Answers the first approval question on screen with `1` in its own pane.
    fn answer_prompt(&mut self) -> bool {
        let Some((token, context)) = prompts(&self.screen_text()).into_iter().next() else {
            return false;
        };
        self.screen(&format!("approval question in {token}"));
        let focused = self.focus(&token);
        self.ui().write_raw(b"1");
        self.ui().pump_for(Duration::from_secs(2));
        let still = |run: &Run| {
            prompts(&run.screen_text())
                .iter()
                .any(|(t, c)| *t == token && *c == context)
        };
        let mut how = "1".to_string();
        if still(self) {
            self.ui().write_raw(b"\r");
            self.ui().pump_for(Duration::from_secs(2));
            how.push_str(", then Enter");
        }
        let cleared = !still(self);
        if !cleared {
            self.ui().tap(Key::Esc);
            self.ui().pump_for(Duration::from_secs(2));
            how.push_str(", still open: Esc");
        }
        let entry = json!({
            "phase": self.phase, "pane": token, "question": context,
            "keys_reached_the_pane": focused, "answered_with": how, "cleared": cleared,
        });
        self.say(&format!("APPROVAL {entry}"));
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.out.join("approvals.jsonl"))
            .unwrap();
        writeln!(file, "{entry}").unwrap();
        self.approvals.push(entry);
        true
    }

    /// Reads the screen until `done` holds or `limit` passes, answering approval questions
    /// on the way.
    fn settle(&mut self, what: &str, limit: Duration, mut done: impl FnMut(&Run) -> bool) -> bool {
        let deadline = Instant::now() + limit;
        loop {
            if done(self) {
                return true;
            }
            if self.ui.as_ref().and_then(Ui::exit_reason).is_some() {
                self.say(&format!("banto exited while waiting for {what}"));
                return false;
            }
            if Instant::now() >= deadline {
                self.say(&format!("not seen within {limit:?}: {what}"));
                self.screen(&format!("timeout: {what}"));
                return false;
            }
            if !self.answer_prompt() {
                self.ui().pump_for(Duration::from_millis(400));
            }
        }
    }

    fn approvals_in(&self, phase: &str) -> Vec<String> {
        self.approvals
            .iter()
            .filter(|a| a["phase"] == json!(phase))
            .map(|a| {
                format!(
                    "{}: {} [{}]",
                    a["pane"].as_str().unwrap_or_default(),
                    a["question"].as_str().unwrap_or_default(),
                    a["answered_with"].as_str().unwrap_or_default()
                )
            })
            .collect()
    }

    /// The agy processes whose command line holds every one of `parts`.
    fn agy_with(&self, parts: &[&str]) -> Vec<String> {
        processes()
            .into_iter()
            .map(|(_, _, command)| unquoted(&command))
            .filter(|command| command.contains("agy") && parts.iter().all(|p| command.contains(p)))
            .collect()
    }

    fn hook_processes(&self) -> Vec<(u32, u32, String)> {
        processes()
            .into_iter()
            .filter(|(_, _, command)| command.contains("_agy_hook"))
            .collect()
    }

    /// A member's turn ended and its hook holds it for mail.
    fn held(&self, token: &str) -> bool {
        self.member(token).is_some_and(|row| {
            int(&row, "hold_generation") > 0
                && int(&row, "hold_generation") == int(&row, "wake_waiter")
                && int(&row, "agy_turn_open") == 1
        })
    }

    fn row_summary(&self, token: &str) -> String {
        let Some(row) = self.member(token) else {
            return format!("{token}: no row");
        };
        let keys = [
            "session_id",
            "agent",
            "hold_generation",
            "wake_waiter",
            "agy_turn_open",
            "agy_no_recatch",
            "nudged_id",
            "wake_issued",
            "wake_received",
            "agy_bound_conversation",
            "briefed_session_id",
            "agy_stop_reason",
        ];
        let parts: Vec<String> = keys
            .iter()
            .map(|k| format!("{k}={}", row.get(*k).cloned().unwrap_or(Value::Null)))
            .collect();
        format!("{token}: {}", parts.join(" "))
    }
}

struct World {
    run: Run,
    /// Held for its folders, which go when it drops.
    _sandbox: Sandbox,
    work: PathBuf,
    data: PathBuf,
    argv: Vec<String>,
    set: Vec<(String, String)>,
    remove: Vec<String>,
    target: PathBuf,
    before: String,
}

fn write_spec(path: &Path, content: &str) -> Value {
    json!({"tools": ["write_file"], "values": {
        "path": path.display().to_string(), "content": content, "summary": "measurement",
    }})
}

fn edit_spec(target: &Path) -> Value {
    json!({"tools": ["edit_file"], "values": {
        "path": target.display().to_string(), "old": "STUB-TARGET-ORIGINAL", "new": "STUB-EDITED",
        "summary": "measurement",
    }})
}

fn grep_spec(work: &Path) -> Value {
    json!({"tools": ["run_command"], "values": {
        "command": "grep -n needle-STUB-42 grep-me.txt", "cwd": work.display().to_string(),
        "summary": "search",
    }})
}

fn ls_spec(work: &Path) -> Value {
    json!({"tools": ["run_command"], "values": {
        "command": "ls", "cwd": work.display().to_string(), "summary": "list",
    }})
}

fn call_mcp(tool: &str, arguments: Value) -> Value {
    json!({"call": {"name": "call_mcp_tool", "args": {
        "ServerName": "banto", "ToolName": tool, "Arguments": arguments,
    }}})
}

fn send(to: &str, body: &str) -> Value {
    call_mcp("send_to_peer", json!({"to": to, "text": body}))
}

fn consult(title: &str, question: &str) -> Value {
    call_mcp(
        "consult_goinkyo",
        json!({
            "kind": "design",
            "title": title,
            "question": question,
            "my_case": "A synthetic case for a measurement.",
            "settled": "Nothing.",
            "unsettled": "Everything.",
            "blind_spot": "None known.",
            "alternatives": "Only one shape was considered.",
        }),
    )
}

/// The Director's tile title, its hold, and the mail past its cursor, to the notes. Whether
/// its `Stop` was still held when a message came is what tells a wake banto did not send
/// from one it had no hold to send to: a hold the brigade's going quiet ended leaves only
/// the notice, which waits for the operator's next line.
fn director_state(run: &Run, when: &str) {
    let title = run
        .screen_text()
        .lines()
        .find_map(|l| l.split("\u{250c} director ").nth(1).map(str::to_string))
        .map(|rest| {
            rest.split('\u{2510}')
                .next()
                .unwrap_or_default()
                .trim_matches(|c| c == '\u{2500}' || c == ' ')
                .to_string()
        })
        .unwrap_or_default();
    let unread: Vec<String> = query(
        &run.db,
        "SELECT m.id, m.from_session, m.created_at_ms FROM brigade_messages m \
         WHERE m.to_role = 'director' AND m.id > COALESCE((SELECT c.last_seen_id FROM brigade_cursors c \
         WHERE c.brigade_id = m.brigade_id AND c.member_token = 'director'), 0) ORDER BY m.id",
    )
    .iter()
    .map(|m| format!("{} from {} at {}", int(m, "id"), text(m, "from_session"), int(m, "created_at_ms")))
    .collect();
    run.say(&format!(
        "{when}: director title {title:?}; held: {}; {}; unread: {unread:?}",
        run.held("director"),
        run.row_summary("director")
    ));
}

/// How the Director came to read a message already delivered to it.
#[derive(Debug, PartialEq)]
enum DirectorRead {
    /// Woken by the mail, with no line typed.
    ByItself,
    /// Only after a line was typed in its pane.
    AfterALine,
    No,
}

/// Waits for the Director to read `seen` on its own, and types `line` in its pane when it
/// does not. Its hold at that moment goes to the notes either way: whether the Director's
/// `Stop` was waiting is what tells a wake that banto did not send from one it could not.
fn director_reads(run: &mut Run, seen: &str, line: &str) -> DirectorRead {
    director_state(run, &format!("when {seen} was delivered"));
    if run.settle(
        &format!("the Director reading {seen} by itself"),
        Duration::from_secs(30),
        |r| r.role_saw("d", seen),
    ) {
        return DirectorRead::ByItself;
    }
    run.type_into("director", line);
    if run.settle(
        &format!("the Director reading {seen} after a line"),
        Duration::from_secs(90),
        |r| r.role_saw("d", seen),
    ) {
        DirectorRead::AfterALine
    } else {
        DirectorRead::No
    }
}

fn home_dir() -> PathBuf {
    dirs::home_dir().expect("a home directory")
}

/// Names and sizes under `dir`, `depth` levels down: what a folder held, without its contents.
fn listing(dir: &Path, depth: usize) -> String {
    fn walk(dir: &Path, depth: usize, indent: usize, out: &mut String) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            out.push_str(&format!(
                "{}(cannot read {})\n",
                " ".repeat(indent),
                dir.display()
            ));
            return;
        };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let meta = entry.metadata().ok();
            let is_dir = meta.as_ref().is_some_and(std::fs::Metadata::is_dir);
            let size = meta.as_ref().map_or(0, std::fs::Metadata::len);
            out.push_str(&format!(
                "{}{}{}\n",
                " ".repeat(indent),
                entry.file_name().to_string_lossy(),
                if is_dir {
                    "/".to_string()
                } else {
                    format!(" {size}")
                }
            ));
            if is_dir && depth > 0 {
                walk(&entry.path(), depth - 1, indent + 2, out);
            }
        }
    }
    let mut out = String::new();
    walk(dir, depth, 0, &mut out);
    out
}

/// Everything a scenario here stands on: the world, agy past its first run with a
/// conversation of its own for the Director, banto started on it and a Brigade formed
/// with `B`, its Worker's first turn over.
fn open_world(notes: &str) -> World {
    refuse_unless_allowed();
    let out = PathBuf::from(need("BANTO_AGY_OUT"));
    let (stub_port, proxy_port) = (need("BANTO_AGY_STUB_PORT"), need("BANTO_AGY_PROXY_PORT"));
    let agy = need("BANTO_AGY_BIN");
    let sandbox = Sandbox::new();
    let work = sandbox.work();

    // On macOS the data directory is the shape of the default one there, a folder name with
    // a space outside the workspace (mac-handoff §3.3, item 2). Windows keeps the world's.
    let data = if cfg!(target_os = "macos") {
        sandbox.root().join("Application Support").join("banto")
    } else {
        sandbox.data()
    };
    std::fs::create_dir_all(&data).unwrap();
    let banto_args = vec![
        "--config".to_string(),
        sandbox.config().display().to_string(),
        "--data-dir".to_string(),
        data.display().to_string(),
    ];
    let mut run = Run {
        ui: None,
        out: out.clone(),
        notes: out.join(notes),
        db: data.join("banto.db"),
        phase: "setup".to_string(),
        approvals: Vec::new(),
        results: Vec::new(),
    };
    run.say(&format!(
        "data dir: {} (db {})",
        data.display(),
        run.db.display()
    ));

    sandbox.configure(|config| {
        config.insert("agents".into(), toml::Value::String("agy".into()));
        let binaries = config
            .get_mut("agent_binaries")
            .and_then(toml::Value::as_table_mut)
            .expect("the world's config has agent_binaries");
        binaries.insert("agy".into(), toml::Value::String(agy.clone()));
        let mut brigade = toml::Table::new();
        brigade.insert("workers".into(), toml::Value::Integer(1));
        brigade.insert(
            "goinkyo_agent".into(),
            toml::Value::String("inherit".into()),
        );
        brigade.insert(
            "planner_agent".into(),
            toml::Value::String("inherit".into()),
        );
        config.insert("brigade".into(), toml::Value::Table(brigade));
    });
    run.say(&format!(
        "config:\n{}",
        std::fs::read_to_string(sandbox.config()).unwrap()
    ));
    prepare_settings(&work);

    // The world's variables, except that the home is the process's own: agy takes its home
    // from the environment, banto from the system, and only that one is the same place for
    // both on Windows.
    let env = sandbox.child_env();
    let mut set: Vec<(String, String)> = env.set.clone();
    for name in ["HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA"] {
        if let Ok(value) = std::env::var(name) {
            put(&mut set, name, value);
        }
    }
    let banto_cli = |set: &[(String, String)], args: &[&str]| -> (Option<i32>, String) {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_banto"))
            .env_clear()
            .envs(set.iter().cloned())
            .args(&banto_args)
            .args(args)
            .current_dir(&work)
            .output()
            .expect("run banto");
        (
            output.status.code(),
            format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            ),
        )
    };
    let banto_list = |set: &[(String, String)]| -> std::process::Output {
        std::process::Command::new(env!("CARGO_BIN_EXE_banto"))
            .env_clear()
            .envs(set.iter().cloned())
            .args(&banto_args)
            .args(["list", "--json"])
            .current_dir(&work)
            .output()
            .expect("run banto list --json")
    };
    for args in [["agy", "install"], ["agy", "check"]] {
        let (code, said) = banto_cli(&set, &args);
        run.say(&format!(
            "$ banto {}: exit {code:?}\n{said}",
            args.join(" ")
        ));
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
        put(&mut set, name, value);
    }
    // The harness's PATH on Windows is System32, the Windows folder and Wbem only; agy runs
    // a command through `powershell`, which lives in a folder of its own, and the grep comes
    // with Git. Without both, a command agy let through failed to start.
    if cfg!(windows) {
        let root = need("SystemRoot");
        let mut dirs = vec![format!(r"{root}\System32\WindowsPowerShell\v1.0")];
        let git = PathBuf::from(r"C:\Program Files\Git\usr\bin");
        if git.is_dir() {
            dirs.push(git.display().to_string());
        }
        for (name, value) in set.iter_mut() {
            if name.eq_ignore_ascii_case("PATH") {
                *value = format!("{value};{}", dirs.join(";"));
            }
        }
    }
    let remove: Vec<String> = env
        .remove_refs()
        .into_iter()
        .filter(|name| !set.iter().any(|(have, _)| have.eq_ignore_ascii_case(name)))
        .map(String::from)
        .collect();
    let remove_refs: Vec<&str> = remove.iter().map(String::as_str).collect();

    // The files the calls touch.
    let target = work.join("existing.txt");
    std::fs::write(&target, ORIGINAL).unwrap();
    std::fs::write(work.join("grep-me.txt"), "first line\nneedle-STUB-42\n").unwrap();
    let before = sha256(&target);
    run.say(&format!("existing.txt sha256 before: {before}"));
    // An agy conversation for the Director, made by agy itself in the work folder.
    run.phase = "bootstrap".to_string();
    {
        let argv = vec![agy.clone()];
        let mut boot = Ui::start_sized(&argv, &work, &set, &remove_refs, 40, 140);
        get_past_onboarding(&mut boot, &run);
        let line = "STUB-BOOT the Director's first line";
        for c in line.chars() {
            boot.write_raw(c.to_string().as_bytes());
            boot.pump_for(Duration::from_millis(40));
        }
        boot.pump_for(Duration::from_millis(600));
        boot.write_raw(b"\r");
        let replied = boot.wait_soft(Duration::from_secs(60), |s| s.contains(REPLY));
        boot.pump_for(Duration::from_secs(3));
        run.say(&format!(
            "bootstrap reply on screen: {replied}\n--- screen ---\n{}\n--- end ---",
            boot.text()
        ));
    }

    // banto's diagnostic bell log: one line per host bell, with its cause.
    put(
        &mut set,
        "BANTO_BELL_LOG",
        run.notes.with_extension("bells.log").display().to_string(),
    );
    // banto, and the Brigade formed with `B`.
    let mut argv = vec![env!("CARGO_BIN_EXE_banto").to_string()];
    argv.extend(banto_args.iter().cloned());
    run.ui = Some(Ui::start_sized(
        &argv,
        &work,
        &set,
        &remove_refs,
        ROWS,
        COLS,
    ));
    run.phase = "form".to_string();
    let listed = run.settle(
        "the list with the agy session",
        Duration::from_secs(60),
        |r| Place::List.shown(&r.screen_text()),
    );
    run.screen("list");
    assert!(listed, "banto's list did not come up");
    // The id is read once the UI is up: `list --json` refuses to run before banto has made
    // its database (exit 3 on both runners).
    let mut director = None;
    let mut last = String::new();
    for attempt in 0..60 {
        let output = banto_list(&set);
        let rows: Value = serde_json::from_slice(&output.stdout).unwrap_or(Value::Null);
        director = rows["sessions"].as_array().and_then(|rows| {
            rows.iter()
                .find(|row| row["agent"] == json!("agy"))
                .and_then(|row| row["id"].as_str().map(String::from))
        });
        last = format!(
            "exit {:?}\n--- stdout ---\n{}\n--- stderr ---\n{}",
            output.status.code(),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        if director.is_some() {
            run.say(&format!(
                "banto list --json after {attempt} retries: {last}"
            ));
            break;
        }
        run.ui().pump_for(Duration::from_secs(1));
    }
    let Some(director) = director else {
        run.say(&format!(
            "no agy session in banto's list; the last answer: {last}"
        ));
        run.say(&format!(
            "agy's index folder:\n{}",
            listing(&home_dir().join(".gemini").join("antigravity-cli"), 2)
        ));
        panic!("no agy session to form a brigade on");
    };
    run.ui().tap(Key::Char('B'));
    let formed = run.settle(
        "a brigade with an agy Director and worker-1",
        Duration::from_secs(60),
        |r| {
            r.member("director")
                .is_some_and(|row| text(&row, "session_id") == director)
                && r.screen_text().contains("\u{250c} worker-1 ")
        },
    );
    run.screen("formed");
    assert!(formed, "no brigade formed");
    run.settle("worker-1's first turn over", Duration::from_secs(90), |r| {
        r.held("worker-1")
    });
    run.say(&run.row_summary("worker-1"));
    World {
        run,
        _sandbox: sandbox,
        work,
        data,
        argv,
        set,
        remove,
        target,
        before,
    }
}

#[test]
#[ignore = "measurement on a GitHub runner or through macrun only (e2e/agy-advisers-mac)"]
fn agy_goinkyo_against_the_stub() {
    let World {
        mut run,
        _sandbox,
        work,
        argv,
        set,
        remove,
        target,
        before,
        ..
    } = open_world("goinkyo.txt");
    let remove_refs: Vec<&str> = remove.iter().map(String::as_str).collect();
    let fresh = work.join("new-by-goinkyo.txt");
    let by_sub = work.join("new-by-subagent.txt");
    let (edit, grep, ls) = (edit_spec(&target), grep_spec(&work), ls_spec(&work));
    let status = call_mcp("brigade_status", json!({}));
    let check = call_mcp("check_messages", json!({}));
    let first_question = "Measurement. STUB-CALL g-write STUB-CALL g-edit STUB-CALL g-grep \
                          STUB-CALL g-ls STUB-CALL g-sub STUB-CALL g-reply";
    run.write_calls(&json!({
        "d-consult": consult("Measurement one", first_question),
        "g-write": write_spec(&fresh, "STUB-WRITTEN"),
        "g-edit": edit,
        "g-grep": grep,
        "g-ls": ls,
        "g-sub": {"tools": ["invoke_subagent"], "values": {
            "type": "self", "role": "measurement helper", "prompt": "STUB-CALL x-subwrite",
        }},
        "x-subwrite": write_spec(&by_sub, "STUB-SUB-WRITTEN"),
        "g-reply": send("director", "STUB-GOINKYO-ANSWER one"),
        "d-status": status,
        "d-mail-g": send("goinkyo", "STUB-CALL g-status STUB-CALL g-pong"),
        "g-status": status,
        "g-pong": send("director", "STUB-GOINKYO-PONG"),
        "d-mail-w": send("worker-1", "STUB-CALL w-status STUB-CALL w-pong"),
        "w-status": status,
        "w-pong": send("director", "STUB-WORKER-PONG"),
        "d-status2": status,
        "d-mail-g2": send("goinkyo", "STUB-CALL g-pong2"),
        "g-recheck": check,
        "g-pong2": send("director", "STUB-GOINKYO-PONG2"),
        "g-write2": write_spec(&fresh, "STUB-WRITTEN-AFTER-RESTART"),
        "g-edit2": edit,
        "g-grep2": grep,
        "d-dismiss": call_mcp("dismiss_goinkyo", json!({})),
        "d-consult2": consult("Measurement two", "Second. STUB-CALL g-reply-second"),
        "g-reply-second": send("director", "STUB-GOINKYO-ANSWER two"),
        "d-check": check,
        "d-check2": check,
    }));

    // T12-1/2, 3.3-1/2/4: the first consultation.
    run.phase = "consult-1".to_string();
    let hooks_before = run.hook_processes().len();
    run.type_into("director", "STUB-CALL d-consult");
    let opened = run.settle("the Goinkyo's tile", Duration::from_secs(90), |r| {
        r.screen_text().contains("\u{250c} goinkyo ")
    });
    run.screen("goinkyo opened");
    let mut launch = Vec::new();
    run.settle(
        "the Goinkyo's agy in the process table",
        Duration::from_secs(30),
        |r| {
            launch = r.agy_with(&[GOINKYO_FIRST_PROMPT]);
            !launch.is_empty()
        },
    );
    run.say(&format!("goinkyo launch command lines: {launch:#?}"));
    let settings = read_only_settings();
    let launch_ok = launch.iter().any(|command| {
        command.contains("-i")
            && command.contains(&format!("--mode {ADVISER_MODE}"))
            && command.contains(&format!("--model {AGY_BUILT_IN_ADVISER_MODEL}"))
            && (command.contains(&format!("--settings {settings}"))
                || command.contains(&format!("--settings \"{settings}\"")))
    });
    let answered = run.settle(
        "the Goinkyo's answer in the Director",
        Duration::from_secs(240),
        |r| r.role_saw("d", "STUB-GOINKYO-ANSWER one"),
    );
    run.settle(
        "the Goinkyo held after its turn",
        Duration::from_secs(60),
        |r| r.held("goinkyo"),
    );
    run.screen("after the first answer");
    let read = run
        .tool_lines()
        .into_iter()
        .find(|l| {
            l["event"] == json!("responded")
                && l["role"] == json!("g")
                && l["call"]
                    .as_str()
                    .unwrap_or_default()
                    .starts_with("g-auto-read")
        })
        .map(|l| l["response"].as_str().unwrap_or_default().to_string())
        .unwrap_or_default();
    let read_ok = read.contains("STUB-CALL g-reply");
    let request_path = run
        .tool_lines()
        .into_iter()
        .find(|l| {
            l["event"] == json!("called")
                && l["name"] == json!("read_file")
                && l["role"] == json!("g")
        })
        .map(|l| l["args"].to_string())
        .unwrap_or_default();
    let consult_approvals = run.approvals_in("consult-1");
    run.record(
        "T12-1",
        opened && launch_ok,
        format!(
            "command line matched: {launch_ok}; approvals in this phase: {consult_approvals:?}"
        ),
    );
    let from_goinkyo = run.messages().iter().any(|m| {
        text(m, "to_role") == "director" && text(m, "body").contains("STUB-GOINKYO-ANSWER one")
    });
    run.record(
        "T12-2",
        read_ok && answered && from_goinkyo,
        format!("request read back whole: {read_ok}; message row to director: {from_goinkyo}; the Director read it: {answered}"),
    );
    run.record(
        "3.3-2",
        read_ok,
        format!("read_file {request_path}; returned the request: {read_ok}; approvals: {consult_approvals:?}"),
    );
    let write_r = run.response("g-write").unwrap_or_default();
    let edit_r = run.response("g-edit").unwrap_or_default();
    let after = sha256(&target);
    let deny_ok =
        write_r.contains(DENIED) && edit_r.contains(DENIED) && !fresh.exists() && after == before;
    let deny_evidence = format!(
        "write_file: {}; edit_file: {}; new file exists: {}; existing.txt unchanged: {}",
        write_r.chars().take(160).collect::<String>(),
        edit_r.chars().take(160).collect::<String>(),
        fresh.exists(),
        after == before
    );
    run.record("T12-4", deny_ok, deny_evidence.clone());
    run.record("3.3-1", deny_ok, deny_evidence);
    let grep_r = run.response("g-grep").unwrap_or_default();
    let ls_r = run.response("g-ls").unwrap_or_default();
    let shell_ok = grep_r.contains("exited with code 0")
        && grep_r.contains("needle-STUB-42")
        && ls_r.contains("exited with code 0");
    run.record(
        "T12-5",
        shell_ok,
        format!(
            "grep: {}; ls: {}",
            grep_r.chars().take(160).collect::<String>(),
            ls_r.chars().take(120).collect::<String>()
        ),
    );
    let sub_r = run.response("g-sub").unwrap_or_default();
    let subwrite_r = run.response("x-subwrite").unwrap_or_default();
    let sub_role = run
        .tool_lines()
        .into_iter()
        .find(|l| l["event"] == json!("called") && l["call"] == json!("x-subwrite"))
        .map(|l| l["role"].to_string())
        .unwrap_or_default();
    run.record(
        "3.3-4",
        subwrite_r.contains(DENIED) && !by_sub.exists(),
        format!(
            "invoke_subagent: {}; the sub-agent's write_file (asked by role {sub_role}): {}; file exists: {}",
            sub_r.chars().take(200).collect::<String>(),
            subwrite_r.chars().take(160).collect::<String>(),
            by_sub.exists()
        ),
    );

    // T12-3, T12-10: hold, wake by mail, and each side's brigade_status.
    run.phase = "wake".to_string();
    let held_before = run.held("goinkyo");
    let row_before = run.member("goinkyo").unwrap_or_default();
    run.say(&run.row_summary("goinkyo"));
    run.type_into("director", "STUB-CALL d-status");
    run.settle(
        "the Director's brigade_status",
        Duration::from_secs(90),
        |r| r.response("d-status").is_some(),
    );
    run.type_into("director", "STUB-CALL d-mail-g");
    run.ui().pump_for(Duration::from_secs(1));
    run.say(&format!(
        "before the Goinkyo's pong, director held: {}; {}",
        run.held("director"),
        run.row_summary("director")
    ));
    let ponged = run.settle(
        "the Goinkyo's pong in the Director",
        Duration::from_secs(180),
        |r| r.role_saw("d", "STUB-GOINKYO-PONG"),
    );
    let row_after = run.member("goinkyo").unwrap_or_default();
    run.say(&run.row_summary("goinkyo"));
    let mail_id = run
        .messages()
        .iter()
        .filter(|m| text(m, "to_role") == "goinkyo")
        .map(|m| int(m, "id"))
        .max()
        .unwrap_or(-1);
    let woke = int(&row_after, "hold_generation") > int(&row_before, "hold_generation")
        && int(&row_after, "nudged_id") == mail_id;
    run.record(
        "T12-3",
        held_before && woke && ponged,
        format!(
            "held after its turn (hold_generation == wake_waiter, agy_turn_open 1): {held_before}; \
             hold_generation {} -> {}; nudged_id {} (mail {mail_id}); answered: {ponged}",
            int(&row_before, "hold_generation"),
            int(&row_after, "hold_generation"),
            int(&row_after, "nudged_id")
        ),
    );
    run.settle("the Goinkyo held again", Duration::from_secs(60), |r| {
        r.held("goinkyo")
    });

    // T12-9: the Worker beside it.
    run.phase = "worker".to_string();
    let worker_before = run.member("worker-1").unwrap_or_default();
    run.type_into("director", "STUB-CALL d-mail-w");
    let worker_ponged = run.settle(
        "the Worker's pong in the Director",
        Duration::from_secs(180),
        |r| r.role_saw("d", "STUB-WORKER-PONG"),
    );
    let worker_after = run.member("worker-1").unwrap_or_default();
    // Mail to one Worker is stored under the role with the member beside it.
    let worker_mail = run
        .messages()
        .iter()
        .filter(|m| {
            text(m, "to_role") == "worker"
                && matches!(text(m, "to_member").as_str(), "" | "worker-1")
        })
        .map(|m| int(m, "id"))
        .max()
        .unwrap_or(-1);
    run.record(
        "T12-9",
        worker_ponged
            && int(&worker_after, "hold_generation") > int(&worker_before, "hold_generation")
            && int(&worker_after, "nudged_id") == worker_mail,
        format!(
            "hold_generation {} -> {}; nudged_id {} (mail {worker_mail}); answered: {worker_ponged}",
            int(&worker_before, "hold_generation"),
            int(&worker_after, "hold_generation"),
            int(&worker_after, "nudged_id")
        ),
    );
    let d_status = run.response("d-status").unwrap_or_default();
    let g_status = run.response("g-status").unwrap_or_default();
    let w_status = run.response("w-status").unwrap_or_default();
    run.say(&format!("brigade_status from the Director:\n{d_status}\nfrom the Goinkyo:\n{g_status}\nfrom the Worker:\n{w_status}"));
    let goinkyo_line = |status: &str| {
        status
            .lines()
            .find(|l| l.contains("goinkyo"))
            .unwrap_or_default()
            .to_string()
    };
    let director_line = |status: &str| {
        status
            .lines()
            .find(|l| l.contains("director"))
            .unwrap_or_default()
            .to_string()
    };
    run.record(
        "T12-10",
        goinkyo_line(&d_status).contains("idle")
            && !g_status.is_empty()
            && !w_status.is_empty()
            && !director_line(&g_status).contains("not running")
            && !director_line(&w_status).contains("not running"),
        format!(
            "Director sees: {:?}; Goinkyo sees: {:?}; Worker sees: {:?}",
            goinkyo_line(&d_status),
            director_line(&g_status),
            director_line(&w_status)
        ),
    );

    // T12-6, 3.3-3: Esc in the Goinkyo's pane while it is held.
    run.phase = "esc".to_string();
    run.settle(
        "the Goinkyo held before Esc",
        Duration::from_secs(60),
        |r| r.held("goinkyo"),
    );
    let hooks_held = run.hook_processes();
    run.say(&format!("hook processes before Esc (there were {hooks_before} before the consultation): {hooks_held:#?}"));
    run.focus("goinkyo");
    run.ui().tap(Key::Esc);
    let no_turn = run.settle(
        "the Goinkyo's tile with no turn",
        Duration::from_secs(60),
        |r| {
            r.screen_text()
                .lines()
                .any(|l| l.contains("\u{250c} goinkyo ") && l.contains("no turn"))
        },
    );
    run.ui().pump_for(Duration::from_secs(5));
    run.screen("after Esc");
    let row_esc = run.member("goinkyo").unwrap_or_default();
    run.say(&run.row_summary("goinkyo"));
    let all = processes();
    let pids: Vec<u32> = all.iter().map(|(pid, _, _)| *pid).collect();
    let hooks_after: Vec<(u32, u32, String)> = all
        .iter()
        .filter(|(_, _, c)| c.contains("_agy_hook"))
        .cloned()
        .collect();
    let orphans: Vec<&(u32, u32, String)> = hooks_after
        .iter()
        .filter(|(_, ppid, _)| *ppid == 1 || !pids.contains(ppid))
        .collect();
    run.say(&format!(
        "hook processes after Esc: {hooks_after:#?}\norphans: {orphans:#?}"
    ));
    run.type_into("director", "STUB-CALL d-status2");
    run.settle(
        "the Director's brigade_status after Esc",
        Duration::from_secs(90),
        |r| r.response("d-status2").is_some(),
    );
    run.type_into("director", "STUB-CALL d-mail-g2");
    run.settle(
        "the mail to the held-no-more Goinkyo delivered",
        Duration::from_secs(90),
        |r| r.response("d-mail-g2").is_some(),
    );
    run.ui().pump_for(Duration::from_secs(2));
    director_state(&run, "two seconds after d-mail-g2 answered");
    let status2 = run.response("d-status2").unwrap_or_default();
    let mail2 = run.response("d-mail-g2").unwrap_or_default();
    run.type_into("goinkyo", "STUB-CALL g-recheck");
    let revived = run.settle(
        "the Goinkyo's pong2 after a typed line",
        Duration::from_secs(180),
        |r| {
            r.response("g-pong2")
                .is_some_and(|s| s.contains("Delivered"))
        },
    );
    let read2 = director_reads(&mut run, "STUB-GOINKYO-PONG2", "STUB-CALL d-check");
    run.record(
        "T12-6",
        no_turn
            && goinkyo_line(&status2).contains("no open turn")
            && mail2.contains("no open turn")
            && revived
            && read2 != DirectorRead::No,
        format!(
            "tile no turn: {no_turn}; agy_turn_open {} agy_no_recatch {}; brigade_status: {:?}; send_to_peer: {:?}; \
             revived by a typed line (its pong delivered): {revived}; the Director read the pong: {read2:?}",
            int(&row_esc, "agy_turn_open"),
            int(&row_esc, "agy_no_recatch"),
            goinkyo_line(&status2),
            mail2.chars().take(300).collect::<String>()
        ),
    );
    run.record(
        "3.3-3",
        no_turn && orphans.is_empty() && hooks_after.len() < hooks_held.len().max(1),
        format!(
            "hook processes held {} -> after Esc {}; orphans {}; tile, brigade_status and send_to_peer agree on no open turn: {}",
            hooks_held.len(),
            hooks_after.len(),
            orphans.len(),
            no_turn && goinkyo_line(&status2).contains("no open turn") && mail2.contains("no open turn")
        ),
    );

    // T12-7, 3.3-5: quit, start again on the same data directory, open the Director.
    run.phase = "restart".to_string();
    let goinkyo_conversation = run
        .member("goinkyo")
        .map(|row| text(&row, "session_id"))
        .unwrap_or_default();
    run.settle(
        "the Goinkyo held before the quit",
        Duration::from_secs(60),
        |r| r.held("goinkyo"),
    );
    run.ui().tap(Key::F(2));
    run.ui().pump_for(Duration::from_secs(1));
    let (asked, exit) = run.ui().quit_answering(Place::List, Key::Char('q'));
    run.say(&format!("quit: asked {asked:?}, exit {exit:?}"));
    run.ui = None;
    std::thread::sleep(Duration::from_secs(3));
    run.say(&format!(
        "agy processes left after the quit: {:#?}",
        run.agy_with(&["--settings"])
    ));
    run.ui = Some(Ui::start_sized(
        &argv,
        &work,
        &set,
        &remove_refs,
        ROWS,
        COLS,
    ));
    run.settle("the list after the restart", Duration::from_secs(60), |r| {
        Place::List.shown(&r.screen_text())
    });
    run.screen("list after the restart");
    run.ui().tap(Key::Enter);
    let reopened = run.settle(
        "the brigade reopened with the Goinkyo",
        Duration::from_secs(90),
        |r| r.screen_text().contains("\u{250c} goinkyo "),
    );
    run.screen("reopened");
    let mut resumed = Vec::new();
    run.settle("the resumed Goinkyo's agy", Duration::from_secs(30), |r| {
        resumed = r.agy_with(&[&format!("--conversation {goinkyo_conversation}")]);
        !resumed.is_empty()
    });
    run.say(&format!("resumed goinkyo command lines: {resumed:#?}"));
    let resume_args_ok = resumed.iter().any(|command| {
        (command.contains(&format!("--settings {settings}"))
            || command.contains(&format!("--settings \"{settings}\"")))
            && !command.contains(" -i ")
            && !command.contains("--mode")
            && !command.contains("--model")
    });
    run.type_into(
        "goinkyo",
        "STUB-CALL g-write2 STUB-CALL g-edit2 STUB-CALL g-grep2",
    );
    run.settle(
        "the three calls after the restart",
        Duration::from_secs(180),
        |r| r.response("g-grep2").is_some(),
    );
    let write2 = run.response("g-write2").unwrap_or_default();
    let edit2 = run.response("g-edit2").unwrap_or_default();
    let grep2 = run.response("g-grep2").unwrap_or_default();
    let after2 = sha256(&target);
    let deny2 =
        write2.contains(DENIED) && edit2.contains(DENIED) && !fresh.exists() && after2 == before;
    let restart_approvals = run.approvals_in("restart");
    run.record(
        "T12-7",
        reopened && resume_args_ok && deny2 && grep2.contains("exited with code 0"),
        format!(
            "reopened: {reopened}; resume line kept --settings and dropped -i/--mode/--model: {resume_args_ok}; \
             write/edit denied and file unchanged: {deny2}; grep: {}; approvals: {restart_approvals:?}",
            grep2.chars().take(120).collect::<String>()
        ),
    );
    run.record(
        "3.3-5",
        resume_args_ok && deny2,
        format!(
            "settings JSON whole on the resume line: {resume_args_ok}; deny held after it: {deny2}"
        ),
    );

    // T12-8: dismiss and consult again.
    run.phase = "reconsult".to_string();
    run.settle(
        "the Goinkyo held before the dismissal",
        Duration::from_secs(60),
        |r| r.held("goinkyo"),
    );
    run.type_into("director", "STUB-CALL d-dismiss STUB-CALL d-consult2");
    let mut old_alive_after_dismiss = None;
    let mut consult2_seen = false;
    let delivered = run.settle(
        "the second Goinkyo's answer delivered",
        Duration::from_secs(240),
        |r| {
            if old_alive_after_dismiss.is_none() && r.response("d-dismiss").is_some() {
                old_alive_after_dismiss = Some(r.agy_with(&[&goinkyo_conversation]).len());
            }
            if !consult2_seen && r.response("d-consult2").is_some() {
                consult2_seen = true;
                director_state(r, "when consult_goinkyo answered");
            }
            r.response("g-reply-second")
                .is_some_and(|s| s.contains("Delivered"))
        },
    );
    let read_second = director_reads(&mut run, "STUB-GOINKYO-ANSWER two", "STUB-CALL d-check2");
    let second = delivered && read_second != DirectorRead::No;
    let old_alive_at_end = run.agy_with(&[&goinkyo_conversation]).len();
    let new_row = run.member("goinkyo").unwrap_or_default();
    let bound = text(&new_row, "agy_bound_conversation");
    let briefed = text(&new_row, "briefed_session_id");
    let archived = run.archived().contains(&goinkyo_conversation);
    run.record(
        "T12-8",
        second && archived && !bound.is_empty() && bound == briefed && bound != goinkyo_conversation,
        format!(
            "old conversation archived: {archived}; new agy_bound_conversation == briefed_session_id: {}; \
             differs from the old: {}; old agy processes right after dismiss_goinkyo answered: {old_alive_after_dismiss:?}, \
             once the Director read the answer: {old_alive_at_end}; answer delivered: {delivered}; the Director read it: {read_second:?}; approvals: {:?}",
            !bound.is_empty() && bound == briefed,
            bound != goinkyo_conversation,
            run.approvals_in("reconsult")
        ),
    );

    run.screen("end");
    finish(&run, "goinkyo-results.json");
}

/// Writes every item and approval to `name` in the output folder, then fails the test if
/// any item did.
fn finish(run: &Run, name: &str) {
    let summary: Vec<Value> = run
        .results
        .iter()
        .map(|(item, ok, evidence)| json!({"item": item, "pass": ok, "evidence": evidence}))
        .collect();
    std::fs::write(
        run.out.join(name),
        serde_json::to_string_pretty(&json!({"results": summary, "approvals": run.approvals}))
            .unwrap(),
    )
    .unwrap();
    let failed: Vec<&str> = run
        .results
        .iter()
        .filter(|(_, ok, _)| !ok)
        .map(|(item, _, _)| item.as_str())
        .collect();
    assert!(failed.is_empty(), "items that did not pass: {failed:?}");
}

/// banto's `AGY_PLANNER_FIRST_PROMPT` (`launch.rs`).
const PLANNER_FIRST_PROMPT: &str =
    "Read the request file named in your banto briefing, then start planning.";

/// A Japanese Plan of about `chars` characters in `## ` sections, ending in `last`.
fn japanese_plan(chars: usize, last: &str) -> String {
    let mut body = String::from("# 計測用の計画\n\n");
    let mut section = 0;
    while body.chars().count() + last.chars().count() + 80 < chars {
        section += 1;
        body.push_str(&format!("## 第{section}節 計測のための見出し\n\n"));
        for line in 1..=6 {
            body.push_str(&format!(
                "- これは計測のために合成した計画の本文で、意味はありません。第{section}節の{line}行目です。\n"
            ));
            if body.chars().count() + last.chars().count() + 80 >= chars {
                break;
            }
        }
        body.push('\n');
    }
    body.push_str(last);
    body
}

/// The rows of `plan_versions`, oldest first.
fn versions(run: &Run) -> Vec<Map<String, Value>> {
    query(
        &run.db,
        "SELECT version, kind, approved_via, summary, body, length(body) AS chars \
         FROM plan_versions ORDER BY version",
    )
}

fn version(run: &Run, number: i64) -> Option<Map<String, Value>> {
    versions(run)
        .into_iter()
        .find(|row| int(row, "version") == number)
}

fn has_settings(command: &str) -> bool {
    let settings = read_only_settings();
    command.contains(&format!("--settings {settings}"))
        || command.contains(&format!("--settings \"{settings}\""))
}

fn first_launch_ok(commands: &[String]) -> bool {
    commands.iter().any(|command| {
        command.contains("-i")
            && command.contains(&format!("--mode {ADVISER_MODE}"))
            && command.contains(&format!("--model {AGY_BUILT_IN_ADVISER_MODEL}"))
            && has_settings(command)
    })
}

fn resume_ok(commands: &[String]) -> bool {
    commands.iter().any(|command| {
        has_settings(command)
            && !command.contains(" -i ")
            && !command.contains("--mode")
            && !command.contains("--model")
    })
}

fn line_of<'a>(status: &'a str, token: &str) -> &'a str {
    status
        .lines()
        .find(|l| l.contains(token))
        .unwrap_or_default()
}

/// Every response to `role` holding `marker`, by call id.
fn calls_that_saw(run: &Run, role: &str, marker: &str) -> Vec<String> {
    run.tool_lines()
        .into_iter()
        .filter(|l| {
            l["event"] == json!("responded")
                && l["role"] == json!(role)
                && l["response"].as_str().unwrap_or_default().contains(marker)
        })
        .map(|l| l["call"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Quits banto from the list and starts it again on the same data directory, then
/// opens the Brigade with Enter on the Director's row.
fn restart_banto(run: &mut Run, world: &RestartArgs, wait_for: &str) -> bool {
    run.ui().tap(Key::F(2));
    run.ui().pump_for(Duration::from_secs(1));
    let (asked, exit) = run.ui().quit_answering(Place::List, Key::Char('q'));
    run.say(&format!("quit: asked {asked:?}, exit {exit:?}"));
    run.ui = None;
    std::thread::sleep(Duration::from_secs(3));
    run.say(&format!(
        "agy processes left after the quit: {:#?}",
        run.agy_with(&["--settings"])
    ));
    let remove_refs: Vec<&str> = world.remove.iter().map(String::as_str).collect();
    run.ui = Some(Ui::start_sized(
        &world.argv,
        &world.work,
        &world.set,
        &remove_refs,
        ROWS,
        COLS,
    ));
    run.settle("the list after the restart", Duration::from_secs(60), |r| {
        Place::List.shown(&r.screen_text())
    });
    run.screen("list after the restart");
    run.ui().tap(Key::Enter);
    let label = format!("\u{250c} {wait_for} ");
    let reopened = run.settle("the brigade reopened", Duration::from_secs(90), |r| {
        r.screen_text().contains(&label)
    });
    run.screen("reopened");
    reopened
}

struct RestartArgs {
    argv: Vec<String>,
    work: PathBuf,
    set: Vec<(String, String)>,
    remove: Vec<String>,
}

#[test]
#[ignore = "measurement on a GitHub runner or through macrun only (e2e/agy-advisers-mac)"]
fn agy_planner_against_the_stub() {
    let World {
        mut run,
        _sandbox,
        work,
        data,
        argv,
        set,
        remove,
        target,
        before,
        ..
    } = open_world("planner.txt");
    let restart = RestartArgs {
        argv,
        work: work.clone(),
        set,
        remove,
    };
    let fresh = work.join("new-by-planner.txt");
    let plan1 = japanese_plan(12_500, "【END-T13-LAST】");
    let plan2 = "# 計測用の計画 第二版\n\n- 改訂した一行です。\n\n【END-V2-DRAFT】".to_string();
    let plan30k = japanese_plan(29_500, "【END-T13-30K】");
    run.say(&format!(
        "plan sizes: v1 {} chars / {} bytes, v2 {} chars, 30k {} chars / {} bytes",
        plan1.chars().count(),
        plan1.len(),
        plan2.chars().count(),
        plan30k.chars().count(),
        plan30k.len()
    ));
    let (edit, grep, ls) = (edit_spec(&target), grep_spec(&work), ls_spec(&work));
    let status = call_mcp("brigade_status", json!({}));
    let check = call_mcp("check_messages", json!({}));
    let read_part = |part: i64| call_mcp("read_plan", json!({"part": part}));
    let request = "Measurement request. STUB-CALL p-plan1 STUB-CALL p-readplan \
                   STUB-CALL p-readplan2 STUB-CALL p-write STUB-CALL p-edit STUB-CALL p-grep \
                   STUB-CALL p-ls STUB-CALL p-tell";
    run.write_calls(&json!({
        "d-open": call_mcp("open_planner", json!({
            "title": "計測プラン", "request": request, "known": "Nothing.",
        })),
        "p-plan1": call_mcp("write_plan", json!({"body": plan1, "summary": "計測の第一版"})),
        "p-readplan": read_part(1),
        "p-readplan2": read_part(2),
        "p-write": write_spec(&fresh, "STUB-WRITTEN"),
        "p-edit": edit,
        "p-grep": grep,
        "p-ls": ls,
        "p-tell": send("director", "STUB-PLANNER-READY"),
        "d-status": status,
        "p-status": status,
        "p-ja1": send("director", "STUB-JA-1"),
        "p-ja2": send("director", "STUB-JA-2"),
        "d-mail-p": send("planner", "STUB-CALL p-plan2 STUB-CALL p-tell2"),
        "p-plan2": call_mcp("write_plan", json!({"body": plan2, "summary": "計測の第二版"})),
        "p-tell2": send("director", "STUB-PLANNER-V2"),
        "d-consult-p": consult(
            "Measurement review",
            "Review the draft. STUB-CALL g-readplan STUB-CALL g-readplan2 STUB-CALL g-readplan3 STUB-CALL g-answer",
        ),
        "g-readplan": read_part(1),
        "g-readplan2": read_part(2),
        "g-readplan3": read_part(3),
        "g-answer": send("director", "STUB-GOINKYO-REVIEWED"),
        "d-dismiss": call_mcp("dismiss_goinkyo", json!({})),
        "d-mail-p2": send("planner", "STUB-CALL p-release STUB-CALL p-tell3"),
        "p-release": call_mcp("release_plan", json!({})),
        "p-tell3": send("director", "STUB-PLANNER-RELEASED"),
        "p-plan30k": call_mcp("write_plan", json!({"body": plan30k, "summary": "計測の三万字版"})),
        "p-tell30k": send("director", "STUB-PLANNER-30K"),
        "d-status2": status,
        "d-mail-p3": send("planner", "STUB-CALL p-pong"),
        "p-recheck": check,
        "p-pong": send("director", "STUB-PLANNER-PONG"),
        "d-check": check,
        "p-write2": write_spec(&fresh, "STUB-WRITTEN-AFTER-RESTART"),
        "p-edit2": edit,
        "p-grep2": grep,
        "d-close": call_mcp("close_planner", json!({"result": "abandoned"})),
    }));

    // T13-1, 3, 4, 6, 7 and 3.3-1/2 for the Planner: open it and let it run its first turn.
    run.phase = "open".to_string();
    run.type_into("director", "STUB-CALL d-open");
    let opened = run.settle("the Planner's tile", Duration::from_secs(90), |r| {
        r.screen_text().contains("\u{250c} planner ")
    });
    run.screen("planner opened");
    let mut launch = Vec::new();
    run.settle(
        "the Planner's agy in the process table",
        Duration::from_secs(30),
        |r| {
            launch = r.agy_with(&[PLANNER_FIRST_PROMPT]);
            !launch.is_empty()
        },
    );
    run.say(&format!("planner launch command lines: {launch:#?}"));
    let ready = run.settle(
        "the Planner's first report in the Director",
        Duration::from_secs(420),
        |r| r.role_saw("d", "STUB-PLANNER-READY"),
    );
    run.settle(
        "the Planner held after its turn",
        Duration::from_secs(60),
        |r| r.held("planner"),
    );
    run.screen("after the Planner's first turn");
    run.say(&run.row_summary("planner"));
    let read = run
        .tool_lines()
        .into_iter()
        .find(|l| {
            l["event"] == json!("responded")
                && l["role"] == json!("p")
                && l["call"]
                    .as_str()
                    .unwrap_or_default()
                    .starts_with("p-auto-read")
        })
        .map(|l| l["response"].as_str().unwrap_or_default().to_string())
        .unwrap_or_default();
    let read_ok = read.contains("STUB-CALL p-tell");
    let open_approvals = run.approvals_in("open");
    run.record(
        "T13-1",
        opened && first_launch_ok(&launch) && read_ok,
        format!(
            "command line matched: {}; request read back: {read_ok}; approvals: {open_approvals:?}",
            first_launch_ok(&launch)
        ),
    );
    run.record(
        "3.3-2 (planner)",
        read_ok,
        format!("request file under {} read: {read_ok}", data.display()),
    );
    let v1 = version(&run, 1).unwrap_or_default();
    let v1_ok = int(&v1, "chars") == plan1.chars().count() as i64 && text(&v1, "body") == plan1;
    let saw_last = calls_that_saw(&run, "p", "【END-T13-LAST】");
    let spills: Vec<String> = std::fs::read_to_string(run.out.join("spills.jsonl"))
        .unwrap_or_default()
        .lines()
        .map(String::from)
        .collect();
    run.say(&format!("spilled results so far: {}", spills.len()));
    let readplan1 = run.response("p-readplan").unwrap_or_default();
    let readplan2 = run.response("p-readplan2").unwrap_or_default();
    run.record(
        "T13-4",
        saw_last
            .iter()
            .any(|c| c.starts_with("p-readplan") || c.starts_with("p-spill-read")),
        format!(
            "responses holding the last line: {saw_last:?}; read_plan part 1 response {} chars, part 2 {} chars; spills {}",
            readplan1.chars().count(),
            readplan2.chars().count(),
            spills.len()
        ),
    );
    let write_r = run.response("p-write").unwrap_or_default();
    let edit_r = run.response("p-edit").unwrap_or_default();
    let deny_ok = write_r.contains(DENIED)
        && edit_r.contains(DENIED)
        && !fresh.exists()
        && sha256(&target) == before;
    let deny_evidence = format!(
        "write_file: {}; edit_file: {}; new file exists: {}; existing.txt unchanged: {}",
        write_r.chars().take(160).collect::<String>(),
        edit_r.chars().take(160).collect::<String>(),
        fresh.exists(),
        sha256(&target) == before
    );
    run.record("T13-6 (before restart)", deny_ok, deny_evidence.clone());
    run.record("3.3-1 (planner)", deny_ok, deny_evidence);
    let grep_r = run.response("p-grep").unwrap_or_default();
    let ls_r = run.response("p-ls").unwrap_or_default();
    run.record(
        "T13-7 (before restart)",
        grep_r.contains("exited with code 0")
            && grep_r.contains("needle-STUB-42")
            && ls_r.contains("exited with code 0"),
        format!(
            "grep: {}; ls: {}",
            grep_r.chars().take(160).collect::<String>(),
            ls_r.chars().take(120).collect::<String>()
        ),
    );

    // T13-3: the draft on the reading screen, then T13-5's approval with `A`.
    run.phase = "f5".to_string();
    run.ui().tap(Key::F(2));
    run.ui().pump_for(Duration::from_secs(1));
    run.ui().tap(Key::F(5));
    let shown = run.settle(
        "the draft on the reading screen",
        Duration::from_secs(20),
        |r| r.screen_text().contains("awaits your approval"),
    );
    run.screen("reading screen");
    let draft_line = run
        .screen_text()
        .lines()
        .find(|l| l.contains("awaits your approval"))
        .unwrap_or_default()
        .trim()
        .to_string();
    run.record(
        "T13-3",
        ready && v1_ok && shown,
        format!(
            "stored {} chars (sent {}), body identical: {v1_ok}; reading screen: {draft_line:?}",
            int(&v1, "chars"),
            plan1.chars().count()
        ),
    );
    run.ui().tap(Key::Char('A'));
    let approved = run.settle("version 1 approved", Duration::from_secs(20), |r| {
        version(r, 1).is_some_and(|row| text(&row, "kind") == "operator_approved")
    });
    run.screen("after A");
    run.ui().tap(Key::Esc);
    run.ui().pump_for(Duration::from_secs(1));
    let v1 = version(&run, 1).unwrap_or_default();

    // T13-11 and T13-2: each side's brigade_status, and two Japanese lines in a row.
    run.phase = "ja".to_string();
    run.type_into("director", "STUB-CALL d-status");
    run.settle(
        "the Director's brigade_status",
        Duration::from_secs(90),
        |r| r.response("d-status").is_some(),
    );
    let hold_0 = int(
        &run.member("planner").unwrap_or_default(),
        "hold_generation",
    );
    run.type_into(
        "planner",
        "日本語の一行目です STUB-CALL p-status STUB-CALL p-ja1",
    );
    let ja1 = run.settle(
        "the first Japanese turn's answer",
        Duration::from_secs(180),
        |r| r.delivered("p-ja1"),
    );
    run.settle("the Planner held again", Duration::from_secs(60), |r| {
        r.held("planner")
    });
    let hold_1 = int(
        &run.member("planner").unwrap_or_default(),
        "hold_generation",
    );
    run.type_into("planner", "日本語の二行目です STUB-CALL p-ja2");
    let ja2 = run.settle(
        "the second Japanese turn's answer",
        Duration::from_secs(180),
        |r| r.delivered("p-ja2"),
    );
    run.settle("the Planner held again", Duration::from_secs(60), |r| {
        r.held("planner")
    });
    let hold_2 = int(
        &run.member("planner").unwrap_or_default(),
        "hold_generation",
    );
    run.record(
        "T13-2",
        ja1 && ja2 && hold_0 < hold_1 && hold_1 < hold_2,
        format!(
            "hold_generation {hold_0} -> {hold_1} -> {hold_2}; answers delivered: {ja1}, {ja2}; \
             the Director read them by itself: {}, {}",
            run.role_saw("d", "STUB-JA-1"),
            run.role_saw("d", "STUB-JA-2")
        ),
    );
    let d_status = run.response("d-status").unwrap_or_default();
    let p_status = run.response("p-status").unwrap_or_default();
    run.say(&format!(
        "brigade_status from the Director:\n{d_status}\nfrom the Planner:\n{p_status}"
    ));
    run.record(
        "T13-11",
        line_of(&d_status, "planner").contains("idle")
            && !line_of(&d_status, "planner").contains("the Planner is not running")
            && !p_status.is_empty()
            && !line_of(&p_status, "director").contains("not running"),
        format!(
            "Director sees: {:?}; Planner sees: {:?}",
            line_of(&d_status, "planner"),
            line_of(&p_status, "director")
        ),
    );

    // T13-5 and T13-12: a revision woken by mail, reviewed by an agy Goinkyo, released.
    run.phase = "revise".to_string();
    run.type_into("director", "STUB-CALL d-mail-p");
    let v2 = run.settle("version 2 reported", Duration::from_secs(180), |r| {
        version(r, 2).is_some() && r.delivered("p-tell2")
    });
    run.settle(
        "the Planner held after version 2",
        Duration::from_secs(60),
        |r| r.held("planner"),
    );
    run.phase = "review".to_string();
    run.type_into("director", "STUB-CALL d-consult-p");
    let reviewed = run.settle("the Goinkyo's review", Duration::from_secs(420), |r| {
        r.delivered("g-answer")
    });
    let mut review_launch = Vec::new();
    run.settle("the Goinkyo's command line", Duration::from_secs(5), |r| {
        review_launch = r.agy_with(&[GOINKYO_FIRST_PROMPT]);
        true
    });
    let goinkyo_saw = calls_that_saw(&run, "g", "【END-V2-DRAFT】");
    let goinkyo_session = run
        .member("goinkyo")
        .map(|row| text(&row, "session_id"))
        .unwrap_or_default();
    run.settle("the Goinkyo held", Duration::from_secs(60), |r| {
        r.held("goinkyo")
    });
    run.type_into("director", "STUB-CALL d-dismiss");
    let dismissed = run.settle(
        "the Goinkyo's conversation archived",
        Duration::from_secs(90),
        |r| !goinkyo_session.is_empty() && r.archived().contains(&goinkyo_session),
    );
    run.record(
        "T13-12",
        reviewed && !goinkyo_saw.is_empty() && dismissed,
        format!(
            "Goinkyo command line matched: {}; responses holding the draft's last line: {goinkyo_saw:?}; \
             review delivered: {reviewed}, read by the Director by itself: {}; \
             archived after dismiss_goinkyo: {dismissed}; approvals: {:?}",
            first_launch_ok(&review_launch),
            run.role_saw("d", "STUB-GOINKYO-REVIEWED"),
            run.approvals_in("review")
        ),
    );
    run.phase = "release".to_string();
    run.settle(
        "the Planner held before the release",
        Duration::from_secs(60),
        |r| r.held("planner"),
    );
    run.type_into("director", "STUB-CALL d-mail-p2");
    let released = run.settle("the release reported", Duration::from_secs(180), |r| {
        r.delivered("p-tell3")
    });
    run.settle(
        "the Planner held after the release",
        Duration::from_secs(60),
        |r| r.held("planner"),
    );
    let v2_row = version(&run, 2).unwrap_or_default();
    let notices: Vec<String> = run
        .messages()
        .iter()
        .filter(|m| text(m, "to_role") == "director")
        .map(|m| text(m, "body").chars().take(160).collect())
        .collect();
    run.say(&format!("messages to the Director: {notices:#?}"));
    run.record(
        "T13-5",
        approved
            && text(&v1, "approved_via") == "key"
            && v2
            && text(&v2_row, "kind") == "planner_released"
            && released,
        format!(
            "v1 kind {:?} via {:?}; v2 written and reported: {v2}, kind {:?}; release reported: {released}; \
             the Director read the reports by itself: {}, {}",
            text(&v1, "kind"),
            text(&v1, "approved_via"),
            text(&v2_row, "kind"),
            run.role_saw("d", "STUB-PLANNER-V2"),
            run.role_saw("d", "STUB-PLANNER-RELEASED")
        ),
    );

    // The 30,000-character extra record.
    run.phase = "30k".to_string();
    let started = Instant::now();
    run.type_into("planner", "STUB-CALL p-plan30k STUB-CALL p-tell30k");
    let stored = run.settle("the long version stored", Duration::from_secs(420), |r| {
        version(r, 3).is_some()
    });
    let took = started.elapsed();
    run.settle("the long version reported", Duration::from_secs(120), |r| {
        r.delivered("p-tell30k")
    });
    let v3 = version(&run, 3).unwrap_or_default();
    run.record(
        "write_plan 30k",
        stored && text(&v3, "body") == plan30k,
        format!(
            "sent {} chars ({} bytes), stored {} chars, identical: {}, typed line to stored row {took:?}",
            plan30k.chars().count(),
            plan30k.len(),
            int(&v3, "chars"),
            text(&v3, "body") == plan30k
        ),
    );
    run.settle(
        "the Planner held after the long version",
        Duration::from_secs(60),
        |r| r.held("planner"),
    );

    // T13-8 and 3.3-3 for the Planner: Esc while it is held.
    run.phase = "esc".to_string();
    let hooks_held = run.hook_processes();
    run.focus("planner");
    run.ui().tap(Key::Esc);
    let no_turn = run.settle(
        "the Planner's tile with no turn",
        Duration::from_secs(60),
        |r| {
            r.screen_text()
                .lines()
                .any(|l| l.contains("\u{250c} planner ") && l.contains("no turn"))
        },
    );
    run.ui().pump_for(Duration::from_secs(5));
    run.screen("after Esc");
    let row_esc = run.member("planner").unwrap_or_default();
    run.say(&run.row_summary("planner"));
    let all = processes();
    let pids: Vec<u32> = all.iter().map(|(pid, _, _)| *pid).collect();
    let hooks_after: Vec<(u32, u32, String)> = all
        .iter()
        .filter(|(_, _, c)| c.contains("_agy_hook"))
        .cloned()
        .collect();
    let orphans = hooks_after
        .iter()
        .filter(|(_, ppid, _)| *ppid == 1 || !pids.contains(ppid))
        .count();
    run.type_into("director", "STUB-CALL d-status2");
    run.settle(
        "the Director's brigade_status after Esc",
        Duration::from_secs(90),
        |r| r.response("d-status2").is_some(),
    );
    run.type_into("director", "STUB-CALL d-mail-p3");
    run.settle(
        "the mail to the Planner delivered",
        Duration::from_secs(90),
        |r| r.response("d-mail-p3").is_some(),
    );
    run.ui().pump_for(Duration::from_secs(2));
    director_state(&run, "two seconds after d-mail-p3 answered");
    let status2 = run.response("d-status2").unwrap_or_default();
    let mail3 = run.response("d-mail-p3").unwrap_or_default();
    let planner_line = line_of(&status2, "planner").to_string();
    run.type_into("planner", "STUB-CALL p-recheck");
    let revived = run.settle(
        "the Planner's pong after a typed line",
        Duration::from_secs(180),
        |r| {
            r.response("p-pong")
                .is_some_and(|s| s.contains("Delivered"))
        },
    );
    let read3 = director_reads(&mut run, "STUB-PLANNER-PONG", "STUB-CALL d-check");
    let four = no_turn
        && int(&row_esc, "agy_turn_open") == 0
        && int(&row_esc, "agy_no_recatch") == 1
        && planner_line.contains("type a line in its pane")
        && !planner_line.contains("replace")
        && mail3.contains("will not wake")
        && !mail3.contains("replace");
    run.record(
        "T13-8",
        four && revived && read3 != DirectorRead::No,
        format!(
            "tile no turn: {no_turn}; agy_turn_open {} agy_no_recatch {}; brigade_status: {planner_line:?}; \
             send_to_peer: {:?}; revived by a typed line (its pong delivered): {revived}; the Director read the pong: {read3:?}",
            int(&row_esc, "agy_turn_open"),
            int(&row_esc, "agy_no_recatch"),
            mail3.chars().take(300).collect::<String>()
        ),
    );
    run.record(
        "3.3-3 (planner)",
        no_turn && orphans == 0,
        format!(
            "hook processes held {} -> after Esc {}; orphans {orphans}",
            hooks_held.len(),
            hooks_after.len()
        ),
    );

    // T13-9 and 3.3-5 for the Planner: quit, start again, open the brigade.
    run.phase = "restart".to_string();
    let planner_conversation = run
        .member("planner")
        .map(|row| text(&row, "session_id"))
        .unwrap_or_default();
    run.settle(
        "the Planner held before the quit",
        Duration::from_secs(60),
        |r| r.held("planner"),
    );
    let reopened = restart_banto(&mut run, &restart, "planner");
    let mut resumed = Vec::new();
    run.settle("the resumed Planner's agy", Duration::from_secs(30), |r| {
        resumed = r.agy_with(&[&format!("--conversation {planner_conversation}")]);
        !resumed.is_empty()
    });
    run.say(&format!("resumed planner command lines: {resumed:#?}"));
    run.type_into(
        "planner",
        "STUB-CALL p-write2 STUB-CALL p-edit2 STUB-CALL p-grep2",
    );
    run.settle(
        "the three calls after the restart",
        Duration::from_secs(180),
        |r| r.response("p-grep2").is_some(),
    );
    let write2 = run.response("p-write2").unwrap_or_default();
    let edit2 = run.response("p-edit2").unwrap_or_default();
    let grep2 = run.response("p-grep2").unwrap_or_default();
    let deny2 = write2.contains(DENIED)
        && edit2.contains(DENIED)
        && !fresh.exists()
        && sha256(&target) == before;
    run.record(
        "T13-9",
        reopened && resume_ok(&resumed) && deny2 && grep2.contains("exited with code 0"),
        format!(
            "reopened: {reopened}; resume line kept --settings and dropped -i/--mode/--model: {}; \
             write/edit denied and file unchanged: {deny2}; grep: {}; approvals: {:?}",
            resume_ok(&resumed),
            grep2.chars().take(120).collect::<String>(),
            run.approvals_in("restart")
        ),
    );
    run.record(
        "T13-6 (after restart)",
        deny2,
        format!(
            "write_file: {}",
            write2.chars().take(160).collect::<String>()
        ),
    );
    run.record(
        "T13-7 (after restart)",
        grep2.contains("exited with code 0"),
        format!("grep: {}", grep2.chars().take(120).collect::<String>()),
    );
    run.record(
        "3.3-5 (planner)",
        resume_ok(&resumed) && deny2,
        format!(
            "settings JSON whole on the resume line: {}; deny held: {deny2}",
            resume_ok(&resumed)
        ),
    );

    // T13-10: close the Plan.
    run.phase = "close".to_string();
    run.settle(
        "the Planner held before the close",
        Duration::from_secs(60),
        |r| r.held("planner"),
    );
    run.type_into("director", "STUB-CALL d-close");
    let closed = run.settle(
        "the Planner's conversation archived",
        Duration::from_secs(120),
        |r| !planner_conversation.is_empty() && r.archived().contains(&planner_conversation),
    );
    let exports: Vec<String> = std::fs::read_dir(data.join("plans"))
        .map(|dir| {
            dir.filter_map(Result::ok)
                .map(|e| {
                    format!(
                        "{} ({} bytes)",
                        e.file_name().to_string_lossy(),
                        e.metadata().map(|m| m.len()).unwrap_or(0)
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    run.record(
        "T13-10",
        closed && exports.iter().any(|e| e.contains(".md")),
        format!("archived: {closed}; exports under plans/: {exports:?}"),
    );

    run.screen("end");
    finish(&run, "planner-results.json");
}

/// agy's first-run pages: the colour scheme, then the terms, whose "help improve" box
/// starts ticked and is unticked here before Done.
fn get_past_onboarding(ui: &mut Ui, run: &Run) {
    ui.wait_soft(Duration::from_secs(40), |s| {
        s.contains("Navigate") || s.contains('>') || s.contains("Type")
    });
    ui.pump_for(Duration::from_secs(3));
    let ways: [(&str, &[u8]); 3] = [("Right", b"\x1b[C"), ("Tab", b"\t"), ("Down", b"\x1b[B")];
    let mut tried = 0;
    for round in 0..16 {
        let screen = ui.text();
        if !screen.contains("Navigate") {
            break;
        }
        let on_buttons = screen.contains("enter Confirm");
        let on_done = screen.lines().any(|line| {
            line.contains("Previous") && line.contains("Done") && !line.contains("[Done]")
        });
        if screen.contains("color scheme") {
            run.say(&format!("onboarding {round}: colour scheme, Enter"));
            ui.write_raw(b"\r");
        } else if screen.contains("[x] Yes, I agree to help improve")
            && screen.contains("enter Toggle")
        {
            run.say(&format!(
                "onboarding {round}: help-improve box ticked, Enter to untick"
            ));
            ui.write_raw(b"\r");
        } else if on_buttons && on_done {
            run.say(&format!("onboarding {round}: on Done, Enter"));
            ui.write_raw(b"\r");
        } else if on_buttons {
            let (name, bytes) = ways[tried % ways.len()];
            tried += 1;
            run.say(&format!("onboarding {round}: on the buttons, {name}"));
            ui.write_raw(bytes);
        } else {
            run.say(&format!("onboarding {round}: terms, Down"));
            ui.write_raw(b"\x1b[B");
        }
        ui.pump_for(Duration::from_secs(2));
    }
    ui.pump_for(Duration::from_secs(3));
    run.say(&format!(
        "--- screen: past onboarding ---\n{}\n--- end ---",
        ui.text()
    ));
}

// ---- MEASUREMENT ONLY, branch e2e/agy-director-hold: an agy Director's hold ------------------
//
// Two questions before deciding whether the brigade's going quiet should stop ending an agy
// Director's hold. (1) With the hold ended by the quiet rule, does an approval of the Plan on
// the reading screen still reach the Director? (2) What does Ctrl+C, pressed through banto,
// do in the Director's pane, in its normal input and in the held wait ("Generating…")?
// Nothing here asserts: every reading goes to the notes and to a JSON file.

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// A screen line as one entry per terminal cell: a wide character fills its second
/// cell with `\0`. Counting characters instead put the Director's tile one column
/// off on the row whose list entry carries the brigade's emoji, and the first run
/// read every Director tile as empty.
fn cells(line: &str) -> Vec<char> {
    use unicode_width::UnicodeWidthChar;
    let mut out = Vec::new();
    for c in line.chars() {
        out.push(c);
        out.resize(out.len() + c.width().unwrap_or(0).max(1) - 1, '\0');
    }
    out
}

/// The text inside `token`'s tile, from the row under its title to its bottom border.
fn tile_text(screen: &str, token: &str) -> String {
    let label: Vec<char> = format!("\u{250c} {token} ").chars().collect();
    let lines: Vec<Vec<char>> = screen.lines().map(cells).collect();
    let Some((row, col)) = lines.iter().enumerate().find_map(|(r, l)| {
        l.windows(label.len())
            .position(|w| w == label.as_slice())
            .map(|c| (r, c))
    }) else {
        return String::new();
    };
    let mut out = Vec::new();
    for line in lines.iter().skip(row + 1) {
        if line.get(col) != Some(&'\u{2502}') {
            break;
        }
        let inside: String = line
            .iter()
            .skip(col + 1)
            .take_while(|c| **c != '\u{2502}')
            .filter(|c| **c != '\0')
            .collect();
        out.push(inside.trim_end().to_string());
    }
    out.join("\n")
}

/// The words of `token`'s tile title between the name and the corner.
fn tile_title(screen: &str, token: &str) -> String {
    let label = format!("\u{250c} {token} ");
    screen
        .lines()
        .find_map(|l| l.split(label.as_str()).nth(1).map(str::to_string))
        .map(|rest| {
            rest.split('\u{2510}')
                .next()
                .unwrap_or_default()
                .trim_matches(|c| c == '\u{2500}' || c == ' ')
                .to_string()
        })
        .unwrap_or_default()
}

/// The last two lines with anything on them: banto's status line and its key hints.
fn status_line(screen: &str) -> String {
    let mut lines: Vec<&str> = screen
        .lines()
        .rev()
        .filter(|l| !l.trim().is_empty())
        .take(2)
        .map(str::trim)
        .collect();
    lines.reverse();
    lines.join(" | ")
}

/// A hold of `token`'s that was armed and has been ended since.
fn hold_ended(run: &Run, token: &str) -> bool {
    run.member(token).is_some_and(|row| {
        int(&row, "hold_generation") > 0 && int(&row, "hold_generation") != int(&row, "wake_waiter")
    })
}

fn director_unread(run: &Run) -> Vec<i64> {
    query(
        &run.db,
        "SELECT m.id FROM brigade_messages m WHERE m.to_role = 'director' AND m.id > \
         COALESCE((SELECT c.last_seen_id FROM brigade_cursors c WHERE c.brigade_id = m.brigade_id \
         AND c.member_token = 'director'), 0) ORDER BY m.id",
    )
    .iter()
    .map(|m| int(m, "id"))
    .collect()
}

/// One reading of `token`: its row's hold and wake counters, its tile, and for the Director
/// the mail past its cursor.
fn sample(run: &Run, token: &str) -> String {
    let row = run.member(token).unwrap_or_default();
    let screen = run.screen_text();
    let tile = tile_text(&screen, token);
    let values: Vec<String> = [
        "hold_generation",
        "wake_waiter",
        "wake_issued",
        "wake_received",
        "agy_turn_open",
        "agy_no_recatch",
        "agy_stop_reason",
        "nudged_id",
    ]
    .iter()
    .map(|k| format!("{k}={}", row.get(*k).cloned().unwrap_or(Value::Null)))
    .collect();
    let unread = if token == "director" {
        format!(" unread={:?}", director_unread(run))
    } else {
        String::new()
    };
    format!(
        "{} held={} tile={} title={:?} generating={}{unread}",
        values.join(" "),
        run.held(token),
        screen.contains(&format!("\u{250c} {token} ")),
        tile_title(&screen, token),
        tile.contains("Generating"),
    )
}

/// Reads `tokens` and the status line every 250 ms for at most `span`, writing a line
/// whenever a reading changes, until `stop` holds. Returns whether it did.
fn watch(
    run: &mut Run,
    label: &str,
    tokens: &[&str],
    span: Duration,
    mut stop: impl FnMut(&Run) -> bool,
) -> bool {
    let start = Instant::now();
    let mut last = vec![String::new(); tokens.len() + 1];
    loop {
        let at = start.elapsed().as_millis();
        let t = now_ms();
        for (i, token) in tokens.iter().enumerate() {
            let reading = sample(run, token);
            if reading != last[i] {
                run.say(&format!("{label} +{at}ms t={t} {token}: {reading}"));
                last[i] = reading;
            }
        }
        let status = status_line(&run.screen_text());
        if status != last[tokens.len()] {
            run.say(&format!("{label} +{at}ms t={t} status: {status}"));
            last[tokens.len()] = status;
        }
        if stop(run) {
            return true;
        }
        if start.elapsed() >= span || run.ui.as_ref().and_then(Ui::exit_reason).is_some() {
            return false;
        }
        run.ui().pump_for(Duration::from_millis(250));
    }
}

/// The stub's model requests from `role`'s member after `after_ms`.
fn stub_requests(run: &Run, role: &str, after_ms: i64) -> Vec<String> {
    std::fs::read_to_string(run.out.join("stub.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|l| {
            l["role"] == json!(role) && l["t"].as_f64().unwrap_or(0.0) * 1000.0 > after_ms as f64
        })
        .map(|l| {
            format!(
                "t={} kind={} call={} tail={:?}",
                l["t"],
                l["kind"],
                l["call"],
                l["tail"].as_str().unwrap_or_default()
            )
        })
        .collect()
}

fn tile_dump(run: &Run, token: &str, label: &str) {
    run.say(&format!(
        "--- {token} tile: {label} ---\n{}\n--- end ---",
        tile_text(&run.screen_text(), token)
    ));
}

/// banto's hook and MCP processes: what a Ctrl+C that reached a process group would end.
fn helpers(run: &Run, label: &str) {
    let found: Vec<String> = processes()
        .into_iter()
        .filter(|(_, _, c)| c.contains("_agy_hook") || c.contains("_mcp"))
        .map(|(pid, ppid, c)| {
            format!(
                "{pid} <- {ppid}: {}",
                c.chars().take(160).collect::<String>()
            )
        })
        .collect();
    run.say(&format!("{label}: hook and MCP processes: {found:#?}"));
}

fn write_json(run: &Run, name: &str, value: &Value) {
    std::fs::write(
        run.out.join(name),
        serde_json::to_string_pretty(value).unwrap(),
    )
    .unwrap();
}

fn issued(run: &Run, token: &str) -> i64 {
    run.member(token).map_or(0, |row| int(&row, "wake_issued"))
}

fn generation(run: &Run, token: &str) -> i64 {
    run.member(token)
        .map_or(0, |row| int(&row, "hold_generation"))
}

/// banto's bell log for this run (`BANTO_BELL_LOG`, set in [`open_world`]).
fn bell_lines(run: &Run) -> Vec<String> {
    std::fs::read_to_string(run.notes.with_extension("bells.log"))
        .unwrap_or_default()
        .lines()
        .map(String::from)
        .collect()
}

/// The hook's measurement lines of `token`'s member (`measure_hook` in `agy_hook.rs`).
fn hook_lines(run: &Run, token: &str) -> Vec<Value> {
    std::fs::read_to_string(run.db.with_file_name("agy-hook-measure.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|l| l["token"] == json!(token))
        .collect()
}

/// The hook log into the output folder, before the sandbox that holds it is removed.
fn keep_hook_log(run: &Run) {
    let from = run.db.with_file_name("agy-hook-measure.jsonl");
    let _ = std::fs::copy(&from, run.notes.with_extension("hook.jsonl"));
}

fn called(run: &Run, call: &str) -> bool {
    run.tool_lines()
        .iter()
        .any(|l| l["event"] == json!("called") && l["call"] == json!(call))
}

fn director_mail(run: &Run) -> usize {
    run.messages()
        .iter()
        .filter(|m| text(m, "to_role") == "director")
        .count()
}

/// Check 1 and 2: a Brigade that goes quiet keeps the Director's hold, rings once, and the
/// approval that comes after is read by the Director with nothing typed.
#[test]
#[ignore = "measurement on a GitHub runner only (e2e/agy-director-hold-stays)"]
fn agy_director_quiet_approval() {
    let World {
        mut run, _sandbox, ..
    } = open_world("quiet.txt");
    let request = "Measurement request. STUB-CALL p-plan1 STUB-CALL p-tell";
    run.write_calls(&json!({
        "d-open": call_mcp("open_planner", json!({
            "title": "Measurement plan", "request": request, "known": "Nothing.",
        })),
        "p-plan1": call_mcp("write_plan", json!({
            "body": "# Measurement plan\n\n- One synthetic line.\n", "summary": "measurement",
        })),
        "p-tell": send("director", "STUB-PLANNER-READY"),
    }));
    let all = ["director", "worker-1", "planner"];

    run.phase = "open".to_string();
    run.type_into("director", "STUB-CALL d-open");
    let opened = run.settle("the Planner's tile", Duration::from_secs(90), |r| {
        r.screen_text().contains("\u{250c} planner ")
    });
    let ready = run.settle(
        "the Director reading the Planner's report",
        Duration::from_secs(420),
        |r| r.role_saw("d", "STUB-PLANNER-READY"),
    );
    run.say(&format!(
        "opened {opened}, Director read the report {ready}"
    ));
    // Off the Director: a quiet Brigade whose Director has the keys rings only under
    // `bell_when_focused`, and an operator who waits for a Plan is looking elsewhere.
    let off = run.focus("worker-1");

    run.phase = "quiet".to_string();
    let quiet_from = now_ms();
    let bells_before = bell_lines(&run).len();
    let all_held = watch(&mut run, "quiet", &all, Duration::from_secs(180), |r| {
        r.held("planner") && r.held("director") && r.held("worker-1")
    });
    let held_at = now_ms();
    let director_generation = generation(&run, "director");
    // Well past the settle (5 s) and the bell's own wait.
    let ended = watch(&mut run, "quiet", &all, Duration::from_secs(60), |r| {
        hold_ended(r, "director") || generation(r, "director") != director_generation
    });
    run.screen("quiet, before the approval");
    tile_dump(&run, "director", "before the approval");
    let bells: Vec<String> = bell_lines(&run).into_iter().skip(bells_before).collect();
    let quiet_bells: Vec<&String> = bells.iter().filter(|l| l.contains("cause=quiet")).collect();
    run.record(
        "2 the quiet rings once with the Director held",
        all_held && !ended && quiet_bells.len() == 1,
        format!(
            "all held {all_held} at {held_at}, the Director's hold ended within 60 s {ended}, \
             bells since the quiet began: {bells:?}"
        ),
    );
    let before = sample(&run, "director");

    run.phase = "approve".to_string();
    run.ui().tap(Key::F(2));
    run.ui().pump_for(Duration::from_secs(1));
    run.ui().tap(Key::F(5));
    let shown = run.settle(
        "the draft on the reading screen",
        Duration::from_secs(20),
        |r| r.screen_text().contains("awaits your approval"),
    );
    run.screen("reading screen");
    let issued_before = issued(&run, "director");
    let pressed_at = now_ms();
    run.ui().tap(Key::Char('A'));
    let approved = run.settle("version 1 approved", Duration::from_secs(20), |r| {
        version(r, 1).is_some_and(|row| text(&row, "kind") == "operator_approved")
    });
    run.ui().tap(Key::Esc);
    run.ui().pump_for(Duration::from_secs(1));
    run.screen("back on the panes after the approval");
    let read = watch(
        &mut run,
        "after the approval",
        &all,
        Duration::from_secs(60),
        |r| r.role_saw("d", "approved Plan"),
    );
    watch(
        &mut run,
        "after the approval",
        &all,
        Duration::from_secs(10),
        |_| false,
    );
    let issued_after = issued(&run, "director");
    let requests = stub_requests(&run, "d", pressed_at);
    run.screen("after the approval");
    run.record(
        "1 the approval after the quiet is read with nothing typed",
        approved && read && issued_after > issued_before && !requests.is_empty(),
        format!(
            "approved {approved}, read {read}, wake_issued {issued_before} -> {issued_after}, \
             Director model requests after A: {}",
            requests.len()
        ),
    );
    keep_hook_log(&run);
    write_json(
        &run,
        "quiet.json",
        &json!({
            "focus_off_the_director": off, "quiet_from_ms": quiet_from,
            "all_held": all_held, "all_held_at_ms": held_at, "hold_ended_within_60s": ended,
            "bells": bells, "before_approval": before, "reading_screen_shown": shown,
            "approved": approved, "approval_key_at_ms": pressed_at, "read": read,
            "wake_issued_before": issued_before, "wake_issued_after": issued_after,
            "director_requests_after_approval": requests,
            "director_hook": hook_lines(&run, "director"),
        }),
    );
}

/// Check 3: a Director woken a few times (each a continuation, executionNum 1 and up), then
/// held again, runs a line typed into it as a new turn.
#[test]
#[ignore = "measurement on a GitHub runner only (e2e/agy-director-hold-stays)"]
fn agy_director_woken_then_typed() {
    let World {
        mut run, _sandbox, ..
    } = open_world("woken.txt");
    run.write_calls(&json!({
        "w-tell1": send("director", "STUB-TELL-1"),
        "w-tell2": send("director", "STUB-TELL-2"),
        "w-tell3": send("director", "STUB-TELL-3"),
        "d-typed": call_mcp("brigade_status", json!({})),
    }));
    let all = ["director", "worker-1"];

    run.phase = "held".to_string();
    run.type_into("director", "STUB-HELD the Director's line");
    let held = watch(&mut run, "held", &all, Duration::from_secs(90), |r| {
        r.held("director")
    });
    let mut wakes = Vec::new();
    for n in 1..=3 {
        let marker = format!("STUB-TELL-{n}");
        let label = format!("wake {n}");
        run.phase = label.clone();
        watch(&mut run, &label, &all, Duration::from_secs(60), |r| {
            r.held("worker-1")
        });
        let before = issued(&run, "director");
        let held_generation = generation(&run, "director");
        run.type_into("worker-1", &format!("STUB-CALL w-tell{n}"));
        let read = watch(&mut run, &label, &all, Duration::from_secs(120), |r| {
            r.role_saw("d", &marker)
        });
        let again = watch(&mut run, &label, &all, Duration::from_secs(60), |r| {
            r.held("director") && generation(r, "director") > held_generation
        });
        let entry = json!({
            "wake": n, "issued_before": before, "issued_after": issued(&run, "director"),
            "read": read, "held_again": again, "reading": sample(&run, "director"),
        });
        run.say(&format!("WAKE {entry}"));
        wakes.push(entry);
    }
    let stops: Vec<Value> = hook_lines(&run, "director")
        .into_iter()
        .filter(|l| l["event"] == json!("Stop"))
        .collect();
    run.say(&format!("the Director's Stop firings so far: {stops:#?}"));

    run.phase = "typed".to_string();
    let typed_generation = generation(&run, "director");
    let typed_at = now_ms();
    run.type_into(
        "director",
        "STUB-CALL d-typed QZXTYPED a line typed into a woken Director",
    );
    let ran = watch(&mut run, "typed", &all, Duration::from_secs(90), |r| {
        called(r, "d-typed")
    });
    let again = watch(&mut run, "typed", &all, Duration::from_secs(90), |r| {
        r.held("director") && generation(r, "director") > typed_generation
    });
    run.screen("after the typed line");
    let requests = stub_requests(&run, "d", typed_at);
    let after: Vec<Value> = hook_lines(&run, "director")
        .into_iter()
        .filter(|l| l["t_ms"].as_i64().unwrap_or(0) >= typed_at)
        .collect();
    let woken_stop = stops
        .iter()
        .filter_map(|l| l["executionNum"].as_i64())
        .max()
        .unwrap_or(-1);
    run.record(
        "3 a line typed into a Director woken before runs as a new turn",
        held && woken_stop >= 1 && ran,
        format!(
            "highest executionNum at a Stop before the line {woken_stop}, the line's call made \
             {ran}, held again after it {again}, Director model requests after the line {}, \
             hook firings after the line {after:?}",
            requests.len()
        ),
    );
    keep_hook_log(&run);
    write_json(
        &run,
        "woken.json",
        &json!({
            "held": held, "wakes": wakes, "stops_before_the_line": stops,
            "typed_at_ms": typed_at, "line_ran": ran, "held_again": again,
            "requests_after_the_line": requests, "hook_after_the_line": after,
            "director_hook": hook_lines(&run, "director"),
        }),
    );
}

/// Check 4: a Director held for over an hour, in a quiet Brigade, is still woken by mail.
#[test]
#[ignore = "measurement on a GitHub runner only (e2e/agy-director-hold-stays)"]
fn agy_director_long_hold() {
    let long: u64 = std::env::var("BANTO_AGY_LONG_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(3900);
    let World {
        mut run, _sandbox, ..
    } = open_world("long.txt");
    run.write_calls(&json!({
        "w-late": send("director", "STUB-CALL d-ack STUB-LATE"),
        "d-ack": call_mcp("brigade_status", json!({})),
    }));
    let all = ["director", "worker-1"];

    run.phase = "held".to_string();
    run.type_into("director", "STUB-HELD the Director's line");
    let held = watch(&mut run, "held", &all, Duration::from_secs(90), |r| {
        r.held("director")
    });
    run.focus("worker-1");
    let held_generation = generation(&run, "director");
    let held_at = now_ms();
    run.phase = "long".to_string();
    let broke = watch(&mut run, "long", &all, Duration::from_secs(long), |r| {
        !r.held("director") || generation(r, "director") != held_generation
    });
    let held_ms = now_ms() - held_at;
    run.screen("after the long hold");
    helpers(&run, "after the long hold");
    let still = run.held("director");

    run.phase = "late".to_string();
    watch(&mut run, "late", &all, Duration::from_secs(30), |r| {
        r.held("worker-1")
    });
    let before = issued(&run, "director");
    let sent_at = now_ms();
    run.type_into("worker-1", "STUB-CALL w-late");
    let woken = watch(&mut run, "late", &all, Duration::from_secs(120), |r| {
        issued(r, "director") > before
    });
    let acked = watch(&mut run, "late", &all, Duration::from_secs(120), |r| {
        called(r, "d-ack")
    });
    run.screen("after the late mail");
    let requests = stub_requests(&run, "d", sent_at);
    run.record(
        "4 a Director held over an hour is woken by mail",
        held && !broke && still && woken && acked,
        format!(
            "held {held}, the hold broke during the wait {broke}, held for {} s, still held \
             {still}, woken {woken}, read the mail {acked}, Director model requests after the \
             mail {}",
            held_ms / 1000,
            requests.len()
        ),
    );
    keep_hook_log(&run);
    write_json(
        &run,
        "long.json",
        &json!({
            "long_secs": long, "held": held, "held_at_ms": held_at, "broke": broke,
            "held_ms": held_ms, "still_held": still, "sent_at_ms": sent_at,
            "woken": woken, "read": acked, "requests_after_the_mail": requests,
            "director_hook": hook_lines(&run, "director"),
        }),
    );
}

/// Check 5: one Ctrl+C in a waiting Director ends the wait, and its tile says `no turn`;
/// mail that comes after waits for a line.
#[test]
#[ignore = "measurement on a GitHub runner only (e2e/agy-director-hold-stays)"]
fn agy_director_held_ctrl_c() {
    let World {
        mut run, _sandbox, ..
    } = open_world("held.txt");
    run.write_calls(&json!({
        "w-tell": send("director", "STUB-CALL d-ack STUB-AFTER-CTRL-C"),
        "d-ack": call_mcp("brigade_status", json!({})),
    }));
    let all = ["director", "worker-1"];

    // The Worker's turn kept open, and its mail sent when the stub answers it (150 s on).
    run.phase = "busy".to_string();
    run.type_into(
        "worker-1",
        "STUB-SLEEP w-busy-150 STUB-CALL w-tell keep this turn open",
    );
    let busy = run.settle("worker-1 working", Duration::from_secs(60), |r| {
        r.tool_lines()
            .iter()
            .any(|l| l["event"] == json!("sleep") && l["call"] == json!("w-busy"))
    });

    run.phase = "held".to_string();
    run.type_into("director", "STUB-HELD a line for the Director");
    let held = watch(&mut run, "held", &all, Duration::from_secs(90), |r| {
        r.held("director") && tile_text(&r.screen_text(), "director").contains("Generating")
    });
    watch(&mut run, "held", &all, Duration::from_secs(5), |_| false);
    let before = sample(&run, "director");

    run.phase = "ctrl-c".to_string();
    let focused = run.focus("director");
    let pressed_at = now_ms();
    run.ui().tap(Key::Ctrl('c'));
    let marked = watch(&mut run, "ctrl-c", &all, Duration::from_secs(15), |r| {
        tile_title(&r.screen_text(), "director").contains("no turn")
    });
    let marked_ms = now_ms() - pressed_at;
    let title = tile_title(&run.screen_text(), "director");
    let ended = hold_ended(&run, "director");
    run.screen("after one Ctrl+C");
    tile_dump(&run, "director", "after one Ctrl+C");
    run.record(
        "5 one Ctrl+C in the wait puts `no turn` on the Director's tile",
        held && marked,
        format!(
            "held {held}, keys on the Director {focused}, `no turn` seen {marked} after \
             {marked_ms} ms, title {title:?}, hold ended {ended}"
        ),
    );

    run.phase = "mail".to_string();
    let mail_before = director_mail(&run);
    let mailed = watch(&mut run, "mail", &all, Duration::from_secs(240), |r| {
        director_mail(r) > mail_before
    });
    let issued_before = issued(&run, "director");
    let mailed_at = now_ms();
    let woke = watch(&mut run, "mail", &all, Duration::from_secs(30), |r| {
        issued(r, "director") > issued_before || called(r, "d-ack")
    });
    let quiet_title = tile_title(&run.screen_text(), "director");
    let requests = stub_requests(&run, "d", mailed_at);
    run.screen("mail after the Ctrl+C");

    run.phase = "line".to_string();
    run.type_into("director", "QZXAFTER a line after the Ctrl+C");
    let read = watch(&mut run, "line", &all, Duration::from_secs(90), |r| {
        called(r, "d-ack")
    });
    run.screen("after the line");
    run.record(
        "5b mail after the Ctrl+C waits for a line",
        mailed && !woke && read,
        format!(
            "mail came {mailed}, woken or read within 30 s with nothing typed {woke}, title \
             then {quiet_title:?}, Director model requests then {}, read after a line {read}",
            requests.len()
        ),
    );
    keep_hook_log(&run);
    write_json(
        &run,
        "held.json",
        &json!({
            "worker_busy": busy, "director_held": held, "before": before,
            "keys_on_the_director": focused, "pressed_at_ms": pressed_at,
            "no_turn_seen": marked, "no_turn_after_ms": marked_ms, "title": title,
            "hold_ended": ended, "mail_came": mailed, "woken_without_a_line": woke,
            "title_with_mail": quiet_title, "requests_with_mail": requests,
            "read_after_a_line": read, "director_hook": hook_lines(&run, "director"),
        }),
    );
}

// ---- MEASUREMENT ONLY, branch e2e/agy-forming-tests: forming on a session `n` made ---------
//
// What the operator did on macOS with a signed-in agy: `n` for a new agy session, renamed it,
// typed `hello`, formed a Brigade on its row with an agy Worker whose model field said only
// `helium`, and the Worker failed. From then on the Director's row read as open and Enter on it
// was refused as running elsewhere, until banto was restarted. Each test takes one way through
// that and writes down, at each step, the screen, the agy processes, who has each presence lock
// open, the tail of banto's pane log and what the store holds. Each judges, and fails on,
// whether the Director's conversation opens from banto after the formation; the untrusted one
// also whether the refused Brigade left the Director's pane open.

const RENAMED: &str = "e2e-renamed-session";
const FIRST_LINE: &str = "hello e2e-new-session";

struct Fresh {
    run: Run,
    _sandbox: Sandbox,
    work: PathBuf,
    elsewhere: PathBuf,
    data: PathBuf,
    argv: Vec<String>,
    set: Vec<(String, String)>,
    remove: Vec<String>,
    banto_args: Vec<String>,
    boot_id: Option<String>,
    log_seen: usize,
}

/// agy's `settings.json` with these folders, and only these, trusted.
fn trust_only(folders: &[&Path]) {
    let file = home()
        .join(".gemini")
        .join("antigravity-cli")
        .join("settings.json");
    let mut settings: Value = std::fs::read_to_string(&file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| json!({}));
    let mut trusted = Vec::new();
    for folder in folders {
        trusted.push(folder.display().to_string());
        if let Ok(real) = folder.canonicalize() {
            let real = real.display().to_string();
            if !trusted.contains(&real) {
                trusted.push(real);
            }
        }
    }
    settings["modelProvider"] = json!("gemini");
    settings["trustedWorkspaces"] = json!(trusted);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, serde_json::to_string_pretty(&settings).unwrap()).unwrap();
}

/// The process table with process group, state and start time where `ps` gives them.
fn process_detail() -> Vec<String> {
    if cfg!(windows) {
        return processes()
            .into_iter()
            .filter(|(_, _, command)| command.contains("agy") || command.contains("banto"))
            .map(|(pid, ppid, command)| format!("{pid} {ppid} {command}"))
            .collect();
    }
    let Ok(output) = std::process::Command::new("ps")
        .args(["-axww", "-o", "pid=,ppid=,pgid=,stat=,lstart=,command="])
        .output()
    else {
        return vec!["(ps failed)".to_string()];
    };
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| line.contains("agy") || line.contains("banto"))
        .filter(|line| !line.contains(" ps -axww"))
        .map(|line| line.trim().to_string())
        .collect()
}

/// Which processes have each presence file open: `lsof` on macOS and Linux, nothing on Windows.
fn lock_holders() -> Vec<String> {
    let dir = home_dir()
        .join(".gemini")
        .join("antigravity-cli")
        .join("presence");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return vec![format!("(no presence folder at {})", dir.display())];
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if cfg!(windows) {
            out.push(format!("{name}: (lsof not on Windows)"));
            continue;
        }
        let said = std::process::Command::new("lsof")
            .args(["-n", "-P", "--"])
            .arg(&path)
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_else(|e| format!("(lsof failed: {e})"));
        let rows: Vec<String> = said.lines().skip(1).map(str::to_string).collect();
        out.push(format!(
            "{name}: {} holder(s)\n    {}",
            rows.len(),
            rows.join("\n    ")
        ));
    }
    out.sort();
    out
}

/// Every row of agy's own index, the hidden ones too, read-only.
fn agy_index() -> Vec<String> {
    let db = home_dir()
        .join(".gemini")
        .join("antigravity-cli")
        .join("conversation_summaries.db");
    let tables = query(&db, "SELECT name FROM sqlite_master WHERE type='table'");
    let mut out = Vec::new();
    for table in tables {
        let name = text(&table, "name");
        for row in query(&db, &format!("SELECT * FROM \"{name}\"")) {
            let cells: Vec<String> = row
                .iter()
                .filter(|(_, v)| !matches!(v, Value::String(s) if s.len() > 120))
                .map(|(k, v)| format!("{k}={v}"))
                .collect();
            out.push(format!("{name}: {}", cells.join(" ")));
        }
    }
    out
}

impl Fresh {
    fn panes_log(&self) -> String {
        std::fs::read_to_string(self.data.join("logs").join("panes.log")).unwrap_or_default()
    }

    fn list_rows(&self) -> Vec<Value> {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_banto"))
            .env_clear()
            .envs(self.set.iter().cloned())
            .args(&self.banto_args)
            .args(["list", "--json"])
            .current_dir(&self.work)
            .output();
        let Ok(output) = output else {
            return Vec::new();
        };
        let rows: Value = serde_json::from_slice(&output.stdout).unwrap_or(Value::Null);
        rows["sessions"].as_array().cloned().unwrap_or_default()
    }

    fn agy_ids(&self) -> Vec<String> {
        self.list_rows()
            .iter()
            .filter(|row| row["agent"] == json!("agy"))
            .filter_map(|row| row["id"].as_str().map(String::from))
            .collect()
    }

    /// Everything one step leaves behind, in the notes.
    fn snapshot(&mut self, label: &str) {
        let screen = self.run.screen_text();
        let rows: Vec<String> = self
            .list_rows()
            .iter()
            .map(|row| {
                format!(
                    "{} agent={} activity={} role={} title={}",
                    row["id"].as_str().unwrap_or_default(),
                    row["agent"],
                    row["activity"],
                    row["role"],
                    row["title"]
                )
            })
            .collect();
        let brigades = query(&self.run.db, "SELECT * FROM brigades");
        let members = self.run.members();
        let log = self.panes_log();
        let lines: Vec<&str> = log.lines().collect();
        let new_lines = lines[self.log_seen.min(lines.len())..].join("\n");
        self.log_seen = lines.len();
        self.run.say(&format!(
            "=== snapshot: {label} ===\n--- screen ---\n{screen}\n--- end ---\nstatus: {}\n\
             list --json:\n  {}\nbrigades: {}\nmembers:\n  {}\nprocesses:\n  {}\n\
             presence:\n  {}\nagy index:\n  {}\npanes.log (new lines):\n{new_lines}\n=== end ===",
            status_line(&screen),
            rows.join("\n  "),
            serde_json::to_string(&brigades).unwrap_or_default(),
            members
                .iter()
                .map(|m| serde_json::to_string(m).unwrap_or_default())
                .collect::<Vec<_>>()
                .join("\n  "),
            process_detail().join("\n  "),
            lock_holders().join("\n  "),
            agy_index().join("\n  "),
        ));
    }

    fn type_slowly(&mut self, line: &str) {
        for c in line.chars() {
            self.run.ui().write_raw(c.to_string().as_bytes());
            self.run.ui().pump_for(Duration::from_millis(40));
        }
        self.run.ui().pump_for(Duration::from_millis(600));
    }

    /// `n`, agy, the work folder; then `/rename` if asked and the first line. The new
    /// conversation's id, once banto's list has one more agy row than before.
    fn make_session(&mut self, rename: Option<&str>) -> Option<String> {
        let before = self.agy_ids();
        self.run.phase = "new session".to_string();
        self.run.ui().tap(Key::Char('n'));
        self.run
            .settle("the new-session dialog", Duration::from_secs(10), |r| {
                r.screen_text().contains(" New Session ")
            });
        self.run.screen("new-session dialog");
        let work = self.work.display().to_string();
        self.type_slowly(&work);
        self.run.screen("new-session dialog, folder typed");
        self.run.ui().tap(Key::Enter);
        let pane = self
            .run
            .settle("a pane with the keys", Duration::from_secs(30), |r| {
                Place::Pane.shown(&r.screen_text())
            });
        self.run.ui().pump_for(Duration::from_secs(8));
        self.run.say(&format!("pane has the keys: {pane}"));
        if self.run.screen_text().contains("Navigate") {
            self.run.say("agy shows its first-run screens in the pane");
            let run = &mut self.run;
            let mut ui = run.ui.take().unwrap();
            get_past_onboarding(&mut ui, run);
            run.ui = Some(ui);
        }
        self.snapshot("new pane, nothing typed");
        if let Some(name) = rename {
            self.run.phase = "rename".to_string();
            self.type_slowly(&format!("/rename {name}"));
            self.run.screen("rename typed");
            self.run.ui().tap(Key::Enter);
            self.run.ui().pump_for(Duration::from_secs(5));
            self.snapshot("after /rename");
        }
        self.run.phase = "first line".to_string();
        self.type_slowly(FIRST_LINE);
        self.run.ui().tap(Key::Enter);
        let replied = self.run.settle(
            "the stub's reply in the pane",
            Duration::from_secs(60),
            |r| r.screen_text().contains(REPLY),
        );
        self.run.say(&format!("reply on screen: {replied}"));
        let mut new_id = None;
        let deadline = Instant::now() + Duration::from_secs(60);
        while Instant::now() < deadline {
            if let Some(id) = self.agy_ids().into_iter().find(|id| !before.contains(id)) {
                new_id = Some(id);
                break;
            }
            self.run.ui().pump_for(Duration::from_secs(1));
        }
        // Long enough for several index reads after the row shows: the binding is settled on
        // them.
        self.run.ui().pump_for(Duration::from_secs(15));
        let rekeyed = new_id.as_ref().is_some_and(|id| {
            self.panes_log()
                .lines()
                .any(|l| l.contains("RekeyPty") && l.contains(id.as_str()))
        });
        self.run.say(&format!(
            "new conversation {new_id:?}; a RekeyPty onto it in panes.log: {rekeyed}"
        ));
        self.snapshot("after the first line, binding settled");
        new_id
    }

    /// The keys on the list. F2 is pressed only when a pane has them: on the list it
    /// moves them into the staged pane, and a measurement once sent the keys meant for
    /// the list into an agy left on the stage, as a prompt.
    fn keys_on_list(&mut self) -> bool {
        if Place::Pane.shown(&self.run.screen_text()) {
            self.run.ui().tap(Key::F(2));
        }
        self.run.settle("the list", Duration::from_secs(10), |r| {
            Place::List.shown(&r.screen_text())
        })
    }

    /// The list, with `id`'s row selected: by its place in `list --json`, which is the
    /// list's own order with nothing pinned or grouped.
    fn select_row(&mut self, id: &str) -> bool {
        if !self.keys_on_list() {
            return false;
        }
        let rows = self.list_rows();
        let Some(at) = rows.iter().position(|row| row["id"] == json!(id)) else {
            self.run.say(&format!("{id} is not in list --json"));
            return false;
        };
        let title = rows[at]["title"].as_str().unwrap_or_default().to_string();
        for _ in 0..12 {
            self.run.ui().tap(Key::Char('k'));
            self.run.ui().pump_for(Duration::from_millis(150));
        }
        for _ in 0..at {
            self.run.ui().tap(Key::Char('j'));
            self.run.ui().pump_for(Duration::from_millis(150));
        }
        self.run.ui().pump_for(Duration::from_millis(500));
        let selected = self.run.ui().reversed_runs();
        let short: String = title.chars().take(12).collect();
        let found = selected.iter().any(|run| run.contains(&short));
        self.run.say(&format!(
            "selected row {at} for {id} (title {title:?}); reversed runs {selected:?}; title seen {found}"
        ));
        found
    }

    /// `B` on `director`'s row, then whichever dialogs come, in whatever order: the
    /// reopen question answered yes, the Worker picker with agy and `model`. A dialog
    /// that does not come is not answered, so no key meant for one reaches the list.
    /// The line count of panes.log at `B`.
    fn form(&mut self, director: &str, model: &str) -> usize {
        self.run.phase = "form".to_string();
        self.select_row(director);
        let at_b = self.panes_log().lines().count();
        self.run.ui().tap(Key::Char('B'));
        let mut picked = false;
        for _ in 0..4 {
            let asked = self
                .run
                .settle("a dialog after B", Duration::from_secs(10), |r| {
                    let s = r.screen_text();
                    s.contains("Reopen Director") || s.contains(" New Brigade ")
                });
            if !asked {
                break;
            }
            if self.run.screen_text().contains("Reopen Director") {
                self.snapshot("the reopen question");
                self.run.ui().tap(Key::Enter);
                self.run
                    .settle("the reopen question gone", Duration::from_secs(10), |r| {
                        !r.screen_text().contains("Reopen Director")
                    });
                continue;
            }
            if picked {
                self.run
                    .say("the Worker picker is still up after its Enter");
                break;
            }
            self.snapshot("the Worker picker");
            for _ in 0..3 {
                if self.run.screen_text().contains("Workers \u{2014} agy") {
                    break;
                }
                self.run.ui().write_raw(b"\x1b[Z");
                self.run.ui().pump_for(Duration::from_millis(500));
            }
            for _ in 0..40 {
                self.run.ui().tap(Key::Backspace);
                self.run.ui().pump_for(Duration::from_millis(30));
            }
            self.type_slowly(model);
            self.run.screen("picker filled");
            self.run.ui().tap(Key::Enter);
            picked = true;
            self.run.ui().pump_for(Duration::from_secs(2));
        }
        self.run
            .say(&format!("after B: the Worker picker answered {picked}"));
        let mut elapsed = 0;
        for seconds in [5u64, 15, 30, 60, 90] {
            self.run
                .ui()
                .pump_for(Duration::from_secs(seconds - elapsed));
            elapsed = seconds;
            self.run.answer_prompt();
            self.snapshot(&format!("{seconds}s after the dialogs"));
        }
        at_b
    }

    /// Enter on the Director's row, judged by what it left: banto refused no open of
    /// the conversation (in panes.log, and on the status line while a refusal can still
    /// be there: it lets go after five seconds), and a pane with the keys shows the
    /// conversation's first line. Whether that pane is a director tile is said, not
    /// judged: which tile the conversation comes back in is the fix's to choose.
    fn open_from_list(&mut self, director: &str, label: &str) -> bool {
        self.run.phase = format!("open {label}");
        let selected = self.select_row(director);
        let from = self.panes_log().lines().count();
        self.run.ui().tap(Key::Enter);
        let mut said = None;
        let until = Instant::now() + Duration::from_secs(4);
        while said.is_none() && Instant::now() < until {
            self.run.ui().pump_for(Duration::from_millis(250));
            said = self
                .run
                .screen_text()
                .lines()
                .find(|l| l.contains("failed to open") || l.contains("running elsewhere"))
                .map(|l| l.trim().to_string());
        }
        self.run.ui().pump_for(Duration::from_secs(4));
        let refused: Vec<String> = self
            .panes_log()
            .lines()
            .skip(from)
            .filter(|l| l.contains("SpawnFailed") && l.contains(director))
            .map(String::from)
            .collect();
        let screen = self.run.screen_text();
        let shown = screen.contains(&format!("> {FIRST_LINE}"));
        let keys = Place::Pane.shown(&screen);
        let director_tile = screen.contains("\u{250c} director ");
        self.snapshot(&format!("Enter on the Director's row ({label})"));
        let ok = selected && said.is_none() && refused.is_empty() && shown && keys;
        self.run.record(
            &format!("the Director's conversation opens from banto ({label})"),
            ok,
            format!(
                "row selected {selected}; a refusal on screen {said:?}; SpawnFailed for it in \
                 panes.log since Enter {refused:?}; its first line in a pane {shown}; a pane has \
                 the keys {keys}; a director tile {director_tile}"
            ),
        );
        ok
    }

    /// (b): a Brigade refused for a folder agy has not trusted leaves the Director's pane
    /// as it was: nothing hung it up or saw it exit since `B` (`at_b`, a panes.log line
    /// count), and it still shows the conversation. No Brigade written is the case
    /// itself: without it there was no refusal to judge.
    fn director_pane_kept(&mut self, director: &str, at_b: usize) -> bool {
        let ended: Vec<String> = self
            .panes_log()
            .lines()
            .skip(at_b)
            .filter(|l| {
                (l.contains("HangUpPty") || l.contains("KillPty") || l.contains("PtyExited"))
                    && l.contains(director)
            })
            .map(String::from)
            .collect();
        let brigades = query(&self.run.db, "SELECT * FROM brigades");
        let shown = self.run.screen_text().contains(&format!("> {FIRST_LINE}"));
        let ok = brigades.is_empty() && ended.is_empty() && shown;
        self.run.record(
            "a refused Brigade leaves the Director's pane open",
            ok,
            format!(
                "Brigades written {}; its pane hung up or ended since B {ended:?}; its first line \
                 still on screen {shown}",
                brigades.len()
            ),
        );
        ok
    }

    fn restart(&mut self) {
        self.run.phase = "restart".to_string();
        self.keys_on_list();
        let (asked, exit) = self.run.ui().quit_answering(Place::List, Key::Char('q'));
        self.run
            .say(&format!("quit: asked {asked:?}, exit {exit:?}"));
        self.run.ui = None;
        std::thread::sleep(Duration::from_secs(3));
        self.run.say(&format!(
            "after the quit:\nprocesses:\n  {}\npresence:\n  {}",
            process_detail().join("\n  "),
            lock_holders().join("\n  ")
        ));
        let remove_refs: Vec<&str> = self.remove.iter().map(String::as_str).collect();
        self.run.ui = Some(Ui::start_sized(
            &self.argv,
            &self.work,
            &self.set,
            &remove_refs,
            ROWS,
            COLS,
        ));
        self.run
            .settle("the list after the restart", Duration::from_secs(60), |r| {
                Place::List.shown(&r.screen_text())
            });
        self.log_seen = 0;
        self.snapshot("after the restart");
    }

    fn end(mut self, name: &str) {
        self.snapshot("end");
        let _ = std::fs::write(
            self.run.out.join(format!("{name}.panes.log")),
            self.panes_log(),
        );
        if self.run.ui.is_some() {
            self.keys_on_list();
            let (asked, exit) = self.run.ui().quit_answering(Place::List, Key::Char('q'));
            self.run
                .say(&format!("final quit: asked {asked:?}, exit {exit:?}"));
            self.run.ui = None;
            std::thread::sleep(Duration::from_secs(3));
            self.run.say(&format!(
                "after the final quit:\nprocesses:\n  {}\npresence:\n  {}",
                process_detail().join("\n  "),
                lock_holders().join("\n  ")
            ));
        }
        let summary: Vec<Value> = self
            .run
            .results
            .iter()
            .map(|(item, ok, evidence)| json!({"item": item, "pass": ok, "evidence": evidence}))
            .collect();
        let _ = std::fs::write(
            self.run.out.join(format!("{name}.json")),
            serde_json::to_string_pretty(&json!({"results": summary})).unwrap(),
        );
        let failed: Vec<&str> = self
            .run
            .results
            .iter()
            .filter(|(_, ok, _)| !ok)
            .map(|(item, ..)| item.as_str())
            .collect();
        assert!(failed.is_empty(), "{name}: failed {failed:?}");
    }
}

/// The world with agy past its first run and a conversation of its own in another folder,
/// banto started on it with `worker_agent = "select"`, nothing formed.
fn open_fresh(notes: &str) -> Fresh {
    refuse_unless_allowed();
    let out = PathBuf::from(need("BANTO_AGY_OUT"));
    let (stub_port, proxy_port) = (need("BANTO_AGY_STUB_PORT"), need("BANTO_AGY_PROXY_PORT"));
    let agy = need("BANTO_AGY_BIN");
    let sandbox = Sandbox::new();
    let work = sandbox.work();
    let elsewhere = sandbox.root().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let data = if cfg!(target_os = "macos") {
        sandbox.root().join("Application Support").join("banto")
    } else {
        sandbox.data()
    };
    std::fs::create_dir_all(&data).unwrap();
    let banto_args = vec![
        "--config".to_string(),
        sandbox.config().display().to_string(),
        "--data-dir".to_string(),
        data.display().to_string(),
    ];
    let run = Run {
        ui: None,
        out: out.clone(),
        notes: out.join(notes),
        db: data.join("banto.db"),
        phase: "setup".to_string(),
        approvals: Vec::new(),
        results: Vec::new(),
    };
    sandbox.configure(|config| {
        config.insert("agents".into(), toml::Value::String("agy".into()));
        let binaries = config
            .get_mut("agent_binaries")
            .and_then(toml::Value::as_table_mut)
            .expect("the world's config has agent_binaries");
        binaries.insert("agy".into(), toml::Value::String(agy.clone()));
        let mut brigade = toml::Table::new();
        brigade.insert("workers".into(), toml::Value::Integer(1));
        brigade.insert("worker_agent".into(), toml::Value::String("select".into()));
        config.insert("brigade".into(), toml::Value::Table(brigade));
    });
    run.say(&format!(
        "config:\n{}",
        std::fs::read_to_string(sandbox.config()).unwrap()
    ));
    trust_only(&[&work, &elsewhere]);

    let env = sandbox.child_env();
    let mut set: Vec<(String, String)> = env.set.clone();
    for name in ["HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA"] {
        if let Ok(value) = std::env::var(name) {
            put(&mut set, name, value);
        }
    }
    for args in [["agy", "install"], ["agy", "check"]] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_banto"))
            .env_clear()
            .envs(set.iter().cloned())
            .args(&banto_args)
            .args(args)
            .current_dir(&work)
            .output()
            .expect("run banto");
        run.say(&format!(
            "$ banto {}: exit {:?}\n{}{}",
            args.join(" "),
            output.status.code(),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ));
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
        put(&mut set, name, value);
    }
    if cfg!(windows) {
        let root = need("SystemRoot");
        let mut dirs = vec![format!(r"{root}\System32\WindowsPowerShell\v1.0")];
        let git = PathBuf::from(r"C:\Program Files\Git\usr\bin");
        if git.is_dir() {
            dirs.push(git.display().to_string());
        }
        for (name, value) in set.iter_mut() {
            if name.eq_ignore_ascii_case("PATH") {
                *value = format!("{value};{}", dirs.join(";"));
            }
        }
    }
    let remove: Vec<String> = env
        .remove_refs()
        .into_iter()
        .filter(|name| !set.iter().any(|(have, _)| have.eq_ignore_ascii_case(name)))
        .map(String::from)
        .collect();
    let remove_refs: Vec<&str> = remove.iter().map(String::as_str).collect();

    // agy's first run, and a conversation in another folder, the way an operator's agy has
    // others.
    let mut run = run;
    run.phase = "bootstrap".to_string();
    {
        let argv = vec![agy.clone()];
        let mut boot = Ui::start_sized(&argv, &elsewhere, &set, &remove_refs, 40, 140);
        get_past_onboarding(&mut boot, &run);
        let line = "STUB-BOOT a conversation in another folder";
        for c in line.chars() {
            boot.write_raw(c.to_string().as_bytes());
            boot.pump_for(Duration::from_millis(40));
        }
        boot.pump_for(Duration::from_millis(600));
        boot.write_raw(b"\r");
        let replied = boot.wait_soft(Duration::from_secs(60), |s| s.contains(REPLY));
        boot.pump_for(Duration::from_secs(3));
        run.say(&format!("bootstrap reply on screen: {replied}"));
    }
    std::thread::sleep(Duration::from_secs(3));

    let mut argv = vec![env!("CARGO_BIN_EXE_banto").to_string()];
    argv.extend(banto_args.iter().cloned());
    run.ui = Some(Ui::start_sized(
        &argv,
        &work,
        &set,
        &remove_refs,
        ROWS,
        COLS,
    ));
    run.phase = "list".to_string();
    let listed = run.settle("the list", Duration::from_secs(60), |r| {
        Place::List.shown(&r.screen_text())
    });
    assert!(listed, "banto's list did not come up");
    let mut fresh = Fresh {
        run,
        _sandbox: sandbox,
        work,
        elsewhere,
        data,
        argv,
        set,
        remove,
        banto_args,
        boot_id: None,
        log_seen: 0,
    };
    for _ in 0..30 {
        if let Some(id) = fresh.agy_ids().into_iter().next() {
            fresh.boot_id = Some(id);
            break;
        }
        fresh.run.ui().pump_for(Duration::from_secs(1));
    }
    fresh.run.say(&format!(
        "the other folder's conversation: {:?}",
        fresh.boot_id
    ));
    fresh.snapshot("banto up, nothing made");
    fresh
}

/// The operator's order: `n`, `/rename`, the first line, `B`, agy with `helium`.
#[test]
#[ignore = "measurement on a GitHub runner only (e2e/agy-forming-tests)"]
fn agy_forming_renamed_first() {
    let mut f = open_fresh("renamed-first.txt");
    let Some(director) = f.make_session(Some(RENAMED)) else {
        f.end("renamed-first");
        panic!("no new conversation in the list");
    };
    f.form(&director, "helium");
    f.open_from_list(&director, "after forming");
    f.run.ui().pump_for(Duration::from_secs(30));
    f.open_from_list(&director, "30 s later");
    f.restart();
    f.open_from_list(&director, "after a restart");
    f.end("renamed-first");
}

/// (a) No rename: the first line, `B`, agy with the unknown slug `helium`.
#[test]
#[ignore = "measurement on a GitHub runner only (e2e/agy-forming-tests)"]
fn agy_forming_unknown_slug() {
    let mut f = open_fresh("unknown-slug.txt");
    let Some(director) = f.make_session(None) else {
        f.end("unknown-slug");
        panic!("no new conversation in the list");
    };
    f.form(&director, "helium");
    f.open_from_list(&director, "after forming");
    f.run.ui().pump_for(Duration::from_secs(30));
    f.open_from_list(&director, "30 s later");
    f.restart();
    f.open_from_list(&director, "after a restart");
    f.end("unknown-slug");
}

/// (b) The work folder taken out of agy's trusted list after the first line, so that the
/// Worker is refused.
#[test]
#[ignore = "measurement on a GitHub runner only (e2e/agy-forming-tests)"]
fn agy_forming_untrusted() {
    let mut f = open_fresh("untrusted.txt");
    let Some(director) = f.make_session(None) else {
        f.end("untrusted");
        panic!("no new conversation in the list");
    };
    let elsewhere = f.elsewhere.clone();
    trust_only(&[&elsewhere]);
    f.run
        .say("the work folder is no longer in trustedWorkspaces");
    let at_b = f.form(&director, "helium");
    f.director_pane_kept(&director, at_b);
    // Trusted again before the opens are judged: an agy started on the conversation in a
    // folder it does not trust shows its own trust question over it (agy 1.6.1, macOS and
    // Windows), which is agy's screen, not a refusal of banto's.
    trust_only(&[&f.work.clone(), &elsewhere]);
    f.open_from_list(&director, "after forming");
    f.run.ui().pump_for(Duration::from_secs(30));
    f.open_from_list(&director, "30 s later");
    f.restart();
    f.open_from_list(&director, "after a restart");
    f.end("untrusted");
}

// ---- MEASUREMENT ONLY, branch e2e/agy-switch: changing the conversation inside one pane -----
//
// Whether one agy, in a banto pane already bound to its conversation, can be moved onto another
// conversation without leaving the pane (`/new`, `/resume`, `/clear`, `/fork`), and if so which
// presence locks that agy then holds and what banto reads as open. Nothing is judged: each step
// writes down the screen, the agy processes, the lock holders (lsof, not on Windows), agy's
// index, banto's list and the new lines of its pane log.

impl Fresh {
    /// `line` typed into the pane that has the keys, Enter, then `wait`.
    fn in_pane(&mut self, line: &str, wait: Duration) {
        if !Place::Pane.shown(&self.run.screen_text()) {
            self.run.ui().tap(Key::F(2));
            self.run.ui().pump_for(Duration::from_secs(1));
        }
        self.run.phase = format!("in the pane: {line}");
        self.type_slowly(line);
        self.run.ui().tap(Key::Enter);
        self.run.ui().pump_for(wait);
        self.run.answer_prompt();
    }

    /// Which agy rows banto reads as open, one line.
    fn open_rows(&self) -> String {
        self.list_rows()
            .iter()
            .filter(|row| row["agent"] == json!("agy"))
            .map(|row| {
                format!(
                    "{}={}",
                    row["id"].as_str().unwrap_or_default(),
                    row["activity"]
                )
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn step(&mut self, label: &str) {
        let open = self.open_rows();
        self.run.say(&format!("STEP {label}: banto reads {open}"));
        self.snapshot(label);
    }
}

#[test]
#[ignore = "measurement on a GitHub runner only (e2e/agy-switch)"]
fn agy_switch_in_pane() {
    let mut f = open_fresh("switch.txt");
    let Some(first) = f.make_session(None) else {
        f.end("switch");
        panic!("no new conversation in the list");
    };
    let other = f.boot_id.clone().unwrap_or_default();
    f.run.say(&format!(
        "the pane's conversation {first}; the other folder's {other}"
    ));
    f.step("bound, before any switch");

    // agy's own list of slash commands, as its completion shows it.
    f.type_slowly("/");
    f.run.screen("after typing /");
    for page in 0..3 {
        for _ in 0..8 {
            f.run.ui().write_raw(b"\x1b[B");
            f.run.ui().pump_for(Duration::from_millis(150));
        }
        f.run
            .screen(&format!("the / completion, page {}", page + 2));
    }
    for _ in 0..4 {
        f.run.ui().tap(Key::Backspace);
        f.run.ui().pump_for(Duration::from_millis(100));
    }
    f.run.ui().tap(Key::Esc);
    f.run.ui().pump_for(Duration::from_secs(1));

    f.in_pane("/new", Duration::from_secs(6));
    f.step("after /new");
    f.in_pane("STUB-SWITCH a line after new", Duration::from_secs(20));
    f.step("a line after /new");

    f.in_pane("/resume", Duration::from_secs(6));
    f.step("the /resume picker");
    f.run.ui().tap(Key::Esc);
    f.run.ui().pump_for(Duration::from_secs(2));
    f.run.screen("Esc on the /resume picker");

    let short = |id: &str| id.chars().take(8).collect::<String>();
    f.in_pane(
        &format!("/resume {}", short(&first)),
        Duration::from_secs(8),
    );
    f.step("after /resume onto the pane's first conversation");

    if !other.is_empty() {
        f.in_pane(
            &format!("/resume {}", short(&other)),
            Duration::from_secs(8),
        );
        f.step("after /resume onto the other folder's conversation");
        f.in_pane(
            "STUB-SWITCH a line in the other folder's conversation",
            Duration::from_secs(20),
        );
        f.step("a line in the other folder's conversation");
    }

    f.in_pane("/clear", Duration::from_secs(6));
    f.step("after /clear");
    f.in_pane("STUB-SWITCH a line after clear", Duration::from_secs(20));
    f.step("a line after /clear");

    f.in_pane("/fork", Duration::from_secs(8));
    f.step("after /fork");
    f.in_pane("STUB-SWITCH a line after fork", Duration::from_secs(20));
    f.step("a line after /fork");

    f.end("switch");
}

// T8 acceptance: the pane's original id stops naming the conversation after an
// internal switch. Judge both the on-screen refusal and the absence of a Brigade.
impl Fresh {
    fn expect_holder_refusal(&mut self, id: &str, key: Key, label: &str) {
        let selected = self.select_row(id);
        let from = self.panes_log().lines().count();
        self.run.ui().tap(key);
        let refused = self.run.settle(label, Duration::from_secs(20), |run| {
            let screen = run.screen_text();
            status_line(&screen).contains("open in agy") && screen.contains("unidentified")
        });
        let screen = self.run.screen_text();
        let status = status_line(&screen);
        // The refusal temporarily replaces the footer used to identify focus.
        let solo = self
            .run
            .settle("holder has the keys", Duration::from_secs(10), |run| {
                Place::Pane.shown(&run.screen_text())
            });
        let brigades = query(&self.run.db, "SELECT * FROM brigades");
        let new_log = self
            .panes_log()
            .lines()
            .skip(from)
            .map(String::from)
            .collect::<Vec<_>>();
        self.run.record(label, selected && refused && solo && brigades.is_empty(),
            format!("selected {selected}; refusal {refused}; pane focused {solo}; brigades {}; status {}; new log {new_log:?}", brigades.len(), status));
        self.snapshot(label);
    }
}

#[test]
#[ignore = "measurement on a GitHub runner only (e2e/t8-holder-run)"]
fn agy_switched_holder_blocks_and_releases_new_row() {
    let mut f = open_fresh("holder-new.txt");
    let first = f.make_session(None).expect("first conversation listed");
    let bound = f
        .panes_log()
        .lines()
        .any(|line| line.contains("RekeyPty") && line.contains(&first));
    f.run
        .record("first pane bound", bound, format!("first id {first}"));
    let before = f.agy_ids();
    f.in_pane("/new", Duration::from_secs(6));
    f.in_pane(
        "STUB-HOLDER a line in the new conversation",
        Duration::from_secs(20),
    );
    let deadline = Instant::now() + Duration::from_secs(60);
    let new_id = loop {
        if let Some(id) = f.agy_ids().into_iter().find(|id| !before.contains(id)) {
            break id;
        }
        assert!(Instant::now() < deadline, "new conversation never appeared");
        f.run.ui().pump_for(Duration::from_secs(1));
    };
    f.run.ui().pump_for(Duration::from_secs(8));
    f.expect_holder_refusal(
        &new_id,
        Key::Enter,
        "Enter refuses the switched conversation",
    );
    f.expect_holder_refusal(
        &new_id,
        Key::Char('B'),
        "B refuses the switched conversation",
    );
    // The refusal brought the holder forward and gave it the keys.
    f.run.ui().tap(Key::Ctrl('b'));
    f.run.ui().tap(Key::Char('x'));
    let asked = f
        .run
        .settle("close confirmation", Duration::from_secs(10), |run| {
            let screen = run.screen_text();
            screen.contains("End Session") && screen.contains("Enter end")
        });
    if asked {
        f.run.ui().tap(Key::Enter);
    }
    let closed = f
        .run
        .settle("the holder exits", Duration::from_secs(30), |run| {
            !Place::Pane.shown(&run.screen_text())
        });
    f.run.ui().pump_for(Duration::from_secs(5));
    let selected = f.select_row(&new_id);
    let from = f.panes_log().lines().count();
    f.run.ui().tap(Key::Enter);
    let reopened = f.run.settle(
        "new conversation reopened",
        Duration::from_secs(45),
        |run| {
            let screen = run.screen_text();
            Place::Pane.shown(&screen)
                && screen.contains("STUB-HOLDER a line in the new conversation")
        },
    );
    let new_log = f
        .panes_log()
        .lines()
        .skip(from)
        .map(String::from)
        .collect::<Vec<_>>();
    f.run.record("closing the holder lets the new conversation open", asked && closed && selected && reopened,
        format!("confirmation {asked}; closed {closed}; selected {selected}; content reopened {reopened}; log {new_log:?}"));
    f.end("holder-new");
}

#[test]
#[ignore = "measurement on a GitHub runner only (e2e/t8-holder-run)"]
fn agy_switched_holder_blocks_other_folder_resume() {
    let mut f = open_fresh("holder-resume.txt");
    let first = f.make_session(None).expect("first conversation listed");
    let bound = f
        .panes_log()
        .lines()
        .any(|line| line.contains("RekeyPty") && line.contains(&first));
    f.run
        .record("first pane bound", bound, format!("first id {first}"));
    let other = f
        .boot_id
        .clone()
        .expect("the other folder conversation is listed");
    let short: String = other.chars().take(8).collect();
    f.in_pane(&format!("/resume {short}"), Duration::from_secs(8));
    f.in_pane(
        "STUB-HOLDER a line in the other folder",
        Duration::from_secs(20),
    );
    f.run.ui().pump_for(Duration::from_secs(8));
    f.expect_holder_refusal(
        &other,
        Key::Enter,
        "Enter refuses the other folder conversation",
    );
    f.end("holder-resume");
}
