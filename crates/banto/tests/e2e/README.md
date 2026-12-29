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
it on Linux, macOS and Windows (see "Per OS" below) on a push to main, every morning
and by hand. It is apart from `ci.yml` because it installs the newest Claude Code and
Codex on every run: a change upstream turns that workflow red and leaves the CI of
`main` green. "When a run goes red" below says what to do with a failure.

`real_agents.rs` runs the real `claude` and `codex` against the stand-in model
(`stub/`), `scenarios::forming`, `scenarios::crit_without_planner` and
`scenarios::relay_round_trip` and `scenarios::unread_mail` form a brigade on a real Claude,
`scenarios::codex_first_launch` and `scenarios::codex_relay_round_trip` form
one on a real Codex, and `scenarios::codex_esc` resumes a real Codex in a pane.
They print
`skipped: <agent>: <reason>` when an agent is not installed;
`BANTO_E2E_REQUIRE=claude,codex` turns that into a failure.

`scenarios::agy_forming`, `scenarios::agy_relay_round_trip`,
`scenarios::agy_plan_approval_after_quiet` (a Plan approved after the brigade went quiet is
read by the held agy Director with no input) and `scenarios::agy_planner` (an agy Director's
`open_planner` to the agy Planner's `write_plan`) do the same on a real
agy (`agy.rs`), on macOS and Linux only, and only when `BANTO_E2E_AGY` names an agy
executable; `BANTO_E2E_REQUIRE=agy` turns a missing one into a failure. See "agy" below.

`scenarios::crit` and `scenarios::crit_listener` put a Plan under review in a stand-in `crit`.
The second one asks for the stand-in's daemon part, which outlives `crit plan` as the real
daemon does, so that the operator's Finish after a rejection in the same tab can be sent and
banto's hearing of it judged.

`scenarios::setup` answers `banto setup` at its prompts, with empty files on `PATH` standing
in for the three agents and `crit`: it starts none of them. One run makes a new config file,
checks the whole of it, and starts banto on it to see `n` open on the chosen agent; the other
answers a hand-written file with Enter throughout, which leaves it byte-identical, and then
changes one answer, which changes that line alone. The others hold the reading of a line:
a Backspace after a full-width character (also with `iutf8` off), an answer sent in one write with
a second line, and Ctrl+C, which under Unix leaves the terminal as it was and on Windows ends the
program as the console does. Windows also has Ctrl+Z on an empty line, its end of input; the `iutf8` one is
Unix only.

The `crit` stand-in is compiled with `rustc` when the tests start, so `rustc` has
to be on `PATH` (or named in `RUSTC`).

## Per OS

The scenarios are the same on the three OSes; what differs is the machine. **Nothing is
left out:** every scenario runs on Linux, macOS and Windows, with both Claude Code and
Codex, and `e2e.yml` has no `exclude` and no condition on the OS. Measured on the
`e2e.yml` runners (ubuntu-26.04, macos-26-arm64, windows-latest) with Claude Code 2.1.353
and Codex 0.179.0, on a Windows 11 machine with Codex 0.178.0, and on an Apple-silicon Mac
reached over SSH (below); nothing here was measured on an Intel Mac.

How often they passed where they were run over and over:

- **Windows, this machine, no agent:** the first scenario (`reading`, the F5 screen) 50
  runs in a row, 50 passed, 0.7 to 1.7 s each once built (mean 0.9 s).
- **Windows, this machine, with Codex:** the `codex_first_launch` scenario, 20 runs in a
  row, 20 passed, 17 to 19 s each. It goes through banto's trust modal and the trust
  pane every time.
- **A Mac over SSH, both real agents:** the whole target twice, 40 passed, 0 failed,
  0 skipped each time (`BANTO_E2E_REQUIRE=claude,codex`), 29 to 31 s a run. See "On a
  Mac from this machine".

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
- **Windows: Esc, Alt+Backspace and Shift+Enter.** The driver writes them as
  win32-input-mode records, the form Windows Terminal sends every key in. Once banto's
  ConPTY has read one such record, it holds a bare ESC, and ESC DEL, until the next
  write (measured with console input records on Windows 11, 2026-12-19). Written as
  one byte, Esc reached banto only together with the next key, and that key carried
  Alt.
- **Windows: the end.** The driver hangs banto up at the end of a test; a Codex trust pane
  ended by banto's keys reported exit code 3221225786 (the Windows hang-up code) on the
  local machine; that is not a failure.

## On a Mac from this machine

`tools/macrun/README.md` has the whole of it: sending the working tree to a Mac over
SSH, running a command there, what is written on the Mac (one marked directory), and
how to stop (`macrun.py stop`, `purge`, and ending the Mac's access). For the
scenarios with the real agents it gives the one command that finds `claude` and
`codex`, which a login shell on a Mac does not have on its `PATH`. Run that way, the
scenarios behaved as on the runners: nothing failed because the session was over SSH,
and a before-and-after listing of the Mac user's `~/.codex`, `~/.local`, `~/.cache` and
Claude's temporary directories showed no change from a full run (`~/.cargo`'s cache
record is the one place cargo writes).

## What no scenario looks at

`docs/DISCIPLINE.md` §8, "What it does not see", is the full list. What is left to a
person, because a scenario cannot judge it:

- how the screen looks in a real terminal, and the keys a real terminal sends (the PTY
  host sends bytes);
- the bell;
- Remote Control;
- `crit` itself: the scenarios put a stand-in first on `PATH`, so the browser never
  opens and the operator's `~/.crit` is never written;
- tool calls under Claude's auto mode;
- agy on Windows, and agy signed in. The agy scenarios run on macOS and Linux, against
  the stand-in and with the first-run pages skipped by a seeded file, so they say nothing
  of the terms screen, of an account, or of what a real model does (see "agy").

Before asking anyone to check one of these by hand, say so, and say which scenarios
passed (`AGENTS.md`, Conventions).

## Scenarios shown to fail without their repair

A scenario that has never been red proves little. Each of these was made to fail once by
undoing the thing it guards, by hand and never committed:

- `crit::o_again_reopens_the_review_and_starts_no_second_crit`: with
  `CritReviews::is_waiting_on` (`banto-core/src/crit.rs`) made to answer `false`, the
  stand-in `crit` saw two `plan` starts for one version and the scenario failed on
  "crit was started again for the same version" (2 against 1).
- `crit_listener`: at 2bd81bf, before banto listened to crit's daemon after a rejection, the
  first two scenarios went red on "the operator's second Finish was heard by nobody" (the
  daemon logged `plan_clients=0 listeners=0`; the calls were `plan` then `comments`), and the
  third on "crit stopped" (no `stop` call while banto ran).
- `crit_without_planner::a_plan_with_no_planner_keeps_the_review_o_started`: with
  `plan_gone` pinned to true in `update_planner_observed`, it failed on
  `CritStop by=PlannerObserved brigade=1 plan=1 reason=plan_gone` (the commit that added
  the scenario says so).
- `codex_first_launch`: with the hook's `timeout` written back as `timeout_sec`, a run on
  all three OSes went red with Codex's own error (the run linked under "When a run goes
  red").
- `codex_esc`: with `close_for_win32_input` (`banto-core/src/key_encode.rs`) made to
  return its bytes unchanged, a Windows run with Codex 0.178.0 failed on "not on screen
  after 30s: Codex's command popup closed by Esc, after a Shift+Enter". With only its
  Alt keys left as bytes, it failed on "`ab` taken out of Codex's input by
  Alt+Backspace, before any Shift+Enter": the Esc before it is already a
  win32-input-mode record. On Linux and macOS there is nothing to undo, since banto
  writes no win32-input-mode there.
- The shared-memory scenarios, on Linux with Claude Code 2.1.355 and agy 1.6.2:
  - `shared_memory_brigade::a_claude_director_…`, with the read-only roles'
    `--allowedTools` (`MemoryAccess::allowed_tools`, `banto/src/launch.rs`) naming no
    tool: the Worker's pane stopped at "Auto mode can't check actions in this session".
  - `shared_memory::a_resumed_claude_…`, with the same done to the value for a pane
    that may write: the pane stopped at the same question.
  - `shared_memory::a_config_that_says_nothing_…`, with `[memory] enabled` made to
    default to `true`: "the request names a tool of banto's".
  - `shared_memory_brigade::an_agy_brigade_…`, with the server of an agy outside a
    brigade listing only the memory's tools: 5 tool files were left, not 23.
- `suspend::a_pane_still_takes_typing_after_ctrl_z`: at 6528504, before banto withheld the
  key, on Linux (WSL2, Claude Code 2.1.357) and macOS (2.1.355) it failed on "not on screen
  after 10s: what was typed after Ctrl+Z, in Claude's input box", with what was typed
  echoed under "Claude Code is suspended".
- `search`: at a50ad1e, on Linux (WSL2), all four were red. After one Enter the query was
  gone from the list's title, but the list still held only the hit and no pane had opened.
  F2 and a click on a pane left the search open. Down did not move the selection, so the
  scenario of Esc stopped there, short of the Esc.
- `startup::banto_opens_no_agent_pane_by_itself` has no repair to undo: its cause was a
  mistake in how the world was prepared, and no change fixed it. It stays as a guard.

## Looking at a world by hand

A scenario's starting state (its seeded brigade, config, stand-in `crit`) can be
built without driving anything, then started by hand:

```powershell
$env:E2E_WORLD = "crit"   # or reading, startup, setup, released, diff, same; unset lists them
cargo test -q -p banto --test e2e -- --ignored --exact worlds::leave_a_world --nocapture
```

It prints where the world is, a `pwsh -NoProfile -File …\launch.ps1` line (and a
`sh …/launch.sh` line), and the line that removes it. The launch script clears the
shell's environment down to the scenario's own before it starts banto, so it is safe
to run from inside a banto pane. Arguments given to either script go to banto after the
world's own (`setup`, for the world of that name). Only the PowerShell script has been run by hand;
`worlds::the_launch_script_opens_the_world_and_quits_with_q` starts the `sh` one on
Unix, and has passed on Linux (WSL and the runner), on the macOS runner and on a Mac.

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
   `B` stops at banto's trust modal, which `codex::trust_hook_in_trust_pane`
   answers. A Codex member's tool call names its namespace (`Reply::tool_in`).
5. Drive it with `Ui::start`, `wait_for`, `press`, `press_to_exit` (`driver.rs`);
   `press_when` for keys where no `Place` is shown, such as a modal or an agent's
   own question, and `quit_answering` where banto may ask before it quits (a
   member woken a moment ago).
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
  scenario means to start one, and `agents` leaves agy out unless the scenario lists it.
  agy is listed only on an OS where the world's `HOME` moves its home (macOS, Linux:
  `env::AGY_FOLLOWS_HOME`), and only from an executable inside the world; on Windows no
  variable moves agy's home, so `set_agents` refuses it and the scenarios skip, saying why.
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
  A terminal has no byte of its own for Shift+Enter. `Key::ShiftEnter` sends it in
  win32-input-mode on Windows and as `CSI 13;2u` elsewhere, which crossterm's Unix
  parser reads as Shift+Enter. This shows what banto does with the key. It does not
  show what a given terminal sends for it.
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
  says a daemon is running unless the scenario asked for the daemon part: with a real
  one banto would open the operator's browser and the real `crit` would write to the
  operator's `~/.crit`. A scenario with the daemon part never presses `o` on a version
  crit is already waiting on, since banto would then open the daemon's address.

## When a run goes red

`e2e.yml` is a workflow of its own, so a red run does not touch the CI of main. GitHub
sends a "workflow run failed" email; its link opens the run, which has one job per OS.
Sorting a red is one errand. Its answer is one of three causes, and the count at the
end of this section rests on it:

- **upstream drift**: a new Claude Code or Codex release changed something banto
  depends on. The check did its job; the fix is in banto.
- **scenario fragility**: the scenario judges something that varies, or waits too
  tightly. The fix is in the scenario (or the scenario goes); never a retry.
- **runner**: GitHub's machine or the network, not the scenario and not an agent.

1. **Find where it failed.** In each red job, the failing step is marked. If it is
   "Install Claude Code and Codex" or the build, no scenario ran. If it is "E2E", the
   end of that step's log lists `failures:` with the scenario names. A scenario's name
   gives its product: `real_claude_*`, `forming`, `crit_without_planner` and
   `relay_round_trip` run a real Claude; `real_codex_*`, `codex_first_launch`,
   `codex_relay_round_trip` and `codex_esc` a real Codex; the others (`reading`, `startup`, `crit`, …)
   start no agent and cannot be agent drift.
2. **Read the versions.** The install step ends with `claude --version` and
   `codex --version`, before any compiling. Open the last green run of the workflow
   and compare. Every version unchanged and a red scenario means it is not drift (the
   agent did not change), so it is fragility or the runner. A product whose version
   changed and whose scenarios went red is a drift suspect.
3. **Read the failure.** A failing `wait_for` prints what it waited for, then banto's
   screen between `--- screen ---` and `--- end of screen ---`. A scenario with a real
   agent also prints the stand-in's side: `requests no rule covered:` lists, per
   request, the API, the kind, the size, the tool count and whether it streamed, and
   `proxy hits` lists what went through the refusing proxy. No request body is ever
   printed.
   - **Drift** reads like this: a pane in the dump shows the agent's own error, a
     dialog the scenarios do not answer, or no agent at all; a request kind or a tool
     count appears in `requests no rule covered` that the scenario's rules do not
     name; banto is stuck at a step that an agent step comes before (the pane opened,
     the session id never reached the database). The agent's own words are in the
     dump: a refusal of a configuration key is the case this check exists for. It
     was staged once (2026-12-19, codex-cli 0.179.0): with the hook field of banto's
     `-c` argument written back as `timeout_sec`, `codex_first_launch` and
     `codex_relay_round_trip` went red on all three OSes, each failure carrying
     `stderr: Error: unknown configuration field hooks.SessionStart.hooks.timeout_sec
     for -c/--config.` and nothing else red ([the
     run](https://github.com/kt81/banto/actions/runs/50426959160)). The pane's last
     output is gone from banto's screen on Linux and macOS, so that line is Codex
     started again by itself with the same argument, which the message says.
   - **Fragility** reads like this: the versions are the same as the last green run,
     the screen is a banto that is fine but one step early (the agent still starting,
     the key sent before the screen showed its place), the same scenario is green on
     another OS of the same run, or the failed job passes when run again.
   - **Runner** reads like this: the failure is before banto starts or is not about
     banto: a download from the agents' hosts that timed out or answered with an
     error, "no space left", a job that hit its time limit or was cancelled, a PTY
     that would not open for every scenario of one OS (`cannot start banto in a PTY`),
     or a known incident on GitHub's status page. A download that arrives but is
     wrong (the manifest has no checksum for the platform, the release has no asset of
     the name the workflow looks for, the checksum differs) is not the runner: the
     publisher changed how it ships. Count it as drift of the distribution, and fix
     the install step.
4. **Settle it when the log does not.** Run the scenario on this machine as in
   "Running", first with the agent version of the red run, then with the one of the
   last green run (the install step names the hosts: Claude Code's release directory
   on `downloads.claude.ai`, and Codex's GitHub releases). It fails with the new
   version only: drift. It fails with both, or with neither, run a few times: fragility
   or the runner. Run the failed job again if that is cheaper: it is a measurement,
   not a fix, so a pass is recorded as fragility or the runner (whichever the step
   says) and the scenario is still repaired or removed.
5. **Write one line** for the Director, who keeps the tally: the run's URL, the OS, the
   product, the cause, and one clause for why. One line per red job; a red that hit
   several OSes for the same reason is one line for each OS.

## agy

The agy scenarios are their own job in `e2e.yml`, `e2e-agy`, so the matrix above stays a
check of Claude Code and Codex. What differs:

- **How agy is found.** From `BANTO_E2E_AGY`, a path, and never from `PATH` (`agy.find`).
  The job downloads the day's newest agy from the manifest its own installer reads
  (platform names `linux_amd64`, `linux_arm64`, `darwin_arm64`, `darwin_amd64`; the
  `x64` spellings are 404), checks the SHA-512, and prints `agy --version` first in the
  log. On Linux the tarball is fetched directly; the installer script is not needed. Each world gets a copy
  of the executable (`agy.prepare`): agy writes next to its executable, and that must be
  a place only that scenario sees. Locally, point the variable at an agy you are willing
  to have run in a throwaway home (macOS and Linux only; `Sandbox::set_agents` refuses it
  elsewhere).
- **What is seeded.** `cache/onboarding.json` in the world's `~/.gemini/antigravity-cli`
  skips the first-run pages (measured with agy 1.6.1 on macOS and on a Linux runner), and `settings.json`
  names the Gemini provider and trusts the work folder. The key is a dummy and the base
  URL is the stand-in's; everything else agy reaches for goes to the refusing proxy,
  among them its auto-updater, which must fail.
- **What `banto agy install` does here.** The scenarios run it, and `banto agy check`,
  inside the world before banto starts, as the operator would. That is the one write
  banto makes under `~/.gemini`, and the world's is not the operator's
  (`AGENTS.md`, invariant 1(b)).
- **Approval screens are never answered.** Nothing scripts a tool that makes agy ask
  (the stand-in never calls the shell), and a screen that shows `> 1. Yes` fails the
  scenario with the screen (`agy::refuse_approval`).
- **What green says.** The promises between banto and agy hold: the plugin and the MCP
  registration `install` makes are the ones agy loads, a conversation agy made is listed,
  banto's launch of a Worker reaches a briefed turn, the relay wakes a member out of
  the hook that holds its turn (a Worker's, and a Director's after the brigade has sat
  quiet and the operator's key approves a Plan), and an agy Planner opened by
  `open_planner` writes a draft into the store. It is not a check of a signed-in agy, and agy's terms
  screen is not passed each day: the seeded file skips it (measured with agy 1.6.1 on
  macOS and Linux, so a release that shows it again turns the run red in the one turn that makes the
  conversation, which no longer reaches its reply).
- **The runner's home is compared on Linux.** The job lists the runner's own home
  (`find`, minus the checkout and the toolchains) before and after the scenarios and fails
  if the two differ, since a world that sets only `HOME` relies on agy following it. With
  agy 1.6.1 on a hosted Ubuntu runner the two lists were equal (528 entries each).
- **What else is judged.** `scenarios::agy_list_resume` reads a conversation as open in
  `banto list --json` while an agy holds it and not after `/exit` or `kill -9`, has a
  second resume refused with the first still open, and resumes it in banto's pane once
  agy has gone. `scenarios::agy_install_lifecycle` has `banto agy uninstall` take away
  what `install` made. `scenarios::lab_agy_goinkyo` is a lab, not a daily scenario (its
  name does not start with `agy_`): an agy Goinkyo's first turn tries a write, which its
  settings deny, and answers the Director. It prints the tools agy offered the Goinkyo.
  `scenarios::agy_holders` starts the conversations in banto's own panes (`n`) and judges
  what banto lets the operator do with their rows: a pane renamed before its first line
  is joined to its conversation and forms a Brigade, an unknown Worker model leaves the
  Director's conversation openable, a Brigade refused for an untrusted folder leaves the
  Director's pane running, and a conversation a pane switched to (`/new`, or `/resume`
  of one from another folder) is refused with that pane marked until it is closed. The
  refusal is matched on `is open in agy` and `unidentified`, which its wording keeps.

### When an agy run goes red

The same three causes as above, sorted the same way, with these differences:

1. The failing step "Install agy" is the runner, or the distribution when the manifest has
   no `version`, `url` or `sha512`, or the digest differs (count it as drift of the
   distribution and fix the step). A new `agy --version` and the first-run pages back on
   the screen is drift in what the seed skips.
2. The screen of an agy pane is in the failure (`--- screen ---`), and the stub's whole
   request list follows it (`--- the stub's requests ---`): per request the method, the
   path, the kind, the size, the tools offered, whether the fresh part held a tool
   result, which rule answered and what it answered, and the watched markers it carried.
   No request text is printed: the log is public. What an agy request looks like is
   therefore read from those lines, and from the version.
   - A request no rule answered (`rule=None`) from a member that should have been woken
     is drift in how agy words the turn (the stub reads the part after the model's last
     step, and a hold's nudge arrives as one), or a hold that did not answer.
   - `fresh_tool_result=true` with no later request means agy took the tool call and
     did not send the result back: the stand-in's tool name or arguments no longer fit
     (`stub/reply.rs`, `gemini_call`).
   - A screen with `> 1. Yes` is a scenario that reached for a tool agy asks about.
   - `--- the members' rows ---` follows the screen: per member, banto's own record of
     its hold (`hold_armed`), of whether its turn is open, and of mail it has not read.
     A Director with `hold_armed: false` and `unseen_mail: true` is a hold banto ended
     before the mail came. The brigade going quiet no longer does that (every member
     idle for five seconds, `BRIGADE_QUIET_SETTLE`; `docs/notes/agy-director-hold-2026-12-20.md`),
     so the pane stopped saying it was working, or the turn ended without reaching the
     hold: look at agy's own report of its turn before the scenario.
3. Settle it by running the scenario on a Mac with the agy of the red run and then the
   last green one; agy publishes no way to fetch an older version (only the day's newest),
   so the last green one is the url in that run's log (`Install agy` prints it), when it
   still answers.

### The count after two weeks

Two weeks after the scenarios with a real agent landed on main, the Director counts the
lines by cause. Reds that were never sorted are sorted from their logs first. Drift
reds are not counted against a scenario: they are what the workflow is for. For each
pair of an OS and a product (for example Codex on macOS), count the reds that were
fragility or the runner, the ones the harness caused. A pair with three or more is
reported to the operator with a proposal to take it out of the workflow, the reason
written there where the pair was. The count says nothing about drift: a quiet fortnight
is not a result either.
