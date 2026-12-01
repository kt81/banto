# Decision (2026-11-13): quitting asks about what could be lost; a quiet brigade rings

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

