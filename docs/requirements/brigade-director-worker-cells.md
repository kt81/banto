# Brigade (Director/Worker cells)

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
automatically, and neither is one whose process ended before the session was
identified (the placeholder key stays as the guard; a Goinkyo was opened again every
tick that way). Opening the brigade again, or `dismiss_goinkyo` and a new
consultation, tries once more. Until its session id is known, the Director's
`brigade_status` says "no session id yet; may be starting or may have exited" and
suggests `dismiss_goinkyo` and consulting again if this persists. A
Goinkyo that ended after it was identified keeps its row and has no guard to
lift. A tick looks at every brigade the store lists and every one banto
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
deleted nothing hides the session any more, and it would come back to the list as an
ordinary row titled with banto's own first prompt ("[banto] This pane just started as your
brigade's Goinkyo."), and every one of them would have to be buried by hand with `d`. So
`Store::dismiss_worker` and `Store::delete_brigade`
(a disband takes every member but the Director with it) insert the id into the `archived`
table in the same transaction that deletes the row, with the statement
`archive_session` uses, so an id already archived keeps its first archive time.
The role and the id are read from the row inside that transaction, never from the
token the caller passed: the exited-Worker path comes through `dismiss_worker`
too, and a Worker's session is archived like a Goinkyo's. The row is then listed only at the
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
`banto list --json` does: it reads the store as the list does, so it prints the
naming as well ("The session list from a script").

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
first, and formation and staging both open the Director before anyone else,
so it reaches `panes` first. A member whose pane was already hosted when
the Director's is opened is on the stage before it, and the Director's
arrival puts the Director back at the front — which matters only for
which pane a fresh operator's eye lands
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
"Decision (2026-11-14): a model and an effort are given only when a session is
created"). A Goinkyo that was never discovered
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
   `Modal::ConfirmDirectorReopen` — Enter answers the question and nothing
   more: the formation is decided with the pane still open, through the
   other two gates and every check that needs no answer (a Worker product
   that cannot run in this folder, agy's workspace trust), and the pane is
   killed only once the formation is ready to be written, so a formation
   turned away on the way, or cancelled at the picker, leaves the
   conversation running. The pane is killed only if it is still there when
   the formation is ready (one that ended meanwhile is not waited for), and
   the formation is written only once the process is confirmed gone by
   `Event::PtyExited`.
   Lost output alone does not confirm that the process exited; banto waits
   for the wait thread before reopening it. Esc cancels the whole
   attempt. The question is placed first, ahead of the other two, because
   it is both the most disruptive of the three (running work in that pane
   is lost) and the cheapest to abort (nothing has been picked or written
   yet) — asking the operator to pick a Worker product first, only to then
   say the pane is about to restart anyway, would be backwards.
   Decision (2026-12-20): the kill moved after the gates and checks. When
   it came first, a formation then turned away by gate 3, the Workers'
   product or agy's trust had already closed the Director's conversation.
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
An observation of 2026-11-16, after restarting the prepared banto: brigade 23's title was
correct and the Director remained visible when a new brigade named Testing was created. It
does not establish the cause of the earlier disappearance or reproduce its unspecified
full sequence.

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
tile asks once and *dismisses* it (on the Planner's tile it closes the Plan, **The
Planner.**): it leaves the brigade for good — membership,
read cursor, and any mail addressed specifically to it, all gone — and its pane
ends; its session is archived in the same write, as a Goinkyo's is ("Ending a
consultation"), so it does not return to the list as an ordinary row. It is not
deleted: `D` restores it and it can then be resumed on its own. This is the same
whether the operator or the Director dismissed it, and for a Worker that ended on
its own and could not be relaunched. There is no "close the pane but keep the
member": one with no pane has no tile to act on, and too many tiles is what
collapse and solo are for. A Director's tile
never ends alone from the keyboard: prefix-`x` on it closes the whole brigade,
which keeps everyone ("Closing a brigade"). A Director leaves only by disbanding
the brigade (`B`), which removes the whole cell: every Worker,
the Goinkyo and the Planner end with it (the Plan is closed first, **The
Planner.**), wherever their panes are hosted, on stage or not (each is picked by its own role, so even when staging could not find the
Director's session, the Workers still end; a pane whose open was in flight ends
when it appears), and the Director's pane, if it is open, stays open on its own as a solo
session (reached with Enter on its row, which shows the pane already running, never
a second resume). A disbanding archives the Goinkyo's, the Planner's and every
Worker's session, as a dismissal does; the Director's is not, and stays an ordinary
row. Disbanding a brigade that is not on stage leaves whatever is showing. A **restart**
keeps everyone: staging reopens every member there is (resuming its session, or a
fresh spawn for a Worker with nothing to resume).

**Closing a brigade.** Every process the brigade hosts ends — the Director, the
Workers, a Goinkyo in consultation and the Planner, on stage or not — and nothing is deleted:
the brigade, its members and their session ids, its mail and read cursors, open
requests and a consultation in progress all stay, and the close itself writes
nothing to the store. Afterwards it is as after a restart: Enter on the Director's
row stages it and resumes everyone, a Goinkyo in consultation included (it stays a
member, is not dismissed and not archived, and is not started again while the
brigade is closing). Unread mail stays unread, so a reopened brigade can start
working by itself, exactly as after a restart.

Two gestures ask. Prefix-`x` on the Director's tile; and `x` on the Director's row
in the list, which also reaches a brigade that is off stage or whose Director has
no pane — it needs only that some pane of the brigade is hosted, and says so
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
still being opened is ended as it appears (its hang-up waits until it is a second old,
as "How a pane ends" below says). A Worker whose addition the
store answers after the confirm is recorded in the roster and not started: it is
created afresh the next time the brigade is opened, as after a restart. The exits
are folded into one status line, `<name> closed`, said when the last pane has gone.
What the panes left queued — held Codex creations, the
hold and unreadable-input clocks — is dropped at the confirm, because nothing
between it and the exits may act on it (a disband drops the same for the panes it
ends, by the same code). Every pane is ended as "How a pane ends" below says: hung up
(a pane under a second old, when it reaches that age), then killed five seconds after
the hang-up if it is still there. An end that does not take is
silent, so a close does not wait for ever: ten seconds after the confirm
(`CLOSE_GIVE_UP`) it gives up, once, with a line saying how many panes did not end.
It ends nothing again; the brigade can be closed or staged once more. A pane that
answers its hang-up is gone in under a second, one that is killed went within
140-192 ms of the kill (in banto's pane log, six operator kills of idle panes; panes
in the middle of a turn were not measured there; a Claude's were measured separately,
see "Ended in the middle of a turn" below), so a close that settles at all does so
in about eight seconds at worst: up to a second for a young pane to reach its age, a
tick (one second) to send the hang-up, the five seconds of grace, a tick to send the
kill, and the kill's own 0.2 s. `CLOSE_GIVE_UP` has room for that. Restarting only the Director by exiting
its process and pressing Enter on its row is not offered (2026-11-30).

**How a pane ends.** Every end banto asks for (prefix-`x` and the list's `x`, closing or
disbanding a brigade, dismissing a Worker, ending a consultation, reopening or rewiring a
Director, a duplicate found at staging, a pane whose output was lost) is the same two
steps, for every agent and every pane. First a hang-up
(`Cmd::HangUpPty`): the pane's terminal is closed as closing an ordinary window closes
it, so the agent runs its own shutdown. A pane younger than one second
(`HANGUP_MIN_PANE_AGE`, counted from the clock of the loop round that opened it, so in
fact a little younger still) is not hung up until it reaches that age: its end is on
record from the request, so everything reads it as ending meanwhile, and the five
seconds run from the hang-up. Its `HangUpPty` line in the pane log carries the `by=` of
the event that sent it, nearly always a tick, not of the request. The measurements
behind the one second are under "Director pane loss" below. Then, if the pane has not
exited five seconds after the hang-up (`PANE_END_GRACE`, kept in the core's state per pane and checked on
whatever event comes next, so on the tick at the latest), a kill (`Cmd::KillPty`):
`TerminateProcess` on Windows, `SIGKILL` to the child's process group elsewhere. An
exit seen before the deadline drops it, and a second request while one is pending is
neither a second hang-up nor a later deadline. Quit does the same for every pane at
once, except that a pane under the minimum age is hung up when it reaches it, and waits
for the same five seconds in all, counted from the last hang-up (`SHUTDOWN_GRACE`); there the event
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
was not measured. The Linux half has run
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
(`docs/notes/macos-daily-use-2026-11.md`, \"macOS is in daily use\"), and Terminal.app and iTerm2 were tried by hand at
their default settings on 2026-11-30: drawing and the prefix work in both, and the
keys work in Terminal.app and, once Left Option key is Esc+, in iTerm2, where
Shift+Enter is a newline through modifyOtherKeys level 1 (`docs/keys.md` says
which).

*Ended in the middle of a turn (2026-12-02).* Windows 11 10.0.26300, Claude Code
2.1.334 (Haiku), `ptydrv` through `PortablePtyHost`, real `~/.claude`, every Claude
older than 10 s, one run per scene:

- *Hang-up during a long Bash tool run.* The Claude exited with code 129 within a
  second (polled once a second), before the five seconds were up, and the force was
  never needed. Its `bash.exe` chain (two `bash.exe` and a `conhost.exe`) went with it.
  One `sleep.exe` stayed, outside the Claude's process tree by `ParentProcessId`
  (its parent was already gone), and ended by itself when its sleep did; the command
  never reached its next step. A walk down the tree does not find it; a command line
  does.
- *Forced end (`--hangup-grace-ms 100`) during a long Bash tool run.* The Claude died
  at once, and the whole `bash.exe` chain, `conhost.exe` and `sleep.exe` kept running.
  The command ran to its last step, writing the file it ended with, about 70 s
  after the Claude was gone.
- *Hang-up while a reply was being generated, no tool.* Exit code 129 within a second,
  no process left. The reply in progress was lost whole: the transcript takes an
  assistant record when the response is complete (an unstopped run of the same prompt
  wrote none for the 1 m 31 s it took), so the stop adds only cost and bookkeeping
  records.
- *What a resume shows.* In both tool scenes the transcript ended at the `tool_use`
  with no result; `claude --resume` shows "No result recorded for 1 call" and
  "Interrupted · What should Claude do instead?", and a result that the orphaned
  command later produced never reaches it. In all three scenes the turn did not
  continue by itself (about 30 s watched, the transcript unchanged, the input empty).

Not measured: a stop while reply text is already on the screen; why the `bash.exe`
chain went with a hang-up but not with the force (the Claude tidying its children, or
the console closing, were not told apart); more than one run per scene, and how long
a Claude with many children needs; macOS and Linux; Codex (see
`codex-data-sources-observed-2026-07-26.md`).

*Why the Director's prefix-`x` changed (2026-11-20).* It used to end only the Director's
process, and a brigade with only its Director gone is, from that moment, broken.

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
it and keeps the member, and so does a Planner's (**A Planner that ends on its own.**); an unexpected Director exit closes the brigade as below. It never fires for an exit
banto asked for (a kill, a dismissal, a disband, a close), while banto is quitting, for a
brigade being disbanded or closed, twice for one member, or when the row is already gone.

**Director pane loss (2026-11-30).** An unexpected Director
exit closes the brigade without a confirmation when other panes remain, preserving
its members and Plan. The status gives the cause and identifies members whose
turns were interrupted. Workers left running without their Director would be an
inconsistency banto does not accept. At exit banto cannot distinguish Ctrl+D from a crash
or automatic update, so it closes in every case and
Workers' turns are interrupted even for crashes and updates. A 2026-11-30
measurement on Windows 11 10.0.26300 with Claude 2.1.332, using
`crates/banto/examples/ptydrv` through `PortablePtyHost` and a disposable
`CLAUDE_CONFIG_DIR`, hung up panes 0.63–3.25 seconds after launch: all 16 exited
with code 129 after 283–557 ms and cleared `fullscreenBootPending` from
`.claude.json`; by contrast, `taskkill /F` at two seconds left it in both runs.
A 2026-12-13 measurement on the same
machine with Claude 2.1.346 and the same host hung up panes after 1, 50, 150, 300,
600 and 1000 ms. At 1 ms, 6 of 11 survived the hang-up and were killed after the
five-second grace (4 of those 6 left `fullscreenBootPending` in `.claude.json`,
which Claude counts as a failed fullscreen start), and the other 5 died with
`0xC0000142` before they had started. At 50 ms all 5 exited at once with
`0xC000013A` and left no record. At 150, 300, 600 and 1000 ms all 20 exited with
code 129 and left none. Only Windows was measured; macOS and Linux were not. Many
young panes starting and being hung up together was not measured either (a Claude
mid-turn is covered under "Ended in the middle of a turn" above). So banto
does not hang up a pane younger than one second
(`banto_core::engine::HANGUP_MIN_PANE_AGE`; the rule itself is under "How a pane
ends"). The second is counted from the clock of the loop round that opened the pane,
which reads the time once before the round's opens run, so a pane opened later in a
round is a few tens of milliseconds younger than that when its hang-up is sent (the
pane log showed 20-55 ms between consecutive opens on the operator's machine; that is
a reading of timestamps, not a measurement made for this). Only runs before 50 ms were
unclean, and the second is the margin for a busy machine with several panes starting at
once; it is not Claude's own ten seconds. A close takes up to two seconds longer for it:
the age, then a tick. The rule that a Director's exit closes its brigade is not
triggered by exits banto requested, including closing, disbanding, quitting and
rewiring.
A Director that is the only pane, with none still opening, ends as an ordinary
session. If its open fails while other panes are hosted or still opening, banto
closes those panes too. Staging a brigade does not put a new pane in that position
(2026-12-13): it opens the Director alone, and the other members, resumed or
created, once the Director's pane has started, the order a formation has. Enter a
second time while the Director's open is still out opens nobody. A Director refused
at staging therefore has nobody opened beside it: nothing is ended, the status gives
the failure, and the brigade leaves the stage with the keys back on the list. If
the shell refuses an agy Director's open as already running and a hosted agy pane
may hold it, that pane instead comes forward as a solo pane with the keys; the
explanation is on the status line only, with no ended panel behind the pane ("The
`agents` setting", "A pane whose current conversation is not known"). This also
covers a lock taken after staging checked it but before the shell tried to resume.
A member whose pane was already hosted is shown at once, and is closed with the
brigade if the Director's open then fails (that hang-up, like any other, waits
until the pane is a second old). *Why:* opened in one batch, each of the
others was hung up about a millisecond after it started when the Director was
refused. On 2026-12-13 (Windows 11, Claude 2.1.346) three stagings in a row did
that to a new Claude Worker, and Claude then turned its fullscreen renderer off
for the machine. A Worker added with `b` between the Director's open and its answer
is, if the Director's open then fails, closed with the rest, and its hang-up waits for
the minimum age like any other young pane's. Staging never meets a Director with no row in the
list: activating a brigade starts from the Director's own row, which is looked up
before staging runs, and the roster's Director is that row. Staging still refuses,
before it writes the member order or opens anything, a brigade whose Director has
no live pane, no open in flight and no row, with a status line and nothing else
touched (a Goinkyo's session is not cleared, and a Planner's refused launch is not
lifted). That is a guard, not a path anything takes today.

**A brigade whose Director's session left the list (2026-12-02).** Such a brigade
can be neither opened, closed nor disbanded, because the Director's row is the way
in to each, and nothing shows it. One was found on 2026-12-02, made in August, with
the transcripts of all its members gone: Claude Code deletes a transcript left
unused for `cleanupPeriodDays` (30 days by default; it cannot be turned off, only
raised). Nothing is built for it. What is lost is the Director's conversation,
which banto cannot bring back, and a placeholder row that would give B and `F5` a
way in would be a row that is not a session, which every row feature would then
have to handle. The retention is a Claude setting, and banto never writes there.
banto never closes, disbands or rewrites a brigade because its Director's row is
absent: a row can be missing for one run (another agent home, a disabled product,
a failed read) without being gone.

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

**Workers made and ended by a Director's tools.** `add_workers` and `remove_workers`
run in a separate process that cannot open or end a pane, so the UI's tick finds
their rows. A row with no session id under a hosted Director is created: with the
agent, model and effort it records, and the configured Worker defaults for what it
does not; in the Director's working directory; at the bottom of the stack; collapsed,
since its stored layout says so and the core puts that into the layout before the
pane exists, whether or not the brigade already has an arrangement in memory. A
stored layout that cannot be read is no layout: the Worker is created open, as one the
operator adds with `b` is, and its stored flag still collapses it the next time it is
staged. Staging a brigade creates a row no tick has read yet the same way, from the
rows of its own roster read. A row's model or effort of `""` passes no flag; only a
missing one takes the configured default. Each row
is tried once per UI run, so a launch that failed is not retried every second. A Worker is
*gone* when the last successful reading of its brigade listed its row and the current
one does not. A reading that failed says nothing, and the first reading of a brigade
has nothing to compare with. A Worker the operator has just added, whose row is not
written yet, is not gone, and neither is one the UI is already dismissing or whose
exit it is removing; one whose every pane is already hanging up, and which the core
no longer lists, is not either. A brigade being closed or disbanded is left to that. A gone
Worker's pane is asked to hang up, and killed only when it has not left after the
grace period, as every other end is; a young Claude killed outright breaks drag
selection in every pane of the machine (the *Why (2026-11-21)* above). A launch still
in flight when the row goes is ended when it lands. One line on the status bar says
which Workers the Director added and which it removed, naming up to three of each and
counting past that. The list is reloaded after a removal,
since the store archived the session in the same write.

A Director's Worker-addition tool uses `[brigade] max_workers` (a nonnegative
integer, default 16) as its limit; the operator's `b` key is not limited by it.
`[brigade.worker_profiles.<name>]` names a product with required `agent = "claude"`
or `"codex"`, and optional `model` and `effort`. Omitted values use that product's
Worker defaults; empty strings pass no flag. Names use 1–24 ASCII letters, digits,
`-` or `_`. Unknown profile keys and invalid names or products are refused when
config is loaded. A missing profile and a product disabled by `agents` are refused
when a profile is selected. The Director's add tool reloads the config for each
call; the operator's `b` key keeps the settings read at UI startup.

**Config** (`crates/banto-core/src/config.rs`, `[brigade]` in config.toml):

```rust
pub struct BrigadeConfig {
    pub workers: u32,               // auto-spawned per cell, clamped 1..=8, default 1
    pub max_workers: u32,           // Director tool limit, default 16
    pub worker_profiles: BTreeMap<String, WorkerProfile>, // named configurations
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
    pub goinkyo_agent: GoinkyoAgentSetting, // Inherit (default) | Claude | Codex | Agy — see "Goinkyo's product" below; a Codex Goinkyo gets none of the Claude settings in `claude`, and its own two in `codex`
    pub planner_agent: PlannerAgentSetting, // Inherit (default) | Claude | Codex | Agy — see **The Planner's settings.** below; fixed per Planner when it opens
    pub plan_reviewer: PlanReviewerSetting, // None (default, key absent) | Crit — F5's `o` opens a Plan version in crit and its Finish approves or sends comments to the Planner (see the Plan section of the-emporium-hosted-panes.md); any other value is a startup error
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
    pub goinkyo_model: Option<String>,      // -m for a NEW Codex Goinkyo only, a slug or a family word; "" = no flag; built-in "sol" (no legacy key)
    pub goinkyo_effort: Option<String>,     // -c model_reasoning_effort for a NEW Codex Goinkyo only; "" = no flag; built-in "xhigh" (no legacy key)
}
```

**Product tables.** A setting that only one product reads lives in a table per
product, `[brigade.claude]` or `[brigade.codex]`, and a table holds exactly the keys
its product has. Claude's holds the model, effort and permission mode of the Worker,
the Goinkyo and the Planner, with `goinkyo_disallowed_tools` and `planner_tools`;
Codex's holds the model and effort of the Worker, the Goinkyo and the Planner;
`[brigade.agy]` holds the Worker's model, effort and mode and the model of an agy Goinkyo
and Planner ("The `agents` setting"). `[brigade]` keeps what is not about one product: `workers`, `worker_agent`,
`goinkyo_agent`, `planner`, `planner_agent`, `worker_autocompact`, `relay`,
`request_attention`, `goinkyo_consult`, `plan_reviewer`, `message_log` and the four prompts
(`director_prompt`, `worker_prompt`, `goinkyo_prompt`, `planner_prompt`).
`[agent_binaries]` stays at the top level because it applies to solo sessions as well as to a brigade.

**agy can be a Director, a Worker, a Goinkyo or a Planner, on Windows, macOS and Linux.** `AgentKind::can_be` is the
one table of which product holds which role as a *word*: Claude and Codex hold all four, agy
every role (whether a role can be started on this machine is a second predicate,
`AgySupport`, below). The next paragraphs say what a Director is; the Worker follows them. Every
route that starts a Director (forming a brigade from an agy row, staging it again, a banto
restart, re-opening it) ends in the same open, and the shell starts an agy Director there
and nowhere else: `agy --settings <allow rule for banto's MCP tools> --conversation <id>`,
no `-i` and nothing typed into the pane, with the four `BANTO_AGY_*` variables of
`agy_hook::pane_env` (the launch time is read from the clock at that edge) beside
`BANTO_BRIGADE`, `BANTO_MEMBER`, `BANTO_ROLE` and the `AGY_CLI_OSC7501` pair. Every agy pane on a
Unix shell, a standalone session included, also gets `PWD` set to the folder it starts in
(`agy_pane_pwd`). agy takes its workspace from `PWD` only when `PWD` names the same folder as
the one it really runs in (measured on macOS), and a pane would otherwise carry banto's own
spelling of that folder, which can differ from the folder's (a capital it does not have). A
folder that is not an absolute path, or an absolute one that is not valid UTF-8 (a variable
holds text), leaves `PWD` as inherited. It is refused with a sentence, and nothing starts,
when agy's side is not installed (`banto agy install`), on an OS that is none of Windows, macOS and
Linux (no agy shell, `agy_shell_here`), or when the conversation has no id or banto's own
path cannot be carried in a variable. Whether it is installed is a fact (`AgyInstall`) that the core
holds as the newest `Event::AgyInstallRead`, and a route that would start an agy Director
asks for it first (`Cmd::ReadAgyInstall`, answered from a thread, so that the read does
not hold the screen): the event that began the route is held, with the status line
saying agy's install is being checked, until the answer comes and is then replayed with it.
A read still unanswered after 15 seconds no longer stops the next attempt from asking
for a new one, and a reading that panics answers "not installed", so that a read that
went wrong cannot silence every later attempt. The refusal is therefore said before
anything is done: no Brigade row is written, no pane is killed to be re-opened, no
Worker is started. A reading is taken again for each attempt and never remembered, so
`banto agy install` in another terminal is seen by the next attempt without a restart.
The refusal at launch stays as the last guard, judged by the newest reading, in the
same words. The reading is `banto agy check`'s: the MCP registration and the plugin's
files, read at each ask, with no process started. `goinkyo_agent` and `planner_agent` accept
the word `"agy"`, like `worker_agent` and a worker profile's `agent`, on every OS; the file
moved to a build older than this change is refused when it is read. Whether a machine runs
the role is the fact `AgySupport.goinkyo` or `.planner`, true on Windows, macOS and Linux. `inherit`
follows the Director's product only where that product can hold the role here: under an agy
Director on Windows, macOS and Linux it gives the Goinkyo and the Planner agy, elsewhere Claude; if
`agents` leaves Claude out that call is refused with a sentence naming `goinkyo_agent` or
`planner_agent`. A `"agy"` the machine does not run is refused at the launch ("agy can be a
Brigade's Goinkyo on Windows, macOS and Linux only for now"). "agy as a Goinkyo and a Planner" in "The `agents`
setting" has the launch, the read-only deny and what was run. A Worker
follows its Director's product where that product can be a Worker on this machine
(`WorkerAgentSetting::follow_here`): under an agy Director on Windows, macOS and Linux `inherit`
gives an agy Worker on every route where the product comes from the setting (a product
named by a profile, and the product of a Worker already in the Brigade, win over it), and `select` does where banto has no screen (the
Director's `add_workers` without `profile`, re-opening a Worker whose row records no
product); where it has one (forming a brigade, `b`) `select` asks with the picker. Where
the Director's product cannot be a Worker (agy on a machine that starts no agy Worker, the
fact false) a screen asks with the picker and a route without one takes the product the
Brigade's Workers use now: that of the Worker added most recently, counting every Worker
row in the roster (a minimized one too, a row with no recorded product not at all). With
no such Worker it refuses and says to pass a profile or set `worker_agent`. What the real
runs covered: `worker_agent = "agy"`, never `inherit` or `select` under an agy Director;
those two are known from the code and its tests. `[agent_binaries]` takes an `agy` entry for solo sessions, like the other
two. "The `agents` setting" says what agy is.

**An agy Worker (Windows, macOS, Linux).** The keys (`[brigade.agy]` `worker_model`, `worker_effort`,
`worker_mode`), the word-and-fact split, the trust pre-check and plugin 1.1.0 are in "The
`agents` setting"; how it is woken, held and told is in `auto-relay.md` ("Waking an agy
Worker"). What belongs to this file:
- *Which product.* Under an agy Director on Windows, macOS or Linux the default `inherit` resolves
  to an agy Worker, and so does `select` on the routes that show no picker
  (`WorkerAgentSetting::follow_here` with the shell's fact; the Director's own product is
  what a Worker follows, as under a Claude or a Codex Director). The picker lists agy where
  the fact is true. A Claude or a Codex Director can also have an agy Worker, through
  `worker_agent = "agy"`, a profile or the picker; **that combination was not run on a real
  machine** (the real-machine checks are under an agy Director).
- *The reading of the install, whatever the role.* Every route that opens an agy member
  asks for the install reading first (`wants_agy_install`), not only a Director's: forming
  a Brigade or adding a Worker whose product is agy, and observing or resolving a roster
  that has an agy Worker row. The event is held and replayed with the answer, as for a
  Director, and only while the shell's agy Worker fact is true. The Director's
  `add_workers` reads the install in its own process (before, the answer was assumed to be
  "installed").
- *Opening.* A new Worker is opened with `-i` and the fixed first line, `--mode`,
  `--model` and `--effort` as set, and `--settings`; the pane's `BANTO_AGY_CONVERSATION` is
  empty. The first root hook of that launch binds `(launched_at_ms, conversation id)` in
  the store, once, monotonically (a hook of an older launch binds nothing). The UI reads
  the binding on its tick, and it is the one source of the member's conversation id: it is
  given to the pane and then the row. A pane that started and has no binding for 15 s
  (the first-turn watch) is told to the operator once and gets one new creation; a binding
  that arrives late is adopted and resumed, not created again. `AgyBinder` (the list's
  discovery of a new agy session) does not bind a member's pane, and counts only as a
  possible owner of a conversation: two Workers created at once in one folder are told
  apart by the hook's binding, not by `AgyBinder`.
- *Resuming.* A restart of banto, a relaunch and a restage resume with `--conversation <id>`
  and **no `-i`** (a resume with `-i` damaged the conversation in the runs that tried it,
  `agy-data-sources-observed-2026-12-08.md`). A Worker whose launch ended before it was bound
  is looked up in the store first; no binding means one fresh creation at most, then
  `GaveUp` with the row kept; an unreadable store creates nothing.
- *No open turn.* A resumed Worker has no turn, so nothing wakes it until a line is typed
  into its pane (needed once per restart for each resumed Worker). The pane's own report
  decides (`agy_no_open_turn`), and four places say it: the tile draws `no turn` beside
  the word (`idle · no turn`, yellow, only beside a word, and never the word without
  its mark: when the row is too narrow both go); `brigade_status` says `no open turn — type a line in its pane or replace
  it` (with the abnormal reason of its last turn, as one safe word, when there is one);
  the Director's `send_to_peer` reply carries a note naming each such Worker; and
  `interrupt_worker` answers that nothing is interrupted and the message waits ("Waking an
  agy Worker", `auto-relay.md`). Only the Director replaces (`add_workers` and
  `remove_workers`) or the operator types. An agy Director's tile takes the same mark
  (after an Esc or a Ctrl+C in its wait, and until its first line), "Waking an agy
  Director" in `auto-relay.md`.

The flat spellings are still read. `worker_model`,
`worker_effort`, `worker_permission_mode`, `goinkyo_model`, `goinkyo_effort`,
`goinkyo_permission_mode` and `goinkyo_disallowed_tools` mean the same names under
`[brigade.claude]`; `worker_model_codex` and `worker_effort_codex` mean
`worker_model` and `worker_effort` under `[brigade.codex]`. A Codex Goinkyo's keys
and a Planner's have no flat spelling. Per setting, the table's value applies if the
table sets it, else the flat key if the file sets it, else the built-in; a table
value of `""` is a value (no flag) and beats a flat key. A product table banto does
not know (`[brigade.antigravity]`) and a key a known table does not have are
ignored, except as under *Placement* below. When the file writes any flat spelling,
startup shows one notice that names the keys and nothing more, for example
``config: legacy [brigade] keys (worker_model_codex) moved to [brigade.claude]/[brigade.codex]; see README``;
after the first three names it says `and N more`, and `; N ignored (the table
wins)` follows when the table also sets some of them. It is short because the status
line draws one unwrapped span and clips it at the terminal's width, and a sentence
per key would lose most of nine keys to the clip.
A file that has only flat spellings reads exactly as it always did.

*Placement.* In the TOML text every plain `[brigade]` key has to come before the
first `[brigade.…]` sub-table: a plain key written below one belongs to that table,
where nothing reads it, so it would vanish without a word, `relay = "typo"` included,
which is a value the file's own rule would have refused. So a `[brigade.claude]` or
`[brigade.codex]` holding a key that stays in `[brigade]`, or a flat spelling its
table does not have (`worker_model_codex` under `[brigade.claude]`,
`goinkyo_permission_mode` under `[brigade.codex]`), is refused at the offending
value, with `toml`'s own line, column and echoed line, like a value of the wrong
type: ``"`relay` is a [brigade] key, but it is written under [brigade.claude]; move
it above the first [brigade.*] table"``. Every other unknown key inside a product
table stays ignored. The example in `docs/configuration.md` is written with the
plain keys first and says so.

Below, a setting is named by its key alone, as the paragraphs were written;
`[brigade.claude]` and `[brigade.codex]` (and the comments in the listing above) say
which table holds it.

`worker_agent` decides which product a brigade's Workers run as, independent of the
Director's own product: `Inherit` (default) matches the Director's; `Claude`/`Codex`
fix it regardless; `Select` defers the choice to formation gate 2 above. The model
and effort settings come in pairs per product, `worker_model`/`worker_effort` under
`[brigade.claude]` and under `[brigade.codex]`, independent of each other, since the
two products don't share a model namespace or an effort vocabulary: one shared field
could never default sensibly for both at once. A key absent from
the file is banto's built-in for that key alone (the built-ins name no version:
Claude Worker `sonnet`/`high`, Codex Worker `terra`/`high`, Claude Goinkyo and
Planner `opus`/`xhigh`, and Codex Goinkyo and Planner `sol`/`xhigh`); every model and
effort value is trimmed (`config::flag_value`, the one rule for the file, the
built-ins, the picker, either product's Worker and the Goinkyo alike): empty or only
spaces passes no flag, so a new member starts on the operator's own default for that
product. Other values are trimmed and unvalidated; Codex model family words meet
the catalog before launch (**A Codex model as a family word.**).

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
reopened ("Decision (2026-11-14): a model and an effort are given only when a
session is created"). In the code `launch::SessionStart` is either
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
trimmed and passed as it is. A Director gets neither flag: no setting names its
model or effort. What a member runs with after a resume can differ from what it was
created with, so the Director's `brigade_status` reads it from the agent's own record
and not from these settings ("Decision (2026-12-05): a Director is shown what its team
runs with").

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
recording from before the field existed loads it as 0). *Why:*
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
a fresh creation is held, and the held creation is then dropped at its answer. *Why:*
first, a member whose pane had been re-keyed to its session id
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
creations at once, without waiting for the answer. *Why:* the answer used to release every
held creation unconditionally,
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
4. Nothing matches: an operator-supplied value is passed as given, since the operator may
   know a slug this binary's catalog lacks, and the API then decides. A built-in family
   word is not passed, so Codex uses its own default model. For a Worker, if the product's
   `worker_model` key is absent, a picker or profile value spelled like the built-in is
   treated as built-in too. The status says `codex <role>: built-in "<word>" is not in
   Codex's model list — no -m: Codex uses its own default model`.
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

**The default Worker briefing and its sources.** The default `worker_prompt` asks a
Worker to report what it checked and how, and to say which source each claim about
the repository rests on: `git show HEAD:<path>` for what is committed, and the
working tree only for files the Director has asked it to edit or review. It does not
forbid the working tree: a tree can be mid-write, and reading one as if it were
settled misleads a brigade, but a Worker has to be able to review a change before it
is committed. A `worker_prompt` set in `config.toml` replaces the whole default.
"Decision (2026-11-14): the default Worker briefing says where each claim rests, not
that the working tree is forbidden" says why.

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
- **Claude**: on the launch argv, `--append-system-prompt <rendered>`, and on every
  resume `--system-prompt-snapshot off`.

  **A resumed Claude member does not read the argv text, or the current tool
  definitions, on its own.** Claude Code began recording the system prompt in
  2.1.265, and `--system-prompt-snapshot` exists from 2.1.267 (both from the
  changelog; the behaviour below was measured on 2.1.326, print mode, synthetic
  sessions, and on 2.1.334 where it says so). banto therefore needs a Claude Code of
  at least 2.1.267 for a resumed member: an older one would be expected to reject the
  unknown flag and fail the launch loudly, which has **not been verified** against an
  old binary. Claude records the system prompt on a conversation's first request, as
  an `attachment` record whose `attachment.type` is `prompt_snapshot` and whose
  `attachment.systemPrompt` is a list of text sections, banto's appended briefing
  being the last one and byte-equal to the argv text. Every later request reuses
  that recorded prompt, `--resume` included, and **a resumed launch's own
  `--append-system-prompt` text is ignored**: a session that already had a turn
  before it was appointed Director never got its briefing, and a changed template
  never reached a resumed member. The snapshot holds the definition of every tool
  too, descriptions and input schemas included, so a resumed member keeps seeing
  the tool definitions recorded when its conversation was created, whatever
  `tools/list` says now (measured on 2.1.334: "MCP mediation server").
  `--system-prompt-snapshot off` makes Claude render the prompt and the tools on
  every request instead, so the new text and the present definitions reach the
  model. It does not re-record, though, so the transcript keeps the old copy; the
  next launch without the flag after a compaction (a `system` record with `subtype`
  `compact_boundary`) would record afresh. (An earlier version of this section, and
  of the code, relied on a check against 2.1.219 that the text applies to a
  `--resume` as to a fresh launch; for these sessions it does not.)

  banto's rule (2026-12-02), applied at each launch of a Claude brigade member
  (Director, Worker, Goinkyo, and a Planner, which has always had it;
  `AgentLaunch::argv` in `crates/banto/src/launch.rs`, which takes the banto channel
  as the mark of a member):
  - A creation never gets the flag: it records what it is given.
  - A resume always gets it, whatever the role, whether or not there is a briefing,
    and whatever the transcript holds. banto reads no transcript for this.
  - A session outside a brigade, and Codex, are not touched.

  Why not compare: the rule used to read the session's transcript and add the flag
  only when the recorded briefing's last section differed from the one about to be
  passed. That left the tool definitions stale whenever the briefing was the same
  (a changed tool description or schema never reached a resumed member), and it
  needed the machinery to find, bound and parse a transcript and to match a roster
  inside a recorded text. It was dropped once a measurement (Claude Code 2.1.334)
  showed the flag costs one cache write and no more: the first launch with it
  rewrote the prompt cache (`cache_read` 0, `cache_creation` 49228), and the next
  one read it (`cache_read` 49203, `cache_creation` 65).

  The cost, then: a member's first launch with the flag rewrites its cached context
  once, and a later launch whose rendered text differs from the previous one (a
  roster change at relaunch, an edited template) does the same; launches with
  unchanged text read the cache.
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
  `close_planner`), and to a Planner only, `write_plan` and `release_plan`. Until 2026-11-16 it named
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
2026-11-15) three points about reaching the operator: banto itself tells the operator when
the brigade has gone quiet, so do not announce completion; when only the operator can
decide and work stops on it, call `request_decision` with the question as `question`
as the last tool call of the turn and then end the turn by writing the question in full
in your pane, once (before 2026-12-02: write it in your own output first and then call
`request_decision` with that same text as `question`; before 2026-11-26: write it in the
pane and call the tool, which showed the operator that you are waiting, not the
question); use the
agent's own question picker only when no Worker is running. Since 2026-11-26 the
default prompt also says that in its own pane the Director writes only answers and
decision requests (since 2026-12-02, both in the last text of a turn, after its tool
calls), and records a Worker's report, what it did next and the state of the
work in Progress with `update_progress` (when state changes, not on every report); a
turn banto started (a nudge, a relayed message) is not the operator speaking, and when
it leaves nothing for the operator the Director ends it after `update_progress`, or with
no call at all when nothing changed; the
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
`director_prompt` — the shipped one or the operator's own — so an operator who writes
their own template still gets it. The values:
  - `"off"`: do not call `consult_goinkyo` on your own initiative, only when the
    operator asks. A consultation already open is finished and dismissed as usual.
  - `"disputes"`: consult (kind `arbitration`) for a disagreement with a Worker
    that one more exchange has not settled, contradictory reports no check can
    decide between, or a choice the Director cannot make. Nothing else.
  - `"design"` (the default): `disputes`, and also consult (kind `design`) before
    the shape of a *lasting change* is settled — something later work will rest on
    or the operator will live with, or a change in what existing behaviour is
    meant to be. A shape the operator stated in their own words, one more of a kind that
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

*Size.* The paragraph counts toward Codex's spill limit above. Measured on 2026-12-01 by
the test that holds the limit, run with `cargo test -p banto --bin banto
briefing::tests::the_codex -- --nocapture`: `off` 482 bytes, `disputes` 1,152, `design`
2,567, `decisions` 3,319. The shipped default template, the `decisions` paragraph, the
Planner paragraph at `auto` and the addendum, with a full roster (eight Workers and a
Goinkyo), come to 9,892 bytes, and the test keeps that under 9,900. A custom template near
the limit can be pushed over by text the operator did not write.

**The Planner.** A Planner is a fourth role, token `planner`: a session that works a
Plan out with the operator in its own pane, writes it down for the operator's approval
and ends with the Plan. It runs on Claude, on Codex or on agy (**The Planner's settings.**). A
brigade has at most one Planner and at most one open Plan, and the two lifetimes are one:
a Planner exists exactly while its Plan is open. The flow: the operator gives the Director
a request; for work that spans several errands and whose scope or completion the
operator's words leave unsettled, the Director opens a Planner with `open_planner`; the
operator works the Plan out in the Planner's pane; **the operator approves a saved draft
with `A` on the reading screen, in crit, or in words the Director reports with
`approve_plan`** ("Decision (2026-12-17): a Plan is approved by the key, in crit, or on the operator's words"), which are the only things "approved" means; the Director is
told, sends the Plan to the Goinkyo for review or does not (when the Plan's first draft is
saved the Director is already told, so that the review can run while the operator reads),
the Workers build, and the Director closes the Plan. The Director and the Planner reach each other with `send_to_peer`
and its `to`; Workers and the Goinkyo cannot reach the Planner and it cannot reach them,
a broadcast never reaches it, and it cannot be given a display name.

*Opening* is refused, with the reason, when the caller is not the Director, when a Planner
or an open Plan exists, and under the checks `consult_goinkyo` makes for a Goinkyo's
product: the product is not enabled in `agents`, its home cannot be resolved, or (Codex)
the hook cannot be launched or is not trusted. Those checks are made at opening only.
Launching an open Planner again refuses, with a status line, only a product that is no
longer enabled in `agents` ("the Planner runs on Claude, which is not enabled (see `agents`
in config.toml)"); otherwise it goes the way any Codex member's relaunch does (a banto
path with spaces leaves the hook out, and startup warns of it). The other product is
never used instead.

*Ending.* The Planner's row leaves the brigade only together with its Plan, never alone:
a Worker's dismissal refuses a Planner, and a crash or an auto-update never removes it
(**A Planner that ends on its own.**). A Plan ends in three ways and no other. The
Director's `close_planner` closes it with the result `completed` or `abandoned`.
Prefix-`x` on the Planner's tile asks ("Close the open Plan of the brigade …?"; Enter
closes, Esc leaves the Plan alone, and under a brigade that is already closing nothing
happens and the status line says its Plan was left as it is); it closes the Plan as
`completed` when `close_planner`'s conditions hold and as `abandoned` otherwise, and the
Director is sent a message from banto saying that the operator closed Plan N with that
result, that the Planner has ended and that the brigade has no open Plan. Disbanding the
brigade closes the Plan first, as `abandoned` by the operator, with no message to the
Director. Closing a brigade closes nothing: it ends the processes and deletes nothing, the
Planner's row and the Plan stay, and opening the brigade again resumes the Planner where it
was (**Closing a brigade.**). Each close is one step that stands whole or not at all: the
Plan is marked closed with its result and who closed it, the row is removed, the Planner's
session is archived, and the Plan is exported (**The Plan.**). The ended session is titled
`Planner: <title>` in the list, as a Goinkyo's is titled "Goinkyo: <title>", on either
product (store and title tests with a Codex row; not checked on a live Codex Planner).

**The Planner's settings.**
- `[brigade] planner = "auto" | "off"`, case and surrounding spaces ignored; anything
  else, empty included, is refused when the file is read, and leaving the key out is the
  built-in. It changes only the Planner paragraph of the Director's briefing (**What a
  Planner and its Director are told.**). `open_planner` works the same at both, and banto
  enforces neither.
- `[brigade] planner_prompt` is the Planner's role text, `{brigade}` substituted. What banto
  writes for the Planner is two parts: that text, then a paragraph banto owns that is always
  there. An empty `planner_prompt` leaves only that paragraph, and never Claude's default
  prompt, so the explanation of banto messaging stays when the operator rewrites the
  text.
- `[brigade.claude] planner_model`, `planner_effort`, `planner_permission_mode` and
  `planner_tools` default to `opus`, `xhigh`, `auto` (the Goinkyo's) and `Read,Grep,Glob`;
  an empty string passes no flag, and a value is passed as written, unvalidated. Model and
  effort go to a new Planner only (**Model and effort: only when a session is created.**);
  permission mode and tools are on the command line of every launch, a resume included, so
  an edit reaches an existing Planner at its next launch.
- `[brigade.codex] planner_model` and `planner_effort` default to `sol` and `xhigh`;
  an empty value passes no flag. They go to a new Planner only; a model slug or family
  word meets the installed Codex's catalog as a Worker's does (**A Codex model as a family
  word.**). Codex has no
  tool-list key: its Planner keeps its shell, web search and apps. The Planner has no flat
  spelling of any key (**Product tables.**).
- `[brigade] planner_agent = "inherit" | "claude" | "codex" | "agy"` (default `inherit`: the
  Director's own product where it can hold the role on this machine, else Claude) is a
  sibling of `goinkyo_agent`; a typo is a startup error.
  `open_planner` resolves it once and records the product on the Planner's row, and the row
  is the authority until the Plan closes: editing the setting moves no open Planner, and a
  resume uses the row's product. A Director whose row names no product counts as Claude.
  When the resolved product is refused (*Opening*, above), the Director is told
  which setting decided it and what to change, and the other product is never used instead.

**A Planner's launch.** `open_planner` writes the request file first, under the data
directory (`mcp/planner/<brigade>.txt`), and only then creates the Plan and the member row in
one step; if the file cannot be written nothing is created. The next tick launches the row
by the path the Goinkyo uses, off stage too when the Director's pane is hosted.
- *Claude.* Where it applies, in this order: `--resume <id>` on a resume, or `--model` and
  `--effort` on creation; `--permission-mode`; `--system-prompt-file` (the file
  `mcp/planner/<brigade>.prompt.md`, rewritten on every launch, so an edited
  `planner_prompt` reaches a resumed Planner); `--tools <planner_tools>`, left out when
  empty; on a resume `--system-prompt-snapshot off`, as for every member; `--settings`
  for the wake hooks, when the relay is automatic; `--mcp-config` with
  `--strict-mcp-config`; `--no-chrome`; and, on creation only, last, a fixed ASCII first
  prompt after `--` ("[banto] This pane just started as your brigade's Planner. Read the
  request file named in your instructions first."), after `--` because `--mcp-config`
  takes any number of values and would read a prompt straight after it as one. A Planner
  never gets `--autocompact` (only Workers are given the compaction window,
  `worker_autocompact`), `--disallowedTools` or `--append-system-prompt`.
- *Codex.* The launch that gives a Goinkyo `-s read-only -a never` gives a Planner the
  same and no Planner flag of its own; the first prompt is a bare argument after `-C <cwd>`,
  on creation. Codex has no `--system-prompt-file`: the role text and banto's paragraph
  arrive in the `SessionStart` hook's context, composed as every Codex briefing is (no
  roster; the briefing's last sentence stays last), and a test holds them under 9,900
  bytes against the roughly 10,000 Codex keeps. The request stays in its file, and the
  Codex paragraph says a file may not come back whole in one read and must be read to the
  end in ranges, because Codex cuts a tool's output at about 40,000 bytes without saying so.
- *Why the Claude shape (measured on haiku by 2026-11-26, one run per condition, not seen on the
  default model).* `--strict-mcp-config` drops the claude.ai
  connectors (65 tools) but not Chrome's 20 tools or their system-prompt section, which
  `--no-chrome` removes. On the first turn banto's MCP tools are not connected, and from the
  second turn they are, so the Planner reads the request file with `Read` on turn one and is
  told, if the tools are still missing after the first turn, to say so and not to write the Plan into its
  answer. A Windows backslash path in the system prompt was misread by the model, so the path
  is written with forward slashes. The auto-mode classifier refused `send_to_peer` once in a
  session with no banto briefing; *unverified:* that `write_plan` and `send_to_peer` go
  through for the real Planner on the default text, model and permission mode `auto`.
  `--system-prompt-file` is absent from `claude --help` on 2.1.332, but in an interactive
  session driven through `ptydrv`, with banto's real `_mcp`, `--tools`,
  `--strict-mcp-config`, `--no-chrome` and a first prompt after `--`, it started, the
  replacement prompt reached the model, and turn one read the request file with `Read`.
- *What read-only does not stop on Codex.* Upstream source read on `main`, 2026-11-27 (not
  the 0.172.0 tag): under `-s read-only -a never` a non-banto MCP tool runs without approval
  only if it advertises `readOnlyHint`, or both `destructiveHint: false` and
  `openWorldHint: false`, and is denied otherwise. Measured on 0.172.0, three calls only:
  `codex_tui` `create_thread` was refused, and `read_thread` and `codex_apps`
  `pets_list_pets` ran. So a Codex Planner can still read through read-type app tools,
  other Codex threads and fetched web pages. Not verified: a real Codex Planner end to end
  (the hook-delivered text reaching the model, `write_plan` through the policy, the first
  prompt reading the request file).

**A Planner that ends on its own.** A crash, an auto-update or Ctrl+D never closes the Plan
and never removes the row, and the Planner is relaunched in place the way a Worker is
(**A Worker that ends on its own.**), as a resume, with the status line "the Planner exited —
restarting", under the permission mode and tools its settings give (model and effort are not
passed on a resume). Where a Worker's path gives up and removes the member (nothing to
resume, or a second death within the cooldown) the Planner keeps its row and its Plan and
only its tile goes, as the Director's and a Goinkyo's do. A Planner that never talked and
died is not re-created by the tick (a guard stops a loop of launches); staging
the brigade again lifts the guard and creates it again with the first prompt, the request
file still being there. A Planner whose restart failed keeps its row. A row that has
vanished from the store takes its pane with it. A brigade being closed does not start its
Planner, and it resumes when the brigade is opened again. `brigade_status` shows the open
Plan and says, beside a Planner that is not running, that its Plan stays open, that the
operator brings it back by opening the brigade again, and that the Director is not to call
`open_planner` ("MCP mediation server").

**The Plan.** A brigade's Plans are numbered by their position in its history, closed ones
counted, and each is `drafting`, `approved` or `closed`, with a result and the closer once
closed. The store itself holds one open Plan per brigade, so no caller can make a second.
The Plan's body is Markdown in the operator's language; storage, `read_plan` and the export
hand it over as written, and only the reading screen draws a subset of it (**The Plan section.** in "The emporium:
hosted panes"). Plans are deleted with the brigade; dismissing a Worker does not touch
them. Bounds, refused and never cut: a body 30,000 characters, a summary 200, the request and
`known` 20,000 each, 100 versions per Plan (at the hundredth, `write_plan` says the Plan
needs closing and a fresh start); a Plan has no size limit otherwise, because what the
operator writes is not shaped by one product's display limit.
- *Versions.* `write_plan` records a new draft whatever the Plan's state, and a draft
  written after approval does not change what is in force. A Plan's first draft also
  writes a message to the Director in the same transaction (*The first-draft message* under
  **What a Planner and its Director are told.**); a later draft writes none. A version is a `draft`, an
  `operator_approved` one or a `planner_released` one; the version in force is the newest
  of the last two.
- *Approval.* The operator's approval has three routes, stored on the version as
  `approved_via` (`key`, `crit`, `director`; a row from before the column is `key`) and, for
  the Director's, `approved_words`; the kind is `operator_approved` on all three, and the
  route is shown in `read_plan`, the export and the reading screen and in the Director's
  message. The Director's route records the words it reports and does not check them
  ("Decision (2026-12-17): a Plan is approved by the key, in crit, or on the operator's words"). On the reading screen `A` approves exactly the version displayed
  (**The Plan section.** in "The emporium: hosted panes"). It refuses when the Planner has
  written a newer version after the screen read (the screen re-reads) and when the newest version is not a draft. The approval
  and a message to the Director are written in one transaction, so a failed second step
  cannot leave a Plan approved and the Director never woken. banto's own messages come from
  a sender of their own that no display name can take, under an inbox frame saying that this
  is banto's record and not another AI's words; nothing about one looks like the Planner's.
- *Release.* `release_plan` puts the Planner's newest draft in force without the operator's
  key, and is refused unless the Plan is approved and the newest version is a draft; its
  notice to the Director is written in one transaction with it. What a release may carry is
  said to the Planner and not enforced here: a change that leaves the operator's things
  alone, or one the operator already said in words, which the release's summary opens with
  ("Decision (2026-12-16): after approval, what the operator decides and what the Director
  carries out"). The text of `read_plan` says a released version was released by the
  Planner and that the operator's words, when it rests on any, open its summary.
- *Closing with `completed`* is refused when the Plan was never approved, when Progress has
  no task, when every task is marked `outside_plan`, and when a task without the mark is
  `todo`, `doing` or `blocked`; marked tasks are never counted, whatever their state, and
  `abandoned` is never refused. When every task is marked, the refusal says that none of
  them is this Plan's, so there is nothing of the Plan's to call done, and not that
  Progress has no task; the refusal for an open task says that a task which is not this
  Plan's work is marked `outside_plan` in Progress and the call repeated.
- *Export.* On approval and on close, a closing forced by a disband included, banto writes
  `<data dir>/plans/<brigade>-<number>.md`, overwriting it. It holds the title, the brigade,
  the state (for a closed Plan, the result and who closed it), the request, the version in
  force (marked as approved by the operator, by the operator in crit, by the Director
  reporting the operator's words, or released by the Planner, with a note when a
  newer draft was never approved) or, when none was ever approved, the latest draft marked as
  one, and, at the end, Progress (the stage and the tasks, with "Outside the Plan:" for the
  marked ones while a version was in force). The `plans/` directory is never swept and is
  not deleted with a brigade, so the export stays after a disband, in banto's own
  directory, never the repository. The Planner's request and prompt files are working files,
  swept like a Goinkyo's request (**Working files of ended members.** in "MCP mediation server"). A failed export is a
  status line and never undoes the approval or the close: "Plan N version V approved —
  exported to <path>" or "…; its export failed: …"; "Plan N closed (result) — exported to
  <path>" or "…; its export failed: …"; a disband writes no line unless the export failed
  ("Plan N was closed with the brigade, but its export failed: …"). The answer
  to `close_planner` says whether the export was written.

**What a Planner and its Director are told.**
- *The Director.* A Director whose template is not empty gets a short Planner paragraph after
  its template and the consultation paragraph, varying with `planner`. `auto` says to open a
  Planner only when both hold: the work spans several errands or commits, and what to build,
  how far or when it is done is not settled in the operator's words; it names what is not
  for a Planner (one more of a kind, a repair, a mechanical edit, an investigation, one
  errand), says the operator's word overrides either way, and asks for a one-line reason when
  a borderline case is done without one. `off` says only when asked. It is short because
  Codex keeps a hook's context over about 10,000 bytes as a truncated preview that can never
  be matched again, and a test holds the longest consultation level's Codex Director briefing
  with nine peers under 9,900 bytes. For the same reason how to use the Plan tools and what
  to send the Planner (an answer to a check it asked for, an amendment, a review finding,
  batched, never status) is in the tool descriptions and the approval message, and "build
  only from what `read_plan` shows in force" is in that tool's description, not the briefing.
- *The consultation paragraph at `design`.* An approved shape is settled at that level even
  without a consultation, and a Plan is the exception, because the Planner wrote it and
  nobody reviewed it. Whether a Plan goes to the Goinkyo before the first errand that builds
  it is said by the approval message, per level, which the paragraph points at; at
  `design` and `decisions` the first-draft message has already asked for that review
  while the operator reads, and the approval message then says not to send it again.
- *The first-draft message* is written when the Planner saves a Plan's first draft, in the
  same step as the draft, and only at `design` and `decisions` (and so only when the Plan
  has a Director): at `off` and `disputes`, and when `goinkyo_consult` is empty, a review
  waits for the operator to ask, which the approval message says, so there is nothing to
  tell the Director before then. `goinkyo_consult` is read by the `_mcp` process that
  serves the Planner, as the UI process reads it for the approval message. It says that the
  Planner wrote the first draft of Plan N, version V, that it is not approved and nothing
  is built from it, and by level: at `design` the Director, who cannot read the draft
  before the approval, judges from the request it filed with `open_planner` (`request` and
  `known`) whether the work calls for a lasting change, as the consultation paragraph
  defines one, and sends the draft to the Goinkyo with kind `design` now if it does; if it
  cannot tell it waits, and the approval message asks again with the approved version in
  front of it; at `decisions` it sends it now. The
  Goinkyo reads the draft with `read_plan` (the Planner and the Goinkyo are given a pending
  draft's body, no other member), so the request names the version, and the findings are
  asked to name the version they read, because the Planner may write a newer draft while
  the review is out. Findings that change what the draft says go to the Planner with
  `send_to_peer`, naming that version; the Planner asks the operator about any that need
  them in its own pane, which is where the operator is until they approve, so the Director
  puts no `request_decision` to them for it. The Director does not wait for the key: the
  operator may approve at any time, and from then on the approval message's rules hold.
  When a consultation is already open the draft cannot be sent now, and the review comes
  after the approval. The Planner's reply to `write_plan` says the Director was told, and
  that findings come through it, name their version and are asked about with the operator
  in the Planner's pane until they approve, only when it was told. Later
  drafts before the first approval tell no one, so the Director sends the same Plan for
  review once.
- *The approval message* is written when the operator approves, in the same step (**The
  Plan.**), and costs the briefing nothing. It tells the Director to call `read_plan`, copy
  the Plan's tasks into Progress under the Plan's ids, set `outside_plan` only on a task that
  is not this Plan's work, start no work outside the Plan on its own initiative, and carry
  the Plan out as its own (the order, who does what, how many errands, the steps the operator
  must do by hand, when to ask a question that can wait: none of it goes to the Planner). It
  then says
  what the operator decides (scope, completion conditions, and a choice the Plan says is
  theirs), that from now on the Director is the operator's window, that such a change needs
  the operator's words (given already, or in answer to a `request_decision` that contains the
  change itself) and only the work that depends on it waits, that a change which leaves those
  alone goes to the Planner in one message, that a task still open from before which the Plan
  should cover but does not name is not the Director's to adopt (an amendment, with the
  operator's words), that the Planner writes the change with those words at the head of its
  summary and releases it with no key unless the operator said they will read it first (the
  Director passes that on), and that when the Director sends the Planner the operator's words
  it says so in its answer to the operator in that turn. It ends with a review step that
  depends on `goinkyo_consult`, which the UI process knows (and a sentence that a review
  already sent for a draft before the approval (the approved version or an earlier one) is
  not sent again: its findings still come, each naming the version it read, to be checked
  against the approved version before they are passed on): at `off` and `disputes`, and
  when empty, the Plan goes to the Goinkyo only if the operator asks, and
  if it does nothing is built before the answer; at `design` it goes, with kind `design`,
  before the first errand that builds it if it contains a lasting change, and otherwise no
  review is needed; at `decisions` it always goes, with kind `design`, before the first
  errand. At every level, while a review is out nothing is built, its findings that leave
  the operator's things alone but change what the Plan says go to the Planner with
  `send_to_peer` and to Progress, those touching the operator's things (scope, completion
  conditions, a choice the Plan says is theirs) go to the operator with `request_decision`
  first and to the Planner with their answer, and one that changes only how the work is
  carried out the Director acts on itself. The release
  message says that the Planner released version V, with its summary; that this is not a new
  approval; that it starts no review; that a summary opening with the operator's words is a
  change to what is theirs which they already said yes to, to be checked against what they
  wrote in the Director's pane or answered to `request_decision`, with a record in Progress
  that the version came in force on them (or, if the words are not theirs, a `request_decision`
  asking whether to keep it), that words the summary says were written in the Planner's pane
  are recorded as given there and not asked for again, and that any other release leaves what
  is theirs alone; to call `read_plan`; and that a review already out still blocks the build.
- *The Planner.* The default `planner_prompt` is written in English whatever the operator
  speaks, and tells the Planner to answer in the operator's language. It asks for a Plan
  that holds the specification, the tasks as headings with ids T1, T2 and so on (each small
  enough for one Worker's errand, in the order they can be done, with what each depends
  on) and the completion conditions, and says the Planner changes nothing, that it asks the
  Director with `send_to_peer` only for what needs more than reading, batched, and that it
  cannot reach the Workers. The Plan starts with a section for the operator that fits one
  screen (about 1,500 characters: what is true when the work is done, what is left out and
  why, the work only the operator can do, what is not yet known and how it will be settled),
  and the rest follows the work, without what a Worker could learn from the code. The
  default text says that the Plan covers the whole request, that a cut needs the operator's
  agreement first and is for one of three reasons (the operator said so; the brigade cannot
  do the work, and the Plan says who will; the work depends on a result after a wait the
  brigade cannot shorten), that size and the role or component touched are not reasons, that
  work only the operator can do is a task marked in its heading, that an unknown is written
  as what is unknown, which task settles it and what the Plan does for each result (the
  Director takes a written branch without coming back, and an unknown that decides most of the
  Plan is measured by the Director before the Planner writes), and that a task ending in a
  wait the brigade cannot shorten says where the Plan's part ends. Nothing but the bounds of
  **The Plan.** refuses a long Plan, and no length is set beyond the operator's section. The
  paragraph banto adds, which survives a rewritten `planner_prompt`, holds: the request
  file's path with forward slashes; the first-turn rule (**A Planner's launch.**); `write_plan` once per
  version, with nothing in force until the operator approves one with `A` on the reading
  screen (the Planner is not told when, the Director is); that the scope, the completion
  conditions and any choice the Plan says is theirs are the operator's; `release_plan`, after
  the first approval and with no key, for a change that leaves those alone and for one the
  operator already said in words (a summary that opens with them and says where they said
  them, naming the pane by whose it is, and only the change they named), what counts as
  their words (what they wrote in the Director's pane, in answer to a `request_decision` or
  in the Planner's pane; never another member's report that they agreed, and never a yes
  before the question), asking the Director to put the question with `request_decision`
  when they have not said it, and the three cases that need the key; that work already
  under way that the request covers is a task of the Plan (written with the rest, saying
  that it began before the Plan and what done means for it; its state is Progress's and not
  written into the Plan; never listed as out of scope because someone is already doing
  it); that before the first approval the Planner asks the operator, who is in its pane,
  when unsure whether work belongs, and after it asks the Director; that adopting work
  after approval changes what done means and so is released on the operator's words like
  any such change, its summary saying exactly what was added; and that `send_to_peer`
  reaches the Director only and is for what only the Director can answer or must know
  (including a question for the operator after approval), never a report of progress to
  the operator. A Claude Planner's first turn says its banto tools are not connected and to read the file with `Read`; a Codex
  Planner's says they may not be connected yet.
