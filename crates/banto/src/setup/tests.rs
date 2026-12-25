use std::fs;
use std::io::Cursor;

use super::*;
use crate::line_input::Scripted;

struct World {
    dir: tempfile::TempDir,
    place: startup::SetupPlace,
    path_var: std::ffi::OsString,
    agy_install: AgyInstall,
    startup_refusal: Option<&'static str>,
    colour: bool,
    command_line: &'static str,
}

struct Ran {
    code: Code,
    screen: String,
    said: Option<String>,
}

impl World {
    /// A temporary directory with stand-ins for `agents` on its `PATH`.
    fn with(agents: &[&str]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        fs::create_dir(&bin).unwrap();
        for agent in agents {
            let file = bin.join(format!("{agent}{}", std::env::consts::EXE_SUFFIX));
            fs::write(&file, "").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        let place = startup::SetupPlace {
            config: Some(dir.path().join("config.toml")),
            user_home: Some(dir.path().to_path_buf()),
            claude_home: Some(dir.path().join(".claude")),
            codex_home: Some(dir.path().join(".codex")),
            gemini_home: Some(dir.path().join(".gemini")),
        };
        Self {
            path_var: bin.into_os_string(),
            dir,
            place,
            agy_install: AgyInstall::NotInstalled,
            startup_refusal: None,
            colour: false,
            command_line: "banto",
        }
    }

    fn config(&self) -> PathBuf {
        self.dir.path().join("config.toml")
    }

    fn file(&self) -> Option<String> {
        fs::read_to_string(self.config()).ok()
    }

    fn run(&self, typed: &str) -> Ran {
        self.run_as(true, typed, &mut |_| {})
    }

    /// `before` is called ahead of each question with its number, from 1.
    fn run_as(&self, interactive: bool, typed: &str, before: &mut dyn FnMut(usize)) -> Ran {
        let mut input = Cursor::new(typed.as_bytes().to_vec());
        let mut out = Vec::new();
        let mut asked = 0;
        let install = self.agy_install;
        let refusal = self.startup_refusal;
        let (code, said) = run(
            &Call {
                place: &self.place,
                interactive,
                command_line: self.command_line,
                path_var: Some(&self.path_var),
                pathext: cfg!(windows).then(|| OsStr::new(".EXE")),
                agy_support: AgySupport {
                    worker: true,
                    goinkyo: true,
                    planner: true,
                },
                agy_listable: true,
                agy_install: &move || install,
                colour: self.colour,
                startup_check: &move || refusal.map_or(Ok(()), |why| Err(why.to_string())),
            },
            &mut Terminal {
                input: &mut Scripted {
                    lines: &mut input,
                    discard: &mut || {
                        asked += 1;
                        before(asked);
                    },
                },
                out: &mut out,
            },
        );
        Ran {
            code,
            screen: String::from_utf8(out).unwrap(),
            said,
        }
    }
}

/// Enter on every question of a run with two agents and no `crit`: main,
/// Worker, customise, memory, then the confirmation.
const ENTER: &str = "\n\n\n\n\n";

#[test]
fn enter_throughout_makes_a_file_that_loads() {
    let world = World::with(&["claude", "codex"]);
    let ran = world.run(ENTER);
    assert_eq!((ran.code, &ran.said), (0, &None), "{}", ran.screen);
    let text = world.file().unwrap();
    assert!(text.starts_with("# Written by `banto setup`."), "{text}");
    let loaded = banto_io::config::load(&world.config()).unwrap();
    assert_eq!(loaded.default_agent, Some(AgentKind::ClaudeCode));
    assert!(!loaded.memory.enabled);
    assert!(ran.screen.contains("  agy    not found"), "{}", ran.screen);
    assert!(ran.screen.contains("New file "), "{}", ran.screen);
    assert!(ran.screen.contains("Restart banto"), "{}", ran.screen);

    let again = world.run(ENTER);
    assert_eq!(again.code, 0, "{}", again.screen);
    assert!(
        again.screen.contains("Nothing to change."),
        "{}",
        again.screen
    );
    assert_eq!(world.file().unwrap(), text);
}

#[test]
fn the_end_of_input_cancels_and_writes_nothing() {
    for typed in ["", "\n", "\n\n\n\n", "\n\n\n\ny"] {
        let world = World::with(&["claude", "codex"]);
        let ran = world.run(typed);
        assert_eq!(ran.code, 3, "{typed:?}: {}", ran.screen);
        assert!(ran.screen.contains("Cancelled."), "{}", ran.screen);
        assert_eq!(world.file(), None, "{typed:?}");
    }
}

#[test]
fn n_at_the_end_writes_nothing() {
    let world = World::with(&["claude", "codex"]);
    let ran = world.run("\n\n\n\nmaybe\nn\n");
    assert_eq!(ran.code, 3, "{}", ran.screen);
    assert!(
        ran.screen.contains("Please answer y or n."),
        "{}",
        ran.screen
    );
    assert_eq!(world.file(), None);
}

#[test]
fn without_a_terminal_nothing_is_asked_or_written() {
    let world = World::with(&["claude"]);
    let ran = world.run_as(false, ENTER, &mut |_| {});
    assert_eq!(ran.code, 1);
    assert_eq!(ran.screen, "");
    assert!(ran.said.unwrap().contains("needs a terminal"));
    assert_eq!(world.file(), None);
}

#[test]
fn with_no_agent_found_nothing_is_asked_or_written() {
    let world = World::with(&[]);
    let ran = world.run(ENTER);
    assert_eq!(ran.code, 1);
    assert!(ran.said.unwrap().contains("[agent_binaries]"));
    assert!(!ran.screen.contains('?'), "{}", ran.screen);
    assert_eq!(world.file(), None);
}

#[test]
fn a_file_inside_an_agent_home_is_refused_before_anything_is_asked() {
    let mut world = World::with(&["claude"]);
    let home = world.dir.path().join(".claude");
    fs::create_dir(&home).unwrap();
    world.place.config = Some(home.join("config.toml"));
    let ran = world.run(ENTER);
    assert_eq!(ran.code, 1);
    assert_eq!(ran.screen, "");
    assert!(ran.said.unwrap().contains("only reads"));
    assert!(!home.join("config.toml").exists());
}

#[cfg(unix)]
#[test]
fn a_link_into_an_agent_home_is_refused_too() {
    let world = World::with(&["claude"]);
    let home = world.dir.path().join(".codex");
    fs::create_dir(&home).unwrap();
    fs::write(home.join("config.toml"), "").unwrap();
    std::os::unix::fs::symlink(home.join("config.toml"), world.config()).unwrap();
    let ran = world.run("y\n\n\n\n\n");
    assert_eq!(ran.code, 1);
    assert_eq!(ran.screen, "");
    assert_eq!(fs::read_to_string(home.join("config.toml")).unwrap(), "");
}

#[test]
fn a_broken_file_is_named_and_left_alone() {
    let world = World::with(&["claude"]);
    fs::write(world.config(), "[memory\n").unwrap();
    let ran = world.run(ENTER);
    assert_eq!(ran.code, 1);
    assert!(ran.said.unwrap().contains("line 1"), "{}", ran.screen);
    assert_eq!(world.file().unwrap(), "[memory\n");
}

#[test]
fn one_changed_answer_changes_one_line_of_a_file_with_comments() {
    let world = World::with(&["claude", "codex"]);
    let before = "# mine\nagents = \"all\" # keep\n\n[brigade]\nworker_agent = \"inherit\" # why\n";
    fs::write(world.config(), before).unwrap();
    let ran = world.run("\nselect\n\n\n\n");
    assert_eq!(ran.code, 0, "{}{:?}", ran.screen, ran.said);
    assert!(
        ran.screen
            .contains("[brigade] worker_agent: \"inherit\" -> \"select\""),
        "{}",
        ran.screen
    );
    assert_eq!(
        world.file().unwrap(),
        before.replace("\"inherit\"", "\"select\"")
    );
}

#[test]
fn a_file_that_changed_while_the_questions_were_answered_is_not_written() {
    let world = World::with(&["claude", "codex"]);
    fs::write(world.config(), "# one\n").unwrap();
    let path = world.config();
    // The confirmation is the fifth thing asked.
    let ran = world.run_as(true, "\nselect\n\n\n\n", &mut |asked| {
        if asked == 5 {
            fs::write(&path, "# two\n").unwrap();
        }
    });
    assert_eq!(ran.code, 1, "{}", ran.screen);
    assert!(ran.said.unwrap().contains("run `banto setup` again"));
    assert_eq!(world.file().unwrap(), "# two\n");
}

#[test]
fn what_is_left_to_do_is_said_sync_before_import() {
    let world = World::with(&["agy"]);
    // Worker, customise, memory, sync, confirm.
    let ran = world.run("\n\ny\nhttps://me:hunter2@example.com/notes.git\n\n");
    assert_eq!(ran.code, 0, "{}{:?}", ran.screen, ran.said);
    let at = |part: &str| {
        ran.screen
            .find(part)
            .unwrap_or_else(|| panic!("{part}: {}", ran.screen))
    };
    at("run `banto agy install`");
    assert!(at("banto memory sync` in each") < at("banto memory import"));
}

#[test]
fn nothing_is_said_of_agy_where_it_is_already_set_up() {
    let mut world = World::with(&["agy"]);
    world.agy_install = AgyInstall::Ready;
    let ran = world.run("\n\n\n\n");
    assert_eq!(ran.code, 0, "{}{:?}", ran.screen, ran.said);
    assert!(!ran.screen.contains("agy install"), "{}", ran.screen);
}

#[test]
fn a_changed_repository_is_shown_without_either_password() {
    let world = World::with(&["claude"]);
    fs::write(
        world.config(),
        "[memory]\nenabled = true\nsync_repository = \"https://me:oldpass@example.com/a.git\"\n",
    )
    .unwrap();
    // Worker, customise, memory, sync, confirm.
    let ran = world.run("\n\ny\nhttps://me:newpass@example.com/b.git\n\n");
    assert_eq!(ran.code, 0, "{}{:?}", ran.screen, ran.said);
    assert!(!ran.screen.contains("oldpass"), "{}", ran.screen);
    assert!(!ran.screen.contains("newpass"), "{}", ran.screen);
    assert!(ran.screen.contains("sync_repository: "), "{}", ran.screen);
    assert!(!ran.screen.contains("memory import"), "{}", ran.screen);
}

#[test]
fn a_file_startup_refuses_is_refused_before_anything_is_asked() {
    let mut world = World::with(&["claude"]);
    fs::write(world.config(), "data_dir = \"\"\n").unwrap();
    world.startup_refusal = Some("`data_dir` is empty");
    let ran = world.run(ENTER);
    assert_eq!(ran.code, 1);
    assert!(!ran.screen.contains('?'), "{}", ran.screen);
    assert!(ran.said.unwrap().contains("`data_dir` is empty"));
    assert_eq!(world.file().unwrap(), "data_dir = \"\"\n");
}

#[test]
fn an_empty_config_variable_is_refused_as_startup_refuses_it() {
    let mut world = World::with(&["claude"]);
    world.place.config = Some(PathBuf::new());
    let ran = world.run(ENTER);
    assert_eq!((ran.code, ran.screen.as_str()), (1, ""));
    assert!(ran.said.unwrap().contains("banto did not start"));
}

#[test]
fn the_sync_line_is_not_said_when_this_run_left_the_repository_as_it_was() {
    // Memory turned off, and the Worker alone changed.
    for typed in ["\n\n\nn\n\n", "\nselect\n\n\n\n"] {
        let world = World::with(&["claude", "codex"]);
        fs::write(
            world.config(),
            "[memory]\nenabled = true\nsync_repository = \"https://example.com/a.git\"\n",
        )
        .unwrap();
        let ran = world.run(typed);
        assert_eq!(ran.code, 0, "{}{:?}", ran.screen, ran.said);
        assert!(ran.screen.contains("Restart banto"), "{}", ran.screen);
        assert!(!ran.screen.contains("memory sync`"), "{}", ran.screen);
    }
}

#[test]
fn a_password_alone_changing_says_that_something_is_hidden() {
    let world = World::with(&["claude"]);
    fs::write(
        world.config(),
        "[memory]\nenabled = true\nsync_repository = \"https://me:old@example.com/a.git\"\n",
    )
    .unwrap();
    let ran = world.run("\n\ny\nhttps://me:new@example.com/a.git\n\n");
    assert_eq!(ran.code, 0, "{}{:?}", ran.screen, ran.said);
    assert!(ran.screen.contains("(password hidden)"), "{}", ran.screen);
}

/// `text` without its escape sequences, having checked that each style is reset
/// before its line ends.
fn stripped(text: &str) -> String {
    let mut plain = String::new();
    let mut open = false;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            let codes: String = chars.by_ref().take_while(|c| *c != 'm').collect();
            open = codes != "[0";
            continue;
        }
        assert!(!(open && c == '\n'), "a style runs past its line: {plain}");
        plain.push(c);
    }
    assert!(!open, "a style is left set: {plain}");
    plain
}

/// The same run with and without colour, from the same file.
fn both(world: &mut World, before: Option<&str>, typed: &str) -> (String, String) {
    let mut run = |colour: bool| {
        match before {
            Some(text) => fs::write(world.config(), text).unwrap(),
            None => {
                let _ = fs::remove_file(world.config());
            }
        }
        world.colour = colour;
        let ran = world.run(typed);
        (ran.screen, world.file())
    };
    let (plain, plain_file) = run(false);
    let (coloured, coloured_file) = run(true);
    assert_eq!(coloured_file, plain_file);
    assert!(!plain.contains('\u{1b}'), "{plain}");
    assert!(coloured.contains('\u{1b}'), "{coloured}");
    assert_eq!(stripped(&coloured), plain);
    (plain, coloured)
}

#[test]
fn colour_adds_escapes_and_nothing_else_whatever_the_run_does() {
    let mut world = World::with(&["claude", "codex", "crit"]);
    // A new file, with every question and a refused answer.
    let typed = "9\n2\n\ny\nm\n\n\n\n\n\n\n\n\n\ny\nhttps://example.com/a.git\ny\n\n";
    let (plain, coloured) = both(&mut world, None, typed);
    assert!(plain.contains("please answer again"), "{plain}");
    assert!(plain.contains("To sync memories"), "{plain}");
    assert!(coloured.contains("38;2;16;163;127mcodex"), "{coloured:?}");

    let file = "[memory]\nenabled = true\nsync_repository = \"https://me:x@example.com/a.git\"\n";
    let typed = "\ncodex\n\ny\nhttps://me:y@example.com/a.git\n\n\n";
    let (plain, _) = both(&mut world, Some(file), typed);
    assert!(plain.contains("(password hidden)"), "{plain}");

    // Declined, cut off, and nothing to change.
    both(&mut world, None, "\n\n\n\n\nmaybe\nn\n");
    both(&mut world, None, "\n\n");
    let (plain, _) = both(&mut world, Some(file), "\n\n\n\n\n\n");
    assert!(plain.contains("Nothing to change."), "{plain}");
}

#[test]
fn a_control_character_in_a_configured_value_is_not_printed() {
    let world = World::with(&["claude"]);
    fs::write(
        world.config(),
        "[brigade.claude]\nworker_model = \"a\\u001b[31mb\"\n",
    )
    .unwrap();
    let ran = world.run("\ny\n\n\n\n\n\n\n\n\n\n\n\n\n\n");
    assert!(ran.screen.contains("[a?[31mb]"), "{}", ran.screen);
    assert!(!ran.screen.contains('\u{1b}'), "{}", ran.screen);
}

#[test]
fn colour_is_off_for_no_color_a_dumb_terminal_and_a_console_without_it() {
    let set = |value: &'static str| Some(OsStr::new(value));
    assert!(colour_wanted(None, set("xterm"), true));
    assert!(colour_wanted(None, None, true));
    assert!(colour_wanted(set(""), set("xterm"), true));
    assert!(!colour_wanted(set("1"), set("xterm"), true));
    assert!(!colour_wanted(None, set("dumb"), true));
    assert!(!colour_wanted(None, set("xterm"), false));
}

#[test]
fn only_the_command_name_of_an_error_is_marked() {
    let marked = mark_error("banto setup: no agent", true);
    assert_eq!(stripped(&marked), "banto setup: no agent");
    assert!(marked.ends_with(" no agent"), "{marked:?}");
    assert_eq!(
        mark_error("banto setup: no agent", false),
        "banto setup: no agent"
    );
    assert_eq!(mark_error("banto: other", true), "banto: other");
}

// A file name with a control character is one only Unix takes.
#[cfg(unix)]
#[test]
fn a_control_character_in_a_configured_program_is_not_printed() {
    use std::os::unix::fs::PermissionsExt as _;
    let world = World::with(&[]);
    let program = world.dir.path().join("cl\u{1b}aude");
    fs::write(&program, "").unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let escaped = program.display().to_string().replace('\u{1b}', "\\u001b");
    fs::write(
        world.config(),
        format!("[agent_binaries]\nclaude = \"{escaped}\"\n"),
    )
    .unwrap();
    let ran = world.run(ENTER);
    assert!(ran.screen.contains("cl?aude"), "{}", ran.screen);
    assert!(!ran.screen.contains('\u{1b}'), "{}", ran.screen);
}

#[test]
fn an_8_bit_control_in_a_configured_value_is_not_printed_in_the_changes() {
    let world = World::with(&["claude"]);
    fs::write(
        world.config(),
        "[brigade.claude]\nworker_model = \"a\\u009bb\"\n",
    )
    .unwrap();
    // Customise, and a new Worker model.
    let ran = world.run("\ny\nopus\n\n\n\n\n\n\n\n\n\n\n\n\n");
    assert!(
        ran.screen.contains("-> \"opus\""),
        "{}{:?}",
        ran.screen,
        ran.said
    );
    assert!(!ran.screen.contains('\u{9b}'), "{}", ran.screen);
}

#[test]
fn what_is_said_on_standard_error_carries_no_control_character() {
    let mut world = World::with(&["claude"]);
    fs::write(world.config(), "").unwrap();
    world.startup_refusal = Some("`data_dir` is \u{1b}]0;T\u{7}\nsecond\tline");
    let said = world.run(ENTER).said.unwrap();
    assert!(said.contains("?]0;T?\nsecond\tline"), "{said:?}");

    // A parse error repeats the line it is about.
    fs::write(world.config(), "agents = \u{1b}[31m\n").unwrap();
    let said = world.run(ENTER).said.unwrap();
    assert!(said.contains("could not be used"), "{said:?}");
    assert!(!said.contains('\u{1b}'), "{said:?}");
}

// A file name with a control character is one only Unix takes.
#[cfg(unix)]
#[test]
fn a_control_character_in_a_path_is_not_printed() {
    let mut world = World::with(&["claude", "codex"]);
    let file = world.dir.path().join("co\u{1b}nfig.toml");
    world.place.config = Some(file.clone());
    world.command_line = "banto --config co\u{1b}nfig.toml";
    // Memory on with a repository, so that a command is suggested.
    let ran = world.run("\n\n\ny\nhttps://example.com/a.git\n\n");
    assert_eq!(ran.code, 0, "{}{:?}", ran.screen, ran.said);
    assert!(file.exists());
    assert!(ran.screen.contains("Wrote "), "{}", ran.screen);
    assert!(
        ran.screen.contains("co?nfig.toml memory sync"),
        "{}",
        ran.screen
    );
    assert!(!ran.screen.contains('\u{1b}'), "{}", ran.screen);

    // Through a link, the changes name both.
    let link = world.dir.path().join("link.toml");
    std::os::unix::fs::symlink(&file, &link).unwrap();
    world.place.config = Some(link);
    let ran = world.run("codex\n\n\n\n\n");
    assert!(ran.screen.contains("(a link to "), "{}", ran.screen);
    assert!(!ran.screen.contains('\u{1b}'), "{}", ran.screen);
}
