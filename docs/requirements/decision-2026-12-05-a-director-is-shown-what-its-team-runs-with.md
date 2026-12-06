# Decision (2026-12-05): a Director is shown what its team runs with

**`brigade_status`, called by a Director, ends each Worker's, Goinkyo's and Planner's
activity with a bracket naming the model and the effort that member runs with, read
from the agent's own record and dated.** What it prints is written in "MCP mediation
server" (`brigade_status`); this entry keeps why, where each value is read from, and
what was turned down.

*Why:* a Director chooses what to hand to whom, and a value banto launched a member
with is not what it runs with. Measured on Claude Code 2.1.337 on Windows
(2026-12-05), on sessions created with `--effort` `low`, `xhigh` and `max` (sonnet and
fable): a resume with no flag answered at `medium` with the user settings excluded and
at `high` with them in, and the new value was written only with the next answer. The
environment variable `CLAUDE_CODE_EFFORT_LEVEL=low` gave `low` on resumes of one fable
session with the settings file's `effortLevel` at `xhigh` and no flag, with
`--effort xhigh` as well, and with the user settings excluded. A new session with the
variable at `xhigh` answered `xhigh`, which the settings file also said, so that run
shows nothing about which won. "A model and an effort are given only when a session is
created" (2026-11-14) therefore says what banto asks for, and this entry says what ran.

**What is read, and from where.**

- **Claude.** The member's own transcript, `<id>.jsonl` in a project directory (not the
  sub-agents' files below it), searched from the end for the newest record that is its
  own answer: `type` `assistant`, not `isSidechain`, not `isApiErrorMessage`, and not
  the `<synthetic>` placeholder. The model is `message.model`, the effort the record's
  top-level `effort`, the time its `timestamp`. The newest such record decides: if its
  model is missing or not a string, the answer is "not found", and an older record's
  model is not shown in its place. `perTurnEffort` is not read: the session-level
  `effort` is the field that holds what the session runs at. In the ten sessions
  measured the two were equal in every answer, so nothing here rests on their
  differing. The search starts at 8 KiB and widens fourfold to 4 MiB, never starting
  inside a line, because request blobs of several hundred KiB sit between records.
- **Codex.** `threads.model` and `threads.reasoning_effort` of the thread's row, each
  looked up by column name first, so a schema without one reads as a missing value
  and not as an error. These are the thread's settings, and the bracket says so.
- **When the process is the question.** An effort written before the process now
  running began may be an effort a resume changed, so the bracket says so. The process
  start is the live file's `startedAt` (Unix milliseconds). *Why not `procStart`:* it
  is a different quantity on each platform (a creation FILETIME, clock ticks since
  boot, the text of `ps lstart`), and comparing it with a record's time would need a
  conversion per platform that is unmeasured on two. On Windows `startedAt` was 1.3 s
  after the process creation time in three live files and 2.5 s in an earlier one,
  which nothing here depends on, since a record is compared with it a turn or more
  away. Where no process is running, the bracket says that the next start is a resume;
  where its file has no readable `startedAt`, or the record has no readable time, it
  says that it could not be compared, and does not stay silent.
- **The strings** pass through `display_text` as written. There is no table of known
  models and no check that an effort is one.

**When nothing can be read.** The bracket is never blank, and the two failures differ
on purpose.

- `[model: no turn yet]` is the ordinary state of a member that has not answered: no
  session id; a projects directory that was read with no transcript for it; a
  transcript read to its start with no answer of the member's own in it (only the first
  prompt, or only skipped records, which is what a Worker working on its first job
  looks like); for Codex, a database that was read with no row for the thread.
- `[model: not found in its record]` is what a change in an agent's file format or
  place would look like, so it must not look like the first: a projects directory that
  cannot be read; an answer record whose model is missing or not a string; the 4 MiB
  limit reached before the start of the file; for Codex, a database that is missing,
  will not open or fails the query (Codex moving its state file would otherwise read
  as "no turn yet" for every member for good), or a row with no model.
- For a member whose product the store does not record, an answer from either product
  is the answer, and one product's failure stands only when the other has nothing to
  add, since a Codex database that is missing says nothing about a Claude member and the
  other way round.

A record with a model and no effort says `no effort recorded`, in the effort's place and
without the alarm: older models' answers carry no `effort` field and Codex has rows with
no `reasoning_effort`, so the absence is routine. Nothing is filled in from the
configuration.

*Only the Director's call.* A Worker, Goinkyo or Planner calling `brigade_status` sees
its Director's row without the bracket: only the Director acts on it. No tool was added:
a resumed Claude keeps the tool definitions it was created with, so a new tool would
not reach the Directors that are already running, and the output of the existing one
is what every Director sees.

*Rejected:*

- **Showing the configured values.** They say what was asked for. Measured above, that
  differs from what ran.
- **A new tool.** Said above.
- **An effort with no mark.** A Director would read a value from before a resume as
  the present one.
- **Inferring the effort from Claude's settings files and environment.** It is
  knowledge of the harness that goes stale. The sources are several (a flag, the
  environment, the settings file, a choice made inside the session), and the
  measurement above shows the environment variable outranking the other two in the
  cases tried.

*Known gap:* a Claude Worker that has not answered yet reads `no turn yet`, though it
was created with a model and an effort. Recording the value it was created with would
need a column in the store and a migration, and was left out. *Update (2026-12-06):*
the store now holds the model and effort of a Worker made by `add_workers`, but the
bracket still reads only the agent's own record, so the gap in it stands. See
"Decision (2026-12-06): a Director adds and dismisses Workers".

*Not measured:* the live file's `startedAt` after a session changes inside one process
(`/resume`, `/clear`); the bracket on macOS and Linux (the unit of `startedAt` was
checked on Windows alone); Codex `threads.reasoning_effort` after the operator changes
the effort inside a running thread.
