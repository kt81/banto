# Decision (2026-11-13): quitting asks about what could be lost; a quiet brigade rings

*Status (2026-12-06): item 10’s four-row collapsed tiles are superseded by [the bench decision](decision-2026-12-06-a-crowded-stack-becomes-a-bench.md). Bench rows show the list row’s time since last write; this differs from the PTY output time removed from tile titles in item 11.*

Three decisions about when banto speaks up, and nine steps that followed them
(4 to 12). What each one does is written in "The emporium: hosted panes"; this
entry keeps what was decided, why, and what was turned down, and names where the
behaviour lives. The item numbers are cited from elsewhere; they stay.

1. **Quitting from the list asks only when a hosted session is not known to be
   idle.** The rule it replaced asked whenever any session was hosted
   (`N session(s) running`). *Why:* quitting with every session idle is the ordinary
   case, and asking then was a second keypress that protected nothing. Unknown asks
   rather than quits, because the question fails safe. Behaviour: **Is it idle? (the
   quit question)**, and the `q`/`Esc` row of the key table.
2. **Once quitting is decided, the status line says so** (`Closing — ending N
   session(s)…`). *Why:* the shutdown sweep waits for the children for up to 5
   seconds and draws no frame meanwhile, so without the line nothing on screen says
   that banto is closing. Behaviour: **The closing line**.
3. **A brigade that has gone quiet marks its Director and rings.** *Why:* a brigade
   going quiet is the moment the operator's input is wanted, and it is rare enough
   to deserve a sound. The bell is withheld while the Director's pane is effectively
   focused, because every turn the Director ends would otherwise ring. The `F4`
   switch that overrides this is a runtime switch and not a `config.toml` key,
   because whether the sound is wanted changes with what the operator is doing and
   is changed while running; it is a function key and not a prefix chord, because
   it is flipped in one keystroke while working. Behaviour: **The quiet brigade's
   bell**; how an off-stage brigade is reached is "Decision (2026-11-14): an
   off-stage brigade speaks through its Director's row". A session in no brigade
   follows the same rule under "Decision (2026-11-27): a session outside any
   brigade that goes quiet rings and marks too".

Alongside, banto asks Codex to BEL for `async-question` and `plan-mode-prompt` as
well as `approval-requested`, so that a question the model asks and the
plan-implementation prompt ring too. Behaviour: **One event, one ring.**, the
paragraph that begins "Codex's session files carry no Waiting state".

What "idle" means per agent is written in **Is it idle? (the quit question)**: for
Claude Code the live file's `status`, for Codex the pane's own report and, without
one, the last turn marker of the rollout. The Claude `status` values and their
measurement are in "Data sources" (the first table); the Codex markers and the
measured limit of the rollout alone (a command left running reads as idle) are in
"Codex data sources", **What the markers mean, and where the signal stops**.

4. **A hosted Codex pane's own state report is read** (OSC 7501, the published
   Program Status Protocol). For a pane known to be Codex that has reported, it
   decides the quit question and the quiet bell instead of the rollout marker; the
   relay still reads the rollout marker. *Why:* the rollout cannot see work a Codex
   session left running after its turn, nor a prompt waiting for the operator, and
   the pane's own announcement can. Behaviour, the measurements and what is not yet
   observed (`blocked`, and `working` for left-over work): "Codex data sources",
   **The pane's own report (OSC 7501)** and the paragraph that begins "What the
   report is worth".
5. **An expanded tile says what its pane is doing.** Its title row shows
   `Agent · word`. *Why:* the status word was shown only on a collapsed tile.
   Behaviour: **The title row of a tile**.
6. **Every surface that shows whether a pane waits reads one decision**: a
   believed Codex report, else the pane's list row, else what the member's live file
   said this tick (item 12), else none. *Why:* the same pane has to read the same on
   every surface: a Codex pane reporting `working` must not read "alive" anywhere,
   and a pane with no list row must not show no word while the quit question counts
   it as not idle. A tile's word is a decision of its own, which takes its waiting
   from this one: "Decision (2026-11-15): a tile's word is busy, waiting or idle,
   never alive". Behaviour: the strip paragraph of "The emporium: hosted panes", the
   one that says the word is one of three.
7. **A pane's screen and PTY are never smaller than 2 rows × 2 columns.** *Why:*
   the pinned `vt100` panics on wrapped text in a one-row screen, and a one-row
   tile is reachable by shrinking the terminal or stacking Workers. The published
   0.16.13 no longer has that panic, but moving to it was backed out for its emoji
   widths, so the fork stays pinned. Behaviour and measurements: **Size floor**.
   *Update (2026-12-13):* the pin is now doy's `vt100` 0.18.1 plus banto's patch
   branch, which carries doy's fix for the VS16 wrap (doy PR #56). A sweep over 1 to
   6 rows and columns finds no panic at any size, one row included. The floor stays
   at 2 × 2 as a margin: see the **Size floor** paragraph of "The emporium: hosted
   panes".
8. **`shell` shows busy in the session list and in `banto list`.** *Why:* a session
   whose turn had ended with a command still running read "alive", and a restart
   ended that command unawares. The list stays as decided here; tiles say `idle`
   with a `bg` mark under "Decision (2026-11-15): a background command is named,
   not hidden". Behaviour: "Activity indicator", step 3.
9. **A dialog the operator opens does not ring and does not arm.** A Claude session
   that is `waiting` with `waitingFor` exactly `dialog open` is shown and counted as
   Waiting but is left out of the ring set, and for the quit question and the
   quiet watch it is unknown, so a dialog alone never arms the bell. *Why:* banto
   rang for dialogs the operator had opened, and opening and closing `/model` in an
   idle brigade rang the quiet bell five seconds later. The cost: a brigade with a
   dialog left open cannot go quiet until it is closed. Behaviour: **Is it idle?**,
   **Attention** (the ring set) and, in **The quiet brigade's bell**, *A dialog the
   operator opened*; the two `waitingFor` values measured on Claude Code 2.1.323 are
   in "Data sources" (the first table).
10. **One title row for every tile.** *Why:* a collapsed tile carried its status on
    a row of its own and an open tile on the title row, two looks and two code paths
    for no reason, and the extra row cost one row per collapsed tile when there are
    many Workers. Every staged tile, collapsed or open, has one title row (label,
    status, buttons), and a collapsed tile is four rows. Behaviour: **The title row
    of a tile**, and the paragraph that begins "A stack tile can be collapsed to a
    four-row strip".
11. **The status sheds the same way in both states.** The output age is not on the
    title row: a Codex tile's word comes from the pane's own report, so the age is
    not the only sign that the pane is alive. **Do not add the age back to the title row for
    Codex.** *Cost, accepted:* the label never sheds, so at the default collapsed
    width a long label leaves no room for any status. Behaviour and the widths:
    **The title row of a tile**.
12. **A member with no list row yet shows its live file's word.** *Why:* a Claude
    member that has not run a turn has a live file and no transcript, so no row,
    and its tile showed no status word. Behaviour: the strip paragraph named in
    item 6, and **Attention** (a row-less member that waits is marked, counted and
    rung for like any other).

*Not done:* answering the `?` query of the protocol (which is what would make
Claude Code report over it too), keeping sub-records, and tracking sub-agent
activity; they are listed in "Codex data sources", **Limits of the report**.
