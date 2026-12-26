# banto — Architecture Discipline (TEA / sans-IO)

Status: **adopted 2026-07-24**. Supersedes the conversational draft this grew
from. The migration described in §10 is complete; new work lands inside the
discipline, not around it.

## 0. Purpose

Not beauty — **decisions made in advance**:

- New code has exactly one place to go (an AI collaborator never has to
  invent structure).
- Some violations are detected mechanically — the compiler catches a
  forbidden *dependency* (see §2). The rest — a forbidden *std* API like
  file, clock, process, or network access — cannot be caught that way and
  rely on review; §2 says which is which, and records a real one that got
  through.
- **No exceptions.** "Usually X, but it depends" is worse than no rule: it
  reintroduces the reasoning cost the rule existed to remove. The two scoped
  relaxations in §6 are *part of the rule*, stated once, not judgment calls.

## 1. The discipline, in one sentence

> **Every contact with the outside world has a name as an `Event`.
> The core is a pure function from `Event`s to `State` and `Cmd`s.**

Everything below is this sentence unpacked, plus how it is enforced.

## 2. Crate layout

Enforcement is split, and the two halves are not equally strong.

Cargo's dependency graph makes it fail to build for `banto-core`/`banto-tui`
to name a *crate* they don't depend on — `crossterm`, `rusqlite`,
`portable-pty`, `notify`, `sysinfo` are all absent from those two crates'
`Cargo.toml`, so using any of them is a compile error, not a review finding.
This is real, mechanical enforcement.

It does **not** cover §3's std-level prohibitions. `std::fs`, `std::time`,
`std::process`, and `std::net` ship with every Rust crate regardless of its
`Cargo.toml` — there is no dependency to remove, so there is nothing for the
compiler to reject. "No file reads or writes," "no clock access," "no
process spawning," and "no network" are maintained by review alone.

**This is not hypothetical.** R37 (2026-07-26) found `Path::is_dir()` sitting
in `banto-core/src/engine.rs`'s new-session confirm path — it compiled
cleanly and shipped through several prior cleanup rounds before anyone read
past it. It was fixed by moving the check to a `Cmd`/`Event` round trip
(§4); the point stands regardless: a std-level prohibition can be violated
and built successfully for as long as nobody happens to read that exact
line.

| crate | responsibility | crate-level dependency it must never carry |
|---|---|---|
| `banto-core` | `Event` → `State` transitions, `Cmd` production | `crossterm`, `rusqlite`, `portable-pty`, `notify`, `sysinfo` |
| `banto-tui` | rendering from `&State` | same (no queries during drawing) |
| `banto-io` | PTY/process spawning, jsonl reads, sqlite, clock, input events, fs watch, MCP stdio | `banto-core` internals (only `Event`/`Cmd`) |
| `banto-app` | wiring: `banto-io` ↔ `banto-core` ↔ `banto-tui` | — |

**Status: DONE (Phase 3, 2026-07-25).** The split is physical. `banto-core`
kept its name and purified in place (model, input, config types, age
bucketing, search, `App`, the emporium engine + `Screen`, key/paste
encoders — deps: serde, vt100, nucleo, ratatui-core, unicode-width);
`banto-io` and `banto-tui` are real crates; the bin package `banto` carries
the app role (the table's "banto-app" is that role, not a rename). Two
notes from the migration worth keeping:

- The umbrella `ratatui` crate enables its `crossterm` feature by default —
  core uses `ratatui-core` (the backend-free layout/buffer subset) and
  banto-tui turns the feature off. The `cargo tree` acceptance check is what
  caught this; keep running it.
- Until 2026-11-13 the chōba's loop (`tui.rs`) stayed an un-migrated
  app-layer monolith by design (only the shared `render_modal` was
  extracted): it searched sessions and handed them to an in-place child or an
  external terminal, while the emporium hosted sessions in embedded PTYs. The
  chōba was retired as a mode that day (`docs/REQUIREMENTS.md`, "Architecture
  decision (2026-11-13)"), and with it the monolith: the one UI's event loop is
  the `update` engine this section describes, and no second loop is left to
  migrate.

The `vt100::Parser` is itself a sans-IO state machine (bytes in, screen
state out); it lives in core as `State` (`banto_core::screen`), fed by
output-chunk `Event`s.

## 3. Prohibitions (core and tui)

None of the following is compiler-checked (see §2) — each relies on review.

- No process spawning.
- No file reads or writes.
- **No clock access** (`Instant::now()` / `SystemTime::now()` are forbidden;
  time arrives as an argument).
- No randomness (seeds arrive from outside).
- No network.
- No "updating state while we're here": every state change is an
  `Event → State` transition.
- No queries during drawing: `view` sees a `&State` snapshot only.
- Session history (jsonl) is read-only — banto never writes upstream history
  through any path. (This restates repo invariant 1; the discipline does not
  weaken it.)

**The hardest violation to spot: disguised inputs.** Something that looks
like an input but is actually derived from internal state — e.g. estimating
a session's last-update time from "when I last read it" instead of the
jsonl mtime. When enumerating `Event`s, hunt for these specifically.

**Reading the painted screen is allowed in one narrow form.** A hosted pane's
screen may be read for a fact the agent publishes nowhere else, only when a
decision needs it. An unrecognised shape must fall back to the previous rule.
It must never estimate or track state. No relay or interrupt decision currently
reads the painted screen.

Reading a program's own state report out of its output stream is not a read of
the painted screen: it is the child's explicit announcement (OSC 7501, for a
hosted Codex or agy pane), arriving in an event that already exists (`PtyOutput`),
recorded and replayed like the rest, and it closes to the previous rule whenever
it is unsure (no report, or `clear`, and the earlier signal decides). It is not an
instance of the paragraph above, so a shortcut must not cite it for one. A pane's `done` or `error` is also latched
(`codex_turn_ran`) to say that a turn ran, which the notice for a first prompt
that was never identified reads. `working` is never latched or used that way:
Codex reports it while it starts as well. agy speaks the same report
(`app=antigravity`) and is held to the same rule.

## 4. The core signature

```rust
fn update(&mut self, ev: Event, now: Instant) -> Vec<Cmd>
```

- Even `now` is an argument; the core owns no clock.
- A `Cmd` is **plain data** — an instruction written down, not executed.
- Only `banto-app`/`banto-io` execute. Effect policy is this one sentence;
  there is no second mechanism.

Because *all* writes to a hosted session's stdin (key forwarding, mouse
reports and paste) become `Cmd`-shaped
data executed in one place (`Cmd::WritePty`), the single-writer invariant stops
being a convention and becomes structure. The Director's interrupt is not among
them: it writes nothing to a pane, and the refusal of a Worker's tool calls
that replaced the Esc is answered by that Worker's own `_mcp` process from a
hook, outside the core and outside the UI process's writers. Relay wakes use
the Claude hook or the Codex queue rather than pane input. Type-level
enforcement (guard types with private constructors) remains the tool of
choice only for what `Cmd`s cannot express.

## 5. What this buys

1. Tests need no processes, no network, no terminal: `update` is arguments
   in, values out.
2. Time is forgeable — a 60-second cooldown is tested by passing a number,
   not by sleeping. (The relay engine's `should_nudge`/`tick_relay_decision`
   already work this way; every dogfood fix has been pushing the code toward
   this shape under bug pressure. The discipline is those fixes, generalized.)
3. Concurrency becomes deterministic: Director/Worker races replay as an
   *ordering of events*, which a test can choose. Mock injection cannot do
   this — with mocks, call order is decided by the code under test; with
   `Cmd`s, order is an input.
4. The hard parts shrink: async, lifetimes, and `Send` bounds are confined
   to `banto-io`; the core is enums and `match`.
5. The effect history *is* the return value — comparable and snapshotable
   wholesale, not scattered across mock recorders.

## 6. Scoped relaxations (part of the rule, not exceptions to it)

1. **The store executes synchronously.** sqlite is I/O and lives in
   `banto-io`, but `banto-app` may execute a store `Cmd` synchronously and
   feed the resulting `Event` back in the same iteration. The discipline
   governs *what* is an effect, not *when* the executor runs it.
   (Store swappability is served by the existing `Store` type boundary;
   `Cmd`-ization buys replay and ordering, not swapping.)
2. **Diagnostics may bypass.** Existing diagnostic channels
   (`BANTO_INPUT_LOG`-style logs, `BANTO_BELL_LOG`, and the pane lifecycle log
   `panes.log`; `docs/REQUIREMENTS.md`, "The emporium: hosted panes", says what
   each records) are `banto-io` concerns and do not need `Cmd` round-trips.
   The pane log is written by the dispatch loop beside `update`, from values the
   loop already holds. What a line says is decided in `banto_core::pane_log`,
   whose matches have no wildcard arm: a new Event or Cmd variant does not
   compile until someone has placed it in the written or the unwritten bucket.
   Writing a line never feeds anything back into `update`.
   The wake record `wake.log` differs: the `_wake` processes write it as well as
   the UI, whose own lines `update` returns as `Cmd::NoteWake`
   (`docs/requirements/auto-relay.md`, "Waking a Claude member").
3. **A slow process may run off the loop's thread.** `codex queue` takes about
   0.2 s and is bounded at five, and the loop that runs it also draws the screen,
   so it runs on one worker thread (`banto`'s `embedded::queue_worker`). The
   thread never touches state: it turns a request into an `Event` and hands it
   back through a channel, and the loop applies it in a later iteration like any
   other event. The core owns what the request means: the mark that one is out,
   and the give-up when its answer never comes, so a replay that lacks the answer
   still ends. (`Cmd::HangUpPty` is the earlier case of the shell doing a slow
   thing away from the loop.) The catalog read stays on the loop's thread.

## 7. Multi-process reality

banto is not one program: the UI, each `banto _mcp` server, each
`banto _hook` run, and each `banto list --json`, `banto archive` and
`banto unarchive` call are separate processes sharing one sqlite file.
The discipline applies **per process** — each gets its own (possibly tiny)
core; `mcp::handle_line` is already nearly one. Between processes, the
**store is the boundary**: cross-process ordering is governed by sqlite
transactions and the busy timeout, not by `Event` ordering. Replay
determinism (§5.3) is an in-process guarantee; cross-process races are
tested by choosing the order in which store `Event`s are fed to each core.

The three scripting commands are short-lived processes of the `_mcp` and `_hook`
kind: they open the store through `Store::open_current` (never creating or
migrating it) and take no instance lock, so they run beside a UI. What they
decide is pure and sits in `banto_core::listing` and `banto_core::archiving`
(a row's wire shape, which ids are unlisted, the outcome line); their one write
is a single sqlite transaction. A write they make is not an `Event` the UI
sees: it is seen at the UI's next reload, which reads the store.

## 8. Fixtures and replay (the oracle)

banto has no spec for upstream behavior; recorded inputs and a daily run of
the real agents are the oracle. Three checks, with different jobs:

1. **Raw-boundary fixtures** — synthetic jsonl files, scripted PTY byte
   captures, hand-written key sequences. These exercise the *parsers*. A
   fixture pins the format as it was understood on the day it was written; a
   file that never changes cannot notice that upstream did. (This is today's
   provider-test practice, continued.)
2. **Event-stream fixtures** — sequences of `Event`s (with timestamps) fed
   to `update`, asserting the resulting `State`/`Cmd` history. These
   exercise the *core*, including ordering-sensitive brigade scenarios.
3. **The end-to-end scenarios against the real agents**
   (`crates/banto/tests/e2e/`, run by `.github/workflows/e2e.yml`) — the only
   check that notices upstream change by itself. Each run downloads the
   newest non-pre-release Claude Code (its `latest` channel) and Codex and
   drives banto's own binary against them in a PTY, on the OSes the workflow
   lists (Linux, macOS and Windows, none left out; an OS that could not run it
   would be left out there, with the reason). It
   runs on a push to main, every morning, and by hand, and it is a workflow of
   its own so that an agent release can turn it red while the CI of main
   stays green. What a red run means and how to sort it:
   `crates/banto/tests/e2e/README.md`, "When a run goes red".

   agy is run by a job of its own in the same workflow (`e2e-agy`, on macOS and
   Linux): the day's newest agy, fetched from its installer's manifest and
   checked against the manifest's digest, started from a copy inside the world
   and never from `PATH`, against a stand-in for Google's Gemini API. agy has no
   variable that moves its home, so it runs only on OSes where the world's `HOME`
   does (macOS and Linux), and the harness refuses to list it anywhere else. Its
   scenarios (the `agy_` ones: `agy_forming`, `agy_relay_round_trip`,
   `agy_list_resume`, `agy_install_lifecycle` and the Planner's) check the promises
   between banto and agy: what `banto agy install` registers, the hooks that hold a
   member's turn, the relay waking a member out of the hold, the list showing an agy
   conversation as open and refusing its resume. A green run does
   not say that a signed-in agy works, and agy's terms screen is not passed
   each day: the world seeds the file that skips it (measured with agy 1.6.1
   on macOS and Linux; Windows not). A red one is sorted by
   `crates/banto/tests/e2e/README.md`, "When an agy run goes red".

   Only the model's API is replaced, by a stand-in on 127.0.0.1 (Claude's
   Messages API, Codex's Responses API), with no login and no secrets. What
   it sees is what banto depends on, as far as the scenarios reach: an agent
   that starts with the arguments, hook entries and MCP configuration banto
   hands it (Codex 0.175.0 refused a hook key banto passed and the Worker
   died at start; no fixture could have shown that), Codex's first-launch
   trust dialog, a session id reaching the database, the state changing, the
   hook recording a briefing, and a message crossing between members.

   What it does not see:
   - **The model.** What a real model says, how it calls tools, and an API
     change the agents absorb are invisible. A request the scenarios did not
     script gets a minimal text answer and is reported, not failed, so an
     agent that adds a side request does not turn the run red by itself.
   - **Anything behind a login:** accounts, plans, features that depend on
     them.
   - **agy on Windows.** The agy scenarios run on macOS and Linux only; a change
     in agy's files, hook or MCP behavior that shows only on Windows shows only
     to someone who runs it there.
   - **Long or varied sessions.** A scenario takes a few scripted turns, so
     what appears only after compaction, in a long history, with many tools,
     or on resuming an old session is not exercised.
   - **What a person sees or hears:** the look of the screen in a real
     terminal, the bell, Remote Control, `crit` itself (a stand-in
     executable takes its place, so the browser never opens), the keys a
     real terminal sends (the PTY host sends bytes), and the tool calls of
     Claude's auto mode.
   - **The operator's own versions and machines.** It runs the newest
     release on the runners' OS images; an older install or another OS
     build is not the one tested. A release published after the morning run
     is seen the next morning at the earliest.

Fixtures of the first two kinds are **authored for test, or captured from
purpose-made scripted throwaway sessions — never taken from working
sessions.** Repo invariant 2 ("never bring real session data into the
repository") stands unmodified, and the scenarios keep it: synthetic data
only, and no screen dump or stand-in log is checked in.
Fixture files carry a format-version marker so a replay format change is an
explicit migration, not silent breakage.

## 9. Costs, honestly

- `Event`/`Cmd` round-trips add boilerplate; one-line actions become three
  sites.
- Getting the `Event`/`Cmd` granularity wrong means redoing it; the Phase 0
  inventory exists to de-risk exactly this.
- "Just make it work" gets slower. That is the price of making "why did the
  relay double-fire at 2 a.m." a replayable test instead of an archaeology
  dig.

## 10. Adoption plan

Each phase lands green (`cargo fmt` / `clippy -D warnings` / full test
suite) before the next begins.

- **Phase 0 — inventory.** Enumerate every point where banto touches the
  outside world (Appendix A is the working list; verify against code). The
  finished list *defines* `Event`: "there is no I/O beyond this list."
  **Status: DONE (2026-07-24, `38146fd` "docs: mark the I/O inventory as
  verified").**
- **Phase 1 — purity fixes in place.** Remove in-core clock reads (e.g.
  the app's old status setter called `Instant::now()` internally), thread
  time as arguments. No structural moves.
  **Status: DONE (2026-07-24, `8fd108b` "refactor(core): inject the clock
  into set_status and the summary view").**
- **Phase 2 — the emporium event loop becomes `update`.** Unify
  key/mouse/paste/relay/discovery handling into `Event` dispatch. One
  design decision was owed here (flagged by the Phase 0 sweep): the chōba
  loop's `Context` (retired 2026-11-13) mixed read-only dependencies (store,
  thresholds, claude_home) with `RefCell`-wrapped mutable state (`last_genuine_esc`, `input_log`,
  `pending_inplace`) behind an `&Context` that reads as configuration —
  that state must either join the real `State` or be explicitly assigned
  to the io layer, not survive the migration disguised as config. This
  phase deliberately carries the two features that motivated it:
  - **session termination** — `Event::PtyExited` (today a dead child's
    channel disconnect is silently swallowed by `pump()` and the pane just
    freezes) and `Cmd::HangUpPty` / `Cmd::KillPty` for deliberately stopping a solo session or
    a whole brigade. `Stage` moves from raw indices to session keys; the
    append-only sessions invariant retires with it;
  - **the keymap layer** — `Event::Key` resolves through a configurable
    keymap into semantic `Action`s (default pane-switch: a tmux-style
    `Ctrl+B` prefix, double-tap to send a literal `Ctrl+B` through), which
    also retires the F-key dependency.
  **Status: DONE (2026-07-24, `10b91e9` "refactor(emporium): the event loop
  becomes a pure update() engine" (2a) + `62b2575` "feat(emporium): tmux-style
  prefix key, active kill, disband ends its workers" (2b)).**
- **Phase 3 — physical crate split** per §2; the compiler becomes the
  enforcer for the crate-level prohibitions §2's table lists (not the
  std-level ones in §3 — see §2's R37 note). **Status: DONE (2026-07-24,
  `1d873ba` "refactor(core): evacuate domain and input types ahead of the
  crate split" (3a) + `40a05ed` "refactor: the physical crate split — the
  compiler now enforces the discipline" (3b); §2's marker dates this
  2026-07-25, the day it was recorded there rather than the day it
  landed).**
- **Phase 4 — record/replay infrastructure** per §8. **Status: DONE
  (2026-07-25, `450bd9e` "feat(replay): record and replay event streams
  (Phase 4 — the roadmap closes)").**

**The migration this section plans is complete: all five phases landed
2026-07-24 through 2026-07-25** (2 and 3 in two commits each), closing the
adoption plan this section opened with.

## Appendix A — I/O inventory (verified against code in Phase 0)

Status: verified 2026-07-24 by an exhaustive sweep of both crates; entries
for the external openers, in-place resume and `_wrap` were removed on
2026-11-13 when those paths were retired (`docs/REQUIREMENTS.md`,
"Architecture decision (2026-11-13)") — that edit was made by reading the
removal, not by repeating the sweep. This list defines `Event`: there is no I/O
beyond it. The sweep found no
randomness (the shared memory, below, has since added some), no network (`banto
memory sync`, below, has since added it), and
**no disguised inputs** — notably, session
mtimes always come from real `fs::metadata().modified()`, never from
"when banto last read it" (§3's own cautionary example, already done
right).

Process spawning: `PortablePtyHost` (ConPTY), worker auto-spawn, and `codex debug
models --bundled` (`banto_io::codex_catalog`, behind the `CodexCatalogSource` trait;
added to the list on 2026-11-14 by reading the code, not by repeating the sweep).
*When:* only when a Codex Worker is being created with a non-empty model, so that a
family word such as `terra` can become a slug (`banto_core::codex_model`) — never
for a resume, which passes no model — and once for all the Workers waiting on it,
each of which is carried out only if it is still wanted when the answer arrives (the
brigade exists and is not being disbanded or closed, the member is on its roster and
is not open or being opened under any key; otherwise it is dropped with its
bookkeeping, and a successful disband or a confirmed close drops its held creations
at once). No creation is issued
for a member that is already open or being opened: a pane under any key, or an open
in flight (a creation or a resume, issued or held). *By whom:* the core emits
`Cmd::ReadCodexCatalog { round }` (each read a round, which the answer echoes and
which alone releases the creations waiting for it; an answer for a round with
nothing waiting changes nothing); the shell's executor runs the command through the
same binary a launch would use (`[agent_binaries]`, else `codex` on the path) and
answers with `Event::CodexCatalogRead { round, result }`, the output or the reason
there is none; the choice is made in the core from that text, so a replay re-decides
from the same event. *Bounds:* standard input closed, standard error dropped,
`CATALOG_TIMEOUT` (5 s) and 8 MiB of output, the child killed at the timeout; no
answer at all within 15 s (`CODEX_CATALOG_GIVE_UP`, counted by ticks, so a replay
that omitted the answer still finishes) is treated as an unreadable catalog; nothing
is cached. *Where:* on the event loop's thread, like a PTY spawn, so a hung binary
stands the screen still for up to the timeout and no longer. It takes about 0.1 s
and needs no network or auth; Codex itself creates and removes a temporary directory
under its own home on every start, as it does for every launch banto makes.

PTY exit waiting: `PortablePtyHost` waits on a dedicated thread. After a failed
wait it tries to send a nonterminal `Unknown` notification and retries after
250 ms, with at most one notification queued. After a subsequent wait error, a
dropped receiver stops further retries. Only a returned code or signal becomes
a live `PtyExited` event. After output loss the handle and
resume guard remain until that confirmation, including through persistent wait
errors. A historical recorded `PtyExited` event with `Unknown` still follows
the existing exit fold on replay. This entry was added by reading the current
code, not by repeating the inventory sweep.
File reads: session jsonl (head + tail chunks), `sessions/<pid>.json`,
`config.toml`, dependency-free re-reads on live reload. `banto list --json`, `archive`
and `unarchive` read the same session files once each and the whole store in one
read transaction (added on 2026-12-02 by reading the code, not by repeating the
sweep). Codex's reads (its
`threads` sqlite lookup, read-only through `banto_io::sqlite_ro` (whose `mode=ro`
open writes the `-shm`, the named exception in invariant 1; measured by content
hash on 2026-12-10, which the earlier comparisons by name, size and mtime could not
see), and a tail of the rollout `.jsonl` for the
last turn marker) postdate this sweep and were added to the list on 2026-11-13
by reading the code, not by repeating it: once a tick the relay reads them for
every Codex brigade member, and the "is it idle?" sample for the quit question
and the brigade bell (`Event::QuiescenceSampled`) now reads them for every other
hosted Codex pane too — one sqlite lookup and one rollout tail per such pane per
tick. A hosted Claude pane adds no read of its own: the live-file scan and the
liveness pass are shared with the relay.
Codex discovery also reads the full `session_index.jsonl` name index on each
reload; individual lines are bounded, but total scan time and retained names
grow with the index ("Codex data sources" in `docs/REQUIREMENTS.md`).
For a fresh solo Codex pane, discovery also snapshots the read-only log
database's high-water mark before spawn and scans later rows once per tick,
in batches of at most 2,048, while checking PID start time and candidate
threads in the read-only threads database. It retains at most 1,024 associated
thread ids; an ambiguous or unavailable source leaves identity unresolved. It
refuses databases with a WAL but no shared-memory sidecar, and rejects a
replaced log file, rather than creating sidecars or trusting a changed source.
These bounds apply to log rows and retained associations, not necessarily the
number or cost of candidate-session queries.
agy (Windows, macOS and Linux; added on 2026-12-09 by reading the code, not by repeating the
sweep, and Linux on 2026-12-20; measurements in "agy data sources", `docs/REQUIREMENTS.md`) reads two things
under `~/.gemini/antigravity-cli`. *The conversation index*
(`conversation_summaries.db`) is opened through `banto_io::sqlite_ro::open_read_only`,
exactly as Codex's databases are: `mode=ro` when a `-wal` exists, `immutable=1` when
it does not. The `mode=ro` open writes into the `-shm` (its contents, which SQLite
rewrites as the readers' shared index; and a fresh file when only the `-wal` was
left), and that is the named exception below, the same one as Codex's. Until
2026-12-10 agy's reader refused a `-wal` with no `-shm` rather than make one; the
macOS measurements showed that the residue agy leaves has both sidecars and that
reading it writes the `-shm` anyway, so the refusal protected nothing and was
removed, on every platform. With no `-wal` the index is read `immutable=1`, which
writes nothing (the whole directory was identical afterwards, `-shm` included). The
watch ignores `-shm`, so the reader's own write raises no reload. *Presence*
(`presence/<conversation id>.lock`) is opened with full sharing (read, write, delete)
and one byte is read on Windows, and opened read-only and asked `F_GETLK` on macOS; a
held lock makes the first fail and the second report a conflict, which is the answer
"open". On Linux the file is not opened: `/proc/locks` is read, once for all the rows the
list shows, several times over and the results joined (a list read in more than one
`read(2)` can pass over a held lock while others are released), its `FLOCK` rows with the file's inode are the candidates, and `stat` of the
holder's `/proc/<pid>/fd/*` against the file's confirms the holder (`F_GETLK` and
`F_OFD_GETLK` cannot see agy's `flock(2)`, and a `flock` probe would take the lock for
an instant; a device number that `/proc/locks` and `stat` disagree on, as on btrfs, is
why the row is chosen by inode and not by device). A holder that is not shown, or
whose descriptors cannot be read, ends in the named limit of `AGENTS.md`, invariant 4(b).
No lock is taken: a lock held by a reader at agy's launch changes what agy
does on Windows (it skips its own), so taking one is not an option. Presence writes
nothing to `~/.gemini`.
An agy Worker adds two more reads under `~/.gemini`, both read-only (added on
2026-12-15 by reading the code, not by repeating the sweep; the design is "Waking an
agy Worker" in `docs/requirements/auto-relay.md`):
- *The trust list*, `antigravity-cli/settings.json` (`banto_io::agy_trust`): read
  whole, once, only before a new agy Worker is created (the UI's
  `Cmd::ReadAgyWorkspaceTrust`, and `add_workers` in `_mcp`), and only its
  `trustedWorkspaces` key is looked at; the comparison is the pure
  `banto_core::agy_trust::trusted_workspace`, under the rule of the operating system
  (`TrustRule`; `agy_trust_rule_here` in the shell). A file that cannot be read, is not JSON,
  or whose key is missing or not an array of strings is "unknown", and unknown starts
  the Worker. banto never writes the key, and `--settings` does not carry trust.
- *The conversation's own files*, read by `banto _agy_hook` (`banto_io::agy_idle`)
  at a Worker's `PostInvocation`, at the two paths agy puts on the hook's stdin and
  at no path banto composes from `~/.gemini`: the file `transcriptPath` names, read
  whole, and under `artifactDirectoryPath` the directory
  `.system_generated/messages/` (the `<id>.json` files, `undelivered/` listed and
  `read.json`) and `.system_generated/subagents/` (the `*.json` files). While the hook
  is held, the messages part alone is read again every 250 ms, never the transcript.
  A directory that is absent reads as empty; anything that cannot be read, or has a
  shape the pure judgement (`banto_core::agy_idle`) does not know, means "not idle",
  so a layout agy changes costs the Worker its hold and nothing else. These are agy's
  private files: their shape is what was seen in the 2026-12-13 measurements
  ("Further observations" in `agy-data-sources-observed-2026-12-08.md`) and agy
  promises none of it. Nothing is written to them.
The second exception to "an agent's home is read-only" (invariant 1 in `AGENTS.md`;
added on 2026-12-10; the first is the `-shm` write named above): `banto agy install`
and `banto agy uninstall` write inside `~/.gemini`, through `banto_io::agy_install`.
No banto process runs them on its own: an operator runs them by hand, and an E2E
scenario or a measurement runs them inside a throwaway home, never the real one
(the world's `HOME` moves agy's home on macOS and Linux, and the scenarios start
agy only from a copy inside the world, `crates/banto/tests/e2e/agy.rs`).
No other banto process writes there beyond the `-shm` of the index read (the agy
that banto starts writes there as it always
does): not the UI, `_mcp`, `_hook`, `_agy_hook`, `_agy_mcp`,
`banto agy check`, `list`, `archive` or `unarchive` (`check` and the Brigade's
own question whether agy is set up only read: `read_facts`). What banto itself
writes or removes is `config/plugins/banto/` (`install` writes `hooks.json` and
`scripts/hook.cmd` on Windows or `scripts/hook.sh` on macOS and Linux (no execute bit; the hook
runs as `/bin/sh scripts/hook.sh`), then `plugin.json` through a temporary file renamed into
place, so that a stop halfway leaves a directory without the manifest that says
it is banto's; `uninstall` removes the directory, and `config/plugins/` after it
if that left it empty) and, on `uninstall`, the two directories agy makes for
banto's names, `antigravity-cli/mcp/banto/` and `antigravity-cli/plugin_data/banto`.
agy writes the first itself (a copy of each lazy tool's description, `<tool>.json`, which
`agy mcp remove` does not delete; seen on Windows 1.5.27 and on macOS 1.5.28) and the second appeared on macOS after a
plugin's hooks had run, and was no longer there at the end of that measurement (when it
went and what removed it were not looked at), so `uninstall` may find either one gone and
reports only what it removed (`remove_made_by_agy`).
It never writes `config/mcp_config.json`, which the Antigravity IDE shares and
agy formats itself: the entry is added and removed by running `agy mcp add banto
...` and `agy mcp remove banto`, and `uninstall` leaves the file as agy leaves
it, `{"mcpServers": {}}`. Before its first change each command reads what is
there and stops, changing nothing, when an entry called `banto` is not the one
banto registers, when `plugins/banto/` does not carry banto's manifest mark, or
when a file banto would write inside it is a link or is not the kind it should be (a
directory where a file belongs, or a file where a directory does). The parent directories agy
made (`antigravity-cli/mcp`, `plugin_data`) are left. Tests run it against a
synthetic home and a fake `agy` behind `banto_io::agy_install::AgyRunner`, and the
real `agy` only when the operator does.
File writes: banto's own sqlite DB (`banto archive` and `banto unarchive` write the
archive marks to it in one transaction, with no instance lock; added on 2026-12-02
by reading the code), per-member `--mcp-config` files, diagnostic logs
(`BANTO_INPUT_LOG`, `BANTO_BELL_LOG`, one line per executed bell with its cause), and
the pane lifecycle log `panes.log` under `logs/` (rotated at 4 MiB to `panes.log.1`,
written by the UI process alone, content-free: `banto_core::pane_log` chooses the
lines), and the wake record `wake.log` under `logs/` (rotated the same way, written
by the UI and by every `_wake` waiter, the rotation under `wake.log.lock`) —
all under banto's own config/data dirs (the data dir is the operator's to name, never inside an agent's home), never `~/.claude`.
The single-instance lock: one more file the UI writes, `<database file>.lock` (an
exclusive advisory lock, empty, never deleted) and its `<database file>.lock.pid`
sidecar (the holder's process id, a hint for the refusal message only), both next
to the database. Taken in `main`'s UI arm, before the store opens, through
`banto_io::instance_lock`; the decision about what to do with the outcome is the
plain function `single_instance::claim_database`. Added by reading the code, not by
repeating the sweep.
The pre-migration copy: `<database file>.before-v<N>` (and, while it is being written,
`<database file>.before-v<N>.partial`), beside the database, written by `Store::open`
only. A finished copy is never overwritten or deleted by banto; a `.partial` is its own
working name, removed by the next start or by the attempt that failed. Same reading of
the code.
The shared memory (added on 2026-12-22 by reading the code, not by repeating the
sweep; behaviour in `docs/requirements/shared-memory.md`). All of it is behind
`[memory] enabled`, off by default, except the commands under "Commands" below.
- *Files under the data dir*, `banto_io::memory`: `memories/projects.toml` with
  `memories/projects.toml.lock`, and `memories/projects/<project id>/` holding one
  `<memory id>.md` per memory and a `.lock`. The lock files are empty and never deleted,
  taken shared to read and exclusive to write, each with a bounded wait. A write goes
  to a `.tmp-*` file beside its target, is synced and renamed over it, with a bounded
  retry. A memory is found by listing its directory, never by opening a name built
  from a caller's id; a memory file that is a link is not followed, and a project
  directory or `.lock` that is a link is refused. Writers are the MCP server (memories)
  and the UI (the project index).
- *The standalone MCP config*, `mcp/standalone/<project id>.json`, written by the UI
  by the same temp-and-rename before a Claude pane outside any brigade is opened. It is
  outside what the brigade sweep removes.
- *Git metadata*, read by the UI when a pane is opened with memory on: the `.git`
  entry of the directory and those above it, and, for a `.git` file, the file it names,
  that directory's `commondir`, and its `gitdir` backlink, each read-only and bounded
  in size, to find the project (`banto_io::memory`). No `git` process is run and
  nothing is written there.
- *Randomness*: `getrandom` in `banto_io::memory`, for new ids (ULIDs, for projects and
  memories) and temporary file names. The core receives ids and times as values.
- *Commands*, `banto memory`, which are not behind the setting. `list` and `search` read
  `memories/projects.toml` and the project's memory files from the data directory, and create
  nothing: no file, no directory and no project entry, where `memories/`, `projects.toml` or the
  project's directory is missing. The two lock files, `projects.toml.lock` and the project's
  `.lock`, are taken (shared, opened for writing) only if they exist. They run no `git`, open no `banto.db` and read no agent's home, and a data
  directory inside one is refused. `import` prints a fixed page before the config is read, and
  reads and writes nothing at all.
- *`banto memory sync`: the first network access of banto, and the only `git` it runs*
  (added on 2026-12-23; behaviour in "Sync", `docs/requirements/shared-memory.md`).
  *When:* only while that command runs. Nothing else starts it: no UI, pane, hook or MCP
  server. *Who:* a person, or an agent with a shell. *What:* the `git` on the path,
  behind `banto_io::memory::SyncRepository`, against the repository named in
  `[memory] sync_repository` and a bare clone under `<data dir>/memories/sync/`. Only
  plumbing is run and nothing is checked out; fetching and pushing are the calls that use
  the network, and a push is never forced. The user's Git and SSH settings supply the
  credentials, the environment is filtered, and commits carry the name and address Git takes
  for the user's own (`user.useConfigOnly`, so none is made up), dated in UTC.
  With a standard stream that is not a terminal, `git` and `ssh` are told not to prompt
  and a network call is stopped after 60 s. It also reads the `origin` URL of the
  project's repository as the Git config holds it, the sync's base record and lock in the
  data directory, and the project's memory files, and it writes those files (under the
  project's lock, never held during a `git` call), the base record and `remote_namespace`
  in `projects.toml`. It reads standard input for the `y` it asks at a terminal.
- *Servers without a database*: the `_mcp` or `_agy_mcp` of a pane outside any brigade
  serves the memory tools with only the data directory and opens no `banto.db`. A
  Claude or Codex pane's `_mcp` is told its project by `--project-id`; an `_agy_mcp`,
  which takes no argument, by `BANTO_MEMORY_PROJECT_ID`, and `BANTO_MEMORY_ENABLED`
  tells a brigade member's `_agy_mcp` to list the memory tools whether or not its
  directory has a project.
Clocks: `Instant::now()` (event loops, relay ticks, click timing, status
expiry),
`SystemTime::now()` (store timestamps, discovery `since` — both the
provider's and the emporium's `PendingNew` instance — live watch, and the
summary panel's relative-age display, whose read now sits at the draw-loop
boundary and is injected into the view).
Standard input: read to its end once by `banto archive -` and `banto unarchive -`
(the ids, one per line; added on 2026-12-02 by reading the code).
Input: crossterm key/mouse/paste/resize events; the ConPTY input quirks
(headless SGR mouse, `\r` for Enter, chunk-boundary paste semantics) live
at this boundary. A hosted screen tracks its own Win32 input mode from child
output; the pure key encoder uses that state and the pane's agent identity for
the Codex newline keys, the characters from U+0080 up in an agy pane, and the
keys whose bytes would end inside an escape sequence, described in
`docs/REQUIREMENTS.md`.
Watch: `notify` on Claude `projects/` and `sessions/`, the Codex rollout tree,
and filtered name-index events in the Codex home, and, wherever agy is listed (Windows,
macOS and Linux), agy's `antigravity-cli` directory (not recursively; only the index file and its `-wal`
count) (`LiveWatch`; its debounce is already a pure function of injected
timestamps).
Processes: PID liveness via sysinfo (`ProcessProbe`).
MCP: stdio JSON-RPC in `_mcp` and `_agy_mcp` (per-connection).
Terminal control: raw mode, alt screen, mouse capture, bracketed paste, terminal
size, the host bell (`Cmd::RingHostBell { cause }`, a bare BEL — also what a brigade
going quiet rings through; the cause only names the deciding site for
`BANTO_BELL_LOG` and changes nothing written).
Environment: the variables startup reads (`BANTO_CONFIG`, `BANTO_DATA_DIR`,
`XDG_CONFIG_HOME`, `CLAUDE_CONFIG_DIR`, `CODEX_HOME`, and, in `_agy_mcp`,
`BANTO_MEMORY_PROJECT_ID` and `BANTO_MEMORY_ENABLED`), gathered into plain values before anything
decides from them — with the relay decision functions, the house pattern to
imitate; `BANTO_*` diagnostics, `std::env::current_exe()` (mcp-config argv
construction), `std::env::current_dir()` (cwd fallbacks in the UI).
