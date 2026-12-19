# End-to-end scenarios

The real `banto` binary, started in a PTY in a world of its own, driven one key at a
time and judged by what is on its screen. Run a scenario before asking anyone to
check a change by hand.

## Running

```
cargo test -p banto --test e2e                  # everything
cargo test -p banto --test e2e scenarios::crit  # one module
cargo clippy -p banto --test e2e -- -D warnings # lint (not part of --all-targets)
```

The target has `test = false`, so `cargo test --workspace` neither builds nor runs
it; naming it is what runs it. `ci.yml` lints it. `.github/workflows/e2e.yml` runs
it on Linux, macOS and Windows (see "Per OS" below), apart from `ci.yml` because it
installs the newest Claude Code and Codex on every run: a change upstream turns that
workflow red and leaves the CI of `main` green.

`real_agents.rs` runs the real `claude` and `codex` against the stand-in model
(`stub/`), `scenarios::forming`, `scenarios::crit_without_planner` and
`scenarios::relay_round_trip` form a brigade on a real Claude, and
`scenarios::codex_first_launch` forms one on a real Codex. They print
`skipped: <agent>: <reason>` when an agent is not installed;
`BANTO_E2E_REQUIRE=claude,codex` turns that into a failure.

The `crit` stand-in is compiled with `rustc` when the tests start, so `rustc` has
to be on `PATH` (or named in `RUSTC`).

## Per OS

The scenarios are the same on the three OSes; what differs is the machine. Measured
on the `e2e.yml` runners (ubuntu-26.04, macos-26-arm64, windows-latest) with Claude Code
2.1.353 and Codex 0.179.0, and on a Windows 11 machine with Codex 0.178.0; nothing here
was measured on an Intel Mac.

- **Installing the agents.** Both are fetched as the plain executable from their
  publishers (`e2e.yml`, "Install Claude Code and Codex"), never through npm: on Windows
  the npm package is a `.cmd` wrapper, and the PTY host would then spawn the wrapper.
  Locally, put `claude` and `codex` on `PATH` the same way; `find_executable` takes only
  `claude.exe` and `codex.exe` on Windows. `rustc` has to be on `PATH` everywhere (the
  `crit` stand-in).
- **Windows: the temporary directory.** The runner's `TEMP` is `C:\Users\RUNNER~1\...`,
  an 8.3 short name, and Claude 2.1.353 refuses to read a file under it ("suspicious
  Windows path pattern"). `env::full_temp_dir` names a world by its full path.
- **Windows: Codex's sandbox.** `codex::prepare` writes `[windows] sandbox = "unelevated"`
  into the world's `config.toml`; without it a dialog ("Set up the Codex agent
  sandbox") followed the first turn on one local run. With the key, none appeared on
  the runner or locally. On Linux and macOS the key is not written, and five seconds
  after the Worker's first turn the Director's and the Worker's panes showed no sandbox
  dialog and no update notice (one run per OS, the pane screens dumped for the
  look). On all three OSes the Director's footer says "⚠ 1 warning" and the Worker's
  "⚠ 3 warnings"; what they say was not read.
- **Codex's first launch is the same on all three.** In a `CODEX_HOME` with no trust
  record the first `B` stops at banto's trust modal, the trust pane shows "Hooks need
  review", and Codex draws its input box 65 to 125 ms before it draws that dialog (Windows,
  local, 0.178.0), so a scenario waits for the dialog itself, never for "the dialog or the input".
  In `scenarios::codex_first_launch` it passed on Linux, macOS and Windows runners in each of
  the runs made. The directory trust question ("Trust this folder?") did not appear for the world's
  work folder, which is not a git repository; a Windows run with the work folder
  `git init`-ed showed it, in the trust pane, before the hook review.
- **macOS: the child's environment.** A child process had `__CF_USER_TEXT_ENCODING`
  without being given it; `env_tests.rs` allows that one name on macOS and no other.
  `SHELL` is the same kind of exception on Unix.
- **macOS: slower frames.** One run read banto's reading screen with its first line drawn and
  the lines below it not (the cause is a guess: a frame handed over in pieces); a
  scenario that waited for the first line judged that half; each scenario now waits for every string
  it judges. A new one does the same.
- **Time.** A full run took 24 s on Linux, 33 s on macOS and 42 s on Windows for the tests
  themselves; a macOS runner has waited 15 minutes for a machine and been cancelled
  (re-run it, it is not a result).
- **Windows: the end.** The driver hangs banto up at the end of a test; a Codex trust pane
  ended by banto's keys reported exit code 3221225786 (the Windows hang-up code) on the
  local machine; that is not a failure.

## Looking at a world by hand

A scenario's starting state (its seeded brigade, config, stand-in `crit`) can be
built without driving anything, then started by hand:

```powershell
$env:E2E_WORLD = "crit"   # or reading, startup, released, diff, same; unset lists them
cargo test -q -p banto --test e2e -- --ignored --exact worlds::leave_a_world --nocapture
```

It prints where the world is, a `pwsh -NoProfile -File …\launch.ps1` line (and a
`sh …/launch.sh` line), and the line that removes it. The launch script clears the
shell's environment down to the scenario's own before it starts banto, so it is safe
to run from inside a banto pane. Only the PowerShell script has been run by hand;
`worlds::the_launch_script_opens_the_world_and_quits_with_q` starts the `sh` one on
Unix, and has passed on Linux (WSL) but not yet run on macOS.

A world left by hand is the operator's to look at and to remove; nothing removes it.
The stand-in's `plan` client ends by itself after two minutes.

## Adding a scenario

1. Put it in `scenarios/<topic>.rs` and list the module in `scenarios/mod.rs`.
2. Build its world in a `pub fn world() -> Sandbox` next to the test and use it from
   the test, so that `worlds.rs` can leave the same world; add a row to `WORLDS`. A
   world that needs the stub running (a real agent) has none: the stub ends with
   the test.
3. World: `Sandbox::new()`, then `seed::claude_session` for the sessions, `seed::store`
   and `seed::brigade` / `plan_draft` / `progress` for rows, `plans::*` for later Plan
   versions, `sandbox.configure(..)` for config. `CritStandIn::install` for `crit`.
   The config lists Claude alone; `sandbox.set_agents(..)` lists others or names a
   real executable.
4. With a real Claude: `claude::prepare` points it at the stub,
   `claude::session_from_one_turn` makes a session from a prompt on its command
   line, and `Brigade::form` presses `B` on it and waits for the brigade in the
   database (`brigade.rs`, which also calls a member's MCP tools). A stub `Rule`
   answers a member's request with text or a tool call (`Reply::tool`); the member
   is told apart by its briefing (`When::anywhere_contains`). A real Codex has
   the same pair in `codex.rs`; its home starts with no hook trust, so its first
   `B` stops at banto's trust modal (`scenarios::codex_first_launch`).
5. Drive it with `Ui::start`, `wait_for`, `press`, `press_to_exit` (`driver.rs`);
   `press_when` for keys where no `Place` is shown, such as a modal or an agent's
   own question.
6. Read what banto wrote with `panes::lines_of` (`panes.log`), the store, or the
   stand-in's `calls()`.

## Rules

- **The environment is a list, not an inheritance** (`env.rs`). The pane these tests
  are run from carries a real banto's database and a Claude session's identity;
  none of it may reach the banto under test. Config, data, `CLAUDE_CONFIG_DIR`,
  `CODEX_HOME` and `HOME` are in the world's temporary directory and reach banto
  through its public flags and variables.
- **Never write outside the world.** `Sandbox::new` refuses a directory inside an
  agent's home, banto's default data directory, `~/.crit` or this repository.
  `[agent_binaries]` names all three products at paths that do not exist unless a
  scenario means to start one, and `agents` leaves agy out.
- **Synthetic data only.** Nothing from a real session, and no screen dump or stub
  log goes into the repository. The stub's requests are reported by kind, size and
  banto's markers, never by body: they carry the agent's own instructions and CI
  logs are public.
- **Wait for a screen, never for a time.** `wait_for` ends as soon as the condition
  holds and fails with the screen attached. A fixed sleep is for an absence only, and
  says so where it is used.
- **One key at a time**, the next only once the screen shows what the last did:
  characters, Enter and Tab that arrive within 25 ms are read as one paste. Check where
  focus is before sending: right after a brigade is formed it is on the pane.
  Keys whose bytes are ambiguous (Shift+Enter) are not sent.
- **Judge by what banto depends on**: a pane opened (`panes.log`), a session id in the
  database, a state that changed, a call the stand-in recorded. Do not depend on an
  agent's own wording, except what is needed to answer its dialog. No whole-screen
  snapshots.
- **Do not test the clock.** A time that has to pass (a cooldown, a five-second
  notice) belongs to the core's tests. Waiting, with a limit, for something a tick
  does is fine.
- **End with `q`.** Never force-kill a Claude younger than ten seconds: twice
  switches full-screen rendering off for the whole machine (`YOUNG` in `driver.rs`).
  `q` ends the agents in banto's panes, so a scenario that started them waits with
  `Ui::let_agents_age` first.
- **A missing agent is a skip with a reason, or a failure when it is required.** Never
  a silent pass.
- **No retry to green.** A flaky scenario is fixed or removed.
- **A bug the scenario finds is reported, not fixed in the scenario.** Leave the
  scenario checking up to the bug, say why in a comment, and put the regression test
  in the core where it can live.
- **A review that touches a browser uses the stand-in `crit`**, whose `status` never
  says a daemon is running: with a real one banto would open the operator's browser
  and the real `crit` would write to the operator's `~/.crit`.
