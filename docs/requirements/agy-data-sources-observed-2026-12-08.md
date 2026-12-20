# agy data sources (observed 2026-12-08 and 2026-12-09, agy 1.5.26 and 1.5.27, Windows 11)

What the Antigravity CLI (`agy`) keeps on disk and does around a conversation,
as far as it was measured. Everything here was observed on one machine: agy
1.5.26 on Windows 11 (2026-12-08), and 1.5.27 for what a section marks "1.5.27"
(2026-12-09 and 2026-12-10), driven in a ConPTY, free tier, default model, a handful of
conversations. Counts are given where they matter; most facts rest on one to
three runs and say so. Nothing here was measured on Linux (`agy-data-sources-observed-linux-2026-12-20.md` has it, and macOS has its own file,
`agy-data-sources-observed-macos-2026-12-10.md`, which is the one to read where the
two disagree). The 2026-12-13 measurements below used a signed-in paid plan;
the earlier measurements used the free tier. The readers are `banto_io::agy_home`,
`banto_io::agy_index` and `banto_io::agy_presence`. The list uses them on Windows and macOS
(see "What the list does with it"), and so do a resume and a new session; the facts
about MCP servers, hooks and the pane's reports are what a Brigade's Director
rests on ("The `agents` setting", "Brigade, Director and Worker cells").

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
| `mcp/<server>/<tool>.json` | A lazy MCP tool's description, a copy agy writes; `agy mcp remove` does not delete it |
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
case, 422 in the stopped case), so reading added and changed nothing there **as far
as names, sizes and mtimes show**. Those comparisons cannot see a change to the
*contents* of the `-shm`, which a `mode=ro` open writes (the reader records its read
position there). On macOS, compared by hash, the first `mode=ro` read changed the
`-shm` while its mtime did not always move
(`agy-data-sources-observed-macos-2026-12-10.md`); on Windows no comparison by
content was made, so whether it did there is not measured.

**The check and the open are separate steps.** banto looks for the `-wal` and then
opens the file in the way that fits (`mode=ro` when it is there, `immutable=1` when it
is not), as for Codex. If agy exits between the look and the open, a `mode=ro` open
can create the `-shm` under `~/.gemini`; and a `mode=ro` open writes into an `-shm`
that exists. Measured around that: a reader that decided on `-wal` alone and polled
every 200 ms created `-shm` and `-wal` at an agy exit once. At exit agy writes the
`-wal`, then the main file, then deletes `-shm` (3 ms before the `-wal` in one exit,
121 ms in the other), and then the `-wal`. Until 2026-12-10 banto decided on `-shm`,
declined a `-wal` with no `-shm` and so left only the instant between its check and
its open; it no longer does, because the macOS residue has both sidecars and reading it
writes the `-shm` regardless.

**Not measured:** a `-wal` without its `-shm` after an abnormal exit (the one state in
which a `mode=ro` read is expected to create a `-shm`, as the Codex reader's note
says; banto's reader now reads it and so creates one); a read that overlaps a commit; how stale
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
  held; it was released after A exited. The reverse exit order was not tested **on
  Windows**, so this does not establish whether B holds or later acquires a lock, or
  whether presence detects B after A exits. On macOS it was, once (agy 1.5.30): with A
  exiting first the lock was free while B was still open, and banto did not refuse a
  resume (the macOS file, "Two agy on one conversation"; `AGENTS.md`, invariant 4's named
  limit). agy does not guard against a double resume, and banto can refuse only what it
  reads as open.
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
`permissions.allow` rule. Without the rule, see "Hooks, injected steps and tool
approval" below: one run, for an eager tool only.

- `agy mcp add`, `remove`, `enable`, `disable`, `list`. `add <name> <command> [args]`
  with `-e KEY=value` and flags before the name. It rewrites the whole
  `mcp_config.json`: two-space indent, keys sorted, unknown keys and a server's
  `tools` settings kept in meaning but not in layout. Adding a name that exists
  replaces the entry. Removing the last server leaves the file as an object with an
  empty `mcpServers`, not a zero-byte file. `enable` deletes the `disabled` key.
  Nothing else under `~/.gemini` changed. Whether a running agy re-reads the file,
  and what happens when two `agy mcp add` run at once, were not measured.
- **Registered with `agy mcp add`, repeated (1.5.27).** A server added that way
  (a 264-byte `mcp_config.json`, with `disabled: false` and an `env` entry; no `tools`
  or `eager` setting can be given, so its tool is lazy) was started 0.32 to 0.36 s
  after launch and answered `initialize` and `tools/list` within 2 ms. In three new
  conversations the first turn called its tool through `call_mcp_tool`, after the
  model had read the tool's copy file: 10.8 s, 11.8 s and 84.9 s after launch (the
  last one with two 503 retries). The server's parent process was the agy that was
  started in all four runs. After `agy mcp remove` the file held `{"mcpServers": {}}`
  (23 bytes) and the copies under `antigravity-cli/mcp/` stayed; nothing else under
  `~/.gemini/config/` changed.
- **A resume of such a conversation, with and without `-i` (1.5.27, one run each).**
  `--conversation <id> -i "<prompt>"`, with the server connected at +0.33 s: the model
  answered that `call_mcp_tool` was not registered (`unknown tool`), and no
  `tools/call` reached the server. The same server, a different conversation resumed
  without `-i` and the prompt typed 8.6 s after launch, called the tool without an
  error. The two runs differ in the conversation as well as in `-i`, and which of
  the two mattered was not separated. banto's agy Director is resumed with no `-i`
  and nothing typed into the pane.
- **The registration banto uses (1.5.27).** `agy mcp add labreg cmd /d /c if defined
  BANTO_AGY_MCP %BANTO_AGY_MCP%`, given as separate arguments with no shell between
  (from a script), wrote `"command": "cmd"` and the six arguments, with the
  `%BANTO_AGY_MCP%` unexpanded. Started with the variable set to a quoted path of a
  `.cmd` that contains spaces and parentheses, followed by two more arguments (one
  of two words), the server's parent chain was `cmd.exe` under `agy.exe` (one
  `cmd`), its argv held the extra arguments with the two-word one still one
  argument, and `/mcp` showed it as working with its tools. Started without the
  variable, the launch screen said nothing (no "fail", "error" or mark in the raw
  output) and `/mcp` showed it with a ✗ and `error: connection closed: calling
  "initialize": EOF`, as it shows for any server that exits at once. Only a `.cmd` was tried as
  the variable's value. How `%` passes
  through a `.cmd` shim of `agy` itself was not measured; so far every `agy` run
  here was the executable.
- **Who else reads the global `mcp_config.json` (documented, not tried).** Google's
  MCP page (antigravity.google/docs/mcp, "Antigravity IDE", read 2026-12-08) says the
  IDE's configuration file "is located globally at `~/.gemini/config/mcp_config.json`
  (or locally in your workspace under `.agents/mcp_config.json`)". No IDE was
  started here, so what the IDE shows of a server that exits at once was not looked at.
- **A server in the global `mcp_config.json`** connected at +0.4 s and its eager tool
  was declared and called in the first turn, with `-i` too (one run, with a 503
  retry delaying the first answer, so it is possible but not certain that the
  declaration was ready at the first request).
- **A plugin's MCP server** connected at about +3.7 s. A first prompt given with `-i`
  was handled at the same moment and the tool was not declared in that turn; a prompt
  typed 9 to 12 seconds after launch had the tool declared and called (several runs).
  A server in a workspace `.agents/mcp_config.json` did not start until the first
  input, and its tool was not declared in the first turn.
- **A resumed conversation, with and without `-i`** (one run each, a lazy tool of a
  server that started with the first input). `--conversation <id> -i "<prompt>"`
  was handled with the server connecting at the same second, and the model had
  neither `call_mcp_tool` nor an `mcp_*` tool in that turn. A resume with no `-i`,
  the server connected first with `/mcp` and the same prompt typed, had
  `call_mcp_tool` and called it. The two runs were in different conversations, and
  the second had a 503 retry, so `-i` against typing was not separated for a
  resume. A resume without `-i` that waited 12 s before typing, with an eager tool of
  a plugin's server, also had the tool declared in its first turn.
- A server that exits at once shows as `error: connection closed … EOF` in `/mcp`
  only; the launch screen and `agy mcp list` say nothing.
- Tools declared by name are `mcp_<server>_<tool>`; the lazy form is a call to
  `call_mcp_tool`. Eleven eager tools were all declared (by the model's own listing and a call); no
  upper limit was found, and none was looked for beyond eleven.

## Hooks, injected steps and tool approval

All 2026-12-08, agy 1.5.26 unless it says otherwise, and one run each unless a count
is given. The sections marked 1.5.27 were measured on 2026-12-09 and 2026-12-10.

- **Approval.** An eager MCP tool called with no allow rule put an approval screen
  on the pane ("Allow calling this tool?", six choices; two of them, "always
  allow" and "always deny" with "(Persist to settings.json)", write agy's own
  settings). The same steps with `--settings <path>`, a file holding
  `{"permissions":{"allow":["mcp(<server>/*)"]}}`, showed none. Every `--settings` in
  the 1.5.26 runs was a path to a file. With 1.5.27 the same JSON was given inline,
  as one argument (`'{"permissions":{"allow":["mcp(labprobe/*)"]}}'`, from the PTY
  host, not through a shell): agy started as usual and a lazy call went through with no
  screen (two runs, one with two allow rules). That does not show what an inline
  value does without the rule. A `PreToolUse` hook answering `{"decision":"allow"}` did not remove
  the screen. Every other call in these measurements, eager or lazy (`call_mcp_tool`),
  was made with the rule and showed no screen; a lazy call without the rule was
  not measured. `agy --help` describes `--settings` as for the session only,
  never saved, and nothing of agy's own settings changed in these runs.
- **The tool's name as a hook sees it.** An eager tool is `mcp_<server>_<tool>`
  with `toolSummary` as its only argument. A lazy one is `call_mcp_tool` with the
  arguments `ServerName`, `ToolName` and `Arguments` (an object).
- **A lazy tool's description** is a copy agy writes at
  `antigravity-cli/mcp/<server>/<tool>.json`. In the three new conversations that
  used a server added with `agy mcp add` the model read that file before its first
  call of the tool. `agy mcp add` cannot write the `eager` flag, so a server added
  that way is lazy; the copy is not removed by `agy mcp remove`.
- **An injected step.** A hook that answers `PreInvocation` with
  `{"injectSteps":[{"systemMessage":{"systemMessage":"<text>"}}]}` put the text
  before the model: in the runs that tried it the model quoted or followed it. The text is nested one level, as written; a string where the object
  is belongs to `userMessage`, as agy's hooks page has it, and was not tried.
- **A hook script with nothing to do.** A plugin `hook.cmd` that, without its
  variable, reads and drops its stdin and prints `{}` with exit code 0 injected
  nothing, wrote nothing to the log and showed no warning on the screen; the only
  trace was an MCP server of the same plugin listed as `error: connection closed
  … EOF` in `/mcp`.
- **A plugin is found by being put there (1.5.27).** A folder under
  `~/.gemini/config/plugins/<name>/` holding `hooks.json` and a `scripts/` folder was
  used with no change to `config.json`. The hook command was run with the plugin's
  folder as its working directory (inferred from `scripts\hook.cmd`, given relative,
  being found). Whether a running agy notices a plugin added after it started was
  not measured.
- **A hook that calls a variable (1.5.27).** `scripts\hook.cmd` ran
  `%BANTO_AGY_HOOK%` (no `call`, so that line is the script's last) for a `.cmd`
  at a path with spaces and brackets, with an argument of two words: the script ran,
  the argument arrived whole, and agy took its `PreInvocation` answer
  (an `injectSteps` system message; the model answered with the word in it, once,
  one prompt). With the variable absent the script, run directly with a piped stdin,
  printed `{}` and exited 0. Inside agy with the variable absent this exact script was
  not run; "A hook script with nothing to do" above is the 1.5.26 run of a script
  of the same shape. Only a `.cmd` was tried as the variable's value.
- **A hook's stdin.** `hookEventName`, `conversationId`, `rootConversationId` and
  more fields, camelCase, on every event. For a sub-agent only `SessionStart`
  was measured: its `conversationId` was the sub-agent's own and the extra
  `SessionStart` fired once for it. That `PreInvocation` and `Stop` inside a
  sub-agent carry the sub-agent's id as well is inferred, not measured.
- **What agy's own notes say, not measured here.** The 1.5.25 release notes: a
  `PreToolUse` hook that fails (a missing binary, a timeout, invalid JSON or an
  unrecognized decision) now lets the call through. Whether `{}` is an
  unrecognized decision was not tried. The documentation says a hook must exit 0
  with a JSON object on stdout, and that any other exit code is logged and ignored.
  Upstream issue #2332 reports a hook's stderr in a Chinese code page (CP936)
  stopping the turn.

## Parent Stop while a sub-agent is active (2026-12-13)

On Windows with agy 1.5.30, a parent Stop carried fullyIdle false while a
sub-agent was running, and fullyIdle true when it had finished.

## A Stop hook that waits (1.5.27)

Measured 2026-12-09 with a plugin whose `Stop` hook waited for a marker file while a
variable was set (and printed `{}` at once without it), under `agy 1.5.27`, a
`labprobe` MCP server, and a `timeout` of 86400 in `hooks.json`. One run per row
unless a count is given.

- **The wait is not cut early.** A wait of 1906.3 s (31.8 min) ended only when the
  script answered. The screen kept showing "Generating…" with "esc to cancel" and the
  pane's report stayed `working` for the whole time, with no `idle` or `done` (34
  minutes in one run). The script then answered `{"decision":"continue","reason":…}` and
  8 s later the continuation turn called the MCP tool and said it was done.
- **The 86400 s limit itself was not seen to cut, and was not seen to hold to its end.**
  A second plugin with `timeout: 90` ended its wait at 90.9 s: the turn ended without
  a continuation, the pane reported `done`, and nothing appeared on the screen. With
  `timeout: 86400` a wait was held for 10 320 s (2 h 52 min) and agy did not cut it:
  the script's own once-a-minute beat ran until then, and neither its log nor the
  screen showed a timeout or a continuation. The observation ended when Windows
  Update restarted the machine: agy exited 3.4 s after the planned restart began, so
  it was not agy that ended the wait. Whether agy keeps a hook to the full 86400 s was
  not measured. banto asks for 86400 s (`STOP_TIMEOUT_SECS`) on the strength of those
  2 h 52 min. On 2026-12-20 (agy 1.6.1, Windows and macOS) a Director's wait in banto's
  pane held for 65 min, and the mail that came then woke it
  (`docs/notes/agy-director-hold-2026-12-20.md`).
- **Esc during the wait** stopped it: `idle` 78 ms and `done` 1.0 s later, the input
  box came back, and a line typed after was handled (the tool called 9 s later).
- **What is typed during the wait is queued, and runs afterwards.** Text and Enter
  show `▸ <text> (alt+m to send immediately)` and "Press up to edit queued messages",
  and the model is not called. An empty Enter does nothing. When the hook answers
  `{}` the text runs as a new turn: the screen showed it 54 ms after the release marker
  was made and the next model call came 169 ms and 273 ms after it (two runs; the script
  polled every 20 ms and noticed the marker 26 to 32 ms after its time). It did not run
  inside a continuation turn, nor during the second wait that followed one. The 54, 169
  and 273 ms were measured on the first wait of a turn (`executionNum` 0, the marker
  watched every 20 ms) only; that the same release starts a queued line as a new turn
  in the second and later waits, after a continuation, was not measured (the one
  earlier run that released a second wait, 1.5.27, showed the queued line running as a
  new turn but was not timed). On 2026-12-20 (agy 1.6.1, Windows and macOS, a Director
  in banto's pane) it did: a line typed into the wait after three continuations ran as
  a new turn (`docs/notes/agy-director-hold-2026-12-20.md`). Esc with a
  queued text puts the text back in the input box. **alt+m** (ESC `m`) in the wait
  showed `⎿  Sending to agent...` and nothing else for about 65 s, the wait unchanged;
  the text ran after the release as above. A line that starts with `/` is not queued:
  `/mcp` opened its list at once, Esc closed only that list and the wait went on. A
  `/exit` during a wait was not tested properly (the shell turned it into a path);
  `/exit` with nothing waiting exited.
- **The pane's report does not show a queued turn starting:** it was `working` before
  the text was typed, through the wait and through the turn.
- **A continuation is limited to 10.** A hook that answered `continue` every time was
  called 11 times (`executionNum` 0 to 10); ten continuations ran and the eleventh
  was ignored, and the turn ended. The call that hit the limit looked like the others
  on stdin. One run; whether the limit can be set was not tried.
- **A call of `check_messages` after a continuation.** With banto's own nudge line as
  the `reason` of one continuation, a lazy `check_messages` tool (a probe returning one
  synthetic line) was called in 3 of 3 turns, 8.6, 5.8 and 2.8 s later (the first
  time after reading the tool's copy file), and no further `continue` followed. One
  conversation; the report was one line with no instructions in it, so a real report
  with steps was not tried.
- **The `Stop` hook's stdin** has 14 keys: `artifactDirectoryPath`,
  `continuationActive`, `conversationId`, `cwd`, `error`, `executionNum`, `fullyIdle`,
  `hookEventName`, `lastUserInput`, `modelName`, `rootConversationId`,
  `terminationReason`, `transcriptPath` and `workspacePaths`. In every run `fullyIdle`
  was true, `terminationReason` `"NO_TOOL_CALL"` and `continuationActive` false, also in
  the call after a continuation. `executionNum` started at 0, was 1 after a
  continuation, and is 0 again in a new turn.
- **Processes.** After Esc, and after a `timeout`, the script's process was left
  running: observed for 42 minutes after an Esc and 180 s after a timeout, with its
  `cmd.exe` parent gone. agy does not stop it, so each Esc in a long-lived agy leaves
  a waiting process behind. When agy exited, every waiting script was gone within 8 s,
  even with the script's own "exit when agy is gone" check turned off; whether agy or
  Windows closing the ConPTY did it was not told apart, and banto's panes are ConPTYs too.
- **Closing the pane during a wait and resuming** (`agy --conversation <id>`) came
  back cleanly: the earlier exchange was restored, a question about it was answered
  correctly, and the `Stop` hook was called as usual.

## What a pane reports

With `AGY_CLI_OSC7501=on` in the environment agy reports its state in the output
stream without being asked: `ESC ] 7501 ; state=<idle|working|done>:app=antigravity[:msg=<base64>] BEL`.
In one prompted run it sent `idle` at +0.3 s, `working` 40 ms after the Enter,
`done` 30 ms after the Stop hook with the answer in `msg`, and `idle` again at the next
input. `blocked`, `error` and `kinds` were not seen. agy also asks `ESC ] 7501 ; ?`
at +0.29 s; an answer written to the pane never reached agy under ConPTY (input
OSCs are dropped).

## What the list does with it

On Windows and macOS, the two OSes the presence lock was measured on
(`banto_io::agy_presence::READABLE_HERE`); elsewhere agy is not listed and nothing
under `~/.gemini` is read or watched. The rules that follow are the code's; the
measurements behind them are the ones in this file (and, for macOS, in
`agy-data-sources-observed-macos-2026-12-10.md`) and are said to be one run each
where they are.

- **Rows.** One per conversation in the index that is not a sub-agent (it has a
  parent or a nesting depth) and has at least one step. The modification time is
  the row's `last_modified_time`. A row has no size: it is a row of one shared
  index, not a file of its own.
- **Alive.** A row is alive only when its presence lock reads as open. Otherwise
  it is shown by age like any other. A lock that cannot be read counts as not open
  for the list; the launch rule is a separate matter.
- **When the index cannot be read** (any read error): the rows agy had at the last
  good read stay in the list, and the operator is told once, in one line, that
  agy's sessions could not be read and why. When it reads again the notice is
  forgotten, so a later failure is told again. (Until 2026-12-10 a `-wal` without
  its `-shm`, which also appears for the instant of a normal exit, was one such
  failure; it is read now.)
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
- **A presence lock that disappears is not watched, on Windows.** The list learns
  that a conversation closed from the reload that the exit's change to the index
  causes (an exit writes the `-wal` and the index, above). An agy that dies without
  either write would keep its row alive until some other reload; that case was not
  measured here. On macOS it was: a `kill -9`, and a clean exit after about 90 s
  idle, write neither, and there banto re-reads the presence of the agy rows it shows
  on a one-second tick and reloads when a reading differs from the list's (the macOS
  file, "What banto does with it"). Windows has no such tick, because it is unmeasured.

## Further observations (2026-12-13, Windows 11, agy 1.5.30)

These runs used Google AI Pro and `--model gemini-4-hydrogen-high`. Counts
and timings describe these runs.

- **CLI (M0):** `agy models` returned effort-baked slugs including
  `gemini-4-hydrogen-high`; `--effort` produced an error log. `--mode` accepted
  `accept-edits`, `auto` and `plan`. `--settings` was session-only and not saved.
- **Create and resume (M1, M-C):** Create `-i` with lazy `agy mcp add`,
  `--settings` allow and a 1583-byte briefing succeeded 2/2 times. Together
  with three shorter-briefing creates on 1.5.27 (LR8), that is 5/5 across
  versions. Resume `--conversation <id> -i` failed 1/2; one conversation
  failed 2/2, with no hook and `call_mcp_tool` undeclared. Resuming that
  conversation without `-i` and typing after launch let its hook and MCP
  call work.
- **Identity and idle (M2, M-A):** The parent's first `PreInvocation` and
  `Stop` had `conversationId == rootConversationId`; a subagent's differed,
  with `rootConversationId` identifying the parent. Parent `Stop` reported
  `fullyIdle=false` while a subagent or background command ran, and `true`
  when work completed.
- **Unattended work (M-A):** In a trusted miniature Rust git repository, in
  default and auto mode with `--settings` allowing `mcp(labprobe/*)`, edits,
  `cargo test`, a five-second background command and an MCP call completed with
  zero approval screens and zero OSC 7501 `blocked:kind=permission` reports.
- **Stop limit (M-B, R1, R2, R4):** `--settings` rejected both
  `maxStopHookContinuations` and `max_stop_hook_continuations` as unknown
  settings (exit 1). Neither `PreInvocation` `userMessage` injection nor
  `PostInvocation` `force_continue` reset `Stop` `executionNum` in these
  runs. These observations do not establish whether the ten-continuation
  limit measured on 1.5.27 also applies on 1.5.30.
- **PostInvocation (M3-a, R3, P3):** On Windows 1.5.30 `{}` did nothing and
  execution proceeded to normal termination. During a 60-second hold with a
  20-second background command, at about +18 seconds
  `brain/<conv>/.system_generated/messages/<uuid>.json` with
  `sender="<conv>/task-N"` and zero-byte `messages/undelivered/<uuid>`
  were written; the existing `tasks/task-N.log` changed. There was no
  disconnect in 60 seconds, and the next invocation began about 0.2 seconds
  after release. The watcher stopped at release, so it did not establish when
  `read.json` was written.
- **Continuation and waiting (P4, P2-a, P2-b):** P4 passed 200 consecutive
  `force_continue` calls at 2.56 seconds average. The test stopped at its
  safety cutoff of 200, not an observed limit; the following `Stop` at
  `executionNum=0` could continue. P2-a held `PostInvocation` for 31 minutes
  (1860 seconds) with `timeout: 86400` without disconnect; OSC 7501 remained
  `working`. `systemMessage` with `force_continue` reached `check_messages`
  6.6 seconds after release without a `>` utterance on screen. P2-b queued input during a
  15-second hold; `Stop(fullyIdle=true)` followed `{}` release by 0.21
  seconds and the input ran at +0.44 seconds as a new turn with
  `executionNum=0`.

## Workspace trust and a listed parent folder (2026-12-18, Windows 11, agy 1.6.0)

Two runs asked whether a folder in `trustedWorkspaces` covers the folders under it. Each
started agy in a folder that was not itself listed, below a listed one. Counts describe these runs; the folder names are synthetic.

- **Listed home folder, folder below it:** the home directory was in the list and agy was
  started in a fresh folder under its `AppData\Local\Temp`. agy showed
  `Do you trust the contents of this project?`.
- **Listed project folder, folder below it:** a project folder that was listed and already
  trusted had a new folder created in it, and agy started there showed the same
  screen.

So on Windows a listed parent did not cover a child, as on macOS (its own file). banto's
`TrustRule::Windows` had read it the other way until this was measured. Not measured: whether
agy ignores the case of a listed folder, whether it drops a trailing separator, and the
`\\?\` spelling.

## An agy Goinkyo and an agy Planner (2026-12-18 and 2026-12-19, Windows 11, agy 1.6.0)

Measurements for an agy Goinkyo and an agy Planner in a Brigade, and for the pieces they rest
on. One machine, Google AI Pro, a debug build of banto for the live runs, synthetic folders,
no real conversation kept here. Counts describe the runs: most are one run (n=1) and say so.
The behaviour built on them is in "The `agents` setting", "agy as a Goinkyo and a Planner
(Windows, macOS, Linux)", and "Waking an agy Goinkyo and an agy Planner" (`auto-relay.md`).

**The write deny (M1, one run).** `--settings` carried `{"permissions":{"allow":["mcp(banto/*)"],"deny":["write_file(*)"]}}`
with banto's real `_agy_mcp` and the hold.
- `check_messages` and `send_to_peer` ran with no approval screen.
- `write_file` was refused at once (3 s) with `Permission denied for write_file(<path>).
  Matches user-configured deny rule.`, and no approval screen. The same rule refused
  `edit_file`.
- The `PostInvocation` hold and the wake still worked.
- Not measured: a deny of `command(*)`; an Esc during a hold; the hold after a denied
  `edit_file`.

**A subagent (T2, one run).** The deny in the parent's `--settings` applied to a subagent
the parent started with `invoke_subagent` and `TypeName: "self"`: its `write_file` and its
`edit_file` were both refused by the same rule, with no approval screen, and the files kept
their sha256. Not measured: a subagent's shell write; other subagent types (`research` and
so on); a subagent in a banto-launched agy; a resume.

**Size of what crosses the MCP boundary.**
- *Argument direction (M2a, one run):* one `send_to_peer` call of 8,200 characters
  (24,200 UTF-8 bytes; the tool's limit is 25,000) reached the server byte for byte (equal
  sha256) on the first attempt, in 48.7 s. A `write_plan` of 25-28 KB was not measured in this
  run (it was in the live runs below).
- *Return direction (M2b):* two mails of exactly 16,000 bytes were read through
  `check_messages`, which pages one mail per call (about 16,313 bytes a page and the
  "N message(s) waiting" tail). agy saved such a result to a file and said so (`The output was
  large and was saved to: file:///.../output.txt`), then the member read it with `read_file`;
  the last lines matched. Results of 388-476 bytes came inline and 16,237-16,313 bytes did
  not; the threshold between is not measured.

**The briefing in the first `PreInvocation` (M3).** Baselines: a Worker's briefing is 1,882
bytes and a Director's 9,101. A payload of 10,002 bytes was quoted by the model with all three
markers verbatim, and the `SYSTEM_MESSAGE` step in the transcript held it byte for byte. A
payload of 39,978 bytes (40,286 on the hook's stdout) was quoted with the three markers
verbatim again, on `gemini-4-hydrogen-high` with a fresh start, one run, no ceiling sought.
Not measured: survival across agy's compaction; the briefing on a `--conversation` resume.
A hand-launched agy under a PTY driver never started `_agy_mcp`, while the panes banto
launched did; the difference is not explained.

**Models (N1, N2).**
- `agy models` printed 23 slugs after "Fetching available models…" (exit 0, 4.2 s). It asks
  the service, so the list depends on the account and the day. `gemini-4-neon-high` was in it.
- An unknown `--model` (`gemini-4-nosuch-high` and `gemini-4-neon-nosuch`, n=2, on a creation)
  was not fatal and showed nothing on the screen. agy wrote an error line and a warning line
  (`model <slug> is not recognized…`) to its CLI log and started on the model named in
  `antigravity-cli/settings.json`; the transcript's `model` field read the requested slug in
  both runs.
- Not measured: a resume with an unknown `--model`; an unknown slug when `settings.json` names
  no model; `agy -p`.
- No local model catalogue was found under `~/.gemini`: the slug occurs only in
  `conversation_summaries.db`, as each past conversation's model.

**A Goinkyo, live (T12, 10 items, all passed).** An agy Director with `inherit`, one agy Worker
on `gemini-4-hydrogen-high`, the Goinkyo on `gemini-4-neon-high`.
- The first launch was `-i "<one ASCII line>" --mode auto --model gemini-4-neon-high
  --settings <JSON above>`; no approval screen. Its first turn read the request file the
  briefing named and answered with `send_to_peer`.
- After the turn the store held `hold_generation` 1, `wake_waiter` 1 and `agy_turn_open` 1.
- `write_file` and `edit_file` were refused; the shell search (`Get-ChildItem`,
  `Select-String`) ran.
- After an Esc the tile read `agy · idle · no turn`, the status line said the Goinkyo had no
  open turn and to type a line in its pane or dismiss and consult again, and the
  Director's `send_to_peer` note said it would not wake automatically.
- After a banto quit and a start the Goinkyo was resumed with `--settings <JSON>
  --conversation <id>` and no `-i`, `--mode` or `--model`; one typed line revived it.
- `dismiss_goinkyo` then `consult_goinkyo` in one turn gave a new conversation id and
  archived the old one. "The old agy was still running" was not exercised: its process had
  already ended.
- A Worker whose `worker_model` was not agy's default ran on agy's default after the
  restart, since the resume carries no `--model`.
- `brigade_status` never read a live member as `not running`; the Director read `waiting for
  the operator - mail will not be read until a line is typed in its pane`.
- The `~/.gemini` files that were hashed (11) were unchanged.

**A Planner, live (T13, 12 items, all passed).** The Planner and the Goinkyo on `neon-high`,
the Worker on `hydrogen-high`, the Director on `neon-high`.
- The first launch had the Goinkyo's command line; the first step read the request file under
  the data directory's `mcp\planner\`.
- A one-line Japanese message and Enter started a turn (twice).
- A `write_plan` of 12,724 characters (37,242 bytes, 45 sections) arrived whole: F5 showed
  `Draft, version 1 - awaits your approval`, and `read_plan` returned the last line exactly.
- Approval with `A` in F5 (`approved_via = key`), then the wake, version 2 written, and
  `release_plan` gave `planner_released`.
- Deny and the shell search worked, also after a restart; after a clean quit and reopen the
  command line was `--settings <JSON> --conversation <id>` and the deny still held.
- After an Esc, `agy_turn_open` was 0; the tile, `brigade_status` and the `send_to_peer`
  result said a line must be typed, none of them used the word "replace". **The crit path
  (`update_plan_review_sent`) was not run for real: crit's GUI was not configured, and the
  sentence has only an engine unit test.**
- `close_planner` (`abandoned`) archived the conversation and wrote the Plan file (620
  bytes).
- The Planner row read `idle` and had no `planner_not_running_note`; its own
  `brigade_status` for the Director said "waiting for the operator…", not `not running`.
- `consult_goinkyo(kind: "design")` during a draft: the Goinkyo read the draft through
  `read_plan` part 2 and quoted its last line exactly.
- A `write_plan` of 28,702 characters (84,600 bytes, 60 sections, last line a marker) was
  stored as version 3 (draft) after about 4 min 18 s. The 30,000-character limit itself was
  not exercised.
- Seen: an agy Director has no open turn between its replies, so each action it has to take
  needs one typed line first; the built-in model for the Goinkyo and the Planner does not
  follow `worker_model`.

Not measured here: macOS (measured in "agy data sources on macOS", "An agy Goinkyo and an
agy Planner") and Linux; a Claude Code or a Codex Director with an agy Goinkyo
or Planner; a slug outside the model list as accepted; a `write_plan` at the 30,000-character
limit; crit's review for a Planner without an open turn.

## Not covered

A turn's end that the watch misses, on Windows: one of the two watched runs above
missed it, and macOS, where the watch reports a commit to an open `-wal` only when
the writer closes it, reads the index by `stat` on the tick for that reason (its own
file, "What banto does with it"). Windows has no such read, because nothing here
measured a delay there; whether it needs one is open.

Linux (macOS: its own file); paid plans other than Google AI Pro; agy versions other than 1.5.26, 1.5.27 and 1.5.30 (the latter two only
where a section says so; 1.6.0 only for the workspace trust section and the Goinkyo and Planner section above); whether a running agy reads again a server or a plugin
that was added after it started; a hook that waits for the full 86400 s; `/exit`
typed during a hook's wait; a real report's steps being followed after a
continuation; a conversation's `status`
while it runs; the `-wal`-without-`-shm` state; a read during a commit; a killed agy's
effect on the one-byte read; the approval prompt for a lazy tool called without an
allow rule; two prompts sent from
two agy processes into one conversation; the first of two agy processes on one conversation
exiting before the second (on Windows; macOS has one run of it, in its own file).


Further unmeasured: a `PostInvocation` hold for the full 24 hours; thousands of
calls within one execution up to `MAX_INVOCATIONS`; whether briefing survives
compaction in one never-ending execution; a subagent finishing during a hold;
whether agy on Windows ignores the case of a listed `trustedWorkspaces` folder (its
parent-to-child inheritance was measured on 2026-12-18, below; on macOS a listed parent was
measured not to cover a child, in its own file, "An agy Worker's hooks on macOS", which also
has `PostInvocation` returning `{}` there with the 1.1.0 plugin).

The supplied run records do not establish the 67-database scan, metadata sizes,
trusted workspace path format, or subagent message files.
