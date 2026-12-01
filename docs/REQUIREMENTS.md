# banto — Requirements & Design

A resident TUI tool that manages local Claude Code and Codex session
history with Claude-Desktop-like listing and grouping, and resumes a
selected session in a pane banto hosts itself: the session list (the chōba,
the ledger) on the left, live embedded sessions on the right. One UI, no
other way of opening a session. Windows-first.

Name origin: 番頭 (bantō) — the head clerk of a traditional Japanese shop, who
stays on the premises and directs and watches over the guests (sessions).

## MVP requirements

- Fast search over local session history (Claude Code and Codex CLI)
- Grouping (a session belongs to at most one group), pinning, and archiving
  (soft-hide) — all stored by banto itself, never writing to either agent's
  own files
- Enter on a search result opens the session in a pane on the right, hosted by
  banto itself: banto spawns the agent in a PTY it owns, parses its output
  with a VT emulator and renders the grid (see "The emporium: hosted panes"). A
  session that is already open in one of banto's panes is switched to, not
  opened a second time
- A dedicated dialog also launches a brand-new session (pick or type a
  working directory, with `~` for the home directory and Tab completion of
  what is on disk — "The new-session dialog"), not just resumes an existing
  one — `n`
- If a session is already resumed, refuse to start a second one instead
  (a double resume forks the session history and is therefore forbidden): a
  session open in one of banto's panes is switched to; one running anywhere
  else (another banto, an agent started by hand) is refused with "already
  running elsewhere"
- Activity indicator (colored dot) in the list. Busy sessions get special
  treatment; the rest are bucketed by time since last update
- Mouse support including wheel scrolling
- Runs on Windows; keeps a structure that also builds on macOS / Linux

Out of MVP scope: Claude Desktop (claude.ai) history, remote/SSH. ("Built-in
PTY" was out of the original MVP and came in with the emporium, 2026-07-22.
"Other agents" left the list when Codex support landed (`CodexProvider`,
`AgentKind::Codex`). Neither was an MVP revision; both are later scope layered
on top.)

## Architecture decision (2026-07-19)

*Status (2026-11-13): superseded by the 2026-07-22 entry (banto became a
multiplexer after all) and, for its "external terminal control", retired by the
2026-11-13 entry. Kept as the record of what banto started as.*

**TUI launcher + external terminal control.** No built-in multiplexer.
banto does no terminal emulation of its own; resuming is delegated to a real
terminal (psmux / Windows Terminal). `banto-core` (lib) and `banto` (bin:
TUI/CLI) are separated so that a future Tauri GUI or a "single-screen
switcher" built-in view (portable-pty + tui-term) can evolve on the same core.

## Architecture decision (2026-07-20): in-place as the default action

*Status (2026-11-13): superseded — in-place resume and split-into-a-pane/tab
no longer exist; see the 2026-11-13 entry below. Kept as the record of why
they were chosen.*

**In-place resume is the default (Enter); split-into-a-pane/tab remains a
first-class alternate (`s` / `opener` config), not deprecated.** In-place
still needs no PTY emulation and no multiplexer, consistent with the
2026-07-19 decision above — it's the simplest possible case, banto's own
terminal handed straight to a direct child process. Motivated by psmux's
non-uniqueness of window/pane ids across sessions
(the psmux spike note, deleted 2026-11-13 with the code it described; it
remains in git history) making split-mode targeting inherently more
fragile than just running the session where banto already is.

## Architecture decision (2026-07-22): the emporium — banto becomes a multiplexer

*Status (2026-11-13): the wording below that makes the emporium a "mode"
chosen with a flag, and the paragraph saying that the chōba stays
in-place-first and that the emporium is a separate, additional top-level mode,
no longer hold — see the 2026-11-13 entry. The rest stands.*

**An evolution of the 2026-07-19 decision above, not a reversal of it.** That
entry stays exactly as written above: it records what banto deliberately
started as. This entry records the later, deliberate decision to become a
multiplexer after all, once in-place resume (2026-07-20) had proven out the
underlying mechanism on the simplest possible case.

The question was posed precisely by the 2026-07-22 spike
(`docs/notes/embedded-pty-spike.md`): can banto host a real, interactive
`claude` session *inside* its own ratatui TUI — spawn the child in a PTY,
parse its output with a VT emulator, render the grid, forward input — "the
general case of which in-place mode is the N=1 degenerate form"? Verdict:
viable on Windows, full fidelity (colors, boxed panels, wide/CJK glyphs,
multibyte input), one ConPTY-specific gotcha found and resolved (never
answer the outer terminal's own DSR/DA queries — that traffic belongs to
ConPTY probing banto's real terminal, not the hosted child; answering it
leaks garbage into the child's stdin).

This is the **emporium** (大店, *oodana*; until 0.5.0 a mode chosen with
`banto --emporium` / `--oodana`, both since removed):
a persistent sidebar plus one or more sessions hosted as live embedded
panes, up to and including brigade Director/Worker multi-session cells that
banto itself wires together over its own MCP server and keeps talking via
an auto-relay (see "The emporium: hosted panes", "Brigade (Director/Worker cells)", "MCP
mediation server", and "Auto-relay" below). The chōba is unaffected and
stays in-place-first per the 2026-07-20 decision; the emporium is a
separate, additional top-level mode (`--emporium`, removed in 0.5.0), not a
replacement for it — see the 2026-07-26 decision below, which freezes the chōba precisely
because new capability now belongs here instead.

Formalized architecturally as `docs/DISCIPLINE.md`'s TEA / sans-IO
discipline (adopted 2026-07-24): the emporium's event loop *is*
`engine::update`, a pure function from `Event`s to `State` and `Cmd`s
(`crates/banto/src/embedded/emporium.rs`'s own module doc). The resulting
four-crate physical split (`banto-core` / `banto-io` / `banto-tui` / `banto`)
completed 2026-07-25 (`docs/DISCIPLINE.md` §2's own status marker).

## Architecture decision (2026-07-26): the chōba is feature-frozen

*Status (2026-11-13): moot — there is no chōba mode left to freeze; see the
2026-11-13 entry below. Kept because it records an incident about how a
policy sentence was misread.*

**The chōba (formerly the "classic" list mode; `banto` with no flags) takes no
work done *for the chōba*.** New capability aimed at it belongs in the
emporium instead, which is where the hosted-pane work is going. Bug fixes and
platform parity remain in scope on their own.

**What this does not exclude: a change made for the emporium that lands in
the chōba because the two share the code it lives in** — a shared modal,
shared `App` state, a shared confirm. That is the intended outcome, not an
exception to be argued for case by case. The freeze is about where effort is
aimed, not about holding the two modes apart.

That sentence is here because the wording it replaces did not say it, and
misled two readers in one afternoon (2026-08-08): both a Director and a
Goinkyo read "new behavior belongs in the emporium" as covering anything that
reaches the chōba at all, and treated a shared-modal change as an exception
needing the operator's sign-off. It was not one.

"Platform parity" is what admitted the tmux backend above under the freeze:
`s` invoking a `psmux` binary that does not exist on Linux is a mode that
does not work off Windows, not a feature it lacks. The same reading covers
the input-path fix that preceded it. What is out of scope is work whose
reason is the chōba — making it do something new, for its own sake.

## Architecture decision (2026-11-13): one UI — the chōba is retired as a mode

**banto has one UI.** `banto` with no subcommand starts the session list on
the left and banto-hosted panes beside it. The chōba as a mode — the default
list, which opened a session by handing over banto's own terminal ("in-place"),
or into a tmux/psmux pane or a Windows Terminal tab through the `_wrap` helper
— is retired, together with every way of opening a session outside banto's own
panes. This supersedes the 2026-07-20 decision (in-place as the default
action), the reading of the 2026-07-22 decision that made the emporium "a
separate, additional top-level mode", and the 2026-07-26 feature freeze, which
has nothing left to freeze. Those entries stay above as the record of what
banto was.

*Gone:* in-place resume; split/tab opening (tmux, psmux, Windows Terminal) and
the `_wrap` subcommand that supervised those panes; the `[opener]` config
section and `BANTO_WRAP_LOG`; the `panes` table (dropped by store migration v17: see "Module layout");
the chōba's key table as a separate thing. *Unchanged:* the list's own features
(search, grouping, pinning, archive/reveal, new session), everything about
panes, brigades and MCP, the hand-off of resolved paths to `_mcp` and `_hook`,
the message log, `banto list` and `banto versions`.

"Chōba" remains only as the nickname of the session list on the left (the
ledger); "emporium" as the name of the hosted-panes UI. `--emporium` and its
alias `--oodana` were removed in 0.5.0: clap now refuses both as unknown
arguments.

*Why* (the operator's reasons, 2026-11-13):

- Tmux-like multiplexers could not carry what the emporium does, so banto ended
  up hosting panes itself anyway; driving an external multiplexer was a second,
  weaker road to the same place.
- In-place resume had no demand: the agents' own pickers already list sessions
  across projects.
- banto does not intend to support many agent products, so "one list across
  every agent" is not a demand it can answer.
- Nobody used the external paths, and every cross-cutting change had to carry
  them untested.

## Decision (2026-11-13): quitting asks about what could be lost; a quiet brigade rings

Three decisions of the operator, made the same day, about when banto speaks up, and the steps that
followed them (4 to 12).
Their behaviour is written out in "The emporium: hosted panes" ("Is it idle? (the
quit question)", "The closing line", "Attention", "The quiet brigade's bell"); this
entry records what was decided and why.

1. **Quitting from the list asks only when a hosted session is not known to be
   idle.** `q`/`Esc` quits on the first press when every hosted session is known to
   be idle, or none is hosted; otherwise the prompt names each session it counts
   and why (`Esc again to quit — 2 not idle: a (unknown), b (busy)`), counting
   sessions that are working, waiting, of unknown state, or given input in the last
   3 seconds. The window, the second key and the
   ways the prompt is dropped are unchanged. (Since 2026-11-15 it also asks for a
   session whose only reason is a background command, and says so: "Decision
   (2026-11-15): a background command is named, not hidden".) This replaces the
   earlier rule (ask whenever any session is hosted, `N session(s) running`). *Why:*
   he quits when everything is idle and was made to press twice every time. Unknown
   asks rather than quits, since the question fails safe.
2. **Once quitting is decided, the status line says so.** `Closing — ending N
   session(s)…` (`Closing…` with none), with priority over everything else on the
   line, for every quit path, until the process exits. *Why:* the shutdown sweep
   closes each pane and waits for the children (up to 5 s) with no further frame
   drawn, and until now the line had already returned to its hints, so for that
   second nothing on screen said banto was closing.
3. **A brigade that has gone quiet marks its Director and rings.** When every live
   hosted member has been idle for 5 seconds after real work (a member still
   starting up does not count), and no member has unread mail the relay will still
   deliver — counted from the last member going idle or banto last prompting one —
   banto marks the Director (its row in the list, and its tile when the brigade is
   on stage) and rings the host bell, whether or not the brigade is on stage and
   whatever the operator is doing elsewhere, except while the Director's pane is
   effectively focused (it marks and rings with banto's window unfocused). *Why:* a
   brigade going quiet is the moment his input is wanted, and it is rare enough to
   deserve a sound. *Status (2026-11-14):* until then the fire latched the
   Director's pane, which only a staged pane draws, so it reached him only for a
   staged brigade; see "Decision (2026-11-14): an off-stage brigade speaks through
   its Director's row". A runtime switch (the function key `F4`, badge `BELL
   ALWAYS`, persisted as `bell_when_focused`, off by default) makes the bell ring
   even with the Director's pane focused. *Why a runtime switch and not a config
   key:* whether he wants the sound depends on what he is doing, and he wants to
   change it while running. *Why F4 and not a prefix chord:* he wants to flip it
   casually, in one keystroke, while working.
   *Extended (2026-11-27):* a hosted session in no brigade is watched the same way and
   marks and rings for itself; with `F4` on it rings while its own pane is focused too
   ("Decision (2026-11-27): a session outside any brigade that goes quiet rings and
   marks too").

Alongside, banto now asks Codex to BEL for `async-question` and `plan-mode-prompt`
as well as `approval-requested` ("Attention"), so that a question the model asks
and the plan-implementation prompt ring too, not only an approval.

*What "idle" means, per agent* (the facts behind decision 1 and 3):

- **Claude Code:** the live file's `status` is `idle`. `busy`, `waiting` and
  anything else are not idle, and so is `shell`, which since 2026-11-15 is told
  apart as *background*, not idle for one reason only ("Decision (2026-11-15): a
  background command is named, not hidden"), except `waiting` with `waitingFor`
  exactly `dialog open`, which is unknown (item 9); no usable live entry is unknown.
  `shell` was measured on Claude Code 2.1.323 on 2026-11-13: the turn has ended but
  a background shell command is still running (see "Data sources").
- **Codex:** first, what the pane itself reports (item 4 above): idle, done and
  error → idle; working and blocked → not idle. With no report (or after its
  `clear`), the last turn marker in the rollout says the turn ended
  (`task_complete`, `turn_aborted`, and the `turn_*` alias spellings); a started
  turn is not idle; no marker is unknown. These marker names are from the Codex
  source at tag `rust-v0.168.0`, not measured here (see "Codex data sources").
  **Known limit of the rollout alone, measured 2026-11-13** (installed `codex-cli
  0.168.0`): Codex records nothing about a command it left running after the turn
  ended — the process was alive for 108 s after `task_complete`, with no rollout or
  sqlite change and no re-invocation of the model at its end — so a Codex session
  with no report reads as idle, and a quit can end it without asking. The
  `brigade_status` words for a Codex peer read this same marker (see
  `brigade_status()` in the tool list), so they share the limit.

4. **Later the same day: a hosted Codex pane's own state report is read.** banto
   reads it out of the pane's output: OSC 7501, the published Program Status
   Protocol (spec: <https://www.superlogical.com/rex/docs/build/program-status>,
   proposed by Mitchell Hashimoto,
   <https://mitchellh.com/writing/program-status-osc7501>; another member read the
   spec and Codex's source, banto's code reads only the sequences). For a pane known
   to be Codex that has reported, it decides the quit question and the quiet bell
   instead of the rollout marker; `blocked` is shown and rung for like a Claude
   session in `waiting`; `working` shows busy in the list. The relay still reads the
   rollout marker. *Why:* the rollout cannot see work a Codex session left running
   after its turn, nor a prompt waiting for the operator, and the pane's own
   announcement can. *Measured 2026-11-13 on this machine:* the sequence reaches
   banto's reader through ConPTY, and over six turns its working/done/idle
   transitions led or matched the rollout-based sample by at most about a second.
   `blocked` and `working` for background work were **not yet observed on a real
   session**; what they mean is read from the Codex source. The facts and limits are
   in "Codex data sources" ("What the markers mean, and where the signal stops").
5. **Later the same day: an expanded tile says what its pane is doing.** Its title
   row shows `Agent · word` after the label (the output age was on this row until
   2026-11-22; see 11), in the strip's own words and colours ("The title row of a
   tile"). *Why:* the operator asked: the clear status word was visible only on a
   minimised tile.
6. **Every surface reads the same activity, from one source.** For a hosted pane it
   is a believed Codex report first (`working` is busy, `blocked` is waiting), else
   the pane's list row, else what the member's live file said this tick (item 12),
   else none (`EmporiumState::displayed_activity`). The list rows, the counts and
   the marks get the report laid over the rows; the strip and the title row read it
   directly (until 2026-11-15, when the word became `pane_word`, which takes its
   waiting from it and from the latest tick's live file: "Decision (2026-11-15)").
   So a hosted pane with no row in the list yet still shows what it reported, and a
   `blocked` one is marked, counted once and rung for once like a pane with a row.
   *Why:* the collapsed strip first read the raw rows and showed "alive" for a Codex
   pane reporting `working` (found in the operator's trial); then the strip and the
   title took the activity only from the row, so a row-less Codex pane showed no
   word while the quit question already treated it as not idle (found in review).
7. **A pane's screen and PTY are never smaller than 2 rows × 2 columns.** A smaller
   tile keeps a floor-sized screen and child and is drawn clipped ("Size floor").
   *Why, measured:* the pinned vt100 panics on wrapped text in a one-row screen, in
   release builds too, and a one-row tile is reachable by shrinking the terminal to
   4 rows or stacking 6 Workers on a 24-row terminal. The published 0.16.13 no
   longer has that panic, but moving to it was backed out for its emoji widths
   ("Size floor"), so the fork stays pinned.
8. **`shell` shows busy.** A live Claude session whose status is `shell` (the turn
   ended, a background command is still running) is displayed as busy in the session
   list and `banto list`, and through the list in the counts and marks, matching
   what the quit question and the watch already counted; the relay still nudges it.
   *Why:* the operator restarted banto without knowing a command was still running
   in a pane that said "alive". (A tile read `shell` as busy through the sample from
   2026-11-15, saying "idle" where it had said "alive"; later the same day a tile
   says `idle · bg`, the quit prompt names the command and `brigade_status` says
   what it is: "Decision (2026-11-15): a background command is named, not hidden".
   The list is unchanged.)
9. **A dialog the operator opens does not ring and does not arm.** A Claude session
   that is `waiting` with `waitingFor` exactly `dialog open` is shown and counted as
   Waiting everywhere but is left out of the ring set (it rings once if the reason
   later becomes anything else while still waiting); the relay never nudges a
   waiting session; for the quit question and the brigade watch it is unknown (quit
   asks, the quiet stretch is held, a dialog alone never arms the bell). *Measured
   2026-11-13 on 2.1.323:* `waitingFor` was `input needed` for the ask-the-user
   picker and `dialog open` for a slash-command picker the operator opened himself.
   *Why:* banto rang for the dialog the operator opened, and opening and closing
   `/model` in an idle brigade rang the quiet bell five seconds later. Known limit:
   a brigade with a dialog left open cannot go quiet until it is closed.
10. **One title row for every tile.** The operator showed a screenshot in which a
    collapsed tile had its status on a row of its own under the title and an
    expanded tile had it on the title row: "inconsistent, and for no reason; unify
    the code path and the look", and he noted it would free a precious row per
    collapsed tile when there are many Workers. Now one function
    (`paint_tile_title`) draws the title row of every staged tile, collapsed or
    open: label, status, buttons. The collapsed strip's status row is gone; its body
    is only the two message rows, and a collapsed tile is four rows instead of five
    (`COLLAPSED_TILE_HEIGHT`; on a 24-row terminal 5 collapsed Workers fit instead
    of 4, on 40 rows 9 instead of 7). Nothing persisted depends on the height.
11. **The status sheds the same way in both states.** *Superseded on 2026-11-22:*
    this entry first said that the output age outlives the agent (`Agent · word ·
    output 2m ago`, then without the agent, then `word · 2m`, then the word alone),
    because on a collapsed tile the pane cannot be seen and, for Codex, the output
    age was the only liveness signal. The age left the title row at the operator's
    request, and that reason had lapsed already: since commit b1ab94b (2026-11-13) a
    Codex tile's word comes from the pane's own report, so the age is not the only
    signal. **Do not add the age back to the title row for Codex.** What stands is
    that both states shed the same way, now `Agent · word`, then `word`, then
    nothing; the word is never cut and the label never sheds ("The title row of a
    tile"). *Cost, stated plainly:* the label never sheds, so at the default
    collapsed width (36 columns) a label of 19 cells or more, such as
    `レビュー (worker-11)` (20), leaves no room for any status.
12. **A member with no list row yet shows its live file's word.** A Claude member
    that has not run a turn has no transcript and so no session-list row; its tile
    showed no status word (the operator saw it on a freshly added Worker). The
    display's decision is now a believed Codex report, else the list row, else what
    the member's live file says as the relay observed it this tick (the list's own
    classification), else nothing. A row-less member that is waiting is marked,
    counted and rung for like any other; one waiting only on a dialog is shown and
    counted, not rung (item 9). The word is replaced every tick, absence included: a
    tick that did not observe the member leaves it no word. The quit question, the
    brigade watch and the relay do not read it.

*Not done:* answering the `?` query of the same protocol (which is what would make
Claude Code report over it too — from the 2.1.323 bundle, read and not run); keeping
sub-records (reports naming an `id=` are parsed and dropped); and sub-agent activity
is not tracked.

## Decision (2026-11-14): a model and an effort are given only when a session is created

Decisions of the operator, 2026-11-14, about what banto tells an agent to run on.
Their behaviour is written out under "Brigade" ("Formation", "Config": "Model and
effort: only when a session is created"); this entry records what was decided, why,
and what it replaces.

*What prompted it.* He changes the model inside his Codex sessions to a newer one,
and every banto restart put them back on `gpt-5.6-terra`: banto passed `-m` on every
launch, a resume of an existing session included, from a default
(`worker_model_codex`) written into its code in August.

1. **A default value has two levels:** the config file's value if the file sets one,
   else banto's built-in. Each key stands alone: setting one product's key leaves
   the other product's built-in as it was.
2. **A model and an effort are passed only when a member's session is created.**
   Re-opening an existing session passes neither, for either product, without
   exception. *Why:* a flag-less resume restores what the session last used,
   including what he changed inside it, and a flag on a resume would overwrite that.
   He considered an exception for Claude's effort (Claude does not remember it per
   session) and decided against it after learning that an Enter in Claude's
   `/effort` or `/model` picker saves to his own Claude settings: what a session is
   on is then his to say, not banto's.
3. **The built-ins name no version.** Claude Worker `sonnet` / `high`, Codex Worker
   `terra` (the family) / `high`, Goinkyo `opus` / `xhigh` (*superseded on
   2026-11-23:* this item first said `fable` / `max`; "Decision (2026-11-23)"
   below); the Director gets nothing
   (`BrigadeConfig` has no `director_*` setting: that session is the operator's own,
   started and restarted outside banto's control). *Why:* a version written into the
   code goes stale, as `gpt-5.6-terra` did when 6.1 came out. A test keeps a digit
   out of the three model built-ins.
4. **A Codex model may be given as a family word,** and banto resolves it to the
   newest slug of that family when the Worker is created. *Why:* Codex has no alias
   or "latest" for `-m` (below), so without this a family could only be named by a
   version.
5. **With `worker_agent = "select"` the picker (agent, model, effort) opens on the
   agent chosen last time, with that agent's defaults,** and its words say whether a
   brigade is being formed or a Worker added. With any other value there is no
   picker.

*Status (2026-11-14): the rule quoted here is superseded by this entry, as far as
the model and the effort go.* It was recorded in the commit messages of `46f2b8a`
(2026-07-25, "worker model on resume") and `c34512f` (2026-08-06, "let a resumed
member keep the model and effort its role is given") and in a comment on the
engine's `RoleLaunch`, not in this document; the sentence is kept as `c34512f` wrote
it: "Both are properties of the role, and banto's configuration is authoritative for
what a member is on every launch, the same as `permission_mode` and
`disallowed_tools` already were." What prompted it: on 2026-07-25 a resumed Worker
came up on the operator's own default model instead of the brigade's configured one
(Opus 5 Workers on WSL), and on 2026-08-06 a Goinkyo configured for `max` reported
`xhigh` after a restart, because nothing passed its effort again. Measured then,
claude 2.1.223: `--effort low` once, then resumed with no flag, reverted to the
operator's global effort setting; `--model haiku` once, then resumed with no flag,
stayed on Haiku. `permission_mode` and `disallowed_tools` are not superseded: they
are the role's, are still passed on every launch, a resume included.

*Facts behind it, by where they come from.*

- *Read in Codex's source at tag `rust-v0.168.0` (not run):* a flag-less `codex
  resume` restores the model and the reasoning effort recorded for the thread (the
  `threads` row, `model` and `reasoning_effort`); `-m` on a resume overrides that,
  and core then writes the new settings into the rollout at once, so the in-session
  choice is gone from the record; an effort-only `-c model_reasoning_effort` on a
  resume also counts as an override and drops the thread's model; there is no alias,
  family name or "latest" for `-m`: the string must start with a slug in Codex's
  model catalog, and an unknown one is sent to the API as it stands (a warning in
  Codex's log, no error at start); `/model`'s Enter writes Codex's own config.toml
  (`model` and `model_reasoning_effort`, a new global default), while `s` in the
  picker and `/model <name>` change the session only.
- *Stated in Claude Code's docs and read in its 2.1.323 bundle (not run):* a resumed
  session keeps the model its transcript last used (the bundle's resume module
  exports `lastTranscriptModel` and `restoreModelFromSession`); effort is not
  restored from the session: it comes from the user's own Claude settings, saved per
  model, then the model's default; an Enter in `/effort` or the `/model` picker
  saves the level to those settings, `s` applies it to the session only, and
  `--effort` is for one run. The one measurement already in the repo (the paragraph
  above) agrees.
- *Measured on this machine, 2026-11-14:* `codex debug models --bundled` exits 0 in
  about 50 ms (84 to 107 ms in four later runs, one of them with an empty
  `CODEX_HOME` and an unreachable proxy and the same output, so it needs no network
  and no auth) and prints one line of JSON, a `models` array of 12 objects carrying
  `slug`, `visibility` and `priority` among many other fields; with it `terra`
  resolves to `gpt-6.1-terra`. And after this build was started, every member of the
  running brigade was resumed with no model flag and no effort flag (seen in the
  process list).

*Consequences, stated plainly.*

- A Goinkyo resumed after a banto restart no longer gets the `--effort` it was
  created with (then `max`, built-in `xhigh` since 2026-11-23): its effort then
  comes from the operator's own Claude settings, as the session's model comes from
  its transcript. A level Claude cannot save, `max`, lasts as long as the process.
- The picker's choice is used once and is not stored (only the agent is). A Worker
  whose process died before its session existed is created again from the configured
  defaults, not from what the picker once said.
- Members that existed before this build keep whatever their own records say until
  it is changed in the session: nothing resets them.
- The 2026-07-25 incident above (a resumed Worker on the operator's own default
  model) is not re-tested by this change. Whether Claude Code restores the creation
  model for every session that is resumed is unknown; the docs say a resume keeps
  the transcript's model.

*Not done:* banto keeps no record of what a member was created with, so there is
nothing for a recreated Worker to be recreated from but the configuration; and the
Director has no model or effort setting.

## Decision (2026-11-14): an off-stage brigade speaks through its Director's row

Decisions of the operator, 2026-11-14, about how a brigade that is not on stage
reaches him. His own words were these: off-stage brigades should speak through the
Director's row in the list; an off-stage quiet fire should ring even while he works
in another brigade ("please ring it"); and he runs several brigades at once. The
reasons below beyond that are the Director's and the implementers', not his. This is
the first stage of a larger change to how brigades get his attention; only what is
built is described. The behaviour is written out under "The emporium: hosted panes"
("Attention", "The quiet brigade's bell"); this entry records what was decided and
why.

*What prompted it.* The quiet brigade's bell had a known defect (recorded in "The
quiet brigade's bell" until now): for a brigade that was not on stage nothing
reached him. Its fire latched a mark on the Director's pane, only a staged pane
draws one, and staging the brigade put the focus on that Director's tile, which
cleared the latch in the same update, so with banto's window focused there was no
mark and no bell at all.

1. **An off-stage brigade speaks through its Director's row.** The Director's row is
   in the list whether or not the brigade is on stage; it gets the waiting-colour
   dot and counts in `waiting N`. A hosted member whose pane is not on stage has no
   row of its own (members are hidden from the list), so its Director's row speaks
   for it: Claude `waiting`, Codex `blocked`, or a child BEL marks the row and rings
   once; a dialog the operator opened (`dialog open`) does neither.
2. **An off-stage quiet fire rings, even while he works in another brigade.** It is
   suppressed only while he is effectively on that Director's pane. *Why (his):* he
   runs several brigades at once and asked for it to ring. *(The implementers' added
   reasoning: it is the reason of the 2026-11-13 decision, a brigade going quiet is
   the moment his input is wanted, and a bell that waited for the brigade to be
   staged never came.)*
3. **One event, one ring.** The bell is rung when an event first happens (a wait
   first announced, a quiet fire first recorded), not when a row mark appears.
   Staging the brigade later does not ring again: the mark moves from the row to the
   tile of the member that is still waiting (a quiet fire's mark ends, since staging
   puts him on the Director's pane); nor does leaving a brigade for another with a
   wait that began on stage still standing, which marks the row without a ring. A
   second member's wait rings even while the Director's row is already marked; a
   second quiet fire under a quiet mark that is still standing does not.
4. **A pane on stage speaks only through its own tile.** A staged brigade's panes,
   and a pane staged alone, never also mark their Director's row. *Why (the
   implementers' reasoning, not his words):* counting both would count one waiting
   member twice.
5. **The join point of a member is a message id, not a time** (schema v18,
   `brigade_members.joined_after_id`). *Why (the implementers' reasoning, not his
   words):* clocks differ between processes and can step back; message ids are never
   reused and are ordered across processes. It bounds the two message rows of a
   collapsed tile, so a member no longer shows a broadcast sent before it joined and
   a new Goinkyo no longer shows the previous one's lines, even before its first
   observation (its token is reused by every consultation, so what was read about
   the previous one is forgotten when a consultation ends and when the next is
   summoned).

*Consequences and limits.* The row's mark is display only: it is a set kept apart
from the session's own activity, so the tile's word, the quit question, the quiet
watch and the relay never read it. It is memory only, so a restart starts with none.
A member that joined before v18 has no join point and shows what it showed before.
Schema v18 also adds `brigades.request_text`, `request_seq` and `request_at_ms`, a
Director's open decision request: `request_text` holds the constant `open` while one
is open and NULL otherwise (never anything an agent wrote), `request_seq` counts
requests ("Decision (2026-11-15)").

## Decision (2026-11-14): the default Worker briefing says where each claim rests, not that the working tree is forbidden

The operator approved a rewording of one sentence of the default Worker briefing
(`DEFAULT_WORKER_PROMPT` in `crates/banto-core/src/config.rs`; `worker_prompt` in
config.toml replaces the whole default, and a briefing the operator wrote is not
touched).

- *Before:* "Ground a claim about this repository on `git show HEAD:<path>`, never
  on the working tree — a tree can be mid-write, and reading one has misled this
  brigade before."
- *Now:* "Say which source each claim about this repository rests on: `git show
  HEAD:<path>` for what is committed, and the working tree only for files the
  Director has asked you to edit or review — a tree can be mid-write, and reading
  one as if it were settled has misled this brigade before."

*Why.* The absolute "never" made a Codex Worker refuse to review an uncommitted
change that the Director had pinned by sha256; reviewing before committing is how a
brigade works. The reasoning about why the operator could not simply override it is
the Director's diagnosis from the Worker's own quoted refusal, not the operator's
words: Codex receives the briefing as developer instructions, so what he typed could
not lift it. The wording was approved by the operator. A test pins what the sentence
must keep saying (the "which source" opening, `git show HEAD:<path>` for what is
committed, the working tree for files the Director asked for) and that "never on the
working tree" is gone.

## Decision (2026-11-14): work given to a session is a key or a paste, not every event forwarded to it

Work given to a session is a key forwarded to the pane (one that encodes to no
bytes included, and the prefix sent through literally) or a paste. No mouse event
is work given: a press, release, drag or wheel turn is excluded. The quit
question's recent-input window and the quiet watch read `last_given_input`.
Forwarded input does not hold a relay wake.

*The incidents, in order.* (a) The operator reads a pane's history with the mouse
wheel. Having scrolled the Director's pane, he clicked the list and pressed Esc, and
banto asked "1 session(s) not idle" for three seconds with nobody working. The same
over-broad notion let a wheel notch over a freshly resumed pane count as work given,
so that process's first not-idle reading armed the quiet watch: established by a
test at the engine level. Whether that is what rang the bell he heard after a
restart is not established: what a resumed pane reports at start is unmeasured. (b)
The first fix kept a button press as work given, and he then got the same question
every time he clicked into the Director's pane and back to the list: a click is how
he moves into a pane and out of it, not an instruction to the agent. So no mouse
event counts.

## Decision (2026-11-14): start-up is not work

For 10 s after a member's process started (`PROCESS_START_GRACE`), a not-idle
reading does not arm the quiet watch through the "sampled idle before" rule. Being
given work (the operator's key or paste, banto's own nudge, or a first prompt given
when the process spawned) arms at any
age; work still going when the grace ends arms at the first reading past it; a
relaunch under the same key gets a new grace, and on `Spawned` the stamps of work
given to the previous process under that key (the operator's keys and pastes,
banto's own nudges and first prompts) are dropped, so work given to a process that was
replaced never counts for the new one, including when both fall in the same
event-loop drain; a rename keeps the
process's start; the Director is covered like any member; a pane with no recorded
start has no grace to wait out.

*What was measured.* On the operator's trial the bell rang 9.4 s after a restart
with nothing asked of anyone (bell log: `quiet_focused`, a quiet fire with the
Director's pane focused and the "bell always" switch on); a replay of the same run's
recording reproduced it to the millisecond. The Codex Worker's pane read idle on the
shell's first sample at 1.05 s, reported `working` by itself at 2.06 s and `idle` 75
ms later, and that report was taken for work. In another recorded run the same
report lasted 2.34-2.97 s and fell between samples, so nothing armed: the bell rang
only when a sample landed inside the window. The start-up reports ended 1.4 and 2.0
s after the spawn in those two runs and the Claude panes settled within about 3.5 s;
10 s is a margin, not a derived value. *Unexplained:* one earlier ring at a resume.
That run had no bell log, and a replay of its recording shows no ring near the
resume.

## Decision (2026-11-15): a tile's word is busy, waiting or idle, never alive

The operator's decision, 2026-11-15, in his words: "alive" is a word in contrast to
"dead"; what he wants from a tile is whether the session is working or idle, so the
words converge on "idle" — a hosted session waiting at its prompt reads "idle"
whichever agent it is.

*The incident.* After a restart the four Claude Workers' tiles read "alive" and the
Codex Worker's tile, open and waiting at its prompt with its own report saying idle,
read "idle" (there meaning "no live process proven") for about a minute and then
"alive" when an unrelated list reload happened. Measured from a recording: the title
flipped 59.9 s after the spawn, at the first reload after the operator's Enter in
another pane. The Codex liveness check (of its logs database) runs only on a list
reload, and an idle Codex pane causes none.

*What the code does.* The word of a hosted pane's title row is `waiting`, `busy`,
`idle` or nothing, from a word-only decision (`EmporiumState::pane_word`): waiting
from the existing waiting sources or from the member's live file having said
`waiting` in the latest relay tick (found in review: a hosted Claude Worker whose
row was last loaded as live read busy until the next reload; for that short window
the tile can say waiting before the mark appears), else the single idle decision the
quit question reads, with nothing read yet showing no word and the quit question's
3-second recent-input window not moving it ("The emporium: hosted panes", the strip
and title paragraph). The marks, the count, the bell and the relay still read the
older decision (`displayed_activity`) and are unchanged; the code comment on
`pane_word` gives the reason they are kept apart (a renamed pane whose row has not
arrived is unknown to them, which keeps an announced wait from ringing twice). In
the session list, a row whose session is hosted here but whose own files prove no
live process is shown as live (`App::set_hosted_ids`): a busy or waiting activity
stands, ending the pane gives the row its own state back, a reload does not lose it,
and the rows of sessions not hosted here are unchanged. `banto list` keeps "alive"
for a live process, and `brigade_status` for a Codex peer now reads the rollout's
last turn marker (its words are under `brigade_status()`). A background command
(`shell`) is a not-idle reading that this decision drew busy on a tile and the next
entry draws idle with a mark.

## Decision (2026-11-15): a Director can tell the operator it is waiting, without stopping

Decisions of the operator, settled over 2026-11-13 to 2026-11-15, written from the
code as it is in the working tree of 2026-11-15 (still under review): a Director can
tell the operator that it is waiting on a decision only he can make, and carry on.
The reasons marked as his are the ones he gave; the rest are the Director's or the
implementer's.

1. **An MCP tool, `request_decision()`, Director-only, that does not block.** It is
   not an ask, and its result does not claim anyone was notified. *His reason:*
   stopping to ask is what the agent's own question picker is for, and a Director
   that is `waiting` cannot be nudged, so a request must not make it wait.
2. **Two lifetimes.** *His reason:* the mark and the bell mean "not looked yet" and
   the tag means "not answered yet". The mark ends when the operator reaches the
   Director's pane; the tag stays until he answers.
3. **The tag is cleared by Enter, not by any key.** *His reason:* a keystroke in a
   draft he was already typing would otherwise erase a request he had not read.
4. **The switch is a config key, `[brigade] request_attention` (default on), and F4
   stays two-state.** *His reason:* with F4 off and the operator in the Director's
   pane a request does not ring, the same rule as the quiet bell. With the key off a
   request is the tag only.
5. **No text: a short fixed tag only (`▸ decision`).** *His decision, after trying
   the first design:* the behaviour was right in all three situations (in the
   Director's pane, elsewhere in the brigade, the brigade off stage), but neither
   the title row nor the list row is wide enough to read a sentence; the real
   question is on the Director's own screen; and a place wide enough for the full
   text would need list space set aside for it, or scrolling, which he judged not
   worth it. *History:* the first design took one line of up to 200 characters, made
   safe by banto (control and format characters dropped, whitespace folded, cut on a
   cluster boundary), stored on the brigade, carried in the tick and drawn on the
   Director's list row and title row; it was tried and dropped for those reasons,
   with its sanitising, its caps and the text it carried. *Revisited 2026-11-26:* a
   place wide enough now exists, the reading screen, and the question is stored and
   drawn there and nowhere else; the list row and the title row still carry the fixed
   tag only ("Decision (2026-11-26)").
6. **The default Director briefing's second point:** when the operator alone can
   decide and work stops on it, write the question in your own output first and then
   call `request_decision` with that same text as `question`; the list shows only that
   you are waiting, and the call does not block. (Until 2026-11-26 it said to write
   the question in the pane and that the tool "shows the operator that you are
   waiting, not the question".) An operator's own `director_prompt` is not touched.

*What the code does.* The tool records that the brigade is waiting on the operator's
decision. Its one optional parameter, `question`, was added on 2026-11-26 ("Decision
(2026-11-26)"); the Director also writes the question in its own pane, where the
operator answers, and the tool's description and result say so. A caller that still
sends `text` (an agent briefed by an older prompt) has it ignored, and `question` is
the only text of the Director's that this path stores; it is never carried in the
tick and is drawn only on the reading screen. It resolves the caller by the
store's live membership (a Worker or a Goinkyo gets a tool error; outside a brigade,
or in a disbanded one, the usual refusal), and `Store::set_request` re-checks inside
its own transaction that the caller's token is still the brigade's Director, and
writes nothing otherwise. The store keeps it on the brigade: `brigades.request_text`
holds the constant `open` while a request is open and NULL otherwise, `request_seq`
counts requests (so a second call is a new request though nothing in the row
differs), `request_at_ms` stamps the time, it needed no migration when it landed
(v24 later added `request_question` beside it), and an open
request is "not NULL", so a hand-edited value cannot fail the read;
`Store::clear_request` clears only while the sequence is still the one answered, so
a newer request is never wiped, and the sequence stays. It reaches the core in the
per-tick brigade facts as its sequence number alone (`BrigadeNameFacts::request`, a
defaulted field, so an older recording still parses, and a recorded Tick holds no
request question; the Progress stage line is the one other Director-written text it
carries, "Decision (2026-11-26)"); a store read error leaves the brigade out of that tick's
facts and the core keeps what it had. The open state is adopted at every tick. A
request is *new* only when its sequence is above the highest the core acted on; a
request that already stood when this run first saw a brigade is silent: the first
tick that visits it seeds that number without effect, so a stored request is drawn
again after a restart (on its Director's list row even for a brigade nothing hosts
yet) and neither rings nor marks. A brigade formed in this run has seen nothing, so
a request stored before the first tick that visits it is new and marks and rings
under the usual rules (found by the Codex reviewer and confirmed by a test: the tag
showed but nothing rang or was marked). A second request is new again and rings
again; the same sequence seen again does nothing; a sequence at or below the one the
operator answered is not brought back by a late or failed clear.

A new request with `request_attention` on and the Director hosted spends the
brigade's next quiet point: the next moment every hosted member has been idle for
the settle time passes in silence (no ring, no record, no mark), whether or not a
fire was due, and after it the watch works as before. The spending survives the
not-idle readings of the stretch in progress and banto's own nudges, and ends early
when the operator sends a key or a paste (the Enter that answers included) into a
pane of that brigade: from then on the stretch is his and its end rings. A second
request spends again; a Director that is not hosted spends nothing, so no spending
is left to eat a later, unrelated quiet. The spending goes with the quiet watch:
when no Director pane of the brigade is hosted (its process ended and it was not yet
reopened) nothing stays spent, so a reopened Director's first stretch of work is
announced as usual (found by a reviewer's probe: a request, the Director's pane
exiting, a reopen, and the quiet after the reopened Director's work was swallowed);
a Worker's relaunch leaves the Director hosted and keeps the spending. It is the
quiet point that is spent and not the watch's armed flag, because a Director calls
the tool in the middle of a turn and its own not-idle readings re-armed the watch in
the same tick (found by both reviewers and reproduced: the brigade rang twice,
`request` and then `quiet_focused` 8 s later). The request then does what a quiet
fire does under its own bell cause (`request`): with the operator effectively
focused on that Director's pane there is no mark and the bell rings only if F4 is
on; anywhere else the brigade is recorded (the Director's row marked, staged or off
stage), and the bell rings whatever the operator is doing elsewhere. It is one
record per brigade: a quiet fire while a request's mark is still unlooked at does
not ring again, and one after the mark is looked at rings as usual while the tag
stays. The mark counts in `waiting N` like a quiet fire's; the tag alone, once the
mark is gone, does not. With the key off, a request is the tag only: no record, no
mark, no bell, and no quiet point is spent. There is no rate limit beyond the bell
cooldown.

The tag is drawn on the Director's list row whenever its brigade has an open
request, on stage or off, and also on the Director's tile title row while the
brigade is staged ("The title row of a tile" for the layout). The operator's remark
on the trial was that showing it on the list off stage but not on stage was
inconsistent; the Director's reasoning, not his: the list is the overview of every
brigade and what a row says should not depend on which brigade is staged, and "a
pane on stage speaks only through its own tile" is about marks and the `waiting N`
count, which the tag is not, so showing it on the row and on the tile double-counts
nothing. It stays, even while the Director's pane is focused, until the operator
sends Enter into that pane: the key that submits what was typed, which reaches the
child as a carriage return. Another key, a paste, any mouse event, a focus change,
Shift+Enter, Alt+Enter, Ctrl+J, an Enter into another pane, and relay wakes do not clear it.
Clearing removes the tag from the
core and issues the conditional store clear. Disbanding drops all of it with the
brigade's row. There is no collapsed-body rule: a collapsed Director cannot exist
today.

*Evidence (bell log, 2026-11-15, the operator's trial).* One `request` ring per call
in each of the three situations, and no quiet ring after the Director's turn; after
the operator's answering Enter, the end of the Director's next stretch rang as a
quiet fire.

*Not about requests (settled later).* Texts banto did not write used to carry an
unbounded run of combining marks through every helper that cuts or cleans a line,
since a zero-width character costs no column and so neither a width test nor a
budget stopped it. The cap is one function, `banto_core::display_text::cap_zero_width_runs`,
and it cuts every run of zero-width characters to eight (`MAX_ZERO_WIDTH_RUN`),
whether or not the text needed shortening. Real text stacks two or three; the cap
only removes what is not text. It is applied by the core's `display_safe` (and so
`display_name`: a brigade's or a member's name, a session title, the first line of a
message the store strip shows) and `shorten_to_columns` (the quit question's names,
the brigade name in a status, the nudge's prompt), and by the tui's
`truncate_to_width` and `truncate_to_width_leading` (the list's titles and paths,
dialog text), which call the core's function because the dependency runs from the
tui to the core. A line that reaches the screen by a route that uses none of these
is not covered; the routes were not all enumerated. A string cut in the middle of a
cluster, from the left, can still begin with marks whose letter was cut off.

## Decision (2026-11-15): a background command is named, not hidden

Written from the code as it is in the working tree of 2026-11-15 (HEAD plus an
uncommitted change, still under review). A Claude session whose live file says
`shell` (the turn has ended, a background command of the session still runs; "Data
sources") was drawn busy by every surface until this change. Two decisions met on
it: item 8 of the first decision of 2026-11-13 made it show busy, so that a command
left running is never overlooked, and the tile decision above says a tile answers
whether the session is working or idle, where "the turn has ended" is idle. *His
words, translated, where there are any:* on the mark, `bg` is fine, "I understand
it"; on keeping the quiet watch as it is, "since the Director can now actively tell
me it is waiting (`request_decision`), the times I want to sense that the brigade
has gone quiet have become relatively fewer". *Not his words:* the choice of `idle`
over `busy` for the tile's word is read off the two decisions above, and no reason
of his for it is recorded here.

1. **A tile says `idle · bg`.** The mark `bg` follows the word, in grey, and sheds
   with it (`Claude · idle · bg`, then without the agent as `idle · bg`, then
   nothing); it never appears
   or disappears without the word, and with a Director's decision tag the pairing
   holds (`idle · bg · ▸ decision`).
2. **The quit question still counts the pane, and says why.** Each counted pane is
   named with its reason: `Esc again to quit — 2 not idle: a (unknown), b (busy)`;
   only background commands: `Esc again to quit — 2 in background: x, y`; both:
   `Esc again to quit — 2 not idle, 1 in background: a (unknown), b (busy), c (bg)`.
   A pane that took input in the last 3 seconds is counted as not idle, and no pane
   is counted twice. The reason words are `unknown`, `input` (the operator's key or
   paste), `nudged` (a relay wake or banto's first prompt given when the process
   spawned), `busy`
   and, apart, `bg`.
3. **`brigade_status` says what it is.** A shell peer prints as `idle (background
   command running)`; a Codex peer prints `busy (turn in progress)` or `idle (turn
   ended; background work not visible)` from its rollout, or `running` or `not
   running` (see `brigade_status()`).
4. **Unchanged.** The list row is still busy (the green dot) and so is `banto
   list`'s tag; the marks, counts and bells; the quiet watch and a request's
   spending of it, which treat `shell` as they treat busy; a shell member is still
   nudgeable; and Codex, which has no such value.

*What the code does.* The quit question's fact gains a value,
`Quiescence::Background`, beside idle, not idle and unknown; it is a kind of not
idle, and every reader that asks whether ending the session loses something asks
`Quiescence::is_working`, so the quit count and the brigade watch hold it exactly as
they hold not idle. It is decided where the live file is read (`claude_quiescence`):
`shell` is background only when it is the whole reason the session is not idle, so a
`shell` entry beside a busy one, any waiting one (a dialog included) or an
unrecognised status is not idle, beside a live idle entry it is background, and a
dead entry says nothing, in whatever order the entries come. A Codex pane's own
report and the rollout never produce it. The tile's word is still
`EmporiumState::pane_word` (background reads idle, a waiting row or live file
outranks it), and the mark is `EmporiumState::pane_background`, true only where
`pane_word` says idle and the sample says background, so waiting never carries it.
The quit count (`EmporiumState::quit_counts`) keeps two numbers from one pass over
the hosted panes. A recording made before this change holds `shell` as not idle and
replays as that, so it cannot show the mark or the new prompt; the new value is
written into recordings made from here on.

*Not measured.* All of it is read from the code and its tests; no observation of it
on a running pane is recorded here (the status `shell` itself was measured on
2026-11-13, "Data sources"). The widths at which the title row sheds are in the
tests, not here.

## Decision (2026-11-23): the Goinkyo's built-in is `opus` / `xhigh`, not `fable` / `max`

Decision of the operator, 2026-11-23, after a Goinkyo design consultation about what
the Goinkyo should run on. It supersedes the Goinkyo half of item 3 of "Decision
(2026-11-14): a model and an effort are given only when a session is created"
(Goinkyo `fable` / `max`); the Worker and Codex built-ins in that item stand, and so
do items 1, 2 and 4. `goinkyo_model` and `goinkyo_effort` keep their meaning: given
only when the Goinkyo's session is created, `""` passes no flag. Only the built-in
values changed, and `fable` and `max` remain what a `config.toml` can ask for.

*Why, by where each reason comes from.*

- *Money, Fable.* claude.com/pricing says a Pro seat gets "Fable, paid with usage
  credits". Claude Code's docs (model-config, "Fable and usage credits") say that on
  some plans and seat tiers Fable bills to usage credits, that an interactive
  session shows a consent prompt first, and that after the user continues once the
  prompt is not shown again. The same page gives an expiry (`dialogExpiry`, five
  minutes by default) for Remote Control, background, teammate and Agent SDK
  sessions and none for an interactive terminal session, which a banto pane is. So
  an unattended Goinkyo on Fable can sit on a question about money with nothing to
  end it, and once someone answers, every later Goinkyo spends credits without
  asking. The expiry-less wait is read from that omission, not observed in a pane.
- *Cost, `max`.* Measured on this machine from the transcripts with
  `tools/measure`: 25 consultations since 2026-11-10; the median Goinkyo took 15.2
  minutes to its first `send_to_peer`, made 31 calls and wrote 80k output tokens;
  it was 26% of this project's usage under that tool's assumed weights (Fable's 4
  among them, "not verified" in `tools/measure/README.md`), and over 50% on
  2026-11-17, 2026-11-18 and 2026-11-22. Claude Code's docs say of `max` that it "may
  show diminishing returns and is prone to overthinking".
- *`max` does not last.* It cannot be saved to Claude's settings, so a Goinkyo
  resumed after a banto restart is on whatever level the operator's settings hold
  for its model, never `max` (the consequences of 2026-11-14, below). The built-in
  named a level that held for one process only.
- *`opus` is what a paid plan runs.* model-config: "Pro, Max, Ultra, Team,
  Enterprise, and Anthropic API: defaults to Opus 5.5". `xhigh` is one level below
  `max` and above Claude's default effort (`medium`), and unlike `max` Claude can
  save it.

**The rule this records:** *a built-in names what every paid plan of the product
includes and runs by default, at an effort above the product's default and below its
extreme; Fable, `max` and the other product are opt-ins in `config.toml`.* The Worker
built-in, `sonnet` / `high`, already obeyed it. A built-in that stops obeying it is
a decision to record here, not a value to change in the code.

*Consequences.*

- A Goinkyo created from now on is `--model opus --effort xhigh`. One that already
  has a session keeps what its own record says (nothing is passed on a resume).
- Whoever wants the earlier behaviour writes `goinkyo_model = "fable"` and
  `goinkyo_effort = "max"` under `[brigade.claude]` (the flat `[brigade]` spelling
  still works, see "Decision (2026-11-23): per-product settings live in product
  tables"); the README's configuration example names both keys.
- `tools/measure/what_ran.py` keeps its own copy of the built-ins, which no test
  compares with `BrigadeConfig::default`; it was changed in the same commit.

## Decision (2026-11-23): per-product settings live in product tables

Decision of the operator, 2026-11-23, after a Goinkyo design consultation: the
settings that only one product reads move from flat `[brigade]` keys into a table
per product, `[brigade.claude]` and `[brigade.codex]`. His words: "製品ごとに
なってたほうがTOMLを生かしてるっぽくてステキに見えます。それでGo".

*Why.* A third product is likely (Antigravity). The flat keys told the products
apart by a suffix that only Codex had (`worker_model_codex`), so every further
product would have added a suffix to every key, and the Claude keys, which have none,
would have kept reading as the default for products that are not Claude. And the
knobs differ by product: Claude has a permission mode and a tool denylist, Codex has
neither, and each product's model and effort words belong to that product. A table
holds exactly the keys its product has, and a product with no table yet costs
nothing.

*The shape.* `[brigade]` keeps what is not about one product: `workers`,
`worker_agent`, `goinkyo_agent`, `planner_agent`, `worker_autocompact`, `relay`, the prompts,
`goinkyo_consult`, `message_log`, `request_attention`. The rest move, with the key
names inside a table losing their suffix:

| Legacy flat key | Now |
| --- | --- |
| `worker_model`, `worker_effort`, `worker_permission_mode` | the same names under `[brigade.claude]` |
| `goinkyo_model`, `goinkyo_effort`, `goinkyo_permission_mode`, `goinkyo_disallowed_tools` | the same names under `[brigade.claude]` |
| `worker_model_codex`, `worker_effort_codex` | `worker_model`, `worker_effort` under `[brigade.codex]` |

`[agent_binaries]`, `claude_home` and `codex_home` stay where they are, because they
apply to solo sessions as well as to a brigade.

*Resolution, per setting:* the table's value if the table sets it, else the legacy
flat key if the file sets it, else the built-in. A table value of `""` is set: it is
the escape hatch (no flag) and beats a legacy key. The accessors
(`BrigadeConfig::worker_model_for`, `worker_effort_for`, `worker_permission_mode`,
`goinkyo_model`, `goinkyo_effort`, `goinkyo_permission_mode`,
`goinkyo_disallowed_tools`) keep their signatures, so nothing that launches a
member changed. In the struct the flat fields stay as they were and hold the legacy
value, or the built-in when the file writes none; the tables are `Option`s, `None`
when absent. A product table banto does not know (`[brigade.antigravity]`) is an
unknown key and is ignored, and so is a key a known table does not have, with the
one exception under "Placement" below.

*Values are not validated,* here as before: banto passes a model, an effort or a
permission mode on as written and the agent says what it thinks of it. A value of the
wrong TOML type is refused under a table and under a legacy key alike ("A config
file that is there must be usable", under Brigade).

*The legacy keys are an alias, not a deprecation with a date.* A file that only has
them reads exactly as it did. When the file writes any, startup shows one notice
(`BrigadeConfig::legacy_key_notice`, carried by `startup::boot_notices`) that names
the keys and nothing more, for example
``config: legacy [brigade] keys (worker_model_codex) moved to [brigade.claude]/[brigade.codex]; see README``;
after the first three names it says `and N more`, and `; N ignored (the table
wins)` follows when the table also sets some of them. It is short on purpose: the
status line draws one unwrapped span and clips it at the terminal's width, and a
sentence per key was ~96 characters for one key and ~690 for nine, most of it lost.
Which keys the file wrote is read from the parsed table by
`banto_io::config::load` (`BrigadeConfig::legacy_keys`, not deserialized): the flat
fields hold the built-in when a key is absent, so the parsed struct cannot say
whether the file wrote the built-in itself. `_hook`, which loads leniently, fills it
the same way and shows no notice.

*Placement.* In the TOML text every plain `[brigade]` key has to come before the first
`[brigade.…]` sub-table: a plain key written below one belongs to that table. Left
there it would vanish without a word, `relay = "typo"` included, which is a value
the file's own rule would have refused. So a `[brigade.claude]` or `[brigade.codex]`
holding a key that is a plain `[brigade]` key (`workers`, `relay`, `worker_agent`,
`goinkyo_agent`, `planner_agent`, `worker_autocompact`, `request_attention`, `message_log`,
`goinkyo_consult`, the three prompts), or a legacy flat name its table does not have
(`worker_model_codex` under `[brigade.claude]`, `goinkyo_permission_mode` under
`[brigade.codex]`), is refused at the offending value, with `toml`'s own line,
column and echoed line, like a value of the wrong type: ``"`relay` is a [brigade] key,
but it is written under [brigade.claude]; move it above the first [brigade.*] table"``.
Every other unknown key inside a product table stays ignored. The refusal is a
custom `Deserialize` on the two fields (`guarded_table`, in `banto-core`, which stays
free of I/O), raised from inside the value's own deserialization so that `toml`
attaches the span. The key lists it checks are constants, held to the structs by a
test that fails to compile when a field is added. The README's example is written
with the plain keys first and says so.

*Added later (2026-11-23).* `[brigade.codex]` also holds a
Codex Goinkyo's `goinkyo_model` and `goinkyo_effort`. They are new keys, so they have
no legacy flat spelling (a flat `goinkyo_model` is, and stays, the Claude Goinkyo's)
and their built-in is the empty string, not a word: a Codex Goinkyo runs the
operator's own Codex default unless a key says otherwise. See "Goinkyo's product"
below.

## Decision (2026-11-26): Progress, the decision's question, and the reading screen

Decisions of the operator of 2026-11-26, written from the code as built. The
reasons are the Director's and the implementer's unless marked as his. Together they move what a Director says to the
operator out of its pane: the pane had become the only record of the state of the
work, and it filled with relayed reports the operator had to scroll past to find the
line he had to act on.

1. **Progress: the state of the work, written by the Director, replaced whole.** One
   per brigade, through `update_progress(stage, tasks?)`. `stage` is one line
   of what phase the work is in (required); `tasks` are `{id, state, note?, outside_plan?}`
   in the order to show them, the state one of banto's five words (`todo`, `doing`,
   `blocked`, `done`, `dropped`), ids unique; `outside_plan` is the Director's mark that a
   task is not the open Plan's work (see "Decision (2026-11-30): a task outside the
   Plan"). Every call replaces the whole Progress: it shows the latest state,
   not a history, so a Director sends everything that still matters. *Why structured:* so
   that banto can draw a stage line and a task list without parsing prose, and so that a
   later Plan can be linked to a task by its id. Until 2026-11-30 Progress also held an
   `off_plan` list of one-line items; it was removed, and the call now refuses it.
2. **Bounds, and a refusal rather than a cut.** `stage` 80 characters (it was 200
   until the stage was given one line of the Director's tile, item 7; a stored stage
   longer than that is still read and drawn, cut by width, since the limit is on
   writes), task id 16, task note 200, at most 40 tasks, a
   decision question 4000. Counted in characters, not columns. Over a limit the call is
   refused with the field and the limit named, and nothing is written, so the Director
   writes a shorter one instead of the operator reading a sentence that stops. Control
   and invisible characters are dropped and every field but the question is folded to
   one line; the operator's language is kept as written.
3. **Stored on the brigade, and kept when a Worker leaves.** `brigade_progress` holds one
   row per brigade (schema v24, with `banto.db.before-v24` taken on the first open);
   `seq` counts the writes and the stamp is banto's clock at the write. A write that
   changes nothing is still a write, since the stamp says when the Director last looked.
   Disbanding or deleting the brigade deletes it; dismissing a Worker does not touch it.
   The write checks inside its own transaction that the caller is still the brigade's
   Director, like `Store::set_request`.
4. **`request_decision` takes an optional `question`.** This revisits item 5 of
   "Decision (2026-11-15)" ("No text: a short fixed tag only"). *His reason then:* no
   place was wide enough to read a sentence. The reading screen below is that place, so
   the text now exists, and only there: the list row and the title row keep the fixed
   `▸ decision` tag as before. The question is stored beside the open request
   (`brigades.request_question`) with the request's lifetime: set by the call, replaced
   by a second call, cleared by the operator's Enter in the Director's pane, deleted
   with the brigade; the sequence rules are unchanged. Line breaks are kept (a
   line-preserving sanitiser, `display_lines`, beside the one-line one, which is
   unchanged). Without a question the request works as it did, and the screen says the
   question is in the Director's pane.
5. **The reading screen, `F5`.** A read-only modal in the `Modal` family
   (`Modal::Reading`), drawn by `banto-tui` from the state, up to 100 columns wide with a
   two-column margin, over the list. `F5` was free: from a pane it reached the child as
   no bytes (the `F1`, `F5`..`F12` group), and now it is banto's key like `F2`..`F4`.
   *Which brigade:* from a pane, the staged one; from the list, the brigade of the
   selected row when it belongs to one (a Director's row, or a hosted member's), otherwise
   the staged one; with none, a status line (`no brigade to read: select a Director or
   stage a brigade first`) and no modal. It works for a brigade that is not staged, and
   opening it stages and resumes nobody. *Content, top to bottom:* Decision (how long ago,
   and the question; or that the question is in the Director's pane; or that no decision
   is open) and Progress (when it was last written, the stage, each task as its state
   word, id and note; or that none has been written yet. While a Plan version is in force
   the tasks marked `outside_plan` are drawn apart, under their own heading). Ages are
   told as of the moment of drawing, so they advance while the screen stays open. The
   text wraps by display width (a Japanese line breaks at half as many characters), and
   a hanging indent keeps a long note under its text, not under its state word.
   *Keys:* `Up`/`k`, `Down`/`j`, `PgUp`, `PgDn`, `Home`, `End` scroll, never past the text
   (the wrapping is computed in the core so the key handler knows where the end is);
   `Esc` closes; with a decision open, `Enter` closes the screen and goes to the
   Director's pane the way `Enter` on the Director's row does (the same
   membership resolution, so it needs that row in the list, and says so in the status
   line when it is not there); any other key does nothing, reaches no pane and swaps no
   dialog in. A refresh keeps the scroll position. Task states have their own colours
   (the waiting magenta is not one of them: it means "wants the operator" everywhere
   else).
6. **How the screen is fed.** The per-tick brigade facts carry a `ProgressGlance` (the
   write count, the stage line and its write time; the last a defaulted field, so an
   older recording still parses and reads as written long ago), next to the request's sequence number. While the screen is open the core
   emits one `Cmd` to read the bodies when it opens and again whenever the facts show
   that the request or the Progress of that brigade changed; the shell answers with an
   `Event` carrying the readings, with ages computed by the shell so that the core never
   reads a clock. While it is closed nothing is read. An answer for a brigade other than
   the one on screen is dropped, and so is a decision the operator has already answered.
   A store read error is shown on the screen with its reason; on the tick it leaves the
   brigade's Progress out for that tick without hiding the brigade from the roster.
7. **The stage is on the Director's tile, not on the list row.** The Progress `stage`
   was first drawn on the Director's row, on line two after the `▸ decision` tag, and
   was taken out again after the operator looked at it in a real sidebar: the sidebar is
   too narrow for a stage line (he found it "completely crushed"). The row is as it was,
   the tag or the cwd. The operator then approved the bottom border row of the
   Director's tile: `└─ ▸ 5m Phase 2 の実機確認待ち ───┘`, drawn by
   `banto_tui::strip::render_stage_line` after the tile's title row, which it never
   touches. It is a chip: one space of padding each side and all of it on the named
   `DarkGray` background, with the marker and the age (`humanize_age_compact`) in `Gray`
   on it and the stage in the normal text colour; the rest of the row is the border, and
   one cell of it separates the left corner from the chip. *Why the background and the
   cell (the operator's live checks, 2026-11-26):* on the Director's bottom border,
   right under a busy Claude statusline, the bare line read as part of that statusline;
   with the background but flush against the corner it still stood out, and its `▸`
   fell in the column of the `⏵⏵` that opens the statusline's own line above. Two cells
   of margin were tried and were more than wanted. A long stage also turns the chip into
   a band across the row (a Director's ~40 Japanese characters did), so the tool
   description asks for a few words naming the phase and the detail in the tasks; the
   80-character limit is unchanged. The age is the
   write time the tick carries (`ProgressGlance::updated_at_ms`) against the same clock
   the frame's list age column uses, so the core reads none. The stage is cut by display
   width with a `…`, by grapheme; the chip, padding included, is at most the tile's
   width less eleven (two corners, the cell after the left one, eight of line), so
   at least eight cells of line stay before the right corner. The tile is the one whose
   member token is the Director's, wherever it stands in the stack; a Worker's tile never carries it. Nothing is drawn when the brigade has no
   Progress or when the tile is under three rows high.
8. **A quieter Director, by text only.** The default Director briefing says that in its
   own pane the Director writes answers to what the operator asked there and decision
   requests, and that a Worker's report, what it did next and the state of the work go to
   Progress, when state changes and not on every report; a turn banto started is not the
   operator speaking, and when it leaves nothing for him it ends after `update_progress`,
   or with no call at all. The same change reaches the consultation paragraph (it said to
   tell the operator in one line), the preface a Director reads on `check_messages`
   (conditional: "if banto started this turn and not the operator"), and the result of
   `update_progress`. `RELAY_NUDGE_LINE` is unchanged, since Workers read it too, and an
   operator's own `director_prompt` is never edited. A Codex Director is told about
   `update_progress` with the other Director-only tools.

*Not built.* A link from a task id to a Plan (the `outside_plan` mark of "Decision
(2026-11-30): a task outside the Plan" is a mark on a task, still not a link), and a mark on lines changed since the screen
was last closed. The Planner role and the Plan, which were also listed here, are
"Decision (2026-11-26): the Planner". The screen's sections and the facts' sequence number
are kept easy to extend.

## Decision (2026-11-26): the Planner

The operator's flow, written from the code as built: he gives the Director a request;
the Director weighs its size and, for work that spans several errands and whose scope
or completion is not settled in his words, opens a Planner; he moves to the Planner's pane and works the plan out with it; when it has
come together the Director is told; the Director sends the Plan for a Goinkyo review or
does not; the work is built; the Director closes the Planner. "Come together" means one
thing: **the operator approved a saved draft with a key on the reading screen.** The
reasons are the Director's and the implementer's unless marked as his.

1. **A role, not a mode.** `BrigadeRole::Planner`, token `planner`, on Claude or Codex
   (item 14). A
   brigade has at most one Planner and at most one open Plan, and the two lifetimes are
   one: the Planner opens with its Plan and closes with it. Opening is refused with a
   reason when the caller is not the Director, when a Planner or an open Plan exists,
   and, as `consult_goinkyo` is, when the Planner's product is disabled in `agents`, its
   home cannot be resolved, or (Codex) the hook cannot be launched or is not trusted.
   Those are checks of `open_planner` only. A later launch of the open Planner (the UI
   side) refuses, with a status line, only a product that is no longer enabled in
   `agents`; otherwise it follows what any Codex member's relaunch does (for instance a
   banto path with spaces leaves the hook out, and startup warns of it). **Invariant: the Planner's member row disappears only
   inside the transaction that closes its Plan** (`close_open_plan_on`).
   `dismiss_worker` refuses a Planner, and deleting a brigade (the disband) closes the Plan
   first, as `abandoned` by the operator. Closing a brigade does not: that ends the
   processes and deletes nothing, the Planner's row and the Plan stay, and reopening the
   brigade resumes the Planner where it was. The Plan ends only by `close_planner`, by
   prefix-`x` on the Planner's tile, or by a disband. Store tests pin it.
2. **Addressing.** The Director and the Planner reach each other by `to`. Workers and
   the Goinkyo cannot reach the Planner and it cannot reach them; a broadcast never
   reaches it. The MCP descriptions of `send_to_peer` and `name_member` say so (the
   Planner cannot be named).
3. **Settings.** `[brigade] planner = "auto" | "off"`: only the Director briefing's
   Planner paragraph changes, as `goinkyo_consult` changes one paragraph; `open_planner`
   works the same at both and banto enforces neither. `[brigade] planner_prompt` is the
   operator's role text (`{brigade}` substituted). The file banto writes has two parts:
   that text, then a banto-owned paragraph that is always there (the request file's
   path with forward slashes, the first-turn rule, `write_plan` and `release_plan`,
   approval on `F5`, what `send_to_peer` is for). An empty `planner_prompt` leaves only
   that paragraph and never Claude's default prompt, which also keeps the explanation of
   banto messaging in place when the operator rewrites the text. `[brigade.claude]`
   `planner_model` / `planner_effort` / `planner_permission_mode` / `planner_tools`
   default to `opus`, `xhigh`, `auto` (the Goinkyo's) and `Read,Grep,Glob` and are passed
   through unvalidated. Model and effort go to a new Planner only at creation; permission
   mode and tools are on the command line of every launch, a resume included, so an
   edit reaches an existing Planner at its next launch.
4. **Launch.** `open_planner(title, request, known?)` writes the request file under the
   data directory first, then in one transaction creates the Plan (state `drafting`)
   and the member row; if the file cannot be written nothing is created. The next tick
   launches the row by the path the Goinkyo uses, off stage too when the Director is
   hosted. The command line, on create and on every resume: `--system-prompt-file`
   (rewritten on each launch, so an edited `planner_prompt` reaches a resumed Planner),
   `--tools <planner_tools>`, `--mcp-config` with `--strict-mcp-config`, `--no-chrome`,
   and the wake hooks' `--settings`. On create also model, effort, permission mode and
   a fixed ASCII first prompt after `--`. On resume always `--system-prompt-snapshot
   off`, since the replaced prompt is not always the last section and the "compare the
   last section" rule does not apply. A Planner never gets `--autocompact` (the
   operator ruled it Workers-only), `--disallowedTools` or `--append-system-prompt`.
5. **Measured, for the launch shape** (by worker-14 against the real `_mcp`, on haiku,
   one run per condition; not seen on the default model):
   - `--strict-mcp-config` drops the claude.ai connectors (65 tools), but not Chrome's
     20 tools or their system-prompt section; `--no-chrome` does.
   - On the first turn banto's MCP tools are not connected; from the second turn they
     are. So the Planner reads the request file with `Read` on turn one, and is told to
     say so, not to write the Plan into its answer, if the tools are still missing later.
   - A Windows backslash path in the system prompt was misread by the model, so the
     path is written with forward slashes.
   - The auto-mode classifier refused `send_to_peer` once in a session with no banto
     briefing. *Unverified:* whether `write_plan` and `send_to_peer` go through for the
     real Planner on the default text, model and permission mode `auto`.
   - `--system-prompt-file` is absent from `claude --help` on 2.1.332, but in an
     interactive session driven through `ptydrv`, with banto's real `_mcp`, `--tools`,
     `--strict-mcp-config`, `--no-chrome` and a first prompt after `--`, it started, the
     replacement prompt reached the model, and turn one read the request file with `Read`.
6. **Unasked exits and the pane.** A crash or an auto-update never closes the Plan and
   never removes the row. The Planner is relaunched like a Worker, but where the Worker
   path gives up and removes the row (nothing to resume, or a second death within the
   cooldown) the Planner keeps its row and Plan and only its pane is unstaged, as the
   Director's and Goinkyo's are; a Planner that never talked is re-created with the
   first prompt, the request file still being there. `brigade_status` shows the open
   Plan (title, state, version, age) and says when the Planner is not running.
7. **The Plan.** Tables in schema v25 (`banto.db.before-v25` is taken on the first
   open): `plans` (one row per Plan a brigade ever opened, numbered by position in its
   history; state `drafting` / `approved` / `closed`; result `completed` / `abandoned`;
   who closed it) and `plan_versions` (body, a one-line summary, kind `draft` /
   `operator_approved` / `planner_released`, times). `plans_one_open` is a partial
   unique index: the database, not the callers, keeps one open Plan per brigade, and a
   row in any state but `closed` counts as open. `consultations` gains `role`, so a
   Planner's ended session is titled `Planner: <title>` and a Goinkyo's is not; every
   earlier row is a Goinkyo's. Bounds, refused rather than cut: body 30000 characters,
   summary 200, request and `known` 20000 each, 100 versions per Plan. The body is
   Markdown in the operator's language. Storage, `read_plan` and the `plans/` export
   do not interpret it and hand it over as written; only the reading screen draws a
   subset of it (item 11). Deleted with the brigade; dismissing a Worker does not
   touch it.
8. **Tools.** `read_plan` (every member) returns the request and the version in force,
   saying whether the operator approved it or the Planner released it, and tells anyone
   but the Planner only that a newer draft awaits approval: a Worker must not build a
   draft, and the Director's context should not carry two bodies. Whether a Plan is
   approved is what `read_plan` says; a message that says so only tells the Director to
   look. A view too long for one result (the same 32,000-byte budget as a
   `check_messages` page, for the same reason: Codex cuts the middle out of a tool
   output over about 40,000 bytes, silently) comes in parts. `read_plan(part?)` takes a
   whole number from 1 and, without one, returns part 1. banto renders the view as it
   always did and cuts it at line boundaries (a line longer than a part, at a character
   boundary), so a view that fits is one part and unchanged. Every part of a longer one
   begins `[banto] Plan N, version in force V, part i of n`, with `, draft D` after the
   version for the Planner when it has a pending draft, and every part but the last ends
   `[banto] More of this Plan follows: call read_plan with part = i+1.` A `part` past n
   is an error that says n, and one that is not a whole number of 1 or more is an
   argument error. The versions are in the header because the Plan can change between
   two calls and nothing holds a reader's place: the tool description tells a reader
   whose header shows another version than the previous part's to start again from
   part 1. There is no version argument, and no cap on a Plan's size beyond the limits
   above: what the operator writes is not shaped by one product's display limit.
   `write_plan(body, summary)` (Planner) records a new draft version and never
   replaces what is in force. `release_plan` (Planner) puts the latest draft in force
   without the operator, for a Plan he already approved and only to split or reorder its
   tasks; scope and completion conditions go back to his key. `close_planner(result)`
   (Director) closes the Plan and removes the row in one transaction, archives the
   session and keeps the export; `completed` is refused when the Plan was never
   approved, when Progress has no task, when every task is marked `outside_plan`, or when
   a task without the mark is `todo`, `doing` or `blocked` (marked tasks are never
   counted, whatever their state; `abandoned` is never refused). The role is checked at call time and again inside
   each write's transaction. Prefix-`x` on the Planner's tile closes it the same way by
   the operator: `completed` if those conditions hold, otherwise `abandoned`, and the
   Director is told. A Codex Director and Codex Workers have the tools in their
   briefing's tool lists.
9. **Approval.** On the reading screen `A` (Shift; `a` does nothing) approves exactly
   the version displayed. If the Planner wrote a newer one since the screen read, the
   key refuses with a short message and the screen re-reads. The hint names the key only
   while something can be approved. The UI process writes the approval and, **in the
   same transaction**, a message to the Director, so a failed second step cannot leave a
   Plan approved and the Director never woken; `release_plan`'s notice is written the
   same way. banto's own messages have their own sender (`BANTO_SENDER`, a reserved
   word that cannot be a display name) and their own inbox frame saying this is banto's
   record, not another AI's words; nothing about one looks like it came from the Planner.
   The approval notice also tells the Director what to do next: read the Plan, copy its
   tasks into Progress under the Plan's ids, set `outside_plan` only on a task that is not
   this Plan's work, ask the Planner for an amendment for a task still open from before
   that the Plan should cover but does not name, start no work outside the Plan on its
   own initiative from now on, and a review step that depends on the operator's
   `goinkyo_consult`, which the UI process knows and passes into the same transaction.
   At `off` and `disputes` (and an empty setting) the Plan goes to the Goinkyo only if
   the operator asks; at `design` it goes, with kind `design`, if it contains a lasting
   change; at `decisions` it always goes. At every level, while a review is out nothing
   is built, and its findings go to the Planner with `send_to_peer` and to Progress, and
   those touching scope or completion conditions also go to the operator with
   `request_decision`. `release_plan`'s notice starts no review and says only that one
   already out still blocks the build. The text is delivered when it matters and costs
   the briefing nothing. A failed export is a status line and never undoes the
   approval.
10. **Export.** On approval and on close (including a close forced by a disband; closing
    a brigade closes nothing, so it writes nothing) banto writes `<data dir>/plans/<brigade>-<number>.md`,
    overwriting it: the title, the state, the body (the version in force, or the latest
    draft marked as one when none was ever approved) and, on close, the final Progress.
    It stays after a disband, in banto's own directory, never the repository.
11. **The reading screen.** `F5` gains a **Plan** section after Progress: title and
    state, the version shown and whether it is in force (by approval or by release) or a
    pending draft, then the body drawn as a subset of Markdown (below), its lines kept and
    wrapped by display width. While
    a draft newer than the version in force exists, the version in force is a short
    block above it: its header, its whole summary (wrapped, never cut: a summary is up
    to 200 characters) and one dim line saying its body is not shown while a draft
    awaits approval. The draft follows in full, marked as awaiting approval; it is what
    the approval key approves. The block goes first because the draft is hundreds of
    lines, and a block after it would be seen only by scrolling to the end; above it,
    the two summaries share the first screen. With no draft the version in force is
    shown in full. The section's data is fed as Progress's is: a Plan glance in the
    tick facts, and the body read only while the screen is open. In Progress, while a
    version is in force, the Plan's tasks come first and the tasks marked `outside_plan`
    follow under a heading "Outside the Plan", in the same line format with their states;
    with no Plan, or one still drafting, there is one list and the mark is not drawn.
    The body is drawn by a hand-written line parser in the core, not CommonMark (whose
    emphasis rules are written for English and read a Japanese `。**次の文**` as
    literal stars). It recognises: headings (one to six `#` and a space; `#tag` and
    `#123` are not), in a tone of their own per level that is not the screen's section
    titles'; list items, which keep their marker and wrap under their text, nested by
    their indent; `**strong**`, paired two by two within one line; code spans, cut out
    first, closing only at as many backticks as opened them; fenced code, only when a
    closing fence follows, not reflowed and broken by character; and tables. A span has
    one tone and never two (code inside strong is code). Everything else, a single `*`,
    `_`, an unpaired `**`, a backslash, a link, is shown as its characters. The only
    characters taken out are a heading's `#`s and the space after them, paired `**`, a
    code span's backticks, a fence's lines with their language name, and a table's
    cell `|`, delimiter row and the spaces around cells. A test over many widths and
    odd inputs (header-only and empty-celled tables and emoji with a variation
    selector among them) checks that no other character is lost and that no line is
    wider than the room unless one grapheme cluster is. The width is the one the
    screen's buffer gives: a cluster is counted whole (`U+2764 U+FE0F` is one cluster
    of two columns, where its characters add up to one), the same in wrapping, in
    code and in table cells, and the test reads it back from a buffer rather than
    from the core's own count. What a terminal draws that emoji in is the terminal's,
    and was not measured.
    A table is a header row directly followed by a delimiter row, and as many columns
    as its widest row has. Its columns are aligned by display width, narrowest first,
    each getting the lesser of its text's width and an even share of what is left. A
    cell that does not fit wraps inside its column, and a rule separates the rows once
    any does; the header is strong and the rules and gaps dim. When a column would
    get fewer than eight cells (or fewer than its own text, if that is shorter), or
    the gaps between the columns are wider than the room, the columns are dropped and
    each row is drawn as a block of `name: value` lines, wrapped under the value, for
    the cells the row has. A name no row has a cell under is said once after the
    rows, so a header alone keeps its cells; only a table of empty cells too wide for
    the room draws nothing. The work is in the cells that exist, not rows times
    columns. A `\|` does not end a cell, and keeps its backslash.
12. **The bell.** Typing in the Planner's pane does not arm the brigade's quiet bell and
    does not spend a request's next quiet point; a turn banto started in it (the first
    prompt, a relay wake) arms it as before, and so does Worker work. So when the
    operator talks to the Planner and everyone else goes quiet, the bell still rings.
    Today's code already kept the operator's input and banto's prompts as separate
    stamps (`last_given_input`, `last_prompted`); the rule reads the later of the two.
13. **Texts.** The default `planner_prompt` is written from scratch, in English whatever
    the operator speaks, and tells the Planner to answer in his language. The Director
    briefing gets a short Planner paragraph after the consultation paragraph, for every
    Director with a non-empty template, varying with `planner`. `auto` says to open a
    Planner only when both hold: the work spans several errands or commits, and what to
    build, how far or when it is done is not settled in the operator's words; it names
    what is not for a Planner (one more of a kind, a repair, a mechanical edit, an
    investigation, one errand), says the operator's word overrides either way, and asks
    for a one-line reason when a borderline case is done without one. `off` says only
    when asked. The default `planner_prompt` carries a length target: about 5,000
    characters, what the operator needs to judge the Plan and what a Worker could not
    learn from the code, and to say so before writing if it will not fit, since a brigade
    holds one open Plan and a second opens only after this one closes (a Planner told
    only "it is two Plans" could call `write_plan` twice, and the second half would
    become version 2 of the same Plan). It is a target in the default text, not a limit:
    item 8 says a Plan has no size limit, and nothing refuses a longer one. The Director
    paragraph is short on purpose: Codex keeps a hook's context over
    about 10,000 bytes as a truncated preview that can never be matched again, and the
    longest consultation level on the shipped template with nine peers is 9892 bytes
    with it, against the test's 9900. For the same reason "build only from what
    `read_plan` shows in force" is in that tool's description, not the briefing. How to
    use the Plan tools and what to send the Planner (an answer to a check it asked for,
    an amendment, a review finding, batched, never status) is in the tool descriptions
    and the approval notice. The Planner's banto-owned paragraph, which survives a rewritten
    `planner_prompt`, also says that work already under way that the request covers is a
    task of the Plan (written with the rest, saying that it began before the Plan and what
    done means; its state is Progress's and not written into the Plan; never listed as out
    of scope because someone is already doing it), that the Planner asks the operator,
    who is in its pane, when unsure whether work belongs, and that adopting work after
    approval is a new version for the operator's `A`, never `release_plan`, whose summary
    says exactly what was added. In the consultation paragraph a Plan is the exception to
    "a shape the operator has approved is settled at this level": the Planner wrote it
    and nobody reviewed it, so whether it goes to the Goinkyo before the first errand
    that builds it is said by the approval notice (item 9), per level, because the
    briefing had no room to say it per level. An existing Claude Director's recorded
    briefing differs from the new one by this paragraph, so its next resume takes the
    Director's `--system-prompt-snapshot off` path; *unverified here:* that path on a
    real resume.

*Set aside.*
- A long-lived Goinkyo, because the Goinkyo and the Planner are present at once during
  a review.
- The request in the first prompt, because it is the operator's own words, often
  Japanese, and would go on the command line; a file read on turn one carries it.
- ToolSearch for banto's tools, because it fails on the first turn against the real
  `_mcp`.
- A tool that reads the Planner's transcript, because the Plan is the source of truth.
- A generated file as the reading place, because the operator found an external viewer
  awkward; the reading screen is.

14. **A Planner on Codex (2026-11-27 decision, built 2026-11-28).** `[brigade]
    planner_agent = "inherit" | "claude" | "codex"` (default `inherit`: the Director's
    own product), a sibling of `goinkyo_agent`; a typo is a startup error.
    - **Where the product lives.** `open_planner` resolves it once and writes it on the
      Planner's member row, and the row is the authority until the Plan closes: editing
      the setting moves no open Planner, and a resume uses the row's agent. It refuses,
      as `consult_goinkyo` does (`goinkyo_launch_refusal`), when that product is not in
      `agents`, has no home, or for Codex has no launchable, trusted hook; it never
      falls back to the other product.
    - **Launch.** The Codex arm of `build_open_launch` covers Goinkyo and Planner alike,
      with `GOINKYO_CODEX_POLICY` (`-s read-only -a never`) and no Planner flags of its
      own. `[brigade.codex] planner_model` / `planner_effort` default to empty (Codex's
      own) and go to a new Planner only at creation; a model slug is checked against
      the catalog as a Worker's is. There is no tool-list key for Codex: it keeps its
      shell, web search and apps.
    - **Texts.** A Codex Planner has no `--system-prompt-file`; its role text and the
      banto-owned paragraph arrive in the `SessionStart` hook's context, composed by the
      same `compose` as every Codex briefing (no roster; `BRIEFING_LAST_SENTENCE` stays
      last), 4009 bytes on the shipped text against the 9900 test and Codex's
      ~10,000-byte limit. The request stays in its file. Codex cuts a tool's output at
      about 40,000 bytes, so the Codex paragraph says a file may not come back whole
      and must be read to the end in ranges.
    - **What read-only does not stop.** Source read on upstream `main` on 2026-11-27 (not
      the 0.172.0 tag): under `-s read-only -a never`, a non-banto MCP tool runs without
      approval only if it advertises `readOnlyHint`, or both `destructiveHint: false`
      and `openWorldHint: false`, and is denied otherwise. Separately, measured on
      0.172.0 and only three calls: `codex_tui` `create_thread` was refused, and
      `read_thread` and `codex_apps` `pets_list_pets` ran. So a Codex Planner can still
      read through read-type app tools, other Codex threads and fetched web pages.
    - **Unchanged.** The bell rule of item 12, resume, and the Codex Director's tool
      list. The ended session is archived and titled `Planner: <title>` by session id,
      as for Claude (store and `apply_consultation_titles` tests with a Codex row);
      *unverified live.*
    - *Unverified:* a real Codex Planner end to end (the hook-delivered text reaching
      the model, `write_plan` through the policy, the first prompt reading the request
      file).

*Not built.* Plan metrics (and any count of a Codex Planner's turns), a tile for the Plan, a mark on Progress that
has gone stale, and replacing the Director's own system prompt. A link from a task id to
the Plan is still the intent of the ids in the Plan's task headings, and nothing reads
them yet; the `outside_plan` mark ("Decision (2026-11-30): a task outside the Plan") is a
mark on a task, not that link.

## Decision (2026-11-30): a task outside the Plan

The operator's request, after a Goinkyo design consultation: his own requests made while
a Plan is being built run in parallel by default, and must not block the Plan's close.
Progress is one record per brigade, so before this `close_planner(completed)` and
prefix-`x` refused whenever any task was `todo`, `doing` or `blocked`, including work that
is not the open Plan's. The reasons are the Director's and the implementer's unless
marked as his.

1. **The mark.** A Progress task may carry `outside_plan: true`. Absent means false: the
   Plan's own task. It is a field of the task, so old stored rows and old recordings
   parse as unmarked with no migration, and a task that is not marked is written without
   the key (unmarked rows keep their old bytes). banto only reads the mark: it never sets
   it and never clears it, and `update_progress` accepts it in every Plan state (none,
   drafting, closed), since a refusal that depended on the Plan would make the Director
   guess. It has an effect only while a version is in force.
2. **The gate.** With a version in force, `completion_refusal` sets the marked tasks aside
   whatever their state, then applies the old tests to the rest: no task at all, and a
   task `todo`, `doing` or `blocked`. If tasks exist but every one is marked, the refusal
   is its own (none of them is this Plan's, so there is nothing of the Plan's to call
   done), not "no task at all". The open-tasks refusal says that a task which is not
   this Plan's work is marked `outside_plan` in Progress and the call repeated. The
   operator's prefix-`x` goes through the same function, so it gives `completed` when
   only marked tasks are open. `close_planner` takes no new argument. A Plan never
   approved is refused whatever the marks say.
3. **`off_plan` is removed**, from the Progress type, the tool schema, the reading screen,
   the export and the store's reading. It held three different things (a decision's
   reason, a status summary, a backlog of work not started), and none of them was
   read. Each now has one home: work running outside the Plan is a task with the
   mark and a state; a decision's reason is at most one line in the Director's pane;
   work not started and waiting for later is the Director's to keep, and it tells the
   operator when asked. A top-level `off_plan` in `update_progress` is refused with a
   sentence saying so. The `brigade_progress.off_plan` column is **kept and no longer
   read**: v24 made it `NOT NULL` without a default, no earlier migration has dropped a
   column, and a rebuild of the table would copy every brigade's row for nothing; a write
   sets it to `'[]'`, which also empties the items an old row held. Old recordings that
   still carry the key parse, since the Progress types ignore unknown fields.
4. **Strict arguments.** `update_progress` refuses a key it does not list, at the top
   level and in a task, naming the keys it takes; `outside_plan` must be a JSON boolean
   (the string `"true"` is refused). A misspelt mark that was ignored would silently make
   its task count against the Plan.
5. **The reading screen and the export** draw the groups described in item 11 of "Decision
   (2026-11-26): the Planner" and item 10 there; the export's "Outside the Plan:" label now
   holds the marked tasks.
6. **Texts.** The `update_progress` description and fields say what a task note is for (a
   reader who has not seen the conversation; an id never carries the meaning alone; a
   Plan's task keeps the Plan's id) and what the mark is. `open_planner` says the request
   goes to the Planner whole, that work already under way which it covers is named in
   `known` (its Progress id, what it is, what is left), and that other work in flight is
   finished first or kept in Progress in words. `close_planner` says completion is judged
   on the tasks without the mark, and `release_plan` that it is not for adopting work.
   The approval notice (its opening words unchanged, since the measurement scripts match
   them) and the Planner paragraph say what items 8, 9 and 13 of the Planner decision now
   say. Nothing was added to the Director or Worker briefing: a Codex Director's is 9892
   bytes against a test of 9900; a Codex Planner's, with the paragraph added (596 bytes),
   is 4982 against the same 9900 test and the 10,000 bytes Codex keeps.

## Decision (2026-11-27): a session outside any brigade that goes quiet rings and marks too

The operator's words, on a session that was open and went to the background and
stopped without a sound: "開いた状態でバックグラウンドに回ったセッションが静かに停止するのは
セッションマルチプレクサとして失格です。ここはBrigade同様にBELL ALWAYS設定を尊重しつつ
「静かになった」ベルとバナーは対応すべき". And, on the focused case: "BELL
ALWAYSを尊重して…ペイン上にフォーカスがあってもベルがなります" (*Bell always honoured:
it rings with the focus on the pane.*)

*What was missing.* Until now the only turn's end that rang was a brigade's, through
its Director. A hosted session that was in no brigade, Claude or Codex, finished its
turn and said nothing unless it was waiting on a prompt or had rung BEL.

*Decision.* Every hosted pane that is not a live member of a brigade is watched the
way a brigade is, as a watch of one pane: the same 5-second settle
(`BRIGADE_QUIET_SETTLE`), the same arming by real work, unknown blocking, a dialog
the operator opened reading unknown, judged at the end of the tick. Its fire makes
the same kind of record, marks the session's row in the list (and its tile, when it
is on stage) and rings the host bell with a banner, `"<title>" went quiet`, under
the 3-second cooldown. Details are under "The quiet brigade's bell", *A session in
no brigade*. *Live member* means banto's own membership maps name a brigade for the
pane and that brigade is not being disbanded, the test the Director's pane is found
by; a bare presence in those maps would not do, because a disband leaves the
surviving Director's pane open with them. Members stay under their brigade's watch
and nowhere else, so a turn's end rings once for a brigade, never per member.

*The principle, restated.* A turn's end rings only for a pane nobody is in, once
until it is looked at, and never per brigade member. *Why the two uses that stay
dropped keep their conclusion* ("A child's own notifications are dropped",
"Codex's session files carry no Waiting state"): the child's own idle notice cannot
know where the operator is, and is false in a brigade, where members are idle while
the Director works; Codex's `agent-turn-complete` would ring for every member's
turn, with the operator in the pane. banto's own record knows both, so it is the one
that rings.

*Suppression, exactly.* With `F4` off and the pane effectively focused (the focus on
the panes, the pane selected, banto's window focused: `effective_focused_pane`): no
ring, no mark, and the fire is spent. With `F4` on and the pane effectively focused:
`pane_quiet_focused`, the bell only, no mark, under the cooldown. In every other case
(off stage, staged alone with the focus on the list, banto's window unfocused) the
fire is recorded, marked and rung (`pane_quiet_recorded`), with `F4` on or off.
"In the background" is only a name for that last case. *Intended consequence:* with
`F4` on and the operator working in a solo pane, every stretch of work rings 5-6
seconds after it ends. Those rings leave no mark, so "one ring per pane per look"
does not bound them; only the 3-second cooldown does. That is what `F4` is for, and
what he asked for. *A refinement that may be built later and is not built:* treat the
pane as seen if it was focused at any tick of the stretch. It may only ever withhold
the mark and the `F4`-off ring; with `F4` on a seen stretch still rings.

*A background command, decided by the operator.* For a session alone, a Claude
session whose live file says `shell` counts as quiet, not as work; inside a brigade
it stays work, as written below. *Why:* the failure he named is the silent stop, and
a turn that ends with a dev server left running would otherwise never ring; a brigade
takes `shell` as work because its Director can call `request_decision`, and a lone
session cannot; the tile already shows `idle · bg`. *Cost:* a background build
ending may ring again, but only if he looked at the pane in between, since the
standing mark holds it otherwise. It is one branch (`solo_reading`) and flips in one
line. Codex cannot make the distinction, since its own `working` report includes
background terminals, so a lone Codex pane with one left running is not quiet.

*Other costs.* A permission wait within 3 seconds of a quiet ring is
marked but silent, with no banner, being under the cooldown. Focus is judged at the
fire, so leaving a pane within 5 seconds of a turn the operator watched end rings for
it. Workers whose Director is not hosted are watched by nobody, and neither is a
brigade lost from the store by another path, which leaves its panes in neither
watch. A solo Codex pane keeps the key of the thread it was opened on ("Codex data
sources", *Not covered*), so the mark and the banner may name the old thread.

*The BEL of a lone session off stage (a gap, now closed).* A BEL a lone session's
child rang while it was off stage was latched and announced by nothing: no row mark,
no `waiting N`, no bell, no banner, because a staged pane speaks through its tile and
a member through its Director's row, and this pane had neither. The operator's words:
"BELの件も直してください" (*fix the BEL too*). It now speaks through its own list
row, the rule the other two follow ("Attention", *On stage and off*): the row gets the
waiting-colour dot and counts in `waiting N`, and the host bell rings once, with the
banner `"<title>" rang the bell` (cause `off_stage_pane_bell`). Staging the pane
moves the mark to its tile with no second ring; a second BEL under the latch is
silent; the latch ends, as any BEL latch does, when the pane is effectively focused,
and with its pane. Only a BEL is news for it: a lone session that is Waiting, or a
Codex pane that is `blocked`, already shows on its row, and the list's own edge rings
for it. A disband leaves the surviving Director's pane open as a lone one, so its BEL
speaks through its own row too, and for the moment a disband is in flight its Workers
read the same way.

## Goinkyo's product: `goinkyo_agent` (2026-11-23)

A Goinkyo runs as Claude Code or as Codex. The key is `[brigade] goinkyo_agent`:
`inherit`, `claude` or `codex`, read like `worker_agent` (trimmed, case-insensitive;
anything else, `""` included, is refused when the file is read). The built-in is
`inherit`: the Goinkyo runs as its Director's own product, so a Codex Director's
Goinkyo is Codex and a Claude Director's is Claude. `goinkyo_agent = "claude"` keeps
every Goinkyo on Claude, as before the key existed. What was run and measured on a
Codex Goinkyo is in `docs/notes/codex-goinkyo-spike-2026-11-23.md`.

Where the product is decided:

- One pure function, `banto_core::config::resolve_goinkyo_agent(setting,
  director's product)`, resolves `inherit`.
- The Goinkyo's member row is the source of truth. `consult_goinkyo` (the
  Director's `_mcp` process) calls the resolver with the product on the caller's own
  Director row and writes the answer to the Goinkyo's row
  (`Store::add_goinkyo_member_with_agent`). The emporium spawns whatever the row
  says and resolves it itself only for a row that records none, from the setting
  and the Director's product (`GoinkyoSpawnCandidate::{agent, director_agent}`,
  both `serde(default)`, so an older capture replays as before). The refusal and the
  spawn therefore cannot disagree after the config is edited: `_mcp` reads the
  config once, when the Director starts.
- A Director row with no recorded product (one written before banto recorded it),
  under `inherit`, refuses nothing and records no product on the Goinkyo's row; the
  emporium then resolves it from the Director's session, and from Claude when that
  says nothing either. The operator's live database had 2 such Director rows of 12
  on 2026-11-23. A live Director cannot normally be one of them: its pane is opened
  through `execute_open_embedded`, the only place a member's MCP wiring is built,
  and that writes the opened product onto the row after the spawn, ignoring a
  failed write. The branch is kept for that failed write, and for a call that beats
  it.

`consult_goinkyo` refuses, before it reads the request and before it files or
writes anything, when the resolved product is Codex and banto's hook cannot be
launched (banto's own path has a space in it, which a hook command cannot carry;
checked first, as formation does, since a trust record for a hook that never runs
settles nothing) or is not trusted (`hook_trust_state` is not `Primed`; unreadable
counts as not primed), when the `agents` setting leaves the product out, or when
its home did not resolve (only a Codex home can fail to; `_mcp` does not start
without a Claude one). Each error names the failed condition, `goinkyo_agent` and
what the operator can change. The Codex hook error points at the trust pane, which
has no direct entry: it opens when a brigade with a Codex member is formed.
Directory trust is not a condition: Codex writes no trust key outside a git
repository, so a missing one does not mean it will ask. When it does ask, the
Goinkyo waits at Codex's own question until it is answered in its pane. Its first
prompt is on its command line, so no key is typed once it is answered. Measured:
a positional prompt survives Codex's first-run dialogs (folder trust, hook trust)
and its turn runs once they are answered, with banto's SessionStart hook firing
on it as on any other (`docs/notes/codex-wake-spike-2026-11-23.md`).

What a Codex Goinkyo is:

- It is started by the first prompt it is created with, the one a Claude
  Goinkyo gets too (`GOINKYO_FIRST_PROMPT`), not by the Codex Worker's.
- Launch policy. It is launched with no permission mode or denylist: those two
  settings hold Claude flags. It always carries Codex's own `-s read-only -a never`
  (`--sandbox read-only --ask-for-approval never`), on a creation and on a resume
  alike, since banto does not count on a resumed session remembering a launch flag.
  Both flags are listed by `codex --help` and `codex resume --help` at 0.171.0.
  Workers and Directors carry neither.
- The cost of that policy: a Codex Goinkyo cannot build or run tests, and its shell
  has no network. Reads, `git log`/`git status` and banto's three MCP tools worked
  under the flags in four runs on Windows with no prompt. The write block was
  measured in Codex's sandbox alone (`codex sandbox`, three shells refused, a
  workspace-write control succeeded); a Goinkyo that was asked to write declined in
  both runs that asked, so a refused write from a running Goinkyo was not observed.
- Its model and effort are its own keys, `[brigade.codex] goinkyo_model` and
  `goinkyo_effort`, built-in empty (no `-m`, no effort: the operator's Codex
  default), never the Claude Goinkyo's and never on a resume. The model may be a
  slug or a family word and is held for the catalog like a Codex Worker's (see "A
  Codex model as a family word"). Values are not validated.
- Its briefing comes from the `SessionStart` hook like any Codex member's. The hook
  names the consultation request file by reading the data directory from a third
  `BANTO_PARENT_*` variable (`BANTO_PARENT_DATA_DIR`), which keeps the hook's command
  string, and so Codex's trust hash for it, unchanged.
- Its `banto` MCP server launches with `default_tools_approval_mode="approve"` like
  every Codex member's: under `approval_policy = "never"` a tool that needs
  approval is denied, not asked about.
- A consultation costs about 160k input tokens, mostly cached, and under 1k output
  (measured).
- Known and unhandled: a window of up to ~40 ms in which a banto restart or a pane
  death loses the first prompt (the paragraph on re-staging a Goinkyo below says
  why, and the note has the timeline).

## Data sources (measured 2026-07-19, Claude Code 2.1.215)

| Source | Content |
|---|---|
| `~/.claude/projects/<encoded-cwd>/<uuid>.jsonl` | Session body. One JSON per line |
| First few records of the jsonl | `{"type":"custom-title","customTitle":...}` / `{"type":"ai-title","aiTitle":...}`. The priority is `custom-title`, then `ai-title`, then the first user message (which is all an older format, or a session Claude has not titled yet, has). banto reads a 256 KiB head and, for a larger file, a 64 KiB tail that looks only for a later `custom-title` (a `/rename`). The `ai-title` is no longer always in the head. Measured 2026-11-20 on 62 real transcripts that had one: the 14 from Claude Code 2.1.202 through 2.1.209 had it within the first 32153 bytes; the one from 2.1.227 had it at byte 421969; of the 47 from 2.1.318 on, 13 had it inside 256 KiB (the earliest at byte 455), the median was at byte 283781 and the latest at byte 1057871. Nothing was measured between 2.1.227 and 2.1.318. Its value never changed within a file, and Claude repeats the record, but a 64 KiB tail would have held one at only about two thirds of the positions a growing file passes, so the tail is not used for it. Instead, when the file is larger than the head and neither a usable `custom-title` nor a usable `ai-title` (one that is not blank, the same test the title itself applies) was found in the head or the tail, banto looks, one line at a time, at the lines that start within 2 MiB after the head's last whole line (the read stops at 2 MiB + 64 KiB + 1 bytes so that the last of them can be read whole), and copies and parses only a line that begins `{"type":"ai-title"` and is at most 64 KiB without its newline. Of a longer line the first 64 KiB + 1 bytes are read and the rest is passed over, and it is not parsed; a line that cannot be parsed, or a last line with no newline yet, is skipped, and a line that is not valid UTF-8 cannot be parsed, so such an `ai-title` is missed. Only a line's beginning is tested, so text quoting such a record inside another record's string cannot match: a raw newline never occurs inside a JSON string. The line ends are found by std's `read_until`/`skip_until`, not by a search of banto's own and not by the `memchr` crate. Cost, 31 real transcripts where the scan runs, scan call alone: release 8.03 ms against 8.06 ms with `memchr`, debug 10.4 against 11.4 ms; 2 MiB of synthetic lines with no hit: 0.37 against 0.99 ms release, 0.50 against 1.22 ms debug. A search written over a buffer with `windows()` or `iter().position()` was 5 to 30 times slower in debug. A larger head (512 KiB, 1 MiB) was rejected: +52% and +198% total parse time, and it still missed the 1057871 case. A file with no `ai-title` yet shows its first user message until Claude writes one. A read error during the search makes the answer unremembered, like the tail's. A `custom-title` also sets `SessionMeta.title_is_custom`, so that banto's own title for a consultation's session (see "Ending a consultation") never replaces the operator's `/rename` |
| First record of the jsonl | `{"type":"agent-setting",...}` marks a session run by a spawned agent (subagent / Agent-Teams teammate); interactive sessions open with a `mode` record instead. Sets `SessionMeta.is_agent`, persisted in the store (schema v2) |
| `~/.claude/sessions/<pid>.json` | Live state of a running session: `pid`, `sessionId`, `cwd`, `status` (`busy`, `waiting`, `idle`; and, measured on Claude Code 2.1.323, 2026-11-13, `shell` — the turn has ended but a background shell command of the session, or of one of its sub-agents, is still running; when that work ends Claude is re-invoked, reads `busy` again and then `idle`), and `waitingFor` beside `waiting` (measured the same day on 2.1.323: `"input needed"` while the session sat in the picker of a question the model had asked, `"dialog open"` while the OPERATOR had a slash-command picker such as `/model` open that he had opened himself, after which `status` went back to `idle`; **not measured:** the value for a permission prompt, for a dialog the product opens on its own, and what `status` says when a dialog is opened over a running turn; a table of reason strings — `permission prompt`, `sandbox request`, `worker request`, `goal proposal`, `input needed`, `dialog open` — was only read in the Claude Code bundle; banto reads the field leniently, a value that is not a string is ignored and keeps the record, and only the exact string `dialog open` means anything), `kind` ("interactive"/"bg"), `name`, `updatedAt` — observed present on both Windows and Linux/WSL. `procStart` is the process's own kernel-reported start time: Linux/WSL records `/proc/<pid>/stat`'s raw `starttime` ticks, while Windows records the raw creation FILETIME (each matched directly against a live process on this machine, 2026-11-10). macOS records the text of `LC_ALL=C TZ=UTC ps -o lstart= -p <pid>`, for example `Mon Nov 30 03:43:04 2026` (measured on Claude Code 2.1.332, 2026-11-30: all three live sessions equalled that output, and the process JST read as 12:43:04, so it is UTC); it is whole seconds, so the comparison is exact to the second at best, and banto reads it as Unix seconds against the kernel's `pbi_start_tvsec` from `proc_pidinfo`. How `ps` pads a day below 10 was not observed (no process on that Mac started on such a day; libc's `%c`, measured with `date`, pads with a space), so the parser takes any run of blanks. `RawLiveSession` carries it as optional, so an absent or unrecognized value falls back to bare pid liveness; when it is comparable, banto rejects a recycled PID that belongs to a different process. A start time that cannot be read or parsed, or that reads as 0, declines to the pid and is never a mismatch. (Observed directly on this machine's installed Claude Code version; not claimed for every version or platform.) |
| `~/.claude/history.jsonl` and others | Unused in the MVP |

**Timing (measured 2026-07-25, Claude Code 2.1.219).** The session-body and
live-state files do not appear together: `sessions/<pid>.json` is written at
**startup**, while the session's `<uuid>.jsonl` is only created at its
**first recorded activity** — a turn, a slash command, a `/rename`. An
untouched session therefore has an id and no history file at all,
indefinitely (observed: a Worker sitting at its prompt for minutes with no
jsonl anywhere).

That is why id discovery for a freshly-spawned session (emporium brigade
Workers) matches `sessions/<pid>.json` by the pid banto itself spawned, and
falls back to scanning session files only when the direct child isn't
`claude` itself. Waiting on the jsonl alone deadlocks: an unidentified Worker
is invisible to the relay engine, so it can never be nudged into the first
turn that would create the very file discovery is waiting for.

**A hosted Claude pane follows its process to another session id.** `/clear`, `/branch`
and an in-pane `/resume` move a running `claude` to a different session id while its pid
stays, and its live file starts naming the new id (auto-compaction does not: 2.1.318 and
later compact in place, same file and id). Each tick banto reads, once for the whole tick,
the roster and the live files, and for every hosted Claude pane whose own process
(its pid, or the nearest `claude` below it) reports an id other than its key: a brigade
member is renamed and its row moved (`MemberSessionForked`, the name the event keeps in
the record/replay format and the pane log); any other pane is renamed with no store write
(`PaneSessionMoved`). Without it the pane would read unknown (no live file names its key),
the quit confirmation would count it, and its next resume would open the conversation it
left. A move onto an id **another pane already holds** (an in-pane `/resume` of a session
open elsewhere) changes nothing, the store included, since renaming would put two panes
on one key and writing it would resume the conversation twice (invariant 4); the status
line says so once per pane and id. "Already holds" covers a pane being opened and another
member's row whose pane is closed (`SetMemberSession` moves a session id between rows); it
covers a member whose own pane is gone too, since that write would take the id as well. The
refusal is not final: the move is sent again every few ticks while the process still reports
the new id, so the pane is renamed once what held the conversation lets go (the open fails,
the other pane closes, the other row changes). A move is believed only after the same one has
held for two consecutive ticks (a live file missing or torn for one tick while a nested
`claude -p` runs must not rename the pane onto the nested session and back), and only from a
live file whose process is alive, a dead file naming the pane's own key included. A tick that
could not read every brigade's members names no move at all, member or solo: the missing
brigade could be where the pane belongs or the row that holds the id. A Codex pane has no
live file, so none of this reads it; a Codex *member* is followed another way, next.

**A hosted Codex member follows its pane to another thread, from what its hook recorded.**
Codex switches thread inside one process, same pid, with `/new`, `/clear`, `/fork` and an
in-pane `/resume` (measured on Codex 0.169.0, whose log database attributes the new thread
to that pid). The SessionStart hook then fires once, at the next typed turn, with the new
thread's `session_id`, and `banto _hook` records it in the member row's
`briefed_session_id` and `briefed_at`. When that id is not the row's `session_id` and was
recorded at or after the moment the pane's process was spawned (the column is never cleared,
so an older value is a previous process's) the gather proposes the same `MemberSessionForked`
as for Claude, through the same watch: believed after two ticks, sent again while the core
refuses it, held ids refused as above (another member's row, a pane, an open in flight),
nothing changed and the store unwritten. The hook's word alone is not proof, so two more
things must be confirmed first: the newest row of the new thread in `logs_2.sqlite` names the
pane's own child pid, with the start-time check that guards against a recycled pid
(`codex_liveness::is_thread_owned_by`), and the new thread is a listed Codex session. The
listing is the only guard against a sub-agent thread of the same process: such a thread may
run the hook and its log rows would name the same pid, but neither has been observed (a
read-only count on the development machine found eight recorded hook rows, none naming a
sub-agent thread, while most of its threads were sub-agent threads). The guard rests on the
provider recognising the sub-agent `source` shape, so a Codex release that changed that
shape would let a pane be re-pointed onto a sub-agent's thread: the wrong identity, though
never a double open. An unconfirmed change moves nothing and is told once per stretch, after
thirty ticks, because neither the log row nor the reload that lists the new rollout has been
timed against the hook and a notice about a thread that is confirmed seconds later would read
as a verdict (`<member> of "<brigade>": Codex switched to session <id>, which banto cannot yet
tie to this pane (it is not a listed Codex session | Codex's log does not show this pane's
process writing it); not following it`); once it is confirmed the pane moves with no word.
The count is kept across a tick that could not read the roster, so such a tick neither
restarts it nor lets the notice be said twice. A move already admitted is not checked against the log
again while the core refuses it. Which command switched the thread (`source`) is neither
stored nor read; it is not needed to follow the pane.

Consequences, none repaired by banto:
- A brigade is named by its Director's current session title, so after a Director's `/new` it
  is named by the new thread's title.
- The old thread reads as running while the process lives, since its newest log row still
  names that pid, so banto refuses to open it in another pane. That fails safe.
- `/new` in a git working directory can put the new thread in a worktree, and staging takes
  the Director row's cwd for fresh Workers and the Goinkyo, so those start in the new
  thread's directory.
- Between the command and the next typed turn nothing says the pane moved: the hook has not
  fired. That gap is benign, since a nudge that arrives in it becomes the new thread's first
  turn, which fires the hook.
- **Not covered:** a solo Codex pane. No hook runs in it and it has no row to record the
  change in, so it keeps the key of the thread it was opened on.

Note: the format is undocumented and subject to change. Defend with **lenient
parsing** (ignore unknown records/fields, skip broken lines) plus tests against
synthetic fixtures. **Never bring real session data into the repository.**

## Codex data sources (observed 2026-07-26, this machine's installed Codex CLI)

Nothing like Claude Code's layout: no `projects/`, no per-session `.jsonl`
directory tree banto walks itself. Discovery reads a sqlite table and a name
index; the behavior below is from banto's implementation unless marked observed.

| Source | Content |
|---|---|
| `$CODEX_HOME` (else `~/.codex`)`/state_5.sqlite`, `threads` table | One row per session. Columns banto reads: `id`, `title`, `cwd`, `rollout_path`, `first_user_message`, `updated_at_ms`, `archived`, `source`, and, when present, `history_mode` and `name`. The filename (`state_5.sqlite`) is what this machine's installed version uses; a future Codex CLI could rename it |
| `$CODEX_HOME/session_index.jsonl` | Legacy names used by discovery: for each id, the last valid physical record with a nonblank `thread_name`, trimmed; `updated_at` does not choose the winner. Malformed, invalid UTF-8 and over-1 MiB lines are skipped; a valid final line need not end in a newline. The limit includes the newline when present. Synthetic tests cover these choices; the ordering agrees with the batch reader in Codex source tag `rust-v0.169.0`, not an observation of the installed binary |
| `threads.rollout_path` | The session transcript file itself, under a `sessions/` tree whose internal (date-partitioned) layout banto does not rely on — the path comes from the column directly, never from walking the tree |
| `threads.cwd` | Carries a Windows extended-length path prefix (`\\?\`) that a rollout file's own recorded cwd does not — normalized once, in `provider::codex`, at the point this becomes `SessionMeta.cwd`. It is also the *resolved* path in the on-disk letter case (measured, Codex 0.169.0), so tying a freshly started pane to its thread compares the row's raw `cwd` column (the normalization above is for `SessionMeta.cwd` only; the comparison writes the verbatim prefixes plainly itself) with the **spellings of the spawn directory** (`file_identity::DirectorySpellings`: the typed spelling and its `canonicalize`d form, verbatim `\\?\` and `\\?\UNC\` written plainly, letter case ignored only on a volume probed to fold it), never with `==` and never by opening the reported path: the spellings are measured once, on the directory banto has just spawned in, and a reported path (a transcript cwd, a registry key) is only text, because opening one on a dead share blocked the UI for 21 s (measured). The Claude live file and transcript head are matched the same way — Claude records a symlink's target in the case typed — and so is the directory-trust key check. Not covered by spellings: a path only partly resolved, a bind mount or a hard-linked directory, a short (`PROGRA~1`) name; none has been seen reported |
| `threads.updated_at_ms` | Milliseconds since the Unix epoch, application-reported by Codex — not a filesystem mtime the way Claude Code's is. `SessionMeta.mtime` says so |
| `threads.source` | Who started the thread. Measured (Codex 0.147 and 0.166–0.167.1): an ordinary session is plain text — `cli`, or `exec` for `codex exec` — while Codex's own automatic-review sub-thread of a session (title `Guardian review`, model `codex-auto-review`, one appearing beside every launch or resume) is a JSON object in the same TEXT column, `{"subagent":{"other":"guardian"}}`. `provider::codex` **does not list** a row whose `source` parses as a JSON object with a `subagent` key — in both `discover` and `find_new_sessions`, so no list, no Worker discovery and no liveness decoration can take one for a session. Everything else stays listed: plain text of any value (including ones never seen), empty, an object without that key, unparsable text, a non-text value, text that is not valid UTF-8, and a schema with no `source` column at all — only a positively recognised sub-agent is hidden, since hiding a real session costs more than showing a stray thread. Decided by `source`, never by `threads.thread_source` (newer, nullable, its value for the same thread changed between those versions) and never by title. Anything banto keys by such a thread's id (pins, groups, archive marks) simply no longer matches a listed row |
| `$CODEX_HOME/logs_2.sqlite`, `logs` table | Process liveness (the Codex-side double-resume guard, `codex_liveness::is_thread_alive`), fresh solo Codex attribution during discovery, and the check that a Codex member's new thread is its pane's own (`codex_liveness::is_thread_owned_by`, under "A hosted Codex member follows its pane"). Real schema, read from a real, live `~/.codex/logs_2.sqlite` on this machine (2026-07-27): `id, ts, ts_nanos, level, target, thread_id, process_uuid, ...`, with `CREATE INDEX idx_logs_thread_id_ts ON logs(thread_id, ts DESC, ts_nanos DESC, id DESC)` — the newest row per `thread_id` is exactly what that index is for |
| `logs.process_uuid` | `pid:<PID>:<suffix>`. Confirmed against that same real database: the newest row's pid for the session actually running matched a real, live process (cross-checked via `Win32_Process`); three finished sessions' newest rows named three dead pids |
| `logs.ts` | Unix **seconds** (confirmed by comparing a real row's value against the current clock — not milliseconds, unlike `threads.updated_at_ms`). Compared against `sysinfo::Process::start_time()` (also unix seconds, and available on every platform `sysinfo` supports — unlike Claude's Linux/WSL-only `/proc` ticks comparison) for the pid-recycling guard: a process that started strictly after this log row was written cannot be the one that wrote it |

**Reading a database Codex itself may be writing (measured directly against
both `state_5.sqlite` and, independently, `logs_2.sqlite` — including a read
against the real, live `logs_2.sqlite` on this machine while it was warm —
rather than assuming one database's answer transferred to the other;
rusqlite 0.40.1 bundled; the workspace has since moved to 0.43.0 and these were
not measured again).** Two open forms,
both able to read correctly, neither always safe alone:
- `mode=ro` is always correct — it sees every committed row, including a
  writer's in-flight commits — and on its own writes nothing, but opening it
  against a **cold** database (no `-wal`/`-shm` sidecars yet) creates those
  sidecars on first touch: a write into a directory banto promises never to
  write to.
- `immutable=1` never creates a sidecar, but read against an **actively
  written** database it can silently return a stale or incomplete snapshot —
  wrong, not just old.

The resolution: stat for the `-wal` sidecar first. Present -> `mode=ro`
(warm, correct, no new sidecar since one already exists). Absent ->
`immutable=1` (cold, correct, no sidecar created). This is correct in every
case and zero-write in every case but one: **crash residue** — `-wal`
present, its `-shm` sidecar absent (e.g. Codex was killed mid-write) — where
`mode=ro` recreates a fresh `-shm` on that first read, a single ~32KB write.
It is SQLite's own coordination index, not banto's data, and Codex's own
next run would create it regardless, but it is a write, so the README's
read-only section names it rather than smoothing it over.

One more edge, benign: a **TOCTOU** gap between the stat and the open — a
database that was cold a moment ago gets a writer between the two, and this
approach opens it `immutable=1` anyway, returning the pre-write snapshot
rather than an error. Stale for one poll cycle, not wrong, and
self-correcting the next time discovery stats and finds `-wal` now present.

Note: like Claude Code's format, this is undocumented and can change between
Codex CLI versions. Same defense: **lenient parsing** (a malformed row is
skipped, not fatal) plus synthetic-fixture tests. **Never bring a real
`~/.codex` database into the repository.**

Each discovery reads the whole name index and keeps the last usable name for
each distinct id in memory. The per-line bound limits a single allocation,
not total scan time or the number of names retained; both grow with the index.
For a legacy row (including a missing or unrecognized `history_mode`), a
nonblank `threads.title` distinct from the trimmed first user message wins;
otherwise an indexed name wins, followed by the original database title. For
`paginated`, banto uses the trimmed nonblank `threads.name`, then the trimmed
nonblank first user message, and the session has no title if neither exists (the
list then shows `(no title)`, never the id; a sentence that must say which session
it means uses the first eight characters of the id); it does not
use an older title or index name. The first-message fallback is banto's display
choice. An unreadable or absent index leaves the other fallbacks in use, and a
read error partway through leaves the names already read in use. The mode-based
name selection is guided by the list reader in Codex source tag `rust-v0.169.0`
and exercised with synthetic databases; the full cause of any observed missing
session remains unverified.

**Live-reload watch:** `crate::watch` watches `CodexHome::rollout_dir`
(`<codex_home>/sessions/`, recursively) so a new session's rollout file
appearing triggers the same debounced reload a Claude Code change does. It also
watches an existing Codex home non-recursively for create, modify and remove
events naming exactly `session_index.jsonl`, including creation and replacement.
Unrelated paths, including sqlite and log files, do not trigger reloads through
this home watch, and no access event triggers one under any watched root (see the
`notify` watch note below). A home missing at startup is not watched later;
failure to register the optional home watch leaves the other watches running.
Synthetic watcher tests cover index creation and replacement; they do not prove
what events an installed Codex emits for a rename. Measured against a synthetic
WAL-mode database shaped like `state_5.sqlite`: a write never touches the
main file's own mtime (everything lands in its `-wal`/`-shm` sidecars), and a
running session writes somewhere in `$CODEX_HOME` on every turn —
`logs_2.sqlite` on every log line — so an unfiltered directory watch would
fire far more often than the rollout tree's one event per turn, across
database writes that do not require a session-list reload.

**Busy/idle detection** (the relay engine's Codex-side signal —
`crate::codex_activity`; Claude Code publishes its own `status: busy` in
`sessions/<pid>.json`, which Codex has no equivalent of): no source above
records "is this session mid-turn right now" directly, and two timing-based
readings of `logs_2.sqlite`/the rollout file were tried and measured unsound
before landing on a third. Rollout mtime stayed pinned at its first-write
timestamp for an entire generation (file size grew 18KB -> 75KB across about
a minute of active writing; the reported mtime never moved). A
`logs_2.sqlite`-write-staleness threshold (120 seconds idle) was checked
against three real sessions' own `task_started`/`task_complete` markers as
ground truth and found wrong outright: the largest genuinely-within-a-turn
gap measured was 135 seconds, the smallest genuinely-between-turns gap was 1
second — those two distributions overlap completely, so no fixed threshold
can separate them. What is sound: tailing the rollout `.jsonl` itself for its
own `task_started`/`task_complete` event markers, a state read rather than a
clock — paired 1:1 with no exceptions across all 9 turns observed. The tail
window grows (`tail_turn_marker`/`TAIL_MAX_BYTES`) rather than staying fixed,
since a `task_complete` record was observed re-embedding the turn's full
final message on one line north of 11KB — a small fixed tail can land
entirely inside that one line and misreport idle right when the answer
matters most.

**What the markers mean, and where the signal stops.** The same tail is what the
emporium's "is it idle?" question asks of a hosted Codex session (see "The emporium:
hosted panes" below). A started turn is `task_started` (alias `turn_started`); a
turn that ended is `task_complete` (alias `turn_complete`) or `turn_aborted` (an
interrupt, a replaced turn, an ended review, a budget stop); the last such record in
the tail decides (a start after an abort is mid-turn again; what follows a
`replaced` abort is not among the facts below, so nothing is assumed about it), and
no marker at all is "unknown", never "idle". The relay's Codex-side reading is the
same function, so an interrupted Codex member now counts as idle for nudging too;
before, it read as mid-turn until its next turn. *Read in the Codex source at tag
`rust-v0.168.0` (not measured here):* all three are written to the rollout in both
of Codex's history modes; an errored turn ends in a `task_complete` that carries an
`error`; the requests that block a turn on the operator (approvals, questions,
elicitations) are never written to it; and a process that dies mid-turn leaves a
`task_started` with no end. **Known limit of the rollout:** Codex records nothing
about a command it left running after the turn ended. *Read in the same source:* a
background terminal survives the end of the turn and is stopped only by `/stop` or
at session shutdown, its exit is not durable in the legacy history mode, and nothing
re-invokes the model when it ends. *Measured 2026-11-13 on this machine's installed
Codex (`codex-cli 0.168.0`):* a command left running stayed alive for 108 s after
`task_complete`, with no rollout or sqlite change and no re-invocation at its end.
Read from the rollout alone, such a session reads as idle.

**Limitation, read from the code and not observed:** a Codex process that dies inside
a turn leaves `task_started` with no end in its rollout. While no process runs on that
session nothing reads the stale marker: the pane's screen is gone (`update_pty_exited`),
so the relay's gather skips the member and `mail_pending` holds no bell for it, and
`brigade_status` checks that the thread is alive first and says `not running`. It
bites once a process runs on that session again (an in-place relaunch, or a
re-stage) and until that session's next turn ends: `is_thread_idle` then reads the
rollout alone, so the relay reads the member as busy and never nudges it,
`brigade_status` says `busy (turn in progress)`, and its unread mail holds the
brigade-quiet bell (`mail_pending`: mail the relay is still going to deliver does
not count as the brigade waiting on the operator). Not seen: on this machine, a count
of 773 Codex turns on 2026-11-19 found none cut off, so the consequences above
follow from how the readers are written and have not happened.

**The pane's own report (OSC 7501).** The Codex TUI announces its lifecycle state in
its terminal output, and banto reads that announcement. The format is the Program
Status Protocol, a published protocol and not Codex's own: `ESC ] 7501 ;
state=<idle|working|blocked|done|error>:app=codex[:kind=<permission|question|auth>]
ST` (ST is `ESC \` or BEL; spec
<https://www.superlogical.com/rex/docs/build/program-status>, proposed by Mitchell
Hashimoto in <https://mitchellh.com/writing/program-status-osc7501>; it also has
`id=` sub-records, `progress`, `title`, `msg` and a `?` feature query). How it is
read: the pane's `vt100` parser hands every OSC it does not implement to
`Callbacks::unhandled_osc` once the sequence is complete, whichever chunks it
arrived in; `banto_core::program_state::parse_osc` reads the one it cares about (at
most 4096 bytes; an unknown state, a missing `state=` or the `?` form is not a
report, except for the cut-short case below; unknown keys are ignored). The terminal
bytes the parser sees are untouched, and the report arrives inside
`Event::PtyOutput`, an event that already exists, so it is recorded and replayed
with everything else. Only the **root record** is kept; a report naming a sub-record
(`id=`) is parsed and dropped, and the `?` query is **not answered**. `clear`
removes the pane's report, which sends it back to the rollout rule. It is held per
process (a new process starts with none) and read only for a pane known to be Codex
*now*: the product is read from the current session list row and from the relay's
current facts about its member, each time it is asked, and never kept. If the two
both speak and disagree the pane is not known to be any product, and neither is a
pane they both leave silent; for such a pane the rollout decides, as for one that
never reported, and nothing is laid over the list (what the pane said is kept and
counts again if it becomes known to be Codex). A pane of another product is never
read this way. Why (found in review): a remembered "is Codex" could be up to a tick
stale after a list reload and let an old report decide. Two parser details. The
terminal parser keeps the sequence number and fifteen more `;`-separated parameters,
so text after the fifteenth `;` of a payload never arrives (a conforming report has
no `;` outside `id` and unknown keys; Codex writes `state` first). A payload that
fills every parameter the parser keeps, in which no usable `state=` arrived and that
is not a `?` query, is taken as possibly cut short and ends the pane's reported
state as `state=clear` does (the rollout rule decides until the next report), unless
`id=` arrived (then it was about a sub-record and the root is untouched). Why: a
report that may have been cut could be the one that ended a working or blocked
state, so the reader closes to the previous rule when unsure rather than keep
believing the old state. A sequence cut short by CAN after a complete state still
counts, by the parser's own behaviour. Cost: processing output does the list-overlay
work only when that pane's reported state changed in that chunk.

What the report is worth. *Read in the Codex source at tag `rust-v0.168.0`
(`tui/src/terminal_program_status.rs`, `chatwidget/status_surfaces.rs`,
`chatwidget/turn_runtime.rs`, `app.rs`):* it is written when the TUI's lifecycle
state changes (only then) and no setting turns it off; `state=clear` goes out when
the TUI exits or is suspended. `blocked` is an approval, question or verification
prompt on screen (kind permission, question or auth). `working` is a turn running or
pending, **background terminals of the session still running**, a goal active after
a turn, and also its MCP servers starting — which is the `working` then `idle` a
pane shows at start-up. `done` and `error` follow a completed or failed turn and
revert to `idle` only when the operator interacts with the pane (a key, a non-empty
paste, a non-motion mouse event; focus reports, resize and mouse motion do not), so
a pane can sit in `done` for good, and nothing in the stream tells who produced the
input: a host's own writes acknowledge it the same way. An interrupt goes straight
to `idle`. A resumed thread starts `idle` (replayed history never produces `done`).
*Measured 2026-11-13 on this machine (`codex-cli 0.168.0`):* the sequences arrive in
`PtyOutput` chunks, so ConPTY passes them through, and over six turns the `working`,
`done` and `idle` transitions led or matched the rollout-based sample by at most
about a second. **Not yet observed on a real session:** `blocked`, and `working` for
work left running after a turn.

**Limits of the report.** It describes the thread the TUI *displays*: a TUI showing
another thread than the member's would mislead, and nothing in the stream says
which. Sub-records are dropped, so sub-agent activity is still not tracked (a Codex
parent's turn ends without waiting for its children). The `?` query is not answered;
that is the one thing that would make Claude Code report over the same protocol
(from the 2.1.323 bundle, read and not run; see the decision entry's "Not done").

**Directory trust** (`crate::directory_trust`, advisory-only, read-only): banto
reads Claude Code's own record of whether it has been told to trust a directory
(the agent's `.claude.json` — `~/.claude.json`, or inside `$CLAUDE_CONFIG_DIR` when that is
set, read from banto's own environment whatever `--claude-home` says — its
`.projects[<path>].hasTrustDialogAccepted`, keyed by whatever
exact string a past launch happened to pass as cwd, no normalization — the same
real directory was found stored under both backslash and forward-slash forms
disagreeing with each other). It **gates nothing**: no keystroke is typed or held
on its word. It exists to explain a silence: a Claude Worker parked on that prompt
starts nothing, is discovered by nothing, and would otherwise sit there saying
nothing at all, so the emporium's discovery poll says so once in the status line. It
fires only on a recorded refusal, not on the absence of a record, because Claude
writes an explicit `false` when an operator declines — treating "never seen this
directory" as a refusal would have meant a warning on every directory opened for the
first time.

It used to be the gate on the first line banto typed into a Codex Worker (Codex's
own `config.toml` record) and into a Goinkyo (this one), and it was the wrong
witness for both: Claude never records trust for the home directory, Codex was seen
to write no trust key outside a git repository (so an already-trusted pane waited
for ever), and a stale `true` typed the line into a screen that was not a prompt.
That first line is now a command-line argument, which waits for nothing, so
no registry gates it — see "Brigade" below.

## The `agents` setting

`Config.agents` (a plain string, default `""`) selects which agent products
banto discovers sessions for: `"all"` — also what an absent or empty string
means — or a comma-separated list of product names (`claude`, `codex`).
`banto_core::config::resolve_agents` resolves it into a `ResolvedAgents`
(`enabled: BTreeSet<AgentKind>`); `"all"` means every product this build currently
supports (`AgentKind::ALL`), not a wildcard reserved for products that don't exist
yet. A name that is not a product (`"claude,made-up"`, and an empty entry such as
`"claude,"`) is refused when the file is read, like any value a key does not take
("A config file that is there must be usable", under Brigade), so the setting never
quietly becomes `all`. Case and surrounding spaces do not matter, and `""` stays
valid: it is documented as `all`. `resolve_agents` itself stays total for a `Config`
built in code, where an unrecognised name is dropped and a setting with none left
resolves to `all` rather than to an empty set that would discover nothing.

**Startup notices.** What banto has to say at startup that is not a refusal (the
Codex hook-trust notice, see "Brigade", formation gate 3; what startup found about
the database and the executable; the config's legacy `[brigade]` keys, see "Decision
(2026-11-23): per-product settings live in product tables") is computed by the shell and handed to the core as
one event (`Event::StartupNotices`; nothing is sent when there is none). The core
shows them on the status line one after the other, each for the status line's
normal duration, the next taking the line when it becomes free, a notice waiting
rather than replacing some other status already showing; they block no input. The
`list` subcommand has no status line and computes none. A config value banto cannot
use is not one of them: it stops the start.

**Applies at discovery, not display — deliberately breaking precedent.**
Every other row filter in this codebase (`App::show_agents`, the
archive/reveal filter) filters rows already read off disk.
`enabled_agents` instead gates which `SessionProvider` runs at all, inside
`session::discover_all` — the one place both providers' `discover()` calls
live. A disabled product's provider is never constructed, let alone called:
an operator who has switched Codex off gets banto never touching
`state_5.sqlite`, not banto reading it and discarding the result — the same
read-only discipline this file's Codex section had to earn a documented
exception for in the first place.

**The empty-list case:** a valid, non-restricting-looking setting (e.g.
`agents = "codex"` on a machine with no Codex sessions yet) can legitimately
discover zero rows, which looks identical to a genuinely empty machine.
`App::restricted_agents_label` (set once at startup via
`App::with_enabled_agents`, never re-filtered) lets
`banto_tui::view::render_list`'s existing empty-list placeholder say why —
`"No sessions found (agents = Codex)."` instead of the bare default — only
when `total_len() == 0`; a search query narrowing an otherwise-populated
list to nothing keeps its own unrelated "No matching sessions." message.

## Module layout

Four crates, split along the TEA / sans-IO boundary
(`docs/DISCIPLINE.md`) — `banto-core` is UI-free *and* I/O-free; the
provider/status/store/config modules once sketched here as
`banto-core` submodules live in `banto-io`, not there:

```
crates/
├─ banto-core/          # pure: Event -> State + Cmd (TEA/sans-IO), no I/O — app/engine/model/status/screen/program_state/codex_model (a family word → a Codex slug)/search/replay
├─ banto-io/            # the outside world: everything that touches a filesystem, spawns a process, or talks to sqlite
│  ├─ provider/         # SessionProvider trait + claude_code impl (JSONL) + codex impl (sqlite)
│  ├─ status/           # live state (sessions/<pid>.json + PID liveness) — Claude Code only so far
│  ├─ store/            # rusqlite: groups/pins/archived, brigades, UI preferences; migrations, and backup.rs (the copy taken before one)
│  ├─ watch/            # filesystem watching (notify) for live TUI updates — `LiveWatch` (debounced reload trigger) + the raw change source
│  ├─ data_dir.rs       # banto's own data directory (default `dirs::data_local_dir()/banto`, or the one the operator names): where each working file lives, the database included, and the sweep of ended members' files
│  ├─ instance_lock.rs  # the exclusive lock beside the database that keeps a second banto UI off it, and its pid sidecar
│  ├─ file_identity.rs  # which directory or file a path leads to by the filesystem's own identity: the agent-home check, and the executable a UI resolved at start
│  ├─ claude_home.rs    # the Claude Code home root + its projects/sessions subdirs
│  ├─ codex_home.rs     # the Codex home root + its threads/logs db paths and rollout tree
│  ├─ codex_catalog.rs  # the model catalog compiled into the installed Codex: `codex debug models --bundled` behind a trait, bounded by a timeout
│  ├─ pty.rs            # PTY host abstraction (portable-pty)
│  └─ config.rs         # config.toml: loading it, and where it is looked for (--config/BANTO_CONFIG/XDG/~/.config/dirs::config_dir)
├─ banto-tui/           # rendering from &State (ratatui, no terminal backend) — view (session list, summary), paint (vt100 screen → buffer cells), render_modal, strip (the title status of every tile; the message rows of a collapsed one), hints, text
└─ banto/               # bin: clap subcommands (banto, banto _mcp, banto _hook, banto list, ...), the one UI's event loop and executors
   ├─ main.rs           # clap CLI and dispatch
   ├─ exe.rs            # the banto executable, resolved once at UI start with its file identity, and re-checked at each member open
   ├─ build_info.rs     # what `banto --version` prints: package version, build commit, database schema
   ├─ single_instance.rs # the claim `main`'s UI arm makes on the database before opening the store, and what a refusal or an unchecked claim says
   ├─ startup.rs        # where config, database, data dir and the agent homes are (and what a child is handed)
   ├─ session.rs        # discovery + activity classification into list rows, and the store loaders the list needs (pins, groups, archive, hidden members, Directors)
   ├─ launch.rs         # how an agent is started: AgentLaunch argv per product (`SessionStart`: a resume carries no model or effort, a creation may), CodexBrigade's `-c` overrides, [agent_binaries] selection, OpenContext, and `is_live` — the double-resume guard
   ├─ embedded/         # the UI: event loop + executors (emporium.rs), per-pane PTY handling, crossterm conversion, paste synthesis
   ├─ mcp.rs            # `banto _mcp`, the brigade mediation server
   ├─ hook.rs           # `banto _hook`, Codex's SessionStart hook (with briefing.rs, the shared role-briefing renderer)
   └─ codex_trust.rs    # the argv of the one-time approval pane for banto's own Codex hook
```

**The store's schema** is versioned by `PRAGMA user_version`; `store/migrations.rs`
holds one script per version (21 today) and the UI's open applies what is pending,
under the write lock, after a copy of the database (see "Upgrading banto"). An older
build cannot open a database a newer one has migrated: it reports `unsupported database
schema version <n>` rather than guess, with the way out in the same line. v17 dropped `panes`, the map of a session to
its external-terminal pane, which nothing records or reads once banto opens sessions
only in its own panes; any rows went with it. v19 dropped `session_lineage`, the
child → parent links of auto-compaction continuations: Claude Code 2.1.318 and later
compacts in place, in the same file under the same session id, so there is no
continuation to link, and the list no longer hides "superseded" ancestors, so after the
upgrade the ancestors of compactions made before 2.1.318 show in the ordinary list
beside their continuations (the migration took `banto.db.before-v19` first, which still
holds the links). v20 added `brigade_members.consult_title` (nullable; the title the
Director gave a consultation, on the Goinkyo's own row so a dismissal takes it along;
NULL is "no title", which is every consultation filed before v20) and the
`consultations` table (`session_id` primary key, `title`, `ended_at_ms`), where the
dismissal's transaction copies the title before it deletes the row ("Ending a
consultation"). v21 added `brigade_messages.interrupt` (INTEGER NOT NULL DEFAULT 0;
a Director's `interrupt_worker` request, 0 for every message before v21) and
`brigade_messages.interrupt_outcome` (nullable TEXT; NULL until the UI decides, and
non-NULL also means taken; the Worker's `_mcp` later writes over it what its gate
did; "Interrupting a Worker's turn" under "Auto-relay"), with a
partial index on the undecided requests, which the UI looks up every tick. v18 added
`brigade_members.joined_after_id`, the highest message id that existed when the
member joined (0 for a member that joined before v18, which means no bound; it lives
on the member's own row, so a dismissed member's value goes with it, and a migration
that rebuilds `brigade_members` must copy it), and, on `brigades`, `request_text`,
`request_seq` and `request_at_ms`, a Director's open decision request (NULL, 0 and NULL
are "none"; `request_text` holds the constant `open` while one is open; one per
brigade, on `brigades` so that disbanding deletes it; `request_decision`, "Decision
(2026-11-15)"). v24 added `brigades.request_question` (nullable TEXT; the question a
Director attached to its open request, with that column's lifetime: set by the
request, cleared by the answer, deleted with the brigade; NULL is "no question", which
is every request made before v24) and the `brigade_progress` table (one row per
brigade: `stage`, `tasks` as JSON text and `off_plan`, a column kept and no longer read since
2026-11-30 (a write sets it to `'[]'`), `seq` counting the writes,
`updated_at_ms`), deleted with its brigade and left alone when a Worker is dismissed
("Decision (2026-11-26)").

## The emporium: hosted panes

Introduced by the 2026-07-22 architecture decision above; since the 2026-11-13
decision it is the whole UI, not a mode of it. `banto` with no subcommand opens
a persistent left sidebar (the session list, the chōba) plus a right pane
hosting the selected session **embedded** — the child's PTY is spawned and read
by banto itself (`portable-pty-psmux`), its output parsed with a VT emulator
(`vt100`) into a `Screen` the core owns, and rendered into a ratatui pane.
banto itself is the terminal the session's output paints into: no session is
handed banto's own terminal, and none is opened in a pane or tab banto does not
render.

The sidebar's list state is `App`, drawn by the `view` renderers
(`banto_tui`); its modals go through `render_modal`. `main` dispatches a bare
`banto` to the UI's entry point and the other subcommands (`list`, `versions`,
`_mcp`, `_hook`, …) to theirs.

**Architecture.** The emporium's event loop is a thin shell around
`engine::update` (`crates/banto-core/src/engine.rs`) — see the TEA / sans-IO
discipline (`docs/DISCIPLINE.md`), formalized 2026-07-24. The shell gathers
facts about the outside world into `Event`s, calls the pure `update`, and
executes the `Cmd`s it returns (process spawning, PTY I/O, store reads/writes);
none of the *decisions* live in the shell. `BANTO_RECORD_EVENTS=<path>`
captures every `Event` fed into `update` as a replay stream (`docs/DISCIPLINE.md`
§8) — a captured file contains real session content (keystrokes, pasted text,
PTY output, the first line of each live member's newest brigade messages, which
the relay `Tick` carries for the collapsed tiles) and must never be committed. (A
Tick also carries each brigade's open decision request as its sequence number alone:
no agent-written text.)

`BANTO_INPUT_LOG=<file>` is a lighter diagnostic of the same kind, for
"what did the terminal hand banto, and what did banto make of it". When the
variable is set (to a path), the UI opens that file once at startup — created
if missing, appended to, never truncated or rotated; an open that fails just
leaves the log off — and writes one line per entry, `<unix ms> emporium:
<message>`, synchronously on the UI's own thread. Per raw terminal event it logs
the event as crossterm delivered it — a key as its code, kind and modifiers (so
every typed character is in the file), a mouse event as its kind and cell, a
paste as its length only, never its text, a resize as its size, window focus
gained or lost — and, for a key, a mouse event or a paste, a second line with
what banto converted it into; and, when a run of keys is joined into a paste
(the Windows console never reports pastes as pastes), its length and the number
of Enters. What a child prints and the brigade messages are never written. The path comes only from the variable; there
is no config key or flag. Nothing in banto reads the file back, and the pure
core never sees it (`docs/DISCIPLINE.md` §6.2). **It holds the operator's real
keystrokes: it must never be committed.**

`BANTO_BELL_LOG=<file>` answers "why did it ring?". When the variable is set (to a
path), the UI opens that file once at startup, created if missing, appended to,
never truncated or rotated, and appends one line for each bell banto executes,
`<unix ms> emporium: bell +<ms since the run started>ms cause=<cause> event=<event
variant> <written|failed=<error kind>>`. An open that fails leaves the log off and a
failed write is ignored, so a diagnostic never breaks the run; unset, no file is
opened and no work is done. The `+ms` shares its zero with the offsets of
`BANTO_RECORD_EVENTS`, so a line can be set beside a recording. `event` is the name
of the `Event` variant whose update produced the ring and nothing else of it;
`written` or `failed=<kind>` is the outcome of the write to the terminal. The cause
names the decision that rang and what it was about, as ids and counts only, never
session text, message text or screen content: `quiet_focused` (brigade, Director: a
quiet fire with the Director's pane focused and the "bell always" switch on, the one
ring that leaves no mark), `quiet_recorded` (brigade, Director), `request` (brigade, Director: a Director's
decision request rang, in the same two forms as a quiet fire; it is the cause that
leaves no mark when the operator is in the Director's pane with F4 on),
`pane_quiet_recorded` (pane, others: a session in no brigade went quiet) and
`pane_quiet_focused` (pane: the same with its pane focused and the switch on, no
mark), `staged_pane_bell`
(pane, others: a staged pane's BEL), `staged_pane_wait` (pane, others),
`list_row_waiting` (session, others: a list row that began Waiting and is on no
tile), `off_stage_pane_bell` (pane, others: a BEL from a session in no brigade that
is not on stage), `off_stage_member_bell` and `off_stage_member_wait` (member, brigade,
others); where several waits gained a place in the same update the cause names one
and `others` counts the rest. A ring the cooldown swallowed is never a bell and is
not logged. The cause changes no decision: it is carried on `Cmd::RingHostBell` for
this log and the shell writes the same single BEL whatever it says. Ids in a cause
are rendered for logging: a new plain session's placeholder key appears as
`new::<n>` without its working directory, a member's placeholder
(`new-worker::<brigade>::<token>`) as it is, and in any other key control characters
and whitespace are replaced by `_` and the id is bounded in length (80 characters).
The path is opened and written on the UI thread like the other diagnostic logs, so
it should name a regular file: a FIFO with no reader would block the event loop. The
path comes only from the variable. *Why it exists:* three days of answering "why did
it ring?" by inference were settled by the first line it wrote.

`<data dir>/logs/panes.log` is always on and needs no variable or key: the pane
lifecycle log, for "what happened to this pane?" after the fact. Only the UI
process appends to it. Each file begins with a `start` line, with the banto version,
the build commit (`crates/banto/build.rs`: the environment's `BANTO_BUILD_COMMIT` if set,
else git's, `unknown` when git cannot say),
`dirty=yes|no|unknown` right after it, the store's schema version and the UI's
process id. `dirty` says whether the sources the binary was built from — `crates/`,
`Cargo.toml` and `Cargo.lock` — differed from that commit when it was built: `yes` for
a tracked change or an untracked file there, `no` for neither, `unknown` when there is
no `.git` two levels above the crate or git failed. Ignored files and files outside
those sources (docs, CI) do not count. It exists because the operator builds his daily
banto from a working tree, where the commit alone names where the edits started. It
is recomputed whenever anything under those sources changes; a tracked file deleted
with nothing else changed is, on Windows, noticed one build late (measured on a
synthetic tree, cause not examined). After it, one line per Event or Cmd that
is written, `<unix ms> panes +<ms since start>ms <Kind> <name=value ...>`:
`Spawned`, `SpawnFailed` (a refusal word per refusal site and the OS error number,
never the error text), `PtyExited` (the exit code or signal, `asked=yes|no`, the
member, `was=idle|not_idle|background|unknown`, and `input_ago_ms=<n>|none`), `PtyOutputLost`, `PtyWriteDropped`, `Reaped` (a released handle and its
pid), `DiscoveryResult`, `MemberSessionForked` and `PaneSessionMoved` (a brigade member's
or a solo pane's own process now reports another session id; `held_by_row=yes|no`), `MembershipResolved` and
`MembershipRoster` (tokens, roles and session ids), `BrigadeFormed`, `WorkerAdded`,
`WorkerDismissed`, `ExitedWorkerDismissed`, `Disbanded`; and the Cmds `OpenEmbedded`
(with `replaced=yes` when it displaced a live handle under its key), `OpenCodexTrustPane`
(the same, with `pid`), `HangUpPty`, `KillPty` and
`RekeyPty` (with `handle=yes|no`), and the store intents that set,
clear or remove a member's session or row, or record an interrupt's outcome
(`Store intent=RecordInterruptOutcome`, with `outcome=`, and `why=` only on the folded
outcomes). Every Cmd line carries `by=<the Event that produced it>`.
Input, pane output, the bytes sent to a pane, ticks, quiescence samples and row loads
are never written, nor is any Event or Cmd not named here. A Goinkyo line,
`goinkyo brigade=<id> row=… director=… roster=… guard=… pane=… opening=…`, is written
per brigade only when its value changes; it is the same value the spawn decision of
that tick is made from (`banto_core::engine::decide_goinkyo`). When the brigade's
roster could not be read the line says `row=unread director=unknown` rather than
claiming either value. `was=` is what the pane's activity read as just before the
exit, by the reading the quit question and the tiles use (a Codex pane's own report
first, otherwise the shell's sample; `not_idle` covers both working and waiting on
the operator, which the reading does not tell apart, and `unknown` is nothing usable
read). `input_ago_ms=` is the time since the operator last
gave that pane a key or a paste, `none` when there is no such record (never typed
into, or the pane was unstaged first). Both are fixed words and an integer: they
answer "was it mid-turn when it died, and was someone typing" without any pane text.

Nothing in a line is operator or agent text. A line is built from fixed words,
numbers, flags and identifiers only: no pane bytes, keys, pasted text, message
bodies or glances, consultation text, titles, previews, display or brigade names,
working directories, argv or error messages. A test feeds each text-carrying Event
and Cmd a marker string and asserts that it reaches no line.

Bounds: a line is at most 300 bytes. A longer line is cut back to its last whole
field, so the fields that name the pane and its cause (`key=`, `by=`) come first and
are the last to go. At most 200 lines are written per minute; the rest are counted,
and one `suppressed count=<n>` line is written with the next line that is admitted.
A Goinkyo line held by the limit is counted once, however many ticks offer it again
unchanged before it is admitted. The file is rotated at 4 MiB to `panes.log.1`. Nothing is deleted first: the rename
replaces the previous generation, so at most two generations exist, and the `start`
line is written again at the top of the new file, and so is each brigade's current
Goinkyo line, on the next tick that offers it (the changed-only memory is reset by
a rotation), so a file can be read on its own. A rename the OS refuses (a reader
holds the file without delete sharing) changes nothing: the writer keeps appending
to the current file and tries the rotation again at the next line. Each line is one
unbuffered write on a handle kept open for the process. A write that fails is
ignored: the log never takes the UI down. Nothing per tick, chunk or key is written.
Nothing in banto reads the file.

**Layout.** A solo session fills the whole pane. A staged brigade (see
"Brigade" below) tiles Director left / Workers stacked down the right —
"master + stack". The proportions are the operator's to move with the left
mouse button, in three places: the sidebar's right edge (one width for the whole
emporium, 36 columns until moved), the edge between the Director and the stack
(per brigade, half the pane area until moved), and the bottom edge of a
stacked Worker's tile (per brigade, equal heights until moved). The stack's edge
is the two rows between neighbouring tiles — the upper tile's bottom border and
the lower tile's top border — except the cells the lower tile's title label is
drawn on, which stay the tile's own (a click there focuses it). Pressing on an
edge starts a drag; a yellow line previews where it would land, following the
pointer by the distance it has moved since the press (wherever on the edge it
was grabbed), and nothing is resized until the button is released, so a child
sees one new size per gesture, not one per mouse cell. `Esc`, another press, a window focus loss, a modal, or
a terminal resize cancels the drag and changes nothing. Each side keeps a
minimum (sidebar 16 columns, pane area 20, Director and stack 20 each, a
stacked tile 4 rows); a drag stops there, and a terminal too small for the
minimums gives up the preference rather than refusing to draw.
A Worker tile's title is its token, or `{name} ({token})` when its Director has
named it, e.g. ` impl (worker-2) ` (the token stays visible: the Director will
still sometimes say "worker-3" to the operator; a name may itself contain
parentheses — `impl (UI) (worker-2)` — the last parenthesised group is always the
token). The title goes through the one label function the
geometry uses, so the title's cells — the move handle, the resize exclusion, the
room the title-row buttons need — follow it by themselves: a long name takes the
buttons' room by the usual rule and a narrow tile clips the title as it always
did. The name reaches the emporium on the roster read at staging and on the
brigade facts the one-second tick carries (the brigade's list of named members,
every roster member whether or not it has a session id yet — a freshly spawned
Worker, the most common moment to name one, has no observation of its own, yet its
tile is on screen), so a name given from the Director's MCP process appears within
a tick with no restart; a brigade listed with no names clears them, one the tick
does not list keeps what the core holds. It is a label only: a
rename moves, resizes and collapses nothing and writes no layout — order, solo,
collapse and weights stay keyed by token. Statuses that name a member say its name
alone when it has one, in ASCII double quotes, else its bare token — quoted is a
name someone gave, unquoted a token (a name cannot contain `"`, so the quotes
cannot be broken): `relay: nudged "impl" of "banto開発" ← "docs": stage 2 is done`,
`worker "impl" exited — restarting`, `"impl", worker-3 of "A" and "docs" of "B"`.
One helper decides it, so no status can forget.
Worker tiles can be reordered within the stack (the master stays first): drag a
tile by its title label. From the press the tile's border and title are drawn
in yellow; once the pointer moves, its label follows the pointer (reversed
yellow, cut to the screen) and a yellow line shows the edge where the tile would
land, chosen by the pointer's row alone; the tile drops on release, and every
cue disappears on release and on every cancel. Or use
`Shift`+`Up`/`Down` after the prefix chord. The order of the tiles in a
brigade's stack changes only when the operator moves a tile: not by the brigade
leaving the stage and coming back, not by a restart, not by a pane exiting and
being relaunched, not by which pane happens to arrive first. It is decided in one
place, re-applied whenever the pane list is rebuilt or extended: first the
places the operator gave (a per-brigade preference by member token), then, for
members he never placed, the order they joined the brigade, then — for a member
the engine has not learned yet — the bottom. So a brigade nobody has rearranged
shows its Workers in the order they joined, the Goinkyo after whoever joined
before it, and a member that joins later (a Worker added, a consultation
started) goes to the bottom. The join order is the store's own: the roster is
read in the order the member rows were added (the table's `rowid`; no column of
its own), which is what survives a restart. Within a run the core records a
join where the membership is created — a Worker at `WorkerAdded`, the Goinkyo
when the tick that finds its row reports it (the row is written by the
Director's own MCP process, which no event reports; that tick carries the
roster, so a Worker added in the gap cannot take its place) — seeds it from the
roster at every staging and, at formation, from the Workers' numbering. A tile
whose pane appears for a member none of these told the core about is learned on
sight, last. Dismissing a Worker, or the Director ending a consultation, forgets
the member's place: a Worker's token is never reused, so for a Worker this only
bounds what is kept, but the Goinkyo's token is (each consultation is a new member
under it), and that member joins last. Nothing is stored for a brigade whose order
is only its join order.
Two boundaries on "the order they joined". It holds for a database only banto
has written to: the table's rowids are the hidden kind SQLite may renumber on
`VACUUM` or a table rebuild, which banto never does (an external one may). And a
brigade that predates schema v7 has the order that migration wrote — Director,
then Workers numbered by their old session ids — because the order the members
had joined was not kept when the table was rebuilt; the rows come out in that
numbering order in the bundled SQLite, which SQLite does not promise.
A stack tile can be collapsed to a four-row strip (its title row, two message rows,
border) that shows status-like facts instead of the session's screen, which keeps
running untouched: the `[_]` button in its title row (or `m`), `[+]` to open it
again. The strip's title row is the one every tile has ("The title row of a tile",
below): the label, then agent · activity (anchored on the right), then the buttons,
from one function (`tile_status`) and one painter (`paint_tile_title`); the strip
itself is only the two message rows under it. The word is one of three, in the
sidebar dot's
colours, or none: **busy**, **waiting**, **idle**. For a pane banto hosts it is
decided by `EmporiumState::pane_word`: **waiting** when the pane waits on the
operator by the decision the marks, the count and the bell read (a Codex pane's own
`blocked` report, a Claude row or live file that waits, a dialog the operator opened
included), or when the member's live file said `waiting` in the latest relay tick (a
row is only as new as the last list reload, and a session that has turned `waiting`
since reads busy to the sample until then, so for a short window the tile can say
`waiting` before the mark appears; the marks, count and bell are unchanged, and a
live status does not outlive its tick, which replaces it every time); otherwise the
one idle decision the quit question reads (`quiescence_of`: a Codex pane's own
report, else the shell's sample of the live file or the rollout), where idle reads
**idle**, not idle reads **busy** (a Claude live file saying `busy` or a status
banto does not know; a Codex pane reporting `working`), a session whose only reason
for not being idle is a background command (a Claude live file saying `shell`) reads
**idle** with the mark `bg` after it, and unknown (nothing
read yet: just spawned or respawned, or no usable source) shows no word. A Codex
pane's own `idle`, `done` or `error` reads idle at once. The mark is not a fourth
word: `EmporiumState::pane_background` holds it only where `pane_word` says idle and
the sample says background, so the two cannot disagree. It never says "alive": that
is a word in contrast to "dead", and a tile answers whether the session is working
or idle, so a hosted session waiting at its prompt reads "idle" whichever agent it
is (the same word and colour as the list's live dot). Not read: the list row's own
activity, which for a pane of this banto's means "no live process proven" and
changes only on a reload, and the quit question's 3-second recent-input window, a
safety margin that would make the word flicker with every key. The marks, the
Waiting count, the bell and the relay still read the older decision,
`EmporiumState::displayed_activity` (a believed Codex report, else the session
list's row for the pane, else what a Claude member's live file said this tick as the
relay observed it, else none; "Decision (2026-11-14): a tile's word…" in the entry
below), and are kept apart from the word on purpose: they ask whether a pane is
*known* to be waiting, and its being unknown for a moment (a renamed pane whose row
has not arrived) is what keeps an announced wait from ringing again when the row
does, while a word has to answer for every pane. Apart from that one window, the
word and those decisions agree about a wait because both take it from
`displayed_activity`. History: the strip once read the raw rows and showed "alive"
for a Codex pane that was reporting `working`, found in the operator's trial; later
the strip and the title took the activity only from the row, so a row-less Codex
pane showed no word while the quit question already treated it as not idle, found in
review; a Claude Worker that had not run a turn showed none either, until its live
file became the third source of `displayed_activity`; and until 2026-11-15 the title
read `displayed_activity` itself. The product shown is the row's, else the one the
relay resolved for the member. For Codex, whose session files record neither
busy nor waiting, the word comes from the pane's own report once it has made one
(`blocked` reads waiting, `working` busy, `idle`, `done` and `error` idle; "Codex
data sources") and until then from the shell's sample. The two body rows read `←
<age> <first line of the last message sent to this member>` and `→ <age> <first line
of the last message this member sent>`, from banto's own brigade message store, read
without touching any read cursor (a glance
is not a delivery), counting only messages past the member's own join point
(`brigade_members.joined_after_id`, schema v18: so a new member shows no broadcast
sent before it joined, and a new Goinkyo shows none of the previous consultation's
lines, even before its first observation, since what the relay read about the
previous one is forgotten when a consultation ends and when the next is summoned; a
member from before v18 has no bound) and re-read only when a message has been
appended; each is reduced at the store to its first non-empty line with control
characters removed and cut to 200 characters, then clipped to the row by display
width, and blank when there is none. A collapsed tile that is waiting for the
operator still shows the waiting colour on its border. A tile's `[S]` button (or
`z`) *solos* it, as on an audio mixer: every other stack tile is shown collapsed
until the solo is turned off (the master tile has an `[S]` button too, and no
collapse button: soloing it collapses the whole stack, which then narrows as
described below). Turning the solo off brings back exactly what had been collapsed
one by one (the solo is an overlay on those choices, never a rewrite; it is
unrelated to the single-session "solo" stage). `M` clears both. Both buttons sit
right-aligned in every stack tile's title row, only where the row has room for the
label, a gap and both. When every stack tile is collapsed the stack stays the
right-hand column but narrows to a width of its own (the "collapsed stack width", 36
columns until moved, per brigade; a width in columns, not a share, since a strip
needs a fixed amount of room to be readable on any terminal) and the master takes
the rest; the strips stack from the top in order and the space below them is left
empty (at four rows each a 24-row terminal holds 5 collapsed Workers and a 40-row
one 9, the stack being the terminal's rows less the status bar's one; one more and
every strip gives a little rather than the last being dropped, down to the title row
alone at one row; below one row a tile is not drawn at all: a tile with no rows or
no columns, which a stack with more tiles than rows has, draws nothing and owns no
button, label or drop slot (`layout::is_empty`), and keeps its place in the order
and in the focus ring. *Why:* found in review: such a tile was placed on the next
tile's top row and its buttons were still built, so a press on a visible tile's
`[S]` or minimise button could resolve to the invisible one, and with the status on
the title row it would also have painted over its neighbour. Known and not fixed:
focus cycling (F3) can land on such an invisible tile). The master is never narrower
there than in the ordinary split at the same width (the strips can be narrower than
the ordinary stack, never wider), so whatever fit on it before — its title with its
`[S]` button — still fits. Opening any tile returns to the ordinary master share.
Dragging the master/stack edge sets whichever of the two preferences is in force
(the collapsed width while every tile is collapsed, the master's share otherwise);
the master's PTY is resized once on entering and once on leaving that state. A
collapsed tile is not focusable (the focus ring, F3 and the arrows skip it; the pane
number opens it first); its label still moves it. A collapsed tile's child is not
resized, since a repaint into a grid of a row or two would wreck the screen the
operator comes back to; it is sized when it opens. The row resize handle lies
between expanded neighbours and rewrites only their weights. **Putting the sizes
back** (prefix + `=`, from the sidebar or a pane, on a staged brigade). Forgets
every row weight the layout holds for the brigade — staged members' and off-stage
ones' alike, so a member reopened later brings no old height back — and returns the
master share and the collapsed stack width to their defaults. It leaves the
arrangement alone: stack order, collapsed flags, solo, display names and join order
are not sizes, and the sidebar width is a window-level preference of a different
layer, not part of any brigade. Like the other layout operations it ends a drag or
move in progress; the panes are resized once, only where a tile's size really
changes, and one layout save is written when something changed. A brigade already at
its defaults changes and saves nothing and says so (`sizes already at their
defaults`); with no brigade staged, or a single session, it is refused (`prefix: no
brigade layout to reset`). The case that prompted it: a Worker added later takes the
mean of the others' heights, so weights set when a brigade had two Workers leave one
tile much smaller than the rest once it has four. **What is kept across a restart.**
Everything arranged above, and the quiet bell's switch, is stored in banto's own
sqlite store and comes back the next time banto runs: the sidebar width (table
`ui_prefs`, key `sidebar_width`) and, in the same table, the quiet bell's switch
(key `bell_when_focused`, `1` or `0`; any other stored value reads as no preference,
which is off — see "The quiet brigade's bell") and the agent the Worker picker was
last confirmed with (key `last_worker_agent`, `claude` or `codex`; any other stored
value, a product a newer build wrote included, reads as none stored, and the picker
then opens on the Director's own product; no schema change: it is one more row of
`ui_prefs`); per brigade, the master share, the collapsed stack width and the soloed
member (columns on `brigades`); per member, its place in the stack order, its row
weight and its collapsed flag (columns on `brigade_members`). NULL means "no
preference, use the default". The per-member values live on the member's own row on
purpose: a dismissed member's row is deleted, so its arrangement goes with it, which
bounds what is kept and keeps a later member under the same token (only the
Goinkyo's is reused, by its next consultation) from inheriting it; disbanding the
brigade deletes the rest. A brigade's arrangement is read together with its roster
when it is staged, so the first PTY sizes are already the stored ones; it is written
(the whole snapshot, one transaction) at the moment it actually changes — a
committed resize or move, a collapse, a solo, restore-all, a size reset — and never
for a gesture that changed nothing, and never from a draw or a tick. What the run
already holds wins over a read of the store. Stored values are preferences like any
other: out-of-range ones read as "no preference", and what is used is clamped to the
terminal at use, never rewritten. A write that fails is silent, as a failed pin is.
A Worker added later gets the mean of the others' height.

**The new-session dialog.**

The dialog is one input line over a list of working directories remembered from
the sessions banto has indexed (newest first), filtered by what is typed.

What is typed is either a word or a path. A path is `~` alone, `~` followed by a
separator, or an absolute path: a leading `/` on Unix, and on Windows `X:\`,
`X:/` or `\\` (a UNC prefix). A bare `X:`, a single leading `\` or `/` on
Windows, and anything that merely contains a separator are words. The
separators are `/` everywhere, and `\` where it is one (Windows), so a path may
be typed in either spelling there.

- **Highlight.** A word highlights the first remembered directory that matches,
  as before, so Enter on a word still launches it. A path highlights nothing:
  Enter launches the typed path itself. Down enters the list from the input and
  Up from its first row leaves it; Enter launches the highlighted row if there
  is one, else the typed path.
- **`~`.** The home directory is read once at startup. `~`, `~/` and `~\`
  (the last only where `\` is a separator) are replaced by it for everything
  the dialog *does* with the path: the directory that is checked, the
  directory the session opens in, the pane's title, and what the remembered
  directories are filtered by. The line itself keeps the `~` as typed.
  `~user` is not expanded, and with no home known `~` stays a literal name: Tab
  on a lone `~` then does nothing.
  Environment variables are not expanded. The paths banto is given at startup
  take `~` by the same rule, except that there no home known stops banto
  rather than leaving the `~` as a name (see "Child processes find the
  parent's files").
- **Tab.** With a row highlighted, Tab writes that row into the line as a
  directory: a trailing separator is added (the one typed in the line, else the
  row's own; none when the row already ends in one). The line is then a path, so
  nothing is highlighted and the rows are re-derived at once, with no listing
  held. Enter then launches the directory the row named, and another Tab lists
  what is in it. With none highlighted, Tab completes the typed
  path from disk: the directory part is listed (subdirectories only, a
  symlink or junction counting when it leads to a directory), the last
  component is matched case-insensitively as a prefix, and the line is
  extended to the longest prefix all matches share, in the on-disk spelling.
  A single match gets a trailing separator (the one the operator typed, else
  the platform's). When several match, they are shown as rows above the
  remembered directories, in the spelling typed; nothing in them is
  highlighted until Down. Typing on within the component narrows those rows
  without reading the disk again; changing the directory part drops them.
- **The disk is read on Tab only.** Never per keystroke: the read runs on the
  loop's thread (`Cmd::ListNewSessionDirs`, answered by
  `Event::NewSessionDirsListed`), and a directory on an unreachable
  `\\host\share` can stall it. An answer is taken only if it is for the
  directory the line names now. A Windows `\\` with no host yet is never
  listed.
- **What Tab does with the matches** (extend to the shared prefix, complete a
  single match) is one pure function, `path_completion::tab_completion`, so a
  shell-style cycling can replace it without touching the state or the edge.

The box is at most 20 rows by 80 columns, and the list scrolls to keep the
highlighted row visible.

**The group dialog** (`g`).

The dialog is one input line over a list of rows, and Enter does what the
highlighted row says, never anything else. A row is one of three kinds, told
apart by what it is and not by the text drawn for it, so a group may be named
anything:

- **A group**: the existing groups whose name contains what is typed (any case),
  alphabetical. Enter puts the session in it.
- **Create**: `+ new group "<typed>"`, offered as the first row whenever
  something is typed and no group has exactly that name. "Exactly" is byte for
  byte, as the store's names are unique: "Banto" can be created beside "banto".
  Enter creates the group and puts the session in it.
- **Leave** (`(no group)`): offered last, only with nothing typed and only for a
  session that is in a group. Enter takes it out of its group.

The highlight starts, and starts again after every edit, on the group whose name
is exactly what is typed, else the first group in the list, else the Create row.
So a fragment and Enter join the first group that contains it, a name no group
contains is created, and creating a name that is part of another group's
("banto" beside "banto-dev") is Up, then Enter. With nothing typed and no groups
there are no rows and Enter does nothing. Ctrl+R renames and Ctrl+X deletes the
highlighted group; on the Create and Leave rows they do nothing.

**Keys** (one table: the list's keys first, then what the panes add):

| Key | Action |
|---|---|
| `j`/`k`, arrows, `PgUp`/`PgDn`, `Home`/`End` | Move selection |
| `Enter` / double-click | Open the session in a pane (switch to it if it is already open); on a Director, stage its whole cell |
| `n` | New session: a dialog to pick or type a working directory (`~` and Tab completion: "The new-session dialog") |
| `/` | Search (fuzzy, title + cwd) |
| `p` / `d` / `g` | Pin / archive (soft-hide) / join group |
| `Tab` | Toggle grouped view (Pinned / groups / Ungrouped) |
| `a` | Cycle what the list reveals: ordinary sessions → also hidden ones (agent-run) → also archived ones |
| `D` | Restore (un-archive) the selected session, while archived ones are revealed |
| `B` | Appoint Director + auto-spawn Workers (on a Director: disband) |
| `b` | Spawn one more Worker into the staged cell |
| `x` | End what the selected row hosts (with the list focused and no dialog or search box taking the key). On a Director's row: close its brigade (confirm; "Closing a brigade"), whether it is on stage or not and whether its own pane still exists; a status line says so when nothing of it is running. On a single session's row with an open pane: end its process (confirm). On a row with nothing hosted: a status line, nothing else. It never dismisses: a Worker's or Goinkyo's row (members are not listed, at any reveal level, so one shows at most for the moment between its session appearing and the next reload) answers with a status line pointing to prefix-`x` on its tile |
| `F2` | Move focus between the list and the panes |
| `F3` | Make the next pane of the staged brigade the current one (collapsed tiles are skipped); pressed from the list, the keyboard stays on the list |
| `F4` | Switch the quiet bell between silent-while-the-pane-that-went-quiet-is-focused, a Director's or a lone session's (the default), and ringing there too (bell only, no mark); says which in the status line, and a standing `BELL ALWAYS` badge shows left of the counts while it is on. One keystroke from the list or from a pane, taken by banto like `F2`/`F3` and never forwarded to the agent; with a modal or the search box open the key goes to that, and with the prefix armed it is an unbound prefix key (no toggle), as for `F2`/`F3` |
| `F5` | Open the reading screen ("The reading screen" in "Decision (2026-11-26)"): a read-only modal with a brigade's open decision and its Progress. From a pane it reads the staged brigade; from the list, the selected row's brigade (a Director's, or a hosted member's), otherwise the staged one; with none, a status line says so and nothing opens. It stages and resumes nobody. Taken by banto like `F2`/`F3`/`F4` and never forwarded to the agent (it used to reach a pane as no bytes); with a modal or the search box open the key goes to that |
| `q`/`Esc` (list focused) | Quit — at once when every hosted session is known to be idle (or none is hosted); otherwise the first press only shows the sessions it counts, each with its reason, for example `Esc again to quit — 2 not idle: a (unknown), b (busy)`, background commands as `(bg)` or `2 in background: x, y` (the forms and the naming are in "Is it idle? (the quit question)") and a second `q`/`Esc` within 3 seconds quits, since quitting ends every hosted process. N counts hosted sessions (staged or off-stage, collapsed tiles included) that are not known idle; "Is it idle? (the quit question)" below says what that is. Any other key, a mouse press, the focus leaving the list, every session becoming known idle or the window running out drops the prompt silently. Esc stays one of the two keys because an IME swallows `q`. Once quitting is decided the status line reads `Closing — ending N session(s)…` until the process exits. |
| prefix chord (`Ctrl+B` default, `[keys] prefix` in config.toml; matched as below), from sidebar or pane, then: | |
| … `o`/`Tab` | cycle focus through sidebar and panes |
| … arrows | directional pane navigation |
| … `Shift`+`Up`/`Down` | move the focused stack tile one slot up/down (focus stays on it) |
| … `m` | collapse the focused stack tile to a strip, or open it again |
| … `z` | solo the focused tile (the master included; every stack tile but the soloed one is collapsed), or turn its solo off |
| … `M` | open every collapsed tile and turn the solo off |
| … `=` | put the staged brigade's tile sizes back to the defaults (see the layout paragraph) |
| … `1`-`9` | jump to pane N |
| … `s` | back to the sidebar |
| … `Esc` | cancel the prefix: nothing else happens — focus stays, nothing reaches the child |
| … `x` | dismiss the focused Worker or Goinkyo from its brigade (one confirmation: it leaves for good — membership, read cursor and the mail addressed to it — and its session is not deleted; a Goinkyo's session is archived, see "Ending a consultation"); on a Director's tile, close the whole brigade (confirm; "Closing a brigade"); on a single session, end its process (confirm) |
| … `b`/`Ctrl+B` | send a literal prefix chord through to the child |

The prefix chord is matched by the physical key, not by how a platform spells
it: only a character key arms; a Control chord (`C-<char>`) arms on a key with
Ctrl and without Alt whose control byte is the chord's (`C-\` arms on the
`Char('4')` + Ctrl that crossterm's Unix parser reports for byte 0x1C, and
`C-b` on Ctrl+`B`; a character with no control byte must be equal); a bare
chord arms on a key with neither Ctrl nor Alt; Shift is ignored in both. Alt
never arms, because on Windows AltGr arrives as Ctrl+Alt. Tab, Enter and Esc
never arm even where they encode to the same byte as a chord (`C-i`, `C-m`,
`C-[`), so those chords arm only in a terminal that reports them as their own
keys, not in one that sends the legacy byte. Pressing the prefix
twice sends the chord's own key to the child, so what arms and what is sent
come from one table (`key_encode::ctrl_byte`). The hint line names a Control
chord as `Ctrl+B`, `Ctrl+Space`.

While the prefix is armed, the status bar shows the full binding table.
Otherwise its idle hints follow the focus, because that is where keys go: with
the session list focused, the list keys (`Tab grouped/flat`, `F2 pane`, `F3 next
pane`, `F4 bell`, `F5 read`, …, plus `D restore` while an archived row is on screen); with a pane
focused, only what banto itself takes there — the configured prefix chord as the
operator would name it (`Ctrl+B`, or a bare character), `F2 list`, `F3 next
pane` when the staged brigade has more than one tile that is not collapsed, `F4 bell`
always and `F5 read` when a brigade is staged; while
searching, the search keys. A transient status replaces the hints. The text is
built by one pure function (`banto_tui::hints`). While the quiet bell's switch
is on, the badge `BELL ALWAYS` stands in the right-hand segment of the bar, left
of the match counts, whichever focus and whichever left-hand text (hints, a
status, the quit prompt, the closing line) the bar has; a switch that is off
shows nothing. On a terminal too narrow for everything, the left-hand text gives
way first, then the counts, then the badge's tail.
Multiline paste and file drag&drop into panes are synthesized into bracketed
pastes host-side, since the Windows console never reports pastes as pastes.

**The title row of a tile.** Every staged tile, collapsed or open, has the same title
row, drawn by one function (`paint_tile_title`): the border, the label, the status
`Agent · word`, then `[S]` and `[_]` (`[+]` on a collapsed tile). The status is the
list's words and colours, from the one function `tile_status`, so a collapsed and an
open tile cannot look different (a test renders the same pane both ways and compares
the rows cell for cell, but for the button that now opens instead of collapsing). It
is drawn in the stretch of the top border between the label and the buttons, anchored
on the right: it ends one border cell before the first button (before the corner when
there are none), with a space on each side, and the spare border lies between the
label and the status, as in `┌ worker-3 ──────── Claude · idle ─[S][_]┐`. The label
and the buttons did not move, no hit-test changed, and one border cell stays free
after the label. Every stack tile has the stack's x and width and the same buttons,
so the status ends in the same column on every tile of a stack whatever its label (a
test draws labels of different widths, with a waiting tile and a `bg` tile among idle
ones, and compares the columns). It is drawn while the tile is being dragged too, in
its own colours on the border and label the gesture colours; the drop line and the
ghost label are painted over the finished frame, so where they cross it they win;
hit-testing is the same. When the room is short it gives way the same way in both
states: the agent label first (`idle`, `idle · bg`), then the whole status. The word
is never cut or shortened, and the label never sheds. A session whose turn has ended
with a background command still running has the mark `bg` after the word (`Claude ·
idle · bg`), in grey, not busy's or waiting's colour. It sheds with the word and is
never drawn alone: the word and its mark are kept or dropped together, so `bg` never
appears or disappears without the word, and a pane whose activity is not known draws
none. A pane whose activity is not known shows its agent alone (`Claude`), then
nothing; a pane with neither shows nothing. At the default collapsed width (36
columns) a plain label such as `worker-1` still leaves room for `Claude · idle`, a
15-cell label such as `実装 (worker-1)` for the word alone, and a label of 19 cells
or more, such as `レビュー (worker-11)` (20), for no status at all. The widths at
which the steps fall are in the tests, not here. There is no output age on the row:
it left on 2026-11-22 (decision 11 in the decision entry). Every tile's label is a
tab: reversed cyan when the tile is focused (a collapsed tile never is), reversed
yellow while it is being moved, otherwise black on grey; the status never has a
background. A Director's open decision request puts the fixed tag `▸ decision`, in
the waiting colour, after everything: `label ── Claude · busy · ▸ decision
─[buttons]`. The status sheds with the tag kept, as `Agent · word · ▸ decision`, then
`word · ▸ decision` (`word · bg · ▸ decision` for a background pane), then the tag
alone; the tag is never cut and has no ellipsis, and when it does not fit the status
is drawn as if there were no request. Only a Director's tile ever shows it, and it
stays while that pane is focused. There is no collapsed-body rule: a collapsed
Director cannot exist today. On the Director's list row (whenever its brigade has an
open request, staged or not) the tag is on line two in place of the cwd, only when it
fits beside the agent label and a two-cell gap, and otherwise the row is as it was.
*Why:* the operator asked for the status on the open tile's title, then for the
collapsed tile to use the same row ("One title row for every tile" in the decision
entry), then on 2026-11-22 for the output age to come off the row. *Why the age is
not on it:* the reason it had been kept, that for Codex it was the only liveness
signal, had lapsed when a Codex tile got its word from the pane's own report. *Why
the status is on the right:* so the words line up down a stack of tiles instead of
starting wherever each label happens to end. *Why the label is a tab in every state:*
the operator reported on 2026-11-22 that with three or more open tiles stacked on the
Worker side their title rows were hard to pick out. Measured on their terminal theme
(Tokyo Night Moon, sampled from `docs/assets/emporium-brigade.png`), an unfocused
frame is 1.80:1 against the background, where the rules Claude draws inside its own
pane are 3.87:1, and a label that was plain default-foreground text read as one more
line of the upper tile's footer. A filled grey tab marks the row as a header. Grey,
not a reversed default-colour tab, so that the focused tile's reversed cyan stays the
brightest block on screen (the focused title became a tab on 2026-08-09 because
border colour alone did not show focus). The border and button colours were left as
they are.

**Size floor.** A hosted pane's screen and its PTY are never smaller than 2 rows × 2
columns (`MIN_ROWS`/`MIN_COLS` in `banto-core`'s `screen.rs`; a freshly spawned pane
starts at 24 × 80, `SPAWN_ROWS`/`SPAWN_COLS`, until the first layout pass sizes it).
A tile smaller than that keeps a floor-sized screen and a floor-sized child and is
drawn clipped: rows and columns beyond the tile are dropped, so its top-left shows.
The PTY is told the size the screen took, not the tile's; the one place either is
resized is `resize_staged_tiles`, so the two cannot differ. A collapsed tile keeps
the size it had and is floored when it opens again; an off-stage pane keeps the size
it has. *Why, measured:* the pinned `vt100` panics on wrapped text in a one-row
screen, in release builds too (an overflow in `Grid::col_wrap`, then `unwrap()`), a
one-column screen underflows `cols - width` for a wide glyph in a debug build, and a
screen with no rows or no columns panics outright; a sweep of 27 input classes over
sizes 0 to 4 on each axis found nothing at two rows and two columns or more. A
one-row tile is reachable by shrinking the terminal to 4 rows or by stacking 6
Workers on a 24-row terminal. *Where the pin lives:* `vt100` is `vt100-psmux`,
pinned in the root `Cargo.toml` (`[patch.crates-io]`) to one commit of `kt81/psmux`,
branch `banto/vt100-patches`, rev `3a8186e` (the two fixes it carries are explained
in the comment beside the pin). *A fact for the future:* the published crate 0.16.13
(2026-10-13) no longer has this one-row panic (read in its source and run in a
throwaway crate: no panic for one row or more and one column or more, debug and
release; zero rows or zero columns still panic in a debug build). Moving to it was
tried on 2026-11-16 and backed out: it counts one skin-toned emoji and one flag that
were tested as a two-cell cluster each, while a pane's PTY stream captured on
Windows that day moved the cursor past each as if it took four cells (assuming the
label after it was meant to stay aligned), and the skin-toned row was drawn with the
spaces after its emoji gone (the comment beside the pin has the code points and the
rest). The fork stays pinned.

**Is it idle? (the quit question).** Quitting ends every hosted process, but the
operator quits when everything is idle and, with the old rule (ask whenever anything
is hosted), was made to press twice every time. So the question is not "is anything
hosted" but "could ending a session lose work in flight", and it is asked of each
hosted pane (staged or off-stage, collapsed or not) as a fact of three answers and
one refinement, `banto_core::model::Quiescence`: **idle**, **not idle**,
**unknown**, and **background**, a kind of not idle that says why (below). Unknown
is its own answer, never folded into idle: both readers of it fail safe on it (a
quit asks; the quiet bell stays silent). Background is not a fourth answer to the
question "could ending a session lose work in flight": every reader that asks it
takes background as not idle (`Quiescence::is_working`: the quit count and the
brigade's quiet watch), and only the tile and the quit prompt tell it apart. The
quit prompt names each counted pane with its reason: `unknown` (nothing could be
read of it, or it is on a dialog), `input` (given work within the last 3 seconds),
`busy` (read as working or waiting, or as a status banto does not recognise), or
background. The order is unknown first, because no tile marks an unknown pane, then
input, busy and background, each group by name. A Director is named by its list
row's title, else its token; a Worker or Goinkyo by its display name, else its
token; any other pane by its session's title, else the first eight characters of
its id (a placeholder not yet resolved to a session reads `new session`). A name is cut to 11 columns, with a `#…` suffix when
two would read the same. The shell gathers the answers about once a second, just ahead
of the tick, from reads the tick already makes, and hands it to the core as
`Event::QuiescenceSampled`, which replaces the previous sample as a whole; the core
decides, so a replay of the recorded stream gets the same answers. Every tick
produces a complete sample: when the brigade roster cannot be read, the panes that
can still be observed without it (what the live files and the session list say) keep
their fresh answer, and only what needed the roster to be understood reads unknown.
Nothing older than the tick survives into the next one. One thing is decided in the
core from the pane rather than gathered by the shell: for a pane known to be Codex
that has reported its own state, the report overrides the shell's sample (below);
this is the one place `quiescence_of` is decided, for the quit question and the
quiet bell alike.

- *Claude Code:* the session's live file (`sessions/<pid>.json`, PID alive) says
  `status: idle` → idle. `busy`, `waiting` and any other or missing status → not
  idle, since each means something is running or waiting that ending the session
  would lose; `shell` (see "Data sources": the turn has ended, a background command
  still runs) → *background*, which is not idle for that one reason only, so a
  `shell` entry beside a busy one, a waiting one (the dialog's included), or one in
  a status nothing here knows makes the session not idle, and beside a live idle one
  leaves it background, whatever the order of the entries; with several live entries
  for the session any one that is not idle decides. One exception: `waiting` whose
  `waitingFor` is exactly `dialog open` (a picker the operator opened) is
  **unknown**, not not-idle, unless another entry is busy or waiting for something
  else, which wins: read as not idle, a dialog opened and closed again would count
  as work that ended; unknown is the honest value, since it is not known what status
  a dialog opened over a running turn reports. Unknown still asks at quit and holds
  a brigade's quiet stretch. No live entry with a live PID → unknown (a fresh
  session publishes its file a moment after it starts).
- *Codex:* first the pane's own report, when it is known to be Codex and has
  reported (OSC 7501; "Codex data sources", "The pane's own report"): `idle`, `done`
  and `error` → idle (nothing is running, and a pane may sit in `done` or `error`
  until the operator touches it); `working` and `blocked` → not idle. It overrides
  the rollout for the quit question and the quiet bell, because it is the only
  signal that sees work left running after a turn and a prompt waiting for the
  operator. With no report, or after `clear`, the rollout's last turn marker ("What
  the markers mean"): ended → idle; started → not idle; no marker, no such thread,
  no readable rollout or no Codex home → unknown. The relay does not read the
  report: it still reads the rollout marker, so a member whose turn ended is
  nudgeable even with background work, like a Claude member in `shell`. Limits,
  stated there: a TUI displaying another thread than the member's would mislead;
  sub-agent activity is not tracked; a Codex session that has not reported and left
  a command running still reads idle.
- *A pane the sample does not cover* (opened since the last sample, a brigade
  member with no session id yet) → unknown, so a new pane asks rather than being
  taken for idle. A pane whose process ended is gone and counts for nothing.
- *Recent input:* a pane also counts as not idle for 3 seconds
  (`QUIT_RECENT_INPUT_WINDOW`) after the operator gave it work — a key (the prefix
  sent through literally included; a key from pane focus that encodes to no bytes
  still counts) or a paste forwarded to it; no mouse event is work given (a press, a
  release, a drag, a wheel turn: all are forwarded to the child as before, but
  clicking into a pane or reading its history is not an instruction to the agent) —
  or a relay wake or the first prompt a Codex Worker or a Goinkyo is created
  with, which counts from the moment its process spawned —
  whatever its sample says.
  The prompt names the first kind `(input)` and the second `(nudged)`, so a pane the
  operator never typed into does not read as typed into; when both are inside the
  window it is `(input)`. A pane in the background that took such input counts as not idle, not as
  background, since the input may have started a turn, and no pane is counted twice.
  The focus reports banto writes to a pane start nothing and do not count. The
  sample is up to a tick plus the product's own report lag behind a turn that input
  has only just started; without this, a prompt submitted a moment ago still reads
  idle and one `q` quits on it. The quit question reads all of this; the brigade
  bell's quiet stretch reads only banto's own writes (its arming also reads the
  operator's keys, pastes and button presses; see "The quiet brigade's bell"), and
  the relay decides from the sample alone.

One `q`/`Esc` quits when no hosted pane is counted; otherwise the first press arms
the prompt, which names each counted pane and why it counts: `Esc again to quit — 2
not idle: a (unknown), b (busy)`, `Esc again to quit — 2 in background: x, y` with
only background commands, and `(bg)` beside the not-idle panes when both are there.
The reasons are `(unknown)`, `(input)`, `(nudged)` (banto wrote into it, the operator
did not) and `(busy)`.
A pane is counted once: as not idle when it took
input within the window or reads not idle or unknown, as background only when the
background command is its whole reason. The window, the second key and the ways it
is dropped are as in the key table. The prompt is rebuilt from the current counts at
every update, so it follows a background command to its end (Claude is re-invoked
when the command ends, "Data sources"), and goes when both counts reach zero. The
decision uses the last sample, so it can be about a tick (plus
the product's report lag) behind a turn that has only just begun. Cost: a Claude
pane adds no read (the live-file scan and liveness pass are the relay's); a
Codex brigade member adds none (the relay already tails its rollout every tick);
a hosted Codex pane outside any brigade adds one sqlite lookup and one rollout
tail per tick (`docs/DISCIPLINE.md`, Appendix A).

**The closing line.** The shutdown sweep that runs once quitting is decided
hangs each hosted pane up (off the event loop, so one slow console close does not hold
back the rest) and then waits for the children, up to 5 seconds in all
(`SHUTDOWN_GRACE`), killing what is left; no further frame is drawn while it runs, so before this
nothing on screen said that banto was closing, and the status line had already
gone back to its hints. Once `App::should_quit()` is set the status line therefore
shows `Closing — ending N session(s)…` — `Closing…` when nothing is hosted — with
priority over everything else the line can show (the quit prompt, a status, the
armed-prefix hint, a startup notice), until the process exits. It is the same
text for every way of quitting (one press or two), N counts every hosted session,
idle or not, since all of them are about to be ended, and the last frame is always
presented, never skipped as unchanged. Terminal close, a fatal error and a panic
are not quits in this sense and draw nothing of the kind.

**Attention.** Two things tell the operator that a pane wants him, and a host bell
comes with the second. A *mark*: a staged pane is in the mark set, and its border is
drawn in the waiting colour (magenta) unless it is the focused tile (below), while
the session list shows its session as Waiting — a Claude Code session whose live
file says `waiting` (for any reason; for a member with no list row yet, the live
file as the relay read it this tick), or a hosted Codex pane that reports `blocked`
(OSC 7501, "Codex data sources"; the row, the count and the mark all read the same
report, which holds exactly as long as the report, the pane or its being Codex does,
whether or not the list has a row for the pane yet; a Codex pane reporting `working`
shows busy in the list) — or after its child rang BEL while the pane was not
*effectively focused* — the focus on the panes, the pane selected, and banto's own
window focused (the same rule DECSET 1004 focus reports use; before the terminal has
said anything the window counts as focused). A mark from a BEL clears when the pane
becomes effectively focused. The mark *set*, the count and the bell do not depend on
focus (a Waiting pane is in the set while it is focused too, and its bell is the
same edge); only a BEL latch, and the quiet fires below (a brigade's and a lone session's), are
suppressed for a pane the operator is already in. What the border *draws* does depend on it: the tile
that has the pane focus (banto's own focus on that pane, whether or not its window
is focused) is drawn in the focus colour (cyan) and its title reversed, which
outranks the waiting colour, so a focused Waiting tile looks like any focused tile
(every other tile's title is the grey tab, except a tile being moved's, whatever its
border says); an unfocused one is magenta when Waiting and dark grey when not; a tile
being moved is yellow; a collapsed tile is never the focused one, so its border shows
the waiting colour. The list row's dot and the sidebar count show the Waiting session
whatever the focus. The sidebar's title counts the visible Waiting sessions of
either product (`banto · waiting N`). The bell rings for the *ring set*: the display
set minus a Claude session that is Waiting only because a dialog is open
(`waitingFor` exactly `dialog open`). Such a session is shown, counted and marked
like any Waiting one, but does not ring: it is the operator's own doing and he is
looking at it. If its reason later becomes anything else while it is still waiting,
it enters the ring set and rings once at that moment; a pane latched by a BEL rings
whatever else it is (a quiet fire, a brigade's or a lone session's, has its own
record and rings through it); and the reason changes the bell and nothing else on screen. The *host bell* (a
BEL written to banto's own terminal) rings when the ring set (the visible Waiting
rows and marked panes, less dialog-open ones) gains a member, at most once per 3
seconds (`ATTENTION_BELL_COOLDOWN`, shared by every cause below). **On stage and
off.** A pane on stage (a staged brigade's panes, or one pane staged alone) speaks
only through its own tile. A hosted member whose pane is not on stage has no row of
its own (members are hidden from the list), so its Director's row speaks for it:
when the member is Claude `waiting`, a Codex pane reporting `blocked`, or its child
rang BEL while the pane was not effectively focused, the Director's row gets the
waiting-colour dot and counts in `waiting N`. A member that is waiting only on a
dialog the operator opened neither marks nor rings, as everywhere. A session in no
brigade has no Director, so when its pane is not on stage and its child rang BEL
while it was not effectively focused, its own row gets the dot and counts in
`waiting N` and the bell rings once, with the banner `"<title>" rang the bell`
(until 2026-11-27 nothing announced it: "Decision (2026-11-27)"). A quiet brigade's
fire, or a Director's decision request with `request_attention` on, marks the row
the same way whether or not the brigade is on stage (and the Director's tile, if it
is, since the tile reads the same Waiting row); the mark counts in `waiting N`,
which the request's tag alone, once the mark is gone, does not. The row's mark is
display only: a set kept apart from the session's own activity, so the tile's word,
the quit question, the quiet watch and the relay never read it. It is memory only,
so a restart starts with none, and it ends when the operator is effectively focused
on that Director's pane, the focus a BEL latch is cleared by: staging the brigade
puts him there, so staging clears a quiet fire's or a request's mark in the update
that stages it (the request's tag stays, "Decision (2026-11-15)"). A session in no
brigade that went quiet is marked in the same set, by its own row (and its own
tile, which reads the Waiting row), and the mark ends when the operator is
effectively focused on that pane, is dropped with the pane, and is dropped if the
pane becomes a member of a brigade.

**A child's own notifications are dropped.** The escapes an agent writes to ask its
terminal for a desktop notification (OSC 9 text, OSC 777 `notify`, OSC 99, OSC
1337) never leave the pane: the parser hands them to its unhandled-OSC hook, which
reads only banto's own OSC 7501, so nothing reaches the host terminal or the bell
logic, and a BEL that ends one of them is not counted as a BEL. OSC 9;4 progress is
parsed into the screen and read by nothing. OSC 52 is the only escape that passes
from a child to the host. Claude Code in a pane inherits `TERM` and `TERM_PROGRAM`
and so does send OSC 777 (a dialog left alone for 6 seconds, and "waiting for your
input" once a finished turn has been idle for 60 seconds). It stays dropped for two
reasons: the marks and the bells above already cover waiting and a permission
dialog, and the idle notice would be false in a brigade, where members are idle
while the Director works. Relaying or converting it would ring once per idle member
per turn, and the bell is meant to be rarer than every turn. banto's own "went quiet" ring ("The quiet brigade's bell")
does not contradict that: it knows where the operator is and which sessions are
members, which the child's notice cannot.

**banto's own notification (`[attention] notify`, on by default).** When it is
on, banto writes a desktop notification of its own to the host terminal each time it
rings the host bell: `ESC ] 777 ; notify ; banto ; <body> ESC \` (`Cmd::NotifyHost`,
built by `build_host_notification`), so the operator gets a banner naming what wants
them. It is one per ring, made at the same place as the bell, so it has the bell's
cooldown, causes and focus rules and nothing of its own: a ring the cooldown swallows
has neither, and a ring the focus rules withhold has neither. The body is a fixed
English phrase per cause with a name in it, made by banto from ids and the names its
status lines use (a brigade by its Director's title in quotes as above, a member as
`worker-2 of "title"`, a plain session, and a lone session that went quiet, by its own title, `a session` when it has
none, ` (+N more)` when several gained a place in one update) and never from text a
child printed, which stays dropped above; the builder also turns `;` (the field
separator) into `,`, drops every control character and cuts the body to 255 bytes on
a character boundary. The bell is not replaced: with Ghostty's `bell-features =
system` the bell's sound and the notification's sound can both play. With
`BANTO_BELL_LOG` set the notification gets a `notify` line of its own after the
bell's, holding the byte count and whether the write worked, never the body.

The setting is `osc777` (the default) or `off`, case-insensitive. The default
writes it in every terminal, with no
guess about which terminal is on the other end, because an OSC 777 a terminal does not
understand is swallowed silently. That was measured on Terminal.app and iTerm2, each at
its default settings (the operator, 2026-11-30): `printf '\e]777;notify;banto;test\e\\'; echo END`
printed only END in both, with no banner. It was read in the sources, not seen, for xterm,
xterm.js (so VS Code), Alacritty, Windows Terminal at its default settings,
conhost with VT processing on, tmux, GNU screen and the Linux console. One case is
unverified: conhost with
`ENABLE_VIRTUAL_TERMINAL_PROCESSING` off, where the raw bytes may print; banto
already writes OSC 52 and OSC 8 there unconditionally, so this adds no new kind of
exposure. Where it is shown: Ghostty 1.4.0 on macOS was measured (the operator,
2026-11-27) to show a banner from banto's own bytes while its window is in the
background and none while it is focused (it needs the OS's notification permission
for Ghostty). Ghostty on GTK, WezTerm, kitty, foot and Fedora's patched VTE were read
in the source and not seen: Ghostty on GTK shows it even while focused and withdraws
it after 3 seconds. Windows Terminal shows it only in 1.26 previews behind
`compatibility.allowOSC777`, read in the source and not seen. Upstream VTE does not
show it (read, not seen: it gates 777 behind a property that is off by default and
shows no toast). tmux drops an OSC it does not know (read, not seen), so inside tmux
the operator gets the bell alone; whoever wants more there has to let tmux pass it
through. It is OSC 777 and not OSC 9, the other common dialect, because OSC 9 means
something else on ConEmu and Windows Terminal, where it would not be ignored. The
consequence is that a terminal which shows banners while its window is focused will
show one for each ring too, and `off` is the way out; banto adds no focus gate of its
own.

**modifyOtherKeys, level 1, on Unix (operator's decision, 2026-11-30).** banto sends
`CSI > 4 ; 1 m` right after it enters the alternate screen and `CSI > 4 ; 0 m` before it
leaves it, in every terminal with no guess about which one is on the other end, the way
the OSC 777 above is sent. The reset is the long form only: a terminal that drops the
`>` reads `CSI 4 ; 0 m` as SGR underline-then-reset, where the short `CSI > 4 m` would
read as SGR 4 and leave underline on. Nothing is written on Windows. Measured on one Mac
(US keyboard, 2026-11-30; the keys were synthetic System Events events, and kana input
was committed by the operator's hand): iTerm2 3.7.9 changes, and Ghostty 1.4.0 and
Terminal.app do not. In iTerm2 Shift+Enter becomes distinct from Enter, which is what
makes it a newline there, and a few Ctrl chords whose baseline was a control byte arrive
as `CSI 27 ; mod ; code ~` instead: Ctrl+- (`1f`), Ctrl+Shift+/ (`7f`) and Ctrl+Shift+\
(`1c`), plus Ctrl+, . ; = 1 9 0 and Ctrl+Shift+` whose baseline was the bare character.
`ctrl_byte` maps the first three back to their bytes and has no arm for the rest, so a
pane gets what it got before. A kana commit was unchanged in Ghostty and iTerm2, and in
iTerm2 with Left Option at Normal Option+Enter and Option+Backspace sent the same bytes
(`0d`, `7f`) with level 1 as without. The iTerm2 Ctrl chords above came out the same
with Left Option at Normal and at Esc+. Ghostty sends CSI-u for Ctrl+- and Ctrl+Shift+\
unasked, so before the arms a Ghostty pane got the literal character (a `-` for Ctrl+-
in a Claude pane, seen by the operator); with them it gets the control byte, which is
inferred from the bytes and not yet seen in a pane. Level 2 and the kitty protocol were
rejected: they make banto the legacy encoder for every Ctrl and Alt chord on every
layout and need an off switch, and a killed banto would leave Ctrl+C dead in the shell.
A banto that is killed leaves level 1 on in its terminal, so Shift+Enter and Ctrl+-
arrive as sequences at the shell until `reset`. One consequence for the prefix: in
iTerm2 `=`, `1` and `9` pressed with Ctrl still held after the prefix arrive as the
character with Ctrl, and `resolve_prefix_key` takes those only with no modifier (or
Shift for `=`), so they stop firing; release Ctrl first. Not measured: kitty, WezTerm,
Warp, VS Code's terminal, tmux and ssh.

**One event, one ring.** The bell is rung for events, not for row marks, and does
not depend on what the list shows (a search that hides the Director's row does not
silence it). A member's wait rings once, when it is first announced: through its
Director's row when its pane was off stage, or on its own tile when it was on stage.
It does not ring again when its brigade moves on or off the stage with the wait
still standing: staging moves the mark from the row to the member's tile with no
second ring, and leaving a brigade for another with a wait that began on stage still
standing marks the row without one; the same holds for a lone session's BEL, whose
row is its own. A second member's wait rings even while the
Director's row is already marked; a second quiet fire under a quiet mark that is
still standing does not, being the same unlooked-at attention (the quiet fire rings
when its record is made). A wait ends when something is known about the pane that is
not waiting; or, for one that stood only on a BEL latch, when the latch is cleared,
whatever is known about its activity (a BEL has no activity word to say it is over);
or when its pane is gone (a pane later hosted under the same key is a new one). A
wait that begins again rings anew. A pane about which nothing is known for the
moment (discovery renamed it, or its process moved to another session id with `/clear`,
`/branch` or an in-pane `/resume`, and its row is not yet under the new id) says nothing either way, so a rename is not an event and the same wait does
not ring twice. Every ring is under the same 3-second cooldown as every attention
bell, which may swallow it.

Codex's session files carry no Waiting state, so beside the pane's own `blocked`
banto launches it with `tui.notifications` set to `approval-requested`,
`async-question` and `plan-mode-prompt` (with `bel` as the method and `always` as
the condition), so that a prompt waiting on the operator rings the child's BEL,
which the mark and bell above pick up. *Read in the Codex source at tag
`rust-v0.168.0`:* those three are TUI notification types (exec/edit/elicitation
approvals; a question the model asks; the plan-implementation prompt), and the
fourth, `agent-turn-complete`, is left out on purpose — the bell is meant to be
rarer than every turn, and it would ring for every member's turn with the operator
in the pane; a lone Codex pane that went quiet rings through banto's own record
instead. *Measured 2026-08-06 on `codex-cli` 0.146.1 (see
`crate::launch`), with the list as it was then, `approval-requested` alone:* a plain
turn rang nothing; a turn forced to request approval rang exactly one bare BEL with
the condition `always` and none with Codex's default `unfocused` (Codex counts a
banto-hosted pane as focused whatever the operator is looking at). The two names
added since were not part of that measurement, and Codex's own approval heuristics
decide how often an approval is asked at all.

**The quiet brigade's bell.** The operator's reason: a brigade going quiet is the
moment his input is wanted, and it is rare enough to deserve a sound. It rings the
same host bell under the same cooldown as the mechanism above, and marks through a
record of its own (see *Effect* below) rather than through a pane's latch.

- *Watched:* every brigade whose Director is hosted; its members are every hosted
  member (the Director, the Workers, a Goinkyo). A hosted pane in no brigade is
  watched on its own (*A session in no brigade*, below).
- *Fires* when every member's sample is idle and has been for 5 seconds
  (`BRIGADE_QUIET_SETTLE`), counted from the later of two moments: (a) the start of
  the unbroken all-idle stretch — the last member becoming idle, or the set of
  hosted members last changing (a member hosted, gone, or relaunched under the same
  key restarts it; a key that merely changes for the same process, as discovery or a
  `/clear` do, does not); and (b) the last time banto woke a hosted member or
  gave it a first prompt when its process spawned. It also needs the
  brigade to have been *armed* by real work since it last fired or since banto began
  watching it (next bullet), so a brigade that never did anything does not ring and
  one that fired does not ring again until someone works; a change of members
  neither sets nor clears that. The decision is made at the end of the tick, after
  the relay has decided whether to wake, so it never fires in a tick in which banto
  wakes a member of that brigade; sampling is about once a second, so the wait
  is met between 5 and 6 seconds after its start. Why: a Worker that reports ends
  its own turn before the relay has woken the Director, and the
  Director only reads busy in a later sample, so for a moment the whole brigade is
  idle with work still in flight; the bell must not ring just before the brigade
  starts working again. A nudge the relay holds back writes nothing and so moves
  this counting not at all; what keeps the bell from ringing while it is held back
  is the unread mail itself ("Mail on the way", below).
- *Armed by real work:* a member reading not idle while its process is still
  starting up delays the bell like any not-idle reading (it breaks the stretch) but
  does not arm it. A not-idle reading arms the brigade only from a process that has
  been sampled idle before (from the next sample on) and is past its start-up (the
  first 10 s after the process started, `PROCESS_START_GRACE`: "Decision
  (2026-11-14): start-up is not work"), or that was given work at or after its
  start, at any age — by the operator's keys or a paste forwarded to it (no mouse
  event), or by banto's own nudge or first prompt; input written under the same key
  before this process started does not count. Work still going when the grace ends
  arms at the first reading past it. Per process, so a relaunch under the same key
  starts over, with a new grace and with the previous process's stamps of work given
  dropped when the new one is spawned (the relay's record is kept), and a key rename
  keeps what the process had, including its start; the Director is covered like any
  member, and a pane with no recorded start has no grace to wait out. *Why,
  measured:* in the operator's trial on 2026-11-13 (event recording), opening a
  brigade of resumed sessions rang the bell about 5 seconds later with no work done:
  resumed Claude sessions read not idle for one to two seconds while starting (run
  A: all idle 6.1 s after a spawn at 2.1 s; run B: all idle 3.2 s after a spawn at
  0.9 s). *Known consequence:* a resumed member that starts working on its own,
  never touched and never seen idle, does not arm the bell that first time, and
  self-started work that ends within the first 10 s of a process does not arm it
  either.
- *Observed 2026-11-15 (a field observation, not a decision; nothing was changed for
  it):* a Claude session's context auto-compaction (28.6 s, unprompted, 54 minutes
  after its last turn) read as busy, armed the watch as self-started work, and the
  brigade rang when it ended. The bell log said `quiet_recorded` and a replay
  reproduced it. Of the 40 not-idle episodes in that 63-minute run it was the only
  one not preceded by a write into the pane.
- *A background command:* a Claude member whose live file says `shell` reads
  background, and the watch takes it as it takes not idle
  (`Quiescence::is_working`): it breaks the idle stretch and arms the brigade from a
  process that qualifies, as work does, so a brigade with a command left running is
  not quiet, and a request spends the same quiet either way. Only the tile and the
  quit prompt tell it from work. By construction, pinned by engine tests; no
  observation on a running brigade is recorded here.
- A member whose state is *unknown* blocks it and breaks the idle stretch: silence
  is not claimed on missing information. A *waiting* member is not idle.
- *A dialog the operator opened:* a Claude member that is `waiting` with
  `waitingFor` exactly `dialog open` reads unknown ("Is it idle?"), so it holds the
  quiet stretch and never arms the bell by itself. Why: before, opening and closing
  `/model` in an idle brigade made the member read waiting, then not idle, which
  armed the brigade, and the quiet bell rang five seconds after he closed it
  (confirmed by a test on the old engine). Known limit: a brigade with a dialog left
  open cannot go quiet until it is closed. Not measured: a permission prompt's
  `waitingFor`, a dialog the product opens by itself (it would read the same), a
  dialog opened over a running turn (busy wins).

- *Mail on the way:* a brigade is not quiet while a hosted member has unread
  mail the automatic relay can still deliver, including an issued Claude wake
  awaiting receipt. The idle streak, cooldown, and attempt cap govern delivery.
  A wake held after its receipt window, exhausted attempts, or manual relay leaves
  the brigade waiting on the operator and does not hold the bell. Mail counts as
  pending only if *this tick's* observation of that member says it has some;
  nothing is carried over from an earlier tick, and a member
  the tick did not observe has no mail as far as the bell knows.
- *A first turn still expected:* only a freshly added Codex Worker and a freshly
  summoned Goinkyo are given a first prompt by banto, on their command line (see
  "Brigade"); a Claude Worker, the Director and a resumed member are not, and are
  never expected to have a first turn. From the moment such a pane is spawned until
  its first-turn watch stops holding — a Codex pane's session discovered; a
  Goinkyo's session row showing a first user message, or its live file reading
  `busy`; the pane gone; or the notice given, 15 s after its process started —
  a member whose sample reads idle counts like an unknown one: it blocks firing and
  breaks the stretch. Why: a newly started member can sit idle with its first
  prompt not yet taken (a trust question, a first-run dialog) for longer than the
  settle time, and the bell must not ring while banto's own prompt has not
  started its turn. The stretch then runs from after the watch stops holding, or
  from banto's last wake of the member, whichever is later. Not held, though the
  entry stays — the brigade then really is waiting on the operator, which is what
  the bell is for: the notice has been given (reported once, below), so the pane
  needs an answer to what it shows, or the operator's own first line.
- *Effect:* it records the brigade as wanting the operator (memory only) and, from
  that record, marks the Director's row in the list (the waiting-colour dot, counted
  in `waiting N`; a staged Director's tile reads the same Waiting row) and rings the
  host bell under the 3-second cooldown, whether or not the brigade is on stage and
  whatever the operator is doing in another brigade; the ring is made when the
  record is made, so a second fire under a mark still standing (not yet looked at)
  records nothing new and is silent. A Director's decision request makes the same
  record with its own cause and spends this watch's next quiet point ("Decision
  (2026-11-15)"), so one record per brigade covers both. Not while the Director's
  pane is effectively focused (the selected pane and banto's window focused) — there
  every turn the Director ends would otherwise ring; with the window in the
  background it marks and rings, and with `F4` on the bell rings while he is in the
  pane. A fired brigade is spent either way: being in the Director's pane does not
  save the ring for when the operator leaves it. The mark ends when the operator
  reaches the Director's pane, which staging the brigade does, without a second
  ring; the record of a brigade whose Director is no longer hosted, or that is
  disbanded, is dropped. Until 2026-11-14 the fire latched the Director's pane
  instead, and so reached the operator only for a staged brigade ("Decision
  (2026-11-14): an off-stage brigade speaks through its Director's row"). A brigade
  whose Director is not hosted is not watched. A brigade is judged only in a tick
  whose relay observations include its Director (the store was read this tick and
  still has the brigade, and the Director is hosted with a session), and the
  observation is about the pane banto itself holds for that member: the pane is
  hosted and banto's own membership for it is the same brigade and the same member
  token. Any other observation is ignored by the bell — for "Director observed" and
  for "unread mail" alike — and so only delays it; the reason, found in review, is
  that one taken at face value could mark a brigade as observed, or mail as unread,
  through a pane that is not that member (a tick gathered just before a session-id
  change the core has already applied). In a tick without that observation — a
  roster that could not be read, or the brigade gone from the store by any path —
  nothing fires and the quiet stretch starts over; the armed state is kept. A
  disband in flight does not fire and its watch is kept as it was; a successful
  disband ends the watch (what was kept for it is dropped with it); a failed one
  leaves it watched. A brigade being closed does not fire either, and its watch is
  dropped once its Director's pane is gone, like any brigade with no Director
  hosted. A former Director left
  open on its own never rings for the brigade that is gone (its pane keeps the
  membership maps it was staged with, which is why the test is observation, not
  those maps). A brigade formed again around the same Director is a new brigade and
  starts fresh. Consequences: during a roster outage of any length nothing rings,
  and the count starts over when observations return; a Director hosted before its
  session is discovered is not observed, so its brigade is not judged until
  discovery completes.
- *A session in no brigade* (2026-11-27, "Decision (2026-11-27): a session outside any
  brigade that goes quiet rings and marks too"):
  - *Watched:* every hosted pane, Claude or Codex, that is not a live member: banto's
    membership maps name no brigade for it, or name one that is being disbanded (a
    disband leaves the surviving Director's pane open with those maps, so their
    presence alone says nothing). Workers whose Director is not hosted stay
    unwatched, as does a pane of a brigade lost from the store by another path.
  - *Fires* by the same rules as a brigade, as a watch of one pane: 5-second settle
    from the pane's own all-idle stretch, armed by real work (seen idle and past
    `PROCESS_START_GRACE`, or given work), unknown blocks, a dialog the operator
    opened reads unknown, judged at the end of the tick. A session opened only to
    read stays silent. One function judges both (`judge_quiet`); the brigade's gates
    (mail on the way, a first turn expected, observation of the Director, a request's
    spent point) are the brigade's and a lone pane has none. Per process, keyed by
    its spawn number, so a relaunch under the same key is a new pane and a key rename
    keeps the watch.
  - *A background command* reads quiet here, not work (`solo_reading`), and stays
    work in a brigade. Codex cannot make the distinction, as its own `working` report
    includes background terminals, so a lone Codex pane with one running is not quiet.
  - *Effect:* the record is made when the pane fires, marks the session's row (and
    its tile, if staged) through the same set the Director's mark uses, and rings the
    host bell with a banner `"<title>" went quiet` (` (+N more)` when several fire in
    one tick; the lowest id is named) under the 3-second cooldown. A second fire
    under a mark still standing is silent. Not while the pane is effectively focused
    (the selected pane, banto's window focused); a fire there is spent, not saved for
    when he leaves. With `F4` on it rings with the pane focused, bell only, no mark
    (cause `pane_quiet_focused`). A pane staged alone with the focus on the list marks
    and rings. The mark ends when the operator is effectively focused on the pane,
    and is dropped with the pane or if the pane becomes a member.
  - *Known costs:* a permission wait within 3 seconds of a quiet ring is marked but
    silent, with no banner; focus is judged at the fire, so leaving a pane within 5
    seconds of a turn he watched end rings for it; a solo Codex pane keeps the key of
    its first thread ("Codex data sources", *Not covered*), so the mark and the
    banner may name the old thread.
- *The principle:* the bell decides only from what the tick observed. Why: a
  remembered "unread" or "exists" could hold or ring forever once the thing it
  described could no longer be checked (found in review).
- *The switch:* the function key `F4` — one keystroke from the list or from a pane,
  taken by banto like `F2`/`F3` and not forwarded to the agent — toggles "ring even
  while the Director's pane is focused", or a lone session's pane (above) — the bell
  only, under the usual cooldown, no mark (a focused pane never carries one); every
  other case is unchanged. The status line says which way it went (`quiet bell:
  on, it rings even while a Director's or a lone session's pane is focused` /
  `quiet bell: off, it stays silent while a Director's or a lone session's pane is
  focused`), and while it is on the badge `BELL ALWAYS` stands on the status bar. It is persisted (`ui_prefs`, key `bell_when_focused`; see "What is
  kept across a restart") and is off by default and when the stored value is
  unusable. It is deliberately a runtime switch and not a `config.toml` key: whether
  the operator wants the sound depends on what he is doing, and he wants to change
  it while running. It is a function key rather than a prefix chord because he wants
  to flip it casually, in one keystroke, while working.
- *Known limits:* the rule trusts each product's own report. A Codex member is read
  from its pane's report when it has made one (so work left running after its turn
  reads working, per the Codex source; not yet observed on a real session) and
  otherwise from its rollout, where a command left running reads idle ("Is it
  idle?"); a TUI displaying another thread than the member's would mislead; and
  sub-agent activity is not tracked.

**ConPTY caveats** (`docs/notes/embedded-pty-spike.md`, 2026-07-22 spike plus
2026-07-24 dogfooding, all on Windows): never answer the outer terminal's own
DSR/DA queries (that traffic belongs to ConPTY probing banto's real terminal,
not the hosted child — answering leaks garbage into the child's stdin and
corrupts its repaint on resume); a chunk boundary can carry meaning (the
the earlier typed relay needed a delay between its line and Enter); a child's exit produces no EOF on some
paths, so an active waiter thread is needed rather than relying on read
returning empty. The spike's own "not yet verified" list, stated plainly
rather than glossed over: resize-under-stress and non-Windows behavior beyond
one dated Unix teardown follow-up (`docs/notes/embedded-pty-spike.md`,
2026-07-25 addendum — a measured comparison of graceful vs. force-kill
teardown timing on that platform). Mouse forwarding into children was also on
that list and has since landed: `Screen::wants_sgr_mouse`
(`crates/banto-core/src/screen.rs`) gates whether a wheel/click event
reaches the child's own SGR mouse mode instead of banto's own pane-scroll,
tested by `wheel_over_a_pane_that_wants_sgr_mouse_is_forwarded_not_consumed`
(`crates/banto-core/src/engine.rs`).

**Scrollback** was on that unverified list and turned out to fail outright: a
Codex pane kept no scrollback at all. Fixed by depending on
`portable-pty-psmux`, a fork of `portable-pty`, rather than the crates.io
original — measured 2026-08-02 with the same Codex binary, prompt and
geometry on both sides: no scrollback with vanilla, 191 lines with the fork.

**Why the fork fixes it is still open.** It differs from vanilla in three
flags (`PSEUDOCONSOLE_PASSTHROUGH_MODE`, `RESIZE_QUIRK`, `WIN32_INPUT_MODE`)
and that A/B swapped the crate whole. Passthrough was written up as the
mechanism and has since been ruled out: on 2026-08-07 the fork was held
constant and only `PSMUX_NO_PASSTHROUGH` varied, with the crate's own logs
confirming the flag really was on in one arm and off in the other, and the
scrollback count was identical across all four runs. The other two flags have
no toggle and remain untested. See `crates/banto-io/src/pty.rs`'s
`PortablePtyHost` doc for the details and for two traps a re-measurement
needs to know about.

## Brigade (Director/Worker cells)

A brigade is an internal operational cell of one Director session and its
Worker sessions (formed with at least one; dismissing Workers can later leave
it with none), hosted together as tiled panes in the emporium
(`crates/banto-io/src/store/migrations.rs` v4 migration comment). It is a
separate concept from groups (the user's own project/phase filing): a brigade
is a live operational unit, not a filing category. A session belongs to at
most one brigade, and a brigade has exactly one Director — both are "layered
in code, not a schema constraint" (same comment, verbatim).

**A third role, Goinkyo, exists in `BrigadeRole` and the messaging rules
below** — the retired elder called back in to arbitrate a Director/Worker
disagreement or to think a design or a course through, addressable by name but never a broadcast recipient (see
`send_to_peer` below). A Director calls one in with the `consult_goinkyo`
MCP tool (see "MCP mediation server" below), which files a written
consultation request and creates the member row; once a tick observes that
row with no session id yet, it is auto-spawned the same way a fresh Worker
is, for any brigade whose Director's pane is hosted, on stage or not (a Claude
Goinkyo reads `[brigade.claude] goinkyo_model`/`goinkyo_effort`/
`goinkyo_permission_mode`/`goinkyo_disallowed_tools` below, a Codex one
`[brigade.codex] goinkyo_model`/`goinkyo_effort` and nothing else; the model and the
effort only because this is a creation, see "Model and effort: only when a session is
created"), briefed from `goinkyo_prompt` with
`{request}` substituted for the consultation file's path. The spawn is
attempted at most once per consultation (`EmporiumState::goinkyo_pane`, one
guard per brigade, mapped
to the `SessionKey` that spawn used): a failed attempt is not retried
automatically. A tick looks at every brigade the store lists and every one banto
has a Goinkyo pane recorded for, and spawns only where the Director's pane is
hosted; a Goinkyo row of a brigade nobody is running, left by an earlier run, is
not started at startup. The working directory is the
Director's, read from its roster row as staging reads it (`.` when that row is
not resolved yet). The pane is the Goinkyo's from the moment it is spawned, under
its placeholder key: both ownership maps (its token and its brigade) are written
with the open, so the quiet-bell watch counts it and holds the brigade's bell
while its first turn is expected, staging the brigade once the pane has landed finds it
instead of counting the member missing (staged in the instant between the spawn
and its landing, the status line still counts it missing, though the pane joins
the stage when it lands), and a wait of its own shows on its Director's row. A row with no pane
(no hosted Director) stays outside the quiet watch, as before. A spawn that fails
leaves no watch behind. Not measured yet: a Goinkyo off stage that stops
at Claude's directory-trust dialog may read as unknown, which holds the quiet bell,
so nothing would ring for that brigade until someone answers the dialog.

**Worker tokens.** A Worker's token (`worker-N`) is its identifier — what every
address, preference and store row is keyed by — and is never reused within a
brigade, in the manner of `AUTOINCREMENT`: the brigade remembers the highest Worker
number ever issued (`brigades.worker_seq`, schema v16), and the next Worker is
`max(that, the highest `worker-<n>` among its current members) + 1`, chosen and
inserted by `Store::add_worker` in one `BEGIN IMMEDIATE` transaction (two processes
adding at once get different numbers). Formation goes through the same counter (N
Workers leave it at N), as does the emporium's add-worker, and numbers stop at nine
digits — the largest the parser reads back — after which adding is refused ("this
brigade has run out of Worker numbers"), a stored counter outside the range being
clamped to it (negative reads as 0, above reads as the bound); they are the only
paths that create a Worker row. So dismissing the highest-numbered Worker, or every
Worker, does not hand a number back, and a dismissed middle Worker leaves a gap that
stays. A brigade older than the counter has it backfilled with the highest
`worker-<n>` among its current members; the numbers of Workers dismissed before that
were never recorded, so such a brigade can hand one of those out once. A disbanded
brigade's counter goes with it; a new brigade has a new id and starts at 1. Between
them these keep apart the placeholder keys that creations are made under,
`new-worker::<brigade>::<token>`: brigade ids are never reused (`brigades.id` is
`AUTOINCREMENT`, and a store test pins that a deleted brigade's id is not issued
again) and a Worker's number is not handed out twice within a brigade, so two
Workers never share a placeholder key. The exceptions are the ones named here: a
brigade older than the counter can hand out, once, a number that a Worker dismissed
before the counter existed held (the Worker it belonged to is gone, so it is a reuse
of a number, not of a live key — inferred, not tested), and a hand-edited store. The
Goinkyo's `new-worker::<brigade>::goinkyo` is the same key for each consultation,
one after another, never at once: there is one spawn guard per brigade. The
Goinkyo's token is the fixed `goinkyo` and *is* reused, by each consultation
(`dismiss_goinkyo`, then consult again, is a new member under the same token), so
everything filed under a dismissed member's token — layout, order, names, mail — is
still forgotten on dismissal: that bounds what is kept and keeps the next `goinkyo`
from inheriting it.

**Display names.** A member's token is its identifier and never changes. On top of it a Worker can have a *display name*, given by the
Director whenever it likes and changeable at any time (`name_member`, below), so
that the Director, its Workers and the operator can keep track of what a Worker
is for. Only a Worker can be named. The name lives in
`brigade_members.display_name` (schema v16, nullable, on the member's own row, so
a dismissed member's name goes with it). The
write is one store operation (`Store::name_member`): a single `BEGIN IMMEDIATE`
transaction reads the roster, finds the member by token, checks it is a Worker,
applies the rule and writes — so while it holds the write lock no other process can
dismiss or add a member between the read and the write, and two namings to one name
cannot both win (the second is refused it as taken). A name cannot land on a
replacement Worker, since a Worker's token is never reused; addressing by token is
the Director's only handle, as in `send_to_peer`. One
rule decides what a name may be (`banto_core::member_name`): reduced like any
text someone else wrote (`display_text`: one line, control and format characters
dropped), trimmed, at most 24 display columns, not empty (empty input clears the
name), no ASCII double quote (a name is shown inside quotes), no square bracket
(`[`, `]` delimit the message header `[from worker-3 "impl" — to you]`, which is
provenance an agent reads, so a name can never close it), not equal — in any
case — to another member's name in the same brigade, and not a token or
anything that looks like one (`director`, `goinkyo`, `worker-<digits>`, or any
member's token). The tool refuses a name that breaks it, with the reason; every
reader applies the rule again — the store's roster reads and its single-member read
alike, and the core on everything it is told by an event (a brigade's names are
resolved as a roster before they are installed, join order deciding) — so a stored
or stated value that fails it, old data or a hand-edited row, reads as no name, and
of two members holding the same name only the one that joined first does. The
characters a name may not contain, and why each, are listed in the
`banto_core::member_name` module doc.

`goinkyo_permission_mode` defaults to `"auto"`, not Claude's own default of
`"manual"`: nobody is at an unattended Goinkyo's keyboard to answer a
permission prompt, and `manual` (like `"plan"`, whose own design still exits
through a human approval at the end) reliably stops there. Not a guarantee
of unattended operation either — Claude Code falls back to its ordinary
confirmation flow after repeated denials even under `"auto"`, and that flow
stops the same way `"manual"` does.

`goinkyo_disallowed_tools` defaults to `"Edit,Write,NotebookEdit"`
(`--disallowedTools`), passed on a resume too, not just a fresh spawn — same
reasoning as `goinkyo_permission_mode` above, since which tools a Goinkyo
may use is a property of the role, not of whether this particular launch
happens to be fresh or resumed. It exists because `"auto"` changed what
"unattended" means: under `"manual"` an edit stopped for approval nobody was
there to give, under `"auto"` it doesn't, so an unattended Goinkyo could now
write to the same working tree the Director is using without anyone having
agreed to that. Not containment — Bash stays available, so this is a
deterrent against that drift, not a defense against a hostile session — and
not free: it also blocks whatever a scratchpad or memory write would use.

The briefing alone is not a turn: Claude Code does nothing with a system
prompt until it receives one. So the Goinkyo is created with a fixed, ASCII-only
first prompt (`GOINKYO_FIRST_PROMPT`) as the positional argument of its command
line, after every flag and past a `--` (measured: a prompt straight after
`--mcp-config <path>` is refused as a value of that flag), and no key is typed into the pane. A Codex Goinkyo gets the same
sentence after `-C <cwd>` ("What a Codex Goinkyo is" above). A resume carries none,
as it carries no `model` or `effort`.

The prompt counts as work given at spawn, and the pane is watched until its first
turn is confirmed. A Claude Goinkyo is identified by its live file before any turn,
so discovery says nothing here: its session row showing a first user message
confirms it (a slash command run in the pane, `/model` or `/help`, gives the
session a row with no preview before any turn, and confirms nothing), as does its
live file reading `busy` (the file saying so, not a pane that merely is not idle,
which `waiting` is as well). A Codex Goinkyo is confirmed by discovery. If neither
has happened 15 s after its process started, the status line says so once
(`<name>: its first prompt started no turn 15s after launch — answer what the pane
shows, or type its first line yourself`; for a Codex pane whose own report showed a
turn, `<name>: took its first turn but was not identified — banto's hook did not
run, most likely because Codex does not trust it`) and the brigade's bell is no
longer held for it. Nothing is typed or retried. While the watch stands the relay
does not nudge the member: a nudge would be a turn of its own and hide whether the
first prompt started one, and the relay observes only members with a session id.
A Claude Worker never needs a first prompt: the operator gives it its own first
turn by typing into its pane themselves, which nobody does for an unattended
Goinkyo.

**Ending a consultation** removes the Goinkyo's member row, which releases
the guard above and — the next time a tick observes a brigade in use (its
Director hosted, or a Goinkyo pane recorded for it; on stage or not) with no
Goinkyo row at all — kills whatever pane was tracked for it (and unstages it
when it is staged), the same way dismissing a Worker already closes its pane. Two ways
to end one: the Director's own `dismiss_goinkyo` MCP tool (see "MCP
mediation server" below), or the operator picking Dismiss from the
prefix-`x` confirm dialog on the Goinkyo's own pane — the same one-step
dismissal a Worker's pane has. Both end in the same store operation
(`Store::dismiss_worker(brigade, "goinkyo")`); the MCP tool then relies on the
next tick finding the row gone, while the operator's path also unstages the
pane at once and forgets what the core kept for the token — the tick's later
`NoGoinkyo` still releases the one-shot spawn guard and asks to end a pane that
is already on its way out (a no-op: one request, one deadline). Neither removes the consultation's request file at
once; the data directory sweep does (see "Working files of ended members"
below), and the next consultation overwrites it in the meantime.

**The Goinkyo's session is archived, and named, when its row goes.** Once the row is
deleted nothing hides the session any more, and it would come back to the list as
an ordinary row titled with banto's own first prompt ("[banto] This pane just
started as your brigade's Goinkyo."); the operator had been burying every one of
them by hand with `d`. So `Store::dismiss_worker` and `Store::delete_brigade`
(a disband takes an open consultation with it) insert the id into the `archived`
table in the same transaction that deletes the row, with the statement
`archive_session` uses, so an id already archived keeps its first archive time.
The role and the id are read from the row inside that transaction, never from the
token the caller passed: the exited-Worker path comes through `dismiss_worker`
too, and a Worker's session is never archived. The row is then listed only at the
archive level (`a`), marked as any archived row is, and `D` restores one session.
Because the archive is part of the removal, the core asks for a reload with every
answer that un-hides the row (the prefix-`x` answer and the disband answer
always; the answers that merely refresh the hidden set — a member's session being
recorded, an exited Worker's removal — when an id left it, which is how a
consultation the Director ended from its own process is marked): the mark is only
ever set by a reload, and without one the row would be listed unmarked until the
next. The tick that finds a Director-ended consultation's row gone and releases
its pane asks for one too — once per consultation, since only the tick that finds
a pane still tracked gets that far — so its session does not stay hidden until
some unrelated reload. A Goinkyo whose pane had already died is not tracked any
more, so it gets no such reload: its session waits for the next one (any
transcript write under the agent homes brings it, the filesystem watch debounced
by 250ms) and is hidden at every reveal level until then. A reload reads the hidden member ids before the archive
marks: the dismissal writes both in one transaction, and this order can only ever
see an id hidden and archived (stale), never unhidden and unmarked.

This is always on and has no setting: it is the operator's standing instruction
(2026-11-20) for what a dismissed consultation leaves behind. Three things follow
from how it is done:

- The `archived` table holds one fact per session and cannot tell the
  operator's `d` from banto's archive. The `consultations` table can: a session
  listed there had its consultation ended by banto, which archived it in that same
  transaction, and the record stays when `D` removes the archived row. So an
  archived session with no `consultations` row is the operator's own `d` (or an
  old or unnamed consultation, below). Nothing yet lists "every consultation" as
  one action; `D` restores the sessions one at a time.
- Some Goinkyo sessions stay unarchived and show as ordinary rows: one
  dismissed before a session id was bound to its row (it has no session to bury
  yet), and an *earlier* id of one whose session moved in place — `/clear` in its
  pane replaces the id its row holds (`MemberSessionForked`), and only the id the
  row holds at removal is archived. The operator buries those with `d`.
- A wrong binding archives the wrong session. A Claude pane's session is bound
  by the process id its live file names; only when that finds nothing does
  discovery falls back to a session that appeared in the pane's directory since
  it was spawned (`poll_discovery`). A session the operator started in the same
  directory in that window could be bound to the Goinkyo, and would be archived
  at its dismissal; it is not deleted, and `D` restores it.

**A consultation's title.** The Director gives each consultation a `title` when it
files it (`consult_goinkyo`), which is stored on the Goinkyo's member row
(`brigade_members.consult_title`, written in the transaction that adds the row).
Deleting the row would lose it, so the transaction that archives the session
(`archive_goinkyo_sessions`, in `Store::dismiss_worker` and `Store::delete_brigade`)
also copies the session id, the title and the time into `consultations`, only for a
row that has a session id and a title, with `ON CONFLICT DO NOTHING` like the archive.
The title is not stored on `archived` because `D` deletes that row, and restoring
the session is exactly when the name is wanted.

Every load of the session list, the startup one and each reload, then names those
sessions: `apply_consultation_titles` sets the title of a session that has a
`consultations` row to "Goinkyo: <title>", the label being code
(`banto_core::consultation::CONSULT_TITLE_LABEL`), not stored data, so the word can
change later. It acts on the sessions as the provider found them, before they become
list rows, because it needs one fact the rows no longer carry
(`SessionMeta::title_is_custom`) and `SessionRow` is unchanged. Search matches the
title like any other, so typing "goinkyo" lists every consultation. The precedence is
the operator's own `/rename` (a Claude `custom-title` record, which sets
`title_is_custom` and is never replaced), then banto's title, then what the provider
derived (Claude's `ai-title`, the first user message). `title_is_custom` is `false`
for every Codex session: Codex's title is already a pick among three sources and
nothing in the chosen string says whether a person wrote it, so a consultation's
title always applies to a Codex session. A title is recorded against the session id
alone, whichever product the Goinkyo ran as, so a Codex Goinkyo is named like a
Claude one. Of the `goinkyo_*` settings only `goinkyo_permission_mode` and
`goinkyo_disallowed_tools` are Claude-only (Claude flags, left off a Codex launch);
the model and the effort are read per product (`goinkyo_model_for`,
`goinkyo_effort_for`). The title is read before the hidden ids and the archive marks,
so a dismissal landing in between yields a session archived and not yet named in that
load, never named and not archived; the next reload has both.

The limit of 24 columns is the member display name's (`MEMBER_NAME_COLUMNS`, which has
to fit a tile's title row), and with the 9-column label the whole is 33, inside the
34 the list has at the default sidebar width (36 less the border). A row has fewer
columns than that for the title: the fixed slots (dot, pin and role) are 8 columns in
the flat view and 5 when the list is grouped, the gap before the age is at least 2,
and the age is 2 or 3 columns ("5m", "now", "12m"). The title therefore gets 21 to 22
columns flat and 24 to 25 grouped, and a row shows 12 to 13 (flat) or 15 to 16
(grouped) columns of the Director's words behind the label; 12 and 15 are the
figures that always hold, and the tool's description quotes them. A limit that fit
there would be 12, too few to say what a consultation is about, so the description
instead tells the Director to put what identifies it first. Only the 9 + 24 ≤ 34
arithmetic is pinned by a test; the row widths are read from the list's layout.

`banto list` does not name them: it reads the sessions with no store, so it prints
the provider's title for a consultation's session, not "Goinkyo: <title>".

The naming covers what the archive covers, and no more: a consultation filed before
v20 (no title), one dismissed before its session id was bound (no session to name), and
an id the session was moved away from (the earlier id after `/clear` or
`MemberSessionForked`; only the id the row holds at the end is named) keep the
provider's title. Those are the same gaps as the archive's.

That dialog decides in two separate stages, not one, both role-based now:
*whether the confirm dismisses* anything reads the focused pane's member token
in a staged brigade (a Worker's or the Goinkyo's, never the Director's) — not
the pane's position, and not whether the Director's own pane is currently known:
a Worker is plainly a Worker either way. (Not dismissed, the confirm only ends
the process: a single non-brigade session, and a pane of a staged brigade the core
holds no member token for. The Director's own pane never opens this dialog: its
prefix-`x` is the close dialog ("Closing a brigade"), decided by the same token. A
Director that survives its brigade's disband keeps its token and leads nothing, so
it is a single session to this key.) `panes`' own order is display-only and best-effort (a convenience
`update_spawned` attempts on arrival, director-first when it can, never
load-bearing): `Store::brigade_members`' `ORDER BY` puts the Director
first and the common formation path preserves that into `panes`, but a
resume where the Director's own pane needs a fresh `Cmd::OpenEmbedded`
while another member's is already open can still append them out of that
order (see `engine.rs`'s `stage_brigade`/`update_spawned`) — this no longer
matters for correctness, only for which pane a fresh operator's eye lands
on first. *Whether a confirmed Dismiss actually deletes anything* is a
separate, later check on the member's real role from the store
(`update_membership_resolved`), which refuses for a Director regardless of
what the dialog showed — and, like an answer that names no member at all, now
says so in the status instead of doing nothing — still the check that actually
guards deletion; the two stages agreeing is what closes the old UX gap
(Dismiss missing, or offered, on the wrong pane) that a position-derived
first stage used to risk. A disband is noticed a tick later too: the
brigade's roster reads as empty, so its Goinkyo row reads as gone, the guard is
released and the end names a pane the disband already ended (a repeat: it asks for
no second hang-up and keeps the first deadline).
**Reopening a
brigade around an already-discovered Goinkyo (one that already has a
session id, resolvable to a real row) already works**, for free, through
the same resumed-member path a Director's or Worker's own closed pane
reopens through (`stage_brigade`) — `--permission-mode` and
`--disallowedTools` carry on a resume as on a fresh spawn (a Worker's
`--autocompact` does too, `worker_autocompact` above), because they answer
"who's here to click 'allow'" and "what may this role attempt", not "what should
this session think with"; `--model` and `--effort` do not (2026-11-14: a session
keeps what it last used, so a Goinkyo reopened after a restart is on its own
model and the effort from the operator's own settings (Claude's, for a Claude
Goinkyo; a Codex Goinkyo's launch never carries either on a resume), not the
creation flag;
"Decision (2026-11-14)"). A Goinkyo that was never discovered
(its pane died before it had a session id) does *not* reopen through that
path — `stage_brigade`'s undiscovered-member branch is Worker-only — but
stays a fresh-spawn candidate for the ordinary tick mechanism above for as
long as the brigade's Director is hosted (a creation, so it gets its model and effort).

**A third case — a stranded Goinkyo — sits between those two.** A Claude
Goinkyo can have a session id (its own discovery already ran once) that still
resolves to no row: Claude Code writes no `projects/*.jsonl` transcript
until a session's first turn, so a Goinkyo that never got as far as its first
turn (closed, or the operator's machine restarted, before it ran one)
has a real id but nothing `app.row_for_id` can find — permanently, not just
this tick. Left alone this reads as `missing` forever: the session id never
clears on its own, so the ordinary tick mechanism's `AwaitingSpawn` check
(which only fires on no session id at all) never sees this member as
spawnable again — a consultation the operator can't restart short of
dismissing it outright and filing a new one. `stage_brigade` now resets the
session id back to `None` for exactly this case, which lets the next tick's
`AwaitingSpawn` restart the very same consultation (its request file
outlives this, kept until dismissal) through the ordinary spawn path — the
Goinkyo analog of a Worker's own disposable, respawnable design. The one
trap this has to dodge: a pane can be alive under the id key already
(`Cmd::RekeyPty` renamed it) while `app`'s own row list simply hasn't caught
up yet with the not-yet-written transcript — that Goinkyo isn't stranded at
all, just momentarily unresolved, and resetting its session id in that
window would sever a *live* member from the row identifying it: its own
`_mcp` connection resolves who's calling through `brigade_of_session`,
keyed on that same session id, so clearing it would break `send_to_peer`/
`check_messages` for a Goinkyo still mid-consultation. `stage_brigade` tells
the two apart by checking whether a live pane already answers to that key;
if one does, it's reused, not reset.

A Codex Goinkyo is not stranded this way, and has a gap of its own. Codex writes a
session's `threads` row and rollout at its first persist, which is the first
prompt's turn, and banto discovers the session 1.03-1.17 s after that in all 8
measured runs (measured when the line was typed into the pane), so a Codex
Goinkyo's id resolves to a row from discovery on and a re-stage takes the ordinary
resume path, which carries no first prompt. (`threads.created_at` is a creation
stamp 2.6-3.8 s before the file exists, not the time the row was written.) What is
left is a window of up to ~40 ms, measured: in 3 of the 8 runs discovery came 25-39
ms before Codex had written the briefing and first-prompt records of that same
turn. A banto restart or a pane death inside it ends the turn before the
first-prompt record exists, and the re-stage resumes the Goinkyo without a first
prompt. Nothing handles that;
`a_codex_goinkyo_restaged_before_its_first_turn_is_recorded_is_resumed_without_a_first_prompt`
pins it as the current behaviour.

**Formation.** `B` on a selected session appoints it Director and auto-spawns
`workers` (config, default 1, clamped 1..=8) fresh Workers beside it. `b` spawns
one more Worker into the currently-staged brigade. `B` on an existing Director
opens a disband confirmation instead (Workers cannot be promoted to Director
directly).

Forming (or adding to) a brigade can pass through up to three sequential
confirm gates before anything is actually formed (`crates/banto-core/src/
engine.rs`; at most one is ever open at once). Each is independently skipped
when its own condition doesn't apply, so most presses of `B` show none of
them:

1. **The Director-to-be's own pane is already open.** Brigade wiring (MCP
   config for Claude, `-c mcp_servers.banto.*`/hook overrides for Codex — see
   "MCP mediation server" below) only ever travels through that launch's own
   argv, so a pane opened before formation can't carry it.
   `Modal::ConfirmDirectorReopen` — Enter kills that pane and re-issues
   formation only once the process is confirmed gone by `Event::PtyExited`.
   Lost output alone does not confirm that the process exited; banto waits
   for the wait thread before reopening it. Esc cancels the whole
   attempt. Placed first, ahead of the other two, because it is both the
   most disruptive of the three (running work in that pane is lost) and the
   cheapest to abort (nothing has been picked or written yet) — asking the
   operator to pick a Worker product first, only to then say the pane is
   about to restart anyway, would be backwards.
2. **`[brigade] worker_agent = "select"`.** `Modal::WorkerAgentPicker` asks, before
   there is anything to form or add, which product the Workers about to be created
   run as, and which model and effort they are created with; both `B` (forming) and
   `b` (adding one) open it, and its title says which: ` New Brigade — Workers —
   Claude ` / ` Add Worker — Codex `, with `Enter form` or `Enter add` in its hint
   (`Enter form|add Tab field Shift-Tab agent Esc cancel`). It opens on the agent
   confirmed last time, stored in `ui_prefs` (`last_worker_agent`; one value for
   both pickers and every brigade, written once, when it changes), or on the
   Director's own product when none is stored, with that agent's defaults in two
   one-line fields, Model and Effort. Tab (or Up/Down) moves between them; Shift-Tab
   changes the agent and refills both fields from the new agent's defaults,
   discarding what was typed; a field that is empty or only spaces passes no flag,
   any other text is trimmed and passed as typed, unvalidated. A Codex model stays
   as typed (`terra`): it is resolved to a slug when the session is created.
   Confirming creates those Workers with what the fields hold, once: only the agent
   is stored. With any other `worker_agent` there is no picker and the Workers get
   the resolved product's configured defaults.
3. **The Director's product or the resolved Worker product is Codex, and
   banto's own hook doesn't look trusted.** The Director is briefed by the
   same hook as a Worker, so a Codex Director with Claude Workers (`worker_agent
   = "claude"`, or `"select"` and Claude picked) is checked as much as Codex
   Workers under a Claude Director. A Claude Director with Claude Workers is not
   checked.
   `Modal::ConfirmCodexTrust` — Enter opens a solo pane running
   Codex's own trust-review startup and abandons this formation attempt
   outright, rather than waiting to resume it: Codex records trust as a hash
   of its own hook command, which banto has no way to reproduce or compare
   against (`banto_io::codex_trust`'s module doc), so it cannot tell whether
   an approval in that pane actually took — treating an unverifiable
   "probably fine" as ground truth is a mistake this project has paid for
   before. The operator presses `B` again once done. (Skipped, formation
   proceeding anyway with a status-line notice instead, on the one Codex
   installation banto cannot brief regardless of trust: its own executable
   path contains a space, which Codex's own hook launcher can't run a
   command from.)

A residual race the operator's own choices don't cover — something else
reopens the Director's pane in the gap between gate 1 confirming and the
store round trip actually forming the brigade — is handled without asking:
`update_brigade_formed` kills and rewires that pane unconditionally rather
than leaving a Director with no wiring at all.

**Unidentified Codex panes.** A newly created Codex pane may have no session id
until its first turn. While any such pane is unidentified, banto holds Codex
resumes, and formation or staging that would resume a Codex member, until
discovery or process exit resolves the uncertainty. If formation has already
been saved when this uncertainty appears, the brigade stays saved and the
operator is told so first ("Brigade saved — ", or they form it again and it
is saved twice), then what the pane is waiting for (below). This guard
reduces the risk of an unknown pane and a resumed session sharing a history.

Decision (2026-11-23): the refusal brings the pane that causes it forward. The
guard itself is not loosened (no timeout, no "open anyway"): until the pane is
named, a second resume of its session could be the double resume the guard
exists to stop. What changed is how it refuses. These entrances turn the
operator away for an unidentified pane — a Codex resume from the list, staging a
brigade with a Codex member that has no pane, forming a brigade (the `B` key,
its Director reopen, its trust check, and the saved brigade's staging) with a
Codex Director while one waits, and `x` on a Codex row with no
pane (which used to say "has no open pane", false when the pane is open and just
not tied to the row) — and all of them, and the shell's own guard on a Codex
resume, are one answer. It names the pane, shows it and gives it the keys (a lone
pane takes the stage; a pane on the stage is focused, its tile opened if it was
collapsed; a brigade member's brigade stays where it is), marks its tile title
` · unidentified`, and says on the status line that banto cannot yet tell which
session that pane is (it may be the very row that was asked for, so it is never
called another session): close it with the prefix chord and `x`, then press Enter
on the row again — the conversation stays in the list, and a row's resume
carries its id, so it is identified for certain — or send the pane's first
message. For a brigade member the line names the Worker and its brigade and
says to try again in a moment first, since its first turn's hook identifies it,
and then, for a hook that never lands (an untrusted directory, a path with a
space, a store that cannot be written), to remove it with the prefix chord and
`x` on its tile: a Worker is disposable. With several unidentified panes, the one already on
the stage is named, otherwise the one that has waited longest. The mark is only
for a pane that a refusal named, and goes when the pane is identified or exits;
panes that identify in seconds are never marked.

A Codex Worker that exits on its own while a pane is unidentified is not turned
away, because nobody asked: its reopen is held. Its tile stays on the stage,
empty, and its place in the roster is untouched; the status line says that the
Worker's restart is held and which pane it waits for, and that pane's tile gets
the same mark. Nothing moves on the stage or in focus (an automatic event never
steals either). When no Codex pane is unidentified any more, the reopen is made,
once, at the end of that same update, and the relaunch cooldown starts then, not
when the Worker exited. It is checked again just before: if the key has a
process, the member was removed or renumbered, its brigade is closing or being
disbanded, or its row cannot be resumed, the hold is dropped and nothing else
happens. Which brigade is on the stage by then is not asked: a Worker of a brigade
that is not shown is reopened when nothing waits, so it is when something did.
Enter on the held tile is the operator asking, and brings the pane
it waits for onto the stage like a refusal; other keys are not forwarded to a
tile that has no process. If the shell turns the reopen away anyway for a pane
its own tracking knows of and the core does not, it goes back to being held, and
is made again only after an event that can change what the shell tracks (a pane
ending, a pane identified), never on a tick, and once after each such event.
Enter on that tile, when no pane is unidentified in the core's view (so there is
no cause to bring forward), makes the reopen again at once: the operator's way
out of a wait that no event ends. Closing the brigade or dismissing the Worker
drops the hold.
(No path to that state was found other than a window of one drain of the event
queue, which that rule covers; the rule is there so that a state not found cannot
make the reopen spin.) A reopen whose process cannot be started removes the
Worker from its brigade exactly as one that exited twice is, with the reason in
the status line: a frame with no process behind it and a name on the roster that
nobody can reach is worse than a Worker that left. Any other reason it fails
(the banto executable was replaced while it ran, the MCP configuration could not
be written, the session is already running in another pane) says so and leaves
the frame and the roster, as any failed open does, for restaging to reopen.

For a solo Codex creation, discovery snapshots the Codex log database before
spawn and associates later log rows with the spawned PID and its process start
time; the unique associated thread must also be a new session in the pane's
cwd. Already claimed identities are excluded. An unavailable, replaced, or
ambiguous source leaves the pane unidentified rather than guessing. No
discovery has a timeout: a tracker lives as long as its pane and ends only when
the pane is identified or goes away. A brigade member is identified by the
identity its first turn's hook records, so that turn identifies it whenever it
happens and whoever takes it — banto's own first prompt or one the operator types.
While the first prompt has started no turn (the pane is stopped at a dialog), the
pane stays unidentified and the guard above stays on; the operator is told after
15 s, by the first-turn notice, not by a discovery timeout.

Solo attribution requires the PTY child PID to identify the Codex process; a
wrapper or absent PID can leave the pane unresolved. Process start times have
seconds resolution. Uniqueness covers associations through the caught-up log
high-water mark at that poll, not associations that might appear later. File
identity and a decreasing maximum log id detect some replacements or resets,
but not an in-place rewrite and refill. These behaviors have synthetic test
coverage; the original disappearance has not been reproduced in the field.
On 2026-11-16, after restarting the prepared banto, the operator observed that
brigade 23's title was correct and that the Director remained visible when they
created a new brigade named Testing. This observation does not establish the
cause of the earlier disappearance or reproduce its unspecified full sequence.

**Member identity.** Each member gets a banto-owned `member_token`
(`"director"`, `"worker-1"`, `"worker-2"`, ...) rather than being keyed by its
session id — a Worker is formed by banto *before* its agent product assigns it
a session id (it's auto-spawned), so the id has to be a nullable, filled-in-later
column (`brigade_members.session_id`) rather than the primary identity
(`crates/banto-io/src/store/migrations.rs` v7/v12 migration comments — v7
named the column `claude_session_id`; v12 renamed it back to `session_id` once
Codex became a second product it has to hold). The token is stable for the
member's lifetime in the brigade; its session id is not (unknown until
discovered, never reused across brigades).

**A freshly-spawned Codex Worker has no session id to discover until it runs
a turn.** Unlike Claude Code, which publishes `sessions/<pid>.json` the
moment it starts, an idle Codex process with nothing typed into it never
fires its `SessionStart` hook, never gets a `threads` row, never writes a
rollout file — there is nothing for discovery to find yet. So banto gives it its
first turn: the core creates the Worker with a fixed, ASCII-only first prompt
(`CODEX_WORKER_FIRST_PROMPT`, naming banto) as the positional argument of its own
command line, after `-C <cwd>`, and types nothing into the pane. Like `model` and
`effort` it is a creation-time value: a resumed Worker is given none. It is ASCII
because it travels as an argument, through `codex.cmd` on Windows, where
multibyte arguments were not verified. The turn it starts is what fires the
hook; the hook's own stdin carries the real session id, which `banto _hook`
records (`store::record_briefing`) for `poll_discovery`'s
`codex_briefed_session_id` to pick up. Only a briefing recorded at or after the
moment the pane's process was spawned counts: the column is never cleared, so a
member resumed or re-staged still holds the previous process's session id, and
taking that one would identify the fresh pane as the old session on the first
poll (the pane rekeyed to the old id, its first-turn watch dropped as confirmed,
the relay reading the old rollout). A briefing with no recorded time cannot show
it is newer and is ignored.

In the same `Spawned` banto stamps the prompt as work given to that process
(`last_prompted`, at the process start, which `was_given_work` counts with `>=`),
and watches the pane (`FirstTurnWatch`) until its first turn is confirmed: for a
Codex pane, by discovery. Nothing is written into the pane and nothing is retried.
If the session is not discovered 15 s after the process started
(`FIRST_TURN_NOTICE_AFTER`), the status line says so once, and which sentence
depends on what the pane reported. A pane whose own OSC 7501 report has shown
`done` or `error` took a turn and was not identified: `<name>: took its first turn
but was not identified — banto's hook did not run, most likely because Codex does
not trust it` (a Codex Worker is found only through the hook's own record).
Otherwise: `<name>: its first prompt started no turn 15s after launch — answer
what the pane shows, or type its first line yourself`, since a first-run dialog or
a trust question prints nothing while it waits. `working` confirms nothing and
never ends the watch, since Codex reports it while it starts as well. It does
change which notice is true: measured with a positional prompt, Codex prints no
report while a start-up dialog waits and reports `working` as the first turn
starts, 1-2 s after launch, so a pane whose last report is still `working` at
15 s is mid-turn and not stopped at a dialog. Nothing is said and the notice is
not spent then; when the turn ends in `done` or `error` and the pane is still
unidentified, the first sentence above is the one said. The notice is held back
while another status is showing, and then the member is no longer counted as
expected (the brigade's bell is no longer held for it); the entry stays, since a
first turn taken later still ends it by discovery. The trust registries gate
nothing here (see "Directory trust"). A positional prompt waits out a first-run
dialog and its turn runs once the dialog is answered (measured,
`docs/notes/codex-wake-spike-2026-11-23.md`).

**Lifecycle.** A Worker is disposable. Prefix-`x` on a Worker's (or the Goinkyo's)
tile asks once and *dismisses* it: it leaves the brigade for good — membership,
read cursor, and any mail addressed specifically to it, all gone — and its pane
ends; its session itself is not deleted (it can still be resumed on its own).
There is no "close the pane but keep the member": one with no pane has no tile to
act on, and too many tiles is what collapse and solo are for. A Director's tile
never ends alone from the keyboard: prefix-`x` on it closes the whole brigade,
which keeps everyone ("Closing a brigade"). A Director leaves only by disbanding
the brigade (`B`), which removes the whole cell: every Worker
and the Goinkyo end with it, wherever their panes are hosted, on stage or not
(each is picked by its own role, so even when staging could not find the
Director's session, the Workers still end; a pane whose open was in flight ends
when it appears), and the Director's pane, if it is open, stays open on its own as a solo
session (reached with Enter on its row, which shows the pane already running, never
a second resume). Disbanding a brigade that is not on stage leaves whatever is
showing. A **restart**
keeps everyone: staging reopens every member there is (resuming its session, or a
fresh spawn for a Worker with nothing to resume).

**Closing a brigade.** Every process the brigade hosts ends — the Director, the
Workers and a Goinkyo in consultation, on stage or not — and nothing is deleted:
the brigade, its members and their session ids, its mail and read cursors, open
requests and a consultation in progress all stay, and the close itself writes
nothing to the store. Afterwards it is as after a restart: Enter on the Director's
row stages it and resumes everyone, a Goinkyo in consultation included (it stays a
member, is not dismissed and not archived, and is not started again while the
brigade is closing). Unread mail stays unread, so a reopened brigade can start
working by itself, exactly as after a restart.

Two gestures ask. Prefix-`x` on the Director's tile; and `x` on the Director's row
in the list, which also reaches a brigade that is off stage or whose Director's
session was missing during staging — it needs only that some pane of the brigade is hosted, and says so
in the status line when none is. The list's `x` learns whether a row is a Director's
from the same membership read Enter and `B` use. The confirmation is its own
dialog: it says how many sessions end and names the ones not known to be idle, by
the quit question's own classification and wording ("Is it idle? (the quit
question)"), narrowed to this brigade's panes so the two cannot disagree. It is read
when drawn and again when Enter is pressed, not taken when the dialog opened. Enter
closes, Esc cancels. The panes counted are the ones the core's ownership map
(`member_brigades`) gives to the brigade and that have a screen, which is what
`hosted_panes_of` returns: a member opened alone from the list, with no ownership
entry, is a single session to it.

A brigade on stage empties the stage and hands the focus back to the list; one off
stage leaves what is showing and the focus alone. While the close is under way
(`closing`, the transient sibling of `disbanding`) the brigade cannot be staged
(a status line says it is still closing), nothing of it is created, relaunched,
nudged, dismissed for having left or rung for (a `request_decision` that lands
meanwhile stays in the store and makes no bell and no mark), and a pane that was
still being opened is ended the moment it appears. A Worker whose addition the
store answers after the confirm is recorded in the roster and not started: it is
created afresh the next time the brigade is opened, as after a restart. The exits
are folded into one status line, `<name> closed`, said when the last pane has gone.
What the panes left queued — held Codex creations, the
hold and unreadable-input clocks — is dropped at the confirm, because nothing
between it and the exits may act on it (a disband drops the same for the panes it
ends, by the same code). Every pane is ended as "How a pane ends" below says: hung up,
then killed five seconds later if it is still there. An end that does not take is
silent, so a close does not wait for ever: ten seconds after the confirm
(`CLOSE_GIVE_UP`) it gives up, once, with a line saying how many panes did not end.
It ends nothing again; the brigade can be closed or staged once more. A pane that
answers its hang-up is gone in under a second, one that is killed went within
140-192 ms of the kill (in banto's pane log, six operator kills of idle panes; panes
in the middle of a turn were not measured), so a close that settles at all does so
in about five and a quarter seconds at worst. What an agent loses when it is ended in
the middle of a turn has not been measured. Restarting only the Director by exiting
its process and pressing Enter on its row was removed by the operator's decision
of 2026-11-30.

**How a pane ends.** Every end banto asks for (prefix-`x` and the list's `x`, closing or
disbanding a brigade, dismissing a Worker, ending a consultation, reopening or rewiring a
Director, a duplicate found at staging, a pane whose output was lost) is the same two
steps, for every agent and every pane, however old. First a hang-up
(`Cmd::HangUpPty`): the pane's terminal is closed as closing an ordinary window closes
it, so the agent runs its own shutdown. Then, if the pane has not exited five
seconds later (`PANE_END_GRACE`, kept in the core's state per pane and checked on
whatever event comes next, so on the tick at the latest), a kill (`Cmd::KillPty`):
`TerminateProcess` on Windows, `SIGKILL` to the child's process group elsewhere. An
exit seen before the deadline drops it, and a second request while one is pending is
neither a second hang-up nor a later deadline. Quit does the same for every pane at
once and waits for the same five seconds in all (`SHUTDOWN_GRACE`); there the event
loop has already ended, and what runs on a thread of its own is the master drop.
*Why (2026-11-21):* Claude Code 2.1.330 writes a "fullscreen boot
pending" record into `~/.claude.json` at each launch and removes it only when it runs
its shutdown; a Claude killed within about ten seconds of starting leaves the record,
and two of them make it turn its fullscreen renderer off machine-wide, which breaks
drag-select in every Claude pane. Closing a brigade 6.5 s after its five panes had been
reopened did exactly that (each pane then ended with `TerminateProcess(handle, 1)`).
Measured on 2026-11-22 through banto-io's own `PortablePtyHost` on Windows 10.0.26300
with Claude 2.1.330: a hang-up ended a live Claude with exit code 129 in 767-813 ms
(four runs), and a fullscreen one hung up after 5 s removed its own record. The five
seconds are not derived: per Microsoft's documentation (read in a design consultation,
not measured here) they are about what Windows gives a console client told its console
is closing, and about six times the measured exit. A hang-up does not hide the pane while it lasts: the
tile stays until the exit event (or, when the output closes first and the exit does not
follow within a second, the lost-output path unstages it and holds the key against a
second resume), Enter on its row reuses the pane, and a reopen waits for the exit
event. Dropping the PTY master is what hangs a Windows pane up, and per Microsoft's
documentation (not measured here) `ClosePseudoConsole` before Windows 11 24H2 (build
26100) waits for the process to exit, so the drop is done on a thread of its own. On Unix the hang-up is `SIGHUP` to the process group and the force, new
with this, a `SIGKILL` (the PTY library's own killer only sends `SIGHUP`).
Unverified: that an agent's `SessionEnd` hooks run for a session ended this way, which
was not measured; and how an agent mid-turn answers a hang-up. The Linux half has run
green under WSL, and the Unix hang-up timings were measured there. On macOS
(Darwin 27.2.0, Apple silicon, 2026-11-30, `ptydrv` through `PortablePtyHost`, no
prompt sent): a hang-up ended a live Claude 2.1.332, about 30 s old, with exit code 129
in 487-554 ms (four runs); a Claude hung up 2-8 s after starting took 819-1060 ms, and
its `fullscreenBootPending` record was gone before it exited (three runs); Codex
0.172.0 ended in 8-37 ms, killed by the `SIGHUP` itself (four runs); and a child that
ignores `SIGHUP` was sent the `SIGKILL` 4999-5005 ms after the hang-up and exited
1-15 ms later as `Killed: 9`, with nothing of its process group left (four runs).
macOS is checked less otherwise: CI builds it and runs the test suite on
`macos-latest`, and one Apple silicon Mac has run banto in daily use in Ghostty 1.4.0
(README, "macOS is in daily use"), and Terminal.app and iTerm2 were tried by hand at
their default settings on 2026-11-30: drawing and the prefix work in both, and the
keys work in Terminal.app and, once Left Option key is Esc+, in iTerm2, where
Shift+Enter is a newline through modifyOtherKeys level 1 (the README's Keys section
says which).

*Why the Director's prefix-`x` changed (operator's decision, 2026-11-20).* It used
to end only the Director's process. The operator's reason: a brigade with only its
Director gone is, from that moment, broken.

**A Worker that ends on its own.** An exit banto did not ask for (a crash, an
agent updating itself, Ctrl+D in the pane) — one whose *process is known to have
exited*, which is the wait thread's report and nothing else — is relaunched in
place when it can be:
the Worker has a session to resume and did not already die within the last minute.
When it cannot — it never spoke, so there is no session row to resume, or it died
again inside that minute — the Worker leaves the brigade (`Store::dismiss_worker`,
no confirmation) and the status says so (`worker-5 exited — removed from the
brigade`, `"impl" exited again — removed from the brigade`); a store failure says
so and leaves the member. It is Workers only: a Goinkyo's pane ending un-stages
it and keeps the member; an unexpected Director exit closes the brigade as below. It never fires for an exit
banto asked for (a kill, a dismissal, a disband, a close), while banto is quitting, for a
brigade being disbanded or closed, twice for one member, or when the row is already gone.

**Director pane loss (operator's decision, 2026-11-30).** An unexpected Director
exit closes the brigade without a confirmation when other panes remain, preserving
its members and Plan. The status gives the cause and identifies members whose
turns were interrupted. The operator considers Workers left running without their
Director an unacceptable inconsistency. At exit banto cannot distinguish Ctrl+D
from a crash or automatic update; the operator chose to close in every case, so
Workers' turns are interrupted even for crashes and updates. A 2026-11-30
measurement on Windows 11 10.0.26300 with Claude 2.1.332, using
`crates/banto/examples/ptydrv` through `PortablePtyHost` and a disposable
`CLAUDE_CONFIG_DIR`, hung up panes 0.63–3.25 seconds after launch: all 16 exited
with code 129 after 283–557 ms and cleared `fullscreenBootPending` from
`.claude.json`; by contrast, `taskkill /F` at two seconds left it in both runs.
Multiple young panes hung up together, a Claude mid-turn, and a young Claude
forced down after the five-second grace were not measured. Automatic close has
no minimum pane age. Exits banto requested,
including closing, disbanding, quitting and rewiring, do not trigger this rule.
A Director that is the only pane, with none still opening, ends as an ordinary
session. If its open fails while other panes are hosted or still opening, banto
closes those panes too. If staging cannot
find the Director's session row at all, it still counts as missing and does not
trigger this rule; deciding that before opening the other panes is separate work.

**A pane whose output is lost.** The pane's output stream can end without the
process having: the reader thread stops on any read error, and ConPTY and Unix
disagree about whether an exit also produces an end of stream. So that end is not
taken for an exit. The shell gives the wait thread one second (a bounded,
non-blocking wait inside the per-pane poll, `OUTPUT_LOST_GRACE` in
`crates/banto/src/embedded/session.rs`) to report the process's end; if it does,
it is an exit as above. If it does not, banto reports `Event::PtyOutputLost`
instead, and core closes the unreadable tile, asks the process to end, and **keeps
the member** — nothing is removed from the store and nothing is relaunched in
place (a reader that fails at once would loop, and relaunching while the old
process may still run would resume one session twice). The status says so
(`lost the output of worker-5 — pane closed; it stays in the brigade`), and the
process remains tracked until the wait thread reports `PtyExited`; staging a
brigade containing that pane is held until then, so it cannot resume the same
session while the old process may still be alive. A requested kill remains an
expected exit and does not dismiss the member. Nobody ever leaves a brigade on
output loss alone. Unexpected output loss in the Director pane also closes the
brigade when other panes are hosted, with the loss as the cause.

A failed `child.wait()` does not establish that the process exited. The waiter
tries to report `Unknown` as a nonterminal notification and retries after 250 ms;
its one-slot queue bounds pending notifications. After a subsequent wait error,
a dropped receiver stops further retries. Only a returned exit code or signal
confirms a live exit. If wait keeps failing after output loss, the process and
resume guard remain tracked until a later confirmed exit. A historical
`PtyExited` event with `Unknown` still follows the existing exit fold on replay.

**Config** (`crates/banto-core/src/config.rs`, `[brigade]` in config.toml):

```rust
pub struct BrigadeConfig {
    pub workers: u32,               // auto-spawned per cell, clamped 1..=8, default 1
    pub claude: ClaudeBrigadeConfig, // [brigade.claude]: the Claude-only settings, each an Option (None = not set) — see below
    pub codex: CodexBrigadeConfig,   // [brigade.codex]: the Codex-only settings, each an Option — see below
    pub worker_agent: WorkerAgentSetting, // Inherit (default) | Select | Claude | Codex — see below
    pub worker_autocompact: String, // a Worker's auto-compact window, every launch; "auto", 100000..=1000000 or ""; default 250000; Claude --autocompact, Codex -c model_auto_compact_token_limit
    pub relay: RelayMode,           // Auto | Manual, default Auto — see "Auto-relay" below
    pub request_attention: bool,    // a Director's decision request also marks and rings, like a quiet fire; default true, read at start; false = the tag only
    pub director_prompt: String,    // role briefing template for the Director
    pub goinkyo_consult: String,    // how readily a Director consults the Goinkyo: "off" | "disputes" | "design" | "decisions"; default "design"; "" = no paragraph — see "Role briefings" below
    pub worker_prompt: String,      // role briefing template for each Worker
    pub goinkyo_prompt: String,     // role briefing template for a Goinkyo; also substitutes {request}
    pub goinkyo_agent: GoinkyoAgentSetting, // Inherit (default) | Claude | Codex — see "Goinkyo's product" below; a Codex Goinkyo gets none of the Claude settings in `claude`, and its own two in `codex`
    pub planner_agent: PlannerAgentSetting, // Inherit (default) | Claude | Codex — see "Decision (2026-11-26): the Planner" item 14; fixed per Planner when it opens
    pub message_log: bool,          // append every brigade message to a plain-text file under banto's data dir (see "Message log" below); default false
    // The legacy flat spellings, still read; each holds its legacy value, or the built-in when the file writes none:
    pub worker_model: String,       // = [brigade.claude] worker_model
    pub worker_effort: String,      // = [brigade.claude] worker_effort
    pub worker_permission_mode: String, // = [brigade.claude] worker_permission_mode
    pub goinkyo_model: String,      // = [brigade.claude] goinkyo_model
    pub goinkyo_effort: String,     // = [brigade.claude] goinkyo_effort
    pub goinkyo_permission_mode: String, // = [brigade.claude] goinkyo_permission_mode
    pub goinkyo_disallowed_tools: String, // = [brigade.claude] goinkyo_disallowed_tools
    pub worker_model_codex: String, // = [brigade.codex] worker_model
    pub worker_effort_codex: String, // = [brigade.codex] worker_effort
    #[serde(skip)]
    pub legacy_keys: Vec<&'static str>, // which of those the file wrote, filled by banto_io::config::load
}

pub struct ClaudeBrigadeConfig {    // [brigade.claude]; every field Option<String>
    pub worker_model: Option<String>,       // --model for a NEW Claude Worker only (never a resume); "" = no flag; built-in "sonnet"
    pub worker_effort: Option<String>,      // --effort for a NEW Claude Worker only; "" = no flag; built-in "high"
    pub worker_permission_mode: Option<String>, // --permission-mode for an auto-spawned Worker; "" = no flag; built-in "auto"
    pub goinkyo_model: Option<String>,      // --model for a NEW Goinkyo only; "" = no flag; built-in "opus"
    pub goinkyo_effort: Option<String>,     // --effort for a NEW Goinkyo only; "" = no flag; built-in "xhigh"
    pub goinkyo_permission_mode: Option<String>, // --permission-mode for an auto-spawned Goinkyo; "" = no flag; built-in "auto"
    pub goinkyo_disallowed_tools: Option<String>, // --disallowedTools for an auto-spawned Goinkyo; "" = no flag; built-in "Edit,Write,NotebookEdit"
}

pub struct CodexBrigadeConfig {     // [brigade.codex]; every field Option<String>
    pub worker_model: Option<String>,       // -m for a NEW Codex Worker only, a slug or a family word; "" = no flag; built-in "terra"
    pub worker_effort: Option<String>,      // -c model_reasoning_effort for a NEW Codex Worker only; "" = no flag; built-in "high"
    pub goinkyo_model: Option<String>,      // -m for a NEW Codex Goinkyo only, a slug or a family word; "" = no flag; built-in "" (no legacy key)
    pub goinkyo_effort: Option<String>,     // -c model_reasoning_effort for a NEW Codex Goinkyo only; "" = no flag; built-in "" (no legacy key)
}
```

The two tables and the legacy keys they replaced are described in "Decision
(2026-11-23): per-product settings live in product tables". Below, a setting is
named by its key alone, as the paragraphs were written; `[brigade.claude]` and
`[brigade.codex]` (and the comments in the listing above) say which table holds it.
Wherever one is read, the table's value, then the legacy key's, then the built-in
applies.

`worker_agent` decides which product a brigade's Workers run as, independent of the
Director's own product: `Inherit` (default) matches the Director's; `Claude`/`Codex`
fix it regardless; `Select` defers the choice to formation gate 2 above. The model
and effort settings come in pairs per product, `worker_model`/`worker_effort` under
`[brigade.claude]` and under `[brigade.codex]`, independent of each other, since the
two products don't share a model namespace or an effort vocabulary: one shared field
could never default sensibly for both at once. A key absent from
the file is banto's built-in for that key alone (the built-ins name no version:
`sonnet`/`high`, `terra`/`high`, and the Goinkyo's `opus`/`xhigh`); every model and
effort value is trimmed (`config::flag_value`, the one rule for the file, the
built-ins, the picker, either product's Worker and the Goinkyo alike): empty or only
spaces passes no flag, so a new member starts on the operator's own default for that
product, and anything else is passed as the trimmed text, unvalidated.

`worker_permission_mode` defaults to `"auto"`, same flag and same rationale
as `goinkyo_permission_mode` above — a Worker's own operator is no more
watching every pane than an unattended Goinkyo's — carried on a resume too,
not just a fresh spawn, for the same reason. Unlike the Goinkyo, a Worker has
no `worker_disallowed_tools` counterpart: editing the working tree is what a
Worker is for, so there is nothing here for a denylist to guard against.
Codex has no `--permission-mode` equivalent, so this only ever reaches a Claude
Worker's argv — a Codex Worker's `worker_permission_mode` is computed the same as
any other Worker's (`RoleLaunch::of` does not gate it by product) but is dropped
downstream, in `build_open_launch`, the same place that already drops
`disallowed_tools` for Codex. (A Codex Worker does get its effort, at creation, as
`-c model_reasoning_effort`; that is not a `--permission-mode`-style role flag and
is not computed there.)

`worker_autocompact` is passed on every launch, a resume included, as
`worker_permission_mode` is and unlike the model and effort below: it is a launch
flag, and banto does not count on a resumed session remembering it. Default
`250000`. Claude Workers get `--autocompact <value>`; Codex Workers get `-c
model_auto_compact_token_limit=<n>`. Codex uses that key only to lower its
threshold, and clamps it to 90% of the model's window, so a larger value changes
nothing (for example, the window is 500k for gpt-6.1-terra, whose default threshold
is 450k, and 272k for the gpt-6 and gpt-5.6 families, whose default is 244.8k; these
are examples, not a list banto keeps). These Codex facts come from reading codex-cli
0.169.0's help and its upstream source, not from running it. One resumed Codex
thread was watched, on 2026-11-16: a Worker resumed with 250000, whose previous turn
had ended at 288k of a 475k window, compacted before the first model call of its
next turn. The default threshold there is 450k by the source, and the same thread's
earlier compaction had come at 448k; no run without the override was made to
compare. Accepted: `"auto"`, which gives Claude `--autocompact auto` and Codex
nothing; an integer from 100000 to 1000000, which goes to both agents; or `""`,
which passes nothing to either. Any other value, a TOML float included, is refused
when the file is read (`` `worker_autocompact` does not take "abc"; it takes "auto",
an integer from 100000 to 1000000, or "" (no flag) ``; a boolean, float, list or
table gets `toml`'s own `invalid type … expected an integer or a string`). The
value in the message is escaped and cut to 40 characters. A
Director and a Goinkyo never get it, whichever agent they run, so their compaction
stays whatever that agent's own settings say.

**Model and effort: only when a session is created.** `worker_model` and
`worker_effort` and `goinkyo_model` and `goinkyo_effort` (each under
`[brigade.claude]` and under `[brigade.codex]`) apply when a member's
session is created, and never when one is
reopened (decision 2026-11-14 above). In the code `launch::SessionStart` is either
`Resume(id)`, which has no field for either, or `Create { model, effort }`; the
emporium's `build_open_launch` drops them for a resume whatever its caller hands it.
The creation sites are forming a brigade, adding a Worker (`b`), a Worker whose
process died before its session was discovered (created again from the configured
defaults, not from the picker), and a Goinkyo's spawn. The resume sites pass
neither: staging a brigade again, relaunching a member, reopening a solo session or
a Director. For Claude the flags are `--model <model>` and `--effort <level>`,
neither checked here (an unknown model fails at the first API call, in the Worker's
own pane; Claude warns about an invalid effort and ignores it); for Codex `-m
<slug>` and `-c model_reasoning_effort="<level>"`, the level quoted as a TOML string
and not checked (Codex knows its levels), among the `-c` overrides, ahead of the
brigade's own. An empty or whitespace-only value passes nothing; any other is
trimmed and passed as it is.

**A Codex model as a family word.** `worker_model` and `goinkyo_model` under
`[brigade.codex]` (and the picker's Model field) are a slug or a family word, and a word has to meet the installed Codex's
catalog before it can be passed, because Codex has no alias for `-m`. The core holds
the Worker's (or a Goinkyo's) `Cmd::OpenEmbedded`, asks the shell for the catalog
(`Cmd::ReadCodexCatalog { round }`: `codex debug models --bundled`, run through the
`[agent_binaries]` entry or `codex` on the path, standard input closed, standard
error dropped, at most 5 s and 8 MiB of output, on the event loop's thread, so the
screen can stand still for as long as that bound), and releases it when
`Event::CodexCatalogRead { round, result }` answers with the output or the reason
there is none. Nothing is kept between reads, because the catalog belongs to a
binary that replaces itself when Codex updates.

Each read is a round, counted from 1, and its answer echoes the round and releases
only the creations waiting for that round. A creation requested while a round is
waiting joins it, so a formation's Workers still share one read; a new round starts
only when nothing is held, so at most one round is waiting at a time. An answer for
a round with nothing waiting changes nothing: one given up, one a disband emptied,
one already answered, one never asked for, or one carrying no round at all (a
recording from before the field existed loads it as 0). *Why (found in review):*
without the round, a late answer to an abandoned read released the next read's
creations with the wrong result.

No creation is issued, held or released for a member that is already open or being
opened (`member_open_or_opening`): a hosted pane under any key mapped to it, decided
by brigade and member token (`member_has_pane`), not by the placeholder key the
creation was made for; or an open in flight under any such key, issued and not yet
answered by `Spawned` or `SpawnFailed`, or held (`opening_member`: a brigade
member's is named by the ownership maps, written before the open is issued, a
Director's by its pending entry). A resume in flight counts, not only a creation.
The one question is asked by `open_worker`, by the release of a held creation (not
counting that creation's own pending entry), by the Workers a Director's arrival
opens, and by staging. Staging does not issue again a resume whose key is already in
flight: the shell refuses to resume a session that is already running, and its
refusal would clear the first open's pending entry; that member arrives as an
ordinary spawn. A roster that knows the member's session still resumes it even when
a fresh creation is held, and the held creation is then dropped at its answer. *Why
(found in review):* first, a member whose pane had been re-keyed to its session id
looked pane-less to a check made under the placeholder key and would have been
created a second time; then, a held creation was released beside a resume whose pane
had not arrived yet.

A Goinkyo's creation is held the same way and is the one member whose token and
placeholder key every consultation reuses (`new-worker::<id>::goinkyo`). Two things
keep a dismissed consultation from opening the next one's Goinkyo twice or
untracked. The tick that sees the row gone (`NoGoinkyo`) drops that member's held
creation and releases the one-shot guard on the placeholder key
(`forget_unopened_worker`), so the next consultation asks for its own round; and a
release lets only the last held creation of a member through, because
`creation_still_wanted` does not count a creation's own key and could not tell two
apart. A dismissal and a new consultation inside one tick are not seen as an end:
the new row simply has no session yet, so the creation already held is the one that
opens. *Why (found by a test written first):* with the drop removed,
a consultation dismissed and asked again while the read was out opened the first
consultation's command and left the pane out of `goinkyo_pane`, so a later dismissal
could not close it.

A held creation is carried out only if it is still wanted when its round's answer
arrives (`creation_still_wanted`): the brigade exists and is not being disbanded or
closed, the member is still on its roster, and it is not open or being opened under
any key. Otherwise it is dropped, silently, together with what opening it would have
registered. A successful disband or a confirmed close drops that brigade's held
creations at once, without waiting for the answer. *Why
(found in review):* the answer used to release every held creation unconditionally,
so a brigade disbanded in between got a Worker opened for it. The Director's spawn,
which opens the Workers of a brigade just formed, asks the same question before it
opens them. A round that gets no answer within 15 s (`CODEX_CATALOG_GIVE_UP`,
counted from the first tick that sees a creation held, and started afresh with each
new round; three times the command's own bound) is treated as unreadable, case 5
below, and the status says `no answer after 15s`: an answer that late is one that is
not coming, and without the bound the held Workers would stay held for the rest of
the run, since a read is asked for only when none is held.

The command's output is read leniently: a leading byte-order mark (Windows tools
write one), blank lines and log lines before the JSON are tolerated, and of each
model only `slug`, `visibility` and `priority` are read, the other fields ignored.
`banto_core::codex_model::resolve` decides, by five cases, and the status bar says
what happened:

1. A model that is empty or only spaces: no `-m`, no read, nothing said.
2. The catalog lists exactly that slug: passed as it is, nothing said.
3. The word is one whole `-`-separated token of one or more visible slugs, ignoring
   case (`terra` is in `gpt-6.1-terra` and not in `gpt-6.1-terrain`): the newest of
   them is passed. Newest means the highest version (the first token made of digits
   and dots, compared as numbers, so `10.0 > 9.9 > 6.1 > 6 = 6.0`), then the lower
   catalog `priority`, then the slug itself; a model the catalog hides never wins a
   family match, though it can still be asked for by its exact slug. The status says
   `codex worker: terra → gpt-6.1-terra`.
4. Nothing matches: passed as given, since he may know a slug this binary's catalog
   lacks, and the API then decides. The status says `codex worker: "X" is not in
   Codex's model list — passed as given`.
5. The catalog could not be read (no Codex found, a non-zero exit, a timeout, output
   that is not a catalog, or no answer within 15 s). A request holding a digit is
   taken for a slug and passed as it is (`codex worker: could not read Codex's model
   list (<why>) — "X" passed as given`); a bare family word is not passed at all, so
   Codex uses its own default model (`… "X" not resolved, so no -m: Codex uses its
   own default model`). By Codex's own rule that default is the first picker-visible
   model of its catalog, which in the catalog read on 2026-11-14 is `gpt-6.1-sol`,
   not Terra.

Several Workers created together with different words are each resolved and each
said, joined with `; `. The picker's Codex model is shown as typed in all of this.
The status line begins `codex goinkyo:` instead of `codex worker:` for a Goinkyo's
resolution: `codex_model::resolve` is given the role and names it, and a Worker and
a Goinkyo that ask for the same word are two answers and two lines.
The effort has no resolution step: whatever the fields or the config hold goes into
the `-c` as it is.

**Role briefing delivery differs by product.** `director_prompt`,
`worker_prompt`, and `goinkyo_prompt` all render the same template,
substituting `{brigade}` (the brigade id), `{token}` (this member's own
token), and `{peers}` (a comma-joined list of its addressable peers); a
Goinkyo's template also substitutes `{request}` (the path to the
consultation request `consult_goinkyo` filed — see "Brigade" above), left
alone in the other two roles' templates the same way any unrecognized
`{...}` is. An empty template means no briefing at all, deliberately a
*setting* and not a constant: without one, a cell exists only in banto's
data model and the operator's own screen, and a Director handed three MCP
tool names with no notion that it leads a cell mostly never uses them. Only
how the rendered text reaches the member differs by product:
- **Claude**: on the launch argv, `--append-system-prompt <rendered>` — and, on a
  resume, `--system-prompt-snapshot off` when the session's own transcript says
  the text would otherwise never be read.

  **A resumed Claude member does not read the argv text on its own.** Claude Code
  began recording the system prompt in 2.1.265, and `--system-prompt-snapshot`
  exists from 2.1.267 (both from the changelog; the behaviour below was measured
  on 2.1.326, print mode, synthetic sessions). banto therefore needs a Claude
  Code of at least 2.1.267 for a resumed member: an older one would be expected
  to reject the unknown flag and fail the launch loudly, which has **not been
  verified** against an old binary. Claude records the system prompt on a
  conversation's first request, as an `attachment` record whose
  `attachment.type` is `prompt_snapshot` and whose `attachment.systemPrompt` is a
  list of text sections, banto's appended briefing being the last one and
  byte-equal to the argv text. Every later request reuses that recorded prompt,
  `--resume` included, and **a resumed launch's own `--append-system-prompt` text
  is ignored** — so a session that already had a turn before it was appointed
  Director never got its briefing, and a changed template never reached a
  resumed member. `--system-prompt-snapshot off` makes Claude render the prompt
  on every request instead: the new text then reaches the model, and the cache
  stays stable for as long as the text does not change. It does not re-record,
  though, so the transcript keeps the old copy. After a compaction (a `system`
  record with `subtype` `compact_boundary`) the next launch *without* the flag
  records its own text afresh. Snapshots are written when a conversation is
  created (before and after its first request) and on the first request after a
  compaction; resumed turns wrote none. (An earlier version of this section, and
  of the code, relied on a check against 2.1.219 that the text applies to a
  `--resume` as to a fresh launch; for these sessions it does not.)

  banto's rule, applied at each launch of a Claude brigade member (Director,
  Worker, Goinkyo) that is passed a briefing
  (`crates/banto-io/src/claude_briefing.rs`, called where
  `crates/banto/src/embedded/emporium.rs` builds the launch):
  - A creation never gets the flag: it records what it is given.
  - A resume reads the session's own transcript, read-only
    (`<claude home>/projects/<project>/<session id>.jsonl`; banto never writes
    under the agent's home), from its end, in a bounded window (1 MiB, growing to
    32 MiB; bytes after the last newline are ignored), and walks complete lines
    backwards to the *first* of two records. Records of a subagent
    (`isSidechain: true`) and of any other type are walked past. Four real
    interactive transcripts (up to 127 MB) had the newest such record never more
    than about 12 MB from the end; a session with none within the bound gets
    the flag, which is redundant at worst. Every project folder holding the
    session id is read, since which copy Claude resumes from is unmeasured, and
    one that needs the flag is enough; no transcript at all needs it too.
    - A `prompt_snapshot`: its last section against the briefing about to be
      passed. Equal: launch as before. Different: add `--system-prompt-snapshot
      off`. `{peers}` is a hole in that comparison that matches only what a
      roster can render to — "none yet", or member tokens joined by `, `, a token
      being one or more of `[A-Za-z0-9_-]`, the characters banto's own tokens
      (`director`, `goinkyo`, `worker-<n>`) are made of — and the text around it
      must match exactly. A changed roster alone must not cost the flag; but a
      hole that took any text would also step over a sentence the operator has
      since deleted from the template right after `{peers}`, leaving the member
      on the rule it was meant to lose. The grammar lives beside `render` in
      `crates/banto/src/briefing.rs`. A hole is looked at for at most 4096 bytes
      and a comparison gives up after a fixed number of steps, so that a
      transcript built to be slow to match cannot hold a launch; both read as "a
      different briefing", which costs a redundant flag.
    - A compact boundary (`type` `system` and `subtype` `compact_boundary`, both
      exact): launch as before; the next default launch records its own text.
    - Anything else gets the flag: the bound reached, a missing or unreadable
      file, a line that does not parse, a snapshot of a shape this reader does
      not know, or the start of the file with neither record. **Not finding a
      snapshot is never read as "there is nothing to disagree with"**; only a
      boundary newer than any snapshot proves that. An upstream rename of either
      record therefore costs a redundant flag, never a member silently left on a
      stale briefing.
  - A launch with no briefing (an empty template), a session outside a brigade,
    and Codex are not touched.

  Because `off` never re-records, a member stays on `off` until its first
  relaunch after its next compaction: each launch in between reads the same
  transcript, so the answer changes only when the launch text does (a template
  edited back to the recorded text needs the flag no longer). Two levers follow
  for the operator:
  compacting a session just before appointing it Director avoids the flag
  entirely (the Director's first launch then records the briefing itself), and
  `/compact` inside a member ends its `off` period. And a cost: while a member is
  on `off`, a launch text that differs from the previous launch's (a roster change
  at relaunch, an edited template) changes the rendered system prompt, which
  rewrites the cached context once; launches with unchanged text do not.
- **Codex has no equivalent flag.** Its briefing instead rides banto's own
  `SessionStart` hook: every Codex member's launch adds a `-c
  hooks.SessionStart=[...]` override naming `<banto executable> _hook` as
  the hook command — byte-identical across every member and every launch,
  deliberately, since Codex hashes that literal command string to decide
  whether to trust it, and a launch carrying member identity in the command
  itself would make every member's hook need its own separate approval.
  Identity instead travels through `BANTO_BRIGADE`/`BANTO_MEMBER`/
  `BANTO_ROLE` in the environment, which the hook process inherits.
  `banto _hook` (`crates/banto/src/hook.rs`) renders the same template
  (`crates/banto/src/briefing.rs`) and returns it as the turn's
  `additionalContext` — unless the session already holds it, see "Delivered
  once, not on every resume" below — appending a Codex-only addendum: banto's own
  MCP tools are deferred from Codex's own tool list until called by name,
  and Codex's own developer prompt otherwise casts the model as the primary
  agent of a different, unrelated multi-agent feature — measured end to end
  in `docs/notes/codex-briefing-spike.md`. So the addendum names every tool
  the member's role may call: the three any member has plus `read_plan`, and to a Director
  only, its own eight (`request_decision`, `update_progress`, `name_member`,
  `consult_goinkyo`, `dismiss_goinkyo`, `interrupt_worker`, `open_planner`,
  `close_planner`). Until 2026-11-16 it named
  only the three, so a Codex Director was never told the four it had then; a test checks
  every advertised tool against the two lists.

  **Delivered once, not on every resume.** Codex stores every
  `additionalContext` a hook returns as a developer message and replays all of
  them on resume, so answering every firing piled identical copies into a
  member's history (measured on a synthetic Codex 0.169.0 session: one copy at
  startup, then two, then three across two `exec resume` runs; real Worker
  rollouts held up to four live copies of a 4956-character text). A launch-time
  `developer_instructions` override did not refresh on resume either, so it is
  not a way round. A compaction drops every earlier copy, and the
  `SessionStart` Codex then queues (source `compact`) runs only at the start of
  the next regular turn, so a process that ends first never runs it: measured,
  a compaction followed by an exit leaves zero copies until something delivers
  again. The briefing therefore has to be delivered whenever the live history
  may lack it, and withheld only on proof that it holds it. The rule
  (`banto_io::codex_briefing`; `crates/banto/src/hook.rs` applies it):
  - A firing whose `source` is anything but `resume` (`startup`, `compact`,
    `clear`, `fork`, absent, or a value banto does not know) delivers, and
    reads nothing.
  - On `resume` the hook reads the end of the session's rollout, at the
    `transcript_path` Codex gives it on stdin — read-only, at most the last 32
    MiB, in windows that grow from 1 MiB — ignoring whatever follows the last
    newline (that is the process still writing it), and walks the complete lines
    backwards. A `compacted` record or a `thread_rolled_back` event delivers: the
    history was rewritten after any copy behind it. A developer message holding
    the rendered briefing, character for character, as one `input_text` part
    suppresses it: the hook prints `{}`. A developer message that is a banto
    briefing with other text — one containing the addendum's final sentence,
    below — delivers: the briefing changed since,
    for instance because the operator edited a template or `goinkyo_consult`,
    and the older copy is not what the member should hold. A real change
    therefore costs one extra copy in the history, which the addendum's last
    sentence covers. Every other record, a developer message that is not a banto
    briefing (another hook's context, a briefing from before banto ended its
    text with that sentence) and a record of a type banto has never seen
    included, is walked past — the walk is the second line behind the `source`
    rule, and treating an unfamiliar record as doubt would switch it off the day
    Codex adds a kind. This is why the sentence is the very last thing in every
    Codex briefing: whatever banto appends goes before the addendum.
  - Everything else delivers: no or unreadable `transcript_path`, any I/O
    error, a complete line that is not JSON, a walk that ends without a
    decision (whether the window was capped or reached the start of the file).
    A copy further back than the window is delivered again — one extra copy, not
    an unbounded read on the session's startup path.
  - **A briefing over the spill limit is never suppressed.** Codex stores a hook
    context longer than about 10,000 *bytes* (upstream counts `ceil(bytes / 4)`
    approximate tokens against 2,500) as a truncated preview plus a pointer to a
    temp file. The stored preview never equals the rendered text, so such a
    briefing is delivered on every resume: copies accumulate again for that
    case, and the member sees only the preview. Measured on a synthetic session:
    9,900 ASCII characters stored whole, 10,500 stored as a preview of about
    10,100 characters with the pointer. Because the limit is in bytes, a Japanese
    template of about 3,500 characters is already over it; the shipped defaults
    are well under. The consultation paragraph a Director is given after its
    template (`goinkyo_consult`, above) and the addendum count toward it, so a
    custom template near the limit can be pushed over by text the operator did
    not write. A spilled preview keeps the tail of the text and puts a
    "Full hook output saved to:" line after it, so the addendum's sentence is near
    its end, not at it; the walk looks for the sentence anywhere in a developer
    message, so it recognises the preview as a banto briefing of some other text
    and delivers (an older exact copy behind it must not suppress). That the
    preview keeps the tail is from a synthetic reproduction, not re-measured on
    a real Codex.
  - `briefed_at` is recorded on every firing that carries a `session_id` on its
    stdin, for a member whose brigade and token the environment gives and while
    the store opens — a withheld firing included. It says the hook fired for the
    member (Codex's discovery reads it), not that text was printed.
  - **A Codex member is never silently unbriefed.** Codex runs a hook only if it
    trusts it, and a hook that does not run says nothing anywhere. Codex trusts one
    banto executable path at a time (measured 2026-11-17 with a synthetic
    `CODEX_HOME` on Codex 0.169.0), and banto can run from two, so trust can be lost
    without the operator doing anything; and the formation check (gate 3 above) is
    only as good as `hook_trust_state`'s reading of `config.toml` — it reads
    `Primed` when some `<session-flags>` `session_start` record holds a hash, not
    when that record matches this executable. "Never silent" means one of two
    notices, each said once:
    - *A member whose session banto knows.* For a hosted Codex member (any role)
      whose pane has shown a turn since its process was spawned, and whose row's
      `briefed_at` is older than that spawn or empty, the status line says
      `codex: no briefing reached <member> — banto's hook did not run, most likely
      because Codex does not trust it (Codex trusts one banto.exe path at a time)`,
      once per launch. It names no key: the only way to Codex's trust-review pane is
      gate 3, which is reached by `B`, and `B` on a session that is not a Director
      forms a brigade (and on a Director disbands one), so pointing at it would
      send the operator into a side effect. A direct entry to the review pane is
      undecided.
    - *A fresh Codex Worker.* Its only discovery source is the hook, so a hook that
      did not run leaves it without a session id and it never reaches the notice
      above. The first-turn notice for a turn that ran with the Worker still
      unidentified says why: `<name>: took its first turn but was not identified —
      banto's hook did not run, most likely because Codex does not trust it` (above).
    The pane showed a turn when its own OSC 7501 report said `done` or `error` —
    never `working`, which also blips at start-up and at `/new`, `/clear` and
    `/resume`. The core latches that per pane (`EmporiumState::codex_turn_ran`),
    cleared when the pane spawns, so a sticky report need not be caught on a
    particular tick and a relaunch starts again; an interrupted turn can end in
    neither, so the first notice can be late, not early. The shell compares
    `briefed_at` with the moment the pane's process was spawned
    (`PtyHandle::spawned_at`, the same `>=` comparison as the session-id discovery
    above) every tick and hands the core the answer with the observation
    (`RelayObservation::briefed_since_launch`); the core only decides from a latch
    an earlier tick set, since the tick that sees `done` may hold a roster read from
    before the hook wrote its row. It waits for a free status line rather than
    overwriting one. This reads, and does not change, how the briefing is
    delivered. Not covered by the first notice: a member whose session id banto has
    not yet learned has no observation (the second notice is the one for a fresh
    Worker; a Codex Director or Goinkyo in that state is not covered).
  - A complete line that is valid JSON but not an object, or whose `type` is not
    a string, counts as a line that does not parse: it delivers.
  - The addendum ends with one sentence for the cases the rule cannot prove:
    if the conversation holds more than one banto briefing, the most recent one is
    current and replaces the earlier ones.

The shipped defaults tell a Director to delegate independent, parallelizable work to
its Workers via `send_to_peer` and keep genuinely sequential work itself, that it
can name a Worker with `name_member` when it gives it a standing role, to send a Worker
only work, a correction to work in flight, and a stop whenever its work may still be
running (since 2026-11-22 with the clause that, for a Claude Worker, `interrupt_worker`
has banto refuse its next tool calls until it reads such a correction or stop;
reworded when the Esc was dropped), and (since
2026-11-15) three points about reaching the operator: banto itself tells him when
the brigade has gone quiet, so do not announce completion; when he alone can decide
and work stops on it, write it in your own output first and then call `request_decision` with
that same text as `question` (before 2026-11-26: write it in the pane and call the tool,
which showed him that you are waiting, not the question); use the
agent's own question picker only when no Worker is running. Since 2026-11-26 the
default prompt also says that in its own pane the Director writes only answers and
decision requests, and records a Worker's report, what it did next and the state of the
work in Progress with `update_progress` (when state changes, not on every report); the
two places that said to "tell the operator in one line" (after delegating, after
keeping work) say "record that in Progress", and so do the consultation paragraph's
two sentences (that it consulted; that it went against the Goinkyo's advice). These apply to the
default prompt only: an operator's own `director_prompt` does not get them. That policy
is intentionally a setting the operator can change, not a fixed behavior. (No
placeholder was added for names: the template still substitutes only `{brigade}`,
`{token}`, `{peers}` and, for a Goinkyo, `{request}`.)

**How readily a Director consults the Goinkyo — `[brigade] goinkyo_consult`.**
Four levels of how readily the Director consults the Goinkyo *on its own
initiative*; at every level it also consults when the operator asks. A paragraph
banto owns, not the template, tells it so. It is appended after the rendered
`director_prompt` — the shipped one or the operator's own — so an operator who
writes his own template still gets it. The values:
  - `"off"`: do not call `consult_goinkyo` on your own initiative, only when the
    operator asks. A consultation already open is finished and dismissed as usual.
  - `"disputes"`: consult (kind `arbitration`) for a disagreement with a Worker
    that one more exchange has not settled, contradictory reports no check can
    decide between, or a choice the Director cannot make. Nothing else.
  - `"design"` (the default): `disputes`, and also consult (kind `design`) before
    the shape of a *lasting change* is settled — something later work will rest on
    or the operator will live with, or a change in what existing behaviour is
    meant to be. A shape the operator stated himself, one more of a kind that
    already exists, a mechanical edit and a plain repair need none. When the
    operator approved a shape without a consultation, it stands.
  - `"decisions"`: `design`, and also consult (giving the courses weighed as
    `alternatives`) whenever the Director itself chooses one course over another in
    the work: which of several fixes, what to leave out, what to advise the
    operator to do first. A choice about how it runs the brigade does not count.
    At this level an approval does not stand in for a consultation.
  - Every level also says to file an operator-requested consultation as
    `arbitration` for a disagreement or an impasse and `design` otherwise, and to
    tell the operator in one line when it goes against what the Goinkyo advised.

**banto enforces none of them.** Every level, `off` included, is an instruction in
the Director's briefing that moves how often it consults, not a guarantee: `off` is
an instruction, not a lock, and `consult_goinkyo` works at `off` exactly as at
any other level. A Director can consult at `off` and can fail to consult at
`decisions`. The tool is never refused for this setting and `tools/list` is
unchanged. The paragraph's wording is code, in one place
(`crates/banto/src/briefing.rs`, each sentence written once and the levels are
joins of them), which `crate::briefing::compose` calls for both products, so the
Claude and Codex Directors cannot be told different things.

How the value is read:
  - It is a string, and `goinkyo_consult = false` is refused like any wrong type.
    Case and surrounding spaces do not matter.
  - Anything that is not a level (or empty) is refused when the file is read:
    `` `goinkyo_consult` does not take "decision"; it takes "off", "disputes",
    "design", "decisions" or "" (no paragraph) ``, under the line and column
    `toml` reports. Nothing reads it as the built-in any more.
  - `""` (or only spaces) is no paragraph at all, the file's usual empty-string
    convention: the operator who wants none of banto's policy text writes it.
  - The paragraph needs a template to follow. **With an empty `director_prompt`
    the setting does nothing, `off` included**: a Claude Director then launches
    with no briefing flag at all and a Codex Director gets only the addendum, so
    `off` cannot be expressed without a briefing. Workers and the Goinkyo never get it.

*When a change takes effect.* The UI reads the config once when banto starts, and
a Claude Director gets the level in its launch argv, so after an edit **restart
banto** and the Director is relaunched with it. A Codex Director's `banto _hook`
re-reads the file at every firing (a fresh process each time), so its next
`SessionStart` picks an edit up without a restart; a changed briefing is then
delivered instead of withheld — see "Delivered once" above. A running Director
never sees a change; the operator's immediate lever is to tell it in its pane, in
one line.

*Size.* The paragraph counts toward Codex's spill limit above. Measured: `off` 479
bytes, `disputes` 1,144, `design` 2,368, `decisions` 3,311. The shipped default
template, the `decisions` paragraph and the addendum, with a full roster (eight
Workers and a Goinkyo), come to 8,471 bytes, and a test keeps that under 9,900.
A custom template near the limit can be pushed over by text the operator did not
write.

## MCP mediation server

An embedded `claude` session is launched with `claude --mcp-config <file>`
pointing at `banto _mcp --brigade <id> --member <token> --role <role>
[--session <id>]`; Claude Code spawns that as a stdio MCP server and speaks
JSON-RPC 2.0 to it (newline-delimited, no Content-Length framing — requests
carry an `id` and get a response, notifications don't). Because banto controls
the launch argv, the config file lives under banto's own data directory
(`<data dir>/mcp/<brigade_id>-<token>.json`, the data directory being
`dirs::data_local_dir()/banto` unless the operator chose another — below) and is never
installed into Claude Code's own configuration (`crates/banto/src/mcp.rs`
module doc; `crates/banto/src/embedded/emporium.rs`'s `write_mcp_config`).
Every path under the data directory is named in one place,
`crates/banto-io/src/data_dir.rs` (`DataDir`); nothing else joins one.

**Child processes find the parent's files.** banto starts other banto processes
— `_mcp` (Claude: the MCP config file; Codex: the `-c mcp_servers.banto.args`
override) and `_hook` (Codex's `SessionStart` hook) — and each of them would otherwise resolve for itself, from
its own environment and from the working directory of the session it serves, which
is not the parent's: a relative `--config`, `BANTO_CONFIG`, `db_path` or home would
name another file (or none), `--config`/`--claude-home`/`--codex-home` would never
be heard of, and agreement through inherited variables is not something
Claude or Codex guarantee. So the parent resolves its config file, database and
homes **once** (`crates/banto/src/startup.rs`; a relative input means the
parent's working directory at startup, and is made absolute; an empty path, or
any path when the working directory cannot be read, is left as given — except
that an empty `db_path` is a startup error for every command that opens the store,
naming the key and the config file, rather than a silently non-persistent session;
`_hook` then runs as it does with no store: no briefing, nothing recorded) and
hands the result on. A leading `~` (alone, or before a separator; `\` counts
where it is one) in a path banto reads is the home directory, read once where the
path enters: the config's `claude_home`, `codex_home`, `db_path`, `data_dir` and
the two `[agent_binaries]` entries, the flags `--config`, `--claude-home`,
`--codex-home`, `--db-path` and `--data-dir`, and the variables `BANTO_CONFIG` and
`BANTO_DATA_DIR`. A shell does not do it for banto: `--data-dir=~/x` reaches it
unexpanded from PowerShell 7, Windows PowerShell 5.1 and Git Bash (measured on
Windows 11, 2026-12-01), and `$env:BANTO_DATA_DIR = "~/x"` is the string as
written. Unread, `~/x` was the directory `~` under the working directory, and a
`data_dir` or home written that way never met the check against the agents'
homes below. `CLAUDE_CONFIG_DIR`, `CODEX_HOME` and `XDG_CONFIG_HOME` are not
expanded (banto has to read what the agent reads), `~user` is not a home, and an
`[agent_binaries]` bare name is still a `PATH` lookup. With no home known the UI
and `_mcp` refuse a `~`, naming where it was written and the way to write a
directory really named `~` (`./~/x`); `_hook` takes that key or variable as unset.
A child is handed absolute paths, so it reads no `~` its parent expanded (and a
handed-over process takes a `~` in its own config as unset rather than stopping).
The data directory is resolved the same way, once, and is
what the default database (`<data dir>/banto.db`) hangs off, so a database named
elsewhere does not move it. Its sources, first hit wins: the hidden `--data-dir`
flag, `BANTO_DATA_DIR` (empty means unset), the top-level `data_dir` key of
`config.toml` (a key under a `[section]` belongs to that section and means
nothing), `dirs::data_local_dir()/banto`. A relative value is made absolute
against the working directory; an empty `data_dir` is a startup error naming the
key and the file; a relative one with no readable working directory is an error
too. A data directory, and equally a `db_path`, inside the resolved Claude home
or Codex home is refused, naming the key and the home (invariant 1): the UI and
`_mcp` fail to start, and the hook, which must never fail the operator's agent,
silently opens no store. "Inside" is judged on where the path leads: its longest
existing ancestor is canonicalised (symlinks and junctions followed, 8.3 short
names and a trailing dot or space resolved on Windows), the rest is read as
written, and names are compared folded on Windows and macOS. Whatever that
cannot see, the filesystem's identity does: a path with an existing ancestor that
is the very directory a home is (same volume and file index, however either was
spelled: `\\localhost\C$\…`, a computer name, a short name) is inside it
(`banto_io::file_identity`). Nothing is created,
and a link made after startup is not seen. Changing the data directory moves
nothing: the new place starts with an empty database. When both a data directory
and a `db_path` are named and the database is not `<data dir>/banto.db`, the
status line says the sweep does not run and that the MCP, request and log files
stay in the data directory (`startup::split_database_notice`). `_mcp` takes it as hidden global flags straight after the
subcommand name: `--parent-config <file>` (the file the parent loaded, loaded the
same way) or `--parent-no-config` (it loaded none), `--db-path`, `--data-dir`,
`--claude-home` and, when it has one, `--codex-home` — each path absolute and a single argument
(spaces and backslashes survive the MCP JSON and the Codex TOML array like the
executable's own path does). A child given them uses
exactly those and does not look at its own environment or working directory for
them — and a child that carries the hand-off but no `--codex-home` has none,
because the parent had none; the same goes for `--data-dir`: a parent with no data
directory passes none, and its child has none rather than finding one of its own
(`consult_goinkyo` then says so, and no message log is written). `--config` is
refused next to the hand-off flags.

`_hook` cannot: Codex trusts the hook by a hash of its literal command
string, and that string cannot be quoted, so it carries no argument, and the
values travel as environment variables on the member's launch, beside its
identity — `BANTO_PARENT_CONFIG` (or `BANTO_PARENT_NO_CONFIG`) and
`BANTO_PARENT_DB` (the hook looks in no agent home and in no file under the data
directory, so it is not told one; the one other file it reads, a Codex session's
rollout, is named by Codex on the hook's own stdin, and is only read). A hook without them (one an
older banto launched) resolves for itself, as does a child started by hand or from
an MCP config written by an older banto. Only banto's own variables are set; `CLAUDE_CONFIG_DIR`, `CODEX_HOME` and the like are never touched —
where an agent keeps its home is not banto's to decide. The cost is that a home
banto lists by `--claude-home`/`--codex-home` or the config's `claude_home`/`codex_home`
can differ from the one the agent in a pane reads, which is only its variable or its
default, and nothing fails until a session is opened. So the UI says so once at startup
(`startup::agent_home_notices`, carried by `boot_notices` after the split-database
notice): per enabled product, when the home banto resolved is not the home the
environment alone gives (the same directory under two spellings is not a difference),
it names both. A relative variable is always reported, since banto makes it absolute
against its own working directory and the agent reads it in the pane's. It is a notice,
not a refusal and not a change to the environment. A member that is already running keeps
the server it was launched with; the next time its pane is opened (re-staging the
brigade, a relaunch, a new member) the MCP config file is rewritten and the
launch argv rebuilt with the hand-off.

**A config file that is there must be usable.** Only a *missing* file is the
defaults (an explicit `--config`/`BANTO_CONFIG` must exist as well). One that cannot
be read (permissions, a directory, bytes that are not UTF-8), is not valid TOML,
gives a known key a value of the wrong TOML type, or gives it a string it does not
take stops banto: the UI, `list` and `versions` print, before any raw mode or
alternate screen, `banto: config file <path> could not be used:` and `toml`'s own
error (line, column, the offending line, what was expected), then `banto did not
start. Fix the file and run banto again.`, and exit 1. There is no escape hatch:
falling back to the defaults would run the operator's agents on settings they did
not choose, with nothing to show their file was never read.

A string the key does not take is the same as a value of the wrong type (decision
2026-11-23: "refuse the typo too"): `worker_agent = "typo"` stops banto at the line
and column `toml` reports, with `` `worker_agent` does not take "typo"; it takes
"inherit", "claude", "codex" or "select" `` under it. Every setting that reads one
of a fixed set of words is held to it when the file is read: `relay` (`auto` or
`manual`), `worker_agent`, `goinkyo_agent`, `planner_agent`, `goinkyo_consult`, `worker_autocompact`,
`agents`, each trimmed and case-insensitive, and `[keys] prefix`, which must be exactly
`C-<char>` or one character (`C-b` is read, `c-b` is refused), and with `""` valid only where
it is documented as an escape (`goinkyo_consult`, `worker_autocompact`, `agents`).
Free text that goes to an agent (the model, effort and permission-mode settings,
the prompts) has no fixed set and is not checked: the agent says what it thinks of
it. Unknown keys are the one thing ignored.

A `_mcp` child is held to the same file (`--parent-config`: a missing file is still
the defaults, because a parent names its platform default whether or not one
exists), but it answers through the refusing server (`mcp::run_refusing_server`)
instead of exiting, so the agent that started it reads that the file is broken and
that banto's MCP server must be reconnected (Claude: `/mcp`) or the member
restarted once it is fixed. `_mcp` children started before the break keep working.
`_hook` alone stays lenient (`Strictness::Lenient`: the defaults, exit 0, one JSON
line): it runs inside the operator's own agent and must never fail it over banto's
configuration. A config that breaks after the UI started therefore costs a hook
run every setting in the file, its `[brigade]` templates included, not just the
bad key.

**One banto UI per database.** A banto UI that would open a database another
running banto UI already uses does not start: it exits non-zero with one line on
standard error naming the database, the holder's process id when known, and the way
out (quit that banto, or give this one another database through `BANTO_DATA_DIR`,
or the config keys `data_dir` or `db_path`). The claim
is `single_instance::claim_database`, called in `main`'s UI arm and nowhere else:
`_mcp` and `_hook` are the running UI's own children (the hook is the agent's) and
open the database it holds without migrating it (see "Upgrading banto"), and `list` and
`versions` open none. It comes after the
database path is resolved and checked (a path inside an agent's home is refused
first) and *before* `Store::open`, because opening migrates, and a migration under a
running older banto would leave that one unable to reopen its own database. It also
comes before the terminal is touched, so a refusal leaves the screen alone. The
database's directory is created first so that a first run takes the lock too; the
lock is held until the event loop returns, the five-second shutdown included.

The lock is the operating system's (`std::fs::File::try_lock`: `LockFileEx` on
Windows, `flock` on Unix) on `<database file>.lock` beside the database
(`banto_io::instance_lock`). The path is canonicalised where it can be, so two
spellings of one database (a relative path, a link, `..`, another case of the same
name on a case-insensitive filesystem) meet at one lock file. The lock file is
opened for reading and writing, never deleted, and holds nothing, because Windows
forbids other processes from reading a locked file. The holder's process id is in a
sidecar, `<database file>.lock.pid`, written after the lock is taken and read only
to name the holder in the refusal: a hint, never consulted for the decision, so a
stale or missing one just leaves the process unnamed. *Measured* (worker-8,
2026-11-18, Windows 11 NTFS and WSL2 ext4): the lock is released at once, within
about 24 ms, when its holder exits or is killed hard (20 of 20 cycles); a child
that outlives its holder does not keep it; an append-only handle cannot take a lock
on Windows; and the bytes of a locked file are unreadable to other processes there.

*When the check cannot be made* because the lock file cannot be opened or locking
itself fails (a filesystem with no locks, as some network shares) the UI starts
anyway and the status line says so with the kind of the I/O error
(`single-instance check failed (…)`): refusing there would keep banto off a share
that merely lacks locks and protect nothing. A directory that cannot be created is
also an unchecked claim, but it does not start the UI: startup stops at the store,
which meets the same directory, exactly as it did before there was a lock. It also
means two bantos on one database, which is what this exists to prevent, can run; the
notice is the only sign. A banto on another database may still run beside this one, in the same data
directory even; the sweep and the file names are discussed under "Working files of
ended members". Not measured: the lock on a network filesystem, and on macOS.

**Upgrading banto.** A newer banto replacing an older one on disk touches three things
that outlive the binary, and each has a rule.

*The database is copied before it is migrated.* When the UI (`Store::open`, in `main`'s
UI arm) opens a database whose `PRAGMA user_version` is above 0 and below the schema
this build carries, it first writes `<database file>.before-v<N>` beside the database
(`banto.db.before-v15`; the file name of a `db_path` elsewhere is kept). `N` is the
version the migration reaches *first*, so the copy always holds schema `N - 1`: a v14
database becomes `banto.db.before-v15` even when this build goes on to v20. That is the
reading of the operator's hand-made `before-v15`, `-v16` and `-v17` beside a v18
database (each is the database before it became that version), and it lets a build
that carries schema `K` name the copy it can go back to, `before-v<K + 1>`, without
knowing which build wrote it. The copy is `VACUUM INTO` (a consistent snapshot) to
`<name>.partial` in the same directory, synced, then given its name by a hard link
(which fails where the name is taken, on NTFS and Unix, where a rename would replace
the file on Windows; a filesystem with no hard links falls back to looking and then
renaming), so a crash leaves at most a `.partial`, which the next start replaces. A
copy that already exists is never overwritten and no other is written: the older one is
the better one, and the start goes on. A copy that appears while this one is being
written is kept too, except on a filesystem with no hard links (FAT, some SMB shares):
there the look-then-rename is not atomic, and a copy that appears between the look and
the rename can be replaced. A brand-new database (no file, an empty one, version 0) and
a current one are not copied. If the copy cannot be written the start fails with one
error naming the intended path and the cause, and the database is untouched, *not
migrated*. A `.partial` is removed by the next start or by the attempt that failed; a finished copy
is never deleted. A database *newer* than the build (`UnsupportedSchemaVersion`) is
refused with the fix in the error: it was upgraded by a newer banto; run that build, or
go back with this build and the newest `banto.db.before-v<N>` beside the database with
`N` at most this build's schema plus one.

*Only the UI migrates.* `Store::open_current` is the door of `_mcp` and `_hook`: it
opens an existing database (never creating one), never migrates, never copies, and uses
it only when `user_version` is exactly the schema this build carries; any other value
(older or newer) is the refusal `banto was replaced on disk; restart banto`, followed by
the two schema numbers. `_hook` stays lenient (a refusal is "no store": no briefing,
nothing recorded, `{}` on stdout, exit 0). `_mcp` completes the MCP handshake, lists its
tools as usual and answers every tool call with that sentence as a tool error, so the
agent can show it rather than only find a server that failed to start. The reason: on
Unix a running banto's executable can be replaced, and the next child the UI starts is
then the new build; if that one migrated, the single-instance lock, which exists so that
nothing migrates a database under a running banto, would be defeated by the UI's own
children.

*The executable is resolved once.* At UI start, before the single-instance claim and the
store (backing up and migrating can take a while, and a banto replaced meanwhile would
otherwise become the baseline on Windows, or resolve to `<path> (deleted)` on Linux),
`exe::BantoExe::resolve` reads
`std::env::current_exe()` and the file's identity (`banto_io::file_identity::file_identity`:
volume and file index through `GetFileInformationByHandle` on Windows, device and inode
on Unix: the probe used for directories, which opens nothing for reading and so works
on a running executable). That value is handed down in `EmporiumSettings::exe` and
`Deps::exe`, and everything that names the executable uses it instead of asking the
system again: the `--mcp-config` file's `command`, the Codex `-c` overrides (the `_mcp`
server and the `_hook` command), the trust pane's argv, and the "can the hook carry this
path" judgment. At each *member open* (a spawn or resume of a brigade member, which will
start `banto _mcp` or the Codex hook) and at the trust pane's open, `BantoExe::check`
reads the identity of that path again: a file that is gone or is another file refuses
the open with the status line `failed to open: banto was replaced on disk; restart
banto`, before any member config is written or anything is spawned. A pane that is not
a brigade member starts no banto child and is not checked. The reason is measured (Linux
under WSL, 2026-11-18): once a binary is replaced by a rename, `/proc/<pid>/exe` reads
`<path> (deleted)`, a path with a space in it, and a `current_exe()` asked at each use
would have handed the Codex hook command a path it cannot carry and dropped the hook
without a sign. A banto that cannot name its own executable at all still starts; each
member open then fails with the system's reason. One that names it but cannot read the
file's identity also starts, and shows one startup notice that a replacement cannot be
noticed this run (with the error kind); its member opens are not refused. Not
measured: what replacing a *running* executable does on Windows (the check covers a
rename-aside, which Windows allows); an in-place rewrite keeps the file's identity and
is not noticed (Unix refuses that while the executable runs).

*`banto --version`* prints `banto <package version> (commit <commit>, schema <n>)`, for
example `banto 0.1.0 (commit abc1234, schema 18)`. The commit is
`option_env!("BANTO_BUILD_COMMIT")`, which `crates/banto/build.rs` sets: a `BANTO_BUILD_COMMIT` already in the
build environment (the release workflow's) wins, cut to 12 characters, otherwise `git
rev-parse` (`unknown` when no `.git` sits beside the workspace or git fails); it is printed as given;
absent or blank it is `commit unknown`. It does not print the dirty flag. The schema is
`banto_io::store::SCHEMA_VERSION`, the number the migrations end at. `-V` prints the same.

**Working files of ended members.** The data directory holds two kinds of
file per member that nothing used to delete: the MCP config
(`mcp/<brigade_id>-<token>.json`, rewritten by the emporium every time it opens
the member) and, for a Goinkyo, the consultation request
(`mcp/goinkyo/<brigade_id>.txt`, written by the `_mcp` process before the member's
row exists). The **emporium** (banto's own UI process) sweeps them, and only
it — the `_mcp` processes write files but never delete one.
Immediacy is not a goal: a file is removed some time after its member ended.

*What is deleted.* A file, and only a file, for which all of these hold:

1. its name is exactly one banto writes, for a token banto issues:
   `<id>-director.json`, `<id>-goinkyo.json` or `<id>-worker-<n>.json` in `mcp/`
   (`<id>` a decimal brigade id from 1 and `<n>` a Worker number from 1, neither
   with a leading zero), or `<id>.txt` in `mcp/goinkyo/`. The one function family
   that writes these names is the parser's only grammar, and a token outside that
   set gets no file at all (a Claude member with such a token fails to spawn;
   a Codex member has no config file and is unaffected). Everything else —
   `7-evil.json`, `07-worker-1.json`, `7-worker-01.json`, `7-Worker-1.json`,
   `7-worker-1.JSON`, the message logs, the database — is never a candidate;
2. `mcp/` and `mcp/goinkyo/` are real directories: if either is a symbolic link,
   junction or other reparse point it is skipped whole, and a candidate that is
   itself a link or a directory is skipped;
3. the store has no member that owns it: for a config, no member row with that
   brigade and token; for a request, no member row `goinkyo` in that brigade. Only
   the bare `(brigade, token)` of every row is compared, whatever the row's role or
   agent say, and a row that cannot be read at all stops the sweep;
4. the file was last written at least thirty minutes ago, read just before the
   deletion (an unreadable time, or one in the future, is "not old").

*What decides to sweep.* Only a data directory whose own database this process
has open: the resolved database path must equal `<data dir>/banto.db` (compared
as written after both were made absolute; an unknown or relative one, or any
other database — a test profile, a `db_path` in the config — means no sweep).
The store is the whole of the authority, so an instance with another store never
deletes anything, however it shares the directory. This is checked at the edge,
where the emporium runs the command (`Resolved::sweepable_data_dir`).

*When.* Sixty seconds after the emporium's first tick and every ten minutes
after that, and at no other time: ending a member or disbanding a brigade does not
ask for a sweep, since what it just ended is younger than the grace and could not
be deleted. The directories are listed **before** the store is read, then each
candidate's age is read, then it is deleted. A file that cannot be deleted (in
use, no permission, already gone) is counted and tried again next time, never an
error, and a store that cannot be read deletes nothing.

*Why that is enough.* A consultation request exists before its Goinkyo's row, and
a Goinkyo's file names are fixed (`7-goinkyo.json`, `7.txt`) and so reused by the
next consultation: the store alone cannot tell a request about to be adopted, or
a name about to be reused, from a leftover. The age test can, because banto
rewrites a member's config every time it opens the member and writes a request
when it is filed — a file about to be used is minutes old, not half an hour. A
config written while the store is being read is not in the listing at all.

*What this does not guard against.* A wall clock that jumps forward by more than
thirty minutes, or a file restored with an old modification time (either looks
old); a process suspended for more than thirty minutes between writing a request
and registering its Goinkyo; the moment between the last look at a file and its
deletion (there is no "delete only if unchanged"); a data directory whose root is
itself a link, which is taken as the operator's choice; and another banto with a
different database writing the same file names in the same directory (nothing
stops two stores from both using `1-director.json`; only the sweep is safe from
it). It is also assumed, not measured, that a running Claude has read its config
at launch and does not need the file again. The logs and the database are never
deleted.

**Message log (`[brigade] message_log = true`, off by default).** For someone
developing banto who wants to audit what the agents told each other. Every
message `send_to_peer` accepts, and every `consult_goinkyo` request (as the text
the Goinkyo reads), is appended in full to
`<data dir>/logs/brigade-<brigade_id>.log`, written by the
`banto _mcp` process that handled the call (`crates/banto-io/src/brigade_log.rs`).
The messages banto itself writes to the Director about a Plan are logged too, from
banto's own sender (`from=banto`), once the transaction that wrote them has committed
(the store hands the written row back and logs nothing): the `_mcp` process logs a
release, and the UI process logs an approval and the operator's close from the
Planner's tile, since it made those writes and knows the logs directory. The UI process
drops a failed log write without a note, because stderr is the terminal there. A
Director's own `close_planner` writes no message, so there is nothing to log.
The file's name is not configurable, so it is always inside banto's own data
directory (wherever the operator put that). An entry is a header line starting with `@@@` — UTC time, `message
#<queue id>` or `consultation-request`, `from=<token>` and `to=<token>` or
`to=role:<role>` (a display name in quotes after its token), and last
`bytes=<n>` — then the body verbatim, then two newlines:

```
@@@ 2026-11-13T09:15:02Z message #42 from=worker-1 "impl" to=director bytes=34
Parser check finished (synthetic).

```

`bytes=` is the length in bytes of the body as given, nothing the log adds
counted; because the body is verbatim, a line of it can look exactly like a
header, and a reader must skip `bytes=` bytes after the header line (and the two
newlines) rather than scan for `@@@`. Each entry is handed to the OS whole, in one
`write` on an append-only handle; it could interleave with another process's
only if the OS accepted the write short and a second one were needed. No lock is
taken. Measured on one machine (local NTFS, 16 processes at once, entries up to
1 MB each) that never happened — a measurement, not a guarantee. A log that cannot
be written never fails the tool call or changes its result (one note on stderr, never stdout,
the MCP channel; every later entry is still attempted). There is no reader,
rotation or cleanup: **the file holds real conversation content, banto never
rotates or deletes it, and it must not be committed anywhere.** Brigade ids are
never reissued within one database (`brigades.id` is `AUTOINCREMENT`); a replaced
database starts over at 1 and would append to the old files.

**Codex carries the same server a different way — no config file at all.**
Codex has no `--mcp-config` equivalent; the launch instead adds `-c
mcp_servers.banto.command=...` and `-c mcp_servers.banto.args=[...]`
overrides naming the identical `<banto executable> _mcp --brigade <id>
--member <token> --role <role> [--session <id>]` invocation (structured TOML
fields Codex hands its own process spawner directly, not re-split by a
shell), plus `-c mcp_servers.banto.default_tools_approval_mode="approve"` to
bypass Codex's own per-tool approval prompt for this server — repeated on
every single launch rather than written once to `~/.codex/config.toml`, since a
`-c`-registered server can't persist that trust at all, and (measured
2026-07-28) the bypass degrades silently, no error and no warning, the
moment a launch leaves it off (`crates/banto/src/launch.rs`'s
`CodexBrigade::overrides` and the override functions it calls). This is a
different Codex prompt from the hook-trust one gated in "Brigade" below —
tool approval and hook trust are Codex's own two separate mechanisms, solved
two separate ways here.

The server shares banto's own sqlite store with the TUI process and exposes
eight tools. `send_to_peer` and `check_messages`, and no other, carry
`_meta: {"anthropic/alwaysLoad": true}` in `tools/list`, so Claude Code does not defer
them: in the 2026-11-22 demo the Claude Workers never loaded either, called
`check_messages {}` blind, and never read its description. `send_to_peer` is every
member's first real call and the `message` misnaming came from members without its
schema; `check_messages` carries the sentence about an interrupt. Measured on Claude
Code 2.1.330 (Windows, 2026-11-22, from the transcripts): a session created after the
change sent both tools with no `defer_loading` key and called `send_to_peer` with
`text` on its first try, without ToolSearch; four sessions started before it and
resumed by the restart kept sending both with `defer_loading` true (for three of them
the request shape hash was identical before and after). Why a resumed session keeps
its earlier deferral is not verified. So the key takes effect for a session Claude
Code starts with it, and a member created before this build does not see these two
descriptions until it is a new session. The key is Claude Code's, and Codex reads the
same `tools/list`:
- `send_to_peer(text[, to])` — enqueues a message: a Director broadcasts to
  every Worker by default, or a Worker/Goinkyo sends to the Director;
  `to` names one specific member instead — the only way a Director reaches
  a Goinkyo, since a broadcast never does. A call that sends `message` and no
  `text` is read as if it had sent it as `text`, because that was the one wrong
  name every failing call used whose arguments could be read (47 of 4,132 Claude
  calls and 15 of about 1,030 Codex calls failed on a missing `text`, measured on
  2026-11-22; all 47 Claude failures came from members without the schema in their
  prompt, which was not checked for the Codex ones). A `text` that is absent or
  null counts as not sent; any other `text` wins when both are sent, and an empty
  one is still refused. The schema does not list `message`. A `text` over 25,000 bytes
  of UTF-8 is refused, not cut: the error gives the limit and the size and says to split
  the message or write the long part to a file and send its path. `interrupt_worker`'s
  `text` has the same limit, and it holds for every sender and every recipient, because a
  sender cannot know the recipient's product.
- `check_messages()` — pulls the messages addressed to this session's role
  that it hasn't seen yet, wrapped in framing that names them as relayed from
  another AI rather than a direct operator instruction. A call returns the oldest
  unread messages that fit in 32,000 bytes of UTF-8, counted over the whole result
  (preface and headers included), and moves the cursor only past those. When mail is
  left, the result ends with the line `[banto] N more message(s) waiting. Call
  check_messages again to read them.`, which `tools/measure` keeps out of the last
  message's body. The cursor is the only page state, so the tool takes no argument.
  Why: Codex 0.172.0 cuts any tool output above about 40,000 bytes of UTF-8, keeping the
  head and the tail and dropping the middle without an error (measured on 2026-11-27;
  ASCII is cut near 40,000 characters, Japanese near 13,000 to 15,000, and no setting
  raises it), and a cursor moved past the cut middle meant the recipient never saw it.
  Over 2026-08-07 to 2026-11-27 the largest message was 24,780 B and the largest delivery
  32,246 B (two messages; the only one past 30 KB, and over the budget, so it would now go
  in two pages). The send limit sits below the budget by more than the framing (766 B at
  most), which makes a page of one message always possible. The page is the most messages
  that fit: all of the unread ones when they fit without the line about the rest, else the
  longest prefix that fits with it. A message too big for a page, which can only have been stored before
  the send limit, is delivered alone, and a page is never empty while mail waits.
  A partly read inbox changes nothing else, because everything that asks whether mail is
  unread compares against the cursor: the relay's unread check, a Claude wake waiter's
  `poll_wake` and `brigade_status` all keep seeing the rest as unread. The wake hook fires
  only for a wake the relay issued, so the remainder wakes no one by itself and nothing
  loops; the relay's idle streak, 60 s cooldown and three attempts per unseen batch are the
  backstop for a member that does not page on its own (a Codex member is woken through
  `codex queue` under the same rules). A batch is what waits past the member's cursor, and
  the relay is told two numbers per member each tick: the cursor and the id of the newest
  waiting message (`RelayObservation::unseen_batch`, one store read that also answers
  whether mail waits). The attempts start over when either differs from the tick before: the
  member read a page, even a partial one, or newer mail arrived. A member that pages
  through a long inbox one wake at a time is therefore woken until it has read all of it,
  and one that reads nothing is woken three times per batch and then left alone until it
  reads or something new arrives. The cooldown and the idle streak are not reset by a
  new batch, so a read does not bring a wake the same minute, and a Codex member's wake in
  flight or held still blocks the next one. A recording made before the batch was observed carries a zero
  batch on every tick and so counts as it did then: the attempts run out over the whole
  inbox. An interrupt behind more than a page of older
  unread mail is not delivered ahead of it, and can be overtaken (see the gate below).
- `brigade_status()` — this member's own identity plus a roster of its addressable
  peers, each with what it's doing right now and whether it's holding unread mail from
  this member. Replaces an earlier bare ping-style health check, added once dogfooding
  showed a Director launched with only the two message tools and no roster information
  mostly never used them. A Claude peer's state is its live file's own word (`busy`,
  `waiting`, `idle`), except that `shell` prints as `idle (background command
  running)`. When several live files name the peer's session — Claude Code leaves
  behind the file of a process that died without removing it — only those whose
  process is alive count (one that records its start time must also match it, so a pid
  since handed to an unrelated process does not keep a dead peer's last word alive),
  `busy` before `waiting` before `shell` before any other, and `not running` means
  every file naming it is dead. Every other reading of the live files follows the
  same rule: the relay's idle reading, the list's activity dots, the quit question
  and the tile's state. Where the platform can read a process's start time
  (Windows, Linux, macOS) that is one start-time check per live file per pass, and a
  file with no recorded start time, or one whose start time cannot be read or parsed,
  counts by its pid alone. A
  Codex peer's state is read from its rollout's last turn marker: `busy (turn in
  progress)` when a turn has begun and not ended, `idle (turn ended; background work
  not visible)` when the last one ended, `running` when it is alive with no turn
  record to read, and `not running` when it is gone. Its limits: a background command
  left after a turn is not visible, so such a peer reads idle; a pending approval or
  question is not visible either, so such a peer reads busy; Codex never reads
  `waiting`. The hosted tile can disagree, because it reads the pane's own OSC 7501
  report first, and that report lives in the UI process, which this tool (answered by
  the separate `_mcp` process) cannot see. The relay's nudge reads the same rollout
  marker, so the nudge and this tool agree.
- `consult_goinkyo(kind, title, question, my_case, settled, unsettled, blind_spot[,
  their_case][, about][, alternatives])` — Director-only: files a written
  consultation request and creates the Goinkyo's member row (see "Brigade" above
  for what happens to that row next). `kind` is `arbitration` or `design`; a
  design consultation requires `alternatives`, and `their_case` and `about`
  belong to an arbitration. `title` is required: a short one-line title for the
  consultation, reduced like any text someone else wrote (`display_text`: control
  characters and invisible format characters dropped, whitespace folded) and
  refused when nothing visible is left or when it is wider than 24 display columns
  (a wide character counts two). The operator's list shows it, once the
  consultation has ended, as "Goinkyo: <title>" ("Ending a consultation"); the
  field's description tells the Director not to write the word itself and to put
  what identifies the consultation first, because a row shows only the first 12
  columns of it at the default sidebar width. The Goinkyo's own briefing and request
  file do not carry it. `about` names the Worker the disagreement is
  with, which makes `their_case` required too; omit both for an impasse with
  no specific Worker. Refuses if a Goinkyo already exists for the brigade —
  only one consults at a time; `dismiss_goinkyo` ends the current one. It is
  never refused for the operator's `goinkyo_consult` setting: that is a briefing
  instruction, not a gate (see "How readily a Director consults the Goinkyo").
- `dismiss_goinkyo()` — Director-only: ends the brigade's active
  consultation by removing the Goinkyo's member row (see "Brigade" above for
  what that triggers). Refuses if no Goinkyo is currently part of the
  brigade.
- `name_member(member, name)` — Director-only: sets, changes or clears (empty
  `name`) a Worker's display name (see "Display names" in "Brigade" above for
  the rule). `member` is the Worker's token; the Director and the Goinkyo
  cannot be named. The result says what it did or why it refused. The tool's
  description tells a Director when it is worth doing — when it gives a Worker
  a standing role — and that the token stays the address: `send_to_peer`'s `to`
  takes tokens only, and a display name given there is refused with the list of
  token-and-name pairs.
- `request_decision(question?)` — Director-only (by the store's live membership,
  checked again in the write's transaction): records that the brigade is waiting on the
  operator's decision, and returns at once. `question` is optional (at most 4000
  characters, line breaks kept, a longer one refused rather than cut; a `text` a caller
  still sends is ignored and nothing of it is stored); the Director writes the
  question in its own pane first, where the operator answers, then passes the same
  text as `question`, and the description and the result say that the question is read on the reading screen while the list and the
  title show only the fixed tag. Without `question` the request works as before and the
  screen says the question is in the pane. It does not block, is not named as an ask,
  and its result claims no bell or notification, true whether `request_attention` is on
  or off; a second call while one is open is a new request and replaces the question.
  See "Decision (2026-11-15)" and "Decision (2026-11-26)".
- `update_progress(stage, tasks?)` — Director-only, checked as
  `request_decision` is: replaces the brigade's Progress with what it sent, whole or not
  at all. A task may carry `outside_plan` (a boolean); a key the tool does not list, and
  the removed `off_plan`, are refused ("Decision (2026-11-30): a task outside the Plan"). Its result tells the Director the write was recorded and that it may end its
  turn with no text for the operator. See "Decision (2026-11-26)".
- `open_planner(title, request, known?)`, `close_planner(result)` — Director-only;
  `read_plan(part?)` — every member, in parts when the view is long (item 8 of "Decision
  (2026-11-26): the Planner"); `write_plan(body, summary)` and `release_plan` —
  Planner-only. Each checks the caller's role from the store at call time and again
  inside the write's transaction. See "Decision (2026-11-26): the Planner".
- `interrupt_worker(member, text)` — Director-only (by the store's live membership,
  checked again in the write's transaction): delivers `text` to a Worker as an
  ordinary message and, for a Claude Worker whose relay is on, has banto refuse that
  Worker's next tool calls (up to 3) until it reads it. It cannot stop a turn: see
  "Interrupting a Worker's turn" under "Auto-relay". Both arguments are required;
  `member` is one Worker token of the caller's own brigade (no broadcast; the
  Goinkyo and the Director are refused). A wrong type is an error and an unknown key
  is refused, because the server otherwise reads arguments by name and ignores keys it
  does not know, so a misspelt argument would pass without a word. The one
  exception is `message`, read for `text` by the same rule and for the same
  reason as in `send_to_peer`, and an error about it names `text`. The result says
  what banto decided, waiting up to about 2 s for it, or that the request is queued
  and `brigade_status` shows what followed, or that the member is gone. The tool's
  description says what it does not do (below). See "Interrupting a Worker's turn" under
  "Auto-relay".
- `interrupt_gate(tool_name, agent_id)` — not for a model: the answer to the
  `PreToolUse` hook of a Claude Worker whose relay is on, from the Worker's own
  `_mcp` (below). It is listed in `tools/list`, since the hook can only call a tool
  the server lists, and a Codex briefing does not name it.

What the other tools show of a name, looked up live on every call and never
cached in the server process (so a rename is visible to the very next call):
`brigade_status` adds, per peer, the name in quotes after the token and the
peer's agent product when the store knows it (`worker-3 "impl" (Claude) — idle`),
and the caller's own name to its `You are …` line; `check_messages` headers and
`send_to_peer`'s `Delivered to …` add the name in quotes after the token
(`[from worker-3 "impl" — to you]`).

The text of a message is pulled, never stdin-injected: even though the embedded
banto is the sole writer to a child's stdin, injecting a peer's message there would
forge operator input mid-turn; a tool result respects turn boundaries and carries
the firewall framing for free (`crates/banto/src/mcp.rs` module doc). The fixed wake instruction under "Auto-relay" starts a turn, so a message can
cost its recipient a turn. It writes
nothing into a *busy* member's pane: `interrupt_worker` refuses the Worker's tool
calls from a hook instead, and the message itself still travels by pull.

**Verified end to end against real Claude Code** (`docs/notes/mcp-spike.md`,
2026-07-23, follow-up 2026-07-25): `claude --strict-mcp-config --mcp-config
<file> --allowedTools "mcp__banto__banto_ping" -p "..."` round-tripped a real
handshake, tool list, and tool call against `banto _mcp` launched exactly as
production code launches it. The spike's own stated gaps, not glossed over:
multiple concurrent `_mcp` servers under real sqlite contention, and
non-Windows, were both explicitly marked "not yet verified" there. The
2026-07-25 follow-up is what motivated the role-briefing mechanism above and
the ping-to-`brigade_status` rename: a full day of dogfooding produced zero
Director-initiated messages, traced to a member having no idea a brigade
existed in its own context at all — an information gap, not a reliability one.

## Auto-relay

A Director↔Worker exchange pulls each message's text through MCP. With the
relay in `auto`, unread mail can wake an idle recipient for a turn over its
whole context. Claude is woken by an asyncRewake hook and Codex through
`codex queue`; neither wake types into a pane. The relay observes every hosted
brigade pane, including off-stage panes. It requires consecutive idle samples,
observes a cooldown and an attempt cap, and holds a wake while its first-turn
watch is active. A wake can fail or be held, so a send is not proof
that the recipient read the message. The busy Worker's interrupt is described
under "Interrupting a Worker's turn" below.

### Waking a Claude member

Under automatic relay, every Claude member gets SessionStart and Stop hooks and
a PostToolUse hook limited to `mcp__banto__check_messages`. Each starts the
same `_wake` waiter with a 24-hour hook timeout; a Worker also gets the interrupt
gate. Manual relay adds no settings file. The waiter opens only the current schema
of banto's database and never an agent home. Each new waiter supersedes the old
one. The UI issues a wake by incrementing the member's counter; the waiter polls
in immediate transactions, consumes all issued wakes together, and exits 2 with
the fixed check-messages instruction on stderr only when mail remains unread.
An issue made before a waiter starts remains available for it. A consumed wake
with no unread mail is silent.

The store answers each issue with success or failure. A pending answer is not a
receipt; a failed write returns the wake to free, does not consume an attempt,
and is reported on the status line. Once the write succeeds, its ten-second
receipt window begins. An issued wake counts as nudged until the waiter consumes
it. If ten seconds pass without a receipt, banto holds further wakes and tells the operator once to ask
the member to check its messages. A late receipt or the mail being read releases
the hold; a not-idle reading does not. Retries for still-unread mail remain
subject to the relay cooldown and attempt cap.

A member whose first turn is still expected is not woken: a wake would start a
turn of its own and hide whether the first prompt started one. The hold lasts as
long as the first-turn watch, including after its notice.

When a known Codex pane has enabled Win32 input mode (`CSI ? 9001 h`), banto
forwards exactly Shift+Enter and Ctrl+J as Win32 key
press and release records. The pane's own mode is tracked
until `CSI ? 9001 l`; this is not inferred from another pane. The spawn event
records the launched agent even before a new session is indexed. Its agent field
is optional for older replays; an unconflicted session row or member fact can
also establish identity. Conflicting known identities disable this encoding.
Without that
mode, for non-Codex panes, and for other modifier
combinations, the existing key encoding applies. In particular, the legacy
Shift+Enter encoding is a line feed.

Every status that names a brigade member — the wake and first-turn notices — names the brigade the way the
operator knows it, by its Director's *current* session title in quotes:
`relay: nudged worker-2 of "Fix the relay draft guard"`. The title is reduced
first — control characters, escape sequences and invisible format characters
(bidi overrides, zero-width joiners) are dropped, an ASCII `"` inside it becomes
`'`, and a title or name that reduces to nothing counts as absent — then cut to one
line of at most 28 display columns (an ellipsis when cut, never between a letter
and its combining mark or inside a flag); when the Director's
session is not known or has no title, the title the brigade was formed under is
used (empty when the Director's row had none then, which is stored as an empty
name, never the row's id), and only when neither exists the number
(`worker-2 of brigade 7`). Members
of several brigades are grouped so each name is said once (`worker-1, worker-3 of
"A" and worker-2 of "B"`). The brigade number is an identifier for agents and for
banto's own plumbing; the operator is never shown it where a title is known.

The nudge notice also says what prompted it — the sender and first line of the
newest message addressed to the nudged member: `relay: nudged director of "Fix
the relay draft guard" ← worker-3: stage 2 is done`. The line is cut to at most
60 display columns (an ellipsis when cut); with no message to quote the notice is
the short form, never an arrow with nothing after it. Only the nudge notice
carries this; how often and how long a status shows is unchanged.

**Waking a Codex member (through its queue; replaces the Codex gate of 2026-11-19).**
A Codex member is never typed into by the relay. When the relay would nudge it
(idle for `RELAY_IDLE_STREAK_REQUIRED` ticks with mail waiting, subject to the
cooldown and the attempt cap), banto runs `codex queue --thread <session id>
--message <the nudge sentence>` through the binary the member was launched with,
off the event loop, on one thread, one request at a time
(`Cmd::QueueCodexMessage`; the answer comes back as `Event::CodexMessageQueued` in
a later loop iteration). Codex then starts a turn with the sentence by itself, so a
picker, a dialog or a draft in the composer is not touched. A queued message starts its turn up to 10 s after the queue is
made (a 10 s beat; measured, `docs/notes/codex-wake-spike-2026-11-23.md`), at once
after a turn of the operator's ends (about 12 ms after an Esc-interrupted one), about
0.3 s after a start-up dialog is answered, and about 1.5 s after `codex resume`
loads a thread that had the message queued.

A wake left queued is delivered when its thread is next loaded: inside banto, or by
a plain `codex resume` outside banto. Banto cannot take it back.

The wake is judged only by what the member does, read from the member's own idle
reading (the rollout's, as for any member), never from the reading the Claude path
adjusts for a line banto has in flight, and never from ids the queue or the rollout
carry. Within 20 s (`CODEX_WAKE_WINDOW`), counted from when the answer to `codex
queue` arrived and not from when it was asked for, the wake is received if the
member reads not idle (a turn of the operator's counts) or its unread mail is gone.
Still idle when the window ends, or unreadable (its idle state cannot be taken),
it is not received, since a received wake needs evidence: the member is put on
hold and the operator is told once, with no cause named, because a message accepted and not
taken up looks the same whether a dialog is up, Codex is slow or the queue is stuck:
`relay: woke <member> but nothing happened — look at its pane, answer what it shows,
or type it a word`. A held member is not woken again for that mail. The hold ends
only when the member reads not idle on a tick after the hold began, or its mail is
read. A pane that exits and is put back by banto's own relaunch of a Worker (the
reopen after an agent updated itself) keeps the hold, since the message is in the
thread and not in the pane; any other exit (the Director's, the Goinkyo's, a brigade
being closed, a pane the operator closed) takes the member off the stage and drops
the wake with it, and so do leaving the brigade and unstaging. The next pane then
starts with no wake and no attempts, and what keeps it from waking a thread whose
earlier message is still queued is the 5 s start guard below. Mail that
arrives while a member is held changes nothing. A held member's mail does not hold
the brigade-quiet bell; a wake that is out (asked for, or inside its window) does,
and the quit question counts it as a nudge (`QuitReason::Nudged`).

A second wake for the same unread mail waits until the member has read idle for a
whole window with no break since its last not-idle reading (a message queued behind
a turn of the operator's starts when that turn ends, and a member seen idle for a
couple of ticks in between is not one the first wake missed), as well as the
cooldown and the attempt cap. The first needs the usual idle ticks only, and so does the
first after the member's unseen batch changed (it read a page, or newer mail arrived):
that mail has not been woken for. A Codex
process younger than 5 s (`CODEX_WAKE_START_GUARD`) is not counted idle: a message
queued earlier flows about 1.5 s after the thread loads. That guard does not cover a
dialog that is up when a pane is reopened (a queued message then flows when it is
answered, however long that takes) or a thread that was interrupted before it
exited; neither is measured.

How an unsuccessful `codex queue` is treated depends on what is known. A non-zero
exit queued nothing, so the wake may be asked for again under the same limits, and
the status line says the exit code and what Codex said. A process killed at its 5 s
timeout, an exit 0 with output banto does not recognise (Codex probably queued it),
and a `codex` that cannot be started at all each put the member on hold with a notice
that says which it was: the first two may or may not be queued, and a retry could
deliver twice; the last cannot be helped by trying again. None falls back to typing.
An answer that never comes puts the member on hold after 30 s
(`CODEX_QUEUE_ANSWER_GIVE_UP`), so a lost answer ends. The queue's `message_id`,
`client_id` and `turn_trigger` are not read back.

`[brigade].relay` in config.toml (`RelayMode`, default `Auto`) toggles this
off (`Manual`) for an operator who would rather prompt `check_messages`
themselves.

**Interrupting a Worker's turn — `interrupt_worker` (the gate replaced the Esc 2026-11-24).** A
message is pulled with `check_messages`, which a Worker calls only when its current turn
ends, so a task the Director had cancelled, or one the operator's new information changed,
ran to its end and cost tokens and time. The operator's rulings: the Director does the
stopping, as an MCP tool; he stops a Worker himself with Ctrl+C in its pane; banto adds no
mechanism to keep his input out of this; and banto types no keystroke into a pane for it.
banto first pressed Esc into the pane (settled 2026-11-22). It was removed because a typed
key is operator input forged on the operator's behalf (DISCIPLINE §3) and the cut call read
in the Worker's transcript as refused by the user. What replaced it is a refusal of the
Worker's next tool calls by a Claude Code `PreToolUse` hook (measured in
`docs/notes/claude-wake-spike-2026-11-23.md`). The tool is listed under "MCP mediation
server". It delivers `text` as an ordinary message, pulled and framed like any other; the
text never goes through the pane.

*What it can and cannot do.* It cannot stop a turn. A turn that calls no tool runs to its
end, and a call already running is not cut. What it does is refuse the Worker's *next*
tool calls: each is answered with a note to read its mail, and the refused call never
runs. The tool's description says all of this, so the Director weighs it before using it:
use it when the next steps of a turn cost more than refusing them. If the stop is the
operator's wish, the Director's text should say so: the inbox framing ranks text relayed
by another AI below a direct prompt.

*The gate.* One file per hosted Claude Worker whose relay is on (`gated_member` in
`crates/banto/src/embedded/emporium.rs`), written at every launch beside its MCP config
under the same name family (`<brigade>-<token>.settings.json`, swept with the member), and
passed as `--settings` before `--mcp-config`. It holds one `PreToolUse` hook, with no
matcher so that it sees every tool and a subagent's calls too. The hook is of type
`mcp_tool`: it calls `interrupt_gate` of the server named `banto`, which is the Worker's
own `_mcp`, with `tool_name` and `agent_id` (empty for the main agent, set for a
subagent); it is listed in `tools/list` like any tool of the server, and its description says
it is not for a model to call, so none does. The Director, the Goinkyo, a Codex
member and a Worker under a manual relay get no file, so no hook that could slow or fail
them. The hook has a short timeout, because its default is ten minutes and one wedged
`_mcp` would hold every call of a Worker for that long; every failure of the gate (an
error, a timeout, a server that has exited) lets the call through. It sets no
`onFailure: block`, and no tool is disabled, so a broken gate can never stop a Worker.

*What the gate decides* (`gate_decision` in `crates/banto/src/mcp.rs`; each rule is pinned
by a test), in this order:
1. A caller that is not a Worker of its brigade is let through.
2. With no unread interrupt for this Worker, everything is let through and every count is
   forgotten, except a subagent's `check_messages`, which is refused (with or without an
   unread interrupt): the mail is the main agent's, and a subagent that pulled it would
   advance the cursor and leave its parent nothing to read. A newer unread interrupt than
   the one being watched starts every count again.
3. With one unread, a subagent's `check_messages` is refused with the subagent's reason,
   outside the count: it uses up none of that subagent's refusals and writes no word,
   before and after the cap opens.
4. banto's own tools (`mcp__banto__*`) are always let through: reading the mail is how
   the refusals end, and nothing else is on an allowlist.
5. Any other call is refused until it has been refused 3 times for that `agent_id`; the
   cap is the same for the main agent and for a subagent, and a hand-back
   (`SubagentHandback`) or a tool search counts like any call. After that the agent's calls
   go through. 3 is what was measured: a Worker that has to search for a deferred
   `check_messages` spends one refusal on the search.
A failure to read the store lets every call through, a subagent's `check_messages` too.
The counts live in the memory of the Worker's `_mcp` and nowhere else. A restarted `_mcp`
forgets them, at worst three more refusals, and never a wrong one. Reading the message is
what ends the refusals at once, whatever the counts say. A `check_messages` page that stops
short of it (older mail fills the page) is not reading it, and reading an earlier page neither
clears nor resets the counts. A Worker that keeps calling `check_messages` is never refused for
it and is let through on the page that carries the interrupt; the refusal note tells it to keep
calling until the result stops saying more is waiting. A Worker that reads one page and goes on
with other tools is refused three times and let through on the fourth, with the interrupt still
unread: an interrupt behind more than a page of older unread mail can be overtaken. That was
accepted. The cursor is one number, so putting the interrupt first would mean skipping the older
mail or keeping a read state per message (a migration), and Director-to-Worker mail measured at
about 10 KB at most per delivery, so a full page of older unread mail ahead of an interrupt is
rare.

*Storage.* The message and the interrupt request are written in one transaction: the
request is a property of the message row, which needed schema migration v21 on
`brigade_messages`: `interrupt` (INTEGER NOT NULL DEFAULT 0) is the request, and
`interrupt_outcome` (TEXT) stays NULL until a decision is written; a non-NULL value also
means the request is taken. Two processes write it, and the table of which word may be
written over which is one `match` on the enum (`InterruptOutcome::replaceable`, pinned by a
test). The UI decides first, over NULL only (and it still decides a request the gate wrote
first: the tick lists the rows with no word, and those with only `gated` or `capped`
that are unread, once per request), with `read`, `no-pane`, `relay-manual`,
`codex` or `armed`; it can see what is hosted and the configuration, which the Worker's
`_mcp` cannot. The Worker's `_mcp` writes `gated` (over NULL or `armed`, at a refusal) and
`capped` (over NULL, `armed` or `gated`, when the cap lets the *main agent's* call
through; a subagent that reaches the cap leaves the word at `gated`, because the Worker
itself has not been let through). The gate never reads the word. A row an older banto wrote
(`pressed`, `stopped` and the like) reads as no word; no row was migrated. The tool
waits up to about 2 s for the UI's first decision; without one it answers "queued, not
decided yet; `brigade_status` shows what followed", and if the row is gone because the
member was dismissed, or its brigade disbanded, meanwhile it says the member is gone.

*When banto decides.* In the UI process, once, on the first tick that sees the request.
Writing the word marks the request taken, and the gather reports untaken requests
whatever the member's read cursor says, because a Worker can pull the message before the
UI looks. A tick on which the store cannot be read decides nothing and forgets nothing it
decided before. The same tick resets the member's nudge cooldown and attempts, so that the
nudge which delivers the message is not held back by the 60 s cooldown. The first rule
that applies decides (`judge_interrupt` in `crates/banto-core/src/engine.rs`; the order is
pinned by a test):
- `read` — the Worker had already read the message.
- `no-pane` — no hosted pane to arm: its brigade is closing (`closing`), no pane is
  hosted for the member (`not-running`), a hang-up is already queued (`ending`), or the
  pane is not ready to be judged (`starting`: an open pane with no session id yet, or a
  product not resolved yet). A pane that is still starting may well carry the hook, so the
  gate can refuse a call while the word says `no-pane`: the word is the UI's judgement at
  one moment, never the gate's input.
- `relay-manual` — the relay is `manual`, so the Worker has no gate; the message is
  delivered when it next pulls.
- `codex` — a Codex Worker has no gate; the message is ordinary mail.
- `armed` — a hosted Claude Worker with the relay on: its next tool calls are refused.
  It is a promise made at launch, not something observed: if the operator's settings
  disable hooks (`disableAllHooks`, say), the gate refuses nothing and nothing says so.
  Unmeasured.
The reason of a `no-pane` goes on the pane-log line of the outcome's store intent (`why=`)
as that one fixed word, never into the column.

*Nothing is typed.* The wake hook can reach a Worker that has no tool call left in
its turn; a turn that calls no tool is never gated. The things the Esc needed are gone
with it: the 300 ms quiet time after a key, the Enter-only repair of a restored nudge line,
and the reading of the input line for an interrupt.

*What the operator sees.* The status line says on the tick that arms it: `relay: <worker>
got an interrupt`, followed by the first line of the message reduced as the nudge
notice's is. It does not say the Worker is being refused: that is only true once the gate
has refused a call, and a request seen again after a restart may be past the cap. Nothing is read
from the pane for this, so no notice and no log line quotes a screen.

*What the Worker and the Director see.* When the gate refused a call for the message (the
word is `gated` or `capped`) and the word was in the store by the time the Worker pulled,
the Worker's inbox header for that message says so, after `to you`; a Worker that pulls
before any refusal is told nothing, and `armed` and every other word get no suffix. For
`gated`: ` — banto refused tool calls in your session so that you would read this; those
calls never ran, and the refusal was banto's, not the user's`. For `capped`: ` — banto
refused tool calls in your session so that you would read this, then let the work go on
unread; the refused calls never ran, and what ran after them ran past this message`. "In your
session" is deliberate: a row can be `gated` by a subagent's refusals alone. The refusal
reasons are in `crates/banto/src/mcp.rs`, in three forms (the main agent's, a subagent's,
and a subagent's `check_messages` while nothing is unread); none holds the number of
refusals. One more sentence about it lives in the `check_messages` tool description, not in
the Worker briefing, because an operator's own `worker_prompt` would have lost a sentence
placed in the briefing: "A message whose header says banto refused tool calls for it is an
interrupt from your Director: the refused calls never ran, and it was banto refusing, not the
user, so decide from the message whether to make them again." Whether the description
is read depends on the product. Claude Code defers MCP tools and shows names only until a
member loads them, so `check_messages` carries `_meta: {"anthropic/alwaysLoad": true}`
("MCP mediation server"); the key takes effect for a session Claude Code starts with it,
and a session started earlier and resumed keeps its earlier deferral (observed on four
sessions, 2.1.330, 2026-11-22; cause unverified), so a member created before this build
reads the description only once it is a new session. Codex defers MCP tools too, and only a
Claude Worker has a gate, so only a Claude member is ever told by that header.
`brigade_status` shows, for each unread interrupt of a Worker, its word and how long ago it
was sent ("not decided yet" until the UI writes one) and nothing once the message is read:
the witness of delivery is the unread flag, never the input line. A request that stays
unread stops refusing once the main agent has been refused the cap and its calls go through
(`capped`); until then it keeps refusing. The Director sees it in `brigade_status` and can
end it by sending the Worker something it reads.

The operator is told when an interrupt sits unread while its Worker keeps working, as the
cue to stop it by hand: each tick, for each unread interrupt whose member's hosted pane was
observed not idle (an unknown reading says nothing, and an idle Worker has nothing to stop)
and which was sent at least 30 s ago, the status line says so, whatever the word. Only the
status line: no tile mark, no bell, nothing stored, and no key named. It is shown as any
reminder is (5 s, again after 25 s of ordinary line, never over another message), one
interrupt per showing, never-shown first and oldest first, with its age as of that showing
and the first line of the message after `←`:

- `relay: <who>: interrupt unread for <age><tail> ← <first line>`. `<who>` is the member
  and its brigade (`worker-7 of "name"`), so the line identifies the brigade even off
  stage. The Director is not named: only a Director sends interrupts.
  `<age>` is `45s`, `2m` or `1h 5m`, truncated, never rounded up. The first line comes
  last so that a line too long for the window loses only that. `<tail>` by word: `armed` or
  no word `, no tool call since` ("no tool since" is what the gate being there amounts to: a
  call would have been refused and the word would be `gated`); `gated` `, a tool call was
  refused`; `capped` `, went on past the refusals`; `codex` `, a Codex turn cannot be
  interrupted`; `relay-manual` `, relay is manual`; `no-pane` nothing, because that word
  says nothing about tools. No line says what to do: the notice is the cue the operator
  asked for.

When it ends is when the condition does: the Worker reads it, goes idle, or loses its pane,
and the showings stop. Once, for an interrupt that was shown at least once and then read
while its member is still on the roster, the line is `relay: <who> read the
interrupt`; nothing for one that was never shown or whose Worker was dismissed. The ids
shown are kept in memory only, dropped when the row leaves a list that was read (a list that
could not be read says nothing and ends nothing), and after a restart the age is still in
the store, so the notice resumes by itself. The one query behind the UI's decision and this
notice is `pending_interrupts`, which lists every unread request with its word and whether
the UI still has to decide it. `brigade_status` says nothing of whether the operator was
told: it reports the store's facts, and what was shown is not one.

*Measured.* The gate is measured in `docs/notes/claude-wake-spike-2026-11-23.md` (Claude
Code, 2026-11-23): an empty answer lets a call run and a deny object refuses it; a refused
call is recorded as a hook error and not as a refusal by the user; every failure of the
gate lets the call through; the hook fires for a subagent's calls with its `agent_id`;
the cap of 3. The Esc that this replaced was measured on Claude Code 2.1.330 on 2026-11-22
(a lone `0x1b` stops a turn in about 120 ms; mid-tool it reads as refused by the user; two
Escs at idle open the Rewind selector) and those figures stay true of a user's own Esc.

*Not measured.* A Codex Worker's calls are not gated: Codex has no such hook. Nothing
here was measured on macOS or Linux.

## Activity indicator

1. `sessions/<pid>.json` exists, PID alive, and `status=busy` → **busy**
   (special color, highest priority)
2. `sessions/<pid>.json` exists, PID alive, and `status=waiting` → **waiting**
   (human input is required, whatever `waitingFor` says; only the bell tells a
   dialog apart). A hosted Codex pane that reports `blocked` (OSC 7501)
   is shown as waiting too, and one that reports `working` as busy — laid over the
   row for as long as the report holds ("Codex data sources")
3. `sessions/<pid>.json` exists, PID alive, and `status=shell` (the turn ended with
   a background command still running) → **busy** in the list, `banto list`, and
   through the list the counts and marks (a tile says `idle` with a mark: "The
   emporium: hosted panes"); a waiting entry outranks it, a person being needed
4. PID alive with any other status → **alive** (`idle` itself, and unknown upstream
   statuses, which deliberately degrade here): the list's word for a session whose
   process is up and doing nothing
5. Otherwise bucket by jsonl mtime: today / this week / older
   (thresholds and colors configurable)

This is the display of the session list (the list row and its dot, `banto list`'s
tags, and through the display decision `displayed_activity` the counts and marks;
`banto_core::model::Activity`). A tile's word is a separate decision, `pane_word`,
which says busy, waiting or idle and never "alive" ("The emporium: hosted panes",
the strip and title paragraph). One more step applies to the list for the sessions
banto itself hosts: a row of such a session whose own activity says there is no live
process (step 5, dormant) is shown as live (`Alive`) while the pane lasts
(`App::set_hosted_ids`), since the process is the one banto started; the Codex check
of the logs database runs only on a list reload, which a pane at its prompt never
causes. A busy or waiting activity stands, a reload does not lose it, and ending the
pane gives the row its own word back; the rows of sessions not hosted here, and
`banto list`, are unchanged. The stricter question "is this session known to be doing
nothing?" — asked by the quit confirmation and the quiet bell (see "The emporium:
hosted panes") — reads the same file the other way round: only `idle` is idle,
`shell` is not (it is told apart as *background*, not idle for that one reason
only), and an unrecognised status is not either, so the list's drawing and the
decision still agree about `shell`; a tile says the same fact in more words (`idle`
with the mark `bg`) and the quit prompt names the command ("Is it idle? (the quit
question)"). (Why `shell` shows busy in the list: the operator
restarted banto without knowing a command was still running in a pane that said
"alive".) The relay, which asks whether a member can be nudged, still treats `shell`
as idle enough: the turn has ended and the member can take a message; it never
nudges a `waiting` session, `dialog open` included. The same classification without its last step, the
transcript's age (`live_activity`), is what the marks, the count and the bell read
for a member with no list row, and what its tile reads through the shell's sample: a
Claude Worker that has not run a turn has a live file and no transcript, so it is
read from the file as the relay read it this tick, and goes with the tick that does
not see it. A Director's row is the one place a brigade's attention shows in the
list: its dot reads Waiting whatever its own state while its brigade is marked
("Attention"); the row's activity itself, which the tile's word and the decisions
read, is untouched. The raw status stays visible in one place: the `brigade_status`
MCP tool prints the live file's own word (`busy`, `waiting`, `idle`) for a Claude
peer, and for `shell` `idle (background command running)`, since the bare word told
a Director nothing and `idle` alone would say nothing is running.

Watch `projects/` and `sessions/` with `notify` for realtime updates — plus,
when a Codex home resolves, its rollout tree and filtered name-index events
(see "Codex data sources" above).

An access is not a change: an event that only reports a file or directory being
opened, read or closed triggers no reload under any watched root. `notify`'s
inotify backend reports every open, and while those were forwarded a reload's own
reads of these trees re-armed the next one — measured on WSL on 2026-11-21, banto
reloaded the whole list about every 265ms with nothing being written, and each
reload cleared the sidebar's pending double-click. The Windows backend asks for no
access notifications, so the loop never existed there. The filter is a deny-list
of access events, not an allow-list of create, modify and remove: what other kinds
the Windows and macOS backends send is not established, and an allow-list could
drop a real change there. On Linux a write still arrives as a modify as well as a
close-after-write.

## Stack

Rust workspace (edition 2024). ratatui + ratatui-core + crossterm / nucleo /
rusqlite(bundled) / notify / vt100 (VT emulation for the emporium's embedded
panes) / portable-pty (the embedded PTY host) / unicode-width / serde,
serde_json, toml / clap / dirs / sysinfo (PID liveness) / thiserror, anyhow.
Unix builds additionally depend on `libc`.

## Phases

1. Indexer + search + TUI list (mouse support) — useful on its own — done
2. Opener (psmux / WT) + `_wrap` + double-resume prevention + focus — done;
   the opener and `_wrap` were retired 2026-11-13 (below), double-resume
   prevention stays
3. Activity dots + notify live updates — done
4. Groups / pins — done
5. In-place resume as the default action (Enter hands off banto's own
   terminal directly; `s` still splits into a psmux pane / WT tab) — done;
   retired 2026-11-13 (below)
6. The emporium (2026-07-22 decision above): embedded multiplexer, brigade
   Director/Worker cells, MCP mediation, auto-relay (see "The emporium: hosted
   panes" / "Brigade" / "MCP mediation server" / "Auto-relay" above) — done. Its
   architecture was formalized separately as `docs/DISCIPLINE.md`'s TEA /
   sans-IO discipline — a five-phase migration (Phase 0 through Phase 4;
   Phases 2 and 3 each landed as two commits), all completed 2026-07-24
   through 2026-07-25 (`docs/DISCIPLINE.md` §10) — done.
7. One UI (2026-11-13 decision above): the chōba as a mode, in-place resume,
   the external openers and `_wrap` retired; the list and the hosted panes are
   the only UI.

Delivered alongside groups: a new-session modal (`n`), session archiving
(`d`, soft-hide only — the real session file on disk is never touched), and
an always-visible summary panel below the list.

## Risks

- JSONL format changes → contained by lenient parsing + fixtures

(The Windows Terminal tab-focus and psmux-compatibility risks recorded here
until 2026-11-13 left with the external openers.)
