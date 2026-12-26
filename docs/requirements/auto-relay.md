# Auto-relay

A Director↔Worker exchange pulls each message's text through MCP. With the
relay in `auto`, unread mail can wake an idle recipient for a turn over its
whole context. Claude is woken by an asyncRewake hook and Codex through
`codex queue`; neither wake types into a pane. The relay observes every hosted
brigade pane, including off-stage panes. It requires consecutive idle samples,
observes a cooldown and an attempt cap, and holds a wake while its first-turn
watch is active. A key or a paste the operator sends into a pane does not hold a
wake by itself. A wake can fail or be held, so a send is not proof
that the recipient read the message. The busy Worker's interrupt is described
under "Interrupting a Worker's turn" below. An agy member is woken only while its
turn is held in a hook: a Director's `Stop` ("Waking an agy Director" below), a Worker's
`PostInvocation` or `Stop` ("Waking an agy Worker" below). Otherwise the shell's
sample of an agy pane is unknown and the relay skips it, and mail waiting for one that
has finished a turn is left to the operator, whom its tile tells (`waiting`, with one ring per new bundle; "The emporium: hosted
panes", **Attention**).

## Waking an agy Director

A Stop with fullyIdle set to false answers `{}` without waiting, continuing or
marking mail. A missing or non-boolean fullyIdle is treated as true.

A line typed into an agy turn that is running is queued, and does not start a new turn (observed:
"A Stop hook that waits" in the agy observation document), so an agy Director cannot be woken from outside
while its turn is open. It is woken from inside: its Stop hook does not return. When a turn ends with no unread mail, the Brigade has another
member that can report (a Worker, a Goinkyo or a Planner) and the hook's stdin
`executionNum` is below 10, the hook arms a hold in the store (`brigade_members.hold_generation`,
set to the new `wake_waiter` generation) and polls `poll_wake`, as a Claude `check_messages`
waiter does. Unread mail turns into `{"decision":"continue","reason":<the relay's nudge line>}`,
which agy runs as a new turn within 0.3 s; the agent then calls `check_messages`.

The relay's rules are unchanged. One reading is added, and it lives in one place
(`pane_report`, which every reading of a pane's state goes through, beside the notice's
`agy_director_notice`): an agy Director whose hold
is armed in the newest generation **and** whose pane reports `working` is idle and
wakeable, so the wake follows Claude's path (`IssueWake`, receipt, a hold of 10 s). Working
alone is not idle, and an armed mark under a report that is no longer `working` is not
a wait. The tile reads `idle` only on both.

A hold ends, and the waiter answers `{}`, when its generation is no longer the newest.
The generation is advanced by the same conversation's `PreInvocation` (written only when a
hold is armed), by the UI, and by the waiter itself just before it answers. The UI ends
the hold when the armed pane no longer reports `working` or is gone, when the relay is
manual, when the Brigade is closing, when the Director's pane exits, and when the
operator's Enter is forwarded to the armed pane (a plain Enter submits; Shift+Enter and
other keys do not). **The Brigade going quiet does not end it.** Mail can still come
after the team has settled (the operator approving a Plan, a reply that took its time),
and only a held Director is woken by it: one whose hold ended on the quiet read such mail
only when the operator typed a line, while its tile said `waiting` (measured 2026-12-20,
agy 1.6.1, Windows and macOS; `docs/notes/agy-director-hold-2026-12-20.md`; the Linux hold is in `docs/requirements/agy-data-sources-observed-linux-2026-12-20.md`, "A hook that waits"). A held Director reads idle, so the quiet bell rings on the
stretch all the same, once.
The last resort is the waiter's own deadline, measured on a clock from the hook's start
and set a minute short of the Stop hook's `timeout` in the plugin (`STOP_TIMEOUT_SECS`); there is no check on the parent
process and no detection of Esc, because the generation rules make what an Esc leaves
harmless. On Windows an Esc (and a `timeout`) leaves the hook child running until agy
exits; on macOS both kill the hook's whole process group with SIGKILL (no trap runs), so
no waiter is left and the armed mark is, and a `kill -9` of agy leaves a live orphan
(`agy-data-sources-observed-macos-2026-12-10.md`, "A Stop hook that waits"); on Linux the same two kill the group exactly as on macOS and `kill -9` leaves the same orphan (`docs/requirements/agy-data-sources-observed-linux-2026-12-20.md`, "A hook that waits"; one more difference: a child that left the group with `setsid` survives both). After any end (deadline, Esc, the cap of
10, manual relay) the Director falls back to the notice above. A stale armed mark left by
a crash is cleared when the Director's pane is next spawned.

The bounds, as the operator meets them: a Director is woken at most 10 times for each line
the operator types (agy's cap on continuing one turn), and one wait lasts at most 24 hours.

*Esc and Ctrl+C in a waiting Director.* Either cancels the turn the hook holds, so the
wait is gone: mail does not wake the Director until the operator types a line. The tile
says `no turn` (the reading of "A resumed Worker has no open turn" below), the one place
that tells the operator, since banto does not see the key; the same mark stands from the
Director's opening or resume until the operator's first line, which is so. agy's Ctrl+C
does not clear the draft, at the ordinary input or in a wait; agy exits on the second
press at the ordinary input and on the third in a wait, the first in a wait being the one
that cancels; and a Director that exits closes its Brigade (measured 2026-12-20, agy 1.6.1,
in banto's pane, Windows and macOS; how many Ctrl+C presses agy takes to clear the draft and to exit was not counted on Linux; `docs/notes/agy-director-hold-2026-12-20.md`).

## Waking an agy Worker

The fact "this machine can start an agy Worker" (`agy_support_here().worker`) is true on
Windows, macOS and Linux. An
agy Worker is woken the way a Director is, by a hook that does not return, with two
differences. agy cuts a `Stop` hook's continuations
at 10 per turn and no setting moves that (measured on 1.5.27, and not shown to differ on
1.5.30, "Further observations (2026-12-13)" in the agy observation document), so a
Director's wait is bounded by it. A Worker's work arrives all day, so the wait is moved
to `PostInvocation`, which agy calls after every model call and whose `force_continue`
passed 200 consecutive times and whose hold lasted 31 minutes without a disconnect
(both measured once, on Windows with agy 1.5.30; on macOS, with agy 1.5.32 and a stand-in
hook, 18 consecutive `force_continue` and a hold of 600 s, and with banto's own hook one
turn with 21 `SYSTEM_MESSAGE` rows, background-task reports among them, in `agy-data-sources-observed-macos-2026-12-10.md`,
"An agy Worker's hooks on macOS": the longer hold and the 200 were not repeated there; on Linux the hold and the wake ran in the E2E scenarios against a stand-in for the model, one turn each, and neither the length of a hold nor the 200 was tried: `agy-data-sources-observed-linux-2026-12-20.md`, "banto's own scenarios on Linux").
**`Stop` guarantees, `PostInvocation`
extends:** a Worker is held in `PostInvocation` while it is idle in the sense below; the
`Stop` hook stays as the back-stop for the turns that cannot be held there. A Director
stays on `Stop` alone.

*Who answers.* `banto _agy_hook` answers a Worker only for its own root conversation
(`conversationId == rootConversationId`; a sub-agent's hook gets `{}`). The first such hook
of a launch binds `(BANTO_AGY_LAUNCHED_AT_MS, conversationId)` in the store, once per
launch, monotonically: a hook whose launch time is older than the stored one binds
nothing, writes no mark and answers `{}` (the old and the new launch of a restart
overlapping, say). That binding is the only source of a Worker's
conversation id; the UI reads it on its tick and gives it to the pane ("Brigade,
Director and Worker cells").

*`PostInvocation`, decided in this order, the first that applies:*
1. The hook is not the member's root conversation, or the launch is not the bound one:
   `{}`.
2. The answer just given has neither a `tool_calls` nor a `content` key (agy retries
   an empty output), or has a non-empty `tool_calls` and every line of the transcript
   passed the scan: `{}` (the turn is going on; nothing to hold, and nothing to nudge).
   The two are judged at different points, which "The order of the judgement" below
   gives: with a non-empty `tool_calls` and an unknown row earlier, the judgement is
   not idle, and unread mail is nudged (step 3).
3. Mail is unread past the Worker's own mark (`HookMarks::nudged_id`): the mark is
   written first, then `terminationBehavior: force_continue` with `injectSteps` of one
   `systemMessage`, `RELAY_NUDGE_LINE`. A mark that cannot be written answers `{}`.
4. The evidence below says the Worker is idle: hold.
5. Anything else: `{}`.

*The evidence of idleness* (`banto_core::agy_idle::decide`, a pure function of a
snapshot that `banto_io::agy_idle` reads at the two paths on the hook's stdin; "Appendix A"
of `docs/DISCIPLINE.md` lists the reads). All three hold:
1. The transcript's last line is a `PLANNER_RESPONSE` that is not one of the two
   turn-goes-on shapes below: its `tool_calls` is absent or an empty array (`null` or
   anything but an array is not idle), and at least one of the keys `tool_calls` and
   `content` is there.
2. `messages/undelivered/` is empty, and every `messages/<id>.json` is `true` in
   `read.json`.
3. Every `GENERIC` step with `status: "RUNNING"` (step N) has a message whose `sender`
   is `<conversation>/task-N` (a `step_index` that does not read as an unsigned integer
   is not idle), and every entry of `subagents/` has a message from its
   `conversationId`.

*The order of the judgement* (`decide`), which decides what a row before the last one can
change:
1. A transcript that cannot be read: not idle.
2. The last line is JSON and a `PLANNER_RESPONSE` with neither a `tool_calls` nor a
   `content` key: **the turn goes on** (`Decision::TurnContinues`), whatever the lines
   before it hold, an unknown row or a broken line included. This is first on purpose:
   the answer to it is `{}`, which holds nothing, and a not-idle reading would instead
   nudge unread mail in front of agy's retry. The keys decide, not the values: an empty
   `content` was not measured, and a `tool_calls: []` with no `content` is not this case
   because the key is there: it goes on to the checks below, and is idle only if they
   pass (an unfinished `RUNNING` step, say, still makes it not idle: "unfinished task").
3. Every line is read, and any line that is not JSON, any record type or status below
   that is not known, and any `PLANNER_RESPONSE` whose `tool_calls` is not an array
   (`null` included) is not idle. A last line that is not a `PLANNER_RESPONSE` is not a
   final response.
4. A last `PLANNER_RESPONSE` with a non-empty `tool_calls` array: the turn goes on
   (`Decision::ToolCallTurn`). This comes after step 3, so a transcript with an unknown
   row is not idle even when its last response has tool calls, and with mail unread it
   gets the nudge. It is the order Windows has always had, and is left as it was.
5. The messages, the `RUNNING` steps and the sub-agents, as listed above.

What was measured, and where. The empty response was seen three times, all on macOS
with agy; each was followed by an `ERROR_MESSAGE` row with `status: "DONE"` and a new
model call. For none of the three is the agy version settled (one ran on 1.5.30 or
1.5.32; by the dates of the other two it is unchecked), and for none is it known whether
agy fires a `PostInvocation` straight after an empty response: the rule costs nothing if
it does not. On Windows no empty response has
been seen. An `ERROR_MESSAGE` row has been seen on Windows from another cause (a message
a hook injected), which is not the retry; what is unchecked there is the retry's
sequence, and whether that row has `status: "DONE"`.

An absent directory reads as no messages. A file that cannot be read, a line that is not
JSON, a record type or a status this code does not know: not idle (the tests of the pure
judgement pin each of these). Three values are known that are not among the ordinary ones,
measured on macOS and not on Windows (the first two with agy 1.5.32; the agy version of the
`ERROR_MESSAGE` rows is not settled, as above): a `GENERIC` step with
`status: "CANCELED"` (an Esc while a tool ran) or `"ERROR"` (an MCP tool answered with an
error) counts as finished, like `DONE`, and a record of type `ERROR_MESSAGE` with
`status: "DONE"` (agy retrying an empty model output; all three seen had it) is read as
neither input nor response, like `USER_INPUT` and `SYSTEM_MESSAGE`; as the last line it
is not a final response. An `ERROR_MESSAGE` with any other status stays unknown. They are known because the
conversation went on after each, with no message waited for to say the step had ended; one
unknown row anywhere in the transcript is not idle for the rest of the conversation, since
every line is read, except while the last line is an empty response, which is judged
before the lines are read and says the turn goes on. So a change in agy's private files costs a Worker its
`PostInvocation` hold and lands it in the `Stop` path below, which holds, nudges and
notifies within agy's limit of 10; it does not turn into a silent stop.

*How the hold ends, and what is written* (polled every 250 ms, `WAIT_POLL_MS`; the
waiter's clock is the same as a Director's, ending a minute short of the hook's
`timeout` of 86 400 s). Three forms:
- **(a) Woken by mail:** unread mail past the mark, found by `poll_agy_worker_wake`,
  the Worker's form of the `poll_wake` a Director's waiter and the Claude waiter use: the
  hold is ended, the mark written, and the answer is `force_continue` with the line. If the mark cannot be written the hold ends as in (c).
- **(b) agy's own message arrived:** an `undelivered/` file appeared, or a message not
  yet in `read.json` (a sub-agent or background command reported). The hold ends with
  `{}` and **no** mark: agy continues the turn by itself, and the next
  `PostInvocation` judges again.
- **(c) Ended from outside:** the operator's Enter in the pane (the UI forwards it and ends
  the hold it saw, `EndAgyWorkerHold`), an Esc (banto does not detect it: on macOS agy kills
  the hook's process group with `SIGKILL`, as it does a `Stop` hook's, so the hook never
  answers, and `release_stale_holds` ends the hold on the first tick where the pane no
  longer reports `working`), a manual relay, the pane closing, a newer generation, the
  deadline, a failing store. Where the hook answers, the answer is `{}`; either way the
  member gets the **no-recatch mark** (`agy_no_recatch`). After an Enter, the `Stop` that
  follows about 0.2 s later (measured) reads the mark and answers `{}`, so the thing that
  ended the hold is not undone by the back-stop. After an Esc on macOS neither `Stop` nor
  `PostInvocation` was called again (measured), so the mark was read by no hook; what keeps
  mail from waking the Worker then is that no hold is up, not the mark. The next
  `PreInvocation` clears the mark (and the stop reason below), because a model call is a
  new turn.

*`Stop`, the back-stop.* A `Stop` with `fullyIdle: false` is `{}`. The mark above, too.
Otherwise:
- Unread mail past the member's own `Stop` mark (`stop_nudged_id`, separate from the
  `PostInvocation` one) and `executionNum` below 10: `continue` with the line, once per
  bundle.
- `terminationReason` is read. `NO_TOOL_CALL` (or none) is a normal end. Any other word,
  on a `Stop` that is not `fullyIdle: false` and not under the mark, is recorded for the
  member (`agy_stop_reason`) and carried in the notices below; such a turn is continued
  at most once, at `executionNum == 0`, and only for mail.
- A normal end with no unread mail and `executionNum` below 10 holds at `Stop`, as a
  Director does, without the idleness evidence (it has no use after a turn that is over).
- From the 10th continuation on, `{}`.

*Notices (member-general).* What was written for a Director ("Waking an agy Director")
holds for every agy member, and the Worker's cases follow the same reading
(`EmporiumState::agy_notice`, `agy_waits`, `mail_pending`, `quiescence_of`):
- A held Worker whose pane reports `working` reads `idle` and is wakeable (the relay's
  `IssueWake` path, receipt, a hold of 10 s). A Worker with no hold that has ended a turn
  with mail unread reads `waiting`, one ring per bundle, and a Worker whose last turn
  ended abnormally (a recorded `terminationReason` other than a normal one) reads
  `waiting` too, with a fixed notice, `STOP_NOTICE`, in the place of a bundle.
- A held agy Worker counts as quiet for the brigade's quiet bell. A Worker with unread mail
  that nothing will deliver is not counted as pending mail, because the notice has told
  the operator.
- **No hold is ended by the quiet rule**, a Worker's or a Director's. A Worker's hold is
  ended only by (a)–(c), a Director's only by the ends in "Waking an agy Director".

*A resumed Worker has no open turn.* A resume has no `-i` and sends nothing, so no turn
starts and no hook is held: the Worker is not waiting for
anything, and mail to it waits until a line is typed into the pane. The UI says so, from the
pane's own report, in one place (`EmporiumState::agy_no_open_turn`, written to the
store by `Store::set_agy_turn_open` so the processes that cannot see the pane can read
it): the tile's `no turn` mark, `brigade_status`
(`no open turn — type a line in its pane or replace it`, with the recorded abnormal reason
when there is one), the note on a Director's `send_to_peer` reply, and
`interrupt_worker`'s answer below. The operator types one line into the pane, or the
Director replaces the Worker; it is needed once per banto restart for every resumed Worker.
An agy Director's tile takes the same `no turn` mark from the same reading; its
`brigade_status` line is its own (`waiting for the operator — mail will not be read until a
line is typed in its pane`).
A pane that has said nothing yet is not read as having no
turn. An Esc leaves the same state: the one that ends a hold (c), one while a tool or a
background task ran, so that a task's own message waits for the typed line as well, and so
does an empty Enter in a waiting pane (measured on macOS, agy 1.5.32). None of them is
woken by the next mail: that is the residual stall below, shown in the places above.

*`interrupt_worker` for an agy Worker.* agy has no gate: the text goes as ordinary mail
and is told to the Worker before its next model call (the `PreInvocation` line), or wakes
it if it is held. The UI's word, in `judge_interrupt`'s order, comes after `codex`:
`agy`, or `agy-no-turn` when the Worker has no open turn, which the tool says as a result
("nothing is interrupted: it has no open turn, so nothing can start it from here"). Both
words are stored (`InterruptOutcome::Agy`, `AgyNoTurn`; `agy`, `agy-no-turn`) and
`brigade_status` prints them; the operator's status line says, for an unread one,
`agy has no gate, so it hears it before its next model call` or `it has no open turn and
reads it when a line is typed in its pane`.

*The residual stall, as specified.* A Worker can end up outside every hold (the
evidence read "not idle" and the 10 `Stop` continuations are spent, a hold was ended from
outside by an Esc or an empty Enter, the turn ended abnormally). Mail does not wake it
then, and nothing pretends it does: the bound is that the state is shown, never silent, in all four places
above, and that the Worker is woken by the next mail addressed to it for as long as a hold
is up. A Worker that is not held is waiting for the operator's line or for a replacement.

## Waking an agy Goinkyo and an agy Planner

On Windows, macOS and Linux an agy Goinkyo and an agy Planner (`AgySupport.goinkyo` and `.planner`,
"agy as a Goinkyo and a Planner (Windows, macOS, Linux)" in "The `agents` setting") are held and woken as a Worker is
(`BrigadeRole::waits_in_agy_hook`): the same `PostInvocation` hold, the same evidence of
idleness, the same `Stop` back-stop, and the same binding of the conversation by the first
root hook of the launch. Only the Director is not held this way. Where they differ from a
Worker:
- *Binding.* A Goinkyo or Planner row has a floor, its creation time
  (`agy_bound_launched_at_ms`): a hook of an earlier launch binds nothing. It has one
  launch and one 15-second notice from the first-turn watch; the watch never hangs it up and
  never creates it again.
- *No open turn.* After a banto restart or an Esc nothing wakes the member until a line is
  typed into its pane (one line per restart). Each place that says so uses the role's
  own sentence: a Goinkyo `type a line in its pane, or dismiss and consult again`, a Planner
  `type a line in its pane` (never "replace"), a Worker `type a line in its pane or replace
  it`. The tile, `brigade_status` and the note a Director's `send_to_peer` returns carry
  it; a live member never reads `not running`.
- *crit's comments.* When the operator finishes a crit review with comments while the
  Planner has no open turn, the status line says the comments wait for input in the
  Planner's pane and that a typed line makes it read them. **That sentence is covered by an
  engine unit test only; no crit review was run for it.**

Measured on Windows 11 with agy 1.6.0 (`agy-data-sources-observed-2026-12-08.md`, "An agy
Goinkyo and an agy Planner"); on macOS with agy 1.6.1, against a stand-in for the model and
once signed in with a real model (`agy-data-sources-observed-macos-2026-12-10.md`, "An agy
Goinkyo and an agy Planner"); on Linux with agy 1.6.1 against a stand-in for the model only, on a GitHub
runner and on WSL2, never signed in (`agy-data-sources-observed-linux-2026-12-20.md`, "banto's own
scenarios on Linux").

## Waking a Claude member

Under automatic relay, every Claude member gets SessionStart, UserPromptSubmit
and Stop hooks and a PostToolUse hook limited to `mcp__banto__check_messages`.
Each starts the
same `_wake` waiter with a hook timeout of 2,073,600 s (24 days); a Worker also
gets the interrupt gate. Manual relay adds no settings file. The waiter opens only
the current schema of banto's database and never an agent home. Each new waiter supersedes the old
one. The UI issues a wake by incrementing the member's counter; the waiter polls
in immediate transactions, consumes all issued wakes together, and exits 2 with
the fixed check-messages instruction on stderr only when mail remains unread.
An issue made before a waiter starts remains available for it. A consumed wake
with no unread mail is silent.

A turn can end without `Stop` (Esc, an API error, Esc on a permission dialog, a
compaction that is interrupted or fails for good), and one a wake started can end
so before the member reads its mail, with the waiter that started it gone. The
UserPromptSubmit hook runs first in every such turn, a woken one included, so its
waiter is there for the next issue. It also takes a wake still held when the
operator types a line, and Claude then says the instruction during that turn, or
in a turn after it. Taking that older issue is meant: were it left to a later
waiter, a hold would outlast a typed turn cut by Esc, while no turn that finds
nothing was seen from taking it (Claude Code 2.1.358 on Linux, against a stand-in
model).

Claude ends the hook at its timeout and says nothing about it: on Unix with
`SIGTERM`; on Windows by killing the process and its children, which leaves exit
code 1 (measured with Claude Code 2.1.357). An idle member starts no new waiter, so mail that comes later wakes nobody until
the member takes a turn. The timeout is therefore long, and stays under 2^31 ms
(2,147,483 s), above which nobody has shown the timer is honoured. Measured with
Claude Code 2.1.358 on Linux: 2,073,600 was accepted and the waiter was alive
after 93 s; it was not watched to its end.

A store error does not end a wait: a failed poll is tried again every 5 s, for as
long as the hook runs. A waiter that is signalled after it took a wake and before
it said so gives the wake back for the next waiter, unless a later waiter or issue
is already there, and records `signalled`: Claude wakes for nothing it would still
print. A waiter that cannot wait at all (no usable database path,
a database that does not open in three tries or is of another schema, arming that
fails three times running) writes one line on stderr and exits 1, never 2. Claude shows that
to the operator as a failed hook, at each turn end and each prompt; the line was not seen to reach
the model (Claude Code 2.1.358 on Linux, against a stand-in model).

**The record.** `<data dir>/logs/wake.log`, always on, one line per write,
rotated at 4 MiB to `wake.log.1`. It takes no message text; the only free text is
a store error's own, cut to 200 characters. A waiter writes `armed` (brigade,
member, generation, pid, and the event name, source and session id from the
hook's input, which it waits half a second for at most), `poll_error` at its first
failed poll, and one line at each end it can still execute: `delivered`,
`superseded`, `member_gone`, `gave_up` with the error, `signalled` (Unix
`SIGTERM`; it then dies of the signal as before) or `panicked`. An `armed` line
with no end does not show an outright kill: `SIGINT` and `SIGHUP` are not watched
and end a waiter the same way, as does ending a process on Windows. The UI writes `issued` (with the attempt), `issue_failed`,
`received`, `read` (the mail was read while its wake was still out), `held` (with
its cause) and `attempts_used_up`, for Codex members' wakes too. A failed write to the record changes nothing else. The waiter is given
the directory by its hook's `--log-dir` and writes there under the same rule as
for the database: never inside an agent's home.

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

**Mail that nothing is going to deliver.** Under automatic relay banto says so for
as long as it lasts, of any member with a pane, Claude, Codex or agy, however it
came about: the member is not busy, has unread mail, no wake is out, and either
the wake is held, the attempts are used up and the mail has lain so for 10 s, or
it has lain so for 90 s. It
is defined by that complement and not by a list of causes, and banto does not
look for the waiter's process or reopen the pane. A member still owed its first
turn is not counted, nor an agy member with no held turn (its tile says `no turn`),
and no member within 30 s of its pane's start, while a resumed agent may not have
armed its waiter yet. The member's tile says `unread mail`, `brigade_status` says
it on the member's line, and `send_to_peer` says it of an earlier message in its
answer to a sender. It goes when the member reads its mail, turns busy or waits at
a dialog, is opened again, or its pane ends. A new message starts the attempts
over, and so takes down a mark that stood only for them. The quiet bell is unchanged and still
rings with such mail lying there: the brigade has stopped, and the operator is the
one who can start it. The UI keeps the mark in `ui_prefs` for the MCP servers and
drops every one when it starts. A second UI on the same database is refused,
except where that could not be checked; there the first's marks go until they
next change. `wake.log` has `unread_mail_marked` and
`unread_mail_cleared`.

When a known Codex pane has enabled Win32 input mode (`CSI ? 9001 h`), banto
forwards Shift+Enter and Ctrl+J as Win32 key press and release records. A key
whose bytes would end inside an escape sequence goes the same way: a lone ESC
(Esc, Ctrl+[) as Esc's records, and Alt with Backspace, `[`, `]`, `O`, `P`, `X`,
`^` or `_` as that key's records. The pane's own mode is tracked
until `CSI ? 9001 l`; this is not inferred from another pane. The spawn event
records the launched agent even before a new session is indexed. Its agent field
is optional for older replays; an unconflicted session row or member fact can
also establish identity. Conflicting known identities disable this encoding.

When a known agy pane has enabled Win32 input mode, banto writes each character
from U+0080 up, typed or pasted, as a Win32 key press carrying each of its UTF-16
units and a release carrying none. ASCII, CR and the bracketed-paste markers stay
bytes; Alt or Ctrl with such a character is dropped. The lone ESC and the Alt keys
above go as records in such a pane too. Its mode and identity are tracked the way
a Codex pane's are. Written as UTF-8, ✗ × ・ — ⛰️ 🍎 € → ① never reached agy 1.6.1
on Windows, typed into banto or written straight to agy's ConPTY: ConPTY turns
them into Alt codes, whose character comes only with the release of Alt, and agy
reads the characters of key presses only. é あ 漢 ü did reach it.

Without that mode, for other panes, and for every other key, the existing key
encoding applies. In particular, the legacy Shift+Enter encoding is a line feed.

The lone ESC and the Alt keys are in the list because of ConPTY. Once a pane's
ConPTY has read one Win32 record, it holds any write that ends inside an escape
sequence until the next write completes it. Shift+Enter and Ctrl+J were the
first such records a Codex pane saw, and an agy pane sees one with its first
character from U+0080 up. After the first of them, a bare ESC waited
in the pane until the next key, and that key then arrived with Alt. With Codex
0.178.0 on Windows (2026-12-19), Esc closed Codex's command popup in 250 ms
before a Shift+Enter, and had not closed it 1.5 s after one. Alt+Backspace was
lost the same way, and after Alt with `]`, `P`, `X`, `^` or `_`, the two keys
written next did not arrive either. The Alt keys' records carry no records for
Alt itself, and no virtual-key code except Backspace's, since banto has no
keyboard layout to take one from. crossterm and ultraviolet read the same key
from them as from the bytes, and Codex deleted a word on Alt+Backspace the same
way before and after a Shift+Enter. In agy 1.6.1 on a GitHub Windows runner,
once the characters had gone as records, Esc written as a byte left agy's command
popup open and Alt+Backspace written as bytes deleted nothing; as records, both
worked before and after the characters.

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

Everywhere banto shows text someone else wrote (a brigade's or a member's name, a
session title, the first line of a message, the names in the quit question, the
nudge's prompt, the list's titles and paths, dialog text, a Plan's or Progress's
text, a decision's question on the reading screen), any run of zero-width
characters, such as combining marks, is cut to eight, whether or not the text needed
shortening: a zero-width character costs no column, so a width limit alone does not
stop an unbounded run. Real text stacks two or three. Not covered: a line that reaches
the screen by a route that uses none of the cleaning and cutting helpers (the routes
have not all been enumerated), and a string cut in the middle of a cluster from the
left, which can still begin with marks whose letter was cut off.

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

A Codex turn that began before the pane's process was spawned reads as ended, so a
member whose turn was cut off by a restart is woken like an idle one
(codex-data-sources-observed-2026-07-26.md, "A turn cut off by the process's death").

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
exited; neither is measured. A thread whose turn was cut off by its process's death
does not stop the wake: a queued message reached it and started a turn (measured
2026-12-01; codex-data-sources-observed-2026-07-26.md, "A turn cut off by the
process's death").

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
ran to its end and cost tokens and time. The design: the Director does the stopping, as an
MCP tool; the operator stops a Worker with Ctrl+C in its pane; banto adds no mechanism to
keep the operator's input out of this; and banto types no keystroke into a pane for it.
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

*What the gate decides* (`gate_decision` in `crates/banto/src/mcp/brigade.rs`; each rule is pinned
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
4. banto's Brigade tools (`mcp__banto__*`) are always let through: reading the mail is how
   the refusals end, and nothing else is on an allowlist. The shared memory's tools, on the
   same server, are refused like any other call.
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
`codex`, `agy`, `agy-no-turn` or `armed`; it can see what is hosted and the configuration, which the Worker's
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
- `agy` — an agy Worker has no gate; the message is ordinary mail, told to it before
  its next model call or waking it if it is held ("Waking an agy Worker").
- `agy-no-turn` — an agy Worker whose pane has no open turn: nothing can start it from
  outside, so the message is ordinary mail that waits until a line is typed in the pane
  (or the Director replaces the Worker). Chosen over `agy` whenever the pane's own
  report says so.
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
reasons are in `crates/banto/src/mcp/brigade.rs`, in three forms (the main agent's, a subagent's,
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
The same was measured on Codex 0.173.0 on 2026-12-02 (Windows, through `ptydrv`, one run
each, one `0x1b` written once): with the reply streaming, and again with a shell command
running (a 40 s sleep, Esc at 7.9 s), the pane's OSC 7501 report went `working` → `idle`
about 110 ms after the Esc (108 and 109 ms), never `done` or `error`. The rollout gained
a `turn_aborted` event (`reason` `interrupted`) and a developer message `<turn_aborted>`
saying that running processes may still be running; the part of the reply that had been
drawn on screen was not in the rollout (it held a user message and an empty reasoning
item, no assistant message). The command was not stopped: its process kept running
after the turn ended, the screen said `1 background terminal running`, and its
completion was written to the rollout later, with no new turn. Not measured: a second
Esc, an Esc while a permission prompt is up, a long tool output.

*Not measured.* A Codex Worker's calls are not gated: Codex has no such hook. Nothing
here was measured on macOS or Linux.

