//! The banto under test, run in a PTY the way banto runs its own panes
//! (`banto_io::pty::PortablePtyHost`), its output read into the same terminal model
//! (`banto_core::screen::Screen`), and driven one key at a time.
//!
//! Every wait is "until this is on screen, or the limit", never a fixed sleep, and a
//! wait that fails says what was on screen. Keys go one at a time, each only once
//! the screen shows banto is where the key is meant for, and the next only once the
//! screen shows what the last one did: banto reads characters, Enter and Tab that
//! arrive within 25 ms of each other as one paste (`paste_accum.rs`).

use std::io::Write;
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

use banto_core::model::PtyExitReason;
use banto_core::screen::Screen;
use banto_io::pty::{Hangup, Killer, PortablePtyHost, PtyHost, Resizer};

use crate::env::Sandbox;

pub const ROWS: u16 = 40;
pub const COLS: u16 = 140;

/// How long the driver gives anything it waits for: a debug build's start, a
/// key's effect, an exit. A limit, not a pace: a wait ends as soon as what it
/// waits for shows.
pub const LIMIT: Duration = Duration::from_secs(30);

/// A Claude Code force-killed while young, twice, turns full-screen rendering off
/// for the whole machine (`examples/ptydrv/README.md`). A Claude banto starts is
/// younger than banto and starts on a key, so the driver ends a banto that is
/// still running only this long after its start and after the last key, and a
/// scenario quits a banto with agents in its panes only this long after they
/// started (`Ui::let_agents_age`).
pub const YOUNG: Duration = Duration::from_secs(10);

/// The start of banto's quit question (`quit_prompt` in the engine).
const QUIT_QUESTION: &str = "Esc again to quit";

/// How long a banto that was hung up has to leave before it is killed.
const HANGUP_GRACE: Duration = Duration::from_secs(5);

/// Where the keys go, as the screen shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// The session list with nothing over it. Its key hints are on the bar, and stay
    /// there under the reading screen, so that screen's title must be absent too.
    List,
    /// The F5 reading screen, by its title.
    Reading,
    /// A pane, by the key hints banto shows while one has the keys.
    Pane,
}

impl Place {
    pub fn shown(self, screen: &str) -> bool {
        let reading = screen.contains(" \u{2014} reading ");
        match self {
            Place::List => !reading && screen.contains("j/k move \u{b7} Enter open"),
            Place::Reading => reading,
            Place::Pane => !reading && screen.contains("Ctrl+B prefix \u{b7} F2 list"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Enter,
    /// Control and a letter: `Ctrl('b')` is banto's prefix.
    Ctrl(char),
    Esc,
    /// Shift and Enter. By default a terminal sends Enter's own byte for it.
    ShiftEnter,
    Backspace,
    AltBackspace,
    /// F1 to F12.
    F(u8),
}

impl Key {
    /// What a terminal sends for the key, as banto reads it from its own console.
    fn bytes(self) -> Vec<u8> {
        match self {
            Key::Char(c) => c.to_string().into_bytes(),
            Key::Enter => b"\r".to_vec(),
            Key::Ctrl(c) => {
                assert!(c.is_ascii_lowercase(), "no Ctrl+{c:?}");
                vec![c as u8 - b'a' + 1]
            }
            // On Windows, Esc, Alt+Backspace and Shift+Enter go in win32-input-mode,
            // the way Windows Terminal sends every key: once banto's ConPTY has seen
            // one such sequence, which Shift+Enter is, it holds a lone ESC, and ESC
            // DEL, until the next write (`close_for_win32_input` in banto-core's
            // `key_encode.rs`).
            Key::Esc if cfg!(windows) => b"\x1b[27;1;27;1;0;1_\x1b[27;1;27;0;0;1_".to_vec(),
            Key::Esc => b"\x1b".to_vec(),
            Key::ShiftEnter if cfg!(windows) => {
                b"\x1b[13;28;13;1;16;1_\x1b[13;28;13;0;16;1_".to_vec()
            }
            // CSI u, which crossterm's Unix parser reads as Shift+Enter whether or
            // not the terminal was asked for that protocol.
            Key::ShiftEnter => b"\x1b[13;2u".to_vec(),
            Key::Backspace => vec![0x7f],
            Key::AltBackspace if cfg!(windows) => b"\x1b[8;14;8;1;2;1_\x1b[8;14;8;0;2;1_".to_vec(),
            Key::AltBackspace => b"\x1b\x7f".to_vec(),
            Key::F(n) => match n {
                1 => b"\x1bOP".to_vec(),
                2 => b"\x1bOQ".to_vec(),
                3 => b"\x1bOR".to_vec(),
                4 => b"\x1bOS".to_vec(),
                5 => b"\x1b[15~".to_vec(),
                6 => b"\x1b[17~".to_vec(),
                7 => b"\x1b[18~".to_vec(),
                8 => b"\x1b[19~".to_vec(),
                9 => b"\x1b[20~".to_vec(),
                10 => b"\x1b[21~".to_vec(),
                11 => b"\x1b[23~".to_vec(),
                12 => b"\x1b[24~".to_vec(),
                _ => panic!("no function key F{n}"),
            },
        }
    }
}

/// Turns Ctrl+C back on for this process and the children it starts after this.
/// Windows hands "ignore Ctrl+C" down from parent to child, through a ConPTY too,
/// and Git Bash as CI runs it (`bash -e step.sh`) hands it down (measured), so a
/// scenario whose program is to be ended by Ctrl+C would depend on how the test run
/// was started. The state is the whole process's, but this only ever clears it, and
/// no scenario relies on it being set, so the tests running beside are not disturbed.
#[cfg(windows)]
pub fn heed_ctrl_c() {
    type Handler = Option<unsafe extern "system" fn(u32) -> i32>;
    unsafe extern "system" {
        fn SetConsoleCtrlHandler(handler: Handler, add: i32) -> i32;
    }
    // SAFETY: with no handler the call passes no pointer, and only clears the state.
    let cleared = unsafe { SetConsoleCtrlHandler(None, 0) };
    assert_ne!(cleared, 0, "{}", std::io::Error::last_os_error());
}

pub struct Ui {
    input: Option<Box<dyn Write + Send>>,
    output: Receiver<Vec<u8>>,
    exited: Receiver<PtyExitReason>,
    /// Holds the PTY's master: dropping it closes the pseudoconsole.
    master: Option<Box<dyn Resizer>>,
    killer: Box<dyn Killer>,
    hangup: Box<dyn Hangup>,
    screen: Screen,
    /// Every byte read from the PTY, for what the screen keeps no trace of.
    received: Vec<u8>,
    started: Instant,
    last_key: Option<Instant>,
    exit: Option<PtyExitReason>,
}

impl Ui {
    /// banto with the sandbox's config, data directory and environment, started in
    /// its work folder.
    pub fn start(sandbox: &Sandbox) -> Ui {
        let mut argv = vec![env!("CARGO_BIN_EXE_banto").to_string()];
        argv.extend(sandbox.banto_args());
        let env = sandbox.child_env();
        Ui::start_with(&argv, &sandbox.work(), &env.set, &env.remove_refs())
    }

    /// [`Ui::start`] for a command: `args` after the flags that name the world.
    pub fn start_command(sandbox: &Sandbox, args: &[&str]) -> Ui {
        let mut argv = vec![env!("CARGO_BIN_EXE_banto").to_string()];
        argv.extend(sandbox.banto_args());
        argv.extend(args.iter().map(|arg| arg.to_string()));
        let env = sandbox.child_env();
        Ui::start_with(&argv, &sandbox.work(), &env.set, &env.remove_refs())
    }

    /// `argv` in a PTY, in `work` and with `set` over the PTY host's environment,
    /// less `remove`. For a program that starts banto, such as the launch scripts
    /// of `worlds.rs`; the scenarios use [`Ui::start`].
    pub fn start_with(
        argv: &[String],
        work: &std::path::Path,
        set: &[(String, String)],
        remove: &[&str],
    ) -> Ui {
        let io = PortablePtyHost
            .open(argv, Some(work), set, remove, ROWS, COLS)
            .unwrap_or_else(|error| panic!("cannot start banto in a PTY: {error:#}"));
        Ui {
            input: Some(io.input),
            output: io.output,
            exited: io.exited,
            master: Some(io.resizer),
            killer: io.killer,
            hangup: io.hangup,
            screen: Screen::new(ROWS, COLS),
            received: Vec::new(),
            started: Instant::now(),
            last_key: None,
            exit: None,
        }
    }

    /// The screen as text, a line per row. Not `vt100`'s `contents()`, which joins a
    /// row it took as wrapped to the next: a full-width row of banto's is one.
    pub fn text(&self) -> String {
        self.screen
            .screen()
            .rows(0, COLS)
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Read what arrives for `span`, whatever it is.
    pub fn pump_for(&mut self, span: Duration) {
        let until = Instant::now() + span;
        while Instant::now() < until {
            self.pump(Duration::from_millis(50));
        }
    }

    /// `line` and Enter as keys, the way a person types into an agent's input box:
    /// a character at a time, a pause before Enter. agy's input takes characters
    /// sent faster than it reads them as a paste, and an Enter right behind a
    /// paste is part of it and starts no turn (measured with agy 1.6.1 by typing
    /// at 40 ms a character and pausing 600 ms before Enter).
    pub fn type_line(&mut self, line: &str) {
        for c in line.chars() {
            self.send(Key::Char(c));
            self.pump_for(Duration::from_millis(40));
        }
        self.pump_for(Duration::from_millis(600));
        self.send(Key::Enter);
    }

    /// The text of every run of reversed cells, which is how
    /// banto draws the title of the pane that has the keys (`pane_title`).
    pub fn reversed_runs(&self) -> Vec<String> {
        let screen = self.screen.screen();
        let (rows, cols) = screen.size();
        let mut runs = Vec::new();
        for row in 0..rows.get() {
            let mut run = String::new();
            for col in 0..cols.get() {
                match screen.cell(row, col) {
                    Some(cell) if cell.inverse() => run.push_str(cell.contents()),
                    _ => {
                        if !run.trim().is_empty() {
                            runs.push(run.trim().to_string());
                        }
                        run.clear();
                    }
                }
            }
            if !run.trim().is_empty() {
                runs.push(run.trim().to_string());
            }
        }
        runs
    }

    /// `key` with no check of where it lands: for a key that goes to a dialog or
    /// to an agent's own screen, which no [`Place`] names.
    pub fn tap(&mut self, key: Key) {
        self.send(key);
    }

    /// Writes `bytes` in one write: a paste, or bytes no [`Key`] stands for.
    pub fn send_bytes(&mut self, bytes: &[u8]) {
        let input = self
            .input
            .as_mut()
            .expect("the input is open until the driver ends banto");
        if let Err(error) = input.write_all(bytes).and_then(|()| input.flush()) {
            self.fail(&format!("cannot send {bytes:?}: {error}"));
        }
        self.last_key = Some(Instant::now());
    }

    /// Read what has arrived, waiting at most `wait` for the first chunk, and note an
    /// exit. A failed wait is reported as `Unknown` and is not an exit.
    fn pump(&mut self, wait: Duration) {
        match self.output.recv_timeout(wait) {
            Ok(chunk) => self.take(&chunk),
            Err(RecvTimeoutError::Timeout) => {}
            // The reader ended, at a Unix child's exit or on a read error. The exit
            // itself comes on `exited`; the sleep keeps this from spinning.
            Err(RecvTimeoutError::Disconnected) => std::thread::sleep(wait),
        }
        while let Ok(chunk) = self.output.try_recv() {
            self.take(&chunk);
        }
        if self.exit.is_none() {
            loop {
                match self.exited.try_recv() {
                    Ok(PtyExitReason::Unknown) => {}
                    Ok(reason) => {
                        self.exit = Some(reason);
                        break;
                    }
                    Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
                }
            }
        }
    }

    fn take(&mut self, chunk: &[u8]) {
        self.received.extend_from_slice(chunk);
        self.screen.process(chunk);
    }

    /// What has been read from the PTY so far, escape sequences and all.
    #[cfg_attr(windows, allow(dead_code))]
    pub fn received(&self) -> &[u8] {
        &self.received
    }

    fn fail(&self, what: &str) -> ! {
        panic!(
            "{what}\nbanto {}\n--- screen ---\n{}\n--- end of screen ---",
            match &self.exit {
                Some(reason) => format!("exited: {reason:?}"),
                None => "is still running".to_string(),
            },
            self.text()
        );
    }

    /// Wait until `done` holds for the screen's text. Fails with the screen at the
    /// limit, or as soon as banto exits.
    pub fn wait_for(&mut self, what: &str, done: impl FnMut(&str) -> bool) {
        self.wait_for_within(LIMIT, what, done);
    }

    /// [`Ui::wait_for`] with a limit of the caller's, for a program that takes
    /// longer than banto to show what is waited for (agy's first screen).
    pub fn wait_for_within(
        &mut self,
        limit: Duration,
        what: &str,
        mut done: impl FnMut(&str) -> bool,
    ) {
        let deadline = Instant::now() + limit;
        loop {
            if done(&self.text()) {
                return;
            }
            if self.exit.is_some() {
                self.fail(&format!("the program exited while waiting for {what}"));
            }
            let now = Instant::now();
            if now >= deadline {
                self.fail(&format!("not on screen after {limit:?}: {what}"));
            }
            self.pump((deadline - now).min(Duration::from_millis(50)));
        }
    }

    /// Wait for a program that ends by itself: until it has exited and `done`
    /// holds for the screen. Its last output can arrive after the exit does, so
    /// an exit seen alone is not yet the end.
    pub fn wait_to_exit(&mut self, what: &str, done: impl Fn(&str) -> bool) -> PtyExitReason {
        let deadline = Instant::now() + LIMIT;
        loop {
            if let Some(reason) = &self.exit
                && done(&self.text())
            {
                return reason.clone();
            }
            let now = Instant::now();
            if now >= deadline {
                self.fail(&format!("not exited with {what} on screen after {LIMIT:?}"));
            }
            self.pump((deadline - now).min(Duration::from_millis(50)));
        }
    }

    fn send(&mut self, key: Key) {
        let input = self
            .input
            .as_mut()
            .expect("the input is open until the driver ends banto");
        if let Err(error) = input.write_all(&key.bytes()).and_then(|()| input.flush()) {
            self.fail(&format!("cannot send {key:?}: {error}"));
        }
        self.last_key = Some(Instant::now());
    }

    /// Send `key` once the screen shows banto at `at`, then wait until `effect`
    /// holds for the screen (`what` names it for a failure).
    pub fn press(&mut self, at: Place, key: Key, what: &str, effect: impl FnMut(&str) -> bool) {
        self.press_when(
            &format!("{at:?}"),
            |screen| at.shown(screen),
            key,
            what,
            effect,
        );
    }

    /// [`Ui::press`] where the keys are somewhere a [`Place`] does not name, such
    /// as banto's modal or an agent's own question in a pane: `key` goes once
    /// `ready` holds for the screen (`at` names it for a failure).
    pub fn press_when(
        &mut self,
        at: &str,
        ready: impl FnMut(&str) -> bool,
        key: Key,
        what: &str,
        effect: impl FnMut(&str) -> bool,
    ) {
        self.wait_for(&format!("{at}, before sending {key:?}"), ready);
        self.send(key);
        self.wait_for(&format!("{what}, after {key:?}"), effect);
    }

    /// Keep reading the screen until [`YOUNG`] has passed since `started`, when
    /// agents banto started in its panes are old enough to be ended.
    pub fn let_agents_age(&mut self, started: Instant) {
        while Instant::now() < started + YOUNG {
            self.pump(Duration::from_millis(100));
        }
    }

    /// Wait until `calm` has held for the screen on every look for `quiet`
    /// running, starting the count again at each look where it does not. For a
    /// state that is read from the screen a moment after what caused it: a turn
    /// of an agent can be over in less time than banto takes to show it began,
    /// so a screen that reads idle straight after the agent's last request says
    /// nothing yet. Fails at the limit with the screen, like [`Ui::wait_for`].
    pub fn wait_calm(&mut self, what: &str, quiet: Duration, calm: impl Fn(&str) -> bool) {
        let deadline = Instant::now() + LIMIT;
        let mut since = Instant::now();
        loop {
            if !calm(&self.text()) {
                since = Instant::now();
            } else if since.elapsed() >= quiet {
                return;
            }
            if self.exit.is_some() {
                self.fail(&format!("banto exited while waiting for {what}"));
            }
            let now = Instant::now();
            if now >= deadline {
                self.fail(&format!("not calm for {quiet:?} within {LIMIT:?}: {what}"));
            }
            self.pump((deadline - now).min(Duration::from_millis(50)));
        }
    }

    /// Send `key` once the screen shows banto at `at`, and wait for banto to exit.
    pub fn press_to_exit(&mut self, at: Place, key: Key) -> PtyExitReason {
        self.press_to_exit_asked(at, key, |_| false).1
    }

    /// [`Ui::press_to_exit`] for a quit banto may ask about first: while a hosted
    /// session is not known to be idle, a quit key puts banto's question on the
    /// status line for a few seconds (`QUIT_CONFIRM_WINDOW`), and only the same
    /// key again inside them quits. Returns the question's line when banto asked,
    /// for the scenario to judge what it named.
    pub fn quit_answering(&mut self, at: Place, key: Key) -> (Option<String>, PtyExitReason) {
        let (asked, exit) = self.quit_answering_seen(at, key);
        (asked.map(|(line, _)| line), exit)
    }

    /// [`Ui::quit_answering`] that also returns the whole screen as it was when
    /// the question was first seen, for a scenario that has to say what else was
    /// on it.
    pub fn quit_answering_seen(
        &mut self,
        at: Place,
        key: Key,
    ) -> (Option<(String, String)>, PtyExitReason) {
        self.press_to_exit_asked(at, key, |line| line.contains(QUIT_QUESTION))
    }

    /// Sends `key` at `at` and waits for banto to exit, sending it once more the
    /// first time a line of the screen is `asked`.
    fn press_to_exit_asked(
        &mut self,
        at: Place,
        key: Key,
        asked: impl Fn(&str) -> bool,
    ) -> (Option<(String, String)>, PtyExitReason) {
        self.wait_for(&format!("{at:?}, before sending {key:?}"), |screen| {
            at.shown(screen)
        });
        self.send(key);
        let mut question = None;
        let deadline = Instant::now() + LIMIT;
        loop {
            if let Some(reason) = &self.exit {
                return (question, reason.clone());
            }
            let screen = self.text();
            if question.is_none()
                && let Some(line) = screen.lines().find(|line| asked(line))
            {
                question = Some((line.trim().to_string(), screen.clone()));
                self.send(key);
            }
            let now = Instant::now();
            if now >= deadline {
                self.fail(&format!("banto did not exit within {LIMIT:?} of {key:?}"));
            }
            self.pump((deadline - now).min(Duration::from_millis(50)));
        }
    }

    /// End a banto that is still running, as banto ends a pane: hang up (Unix needs
    /// it said; on Windows closing the pseudoconsole says it), close, and kill
    /// what is still there after [`HANGUP_GRACE`].
    fn end(&mut self) {
        let not_before = self.last_key.unwrap_or(self.started) + YOUNG;
        while Instant::now() < not_before {
            self.pump(Duration::from_millis(100));
        }
        let _ = self.hangup.hangup();
        self.close_console();
        let deadline = Instant::now() + HANGUP_GRACE;
        while self.exit.is_none() && Instant::now() < deadline {
            self.pump(Duration::from_millis(100));
        }
        match &self.exit {
            Some(reason) => eprintln!("the driver hung banto up; it exited: {reason:?}"),
            None => {
                let killed = self.killer.kill();
                eprintln!(
                    "the driver hung banto up and killed it after {HANGUP_GRACE:?}: {killed:?}"
                );
            }
        }
    }

    /// Drop the input and the master on a thread of their own: on Windows dropping
    /// the master is `ClosePseudoConsole`, which can wait for the child.
    fn close_console(&mut self) {
        if self.input.is_none() && self.master.is_none() {
            return;
        }
        let input = self.input.take();
        let master = self.master.take();
        let _ = std::thread::Builder::new()
            .name("e2e-pty-close".to_string())
            .spawn(move || {
                drop(input);
                drop(master);
            });
    }
}

impl Drop for Ui {
    fn drop(&mut self) {
        if self.exit.is_none() {
            self.end();
        }
        self.close_console();
    }
}
