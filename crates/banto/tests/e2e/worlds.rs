//! A scenario's world, built the way the scenario builds it and left standing for
//! a person to start banto in. This is how a change is looked at by hand in the
//! state a scenario tests, without the scenario's keys: the same synthetic
//! brigade, the same stand-in `crit`, a database and homes that are not the
//! operator's.
//!
//! It is a test of this target because the target is the one place that holds the
//! scenarios' world builders, and a second program would need a crate of its own.
//! `#[ignore]` keeps it out of an ordinary run. See `README.md`.

use std::path::Path;

use crate::env::Sandbox;
use crate::scenarios::{crit, reading, reading_versions, search, setup, startup};

/// The variable that names the world to leave.
const NAME: &str = "E2E_WORLD";

struct World {
    name: &'static str,
    about: &'static str,
    build: fn() -> Sandbox,
}

/// One world per state a scenario starts in. A scenario that needs the world
/// under a name here builds it through the same function.
const WORLDS: &[World] = &[
    World {
        name: "reading",
        about: "a brigade with Progress and a Plan in draft; F5 reads it",
        build: reading::world,
    },
    World {
        name: "crit",
        about: "a Plan in draft and a stand-in `crit` on PATH; F5 then o",
        build: || {
            let (sandbox, crit) = crit::world();
            crit.leave();
            sandbox
        },
    },
    World {
        name: "search",
        about: "three sessions and a stand-in agent; / searches them",
        build: search::world,
    },
    World {
        name: "startup",
        about: "a brigade whose Director is in the list and has no pane",
        build: || startup::world().0,
    },
    World {
        name: "setup",
        about: "a hand-written config.toml and stand-ins on PATH; start it with the argument `setup`",
        build: setup::world,
    },
    World {
        name: "released",
        about: "a Plan whose in-force version the Planner released twice since you approved",
        build: reading_versions::released_world,
    },
    World {
        name: "diff",
        about: "a Plan with a draft that changes one line of the version in force",
        build: reading_versions::diff_world,
    },
    World {
        name: "same",
        about: "a Plan with a draft whose body is the version in force's",
        build: reading_versions::same_world,
    },
];

/// Builds the world `E2E_WORLD` names, leaves it, and prints how to start banto in
/// it and how to remove it. With no name, lists the worlds.
#[test]
#[ignore = "leaves a world behind: run it by name, see README.md"]
fn leave_a_world() {
    let Some(name) = std::env::var(NAME).ok().filter(|name| !name.is_empty()) else {
        println!("set {NAME} to one of:");
        for world in WORLDS {
            println!("  {:<9} {}", world.name, world.about);
        }
        return;
    };
    let Some(world) = WORLDS.iter().find(|world| world.name == name) else {
        let names: Vec<&str> = WORLDS.iter().map(|world| world.name).collect();
        panic!("no world named {name:?}; the worlds are {names:?}");
    };
    let sandbox = (world.build)();
    let launch = Launch::of(&sandbox);
    let root = sandbox.keep();
    std::fs::write(root.join("launch.ps1"), launch.powershell()).expect("write launch.ps1");
    std::fs::write(root.join("launch.sh"), launch.sh()).expect("write launch.sh");
    println!("world {}: {}", world.name, world.about);
    println!("left at {}", root.display());
    println!("start banto in it, PowerShell:");
    println!(
        "  pwsh -NoProfile -File {}",
        ps_quote(&root.join("launch.ps1"))
    );
    println!("start banto in it, sh:");
    println!("  sh {}", sh_quote(&root.join("launch.sh")));
    println!("remove it once banto has exited, PowerShell:");
    println!(
        "  Remove-Item -LiteralPath {} -Recurse -Force",
        ps_quote(&root)
    );
    println!("remove it once banto has exited, sh:");
    println!("  rm -rf -- {}", sh_quote(&root));
}

/// What starting banto in a world takes: the executable the scenarios run, its
/// arguments, and the environment, all of it and nothing else.
struct Launch {
    exe: String,
    args: Vec<String>,
    vars: Vec<(String, String)>,
}

impl Launch {
    fn of(sandbox: &Sandbox) -> Launch {
        Launch {
            exe: env!("CARGO_BIN_EXE_banto").to_string(),
            args: sandbox.banto_args(),
            vars: sandbox.vars(),
        }
    }

    /// A script that is run as a process of its own (`pwsh -File`), because it
    /// first removes every variable of the shell that started it: the scenarios'
    /// environment is a list and not an inheritance (`env.rs`), and a banto started
    /// from a pane would otherwise carry that pane's database and session.
    fn powershell(&self) -> String {
        let mut text = String::from("$keep = @{\n");
        for (name, value) in &self.vars {
            text.push_str(&format!("  {} = {}\n", ps_text(name), ps_text(value)));
        }
        text.push_str("}\n");
        text.push_str(
            "foreach ($name in @([Environment]::GetEnvironmentVariables().Keys)) {\n  \
             if (-not $keep.ContainsKey($name)) { Remove-Item -LiteralPath \"Env:$name\" }\n}\n\
             foreach ($entry in $keep.GetEnumerator()) {\n  \
             Set-Item -LiteralPath \"Env:$($entry.Key)\" -Value $entry.Value\n}\n",
        );
        text.push_str(&format!("& {}", ps_text(&self.exe)));
        for arg in &self.args {
            text.push(' ');
            text.push_str(&ps_text(arg));
        }
        text.push_str(" @args\nexit $LASTEXITCODE\n");
        text
    }

    fn sh(&self) -> String {
        let mut text = String::from("#!/bin/sh\nexec env -i");
        for (name, value) in &self.vars {
            text.push(' ');
            text.push_str(&sh_text(&format!("{name}={value}")));
        }
        text.push(' ');
        text.push_str(&sh_text(&self.exe));
        for arg in &self.args {
            text.push(' ');
            text.push_str(&sh_text(arg));
        }
        text.push_str(" \"$@\"\n");
        text
    }
}

fn ps_quote(path: &Path) -> String {
    ps_text(&path.display().to_string())
}

fn sh_quote(path: &Path) -> String {
    sh_text(&path.display().to_string())
}

/// A PowerShell single-quoted string, in which only `'` is special.
fn ps_text(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// A POSIX shell single-quoted string.
fn sh_text(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

#[test]
fn quoting_survives_a_single_quote() {
    assert_eq!(ps_text("a'b"), "'a''b'");
    assert_eq!(sh_text("a'b"), r"'a'\''b'");
    assert_eq!(ps_text("C:\\x y"), "'C:\\x y'");
}

#[test]
fn the_launch_scripts_name_every_variable_the_world_sets() {
    let sandbox = Sandbox::new();
    let launch = Launch::of(&sandbox);
    let (powershell, sh) = (launch.powershell(), launch.sh());
    for (name, _) in sandbox.vars() {
        assert!(powershell.contains(&ps_text(&name)), "{name}");
        assert!(sh.contains(&format!("'{name}=")), "{name}");
    }
    assert!(powershell.contains("--data-dir"));
    assert!(sh.contains("--data-dir"));
}

/// The launch script a person is given starts the same banto in the same world:
/// run in a PTY from a shell that carries a real banto's variables, it shows the
/// seeded Director, and `q` ends it with the exit code of banto's own.
#[test]
fn the_launch_script_opens_the_world_and_quits_with_q() {
    use crate::driver::{Key, Place, Ui};
    use banto_core::model::PtyExitReason;

    let sandbox = startup::world().0;
    let launch = Launch::of(&sandbox);
    let script = sandbox.root().join(if cfg!(windows) {
        "launch.ps1"
    } else {
        "launch.sh"
    });
    let argv = if cfg!(windows) {
        std::fs::write(&script, launch.powershell()).expect("write launch.ps1");
        let Some(pwsh) = on_path("pwsh") else {
            eprintln!("skipped: pwsh is not on PATH");
            return;
        };
        vec![
            pwsh,
            "-NoProfile".to_string(),
            "-File".to_string(),
            script.display().to_string(),
        ]
    } else {
        std::fs::write(&script, launch.sh()).expect("write launch.sh");
        vec!["sh".to_string(), script.display().to_string()]
    };
    // What a pane of a running banto carries, and what the script has to drop.
    let polluted = [
        ("BANTO_PARENT_DB".to_string(), "not-a-database".to_string()),
        ("CLAUDECODE".to_string(), "1".to_string()),
    ];
    let mut ui = Ui::start_with(&argv, &sandbox.work(), &polluted, &[]);
    ui.wait_for("the seeded Director in the list", |screen| {
        Place::List.shown(screen) && screen.contains(startup::DIRECTOR_TITLE)
    });
    let exit = ui.press_to_exit(Place::List, Key::Char('q'));
    assert_eq!(exit, PtyExitReason::Code(0));
}

/// The first `name` file in a directory of `PATH`, with `PATHEXT` on Windows.
fn on_path(name: &str) -> Option<String> {
    let extensions: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".EXE".to_string())
            .split(';')
            .map(str::to_string)
            .collect()
    } else {
        vec![String::new()]
    };
    std::env::split_paths(&std::env::var_os("PATH")?)
        .flat_map(|dir| {
            extensions
                .iter()
                .map(move |ext| dir.join(format!("{name}{ext}")))
        })
        .find(|candidate| candidate.is_file())
        .map(|path| path.display().to_string())
}
