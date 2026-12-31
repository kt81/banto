# The emporium: hosted panes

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
the relay `Tick` carries) and must never be committed. (A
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
those sources (docs, CI) do not count. It exists because the operator builds their daily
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
`WorkerDismissed`, `ExitedWorkerDismissed`, `Disbanded`, `CritClientEnded`, `AgyIndexRead`
(counts of the waiting panes told, rows, ids and open rows) and `AgyIndexUnreadable` (the
panes told and where the read failed: `stage=metadata|open|schema|query|row`, `class=` one fixed
word such as `no_table` or `busy`, and `code=` SQLite's extended result code, `none` when
SQLite gave none); and the Cmds `OpenEmbedded`
(with `replaced=yes` when it displaced a live handle under its key), `OpenCodexTrustPane`
(the same, with `pid`), `HangUpPty`, `KillPty` and
`RekeyPty` (with `handle=yes|no`), `CritStart`, `CritReopen`, `CritKeyIgnored` and `CritStop` (a Plan's review in crit; see the Cleanup and Log notes on `o`), and the store intents that set,
clear or remove a member's session or row, or record an interrupt's outcome
(`Store intent=RecordInterruptOutcome`, with `outcome=`, and `why=` only on the folded
outcomes). Every Cmd line carries `by=<the Event that produced it>`: for a `HangUpPty` held back
because the pane was under a second old (`HANGUP_MIN_PANE_AGE`), that is the event that
sent it, nearly always a tick, and not the request that asked for the end (an operator's
keypress, for one, is never logged).
Input (beyond the counts of an `InputBurst` line), pane output, the bytes sent to a
pane, ticks, quiescence samples and row loads are never written, nor is any Event or
Cmd not named here. A Goinkyo line,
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
An `InputBurst` line counts one run of terminal input. The run ends once input has
stopped for a second with no key held for a paste, so the pieces of a split paste
are one run, and it is written only if its pastes carried at least 256 characters in
all or 512 keys came in it that could join a paste, so a paste split down to single
keys is written too. Typing writes one only after 512 such keys without a second's
pause, and a paste on macOS or Linux, which arrives as one event banto does not join,
writes none. Its fields are counts and milliseconds: `events`,
`absorbed` (keys taken into a paste), `releases`, `out_of_scope` (keys sent on their
own), `gaps` (pauses long enough to split a paste between two keys that could join
one) and `max_gap_ms`, `pastes` and `paste_chars`, `lone_keys`, `flushing` (keys that
ended a paste before joining the next), `unbound`, `other` (mouse, resize, window
focus), `iterations` (passes of the UI's loop that took input), `span_ms` and
`max_wait_ms` (the longest an event waited to be taken). It exists because a paste of
about 20,000 characters on Windows was once seen split, part arriving as one paste and
the rest as single keys, and nothing recorded which of a pause or a key out of scope
caused it.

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
Members can be reordered within the bench or within the open stack tiles (the
Director stays first): drag a row or tile by its title label. From the press the tile's border and title are drawn
in yellow; once the pointer moves, its label follows the pointer (reversed
yellow, cut to the screen) and a yellow line shows the edge where the tile would
land, chosen by the pointer's row alone; the tile drops on release, and every
cue disappears on release and on every cancel. A drag across the bench/open-tile
boundary offers no preview or drop, and dragging does not scroll the bench. Or use
`Shift`+`Up`/`Down` after the prefix chord (on the bench, with or without it).
One order is saved: moving a member changes only the slots occupied by its own side,
leaving the other side’s members in their slots. The order of the tiles in a
brigade's stack changes only when the operator moves a tile: not by the brigade
leaving the stage and coming back, not by a restart, not by a pane exiting and
being relaunched, not by which pane happens to arrive first. It is decided in one
place, re-applied whenever the pane list is rebuilt or extended: first the
places the operator gave (a per-brigade preference by member token), then, for members the
operator never placed, the order they joined the brigade, then — for a member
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
A stack tile can be collapsed to one row in the framed bench at the bottom of the
stack; the session keeps running. Use `[_]` on its title or prefix+`m` to collapse
it, and `[+]` on its bench row to open it. Open tiles remain above the bench in their
saved order; bench rows follow the same order. Without collapsed members there is no
bench. There are no message rows on the bench; `[brigade] message_log = true` records
brigade messages in a log.

**A bench row.** The name is plain text on the left, with `[S]` and `[+]` on the
right and right-aligned `age · product · state` before the buttons, for example
`12m · Claude · waiting`. The grey age is the time since the session list row's
last write, using the same `now`, `5m`, `3h`, `2d` notation; a member with no list
row has no age. An open tile's title has no age. When room runs out, the product,
age, then state word are dropped in that order; the name stays. Fit is calculated
with at least three cells for age, or its actual width when wider, so changing digits
does not make fields flicker. A waiting row uses waiting-coloured text for its name,
state and `[S]` / `[+]` buttons. While the bench is focused, selection reverses the whole row as one
uniform band, including spaces and buttons; a waiting selection uses waiting colour.
A row being dragged has a yellow band, which takes priority.

**Dividing the stack.** Let its height be H, the number of collapsed members c and
the number of open tiles k. When H ≥ c + 2 + 12k, the bench takes c rows plus its two
border rows, and open tiles share the remainder by weight. With no open tiles the
bench frame fills the column instead. Otherwise the bench becomes
a scrolling window of H − 12k rows, with a minimum of five rows including the borders
and three members, or c + 2 rows when c is less than three. Open tiles share what is
left by weight and may be shorter than 12 rows. Their four-row minimum and equal
sharing when space runs short remain. At very small heights the bench frame can take
all rows, leaving an open tile at zero height: it is not drawn or clickable, though it
may retain focus. The 12-row
comfort height and five-row bench minimum may change after a real-terminal check.

The wheel over the bench scrolls one row per notch; while focused, if selection falls
outside the window, it moves to the nearest visible row. Its position follows the member at
the top of the window as members arrive or leave, is not saved across a restart and is
discarded when the brigade closes. It moves automatically to follow selection or to
clamp a position that no longer fits after a count or height change. Rows outside the
window are not drawn or clickable. The frame’s top and bottom edges show the
number hidden on that side, for example `▴ 5` or `▾ 14 · waiting 2`; a hidden waiting
count uses the waiting colour. The count and click use the same attention set as an
unfocused tile’s colour: it can include a BEL latch and differ briefly from a row’s
activity word. Clicking an indicator moves to the nearest hidden waiting
member on that side, or by one window when none there is waiting. When room is short,
the indicator drops the waiting count (for example `▾ 4`), then disappears if even
that cannot fit. The top border also carries `bench (N)`, where N is the number of
bench members; its tab uses the focus colour when focused. When space is short the
top border tries title plus full indicator, full indicator alone, short indicator
alone, then nothing; text is never cut. A press anywhere on an indicator edge is an
indicator press.

The word is one of three, in the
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
Waiting count and the bell still read the older decision,
`EmporiumState::displayed_activity` (a believed Codex report, else the session
list's row for the pane, else what a Claude member's live file said this tick as the
relay observed it, else none; "Decision (2026-11-15): a tile's word…" in the entry
below), and are kept apart from the word on purpose: they ask whether a pane is
*known* to be waiting, and its being unknown for a moment (a renamed pane whose row
has not arrived) is what keeps an announced wait from ringing again when the row
does, while a word has to answer for every pane. Apart from that one window, the
word and those decisions agree about a wait because both take it from
`displayed_activity`. The quit question, the quiet watch and the relay read neither
the word nor `displayed_activity`: the first two read `quiescence_of` (a Codex
pane's own report, else the shell's sample), the relay its own observation, so a
member's live-file word shown for a pane with no list row changes none of them. The
product shown is the row's, else the one the relay resolved for the member. For Codex,
whose session files record neither busy nor waiting, the word comes from the pane's own
report once it has made one (`blocked` reads waiting, `working` busy, `idle`, `done` and
`error` idle; "Codex data sources") and until then from the shell's sample.

A tile's `[S]` button (or prefix+`z`) solos it: every other stack member
appears on the bench until solo is turned off. The Director has `[S]` too; soloing it
puts the whole stack on the bench. Ordinarily ending solo restores the earlier individual
open/closed choices. Opening a bench member during solo with `m`, Enter, `[+]`, or by
bringing its pane forward from the list ends solo and leaves only the soloed member and
the newly opened member open; the other members stay collapsed and their saved choices
become collapsed. `M` opens all and clears solo. Buttons appear only when the row has
room for the label, a gap and both.

When every stack member is collapsed the stack stays on the right but narrows to its
own preferred width (44 columns by default, per brigade), capped at the ordinary stack width.
A saved width other than the old default of 36 stays as chosen; the old default was
stored as NULL and now reads as 44. The bench frame fills the stack's
height, with members at the top and any spare space inside the frame. The Director is never narrower than in the ordinary split at
the same width.
Opening a tile returns to the ordinary master share. Dragging the master/stack edge
changes the collapsed width or master share, whichever is in use. A bench member's
child keeps its previous size until opened. The row resize handle lies between open
neighbours and saves their resulting heights as weights; a collapsed member's weight is
scaled by the same factor, so it opens at the share it had. **Putting the sizes back**
(prefix + `=`, from the list, bench or a pane, on a staged brigade). Forgets every row weight
the layout holds for the brigade — staged members' and off-stage ones' alike, so a member
reopened later brings no old height back — and returns the master share and the collapsed
stack width to their defaults. It leaves the arrangement alone: stack order, collapsed
flags, solo, display names and join order are not sizes, and the sidebar width is a
window-level preference of a different layer, not part of any brigade. Like the other
layout operations it ends a drag or move in progress; the panes are resized once, only
where a tile's size really changes, and one layout save is written when something changed.
A brigade already at its defaults changes and saves nothing and says so (`sizes already at
their defaults`); with no brigade staged, or a single session, it is refused (`prefix: no
brigade layout to reset`). The case that prompted it: a Worker added later takes the mean
of the others' heights, so weights set when a brigade had two Workers leave one tile much
smaller than the rest once it has four. **What is kept across a restart.** Everything
arranged above, and the quiet bell's switch, is stored in banto's own sqlite store and
comes back the next time banto runs: the sidebar width (table `ui_prefs`, key
`sidebar_width`) and, in the same table, the quiet bell's switch (key `bell_when_focused`,
`1` or `0`; any other stored value reads as no preference, which is off — see "The quiet
brigade's bell") and the agent the Worker picker was last confirmed with (key
`last_worker_agent`, `claude` or `codex`; any other stored value, a product a newer build
wrote included, reads as none stored, and the picker then opens on the Director's own
product; no schema change: it is one more row of `ui_prefs`); per brigade, the master
share, the collapsed stack width and the soloed member (columns on `brigades`); per
member, its place in the stack order, its row weight and its collapsed flag (columns on
`brigade_members`). NULL means "no preference, use the default". The per-member values
live on the member's own row on purpose: a dismissed member's row is deleted, so its
arrangement goes with it, which bounds what is kept and keeps a later member under the
same token (only the Goinkyo's is reused, by its next consultation) from inheriting it;
disbanding the brigade deletes the rest. A brigade's arrangement is read together with its
roster when it is staged, so the first PTY sizes are already the stored ones; it is
written (the whole snapshot, one transaction) at the moment it actually changes — a
committed resize or move, a collapse, a solo, restore-all, a size reset — and never for a
gesture that changed nothing, and never from a draw or a tick. What the run already holds
wins over a read of the store. Stored values are preferences like any other: out-of-range
ones read as "no preference", and what is used is clamped to the terminal at use, never
rewritten. A write that fails is silent, as a failed pin is. A Worker added later gets the
mean of the others' height.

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

- **Which product starts.** The dialog's agent key cycles through the products the
  `agents` setting enables and whose sessions this machine can list: Claude Code,
  Codex, then agy, in that order, so `agents = "codex"` offers Codex alone and agy
  appears on Windows, macOS and Linux. A product the operator turned off, or one whose sessions
  could never be listed afterwards (a tile the operator could not find again), is not
  offered. The dialog starts on the product the top-level `default_agent` key names
  (`claude`, the default, `codex` or `agy`; any other value is refused when the file
  is read), and on the first of them when the key names one that is not offered,
  which is no error, so that a config file can move between machines. The key changes
  only where the dialog starts, not the order it cycles in. This narrows Claude Code and Codex
  too; before it they were always offered. When nothing is left (`agents = "agy"`
  where agy cannot be listed) Claude Code and Codex are offered ("The `agents` setting").
- **agy.** A new agy session starts as the bare `agy` in the directory chosen, with the
  same environment as a resumed one, and does not start when that directory is gone. agy
  chooses its own conversation id and does not report it. A `/rename` can create a
  conversation before the first prompt, and the pane stays a "new session" tile until
  banto finds the conversation ("The `agents` setting", "agy"). banto does not follow
  the pane after that: agy can move to another conversation inside it.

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
| `/` | Search (fuzzy, title + cwd) in a box in the list's title (**The search box.** below) |
| `p` / `d` / `g` | Pin / archive (soft-hide) / join group |
| `Tab` | Toggle grouped view (Pinned / groups / Ungrouped) |
| `a` | Cycle what the list reveals: ordinary sessions → also hidden ones (agent-run) → also archived ones |
| `D` | Restore (un-archive) the selected session, while archived ones are revealed |
| `B` | Appoint Director + auto-spawn Workers (on a Director: disband) |
| `b` | Spawn one more Worker into the staged cell |
| `x` | End what the selected row hosts (with the list focused and no dialog or search box taking the key; in the box `x` is typed). On a Director's row: close its brigade (confirm; "Closing a brigade"), whether it is on stage or not and whether its own pane still exists; a status line says so when nothing of it is running. On a single session's row with an open pane: end its process (confirm). On a row with nothing hosted: a status line, nothing else. It never dismisses: a Worker's or Goinkyo's row (members are not listed, at any reveal level, so one shows at most for the moment between its session appearing and the next reload) answers with a status line pointing to prefix-`x` on its tile |
| `F2` | Move focus between the list and the panes; from the bench, return to the list |
| `F3` | Cycle Director → open tiles → bench → Director; from the list, keep list focus and cycle open panes only |
| `F4` | Switch the quiet bell between silent-while-the-pane-that-went-quiet-is-focused, a Director's or a lone session's (the default), and ringing there too (bell only, no mark); says which in the status line, and a standing `BELL ALWAYS` badge shows left of the counts while it is on. One keystroke from the list, bench or a pane, taken by banto like `F2`/`F3` and never forwarded to the agent; with a modal open the key goes to that, and with the prefix armed it is an unbound prefix key (no toggle), as for `F2`/`F3` |
| `F5` | Open the reading screen (**The reading screen.** below): a read-only modal with a brigade's open decision and its Progress. From a pane or the bench it reads the staged brigade; from the list, the selected row's brigade (a Director's, or a hosted member's), otherwise the staged one; with none, a status line says so and nothing opens. It stages and resumes nobody. Taken by banto like `F2`/`F3`/`F4` and never forwarded to the agent; with a modal open the key goes to that |
| `Ctrl+Z`, with a pane focused | On macOS and Linux, not sent to the pane, whichever product it runs; the status line says so (**The suspend key**, below). On Windows it is forwarded like any other key |
| `q`/`Esc` (list focused) | Quit — at once when every hosted session is known to be idle (or none is hosted); otherwise the first press only shows the sessions it counts, each with its reason, for example `Esc again to quit — 2 not idle: a (unknown), b (busy)`, background commands as `(bg)` or `2 in background: x, y` (the forms and the naming are in "Is it idle? (the quit question)") and a second `q`/`Esc` within 3 seconds quits, since quitting ends every hosted process. N counts hosted sessions (staged or off-stage, collapsed tiles included) that are not known idle; "Is it idle? (the quit question)" below says what that is. Any other key, a mouse press, the focus leaving the list, every session becoming known idle or the window running out drops the prompt silently. Esc stays one of the two keys because an IME swallows `q`. Once quitting is decided the status line reads `Closing — ending N session(s)…` until the process exits. |
| prefix chord (`Ctrl+B` default, `[keys] prefix` in config.toml; matched as below), from list, bench or pane, then: | |
| … `o`/`Tab` | cycle focus through list → Director → open tiles → bench |
| … arrows | move between places; the bench is one place, with the Director to its left and the last open tile above; Director right goes to the first open tile, or the bench if none |
| … `Shift`+`Up`/`Down` | move the focused stack tile or selected bench member one slot within its own side |
| … `m` | collapse the focused stack tile; on the bench, open the selection and keep bench focus |
| … `z` | solo the focused tile or selected bench member, or turn its solo off |
| … `M` | open every collapsed tile and turn the solo off |
| … `=` | put the staged brigade's tile sizes back to the defaults (see the layout paragraph) |
| … `1`-`9` | focus open pane N, counting the Director first and then open tiles from top to bottom; bench members have no number, and an out-of-range number says `prefix: no such pane` |
| … `s` | back to the sidebar |
| … `Esc` | cancel the prefix: nothing else happens — focus stays, nothing reaches the child |
| … `x` | dismiss the focused Worker or Goinkyo (or the selected member on the bench) from its brigade (one confirmation: it leaves for good — membership, read cursor and the mail addressed to it — and its session is archived, not deleted, as a Goinkyo's is, see "Ending a consultation"); on a Director's tile, close the whole brigade (confirm; "Closing a brigade"); on the Planner's tile, close the brigade's open Plan (confirm; **The Planner.**, *Ending*, in "Brigade"); on a single session, end its process (confirm) |
| … `b`/`Ctrl+B` | send a literal prefix chord through to the child; on the bench, send nothing |

**The search box.** `/`, with the list focused, opens an empty box: the list's title
shows `/ query` with its cursor. The search belongs to the list and has no state but
this box.

| Key in the box | Action |
|---|---|
| Characters, Backspace, Delete, Left/Right, Home/End | Edit the query; the best hit is selected after each edit, and after one that leaves the query blank (empty or only spaces), the row it was on before `/`. Ctrl or Alt alone with a character types nothing (Ctrl+Alt does, for AltGr); a bare-character prefix is typed |
| Up/Down, PgUp/PgDn | Move among the hits |
| Enter | Open the selected hit at once and end the search: the full list is back with that row selected, whatever becomes of the open. With no hit, nothing |
| Esc | End the search with the selection on the hit, so `p`/`d`/`g`/`x` act on it; with no hit, the selection returns to the row it was on before `/`. Does not quit |
| `F2`-`F5`, the prefix chord | As from the list |

A click on a hit selects it, and a double-click is Enter. The search also ends, as
with Esc, when the list loses the keys: focus moving to a pane or the bench by any
way (`F2`, a click, a prefix command, a pane that opens and takes the focus), or a
dialog or the reading screen opening. The terminal window losing focus does not end
it. Why, and what was set aside: "Decision (2026-12-29): the search ends when the
list loses the keys".

**The suspend key.** Where a pane's process can be suspended and nothing can resume it,
banto withholds the suspend byte (`0x1a`): `Ctrl+Z`, `Ctrl+Shift+Z`, `Ctrl+Alt+Z`, and
the prefix sent through when the prefix is `Ctrl+Z`. A withheld key is no work given to
the session. A paste is not touched.

*Why:* banto runs the agent directly, as a session leader, with no shell above it to do
job control. An agent that suspends itself therefore lets go of its screen and waits for
a `SIGCONT` nobody sends; the pane can still be closed, but never typed into again.
Measured 2026-12-24 with Claude Code on WSL2 (2.1.357) and macOS (2.1.355): it prints that
it is suspended and stays alive, and what is typed afterwards is only echoed. agy (1.6.3
and 1.6.2, at its login screen) lets go of its screen the same way; Codex (0.180.0 and
0.179.0) redraws and carries on. On Windows Claude (2.1.357) ignores the byte and Codex
(0.179.0) undoes typing with it, so it is forwarded there; agy on Windows was not measured.

**Bench keys.** A click on a row selects that member and focuses the bench; a click
on the title or empty frame space focuses it. On entering the bench, including by
Prefix+`o` or F3, the window stays put and selection moves to its nearest edge if
outside it. Boundary drags, indicators and buttons take precedence. The
bench has one selection per brigade, kept by member token for the run. On first entry
it selects the first row. Selection movement follows the window on entry and the
window follows subsequent selection movement. While focused, the
frame is cyan and the selected row is reversed as a single band. No key
reaches an agent, including Prefix+Prefix, Prefix+`b`, Tab and Ctrl+C.

| Key on the bench | Action |
|---|---|
| `j` / `k`, Up / Down, PageUp / PageDown, Home / End | Move the selection. |
| `m` | Open the selected member and keep bench focus if any members remain; otherwise focus the pane. |
| Enter | Open the selected member and focus its pane. |
| `z` | Solo the selected member. |
| `x` | Close or dismiss the selection, with confirmation. |
| Shift+Up / Shift+Down | Move the selection one place within the bench. |

The letter keys and Shift+Up / Shift+Down have the same action with Prefix. A move
at the edge is refused with `already at the top of the bench` or `already at the
bottom of the bench`. Prefix+arrows leave the bench only to the left or up; other
directions stop. `q` and Esc do nothing on the bench. A wheel over an open tile is handled as with list focus.
If the bench disappears while focused, focus moves to the focused pane, or to the list
if there is none. If the selected member leaves the bench, selection moves to the
member below, or the one above if there is none below. F3 cycles through the Director,
open tiles and bench, except from the list where it cycles open panes without leaving
the list. `M` and `=` work only after Prefix, including on the bench.

On Windows, a burst of two or more character, Enter or Tab key events within 25 ms
is discarded as a paste on the bench. Unmodified `j` and `k` bypass the guard for
key repeat, so can act during a paste; a single-character paste or a burst with gaps
of 25 ms or more cannot be distinguished from typing either.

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
twice sends the chord's own key to the child except on the bench, where it sends
nothing, so what arms and what is sent
come from one table (`key_encode::ctrl_byte`). The hint line names a Control
chord as `Ctrl+B`, `Ctrl+Space`.

While the prefix is armed, the status bar shows the full binding table.
Otherwise its idle hints follow the focus, because that is where keys go: with
the session list focused, the list keys (`Tab grouped/flat`, `F2 pane`, `F3 next
pane`, `F4 bell`, `F5 read`, …, plus `D restore` while an archived row is on screen); with a pane
focused, only what banto itself takes there — the configured prefix chord as the
operator would name it (`Ctrl+B`, or a bare character), `F2 list`, `F3 next
pane` when the staged brigade has more than one tile that is not collapsed, `F4 bell`
always and `F5 read` when a brigade is staged; with the bench focused, its selection
and action keys; while searching, the search keys (`type to search · ↑/↓ select ·
Enter open · Esc end search`). A transient status replaces the hints. The text is
built by one pure function (`banto_tui::hints`). While the quiet bell's switch
is on, the badge `BELL ALWAYS` stands in the right-hand segment of the bar, left
of the match counts, whichever focus and whichever left-hand text (hints, a
status, the quit prompt, the closing line) the bar has; a switch that is off
shows nothing. On a terminal too narrow for everything, the left-hand text gives
way first, then the counts, then the badge's tail.
Multiline paste and file drag&drop into panes are synthesized into bracketed
pastes host-side, since the Windows console never reports pastes as pastes.
There each character arrives as a key press and a key release, and the UI takes the
keys already waiting in one pass of its loop rather than one key and a full redraw
at a time: for at most 8 ms, and only up to an event that must reach the panes or
the list first (a key not taken into the paste, a mouse event, a resize, a window
focus change, or the end of a paste) (`banto::embedded::emporium`). Measured on
Windows (2026-12-20, release build, a stand-in model): a paste of about 20,000
characters reached the pane in 3 s, against 22-23 s when every key took a pass.
With every core of the machine busy, the same paste came apart into dozens of
pastes and single keys, with this pass as without it.

**The title row of a tile.** Every open tile has a title row: label,
`Agent · word`, then `[S]` and `[_]`. A bench row also has the list-row age and
is described above. On an open tile the status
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
hit-testing is the same. When an open tile has little room, its status gives way: the agent label first (`idle`, `idle · bg`), then the whole status. The word
is never cut or shortened, and the label never sheds. A session whose turn has ended
with a background command still running has the mark `bg` after the word (`Claude ·
idle · bg`), in grey, not busy's or waiting's colour. It sheds with the word and is
never drawn alone: the word and its mark are kept or dropped together, so `bg` never
appears or disappears without the word, and a pane whose activity is not known draws
none. A pane whose activity is not known shows its agent alone (`Claude`), then
nothing; a pane with neither shows nothing. At a width of 36 columns a plain label such as `worker-1` still leaves room for `Claude · idle`, a
15-cell label such as `実装 (worker-1)` for the word alone, and a label of 19 cells
or more, such as `レビュー (worker-11)` (20), for no status at all. The widths at
which the steps fall are in the tests, not here. There is no output age on the row:
it left on 2026-11-22 (item 11 of "Decision (2026-11-13): quitting asks about what
could be lost; a quiet brigade rings"). Every tile's label is a
tab: reversed cyan when the tile is focused, reversed yellow while it is being
moved, otherwise black on grey. Bench row colours follow the rule above.
The status never has a background. A Director's open decision request puts the fixed tag `▸ decision`, in
the waiting colour, after everything: `label ── Claude · busy · ▸ decision
─[buttons]`. The status sheds with the tag kept, as `Agent · word · ▸ decision`, then
`word · ▸ decision` (`word · bg · ▸ decision` for a background pane), then the tag
alone; the tag is never cut and has no ellipsis, and when it does not fit the status
is drawn as if there were no request. Only a Director's tile ever shows it, and it
stays while that pane is focused, and goes only when the operator sends Enter into
that Director's pane: the key that submits what was typed, which reaches the child as a
carriage return. Another key, a paste, a mouse event, a focus change, Shift+Enter,
Alt+Enter, Ctrl+J, an Enter into another pane and a relay wake do not clear it.
Clearing removes the tag and clears the stored request only if it is still that
request, so a newer one is never wiped. Disbanding the brigade drops it. A Director
cannot be collapsed into the bench. On the Director's list row (whenever its brigade has an
open request, staged or not) the tag is on line two in place of the cwd, only when it
fits beside the agent label and a two-cell gap, and otherwise the row is as it was.
The status is on the open tile's title; the bench row also shows the list-row age. *Why the age is not on it:* the age was kept only as Codex's one liveness signal; that lapsed when a Codex tile got its word from the pane's own report. *Why
the status is on the right:* so the words line up down a stack of tiles instead of
starting wherever each label happens to end. *Why the label is a tab in every state:*
with three or more open tiles stacked on the Worker side their title rows were hard to
pick out (2026-11-22). Measured on their terminal theme
(Tokyo Night Moon, sampled from `docs/assets/emporium-brigade.png`), an unfocused
frame is 1.80:1 against the background, where the rules Claude draws inside its own
pane are 3.87:1, and a label that was plain default-foreground text read as one more
line of the upper tile's footer. A filled grey tab marks the row as a header. Grey,
not a reversed default-colour tab, so that the focused tile's reversed cyan stays the
brightest block on screen (the focused title became a tab on 2026-08-09 because
border colour alone did not show focus). The border and button colours were left as
they are.

**The Director's stage line.** The bottom border row of the Director's tile shows the
stage of the brigade's Progress, with its age, when one is written:
`└─ ▸ 5m Phase 2 の実機確認待ち ───┘`. The tile is the one whose member token is the
Director's, wherever it stands in the stack; a Worker's tile never carries it, and the
Director's list row carries no stage: it shows the tag or the cwd. It is a chip: one
space of padding each side, the whole chip on the named `DarkGray` background, the
marker and the age in `Gray` on it and the stage in the terminal's own text colour; the
rest of the row is the border, with one cell of border between the left corner and the
chip. The age is the time since the stage was written, on the clock of the list's age
column. The stage is cut by display width with `…`, by grapheme, so a wide character or a
flag is kept or cut whole; the chip, padding included, is at most the tile's width less
eleven (the two corners, the cell after the left one and eight cells of border at the
right end), so the row still reads as a border. Nothing is drawn when the brigade has no
Progress or the tile is under three rows high. *Why the tile and not the list row:* the
sidebar is 36 columns until moved and a stage may be 80 characters. *Why a chip, and the cell:* seen in a live run on
2026-11-26, a bare line right under a busy Claude statusline read as part of that
statusline, and with the background but flush against the corner the chip's `▸` fell in
the column of the `⏵⏵` that opens the statusline's own line above; one cell of border
moves it off that column and two were more than needed. A long stage turns the chip into
a band across the row (in that run, about 40 Japanese characters did), so the `update_progress`
description asks for a few words naming the phase and the detail in the tasks.

**The reading screen.** (Nicknamed the "ezu", 絵図, "the plan drawing".) `F5` opens a read-only modal over the list, up to 100 columns
wide with a two-column margin. It shows one brigade's open decision and its Progress,
and after them the Plan section (**The Plan section.**, below).
*Which brigade:* from a pane, the staged one; from the list, the brigade of the selected
row when it belongs to one (a Director's row, or a hosted member's), otherwise the staged
one; with none, the status line says `no brigade to read: select a Director or stage a
brigade first` and nothing opens. A brigade that is not staged can be read, and opening
the screen stages and resumes nobody. *Content, top to bottom:* Decision (how long ago
it was requested and its question; or that the question is in the Director's own pane,
when the request carried none; or that no decision is open) and Progress (when it
was last written, the stage, and each task as its state word, id and note; or that none
has been written yet; while a Plan version is in force the tasks marked `outside_plan`
are drawn apart, under their own heading). Ages are told as of the moment of drawing, so
they advance while the screen stays open. The text wraps by display width (a Japanese
line breaks at half as many characters), and a hanging indent keeps a long note under
its text and not under its state word. Each task state has its own colour: grey `todo`,
yellow `doing`, red `blocked`, green `done`, dark grey `dropped`; the waiting magenta
is not one of them, because it means "wants the operator" everywhere else.
*Keys:* `Up`/`k`, `Down`/`j`, `PgUp`, `PgDn`, `Home` and `End` scroll, never past the
text; `Esc` closes; with a decision open, `Enter` closes the screen and goes to the
Director's pane the way `Enter` on the Director's row does (a brigade nothing hosts is
staged and its Director resumed), and says `the Director's session is not in the list
yet` in the status line when that row is not in the list; `A` approves a drafted Plan
(**The Plan section.**). Any other key does nothing and reaches no
pane. A refresh keeps the scroll position, and the position is pulled back when the text
has become shorter. *Feeding:* the screen is read from the store when it opens and again
whenever the open request, the Progress or the Plan of that brigade changed, as the
tick's facts show it (the request's number, Progress's write count, and the Plan's
newest version and state); while it is closed
nothing is read. A reading that arrives for another brigade, or for a decision the
operator has already answered, is dropped. A store read that fails is shown on the screen
with its reason (`Could not read this brigade: …`); on the tick it leaves that brigade's
Progress out for that tick, and does not hide the brigade itself.

**The Plan section.** The last section of the reading screen, headed "Plan". With no open
Plan it says "No Plan is open." Otherwise it shows a line "Plan N · drafting, nothing
approved yet", "· approved" or "· closed", the title, and then the versions. The version in
force comes under "In force, version V" with how it got there and how long ago:
"approved" for the key, "approved … in crit", "approved … by the Director, reporting your
words: «…»" (the words as the Director gave them, which banto did not check), or "released
by the Planner". The route is told from the operator's side of the screen, so it is
second person here ("your words"), while `read_plan` and the export, which other members
read, say "the operator's words"; the key needs no saying. When a Planner-released version
is in force, a list follows ("Released by the Planner since you approved version V:") with
each version the Planner released after the last one the operator approved, by any route,
oldest first, as "vN — summary". The summary is
drawn plain, not dim, and wrapped whole under its own text: a release takes effect without
a key, and the summary opens with the operator's words and where they were said, so the
list is how the operator sees later what took effect. The last line of the list is the
version in force, so its summary is not drawn a second time below the list (with a draft
waiting, only "Body not shown ..." follows it). A draft newer than it comes under "Draft, version D —
awaits your approval", with when it was written, its summary and its body.
While such a draft exists the version in force is a short block above it: its header, its
whole summary (wrapped, never cut: a summary is up to 200 characters) and one dim line,
"Body not shown while a draft awaits approval." The draft follows in full, and it is what `A`
approves. *Why the block goes first:* the draft is hundreds of lines, a block after it
would be seen only by scrolling to the end, and above it the two summaries share the first
screen. With no draft the version in force is shown in full.

When a version is in force and a draft is waiting, a line diff of the two stored bodies
stands between the draft's summary and its body, under "Changes from version V in force:":
a removed line (the version in force's) is drawn "- " in red, an added one (the draft's)
"+ " in green, two unchanged lines are kept on each side of a change, and a longer
unchanged stretch is one dim line, "… N lines unchanged". The whole draft follows under
"Version D in full:", since `A` approves the draft as it stands and not its changes. A
draft whose lines are the same as the version in force's says "Body is the same as version V
in force." and shows the body as before. The diff compares lines as stored, so a line that
differs only by a space at its end is drawn as a removed and an added line that look alike.
It is the core's own (`reading/diff.rs`, no crate: the lock file has none), Myers' algorithm,
made once when the screen takes the store's answer and kept with it, not on every frame.
Its cost follows the number of lines that differ and not the distance between the first
and the last change; when more than 1,500 lines differ it says "More than 1500 lines
differ from version V in force: the changes are not listed." and the draft is shown
whole. With no version in force (the first draft) and with no draft there is no diff.
The Plan's tasks and the ones marked `outside_plan` are drawn in Progress, above (**The
reading screen.**).
- *Approving.* `A`, with Shift (`a` does nothing), approves exactly the draft on the screen.
  The key carries the version the body was read with, so a draft the Planner wrote after
  that read is refused, the screen re-reads and the status line says "Not approved: the
  Planner has written version N since this was read. Read the new draft, then press A". A
  newest version that is not a draft says "Nothing to approve: the newest version is not a
  draft", a screen with no draft says "Nothing to approve: no draft is on this screen", and
  a Plan that closed meanwhile says "That Plan is no longer open". The hint " A approve the
  draft " is in the screen's bottom border only while something can be approved, because a
  hint for a key that answers "nothing to approve" teaches the operator to press it for
  nothing. A successful approval puts "Plan N version V approved — exported to <path>" (or "…;
  its export failed: …") in the status line, and the Director is told ("The Plan." in "Brigade").
- *Reading and approving in crit* (`[brigade] plan_reviewer = "crit"`; absent means none, any
  other value is refused when the file is read). `o` opens the version the body on the screen
  shows (the draft, else the version in force) in crit, and the hint " o review in crit " is
  in the bottom border only when the setting is on and such a version is on the screen. The
  version is written to `<data dir>/plans/<brigade>-<number>/v<version>.md`, a directory per
  Plan under banto's own data directory, never in a repository, and `crit plan --name
  banto-<tag>-<brigade>-<number> <file>` runs there as a blocking client behind
  `banto_io::crit::Crit`, with the operator's own `~/.crit`. `<tag>` is eight hex digits of a
  hash of that directory's resolved path (`banto_core::crit::scope_tag`). crit keeps a plan's
  review under its slug alone, in the one `~/.crit`, and carries the unresolved comments of an
  earlier round into the next; brigade and Plan numbers start at 1 in every database, so
  without the tag a throwaway data directory or a second banto would meet another one's review
  and its comments would reach this Planner as the operator's. The tag cannot tell a data
  directory that was deleted and made again at the same path from the one it replaced. The
  client runs off the loop (`embedded::crit_worker`), one per brigade at most. `o` while that
  client is waiting on the very version the screen shows (same Plan, same version; the
  core's `CritReviews::is_waiting_on`) starts nothing: it only opens the browser on the review
  that is already there (`Cmd::OpenCritBrowser`), because `crit plan` saves the text as a new
  version of its own every time it is run and, once a review has been finished, as a new round
  as well (both measured with crit 0.25.1). The address is `http://localhost:<port>`, the port
  from `daemon.port` of `crit status --json` run in the Plan's directory
  (`banto_core::crit::daemon_url`, `banto_io::crit::Crit::daemon_url`), and
  `banto_io::browser::BrowserOpener` hands it to the system's opener (`rundll32
  url.dll,FileProtocolHandler` on Windows, `open` on macOS, `xdg-open` elsewhere; under WSL
  the Windows opener first, as `rundll32.exe`, and `xdg-open` when that cannot be run; only an
  `http(s)` address with no whitespace is handed over, and the opener is started, not waited
  on, so one that starts and then fails is not seen). A crit that names no running daemon, or
  an opener that cannot be run, is shown in the status line and changes nothing else. `o` on
  another version, or when the client has ended (a rejection being read, an exit without a
  verdict), starts a client as the first press does: a new one replaces the old, whose exit is
  dropped by its generation, and crit adds the text as a new version. That version is shown
  whole by default, not as a difference: measured with crit 0.25.1, for the same text again
  `/api/file/diff` has no hunks and the content is the whole text (the browser itself was not
  driven; that the web UI opens a plan in its Document view, with the diff behind a "Toggle
  Diff" button, is read from crit's source). While a client waits the screen says crit is open
  on version N and, when the screen shows that very version, that `o` shows that review in the
  browser again and adds no version; when the screen shows another one (a newer draft was
  written meanwhile), it says that `o` closes the waiting review and opens the version on the
  screen in crit, which adds it as a version of its own. While the daemon is listened to
  instead of a client waiting, and the screen shows a newer version, it says "crit shows
  version N; o shows version M in the same tab, as the next round".
  The browser is opened on `localhost`, the name crit opens its own tab on, because the
  operator's unsent comments are kept by the browser per origin and `127.0.0.1` would show a tab
  without them (measured with crit 0.25.1: `crit status --json` has no address of its own, only
  `daemon.pid`, `port` and `running`, and the page answers on `localhost`; the effect on a
  browser's storage is read from crit's source, not seen). A `host` or `public_url` the operator
  set for crit, and its `open_cmd`, are not followed. `o` pressed again before crit's daemon has
  registered itself says in the status line that the daemon is not running and may still be
  starting; the first press's own tab opens as usual.
  *What the exit means* is decided from the exit code and stderr alone (`banto_core::crit::
  read_client_end`); stdout holds the operator's comment text and is never read or forwarded.
  Exit 0 with exactly one line `approved: true` approves the version the client was opened on
  (`Approval::Crit`), exactly as `A` does it, so a version that was replaced meanwhile or is
  not a draft is answered as `A`'s is ("Not approved: …", "Nothing to approve: …"). The
  operator is in the browser when that answer comes, so a refusal is kept on the reading
  screen as a note ("crit: approved version V in crit, but banto did not approve it: …") as
  well as in the status line. Exit 0 with `approved: false` is believed only once the daemon
  has answered (*the listener*, below); then it runs `crit comments --plan <slug>
  --json` in the same directory and writes the comments to `comments-v<version>.json` there,
  then a message from banto goes to the Planner with the file's path: the comments are the
  operator's own words, `carried_forward: true` marks one left unresolved from an earlier
  round, and the Planner can neither reply to a comment nor resolve it (resolving is the
  operator's, in crit). The message is appended to the opt-in message log, as the notices to
  the Director are. An empty list after `approved: false` is a mismatch: nothing is sent and
  the screen says so. Anything else (another exit code, no verdict line, two of them, a
  crit that could not be run) neither approves nor sends, and the screen shows why until the
  next `o`. A client stopped from outside is not "anything else": measured with crit 0.25.1
  on Windows, three times, it exits 0 with `approved: false` on stderr and `crit daemon shut
  down before review was finished.` on stdout, the same verdict line as an operator's
  rejection, which is why the listener does not take it for one until the daemon answers.
  *The listener.* A daemon banto started lives only while banto hears its Finish. A `crit
  plan` client is the ear for the first Finish of a review, the only one that opens a round
  in the page; after a rejection the client has exited and the daemon stays, and the ear
  becomes a listener: `GET /api/wait-for-event` on the daemon, which answers the next Finish
  of whoever asks and starts no round (measured: it answers only `finish` events, two
  waiters both get the same one, and a wait request stays silent for as long as the
  operator takes). What proves what: only `crit status --json` saying `running: false`
  proves a daemon gone; only an answer from the daemon (a 200 on `/api/health`, a `finish`
  on the wait) proves it alive; `status` saying `running`, and a refused, timed-out, reset
  or ended connection, prove nothing. Measured three times with crit 0.25.1 on Windows,
  `crit stop` from outside: it returns 0.16 to 0.20 s after it started, the waiting client
  ends at the same moment, `crit status` says `running` for the first 0.08 s and `running:
  false` by 0.24 s, and a new connection to the stopping daemon is not refused for about
  two seconds: it is accepted and answered with nothing (5 of 6 attempts) or reset (1 of
  6). The order after `approved: false`, before any comment is read: `crit status --json` in
  the Plan's directory is asked again and again for one second (the port is read from it
  at every connect and never remembered) and a single `running: false` ends it as *gone*;
  then `GET /api/health` on a connection of its own; then the wait request, held on another
  and never given a deadline (its read timeout only gives the cancel flag a look, so a
  request answered after minutes is the first one, and a listener that gave up and asked
  again would leave moments in which crit drops a Finish nobody waits for). Then:
  - *Listening*: `/api/health` answered 200 with `api_version` 1 and the wait is held. The
    comments are read and sent as above, and only now; the review stays open. The next
    Finish is handled as the client's would have been, and the request for the one after
    it is made before it is reported (an approval is asked of the store for the version
    banto last gave the daemon, never for "the newest draft", so a page that still shows
    an older version is answered "newer draft", and the note says that `o` shows the draft
    in the same tab).
  - *Cannot listen*: the daemon answered and it is not one this build reads (an
    `api_version` that is not 1, no such endpoint, a 200 on the wait that is no `finish`
    with a JSON boolean `approved`). It lives, so the rejection was real: the comments are
    sent, then crit is stopped (`reason=cannot_listen`), the note says each round now
    opens in a new tab, and the next `o` opens one.
  - *Gone*: `status` named no running daemon. It was an outside stop: nothing is read or
    sent, the record is dropped and the note says "crit was stopped before a verdict; o
    opens the draft again".
  - *Silent*: `status` says it runs and, tried five times, it answers nothing (or `status`
    cannot be read). Neither proof holds, so no rejection is believed: nothing is read or
    sent, `crit stop` is run in the Plan's directory, and the note says crit did not
    answer and that the comments stay in crit for the next `o` (they do: measured, they
    survive a stop).
  A request that ends with no verdict (a reset, a 504, the end of the stream) is read the
  same way: `status` for one second, `health`, the wait again. After a Finish there is
  nothing to settle and the request is made at once. The event holds the operator's
  comment text and is read for `type` and `approved` only; nothing of it is kept or
  logged.
  `o` on the version crit shows only opens the browser; on a newer draft it starts a client
  in the same daemon, which adds the draft as the next round in the same tab and cancels the
  listener without stopping anything.
  *Following a newer draft.* Once a review is past its first Finish, nobody has to press `o`
  for the next draft: the tab the operator has open is moved on by banto, because that is
  what crit does for its own reviews when a new version arrives. The rule is on what banto
  knows the page is doing. Only when the ear is the listener (the page is waiting for the
  agent, not for a Finish), the comments of the last rejection have been read and sent, and
  no approval is being asked of the store, does a tick whose glance shows a draft newer than
  the version banto last gave crit ask the store for that draft, body and version in one
  read (`ReadCritDraft`), and when the answer returns the conditions are judged again (a
  review that has ended, been rejected or approved since, a read that failed, a draft no
  newer than the shown one, another Plan: the answer is dropped, and a failed read is said
  on the status line and not asked again for the same draft). Then `crit plan --name <slug>
  --no-open <file>` is started in the same daemon, with no `stop` before it and no delay to
  batch drafts: the shell cancels the listener and starts the client, in that order, as `o`
  does. `--no-open` is what keeps it from opening a second tab in the operator's browser;
  without it each followed round would be a new window. banto never opens a tab on its own:
  with no review open, one that cannot be listened to, or a Plan with no review recorded,
  nothing is started. A round that still waits for its first Finish is not moved, and the
  page stays as the operator reads it: the reading screen says "crit is version N, the draft
  is version M" and what a Finish does there, and `panes.log` counts it once per draft
  (`CritSuperseded`). Rejecting that round reads the comments and sends them to the Planner
  with a note that they were written on version N while the newest draft is version M, and
  then the same tab is moved on to M as above; approving it is refused as before, since a
  Finish is for the version the page showed. The order of rejection is always: read the
  comments, send them, then start the next round, never the reverse, because a round started
  first drops comments the operator saved within the last moment (below).
  *The approval guard.* A round started in a daemon that already lives is shown to the page
  by crit's own signal, which takes 0.11 to 0.19 s to reach it. An approval heard within
  2 seconds of such a round starting (`APPROVAL_GUARD`) is not taken to be that round's,
  since the operator cannot have read the new text in that time and a Finish given on the
  page that was being replaced is the likelier source: the review is ended, nothing is
  approved, and the note says `o` opens the draft again in a new tab. The number is a margin
  over measurement, not a measured limit: in 28 runs with a Finish given 0 to 0.6 s after
  `crit plan --no-open` started, none approved the new round, the file-changed signal came
  0.11 to 0.19 s after the start and the new body was in the page by 0.18 s, so 2 seconds
  is over ten times what the signal needs. The cost is a new tab after the refusal, met only
  by an operator who approves within 2 seconds of a round appearing. It applies to rounds
  that joined a live daemon, a hand `o` included, and not to the first round of a daemon. Before a daemon's first Finish the opposite holds:
  `o` on another version stops the daemon and starts a new one (`reason=
  replaced_before_finish`), because a second `crit plan` there is not signalled to the page,
  which keeps the old text behind a "files changed" toast, while its Finish approves the new
  text (measured). A banto that exits stops client, daemon and listener, so the first `o`
  after a restart opens a new tab at round 1; a banto that crashes leaves the daemon, as
  below.
  A new client is answered at once on the status line (`Starting crit for version N…`): the
  client, the daemon and the browser follow in that order and nothing else on screen
  answers the key until the browser opens.
  *Cleanup.* The client and the daemon crit keeps for the Plan are stopped when a version is
  approved by any route, when the Plan closes (`close_planner`, a disband, or a tick whose
  glance read the Plan and found none open; a glance that could not be read says nothing,
  and a Plan still open without a Planner keeps its review, so the operator can read and
  approve it, and a rejection says there is no Planner to send the comments to), when the open Plan's glance shows another Plan or shows a version at least as new as
  the draft the client was opened on that is no longer a draft (it was approved or released
  by another route, on any later tick), and when banto exits. The client is ended first and
  the daemon stopped after it is gone, because killing a client does not stop its daemon. The
  daemon is stopped by `crit stop` with no argument in the Plan's own directory, which is why
  each Plan has one. Measured once with crit 0.25.1 on Windows: run in the directory of a plan
  review it stopped that review's daemon (also while a client was waiting, which then exited 0
  with `approved: false` on stderr and `crit daemon shut down before review was finished.` on
  stdout, measured three times), and run in any other directory it found none (exit 1). `crit stop
  --all` and crit's shutdown endpoint are never used, because they reach the operator's own
  reviews.
  *Log.* `panes.log` has one line for each press of `o` (`CritStart`: brigade, Plan, version,
  generation, for a new client; `CritReopen`: brigade, Plan, for the browser opened on the
  review that waits; `CritKeyIgnored reason=not_configured|nothing_to_read`
  for a press that did nothing), each stop (`CritStop`, with `reason=` one of `plan_closed`,
  `plan_closed_elsewhere`, `plan_gone`, `approved`, `plan_moved`, `client_ended`,
  `disbanded`, `left_behind`, `cannot_listen`, `replaced_before_finish`), each start of a
  listener (`CritListen`), each report of one (`CritListening` when the first wait request
  is held, `CritFinishHeard via=listener approved=yes|no`, `CritCannotListen why=<word>`,
  `CritDaemonSilent why=<word>`, `CritDaemonGone`, each with brigade and generation, never the event's text), a round
  started by banto itself (`CritStart` carries `follow=yes`, and the cause is the `CritDraftRead` event),
  a round that a newer draft overtook while it waited (`CritSuperseded`: brigade, Plan, shown
  and draft versions, once per draft) and each
  client end (`CritClientEnded`: `exit=code code=<n>`,
  `exit=no_code` for an end with no exit code (a signal, or banto's own stop), or `exit=error`
  when crit could not be started or waited for, and `verdict=approved|rejected|none`, the
  reading of the exit code and stderr), so that a review that ended without a note on the
  screen can be told from one crit ended. A client that banto stopped ends after its
  `CritStop` line and is then ignored. A stop the operator did not cause (`plan_gone`,
  `plan_moved`) is said on the status line and as the reading screen's note, because the
  tab they may be writing comments in stops taking them; the other reasons follow an action
  of the operator's own that says what happened. A banto that exits stops its reviews
  without a line.
  *Measured* (crit 0.25.1 on Windows, a throwaway home, real daemon and `crit plan`, a
  headless Chrome of its own where a page is named): a round started with `crit plan
  --no-open` in a live daemon sends `file-changed` on the event stream 0.11 to 0.19 s after
  the start, and the page, driven by the DevTools protocol, has the new body by 0.18 s (28 runs with a Finish
  given 0 to 0.6 s after the start: none approved the new round; 12 of them, a Finish in
  the first 0.14 s, were taken by the old client while the new one went on waiting). A
  comment POSTed to the daemon is acknowledged with 201 and written to `review.json`
  208 to 217 ms later (8 posts: the 200 ms debounce), and a round that starts in that
  gap drops it: of 38 posts sent around the start of a round, 19 were acknowledged and
  then lost, every one of them acknowledged between 11 and 271 ms before the round's
  `file-changed`.
  *Run through banto* (crit 0.25.1 and banto's release build, on Windows, by hand): a Finish
  with comments, then the Planner's next version, moved the same tab to that version with no
  `o`; approving that version reached the Director once; a version written while another was
  being read left the page as it was and put the notice on `F5`. All passed. Not run: the same
  on WSL, and with an agy Planner that has no open turn.
  Known limits of following: the tab is moved while the operator may be writing in it.
  - A comment the operator saves ("Back to editing" and then the save) within about 0.3 s
    before a followed round starts can be lost without a word (the window above: the 200 ms
    debounce plus the time to reach the daemon). banto cannot guard it: the comment goes
    from the browser to the daemon and banto sees no POST, only the daemon's Finish and the
    store, so it cannot know a comment is in that gap. A followed round starts only when
    the page waits for the agent, which is after a Finish, so the window is a comment saved
    just before a Finish and a draft that arrives within the fraction of a second after it.
    The overlap of a Finish and a start with a comment still unwritten was not measured.
  - A half-written comment form is closed by the round ("Back to editing" is not offered),
    and the draft of it that the page keeps in the browser's local storage returns when the
    tab is reloaded.
  - A page whose connection to the daemon was cut (the machine slept, the network dropped)
    can stay on the old round: it missed the `file-changed` signal. `o` (which shows the
    review in the browser again) or a reload of the tab shows the newest round.
  Known limits: why a tab opened on a review the operator had been reading once showed no text
  and took no comments is not confirmed: the likely cause, found by reading a trial store and
  by running crit as banto launches it, is that banto's own tick stopped the daemon under the
  tab while a Plan was open without a Planner row, which is fixed in the code (the fix is not
  yet confirmed in a real banto); the note a stop leaves on the reading screen stays until the
  next press of `o`, also when another Plan of the brigade opens; a newer version, a rejection
  or an ended client still add a version to the same review, as the first press does. A version
  approved by another route in the same tick that a newer draft is
  written is not seen as moot until that draft is decided; a Plan closed by another process
  is seen through the next tick whose glance can be read (the review stays while the store
  cannot be read); the files in a Plan's directory are never deleted; a banto that is killed or
  crashes leaves its daemons running (crit has no idle timeout) and nothing banto stores
  records them, so the next banto does not know them and no ear is on them: a Finish given
  there is heard by nobody (crit drops an event no subscriber waits for), `o` on the same
  Plan starts a client in the one in its directory as a round after a Finish, and otherwise
  `crit stop` run by hand in that Plan's directory stops it. For the second after a client
  reports a rejection, and again after a request that ended with no verdict, nobody holds
  a wait request, and a Finish given then is dropped by crit; the operator would have to
  finish a review within that second of the rejection.
  `crit plan`'s Finish has no authentication (a loopback Host and a Sec-Fetch-Site check
  only; the port is in crit's session file in plain text), so any process on the same machine
  can finish a review, and with it approve, an agent inside a pane included; the operator
  knows this and accepts it.
- *The body is drawn as a subset of Markdown.* Not as CommonMark: its emphasis rules are
  written for English and read a Japanese `。**次の文**` as literal stars. The body's
  lines are kept, one by one, and wrapped by display width. Headings (one to six `#` and a
  space; `#tag` and `#123` are not headings) have a tone of their own per level, not the
  screen's section titles'. List items keep their marker, wrap under their text and nest by
  their indent. `**strong**` pairs two by two within one line, and a `**` that opens on one
  line and closes on the next stays as written. Code spans close only at as many backticks
  as opened them, and a span has one tone and never two (code inside strong is code). Fenced
  code counts only when a closing fence follows, is not reflowed and is broken by
  character. Everything else, a single `*`, `_`, an unpaired `**`, a backslash, a link, is
  shown as its characters. The only characters taken out are a heading's `#`s and the space
  after them, paired `**`, a code span's backticks, a fence's lines with their language name,
  and a table's cell `|`, its delimiter row and the spaces around its cells. The width is the
  screen buffer's own, a grapheme cluster counted whole (`U+2764 U+FE0F` is one cluster of
  two columns, where its characters add up to one), the same in wrapping, in code and in
  table cells; no line is wider than the room unless one cluster is. What a terminal draws
  such an emoji in is the terminal's, and was not measured.
- *A table* is a header row directly followed by a delimiter row, and is as many columns
  wide as its widest row. Its columns are aligned by display width, narrowest first, each
  getting the lesser of its text's width and an even share of what is left. A cell that does
  not fit wraps inside its column, and a rule separates the rows once any does; the header
  is strong and the rules and gaps dim. When a column would get fewer than eight cells (or
  fewer than its own text, if that is shorter), or the gaps between the columns are wider
  than the room, the columns are dropped and each row is drawn as a block of `name: value`
  lines, wrapped under the value, for the cells the row has. A name no row has a cell
  under is said once after the rows, so a header alone keeps its cells; only a table of
  empty cells too wide for the room draws nothing. A `\|` does not end a cell and keeps
  its backslash.

**Size floor.** A hosted pane's screen and its PTY are never smaller than 2 rows × 2
columns (`MIN_ROWS`/`MIN_COLS` in `banto-core`'s `screen.rs`; a freshly spawned pane
starts at 24 × 80, `SPAWN_ROWS`/`SPAWN_COLS`, until the first layout pass sizes it).
A tile smaller than that keeps a floor-sized screen and a floor-sized child and is
drawn clipped: rows and columns beyond the tile are dropped, so its top-left shows.
The PTY is told the size the screen took, not the tile's; the one place either is
resized is `resize_staged_tiles`, so the two cannot differ. A collapsed tile keeps
the size it had and is floored when it opens again; an off-stage pane keeps the size
it has. *Why, measured:* the `vt100` banto used until 2026-12 (the psmux fork, from
0.16.9) panicked on wrapped text in a one-row screen, in release builds too (an
overflow in `Grid::col_wrap`, then `unwrap()`), underflowed `cols - width` for a wide
glyph in a one-column screen in a debug build, and panicked outright on a screen with
no rows or no columns; a sweep of 27 input classes over sizes 0 to 4 on each axis
found nothing at two rows and two columns or more. A one-row tile is reachable by
shrinking the terminal to 4 rows or by stacking 6 Workers on a 24-row terminal.
*Since the move to doy's `vt100` 0.18.1 (with PR #56 on banto's branch)* the sweep
(run on 2026-12-13 over sizes 1 to 6, in a debug and a release build) finds no panic at
any size, one row and one column included; v0.18.1 alone still panicked on a VS16
sequence in one column and, on a screen that scrolls with the wrap, in any width
(`a_vs16_emoji_widened_in_the_last_column_of_the_last_row_does_not_panic`). Zero rows
or columns cannot be asked for, since `vt100` takes `NonZeroU16`s. The floor stays at
2 x 2: it is a margin kept, and lowering it is a layout question (the rows a pane is
drawn with), not one the sweep answers. `floor_tests` in `banto-core`'s `screen.rs`
re-runs the sweep, so a parser change that brings a panic back is noticed.
*Where the pin lives:* `vt100` is doy/vt100-rust 0.18.1 plus the commits
on banto's branch of it (what they are, and why, is in the comment beside the pin
in the root `Cargo.toml`), at the rev `Cargo.lock` records. *A fact for the future:*
a move to the published `vt100-psmux` 0.16.13 was tried on 2026-11-16 and backed out: it
counted one skin-toned emoji and one flag as a two-cell cluster each, while a pane's
PTY stream captured on Windows that day moved the cursor past each as if it took four
cells (assuming the label after it was meant to stay aligned), and the skin-toned row
was drawn with the spaces after its emoji gone. The 0.18.1 base counts them as the
old fork did (the thumbs-up with a skin tone four cells, the flag two), which
`a_thumbs_up_with_a_skin_tone_takes_four_cells` and `a_flag_takes_two_cells` pin.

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
  as work that ended; unknown is the honest value, since the dialog says nothing of
  what the session was doing before it (measured: over a running turn the status
  stays `busy` until the turn ends, then reads the dialog). Unknown still asks at quit and holds
  a brigade's quiet stretch. No live entry with a live PID → unknown (a fresh
  session publishes its file a moment after it starts).
- *Codex:* first the pane's own report, when it is known to be Codex and has
  reported (OSC 7501; "Codex data sources", "The pane's own report"): `idle`, `done`
  and `error` → idle (nothing is running, and a pane may sit in `done` or `error`
  until the operator touches it); `working` and `blocked` → not idle. It overrides
  the rollout for the quit question and the quiet bell, because it is the only
  signal that sees work left running after a turn and a prompt waiting for the
  operator. With no report, or after `clear`, the rollout's last turn marker ("What
  the markers mean"): ended → idle; started → not idle, except a start dated before
  the pane's process was spawned, which a restart cut off and which reads as ended
  ("A turn cut off by the process's death"); no marker, no such thread, no readable
  rollout or no Codex home → unknown. The relay does not read the report: it still
  reads the rollout marker, so a member whose turn ended is nudgeable even with
  background work, like a Claude member in `shell`. Limits, stated there: a TUI
  displaying another thread than the member's would mislead; a pane attached to a
  shared daemon could have a running turn read as ended; sub-agent activity is not
  tracked; a Codex session that has not reported and left a command running still
  reads idle.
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
  operator's keys and pastes; see "The quiet brigade's bell"), and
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

**What a pane printed as it ended.** A process that fails at once (a refused flag, a
missing login, an unreadable config) writes the reason to its terminal and ends, and
banto drops its pane with it. Where the exit reaches banto in the same pass as the
output (Linux and macOS: 0-1 ms apart, measured in CI), no frame ever shows the
words; on Windows they get one frame. So the words travel in what banto says about
the exit. At the start of handling an exit banto takes them once, as a value, from the
pane's main screen (`Screen::last_words`: the lines the program wrote, a wrapped line
joined, empty lines dropped, at most 12 lines of at most 200 characters, the first six and the
last six when there are more), before the screen is dropped, and only when all of this
holds: banto did not ask for the end (a hang-up, a dismissal, a close, a restart it
decided on), the reason is a non-zero code or a signal, banto is not quitting, and
the pane was not on the alternate screen (a full-screen program's last frame is not
a message). The value lives in memory only: not in `panes.log` (which holds no text a
process wrote, above), not in the store, not in any file.

Every sentence that tells of such an exit ends with an excerpt of it, after its fixed
part, as ` — it printed: <excerpt>`: `session ended: <title> — exited with code 2
— it printed: error: unexpected argument '--no-such-flag' found / Usage: codex
[OPTIONS] / For more information, try '--help'.`; the restart line
(`worker "impl" exited — restarting — it printed: …`, the Planner's the same); the
store's answer when a Worker leaves instead (`worker-2 exited again — removed from
the brigade — it printed: …`); and the cause a closed brigade carries when its Director
exited (`its Director exited (exited with code 1) — it printed: …`). The excerpt
is the first three lines when everything the pane wrote is still on its screen (a
usage error leads with the reason and ends with a pointer to `--help`), the last three
when rows had scrolled off (a crash ends with the reason), joined with ` / ` and at
most 200 characters long (a longer one is cut to 199 and an ellipsis; the same limit as
a kept line, so a line that fits is never shortened). It is never put in a notification: that text is built from names
and ids, never from what a child wrote. The status line lasts five seconds and is
overwritten by the next one, so the words are for reading at once; what remains
afterwards is the fixed part's record in `panes.log`. An exit with code 0, an unknown
reason, one banto asked for and an agy pane's reading of its own binding (which
carries no excerpt) say what they said before.

When the end leaves the stage with no pane (a pane that was alone on it, the trust pane of a
first Codex launch, a Director that failed while its Brigade was staged), the words are
also left where the pane was, because the status line lets go of them and the stage is
the one place that is free to keep them. Only a pane that was on the stage makes one: a
pane that ends in the background (a member of a Brigade that is not staged) says what
it printed in the status line and leaves the panel as it was. The panel that says
"Select a session and press Enter." gets above its hints a heading of one row,
`<name> exited with code 1. It printed:` (`<name> was terminated by SIGSEGV. It
printed:` for a signal; a long name is cut with `…` and the rest of the sentence kept),
and the whole kept chunk under it, indented two columns (not at all where the panel is
under four wide). The lines are cleaned of control and format characters as any
agent's text is, wrapped by grapheme cluster and display width at spaces where they
can, and cut with `…` where the panel has not the rows: the heading and the hints
come first, the hints always being the last rows. Under two columns no words are
drawn. The chunk is the same lines the excerpt is made from, up to 12 lines. It goes
only when a pane is next on the stage, that is when the stage has a pane: not with
the clock, not with a key on the list, and not when a Brigade is staged whose
Director is still opening (if that open fails, the panel is still there). A second
failed pane that was on the stage replaces the first one's. It is not a tile, a
screen or a layout (the ended pane is as gone as before; focus does not move), and it
lives in memory only, under the same conditions as the excerpt. An end that leaves
other panes on the stage (a Worker beside its Director) says what it printed in the
status line only.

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

**Attention.** Two things tell the operator that a pane wants their attention, and a host bell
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
being moved is yellow; a waiting member on the bench has a waiting-coloured label.
The list row's dot and the sidebar count show the Waiting session
whatever the focus. The sidebar's title counts the visible Waiting sessions of
either product (`banto · waiting N`). The bell rings for the *ring set*: the display
set minus a Claude session that is Waiting only because a dialog is open
(`waitingFor` exactly `dialog open`). Such a session is shown, counted and marked
like any Waiting one, but does not ring: it is the operator's own doing and they are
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
(until 2026-11-27 nothing announced it: "Decision (2026-11-27): a session outside any
brigade that goes quiet rings and marks too"). A quiet brigade's
fire, or a Director's decision request with `request_attention` on, marks the row
the same way whether or not the brigade is on stage (and the Director's tile, if it
is, since the tile reads the same Waiting row); the mark counts in `waiting N`,
which the request's tag alone, once the mark is gone, does not. The row's mark is
display only: a set kept apart from the session's own activity, so the tile's word,
the quit question, the quiet watch and the relay never read it. It is memory only,
so a restart starts with none, and it ends when the operator is effectively focused
on that Director's pane, the focus a BEL latch is cleared by: staging the brigade puts the
operator there, so staging clears a quiet fire's or a request's mark in the update
that stages it (the request's tag stays, "Decision (2026-11-15): a Director can tell the
operator it is waiting, without stopping"). A session in no
brigade that went quiet is marked in the same set, by its own row (and its own
tile, which reads the Waiting row), and the mark ends when the operator is
effectively focused on that pane, is dropped with the pane, and is dropped if the
pane becomes a member of a brigade.

An agy Director whose own report says `idle` or `done` while mail addressed to it is
unread (its Stop hook is not held open, so the relay cannot wake it, "Waking an agy
Director" in the auto-relay document, and nothing but the operator's next line
makes it read) shows `waiting` on its tile, row and count, and is marked: a wait
the operator answers by typing one line, which is not a state of the pane, so the quit
question does not count it (the mail is in the store). It rings once for each unread
bundle that is new (the newest unread message id is what makes it new), not for each turn that
ends on the same one; the first turn that starts ends it, and the quiet-brigade bell
stays silent while it stands, since it would say the same thing a second time. A bundle
counts as rung once it has been in the set the bell reads: one whose row is not in the list
yet, and whose pane is on no tile, rings when it gets there; a search that hides the
row changes neither the ring nor the waiting count, and ending one rings nothing. The
cooldown between bells can swallow a ring; that is not made up for later, as for any other
Waiting. A Brigade that is being closed has no notice, and a turn that has only just ended
has none until the next tick has said whether its mail is still unread. A Claude or Codex
Director never has one, because the product rules it out, not because the relay wakes it:
under a manual or off relay it is not woken either.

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

**Asking the terminal for more keys, on Unix (2026-12-26).** A terminal's legacy bytes
have no Shift on Enter, and on Unix banto reads bytes. banto asks two ways, both right
after it enters the alternate screen and both undone before it leaves. Nothing is written
on native Windows, where banto reads key records.

*modifyOtherKeys, level 1* (`CSI > 4 ; 1 m`, off with `CSI > 4 ; 0 m`), in every terminal,
with no guess about which one is on the other end, the way the OSC 777 above is sent. The
reset is the long form only: a terminal that drops the `>` reads `CSI 4 ; 0 m` as SGR
underline-then-reset, where the short `CSI > 4 m` would read as SGR 4 and leave underline
on. Measured on one Mac (US keyboard, 2026-11-30; the keys were synthetic System Events
events, and kana input was committed by the operator's hand): iTerm2 3.7.9 changes, and
Ghostty 1.4.0 and Terminal.app do not. In iTerm2 Shift+Enter becomes distinct from Enter,
which is what makes it a newline there, and a few Ctrl chords whose baseline was a control
byte arrive as `CSI 27 ; mod ; code ~` instead: Ctrl+- (`1f`), Ctrl+Shift+/ (`7f`) and
Ctrl+Shift+\ (`1c`), plus Ctrl+, . ; = 1 9 0 and Ctrl+Shift+` whose baseline was the bare
character. `ctrl_byte` maps the first three back to their bytes and has no arm for the
rest, so a pane gets what it got before. A kana commit was unchanged in Ghostty and
iTerm2, and in iTerm2 with Left Option at Normal Option+Enter and Option+Backspace sent
the same bytes (`0d`, `7f`) with level 1 as without. The iTerm2 Ctrl chords above came out
the same with Left Option at Normal and at Esc+. Ghostty sends CSI-u for Ctrl+- and
Ctrl+Shift+\ unasked, so before the arms a Ghostty pane got the literal character (a `-`
for Ctrl+- in a Claude pane, seen by the operator); with them it gets the control byte,
which is inferred from the bytes and not yet seen in a pane. A banto that is killed leaves
level 1 on in its terminal, so Shift+Enter and Ctrl+- arrive as sequences at the shell
until `reset`. One consequence for the prefix: in iTerm2 `=`, `1` and `9` pressed with
Ctrl still held after the prefix arrive as the character with Ctrl, and
`resolve_prefix_key` takes those only with no modifier (or Shift for `=`), so they stop
firing; release Ctrl first. Level 2 was rejected. Not measured: kitty, WezTerm, Warp, VS
Code's terminal, tmux and ssh.

*The kitty keyboard protocol, flags 5* (`CSI > 5 u`, popped with `CSI < u`), by default
only in Windows Terminal. Level 1 does nothing there: in Windows Terminal 1.25.3131.0
Shift+Enter sent `0d` plain and with modifyOtherKeys 1 and 2, and `CSI 13 ; 130 u` with
the kitty flags 1 (measured 2026-12-26 from WSL; 130 is Shift plus the Num Lock bit). So
in WSL there was no way to a Shift+Enter newline without the protocol. `[keys]
kitty_keyboard` is `auto` (the default: push when `WT_SESSION` is set), `on` (push on any
Unix terminal) or `off`. No marker crosses ssh, so a remote banto in Windows Terminal
needs `on`. It is not asked of every terminal by default: iTerm2 already has its
Shift+Enter, and what follows makes every terminal's chords Windows Terminal's. With
`off`, and in a terminal that is not asked, the bytes banto writes are the same as before
the protocol was added.

Flags 1 (disambiguate) report a shifted key as the unshifted one with a Shift bit, so
Ctrl+Shift+/ would be Ctrl+`/` and Alt+Shift+. would be Alt+`.`. Flag 4 (report alternate
keys) adds the shifted character, which the crossterm fork takes in the key's place,
dropping the Shift. Flags 8 and above are not asked for.

Under these flags a chord with Ctrl or Alt, a modified Enter, Tab or Backspace, and Esc
arrive as `CSI … u`, which no longer says which byte the chord used to be.
`convert::legacy_chord` rewrites such a key into what crossterm's parser makes of the byte
Windows Terminal sends without the protocol (read from its `terminalInput.cpp`), so that
banto's own screens, the prefix and every pane see what they saw before: Ctrl+Backspace is
Ctrl+H, Ctrl+/ is Ctrl+7, Ctrl+2 is Ctrl+Space, Ctrl+3 and Ctrl+[ are Esc, Ctrl+8 is
Backspace, Ctrl+I is Tab, Ctrl+M is Enter, and a chord with no control byte is its bare
character. Shift+Enter stays as reported, which is the point. Ctrl+Enter becomes Ctrl+J, a
newline, as it was in WSL; native Windows submits on it. A code from the private-use block
the protocol keeps for keys with no character (`U+E000`–`U+E06E`), or a control character,
is dropped, or it would be typed into a pane. Windows Terminal's source has it send no
such code under flags 5 for Henkan, Muhenkan or Kana; that is not measured. Since a pane is
given the rewritten key, `key_encode.rs` has nothing to know about the protocol.

The flags belong to the screen they were pushed on, so they are popped before the
alternate screen is left, once, on every way out including a panic and a failed setup.
The way out of the limits below is `kitty_keyboard = "off"`. They are from the sources and
not measured unless said:

- The keypad's decimal key types `.` where the layout's is `,` (German, French): the
  terminal reports the key by its own code (`57409`) and the fork maps that to `.`
  (probed: a pane got `2c` without the flags and `2e` with them).
- Ctrl with a key whose character on the layout is not ASCII types the character. The
  terminal does send the base-layout key with it, and the fork drops it. On a Russian
  layout Ctrl+C types the letter (`d1 81`) instead of sending `03`, and the prefix does
  not fire; on AZERTY Ctrl+é, the 2 key, types `é` where it sent `00`.
- With Caps Lock on, Alt and a letter sends the small letter where it sent the capital.
- AltGr text stays plain text, as read in the terminal's source, not measured.
- A banto that is killed leaves the flags on, on the alternate screen it never left, so
  Ctrl+C does nothing in that shell until `reset`.
- The rewrite is made to Windows Terminal's bytes. Another terminal asked with `on` gets
  those for its chords, not its own legacy bytes.
- `auto` goes by `WT_SESSION`, which can be inherited. A tmux or screen server keeps the
  one it was started with, whatever is attached now. Another terminal program started from
  a Windows Terminal shell (VS Code may be one; not verified) would be asked too.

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

**The quiet brigade's bell.** *Why:* a brigade going quiet is the moment the operator's
input is wanted, and it is rare enough to deserve a sound. It rings the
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
  measured:* in an event recording of 2026-11-13, opening a
  brigade of resumed sessions rang the bell about 5 seconds later with no work done:
  resumed Claude sessions read not idle for one to two seconds while starting (run
  A: all idle 6.1 s after a spawn at 2.1 s; run B: all idle 3.2 s after a spawn at
  0.9 s). *Known consequence:* a resumed member that starts working on its own,
  never touched and never seen idle, does not arm the bell that first time, and
  self-started work that ends within the first 10 s of a process does not arm it
  either.
- *The Planner's pane is the exception:* a not-idle reading of it arms the brigade only
  when banto started the turn it is in (the first prompt, a relay wake), and typing or
  pasting into it arms nothing and spends no request's next quiet point (*A decision request*,
  below). The later of banto's last write and the operator's last input
  into the pane says who began the turn, a stamp from before the process started counting
  for neither; a turn banto began that the operator then joins is still judged on the
  samples before they typed. *Why:* the operator talks with the Planner at length, and a
  bell for a brigade whose Workers did nothing, rung because a conversation in that pane
  ended, would call the operator to a pane they are already looking at. Work by any other
  member arms the bell as before.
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
  armed the brigade, and the quiet bell rang five seconds after the dialog was closed
  (confirmed by a test on the old engine). Known limit: a brigade with a dialog left
  open cannot go quiet until it is closed. Measured 2026-12-02 on Claude Code
  2.1.334, one observation each: a Write permission screen reads `waiting` /
  `permission prompt` (not `dialog open`, so it is not read as unknown) and goes to
  `idle` 0.15 s after it is refused; a Bash one (`mkdir`) reads the same and goes
  to `idle` 0.32 s after the refusal, while a read-only `echo` raised no permission
  screen even in manual mode; `/model` opened over a running turn leaves
  `busy` with no `waitingFor` while the turn runs (busy wins), then `waiting` /
  `dialog open` once the turn ends, with no `idle` in between, and `idle` 0.25 s
  after it is closed. Not measured: a dialog the product opens by itself (it would
  read the same), a permission screen for a tool other than Write and Bash, a dialog
  opened while a permission screen is up.

- *Mail on the way:* a brigade is not quiet while a hosted member has unread
  mail the automatic relay can still deliver, including an issued Claude wake
  awaiting receipt. The idle streak, cooldown, and attempt cap govern delivery.
  A wake held after its receipt window, exhausted attempts, or manual relay leaves
  the brigade waiting on the operator and does not hold the bell. Mail counts as
  pending only if *this tick's* observation of that member says it has some;
  nothing is carried over from an earlier tick, and a member
  the tick did not observe has no mail as far as the bell knows.
- *An agy Director's notice:* an agy Director idle or done with mail unread reads as
  unknown here like a member with mail on the way, because the notice it stands under
  (**Attention**) has already told the operator, and the relay will not wake it.
  While its Stop hook is held open (armed in the store and the pane reporting `working`)
  it reads idle instead, and the bell rings once the other members have been quiet for the
  settle, as it would for a Claude Director. The ring does not end the hold: mail that
  comes after it still wakes the Director (`auto-relay.md`, "Waking an agy Director").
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
  record with its own cause and spends this watch's next quiet point (*A decision
  request*, below), so one record per brigade covers both. Not while the Director's
  pane is effectively focused (the selected pane and banto's window focused) — there
  every turn the Director ends would otherwise ring; with the window in the
  background it marks and rings, and with `F4` on the bell rings while the operator is in
  the pane. A fired brigade is spent either way: being in the Director's pane does not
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
  for "unread mail" alike — and so only delays it; the reason is that one taken at face
  value could mark a brigade as observed, or mail as unread,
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
- *A decision request* ("Decision (2026-11-15): a Director can tell the operator it is
  waiting, without stopping"): a request is *new* only when its sequence number is
  above the highest this run has acted on. A request that already stood when this run
  first saw its brigade is silent: its tag is drawn again after a restart (on its
  Director's list row even for a brigade nothing hosts yet) and it neither rings nor
  marks. A brigade formed in this run has seen nothing, so a request stored before the
  first tick that visits it is new. A second request is new again and rings again; the
  same request seen again does nothing, and a request the operator has answered is not
  brought back by a late or failed clear. A request the store cannot read in a tick is
  left as it was: an unreadable store neither blanks a request the operator has not
  answered nor invents one. A new request with `request_attention` on and the Director
  hosted spends the brigade's next quiet point: the next moment every hosted member
  has been idle for the settle time passes in silence (no ring, no record, no mark),
  whether or not a fire was due, and after it the watch works as before. The spending
  survives the not-idle readings of the stretch in progress and banto's own nudges,
  and ends early when the operator sends a key or a paste (the Enter that answers
  included) into a pane of that brigade, the Planner's pane excepted: from then on the
  stretch is the operator's and its end rings. A second request spends again. A
  Director that is not hosted spends nothing, and the spending goes when no Director
  pane of the brigade is hosted, so a reopened Director's first stretch of work is
  announced as usual; a Worker's relaunch keeps it. With the key off a request is the
  tag only: no record, no mark, no bell, and no quiet point spent. The rest is the
  *Effect* bullet above.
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
    includes background terminals, so a lone Codex pane with one running is not quiet. A
    background build that ends may ring again, but only if the operator looked at the
    pane in between: the standing mark holds the ring otherwise.
  - *Effect:* the record is made when the pane fires, marks the session's row (and
    its tile, if staged) through the same set the Director's mark uses, and rings the
    host bell with a banner `"<title>" went quiet` (` (+N more)` when several fire in
    one tick; the lowest id is named) under the 3-second cooldown. A second fire
    under a mark still standing is silent. Not while the pane is effectively focused
    (the selected pane, banto's window focused); a fire there is spent, not saved for
    when the operator leaves. With `F4` on it rings with the pane focused, bell only,
    no mark (cause `pane_quiet_focused`). A pane staged alone with the focus on the
    list marks and rings. With `F4` on and the operator working in a solo pane, every
    stretch of work rings 5-6 seconds after it ends; those rings leave no mark, so "one
    ring per pane per look" does not bound them and only the 3-second cooldown does.
    The mark ends when the operator is effectively focused on the pane, and is dropped
    with the pane or if the pane becomes a member.
    - *A BEL while off stage:* only a BEL is news for a lone session's row, because a
    Claude session that is Waiting or a Codex pane that is `blocked` already shows
    there, and the list's own edge rings for it. Staging the pane moves the mark to its
    tile with no second ring, and a second BEL under the latch is silent. A disband
    leaves the surviving Director's pane open as a lone one, so its BEL speaks through
    its own row too, and while the disband is in flight so do its Workers'
    (**Attention**, *On stage and off*).
  - *Known costs:* a permission wait within 3 seconds of a quiet ring is marked but
    silent, with no banner; focus is judged at the fire, so leaving a pane within 5
    seconds of a turn the operator watched end rings for it; a solo Codex pane keeps the key of
    its first thread ("Codex data sources", *Not covered*), so the mark and the
    banner may name the old thread.
- *The principle:* the bell decides only from what the tick observed. Why: a
  remembered "unread" or "exists" could hold or ring forever once the thing it
  described could no longer be checked.
- *The switch:* the function key `F4` — one keystroke from the list or from a pane,
  taken by banto like `F2`/`F3` and not forwarded to the agent — toggles "ring even
  while the Director's pane is focused", or a lone session's pane (above) — the bell
  only, under the usual cooldown, no mark (a focused pane never carries one); every
  other case is unchanged. The status line says which way it went (`quiet bell:
  on, it rings even while a Director's or a lone session's pane is focused` /
  `quiet bell: off, it stays silent while a Director's or a lone session's pane is
  focused`), and while it is on the badge `BELL ALWAYS` stands on the status bar. It is persisted (`ui_prefs`, key `bell_when_focused`; see "What is
  kept across a restart") and is off by default and when the stored value is
  unusable. It is deliberately a runtime switch and not a `config.toml` key: whether the
  sound is wanted depends on what the operator is doing, and it is changed while running.
  It is a function key rather than a prefix chord so that it can be flipped casually, in
  one keystroke, while working.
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

**A resize loses rows under ConPTY (reviewed 2026-12-13, PR #8).** ConPTY redraws
the whole screen from the top after a resize, so the rows a pane's screen takes in
or gives up decide which of a child's rows survive. Measured in the review with
`cmd` and PowerShell printing L1 to L60 and the pane then grown from 20 to 30 rows:
10 rows were lost. The `vt100` 0.18.1 grid pulls rows back out of its scrollback on a
grow and pushes them into it on a shrink (xterm's way; `shrinking_pushes_the_top_rows_into_the_scrollback_and_keeps_the_cursor_row`
and `growing_pulls_rows_back_out_of_the_scrollback_and_the_cursor_goes_with_its_row`
in `banto-core`'s `screen.rs` pin it, and the grow test says what flips if a form that
does not pull rows back is chosen). The fork banto used before cut the bottom rows on
a shrink and lost rows there. A Claude Code pane holding more than a screen of
history, grown afterwards on Windows and checked by eye, showed no missing rows; Codex
was not tried. It is left as it is.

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


**Known and not fixed (2026-12-02, one added 2026-12-13).** Limits found in review, none seen in use:

- *An OSC that never ends is buffered without a limit.* The vt100 fork depends on
  `vte` 0.15.0 with its default `std` feature, where the OSC buffer is an unbounded
  `Vec` (the capped form exists only without `std`). An OSC string ends only on BEL,
  ESC, CAN or SUB, so a child that sends `ESC ] 0 ;` and then bytes with none of
  those grows the pane's parser until the machine runs out of memory. Measured on a
  synthetic stream: 256 MB of such bytes held 512 MB of buffer, and the buffer keeps
  that capacity after the OSC ends, for the life of the pane. The title (OSC 0/2)
  and the clipboard payload (OSC 52) are copied whole when it does end, and neither
  has a length cap. Ordinary Claude and Codex output ends its OSCs at once, so this
  needs a broken or hostile child; it is left as is. A guard would go in front of
  `Screen::process` (pure, so it fits `banto-core`), and the cap would have to stay
  above the largest OSC 52 payload that should still reach the host terminal.
- *Store writes run on the UI event loop, and each can wait up to five seconds.*
  The UI's single connection writes synchronously and `busy_timeout` is 5 s
  (`crates/banto-io/src/store/mod.rs`), so a process that held the write lock for
  that long would freeze the loop until it gave up. No code path holds it that
  long: transactions are a few statements, no reader outlives its method, and
  commits measured about 3 ms (8 ms worst) for a 32 KB message. A stalled disk
  flush or a suspended `_mcp`, `_hook` or `_wake` holding the lock is the way it
  could happen; neither has been observed. Moving writes off the loop, a shorter
  UI-only timeout and WAL were weighed and not taken.
- *The link table holds 65,535 links per pane, and does not shrink (2026-12-13, PR #8).*
  A cell carries its OSC 8 link as a `u16` number into the pane's table, one entry for
  each distinct URI and id pair. Once the table has 65,535 entries a link it does not
  hold is not added, and the text under it is drawn without a link; a link it does
  hold still works. Numbers are not given back (clearing the links keeps the table's
  length), so a pane stays at its limit until it is rebuilt, by RIS or a new pane. A
  child that opens one URI with a fresh `id=` each time gets there: the review
  measured 13.9 s of cumulative parse time to fill it (release build), since each
  open searches the table linearly. Before the patch on banto's branch of `vt100`
  that stops the table at the limit, it also kept growing past it. Needs a broken or
  hostile child; left as is.
