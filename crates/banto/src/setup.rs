//! `banto setup`: finds the agents, asks the questions of
//! [`banto_core::setup`] line by line, shows what they would write and writes it
//! through [`banto_io::config_edit`]. Starts no agent, `crit`, `git` or network.
//! The behaviour is `docs/requirements/setup.md`.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use banto_core::config::{AgyInstall, Config, resolve_agents};
use banto_core::memory::sync::namespace::display_url;
use banto_core::model::{AgentKind, AgySupport};
use banto_core::setup::{Facts, Outcome, Setup, main_agents};
use banto_io::config::ConfigError;
use banto_io::config_edit::{self, Change, Edit, PrepareError, Prepared, WriteError};

use crate::agy_cli;
use crate::launch;
use crate::memory_cli::EXIT_FAILED;
use crate::memory_sync::{EXIT_DECLINED, Terminal};
use crate::startup;

mod style;

pub(crate) use style::wanted as colour_wanted;
use style::{Paint, Style};

const COMMAND: &str = "banto setup";

const HEADER: &str = "Written by `banto setup`.
Every key is optional. All of them are described at
https://github.com/kt81/banto/blob/main/docs/configuration.md";

/// What one call was asked to do, and what it may use.
pub(crate) struct Call<'a> {
    /// The config file, and the homes it must not be in.
    pub place: &'a startup::SetupPlace,
    /// Stdin and stdout are both a terminal.
    pub interactive: bool,
    /// `banto` with the global options this call was given.
    pub command_line: &'a str,
    pub path_var: Option<&'a OsStr>,
    pub pathext: Option<&'a OsStr>,
    pub agy_support: AgySupport,
    pub agy_listable: bool,
    /// Whether `banto agy install` has been run. Asked only where the answers
    /// make agy used.
    pub agy_install: &'a dyn Fn() -> AgyInstall,
    /// Why banto would not start with the config file that is there, by
    /// startup's own checks.
    pub startup_check: &'a dyn Fn() -> Result<(), String>,
    /// Whether standard output takes colour ([`colour_wanted`]).
    pub colour: bool,
}

/// How a call ended. A failure has already been said on standard error.
type Code = i32;

/// Why a call stopped before writing: its status and what to say.
struct Stop {
    code: Code,
    message: String,
}

fn failed(message: impl std::fmt::Display) -> Stop {
    Stop {
        code: EXIT_FAILED,
        message: format!("{COMMAND}: {message}"),
    }
}

/// `message` with the command's name in front of it marked, for standard error.
pub(crate) fn mark_error(message: &str, colour: bool) -> String {
    let name = format!("{COMMAND}:");
    match message.strip_prefix(&name) {
        Some(rest) => format!("{}{rest}", Paint(colour).text(Style::Error, &name)),
        None => message.to_string(),
    }
}

/// Input ended, or the answer was no.
fn cancelled() -> Stop {
    Stop {
        code: EXIT_DECLINED,
        message: String::new(),
    }
}

/// `text` as it may be printed: a control character in it, other than a newline
/// or a tab, would act on the terminal. Paths, configured values and the errors
/// that repeat them can all carry one.
fn printable(text: &str) -> String {
    text.replace(|c: char| c.is_control() && !matches!(c, '\n' | '\t'), "?")
}

fn printable_path(path: &Path) -> String {
    printable(&path.display().to_string())
}

/// Runs the command. The second value is what to say on standard error.
pub(crate) fn run(call: &Call, terminal: &mut Terminal) -> (Code, Option<String>) {
    match setup(call, terminal) {
        Ok(()) => (0, None),
        Err(stop) => (
            stop.code,
            (!stop.message.is_empty()).then(|| printable(&stop.message)),
        ),
    }
}

fn say(terminal: &mut Terminal, text: &str) -> Result<(), Stop> {
    terminal
        .out
        .write_all(text.as_bytes())
        .and_then(|()| terminal.out.flush())
        .map_err(|error| failed(format!("could not write to the terminal: {error}")))
}

/// One line typed after the question on screen, or [`cancelled`] at the end of
/// input, which is not Enter.
fn read_answer(terminal: &mut Terminal, paint: Paint) -> Result<String, Stop> {
    let line = terminal
        .input
        .read_line(terminal.out)
        .map_err(|error| failed(format!("could not read the answer: {error}")))?;
    let Some(line) = line else {
        let cancelled_line = paint.text(Style::Warn, "Cancelled. Nothing was written.");
        say(terminal, &format!("{cancelled_line}\n"))?;
        return Err(cancelled());
    };
    Ok(line)
}

fn refuse_agent_home(call: &Call, path: &Path) -> Result<(), Stop> {
    let place = call.place;
    match startup::inside_an_agent_home(
        path,
        place.claude_home.as_deref(),
        place.codex_home.as_deref(),
        place.gemini_home.as_deref(),
    ) {
        Some((label, home)) => Err(failed(format!(
            "{} is inside the {label} ({}), which banto only reads. Nothing was written.",
            path.display(),
            home.display()
        ))),
        None => Ok(()),
    }
}

fn unusable(error: &ConfigError) -> Stop {
    failed(format!(
        "config file {} could not be used:\n{}\nIt was not changed.",
        error.path().display(),
        error.reason()
    ))
}

/// The agents `agents` leaves on, each with its program where it is there.
fn detect(call: &Call, config: &Config) -> Result<Vec<(AgentKind, Option<PathBuf>)>, Stop> {
    let mut binaries = config.clone();
    startup::expand_config(
        &mut binaries,
        call.place.user_home.as_deref(),
        startup::Strictness::Strict,
        &startup::ConfigFile::None,
    )
    .map_err(failed)?;
    Ok(resolve_agents(&config.agents)
        .enabled
        .into_iter()
        .map(|agent| {
            let name = launch::agent_binary(agent, &binaries.agent_binaries);
            (agent, agy_cli::locate(&name, call.path_var, call.pathext))
        })
        .collect())
}

fn setup(call: &Call, terminal: &mut Terminal) -> Result<(), Stop> {
    if !call.interactive {
        return Err(failed(
            "needs a terminal: standard input and output must both be one",
        ));
    }
    let path =
        call.place.config.as_deref().ok_or_else(|| {
            failed("banto found no home directory, so name a file with `--config`")
        })?;
    // `BANTO_CONFIG` set to nothing names no file.
    if path.as_os_str().is_empty() {
        return Err(Stop {
            code: EXIT_FAILED,
            message: startup::refusal_message(&ConfigError::Missing {
                path: path.to_path_buf(),
            }),
        });
    }
    // Before any question; the file written is looked at again below.
    let target = config_edit::follow_links(path)
        .map_err(|error| failed(format!("could not read {}: {error}", path.display())))?;
    refuse_agent_home(call, path)?;
    refuse_agent_home(call, &target)?;
    let new_file = !target
        .try_exists()
        .map_err(|error| failed(format!("could not read {}: {error}", path.display())))?;
    let current = banto_io::config::load(path).map_err(|error| unusable(&error))?;
    if !new_file {
        (call.startup_check)().map_err(|why| {
            failed(format!(
                "banto would not start: {why}\nNothing was written."
            ))
        })?;
    }

    let paint = Paint(call.colour);
    let agents = detect(call, &current)?;
    let crit = agy_cli::locate("crit", call.path_var, call.pathext);
    let mut header = format!(
        "{} {}",
        paint.text(Style::Heading, "Config file:"),
        paint.text(Style::Path, &printable_path(path))
    );
    if new_file {
        header.push(' ');
        header.push_str(&paint.text(Style::Good, "(new)"));
    }
    say(terminal, &header)?;
    say(
        terminal,
        &format!("\n{}\n", paint.text(Style::Heading, "Agents:")),
    )?;
    for (agent, found) in &agents {
        let found = match found {
            // It may be an `[agent_binaries]` value.
            Some(path) => paint.text(Style::Good, &printable_path(path)),
            None => paint.text(Style::Warn, "not found"),
        };
        let token = agent.as_token();
        let painted = paint.text(Style::Agent(*agent), token);
        let padding = 7usize.saturating_sub(token.len());
        say(terminal, &format!("  {painted}{:padding$}{found}\n", ""))?;
    }
    let facts = Facts {
        found: agents
            .iter()
            .filter(|(_, found)| found.is_some())
            .map(|(agent, _)| *agent)
            .collect(),
        crit_found: crit.is_some(),
        new_file,
        agy_listable: call.agy_listable,
        agy_support: call.agy_support,
    };
    // A configured agent alone is not one that can be set up.
    if facts.found.is_empty() || main_agents(&facts, &current).is_empty() {
        return Err(failed(
            "no agent was found. Put one on PATH, or name it under [agent_binaries] \
             in the config file. Nothing was written.",
        ));
    }

    let outcome = ask(Setup::new(facts, current.clone()), terminal, paint)?;
    let edit = match config_edit::prepare(path, &outcome.settings, &outcome.expected, HEADER) {
        Ok(Prepared::Unchanged) => {
            let nothing = paint.text(Style::Good, "Nothing to change.");
            return say(terminal, &format!("\n{nothing}\n"));
        }
        Ok(Prepared::Write(edit)) => edit,
        Err(PrepareError::Config(error)) => return Err(unusable(&error)),
        Err(PrepareError::ByHand(by_hand)) => {
            return Err(failed(format!(
                "{}. Nothing was written. Set these in {} yourself:\n\n{}",
                by_hand.why,
                path.display(),
                by_hand.lines
            )));
        }
    };
    refuse_agent_home(call, edit.target())?;
    confirm(&edit, &current, &outcome, terminal, paint)?;
    edit.write().map_err(|error| match error {
        WriteError::Changed => failed(
            "the file changed while you were answering. Nothing was written; run `banto setup` \
             again.",
        ),
        WriteError::Io(error) => failed(format!("could not write {}: {error}", path.display())),
    })?;
    after(call, path, &current, &outcome, terminal, paint)
}

fn ask(mut setup: Setup, terminal: &mut Terminal, paint: Paint) -> Result<Outcome, Stop> {
    while let Some(question) = setup.question_spans() {
        // Before the question is shown, so that only what answers it is read.
        terminal.input.discard_typed();
        say(terminal, &paint.question(&question))?;
        while !setup.answer(&read_answer(terminal, paint)?) {
            terminal.input.discard_typed();
            let again = setup.question_spans().unwrap_or_default();
            let not_understood =
                paint.text(Style::Warn, "That was not understood; please answer again.");
            say(terminal, &format!("{not_understood}\n"))?;
            say(terminal, &paint.question(&again))?;
        }
    }
    for note in setup.take_notes() {
        say(terminal, &format!("\n{}\n", paint.text(Style::Warn, &note)))?;
    }
    Ok(setup.finish())
}

/// A change as the confirmation shows it. A repository's URL may carry a
/// password, which is not repeated.
fn change_line(change: &Change, current: &Config, expected: &Config, paint: Paint) -> String {
    let table = change.table.join(".");
    let key = if table.is_empty() {
        change.key.to_string()
    } else {
        format!("[{table}] {}", change.key)
    };
    let mut hidden = false;
    let (before, after) = if change.key == "sync_repository" {
        let shown = |config: &Config| {
            config
                .memory
                .sync_repository
                .as_deref()
                .map(|url| format!("\"{}\"", display_url(url)))
        };
        hidden = [current, expected].iter().any(|config| {
            config
                .memory
                .sync_repository
                .as_deref()
                .is_some_and(|url| display_url(url) != url)
        });
        (
            change.before.as_ref().and_then(|_| shown(current)),
            shown(expected).unwrap_or_default(),
        )
    } else {
        (change.before.clone(), change.after.clone())
    };
    let before = match before {
        Some(before) => paint.text(Style::Old, &printable(&before)),
        None => paint.text(Style::Unset, "(not set)"),
    };
    let note = if hidden {
        format!(" {}", paint.text(Style::Warn, "(password hidden)"))
    } else {
        String::new()
    };
    let key = paint.text(Style::Key, &key);
    let after = paint.text(Style::New, &printable(&after));
    format!("  {key}: {before} -> {after}{note}\n")
}

fn confirm(
    edit: &Edit,
    current: &Config,
    outcome: &Outcome,
    terminal: &mut Terminal,
    paint: Paint,
) -> Result<(), Stop> {
    let mut shown = String::new();
    let path = paint.text(Style::Path, &printable_path(edit.path()));
    let link = if edit.target() == edit.path() {
        String::new()
    } else {
        format!(
            " (a link to {})",
            paint.text(Style::Path, &printable_path(edit.target()))
        )
    };
    if edit.is_new() {
        shown.push_str(&format!(
            "\n{} {path}{link}:\n\n{}\n",
            paint.text(Style::Heading, "New file"),
            paint.toml(edit.text())
        ));
    } else {
        let heading = paint.text(Style::Heading, "Changes to");
        shown.push_str(&format!("\n{heading} {path}{link}:\n"));
        for change in edit.changes() {
            shown.push_str(&change_line(change, current, &outcome.expected, paint));
        }
    }
    say(terminal, &shown)?;
    loop {
        terminal.input.discard_typed();
        let prompt = format!(
            "{} {} ",
            paint.text(Style::Label, "Write it?"),
            paint.text(Style::Default, "[Y/n]")
        );
        say(terminal, &prompt)?;
        match read_answer(terminal, paint)?
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "" | "y" | "yes" => return Ok(()),
            "n" | "no" => {
                let nothing = paint.text(Style::Warn, "Nothing was written.");
                say(terminal, &format!("{nothing}\n"))?;
                return Err(cancelled());
            }
            _ => {
                let again = paint.text(Style::Warn, "Please answer y or n.");
                say(terminal, &format!("{again}\n"))?;
            }
        }
    }
}

/// What is left to do by hand, one line each. Nothing here is run.
fn after(
    call: &Call,
    path: &Path,
    current: &Config,
    outcome: &Outcome,
    terminal: &mut Terminal,
    paint: Paint,
) -> Result<(), Stop> {
    // The global options in it name paths.
    let banto = printable(call.command_line);
    let command = |rest: &str| paint.text(Style::Command, &format!("{banto}{rest}"));
    let wrote = format!("Wrote {}. Restart banto to use it.", printable_path(path));
    let mut lines = format!("\n{}\n", paint.text(Style::Done, &wrote));
    if outcome.uses_agy && (call.agy_install)() == AgyInstall::NotInstalled {
        let install = command(" agy install");
        lines.push_str(&format!("To set agy up, run `{install}`.\n"));
    }
    // Sync ahead of import: notes imported first may be there twice.
    if outcome.expected.memory.sync_repository != current.memory.sync_repository {
        let sync = command(" memory sync");
        lines.push_str(&format!(
            "To sync memories, run `{sync}` in each project's directory.\n"
        ));
    }
    if outcome.expected.memory.enabled && !current.memory.enabled {
        let import = paint.text(Style::Command, "banto memory import");
        lines.push_str(&format!(
            "To move older memories in, ask a session of the project to read \
             `{import}` and follow it.\n"
        ));
    }
    say(terminal, &lines)
}

#[cfg(test)]
mod tests;
