//! `banto _agy_hook` as agy runs it: a process with the member's identity and the
//! parent's answers in its environment and a hook's JSON on stdin. Whatever
//! happens it prints exactly one line of JSON and exits 0, because it runs inside
//! the operator's own agy on every model call. The decisions are unit-tested in
//! `banto_core::agy_hook`; this is the wiring around them: stdin to environment to
//! store to stdout. Synthetic data only.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use banto_core::engine::RELAY_NUDGE_LINE;
use banto_core::model::BrigadeRole;
use serde_json::{Value, json};

mod common;
use common::isolated_command;

const CONVERSATION: &str = "aaaaaaaa-0000-0000-0000-000000000001";

struct World {
    _dir: tempfile::TempDir,
    db: PathBuf,
    brigade: i64,
}

impl World {
    fn new() -> World {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("data").join("banto.db");
        std::fs::create_dir_all(dir.path().join("data")).unwrap();
        let mut store = banto_io::store::Store::open(&db).unwrap();
        let brigade = store.create_brigade("synthetic-agy-hook").unwrap();
        store
            .add_brigade_member(brigade, "director", BrigadeRole::Director, None)
            .unwrap();
        store
            .add_brigade_member(brigade, "worker-1", BrigadeRole::Worker, None)
            .unwrap();
        World {
            db,
            brigade,
            _dir: dir,
        }
    }

    /// Mail from the Worker for the Director, as `send_to_peer` leaves it.
    fn mail_for_the_director(&self) {
        let store = banto_io::store::Store::open_current(&self.db).unwrap();
        store
            .enqueue_brigade_message(
                self.brigade,
                "worker-1",
                BrigadeRole::Director,
                None,
                "synthetic",
            )
            .unwrap();
    }

    /// `banto _agy_hook` in the environment banto gives an agy Director's pane:
    /// the member (`brigade_env`), the pane's own variables and the parent's
    /// answers (`child_env`).
    fn hook(&self) -> Command {
        let mut cmd = isolated_command();
        cmd.arg("_agy_hook")
            .env("BANTO_PARENT_NO_CONFIG", "1")
            .env("BANTO_PARENT_DB", &self.db)
            .env("BANTO_BRIGADE", self.brigade.to_string())
            .env("BANTO_MEMBER", "director")
            .env("BANTO_ROLE", "director")
            .env("BANTO_AGY_CONVERSATION", CONVERSATION)
            .env("BANTO_AGY_LAUNCHED_AT_MS", "1000");
        cmd
    }
}

fn stdin_of(event: &str, conversation: &str) -> String {
    json!({"hookEventName": event, "conversationId": conversation,
           "rootConversationId": CONVERSATION, "invocationNum": 0})
    .to_string()
}

fn run(mut cmd: Command, stdin: &str) -> Output {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut pipe = child.stdin.take().unwrap();
    let _ = pipe.write_all(stdin.as_bytes());
    drop(pipe);
    child.wait_with_output().unwrap()
}

/// The one JSON line a hook process printed. Fails for any other shape: no line,
/// two lines, or a line that is not JSON, and for a non-zero exit.
fn answer(output: &Output) -> Value {
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout.clone()).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 1, "exactly one line, got {text:?}");
    serde_json::from_str(lines[0]).unwrap_or_else(|_| panic!("not JSON: {text:?}"))
}

fn said(answer: &Value) -> Option<&str> {
    answer["injectSteps"][0]["systemMessage"]["systemMessage"].as_str()
}

#[test]
fn post_invocation_leaves_the_directors_mail_and_hold_untouched() {
    let world = World::new();
    world.mail_for_the_director();
    let store = banto_io::store::Store::open_current(&world.db).unwrap();
    let before = store.hook_marks(world.brigade, "director").unwrap();
    assert!(store.arm_hold(world.brigade, "director").unwrap().is_some());
    let input = stdin_of("PostInvocation", CONVERSATION);
    let mut child = world
        .hook()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        if child.try_wait().unwrap().is_some() {
            break;
        }
        if std::time::Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("PostInvocation did not return promptly");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(answer(&child.wait_with_output().unwrap()), json!({}));
    assert_eq!(store.hook_marks(world.brigade, "director").unwrap(), before);
    assert!(store.hold_armed(world.brigade, "director").unwrap());
}

#[test]
fn non_idle_stop_preserves_mail_for_idle_stop() {
    let world = World::new();
    world.mail_for_the_director();
    let store = banto_io::store::Store::open_current(&world.db).unwrap();
    let before = store.hook_marks(world.brigade, "director").unwrap();
    let stop = |idle| {
        json!({"hookEventName": "Stop", "conversationId": CONVERSATION,
                             "executionNum": 0, "fullyIdle": idle})
        .to_string()
    };
    assert_eq!(answer(&run(world.hook(), &stop(false))), json!({}));
    assert_eq!(store.hook_marks(world.brigade, "director").unwrap(), before);
    assert_eq!(
        answer(&run(world.hook(), &stop(true))),
        json!({"decision": "continue", "reason": RELAY_NUDGE_LINE})
    );
}

#[test]
fn non_idle_stop_with_no_mail_exits_without_waiting() {
    let world = World::new();
    let input = json!({"hookEventName": "Stop", "conversationId": CONVERSATION,
                       "executionNum": 0, "fullyIdle": false})
    .to_string();
    let mut child = world
        .hook()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        if child.try_wait().unwrap().is_some() {
            break;
        }
        if std::time::Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("non-idle Stop entered the wait");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(answer(&child.wait_with_output().unwrap()), json!({}));
}

#[test]
fn a_directors_hooks_say_each_thing_once_across_processes() {
    let world = World::new();
    let pre = stdin_of("PreInvocation", CONVERSATION);
    let stop = stdin_of("Stop", CONVERSATION);

    // The first model call of the launch: the briefing, which names the tools the
    // way agy reaches them.
    let first = answer(&run(world.hook(), &pre));
    let briefing = said(&first).unwrap_or_else(|| panic!("no briefing in {first}"));
    assert!(briefing.contains("call_mcp_tool"), "{briefing}");
    assert!(
        briefing.contains("`add_workers`"),
        "a Director's tools: {briefing}"
    );
    // Another process, the same launch: the briefing was judged, nothing to add.
    assert_eq!(answer(&run(world.hook(), &pre)), json!({}));
    assert_eq!(answer(&run(world.hook(), &stop)), json!({}));

    // Mail arrives: the turn is not allowed to end before it is read, once.
    world.mail_for_the_director();
    assert_eq!(
        answer(&run(world.hook(), &stop)),
        json!({"decision": "continue", "reason": RELAY_NUDGE_LINE})
    );
    assert_eq!(answer(&run(world.hook(), &pre)), json!({}));
    assert_eq!(answer(&run(world.hook(), &stop)), json!({}));
}

#[test]
fn a_hook_with_nothing_it_can_use_still_prints_one_line_and_exits_zero() {
    let world = World::new();
    let pre = stdin_of("PreInvocation", CONVERSATION);
    let nothing = json!({});

    // Not JSON, empty, and a JSON value of the wrong shape.
    for garbage in ["", "not json at all", "[1,2,3]", "null"] {
        assert_eq!(answer(&run(world.hook(), garbage)), nothing, "{garbage:?}");
    }
    // A sub-agent of the pane: its conversation is not the one the pane opened.
    assert_eq!(
        answer(&run(
            world.hook(),
            &stdin_of("PreInvocation", "bbbbbbbb-0000-0000-0000-000000000002")
        )),
        nothing
    );
    // PostInvocation currently does nothing.
    assert_eq!(
        answer(&run(
            world.hook(),
            &stdin_of("PostInvocation", CONVERSATION)
        )),
        nothing
    );
    // An agy banto did not start: neither the member nor the pane's variables.
    assert_eq!(answer(&run(isolated_hook(), &pre)), nothing);
    // A role banto has no name for.
    let mut advisor = world.hook();
    advisor.env("BANTO_ROLE", "advisor");
    assert_eq!(answer(&run(advisor, &pre)), nothing);
    // A database that is not there, and one that is not a database.
    let mut missing = world.hook();
    missing.env("BANTO_PARENT_DB", world.db.with_file_name("absent.db"));
    assert_eq!(answer(&run(missing, &pre)), nothing);
    let not_a_db = world.db.with_file_name("not-a-db.db");
    std::fs::write(&not_a_db, "this is not a database").unwrap();
    let mut broken = world.hook();
    broken.env("BANTO_PARENT_DB", &not_a_db);
    assert_eq!(answer(&run(broken, &pre)), nothing);
    // The refusals above left no briefing behind: the first real call still gets it.
    assert!(said(&answer(&run(world.hook(), &pre))).is_some());
}

/// The hook as an agy that banto did not start runs it.
fn isolated_hook() -> Command {
    let mut cmd = isolated_command();
    cmd.arg("_agy_hook");
    cmd
}

/// The plugin's `hook.cmd` itself, run by `cmd.exe` as agy runs it. Only where
/// there is a `cmd.exe` to run it; the text is checked everywhere in
/// `banto_core::agy_hook`.
#[cfg(windows)]
mod hook_cmd {
    use super::*;
    use banto_core::agy_hook::{ENV_AGY_HOOK, HOOK_CMD};

    /// The script written to a directory with a space in its name, and `cmd /d /c`
    /// of its path run with `variable` as `BANTO_AGY_HOOK` (none: absent).
    fn run_script(variable: Option<&str>, stdin: &str) -> Output {
        let dir = tempfile::tempdir().unwrap();
        let scripts = dir.path().join("a plugin").join("scripts");
        std::fs::create_dir_all(&scripts).unwrap();
        let script = scripts.join("hook.cmd");
        std::fs::write(&script, HOOK_CMD).unwrap();
        let mut cmd = Command::new("cmd");
        cmd.args(["/d", "/c"]).arg(&script);
        // Nothing of the operator's own banto: not the variable, nor a member's.
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("BANTO_") {
                cmd.env_remove(key);
            }
        }
        if let Some(variable) = variable {
            cmd.env(ENV_AGY_HOOK, variable);
        }
        run(cmd, stdin)
    }

    #[test]
    fn without_its_variable_it_reads_stdin_and_answers_an_empty_object() {
        let output = run_script(None, &stdin_of("PreInvocation", CONVERSATION));
        assert_eq!(answer(&output), json!({}));
        assert!(output.stderr.is_empty());
    }

    #[test]
    fn a_command_that_cannot_be_started_answers_an_empty_object_and_says_nothing_else() {
        let output = run_script(
            Some("\"C:\\no such directory\\banto-is-gone.exe\" _agy_hook"),
            &stdin_of("PreInvocation", CONVERSATION),
        );
        assert_eq!(answer(&output), json!({}));
        // `cmd`'s own complaint, in the console's code page, would be on stderr
        // (`HOOK_CMD` documents why that matters).
        assert!(
            output.stderr.is_empty(),
            "stderr: {:?}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn a_command_that_fails_answers_an_empty_object_whatever_its_exit_code() {
        // 3 is what `if errorlevel 1` also catches; -1073741819 (0xC0000005) is what
        // a crash exits with, which it does not.
        for code in ["3", "-1073741819"] {
            let output = run_script(
                Some(&format!("cmd /d /c exit {code}")),
                &stdin_of("PreInvocation", CONVERSATION),
            );
            assert_eq!(answer(&output), json!({}), "exit {code}");
        }
    }

    #[test]
    fn a_command_that_answers_is_not_answered_for() {
        // The real hook, through the real quoting the pane variable has, with
        // stdin it cannot use: it prints its one `{}` and the script adds none.
        let exe = env!("CARGO_BIN_EXE_banto");
        let variable = banto_core::agy_hook::command_line(
            std::path::Path::new(exe),
            banto_core::agy_hook::SUBCOMMAND_HOOK,
        )
        .unwrap();
        let output = run_script(Some(&variable), "not json");
        assert_eq!(answer(&output), json!({}));
    }
}

/// The plugin's `hook.sh` itself, run as agy runs it: `/bin/sh scripts/hook.sh` from
/// the plugin directory (the real `sh` of the machine: dash on a Linux CI runner,
/// bash 3.2 on a Mac). Under `cfg(unix)` and not only on macOS, so that the script is
/// held to POSIX `sh` where it is cheap to; the text is checked everywhere in
/// `banto_core::agy_hook`.
#[cfg(unix)]
mod hook_sh {
    use super::*;
    use banto_core::agy_hook::{ENV_AGY_HOOK, HOOK_SH};
    use common::{awkward_dir, without_banto_variables};

    struct Plugin {
        _dir: tempfile::TempDir,
        /// The plugin directory, which is the working directory of the hook.
        plugin: PathBuf,
        /// The directory the stand-ins for banto live in: the awkward name.
        bin: PathBuf,
    }

    impl Plugin {
        fn new() -> Plugin {
            let dir = tempfile::tempdir().unwrap();
            let plugin = dir.path().join("a plugin");
            std::fs::create_dir_all(plugin.join("scripts")).unwrap();
            std::fs::write(plugin.join("scripts").join("hook.sh"), HOOK_SH).unwrap();
            let bin = awkward_dir(dir.path());
            Plugin {
                _dir: dir,
                plugin,
                bin,
            }
        }

        /// `/bin/sh scripts/hook.sh` with `variable` as `BANTO_AGY_HOOK` (none: absent).
        fn run(&self, variable: Option<&Path>, stdin: &str) -> Output {
            let mut cmd = Command::new("/bin/sh");
            cmd.arg("scripts/hook.sh").current_dir(&self.plugin);
            without_banto_variables(&mut cmd);
            if let Some(variable) = variable {
                cmd.env(ENV_AGY_HOOK, variable);
            }
            super::run(cmd, stdin)
        }
    }

    use std::path::Path;

    #[test]
    fn without_its_variable_it_reads_stdin_and_answers_an_empty_object() {
        let plugin = Plugin::new();
        let output = plugin.run(None, &stdin_of("PreInvocation", CONVERSATION));
        assert_eq!(answer(&output), json!({}));
        assert!(output.stderr.is_empty());
        // An empty variable is as good as none.
        let mut cmd = Command::new("/bin/sh");
        cmd.arg("scripts/hook.sh").current_dir(&plugin.plugin);
        without_banto_variables(&mut cmd);
        cmd.env(ENV_AGY_HOOK, "");
        assert_eq!(answer(&super::run(cmd, "{}")), json!({}));
    }

    #[test]
    fn the_executable_the_variable_names_is_run_with_the_subcommand_and_what_it_prints_passes() {
        let plugin = Plugin::new();
        let stub = plugin.bin.join("banto stub");
        std::os::unix::fs::symlink("/bin/sh", &stub).unwrap();
        std::fs::write(
            plugin.plugin.join("_agy_hook"),
            "printf '%s|%s' \"$0\" \"$#\" > args\ncat > stdin\n\
             echo '{\"decision\":\"continue\",\"reason\":\"from the stub\"}'\n",
        )
        .unwrap();
        let stdin = stdin_of("Stop", CONVERSATION);
        let output = plugin.run(Some(&stub), &stdin);
        // The stub's one line, and nothing added after it.
        assert_eq!(
            answer(&output),
            json!({"decision": "continue", "reason": "from the stub"})
        );
        assert!(output.stderr.is_empty());
        assert_eq!(
            std::fs::read_to_string(plugin.plugin.join("args")).unwrap(),
            "_agy_hook|0"
        );
        assert_eq!(
            std::fs::read_to_string(plugin.plugin.join("stdin")).unwrap(),
            stdin
        );
    }

    #[test]
    fn a_command_that_cannot_be_started_answers_an_empty_object_and_says_nothing_else() {
        let plugin = Plugin::new();
        let stdin = stdin_of("PreInvocation", CONVERSATION);
        // Gone; not executable; a directory.
        let not_executable = plugin.bin.join("not executable");
        std::fs::write(&not_executable, "#!/bin/sh\necho '{\"no\":1}'\n").unwrap();
        for variable in [
            plugin.bin.join("banto-is-gone"),
            not_executable,
            plugin.bin.clone(),
        ] {
            let output = plugin.run(Some(&variable), &stdin);
            assert_eq!(answer(&output), json!({}), "{variable:?}");
            // `sh`'s own complaint would be on stderr, in a shell's own words.
            assert!(
                output.stderr.is_empty(),
                "{variable:?}: {:?}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

    #[test]
    fn a_command_that_fails_answers_an_empty_object_whatever_its_exit_code() {
        let plugin = Plugin::new();
        for code in [1, 3, 127, 255] {
            let failing = plugin.bin.join(format!("exit {code}"));
            std::os::unix::fs::symlink("/bin/sh", &failing).unwrap();
            std::fs::write(
                plugin.plugin.join("_agy_hook"),
                format!("cat >/dev/null\necho 'oops' >&2\nexit {code}\n"),
            )
            .unwrap();
            let output = plugin.run(Some(&failing), &stdin_of("PreInvocation", CONVERSATION));
            assert_eq!(answer(&output), json!({}), "exit {code}");
            // The command's own stderr is dropped: agy shows a hook's stderr.
            assert!(output.stderr.is_empty(), "exit {code}");
        }
    }

    #[test]
    fn a_command_that_answers_is_not_answered_for() {
        // The real hook with stdin it cannot use: it prints its one `{}` and the
        // script adds none.
        let plugin = Plugin::new();
        let exe = Path::new(env!("CARGO_BIN_EXE_banto"));
        for stdin in ["not json", "", "{}"] {
            let output = plugin.run(Some(exe), stdin);
            assert_eq!(answer(&output), json!({}), "{stdin:?}");
        }
    }
}

#[test]
fn worker_root_binding_rejects_subagents_and_stale_launches() {
    let world = World::new();
    let worker = |launch: &str| {
        let mut command = world.hook();
        command
            .env("BANTO_MEMBER", "worker-1")
            .env("BANTO_ROLE", "worker")
            .env("BANTO_AGY_LAUNCHED_AT_MS", launch)
            .env_remove("BANTO_AGY_CONVERSATION");
        command
    };
    let store = banto_io::store::Store::open_current(&world.db).unwrap();
    let other = "bbbbbbbb-0000-0000-0000-000000000002";
    assert_eq!(
        answer(&run(worker("1000"), &stdin_of("PreInvocation", other))),
        json!({})
    );
    assert!(
        store
            .agy_worker_marks(world.brigade, "worker-1")
            .unwrap()
            .unwrap()
            .binding
            .is_none()
    );
    let first = answer(&run(
        worker("1000"),
        &stdin_of("PreInvocation", CONVERSATION),
    ));
    assert!(said(&first).is_some(), "{first}");
    let before = store.hook_marks(world.brigade, "worker-1").unwrap();
    let binding = store
        .agy_worker_marks(world.brigade, "worker-1")
        .unwrap()
        .unwrap();
    assert_eq!(
        binding.binding.as_ref().unwrap().conversation_id,
        CONVERSATION
    );
    assert_eq!(
        answer(&run(
            worker("999"),
            &stdin_of("PreInvocation", CONVERSATION)
        )),
        json!({})
    );
    let other_root = json!({"hookEventName": "PreInvocation", "conversationId": other, "rootConversationId": other}).to_string();
    assert_eq!(answer(&run(worker("1000"), &other_root)), json!({}));
    assert_eq!(store.hook_marks(world.brigade, "worker-1").unwrap(), before);
    assert_eq!(
        store
            .agy_worker_marks(world.brigade, "worker-1")
            .unwrap()
            .unwrap(),
        binding
    );
    let _ = answer(&run(worker("1001"), &other_root));
    let newer = store
        .agy_worker_marks(world.brigade, "worker-1")
        .unwrap()
        .unwrap()
        .binding
        .unwrap();
    assert_eq!(newer.launched_at_ms, 1001);
    assert_eq!(newer.conversation_id, other);
    assert_eq!(
        answer(&run(
            worker("1000"),
            &stdin_of("PreInvocation", CONVERSATION)
        )),
        json!({})
    );
}

#[test]
fn worker_post_holds_wakes_and_falls_back_safely() {
    use std::time::{Duration, Instant};
    let world = World::new();
    let artifact = world._dir.path().join(CONVERSATION);
    std::fs::create_dir_all(&artifact).unwrap();
    let transcript = world._dir.path().join("transcript.jsonl");
    let worker = || {
        let mut cmd = world.hook();
        cmd.env("BANTO_MEMBER", "worker-1")
            .env("BANTO_ROLE", "worker")
            .env_remove("BANTO_AGY_CONVERSATION");
        cmd
    };
    let input = |event: &str| {
        json!({"hookEventName": event, "conversationId": CONVERSATION,
        "rootConversationId": CONVERSATION, "transcriptPath": transcript, "artifactDirectoryPath": artifact,
        "fullyIdle": true, "executionNum": 0}).to_string()
    };
    let store = banto_io::store::Store::open_current(&world.db).unwrap();
    std::fs::write(
        &transcript,
        r#"{"type":"PLANNER_RESPONSE","tool_calls":[{}]}"#,
    )
    .unwrap();
    assert_eq!(answer(&run(worker(), &input("PostInvocation"))), json!({}));
    std::fs::write(
        &transcript,
        "{\"type\":\"GENERIC\",\"status\":\"UNKNOWN\"}\n{\"type\":\"PLANNER_RESPONSE\"}",
    )
    .unwrap();
    assert_eq!(answer(&run(worker(), &input("PostInvocation"))), json!({}));
    let start = |event: &str| {
        let mut child = worker()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input(event).as_bytes())
            .unwrap();
        child
    };
    let wait_armed = |child: &mut std::process::Child| {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !store.hold_armed(world.brigade, "worker-1").unwrap() {
            if child.try_wait().unwrap().is_some() {
                panic!("hook exited before holding");
            }
            if Instant::now() >= deadline {
                child.kill().unwrap();
                panic!("hook did not hold");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let mut fallback = start("Stop");
    wait_armed(&mut fallback);
    let generation = store.arm_hold(world.brigade, "worker-1").unwrap().unwrap();
    assert!(
        store
            .end_agy_worker_hold(world.brigade, "worker-1", 1000, generation)
            .unwrap()
    );
    assert_eq!(answer(&fallback.wait_with_output().unwrap()), json!({}));
    assert_eq!(answer(&run(worker(), &input("Stop"))), json!({}));
    let _ = answer(&run(worker(), &input("PreInvocation")));
    assert!(
        !store
            .agy_worker_marks(world.brigade, "worker-1")
            .unwrap()
            .unwrap()
            .no_recatch
    );
    std::fs::write(
        &transcript,
        r#"{"type":"PLANNER_RESPONSE","content":"done"}"#,
    )
    .unwrap();
    let mut pending = start("PostInvocation");
    wait_armed(&mut pending);
    let undelivered = artifact.join(".system_generated/messages/undelivered");
    std::fs::create_dir_all(&undelivered).unwrap();
    std::fs::write(undelivered.join("new"), "").unwrap();
    assert_eq!(answer(&pending.wait_with_output().unwrap()), json!({}));
    assert!(
        !store
            .agy_worker_marks(world.brigade, "worker-1")
            .unwrap()
            .unwrap()
            .no_recatch
    );
    std::fs::remove_file(undelivered.join("new")).unwrap();
    let mut woken = start("PostInvocation");
    wait_armed(&mut woken);
    store
        .enqueue_brigade_message(
            world.brigade,
            "director",
            BrigadeRole::Worker,
            Some("worker-1"),
            "synthetic",
        )
        .unwrap();
    store.issue_wake(world.brigade, "worker-1").unwrap();
    let output = answer(&woken.wait_with_output().unwrap());
    assert_eq!(output["terminationBehavior"], "force_continue");
    assert_eq!(said(&output), Some(RELAY_NUDGE_LINE));
    let stop = answer(&run(worker(), &input("Stop")));
    assert_eq!(
        stop,
        json!({"decision":"continue", "reason": RELAY_NUDGE_LINE})
    );
    assert_eq!(answer(&run(worker(), &input("Stop"))), json!({}));
    store
        .enqueue_brigade_message(
            world.brigade,
            "director",
            BrigadeRole::Worker,
            Some("worker-1"),
            "second",
        )
        .unwrap();
    std::fs::write(
        &transcript,
        r#"{"type":"PLANNER_RESPONSE","tool_calls":[{}]}"#,
    )
    .unwrap();
    assert_eq!(answer(&run(worker(), &input("PostInvocation"))), json!({}));
    // An empty response is agy's own retry in the making: no nudge in front of it,
    // though the mail is unread.
    std::fs::write(&transcript, r#"{"type":"PLANNER_RESPONSE","thinking":"t"}"#).unwrap();
    assert_eq!(answer(&run(worker(), &input("PostInvocation"))), json!({}));
    // Also when an earlier row is one the judgement closes on: that is not idle,
    // which with this mail unread would be a nudge, and the last line says the turn
    // goes on.
    std::fs::write(
        &transcript,
        "{\"type\":\"OTHER\"}\n{\"type\":\"PLANNER_RESPONSE\",\"thinking\":\"t\"}",
    )
    .unwrap();
    assert_eq!(answer(&run(worker(), &input("PostInvocation"))), json!({}));
    std::fs::write(
        &transcript,
        r#"{"type":"PLANNER_RESPONSE","content":"done"}"#,
    )
    .unwrap();
    let immediate = answer(&run(worker(), &input("PostInvocation")));
    assert_eq!(immediate["terminationBehavior"], "force_continue");
    assert_eq!(said(&immediate), Some(RELAY_NUDGE_LINE));
}

/// The member's hook as agy runs it in a Goinkyo's or a Planner's pane, launched at
/// `launched_at_ms`, with the pane's conversation not yet known.
fn advisory_hook(world: &World, token: &str, role: &str, launched_at_ms: i64) -> Command {
    let mut cmd = world.hook();
    cmd.env("BANTO_MEMBER", token)
        .env("BANTO_ROLE", role)
        .env("BANTO_AGY_LAUNCHED_AT_MS", launched_at_ms.to_string())
        .env_remove("BANTO_AGY_CONVERSATION");
    cmd
}

/// The Goinkyo's and the Planner's row, added to the world's brigade as banto adds
/// them: with no product recorded (`inherit` is not resolved on the row).
fn add_advisors(world: &World) {
    let mut store = banto_io::store::Store::open_current(&world.db).unwrap();
    for (token, role) in [
        ("goinkyo", BrigadeRole::Goinkyo),
        ("planner", BrigadeRole::Planner),
    ] {
        store
            .add_brigade_member(world.brigade, token, role, None)
            .unwrap();
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

#[test]
fn a_goinkyo_and_a_planner_bind_hold_and_wake_on_mail_like_a_worker() {
    use std::time::{Duration, Instant};
    for (token, role, role_name) in [
        ("goinkyo", BrigadeRole::Goinkyo, "goinkyo"),
        ("planner", BrigadeRole::Planner, "planner"),
    ] {
        let world = World::new();
        add_advisors(&world);
        let store = banto_io::store::Store::open_current(&world.db).unwrap();
        let artifact = world._dir.path().join(CONVERSATION);
        std::fs::create_dir_all(&artifact).unwrap();
        let transcript = world._dir.path().join("transcript.jsonl");
        let launched = now_ms() + 60_000;
        let hook = || advisory_hook(&world, token, role_name, launched);
        let input = |event: &str| {
            json!({"hookEventName": event, "conversationId": CONVERSATION,
            "rootConversationId": CONVERSATION, "transcriptPath": transcript,
            "artifactDirectoryPath": artifact, "fullyIdle": true, "executionNum": 0})
            .to_string()
        };

        // The first model call binds the pane's conversation and says the briefing.
        let first = answer(&run(hook(), &input("PreInvocation")));
        assert!(said(&first).is_some(), "{token}: {first}");
        let binding = store
            .agy_worker_marks(world.brigade, token)
            .unwrap()
            .unwrap()
            .binding
            .unwrap();
        assert_eq!(binding.conversation_id, CONVERSATION, "{token}");
        assert_eq!(binding.launched_at_ms, launched, "{token}");

        // A turn that ended with an answer holds the hook open.
        std::fs::write(
            &transcript,
            r#"{"type":"PLANNER_RESPONSE","content":"done"}"#,
        )
        .unwrap();
        let mut child = hook()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input("PostInvocation").as_bytes())
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !store.hold_armed(world.brigade, token).unwrap() {
            assert!(child.try_wait().unwrap().is_none(), "{token}: exited early");
            if Instant::now() >= deadline {
                child.kill().unwrap();
                panic!("{token}: the hook did not hold");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        // Mail for this member's own role wakes it.
        store
            .enqueue_brigade_message(world.brigade, "director", role, Some(token), "synthetic")
            .unwrap();
        store.issue_wake(world.brigade, token).unwrap();
        let output = answer(&child.wait_with_output().unwrap());
        assert_eq!(output["terminationBehavior"], "force_continue", "{token}");
        assert_eq!(said(&output), Some(RELAY_NUDGE_LINE), "{token}");
    }
}

#[test]
fn a_hook_older_than_the_row_of_a_goinkyo_or_planner_binds_nothing_and_writes_nothing() {
    for (token, role_name) in [("goinkyo", "goinkyo"), ("planner", "planner")] {
        let world = World::new();
        add_advisors(&world);
        let store = banto_io::store::Store::open_current(&world.db).unwrap();
        let before = store.hook_marks(world.brigade, token).unwrap();
        // The row has no conversation yet, and this hook was launched long before the
        // row was made: the pane of an earlier consultation or Plan, ending.
        let output = answer(&run(
            advisory_hook(&world, token, role_name, 1_000),
            &stdin_of("PreInvocation", CONVERSATION),
        ));
        assert_eq!(output, json!({}), "{token}");
        assert!(
            store
                .agy_worker_marks(world.brigade, token)
                .unwrap()
                .unwrap()
                .binding
                .is_none(),
            "{token}"
        );
        assert_eq!(
            store.hook_marks(world.brigade, token).unwrap(),
            before,
            "{token}"
        );
        // The pane launched after the row binds.
        let fresh = answer(&run(
            advisory_hook(&world, token, role_name, now_ms() + 60_000),
            &stdin_of("PreInvocation", CONVERSATION),
        ));
        assert!(said(&fresh).is_some(), "{token}: {fresh}");
    }
}
