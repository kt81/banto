//! `banto memory list` and `banto memory search` through the real binary, on a
//! synthetic data directory and synthetic projects only. Each row of the exit-code
//! table of their help pages is a test here, and so is each case in which they
//! must create nothing.

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, SystemTime};

use banto_core::memory::note::{FrontMatter, format_memory};
use banto_io::data_dir::DataDir;
use banto_io::memory::{ProjectResolution, path_rules, resolve_or_register_project_with_home};

use common::isolated_command;

/// A throwaway data directory, and a git repository to be the working directory.
struct World {
    temp: tempfile::TempDir,
}

/// What a directory holds: every path under it, with what is in each file and when
/// it was last written. Two equal snapshots are two untouched trees, a file that was
/// rewritten with the same bytes included.
type Snapshot = BTreeMap<PathBuf, (Option<Vec<u8>>, SystemTime)>;

fn snapshot(dir: &Path) -> Snapshot {
    fn walk(dir: &Path, found: &mut Snapshot) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries {
            let path = entry.unwrap().path();
            let modified = fs::metadata(&path).unwrap().modified().unwrap();
            if path.is_dir() {
                found.insert(path.clone(), (None, modified));
                walk(&path, found);
            } else {
                found.insert(path.clone(), (Some(fs::read(&path).unwrap()), modified));
            }
        }
    }
    let mut found = Snapshot::new();
    walk(dir, &mut found);
    found
}

fn memory_file(
    id: &str,
    title: &str,
    description: &str,
    tags: &[&str],
    updated_at: &str,
) -> String {
    let front = FrontMatter {
        id: id.to_string(),
        title: title.to_string(),
        description: description.to_string(),
        created_at: updated_at.to_string(),
        updated_at: updated_at.to_string(),
        tags: tags.iter().map(|tag| tag.to_string()).collect(),
        local_only: false,
    };
    format_memory(&front, "").unwrap()
}

impl World {
    fn new() -> World {
        let world = World {
            temp: tempfile::tempdir().unwrap(),
        };
        fs::create_dir_all(world.data_dir().root()).unwrap();
        fs::create_dir_all(world.project().join(".git")).unwrap();
        world
    }

    fn data_dir(&self) -> DataDir {
        DataDir::new(self.temp.path().join("data"))
    }

    fn project(&self) -> PathBuf {
        self.temp.path().join("project")
    }

    /// banto with `--data-dir` and no config file, started in `cwd`. No agent home
    /// is handed over: these commands read none, and a run that found it had to
    /// would be reading the operator's own.
    fn command_in(&self, cwd: &Path, args: &[&str]) -> Command {
        let mut cmd = isolated_command();
        cmd.arg("--parent-no-config")
            .arg("--data-dir")
            .arg(self.data_dir().root())
            .args(args)
            .current_dir(cwd);
        cmd
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command_in(&self.project(), args).output().unwrap()
    }

    /// Registers the project the way a pane does, and says its id.
    fn register(&self) -> String {
        let resolved =
            resolve_or_register_project_with_home(&self.data_dir(), &self.project(), None);
        match resolved {
            ProjectResolution::Resolved { project_id, .. } => project_id,
            other => panic!("{other:?}"),
        }
    }

    /// The directory a registered project keeps its memories in.
    fn memory_dir(&self, id: &str) -> PathBuf {
        self.data_dir().project_memory_dir(id).unwrap()
    }

    /// A registered project with a memory directory holding `files`.
    fn with_memories(&self, files: &[(&str, String)]) -> PathBuf {
        let dir = self.memory_dir(&self.register());
        fs::create_dir_all(&dir).unwrap();
        for (id, text) in files {
            fs::write(dir.join(format!("{id}.md")), text).unwrap();
        }
        dir
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// Standard output of a call that ended with `code` and said nothing on standard
/// error unless `quiet` is false.
fn done(output: &Output, code: i32) -> String {
    assert_eq!(
        output.status.code(),
        Some(code),
        "stdout: {}\nstderr: {}",
        text(&output.stdout),
        text(&output.stderr)
    );
    text(&output.stdout)
}

fn quiet(output: &Output) -> String {
    let out = done(output, 0);
    assert!(output.stderr.is_empty(), "stderr: {}", text(&output.stderr));
    out
}

/// What a call that failed with `code` said, on standard error alone.
fn failure(output: &Output, code: i32) -> String {
    assert!(
        output.stdout.is_empty(),
        "a failure prints nothing to stdout: {}",
        text(&output.stdout)
    );
    done(output, code);
    text(&output.stderr)
}

/// The lines of `output` that are paths to files, in the order printed.
fn paths(output: &str) -> Vec<&str> {
    output
        .lines()
        .map(str::trim)
        .filter(|line| line.ends_with(".md"))
        .collect()
}

fn stem(path: &str) -> &str {
    Path::new(path).file_stem().unwrap().to_str().unwrap()
}

// --- what they print ----------------------------------------------------------------

#[test]
fn list_prints_what_a_person_needs_to_pick_a_memory_and_open_its_file() {
    let world = World::new();
    let mut tagged = memory_file(
        "older",
        "Build notes",
        "How the build is cached",
        &["build", "ci"],
        "2026-12-22T18:30:00+09:00",
    );
    tagged = tagged.replace("local_only = false", "local_only = true");
    let dir = world.with_memories(&[
        ("older", tagged),
        (
            "newer",
            memory_file("newer", "日本語の題", "説明", &[], "2026-12-23T01:02:03Z"),
        ),
    ]);

    let out = quiet(&world.run(&["memory", "list"]));

    // A root is printed as banto spells it, which on Windows is not what
    // `canonicalize` returns: no `\\?\` in front.
    let root = fs::canonicalize(world.project()).unwrap();
    let root = path_rules().clean(root.to_str().unwrap());
    let expected = format!(
        "2 memories in the project at {root}, newest first:\n\n\
         2026-12-23 01:02 UTC  日本語の題\n  説明\n  {newer}\n\n\
         2026-12-22 09:30 UTC  Build notes  [local_only]\n  How the build is cached\n  \
         tags: build, ci\n  {older}\n",
        newer = dir.join("newer.md").display(),
        older = dir.join("older.md").display(),
    );
    assert_eq!(out, expected);
}

#[test]
fn list_prints_every_memory_beyond_what_the_tools_return_for_a_session() {
    let world = World::new();
    // More than the 200 `memory_list` returns, and far more than the 32,000 bytes
    // one result may hold.
    let count = 210;
    let files: Vec<(String, String)> = (0..count)
        .map(|n| {
            let id = format!("m{n:03}");
            let at = format!("2026-01-01T{:02}:{:02}:00Z", n / 60, n % 60);
            let file = memory_file(&id, &format!("title {n}"), &"説".repeat(400), &[], &at);
            (id, file)
        })
        .collect();
    let borrowed: Vec<(&str, String)> = files
        .iter()
        .map(|(id, f)| (id.as_str(), f.clone()))
        .collect();
    let dir = world.with_memories(&borrowed);

    let out = quiet(&world.run(&["memory", "list"]));

    assert!(out.len() > 32_000 * 4, "{} bytes", out.len());
    assert!(out.contains(&format!("{count} memories in the project at")));
    let printed = paths(&out);
    let newest_first: Vec<String> = (0..count).rev().map(|n| format!("m{n:03}")).collect();
    assert_eq!(
        printed.iter().map(|p| stem(p)).collect::<Vec<_>>(),
        newest_first
    );
    for path in printed {
        assert_eq!(Path::new(path).parent(), Some(dir.as_path()), "{path}");
        assert!(Path::new(path).is_file(), "{path}");
    }
}

#[test]
fn search_prints_every_hit_best_first_with_an_excerpt_beyond_the_tools_limits() {
    let world = World::new();
    // More hits than the 50 `memory_search` returns, and more than one result holds.
    let hits = 60;
    let mut files: Vec<(String, String)> = (0..hits)
        .map(|n| {
            let id = format!("hit{n:02}");
            let at = format!("2026-01-01T00:{n:02}:00Z");
            let mut file = memory_file(&id, &format!("note {n}"), &"説".repeat(400), &[], &at);
            file.push_str(&format!("The relay was checked on day {n}.\n"));
            (id, file)
        })
        .collect();
    let by_title = memory_file("by-title", "relay", "d", &[], "2025-01-01T00:00:00Z");
    files.push(("by-title".to_string(), by_title));
    files.push((
        "miss".to_string(),
        memory_file("miss", "other", "nothing", &[], "2026-06-01T00:00:00Z"),
    ));
    let borrowed: Vec<(&str, String)> = files
        .iter()
        .map(|(id, f)| (id.as_str(), f.clone()))
        .collect();
    world.with_memories(&borrowed);

    let out = quiet(&world.run(&["memory", "search", "RELAY"]));

    assert!(out.len() > 32_000, "{} bytes", out.len());
    assert!(
        out.contains(&format!("{} of {} match \"RELAY\"", hits + 1, hits + 2)),
        "{}",
        out.lines().next().unwrap()
    );
    let printed: Vec<&str> = paths(&out).iter().map(|p| stem(p)).collect();
    // The title match first, though it is the oldest; then the newer of the rest.
    assert_eq!(printed[0], "by-title");
    assert_eq!(printed[1], "hit59");
    assert_eq!(printed.len(), hits + 1);
    assert!(!printed.contains(&"miss"));
    assert!(
        out.contains("  excerpt: The relay was checked on day 59."),
        "{out}"
    );
}

#[test]
fn search_joins_its_words_as_one_query_that_every_word_of_must_match() {
    let world = World::new();
    world.with_memories(&[
        (
            "both",
            memory_file("both", "Retry the build", "d", &[], "2026-01-01T00:00:00Z"),
        ),
        (
            "one",
            memory_file("one", "Only the build", "d", &[], "2026-01-02T00:00:00Z"),
        ),
    ]);

    let apart = quiet(&world.run(&["memory", "search", "build", "retry"]));
    assert_eq!(
        paths(&apart).iter().map(|p| stem(p)).collect::<Vec<_>>(),
        ["both"]
    );
    let one_argument = quiet(&world.run(&["memory", "search", "build retry"]));
    assert_eq!(apart, one_argument);
}

#[test]
fn what_a_file_holds_never_reaches_the_terminal_as_a_control_character() {
    let world = World::new();
    let hostile = "+++\n\
        id = \"evil\"\n\
        title = \"red\\u001b[31m title\\u001b]0;owned\\u0007\"\n\
        description = \"one\\u0008two\\u009b\"\n\
        created_at = \"2026-01-01T00:00:00Z\"\n\
        updated_at = \"2026-01-01T00:00:00Z\"\n\
        tags = [\"t\\u001bag\"]\n\
        +++\n\
        body with \u{1b}[2J the word relay and a bell \u{7}\n";
    world.with_memories(&[("evil", hostile.to_string())]);

    for args in [&["memory", "list"][..], &["memory", "search", "relay"][..]] {
        let out = quiet(&world.run(args));
        assert!(!out.chars().any(|c| c.is_control() && c != '\n'), "{out:?}");
        assert!(out.contains("red?[31m title?]0;owned?"), "{out:?}");
        assert!(out.contains("one?two?"), "{out:?}");
    }
}

// --- exit 0: each empty answer says why ----------------------------------------------

#[test]
fn each_empty_answer_is_a_sentence_with_exit_0_and_its_own_reason() {
    let world = World::new();

    // banto has never registered the project.
    for args in [&["memory", "list"][..], &["memory", "search", "x"][..]] {
        let out = quiet(&world.run(args));
        assert!(out.contains("not registered"), "{out}");
    }

    // Registered, and nothing was ever saved: there is not even a directory.
    let id = world.register();
    assert!(!world.memory_dir(&id).exists());
    for args in [&["memory", "list"][..], &["memory", "search", "x"][..]] {
        let out = quiet(&world.run(args));
        assert!(out.contains("has no memories"), "{out}");
        assert!(!out.contains("not registered"), "{out}");
    }

    // The directory is there and empty: the same.
    fs::create_dir_all(world.memory_dir(&id)).unwrap();
    let out = quiet(&world.run(&["memory", "list"]));
    assert!(out.contains("has no memories"), "{out}");

    // Memories, and none of them has the word.
    fs::write(
        world.memory_dir(&id).join("a.md"),
        memory_file("a", "title", "d", &[], "2026-01-01T00:00:00Z"),
    )
    .unwrap();
    let out = quiet(&world.run(&["memory", "search", "absent"]));
    assert!(out.contains("matches \"absent\""), "{out}");
    assert!(out.contains("(1 memory searched)"), "{out}");
    assert!(!out.contains("has no memories"), "{out}");
}

#[test]
fn it_works_whatever_the_memory_setting_says() {
    let world = World::new();
    world.with_memories(&[(
        "kept",
        memory_file("kept", "Kept", "d", &[], "2026-01-01T00:00:00Z"),
    )]);
    let mut seen = Vec::new();
    for enabled in [false, true] {
        let config = world.temp.path().join(format!("config-{enabled}.toml"));
        fs::write(&config, format!("[memory]\nenabled = {enabled}\n")).unwrap();
        let mut cmd = isolated_command();
        cmd.arg("--parent-config")
            .arg(&config)
            .arg("--data-dir")
            .arg(world.data_dir().root())
            .args(["memory", "list"])
            .current_dir(world.project());
        let out = quiet(&cmd.output().unwrap());
        assert!(out.contains("Kept"), "enabled = {enabled}: {out}");
        seen.push(out);
    }
    assert_eq!(seen[0], seen[1]);
}

#[test]
fn it_reads_no_agent_home_and_opens_no_database() {
    let world = World::new();
    world.with_memories(&[(
        "kept",
        memory_file("kept", "Kept", "d", &[], "2026-01-01T00:00:00Z"),
    )]);
    // Homes that are not there: anything that went to read one would fail.
    let mut cmd = isolated_command();
    cmd.arg("--parent-no-config")
        .arg("--data-dir")
        .arg(world.data_dir().root())
        .arg("--claude-home")
        .arg(world.temp.path().join("no-claude"))
        .arg("--codex-home")
        .arg(world.temp.path().join("no-codex"))
        .arg("--gemini-home")
        .arg(world.temp.path().join("no-gemini"))
        .args(["memory", "list"])
        .current_dir(world.project());
    let out = quiet(&cmd.output().unwrap());
    assert!(out.contains("Kept"), "{out}");
    assert!(!world.data_dir().db_path().exists());
    assert!(!world.temp.path().join("no-claude").exists());
}

// --- exit 1: any other failure --------------------------------------------------------

#[cfg(unix)]
#[test]
fn a_directory_that_never_has_a_memory_is_a_failure_that_says_which() {
    let world = World::new();
    let said = failure(
        &world
            .command_in(Path::new("/"), &["memory", "list"])
            .output()
            .unwrap(),
        1,
    );
    assert!(said.contains("filesystem root"), "{said}");

    // The home directory, which is no repository. The variable is what the
    // platform's lookup reads first on Unix; on Windows it names no home.
    let home = world.temp.path().join("home");
    fs::create_dir_all(&home).unwrap();
    for args in [&["memory", "list"][..], &["memory", "search", "x"][..]] {
        let mut cmd = world.command_in(&home, args);
        cmd.env("HOME", &home);
        let said = failure(&cmd.output().unwrap(), 1);
        assert!(said.contains("home directory"), "{said}");
    }
    assert!(!world.data_dir().memories_dir().exists());
}

#[test]
fn a_lock_file_that_cannot_be_opened_is_a_failure_that_names_the_path() {
    let world = World::new();
    let dir = world.with_memories(&[]);
    // A directory where the lock file belongs: it cannot be opened for writing,
    // as a place banto may not write in cannot.
    fs::create_dir_all(dir.join(".lock")).unwrap();
    for args in [&["memory", "list"][..], &["memory", "search", "x"][..]] {
        let said = failure(&world.run(args), 1);
        assert!(
            said.contains(&dir.join(".lock").display().to_string()),
            "{said}"
        );
    }
}

#[test]
fn an_index_that_cannot_be_read_is_a_failure_and_is_left_as_it_is() {
    let world = World::new();
    let index = world.data_dir().project_index_path();
    fs::create_dir_all(index.parent().unwrap()).unwrap();
    fs::write(&index, "version = 9\n").unwrap();
    let before = snapshot(world.data_dir().root());
    let said = failure(&world.run(&["memory", "list"]), 1);
    assert!(said.contains("banto memory list"), "{said}");
    assert_eq!(snapshot(world.data_dir().root()), before);
}

#[test]
fn a_data_directory_inside_an_agents_home_is_a_failure() {
    let world = World::new();
    let claude = world.temp.path().join("claude");
    fs::create_dir_all(&claude).unwrap();
    let mut cmd = isolated_command();
    cmd.arg("--parent-no-config")
        .arg("--claude-home")
        .arg(&claude)
        .arg("--data-dir")
        .arg(claude.join("data"))
        .args(["memory", "list"])
        .current_dir(world.project());
    let output = cmd.output().unwrap();
    assert_eq!(output.status.code(), Some(1), "{}", text(&output.stderr));
    assert!(output.stdout.is_empty());
    assert!(
        text(&output.stderr).contains("agent's home"),
        "{}",
        text(&output.stderr)
    );
    assert!(!claude.join("data").exists());
}

// --- exit 2: wrong usage --------------------------------------------------------------

#[test]
fn a_search_with_no_word_in_it_is_a_usage_error() {
    let world = World::new();
    world.with_memories(&[]);
    let before = snapshot(world.data_dir().root());
    let none = failure(&world.run(&["memory", "search"]), 2);
    assert!(none.contains("WORD"), "{none}");
    for blank in ["", "   "] {
        let said = failure(&world.run(&["memory", "search", blank]), 2);
        assert!(said.contains("at least one word"), "{said}");
    }
    let said = failure(&world.run(&["memory", "search", "", " "]), 2);
    assert!(said.contains("at least one word"), "{said}");
    assert_eq!(snapshot(world.data_dir().root()), before);
}

// --- exit 5: the readable part, and a count of the rest -------------------------------

#[test]
fn files_that_are_not_memories_are_counted_on_stderr_and_the_rest_is_printed() {
    let world = World::new();
    let dir = world.with_memories(&[(
        "good",
        memory_file("good", "A good one", "d", &[], "2026-01-01T00:00:00Z"),
    )]);
    fs::write(dir.join("broken.md"), "no front matter at all").unwrap();
    fs::write(dir.join("README.md"), "# not a memory").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.join("good.md"), dir.join("linked.md")).unwrap();
    let skipped = if cfg!(unix) { 3 } else { 2 };

    for args in [&["memory", "list"][..], &["memory", "search", "good"][..]] {
        let output = world.run(args);
        let out = done(&output, 5);
        assert!(out.contains("A good one"), "{out}");
        assert_eq!(paths(&out).len(), 1, "{out}");
        let notice = text(&output.stderr);
        assert!(
            notice.contains(&format!("{skipped} files in {}", dir.display())),
            "{notice}"
        );
    }
}

// --- they create nothing --------------------------------------------------------------

/// Runs both commands in `world` and says what they printed, after checking that
/// the data directory is as it was.
fn changes_nothing(world: &World) {
    let data = world.data_dir();
    let before = snapshot(data.root());
    let existed = data.root().exists();
    for args in [&["memory", "list"][..], &["memory", "search", "relay"][..]] {
        let output = world.run(args);
        assert!(
            output.status.success(),
            "{args:?}: {}",
            text(&output.stderr)
        );
        assert_eq!(
            snapshot(data.root()),
            before,
            "{args:?} changed the data directory"
        );
        assert_eq!(data.root().exists(), existed, "{args:?}");
    }
}

#[test]
fn nothing_is_made_where_the_data_directory_is_not_there() {
    let world = World::new();
    fs::remove_dir_all(world.data_dir().root()).unwrap();
    changes_nothing(&world);
    assert!(!world.data_dir().root().exists());
}

#[test]
fn nothing_is_made_in_an_empty_data_directory() {
    let world = World::new();
    changes_nothing(&world);
    assert_eq!(fs::read_dir(world.data_dir().root()).unwrap().count(), 0);
}

#[test]
fn nothing_is_made_or_registered_for_a_directory_that_is_not_registered() {
    let world = World::new();
    // Another project is registered, with memories and lock files, so that a
    // command that took a lock or rewrote the index would leave a trace.
    let other = world.temp.path().join("other");
    fs::create_dir_all(other.join(".git")).unwrap();
    let id = match resolve_or_register_project_with_home(&world.data_dir(), &other, None) {
        ProjectResolution::Resolved { project_id, .. } => project_id,
        other => panic!("{other:?}"),
    };
    let dir = world.memory_dir(&id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(".lock"), "").unwrap();
    fs::write(world.data_dir().project_index_lock_path(), "").unwrap();
    fs::write(
        dir.join("a.md"),
        memory_file("a", "relay", "d", &[], "2026-01-01T00:00:00Z"),
    )
    .unwrap();
    let index = fs::read(world.data_dir().project_index_path()).unwrap();

    changes_nothing(&world);

    assert_eq!(
        fs::read(world.data_dir().project_index_path()).unwrap(),
        index
    );
    let out = quiet(&world.run(&["memory", "list"]));
    assert!(out.contains("not registered"), "{out}");
}

#[test]
fn nothing_is_made_for_a_registered_project_with_no_directory() {
    let world = World::new();
    let id = world.register();
    fs::remove_file(world.data_dir().project_index_lock_path()).ok();
    changes_nothing(&world);
    assert!(!world.memory_dir(&id).exists());
    assert!(!world.data_dir().project_index_lock_path().exists());
}

#[test]
fn no_lock_file_is_made_in_a_directory_that_has_none() {
    let world = World::new();
    let dir = world.with_memories(&[(
        "a",
        memory_file("a", "relay", "d", &[], "2026-01-01T00:00:00Z"),
    )]);
    assert!(!dir.join(".lock").exists());
    fs::remove_file(world.data_dir().project_index_lock_path()).ok();
    changes_nothing(&world);
    assert!(!dir.join(".lock").exists());
    assert!(!world.data_dir().project_index_lock_path().exists());
    let out = quiet(&world.run(&["memory", "list"]));
    assert!(out.contains("1 memory"), "{out}");
}

#[test]
fn lock_files_that_are_there_are_taken_and_left_as_they_were() {
    let world = World::new();
    let dir = world.with_memories(&[(
        "a",
        memory_file("a", "relay", "d", &[], "2026-01-01T00:00:00Z"),
    )]);
    fs::write(dir.join(".lock"), "").unwrap();
    fs::write(world.data_dir().project_index_lock_path(), "").unwrap();
    changes_nothing(&world);
}

// --- they wait for a writer's lock, where there is one --------------------------------

/// Holds `lock` exclusively while a `list` is started, checks that it has not
/// answered, and that it does once the lock is let go.
fn waits_for(world: &World, lock: &Path) {
    let holder = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(lock)
        .unwrap();
    holder.lock().unwrap();
    let mut child = world
        .command_in(&world.project(), &["memory", "list"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    thread::sleep(Duration::from_millis(500));
    assert!(
        child.try_wait().unwrap().is_none(),
        "it answered while {} was held",
        lock.display()
    );
    drop(holder);
    let mut out = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut out)
        .unwrap();
    let status = child.wait().unwrap();
    assert!(status.success(), "{out}");
    assert!(out.contains("1 memory"), "{out}");
}

#[test]
fn a_reader_waits_for_a_writer_holding_the_lock_of_the_memories() {
    let world = World::new();
    let dir = world.with_memories(&[(
        "a",
        memory_file("a", "title", "d", &[], "2026-01-01T00:00:00Z"),
    )]);
    fs::write(dir.join(".lock"), "").unwrap();
    waits_for(&world, &dir.join(".lock"));
}

#[test]
fn a_reader_waits_for_a_writer_holding_the_lock_of_the_index() {
    let world = World::new();
    world.with_memories(&[(
        "a",
        memory_file("a", "title", "d", &[], "2026-01-01T00:00:00Z"),
    )]);
    let lock = world.data_dir().project_index_lock_path();
    fs::write(&lock, "").unwrap();
    waits_for(&world, &lock);
}
