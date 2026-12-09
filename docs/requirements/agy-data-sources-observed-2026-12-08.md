# agy data sources (observed 2026-12-08, agy 1.5.26, Windows 11)

What the Antigravity CLI (`agy`) keeps on disk and does around a conversation,
as far as it was measured. Everything here was observed on one machine: agy
1.5.26 on Windows 11, driven in a ConPTY, free tier, default model, a handful of
conversations. Counts are given where they matter; most facts rest on one to
three runs and say so. Nothing here was measured on macOS or Linux, and nothing
was measured with a signed-in paid plan. The readers are `banto_io::agy_home`,
`banto_io::agy_index` and `banto_io::agy_presence`. The list uses them on Windows
(see "What the list does with it"); launch does not yet: a row of agy is still
never opened by banto.

"Verified" below means seen in a run on that machine. "Not measured" means no run
looked. A sentence that says "reads as" or "should" is an inference and is marked.

## Where things are

Everything is under `~/.gemini/antigravity-cli` (the agy home) unless said.

| Path | What it is |
|---|---|
| `conversation_summaries.db` | One row per conversation: the index. A SQLite database in WAL mode |
| `presence/<conversation id>.lock` | An empty file per conversation; a single agy that has the conversation open holds a lock on it |
| `conversations/<conversation id>.db` | The conversation's own database, one per conversation |
| `cache/last_conversations.json` | A map from a working folder to the id of the last conversation used there |
| `crashes/crash_<pid>_<uuid>.log` | An empty file that exists only while an agy process runs |
| `settings.json` | agy's own settings, including the folders it has been told to trust |
| `~/.gemini/config/` | Global configuration: `config.json`, `hooks.json`, `mcp_config.json`, `projects/`, and `plugins/` when a plugin is installed |

A launch with no prompt and no `--conversation` created no index row, no presence
file and no conversation database (one run).

## The conversation index

**Sidecars (verified).** The file header says WAL, and a connection opened
`immutable=1` reports journal mode `delete` regardless, so the header is the test.
Page size 4096. While no agy runs there is no `-wal`, `-shm` or `-journal`. While
agy runs there are a `-wal` (8 KB to about 250 KB) and a 32768-byte `-shm`; no
`-journal` ever appeared. When the last agy exits both are gone and the main file
has been written back and is larger. Once, right after a response, the `-wal` was
absent while agy was still running (one run), so a `-wal` is not a certain sign
that agy runs. Every launch rewrites the main file even with no input, so its
size and mtime say nothing about a conversation having moved; a row's
`last_modified_time` and `step_count` do.

**Reading it (verified, 35 rows).** With agy stopped, an `immutable=1` read
returned every row. With agy running and a `-wal` present, a `mode=ro` read
returned the same rows, in three runs. In both cases the whole of `~/.gemini`
was identical before and after (names, sizes, mtimes: 428 files in the running
case, 422 in the stopped case), so reading adds and changes nothing there.

**The check and the open are separate steps.** banto looks for `-wal` and `-shm`
and then opens the file in the way that fits. If agy exits between the look and the
open, a `mode=ro` open can create the `-shm` under `~/.gemini`. Measured around
that: a reader that decided on `-wal` alone and polled every 200 ms created `-shm`
and `-wal` at an agy exit once. At exit agy writes the `-wal`, then the main file,
then deletes `-shm` (3 ms before the `-wal` in one exit, 121 ms in the other), and
then the `-wal`. banto decides on `-shm`, so the only instant left is the one
between its check and its open. That instant has not been seen to happen.

**Not measured:** a `-wal` without its `-shm` after an abnormal exit (the one state in
which a `mode=ro` read is expected to create a `-shm`, as the Codex reader's note
says; banto's reader declines to read it); a read that overlaps a commit; how stale
an `immutable=1` read can be while agy writes.

**Columns banto reads** of `conversation_summaries` (21 columns in all):
`conversation_id` (text, primary key, nullable in the schema), `title`, `preview`,
`step_count` (integer), `last_modified_time`, `workspace_uris`,
`parent_conversation_id`, `nesting_depth` (integer). The other columns include
`status`, `source`, `agent_name`, `last_user_input_time`, `killed` and a
`raw_summary` blob. The index also has an FTS5 search table and an empty
`conversation_parents` table.

- `last_modified_time` is **text**, not a number: `YYYY-MM-DD HH:MM:SS.fffffff+00:00`
  in UTC, six or seven fractional digits. A conversation that has had no input has
  `0001-01-01 00:00:00+00:00`. A row can have `0001-01-01` as its `last_user_input_time` beside a
  real `last_modified_time` (a sub-agent's row).
- `workspace_uris` is a JSON array of `file:///` URIs held in a text cell. The
  conversation's place is the first one. A Windows folder looks like
  `file:///C:/…`; the form with a percent-encoded colon, and non-ASCII names, were
  not seen in the real index and are handled by the converter on the strength of
  the URI rules only.
- A sub-agent has its own row: an `agent_name` of its own, `parent_conversation_id`
  set to the parent's id, `nesting_depth` 1, the parent's workspace, and steps of
  its own. The parent link is in that column; `conversation_parents` stayed empty.
- Six of the 35 rows had `step_count` 0 and `0001-01-01` as their time. What made
  them is not known.
- `status` was `CASCADE_RUN_STATUS_IDLE` in all 35 rows. No row of a running
  conversation was looked at, so no other value is known.

## Presence

A single agy that has a conversation keeps `presence/<id>.lock` (a 0-byte file) open and
holds a `LockFileEx` byte-range lock on byte 0. That is what was observed with one agy
process on the conversation, in a stopped / running / stopped cycle (one run each), by
three probes made from another process. Two agy processes on one conversation are
covered separately below:

| Probe from another process | agy stopped | agy running the conversation | agy exited |
|---|---|---|---|
| Open with full sharing (read, write, delete), read access | succeeds | succeeds | succeeds |
| `ReadFile` of one byte on that handle | succeeds, zero bytes | **fails, error 33 (`ERROR_LOCK_VIOLATION`)** | succeeds, zero bytes |
| `LockFileEx`, exclusive or shared, fail-immediately | succeeds | fails, error 33 | succeeds |
| Open that allows no sharing | succeeds | fails, error 32 (`ERROR_SHARING_VIOLATION`) | succeeds |

What each row shows:

- **The lock is a byte-range lock, and it is exclusive.** Both an exclusive and a
  shared try-lock failed with 33 while agy ran, and the one-byte read failed with
  33 at the same moment. A byte-range lock can cover a range past the end of a
  0-byte file, so the read fails although the file has no bytes. The lock, not an
  open mode, is what stops the read.
- **The file-open sharing mode agy used is not determined.** The open with full
  sharing succeeded while agy ran. By Windows' sharing rules (not probed here) that
  means agy's handle allows at least read sharing; whether it also allows write or
  delete was not probed. The failing open that allowed no sharing shows only that
  some handle on the file is open, because Windows refuses such an open while any
  handle exists, whatever share mode that handle has (also a rule, not a probe). So
  error 32 is a second sign of "open", and it does not show that agy opened the
  file with sharing denied: the full-sharing success argues against that.
- **So a held lock reads as "open" without taking any lock.** The read of one byte
  gives the same answer as the try-lock did at the same moments.
- **The lock is created** at launch for an existing conversation, and after the
  first prompt for a new one.
- **Two agy processes can have one conversation open.** The second shows a
  "Conversation already open" warning and is not refused. In one run A opened a
  conversation, then B opened it with the warning. After B exited the lock remained
  held; it was released after A exited. The reverse exit order was not tested, so this
  does not establish whether B holds or later acquires a lock, or whether presence
  detects B after A exits. agy does not guard against a double resume, so banto must.
- **A reader that takes a lock changes agy.** A shared `LockFileEx` held by another
  process at launch makes agy show that warning, and it took no lock of its own even after the
  holder let go, through to its exit (the conversation then reads as not open while
  it is open). A
  handle opened with full sharing and nothing more changed nothing: no warning, and
  agy took its lock. A reader that holds a non-shared open for an instant, and a one-byte read
  that overlaps a launch, were not tried; the first is avoided as a precaution and
  the second is too short to arrange.
- **A killed agy** (`Stop-Process -Force`) left its presence file and its crash file
  behind, and a try-lock on the presence file succeeded, so it was not held. The
  one-byte read after a kill was not run; "reads as not open" is the inference.
- Reading one presence file takes about 0.02 ms and a sweep of all 35 files about
  0.8 ms (measured 2026-12-09 through `banto_io::agy_presence`, release build, warm
  file cache, agy not running: 700 reads, median 0.022 ms, p99 0.056 ms, maximum
  0.098 ms). With a lock held, the read that fails with 33 takes a median of 0.038 ms
  (500 reads of a synthetic file). Reading the whole index of 36 rows took 0.3 ms
  warm and 1.9 ms for the first read. A cold file cache was not measured.

## Resuming and starting a conversation

- **A working folder that is not the conversation's.** Resuming with
  `agy --conversation <id>` from a folder not in `workspace_uris` raised no warning
  and no question, and left `workspace_uris` unchanged (two runs). A folder agy has
  never been used in shows a trust question ("Yes, I trust this folder"), whose
  answer is saved in `settings.json`; the trust belongs to the folder, not the
  conversation. A folder added with `--add-dir` raised no trust question, and its
  `.agents` hooks, MCP servers and agents were loaded.
- **An id that does not exist.** `agy --conversation <new uuid>` prints
  `warning: conversation "<uuid>" not found` and starts an empty new conversation.
  After one prompt the new conversation had **a different id** chosen by agy; nothing
  under `~/.gemini` outside `log/` held the id that was passed. banto cannot name a
  new conversation's id. Where to find it afterwards: the index row, and
  `cache/last_conversations.json`, whose entry for the folder changed to the new id
  after the response (one run). A new row can appear while agy runs and its `-wal` is
  absent.
- **A process is not tied to its conversation by any file found.** The uuid in
  `crashes/crash_<pid>_<uuid>.log` is per process: it differed on every launch of the
  same conversation (several launches) and was never a conversation id. The pid is in
  that file name, and the conversation's presence lock cannot be traced back to a pid
  with the tools tried; Restart Manager was not tried. Nothing under `~/.gemini`
  outside `log/` held the uuid.
- **Which folder is the main one.** With a working folder and one added folder, agy
  ordered the two by path name and took the first as the main one, whichever was the
  working folder (two runs, both orders). The index row then held both folders; in an
  earlier run it held only the added one, which was not explained.
- **The environment** of the agy process reaches its hook and MCP children, and the agy
  process is the one that was started (no shim). Hook children also carry
  `ANTIGRAVITY_CONVERSATION_ID`; its value was not compared with the id in the hook's
  input.

## MCP servers and when a first turn can use them

All from `agy mcp` and a few runs each; every call here was allowed by a
`permissions.allow` rule, and the prompt for an unlisted tool was not measured.

- `agy mcp add`, `remove`, `enable`, `disable`, `list`. `add <name> <command> [args]`
  with `-e KEY=value` and flags before the name. It rewrites the whole
  `mcp_config.json`: two-space indent, keys sorted, unknown keys and a server's
  `tools` settings kept in meaning but not in layout. Adding a name that exists
  replaces the entry. Removing the last server leaves the file as an object with an
  empty `mcpServers`, not a zero-byte file. `enable` deletes the `disabled` key.
  Nothing else under `~/.gemini` changed. Whether a running agy re-reads the file,
  and what happens when two `agy mcp add` run at once, were not measured.
- **A server in the global `mcp_config.json`** connected at +0.4 s and its eager tool
  was declared and called in the first turn, with `-i` too (one run, with a 503
  retry delaying the first answer, so it is possible but not certain that the
  declaration was ready at the first request).
- **A plugin's MCP server** connected at about +3.7 s. A first prompt given with `-i`
  was handled at the same moment and the tool was not declared in that turn; a prompt
  typed 9 to 12 seconds after launch had the tool declared and called (several runs).
  A server in a workspace `.agents/mcp_config.json` did not start until the first
  input, and its tool was not declared in the first turn.
- A server that exits at once shows as `error: connection closed … EOF` in `/mcp`
  only; the launch screen and `agy mcp list` say nothing.
- Tools declared by name are `mcp_<server>_<tool>`; the lazy form is a call to
  `call_mcp_tool`. Eleven eager tools were all declared (by the model's own listing and a call); no
  upper limit was found, and none was looked for beyond eleven.

## What a pane reports

With `AGY_CLI_OSC7501=on` in the environment agy reports its state in the output
stream without being asked: `ESC ] 7501 ; state=<idle|working|done>:app=antigravity[:msg=<base64>] BEL`.
In one prompted run it sent `idle` at +0.3 s, `working` 40 ms after the Enter,
`done` 30 ms after the Stop hook with the answer in `msg`, and `idle` again at the next
input. `blocked`, `error` and `kinds` were not seen. agy also asks `ESC ] 7501 ; ?`
at +0.29 s; an answer written to the pane never reached agy under ConPTY (input
OSCs are dropped).

## What the list does with it

Only on Windows, the one OS this was measured on; elsewhere agy is not listed and
nothing under `~/.gemini` is read or watched. The rules that follow are the code's;
the measurements behind them are the ones in this file and are said to be one run
each where they are.

- **Rows.** One per conversation in the index that is not a sub-agent (it has a
  parent or a nesting depth) and has at least one step. The modification time is
  the row's `last_modified_time`. A row has no size: it is a row of one shared
  index, not a file of its own.
- **Alive.** A row is alive only when its presence lock reads as open. Otherwise
  it is shown by age like any other. A lock that cannot be read counts as not open
  for the list; the launch rule is a separate matter.
- **When the index cannot be read** (the `-wal` without its `-shm`, or any read
  error): the rows agy had at the last good read stay in the list, and the
  operator is told once, in one line, that agy's sessions could not be read and
  why. When it reads again the notice is forgotten, so a later failure is told
  again. `-wal` without `-shm` also appears for the instant of a normal exit
  (the `-shm` is deleted first), so one such line can be a real exit and nothing
  to repair; the next reload clears it.
- **What the watch reacts to.** The `antigravity-cli` directory, not recursively,
  and only a change to exactly `conversation_summaries.db` or
  `conversation_summaries.db-wal`. `-shm` is excluded: it is created and removed
  around a run and carries no row. A non-recursive watch also reports the entries
  of its sub-directories (`conversations`, `cache`, `presence`, ...) by name; the
  exact-name filter is what keeps those from reloading the list. The directory has
  to exist when banto starts; one created later is not picked up, as for the other
  roots.
- **What the watch measured** (two runs, agy 1.5.26, n=1 each). The index file
  changes only at exit, never during a session. The `-wal` changes at launch, at the
  start and the end of a turn, and at exit, and the events trailed the commit by
  70 to 250 ms. banto's own reads (290 `mode=ro` polls while agy ran) produced no
  event.
- **A turn's end was missed in one of the two runs.** In the first run the row of
  the turn's last step produced no `-wal` or index event between the turn and
  agy's exit; in the second the end of the turn was reported. The cause is not
  determined. There is no periodic fallback, so a turn's final row can be absent
  from the list until the next change or the exit.
- **A presence lock that disappears is not watched.** The list learns that a
  conversation closed from the reload that the exit's change to the index causes
  (an exit writes the `-wal` and the index, above). An agy that dies without
  either write would keep its row alive until some other reload; that case was not
  measured.

## Not covered

macOS and Linux; a paid plan; any agy version but 1.5.26; a conversation's `status`
while it runs; the `-wal`-without-`-shm` state; a read during a commit; a killed agy's
effect on the one-byte read; the unlisted-tool approval prompt; two prompts sent from
two agy processes into one conversation; the first of two agy processes on one conversation
exiting before the second.
