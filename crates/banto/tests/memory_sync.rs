//! `banto memory sync` through the real binary, with and without a terminal,
//! against a bare repository in a temporary directory. The order of a
//! sync and each way it ends are tested beside the command; this is what only the
//! binary does: the config key, the options it repeats in the command it names,
//! `git`, what counts as a terminal and the status of the process.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use common::isolated_command;

struct World {
    temp: tempfile::TempDir,
}

impl World {
    fn new() -> World {
        let world = World {
            temp: tempfile::tempdir().unwrap(),
        };
        git(
            &["init", "--quiet", "--bare", "--initial-branch=main"],
            &world.remote(),
        );
        git(&["init", "--quiet"], &world.project());
        git(
            &[
                "remote",
                "add",
                "origin",
                "git@example.com:owner/project.git",
            ],
            &world.project(),
        );
        fs::create_dir_all(world.data()).unwrap();
        fs::write(
            world.temp.path().join("gitconfig"),
            "[user]\n name = synthetic\n email = synthetic@example.invalid\n",
        )
        .unwrap();
        world
    }

    /// What keeps the operator's Git configuration, and so their name, out of
    /// the commits of a test.
    fn environment(&self) -> [(String, String); 2] {
        let config = self.temp.path().join("gitconfig");
        [
            (
                "GIT_CONFIG_GLOBAL".to_string(),
                config.to_str().unwrap().to_string(),
            ),
            ("GIT_CONFIG_NOSYSTEM".to_string(), "1".to_string()),
        ]
    }

    fn remote(&self) -> PathBuf {
        self.temp.path().join("remote.git")
    }

    fn project(&self) -> PathBuf {
        self.temp.path().join("project")
    }

    /// With a space, which the command named in the output has to quote.
    fn data(&self) -> PathBuf {
        self.temp.path().join("banto data")
    }

    fn sync(&self, config: &str, args: &[&str]) -> Output {
        self.sync_with(config, args, &[])
    }

    fn sync_with(&self, config: &str, args: &[&str], variables: &[(&str, &str)]) -> Output {
        let file = self.temp.path().join("config.toml");
        fs::write(&file, config).unwrap();
        let mut command = isolated_command();
        for name in IDENTITY_VARIABLES {
            command.env_remove(name);
        }
        command
            .envs(self.environment())
            .envs(variables.iter().copied())
            .arg("--config")
            .arg(&file)
            .arg("--data-dir")
            .arg(self.data())
            .args(["memory", "sync"])
            .args(args)
            .current_dir(self.project())
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }

    fn configured(&self) -> String {
        // A literal string: a Windows path has backslashes.
        format!(
            "[memory]\nsync_repository = '{}'\n",
            self.remote().display()
        )
    }

    /// One memory that has never been sent, once a call registered the project.
    fn write_memory(&self) {
        let id = "01ARZ3NDEKTSV4RRFFQ69G5FAV";
        let dir = self.memory_dir();
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join(format!("{id}.md")),
            format!(
                "+++\nid = \"{id}\"\ntitle = \"made up\"\ndescription = \"synthetic\"\n\
                 created_at = \"2026-01-02T03:04:05Z\"\nupdated_at = \"2026-01-02T03:04:05Z\"\n\
                 +++\nbody\n"
            ),
        )
        .unwrap();
    }

    /// Where the one registered project keeps its memories.
    fn memory_dir(&self) -> PathBuf {
        let memories = self.data().join("memories");
        let index = fs::read_to_string(memories.join("projects.toml")).unwrap();
        let (_, rest) = index.split_once("[projects.").unwrap();
        let id = rest.split(']').next().unwrap();
        memories.join("projects").join(id)
    }
}

/// What would name someone else on a commit than the test's configuration.
const IDENTITY_VARIABLES: [&str; 4] = [
    "GIT_AUTHOR_NAME",
    "GIT_AUTHOR_EMAIL",
    "GIT_COMMITTER_NAME",
    "GIT_COMMITTER_EMAIL",
];

/// `git <args> <dir>` for the commands that make a repository, else in `dir`.
fn git(args: &[&str], dir: &Path) {
    let mut command = Command::new("git");
    if args[0] == "init" {
        command.args(args).arg(dir);
    } else {
        command.arg("-C").arg(dir).args(args);
    }
    assert!(command.status().unwrap().success(), "git {args:?}");
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn ended(output: &Output, code: i32) -> String {
    assert_eq!(
        output.status.code(),
        Some(code),
        "stdout: {}\nstderr: {}",
        text(&output.stdout),
        text(&output.stderr)
    );
    text(&output.stdout)
}

#[test]
fn with_no_repository_in_the_config_it_says_how_to_name_one() {
    let world = World::new();
    for config in ["", "[memory]\nsync_repository = \"\"\n"] {
        let output = world.sync(config, &[]);
        assert_eq!(ended(&output, 1), "");
        let said = text(&output.stderr);
        assert!(said.contains("sync_repository"), "{said}");
    }
    assert!(!world.data().join("memories").exists());
}

#[test]
fn a_list_and_its_code_then_the_sync() {
    let world = World::new();
    let config = world.configured();
    // The first call registers the project and has nothing to do.
    let out = ended(&world.sync(&config, &[]), 0);
    assert!(out.contains("Nothing to change"), "{out}");

    world.write_memory();

    let out = ended(&world.sync(&config, &[]), 6);
    assert!(out.contains("made up"), "{out}");
    let (before, after) = out.split_once(" memory sync --yes ").unwrap();
    let code = after.split_whitespace().next().unwrap();
    let command = before.lines().last().unwrap();
    let quote = if cfg!(windows) { '"' } else { '\'' };
    let opened = format!("--data-dir {quote}");
    let closed = format!("banto data{quote}");
    for needed in ["banto --config ", &opened, &closed] {
        assert!(command.contains(needed), "{needed}: {command}");
    }

    let out = ended(&world.sync(&config, &["--yes", "000000000000"]), 6);
    assert!(out.contains("does not fit"), "{out}");
    let out = ended(&world.sync(&config, &["--yes", code]), 0);
    assert!(out.contains("Synced"), "{out}");
    let out = ended(&world.sync(&config, &[]), 0);
    assert!(out.contains("Nothing to change"), "{out}");
}

#[test]
fn the_name_and_address_may_come_from_the_environment() {
    let world = World::new();
    let config = world.configured();
    ended(&world.sync(&config, &[]), 0);
    world.write_memory();
    fs::write(world.temp.path().join("gitconfig"), "").unwrap();

    let refused = world.sync(&config, &[]);
    ended(&refused, 1);
    assert!(
        text(&refused.stderr).contains("git config --global user.name"),
        "{}",
        text(&refused.stderr)
    );

    let named = [
        ("GIT_AUTHOR_NAME", "An Author"),
        ("GIT_AUTHOR_EMAIL", "author@example.com"),
        ("GIT_COMMITTER_NAME", "A Committer"),
        ("GIT_COMMITTER_EMAIL", "committer@example.com"),
    ];
    let listed = ended(&world.sync_with(&config, &[], &named), 6);
    let (_, after) = listed.split_once(" memory sync --yes ").unwrap();
    let code = after.split_whitespace().next().unwrap();
    ended(&world.sync_with(&config, &["--yes", code], &named), 0);

    let log = Command::new("git")
        .arg("--git-dir")
        .arg(world.remote())
        .args(["log", "-1", "--format=%an <%ae> / %cn <%ce>", "main"])
        .output()
        .unwrap();
    assert_eq!(
        text(&log.stdout).trim(),
        "An Author <author@example.com> / A Committer <committer@example.com>"
    );
}

/// The call with a person in front of it: the binary in a pseudo-terminal, where
/// it asks instead of naming a code.
mod at_a_terminal {
    use std::sync::mpsc::TryRecvError;
    use std::time::{Duration, Instant};

    use banto_core::model::PtyExitReason;
    use banto_core::screen::Screen;
    use banto_io::pty::{PortablePtyHost, PtyHost};

    use super::*;

    const ROWS: u16 = 60;
    const COLS: u16 = 200;
    const LIMIT: Duration = Duration::from_secs(30);
    const QUESTION: &str = "Send, receive and remove as listed? [y/N]";
    #[cfg(unix)]
    const END_OF_INPUT: &[u8] = b"\x04";
    #[cfg(windows)]
    const END_OF_INPUT: &[u8] = b"\x1a\r";

    /// A world with one memory that the next sync would send.
    fn with_one_to_send() -> World {
        let world = World::new();
        ended(&world.sync(&world.configured(), &[]), 0);
        world.write_memory();
        world
    }

    fn argv(world: &World) -> Vec<String> {
        let text = |path: PathBuf| path.to_str().unwrap().to_string();
        vec![
            env!("CARGO_BIN_EXE_banto").to_string(),
            "--config".to_string(),
            text(world.temp.path().join("config.toml")),
            "--data-dir".to_string(),
            text(world.data()),
            "memory".to_string(),
            "sync".to_string(),
        ]
    }

    /// Runs `argv` in the project, writes `answer` once the question is on the
    /// screen, and returns the screen and the status at the exit.
    fn run(world: &World, argv: &[String], answer: Option<&[u8]>) -> (String, PtyExitReason) {
        run_typing(world, argv, b"", answer)
    }

    /// [`run`], with `early` typed as the command starts, before it has anything
    /// to ask.
    fn run_typing(
        world: &World,
        argv: &[String],
        early: &[u8],
        answer: Option<&[u8]>,
    ) -> (String, PtyExitReason) {
        let inherited: Vec<String> = std::env::vars_os()
            .map(|(name, _)| name.to_string_lossy().into_owned())
            .filter(|name| name.starts_with("BANTO_"))
            .collect();
        let mut remove: Vec<&str> = inherited.iter().map(String::as_str).collect();
        remove.extend(IDENTITY_VARIABLES);
        let mut io = PortablePtyHost
            .open(
                argv,
                Some(&world.project()),
                &world.environment(),
                &remove,
                ROWS,
                COLS,
            )
            .unwrap();
        io.input.write_all(early).unwrap();
        io.input.flush().unwrap();
        let mut screen = Screen::new(ROWS, COLS);
        let mut answer = answer;
        let mut exit = None;
        let deadline = Instant::now() + LIMIT;
        loop {
            let text = screen.screen().rows(0, COLS).collect::<Vec<_>>().join("\n");
            if let Some(bytes) = answer
                && text.contains(QUESTION)
            {
                io.input.write_all(bytes).unwrap();
                io.input.flush().unwrap();
                answer = None;
            }
            assert!(Instant::now() < deadline, "no exit:\n{text}");
            match io.output.recv_timeout(Duration::from_millis(50)) {
                Ok(chunk) => screen.process(&chunk),
                Err(_) if exit.is_some() => return (text.trim_end().to_string(), exit.unwrap()),
                Err(_) => {}
            }
            match io.exited.try_recv() {
                Ok(PtyExitReason::Unknown) | Err(TryRecvError::Empty) => {}
                Ok(reason) => exit = Some(reason),
                Err(TryRecvError::Disconnected) => {}
            }
        }
    }

    fn assert_sent(world: &World, sent: bool) {
        let out = ended(
            &world.sync(&world.configured(), &[]),
            if sent { 0 } else { 6 },
        );
        assert_eq!(out.contains("Nothing to change"), sent, "{out}");
    }

    #[test]
    fn y_sends() {
        let world = with_one_to_send();
        let (screen, exit) = run(&world, &argv(&world), Some(b"y\r"));
        println!("{screen}\n=== {exit:?}");
        assert_eq!(exit, PtyExitReason::Code(0), "{screen}");
        assert!(
            screen.contains("Synced. Sent to the repository: 1"),
            "{screen}"
        );
        assert!(!screen.contains("Applied here"), "{screen}");
        assert_sent(&world, true);
    }

    #[test]
    fn a_y_typed_before_the_question_is_thrown_away() {
        let world = with_one_to_send();
        let (screen, exit) = run_typing(&world, &argv(&world), b"y\r", Some(b"n\r"));
        assert_eq!(exit, PtyExitReason::Code(3), "{screen}");
        assert_sent(&world, false);
    }

    #[test]
    fn anything_else_sends_nothing() {
        for answer in [b"n\r".as_slice(), b"\r", END_OF_INPUT] {
            let world = with_one_to_send();
            let (screen, exit) = run(&world, &argv(&world), Some(answer));
            println!("{answer:?}\n{screen}\n=== {exit:?}");
            assert_eq!(exit, PtyExitReason::Code(3), "{screen}");
            assert!(screen.contains("\nNothing was sent or changed"), "{screen}");
            assert_sent(&world, false);
        }
    }

    /// One stream a terminal and the other not, as a session with no shell of its
    /// own can give: nobody can be asked, so the list and its code are printed.
    #[cfg(unix)]
    #[test]
    fn with_one_stream_that_is_no_terminal_it_does_not_ask() {
        for redirect in ["</dev/null", ">out"] {
            let world = with_one_to_send();
            let mut sh = vec![
                "/bin/sh".to_string(),
                "-c".to_string(),
                format!("exec \"$0\" \"$@\" {redirect}"),
            ];
            sh.extend(argv(&world));
            let (mut screen, exit) = run(&world, &sh, None);
            if redirect == ">out" {
                screen += &fs::read_to_string(world.project().join("out")).unwrap();
            }
            println!("{redirect}\n{screen}\n=== {exit:?}");
            assert_eq!(exit, PtyExitReason::Code(6), "{screen}");
            assert!(screen.contains("memory sync --yes "), "{screen}");
            assert!(!screen.contains(QUESTION), "{screen}");
            assert_sent(&world, false);
        }
    }
}
