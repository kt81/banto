# agy data sources on macOS (observed 2026-12-10, agy 1.5.28, Darwin 27.2.0, Apple silicon)

What the Antigravity CLI (`agy`) keeps on disk and does around a conversation on
macOS, as far as it was measured, set beside the Windows measurements in
`agy-data-sources-observed-2026-12-08.md`. The first three stages were observed on one
machine (Apple silicon, Darwin 27.2.0): the first measurement, the first two stages, was made on one day with agy 1.5.28, driven in a
PTY by `crates/banto/examples/ptydrv`, with the default model and a `~/.gemini`
created that same day. Counts are given where they matter; most facts rest on
one to a dozen runs and say so. Nothing here was measured on Linux, on Windows
with agy 1.5.28, or with an agy other than 1.5.28, 1.5.30, 1.5.32 and 1.6.1. Some rows were added by later runs on the same machine, and say their date or agy version (2026-12-11 for opening over leftovers, 1.5.30 for the follow-ups on presence and the watch, 1.5.32 for the third stage). The first four sections
(where things are, the index, presence, watching) are the first stage; "Hooks, an
MCP server and a Stop that waits" is the second, and says under which plan each
was run. "An agy Worker's hooks on macOS" is a third stage, measured on 2026-12-16 and 2026-12-17
with agy 1.5.32 (one run on 1.5.30, before agy updated itself) and the banto plugin
1.1.0, and says which of its rows ran which version. "An agy Goinkyo and an agy Planner" is a
fourth stage, agy 1.6.1, against a stand-in for the model on a GitHub runner and a Mac and then
signed in with a real model on the Mac, and says where each part ran.

"Verified" below means seen in a run on that machine. "Not measured" means no run
looked. A sentence that says "reads as" or "should" is an inference and is marked.
Paths below are synthetic examples, and no conversation id of the machine is given.

The measurement made about 25 agy launches in all: 20 in the first pass (one new
conversation and 19 resumes) and 5 resumes in a second pass (two for the file
watch, three for the `kill -9` read). **One** input called the model (a one-word
reply, in the new conversation). A resume with no input does not call the model.
The machine's `~/.gemini` held one conversation that already existed (no steps)
and the one the measurement made. The second stage's counts are in its own section.

## Where things are

Everything is under `~/.gemini/antigravity-cli` (the agy home) unless said. The
table of the Windows document holds on macOS, with these differences:

| Path | On macOS |
|---|---|
| `conversation_summaries.db` | Present. SQLite, WAL mode (header bytes 18 and 19 are both 2), page size 4096, 21 columns as on Windows |
| `presence/<conversation id>.lock` | Present, 0 bytes, mode 0600, one per conversation that has had a prompt |
| `conversations/<conversation id>.db` | Present; its own `-wal` and `-shm` exist while agy runs |
| `cache/last_conversations.json` | Present |
| `crashes/crash_<pid>_<uuid>.log` | Present, 0 bytes; created at launch, before any prompt |
| `settings.json` | Present, with the keys `model` and `trustedWorkspaces` |
| `mcp/<server>/<tool>.json` | **Not measured** (no MCP server was added) |
| `~/.gemini/config/` | Present: `.migrated`, `config.json`, `mcp_config.json` (0 bytes), `projects/default-cli-project.json` |

Seen on macOS and not in the Windows table (whether Windows has them too was
**not checked**): `brain/<id>/…` (a transcript of the conversation and its
chunks), `annotations/<id>.pbtxt`, `implicit/*.pb`, `builtin/` (53 files before
any run), `cache/conversation_metadata.json`, `cache/nux_state.json`,
`cache/onboarding.json`, `cache/marketplaces/`, `cli.log`, `log/cli-<time>.log`
(one more per launch), `history.jsonl`, `installation_id`,
`jetbox_summaries_proto.pb`, `jetski_state.pbtxt`, `last_check.timestamp`,
`updater/`.

No file in the agy home or in `config/` had a name that looks like a credential
(names only: no file with such a name was opened). The sign-in is kept
somewhere else; where was not looked for (the system keychain is a guess).

A launch with no prompt and no `--conversation` created no index row, no presence
file and no conversation database until the first prompt (one run), as on
Windows. It did create the `crashes/` file at launch.

## The conversation index

**Sidecars (verified, and different from Windows).** The `-wal` and the
32768-byte `-shm` appear about 0.2 to 0.3 s after launch, before any prompt.
After that they do not follow "present while agy runs, gone when the last agy
exits":

| Situation | Sidecars |
|---|---|
| No agy, a clean start | none |
| Short resumes of about 8 s (14 runs) | both gone at the exit, at about the same moment |
| A new conversation held for about 110 s with one prompt (one run) | **both gone about 57 s after launch, with agy still running**, still holding the index open and its presence lock |
| Two resumes held idle for about 90 s (two runs) | **both still there after a clean `/exit`**; the next short resume removed them |
| After `kill -9` (4 runs) | both left behind (in one run `-wal` 24752 bytes, `-shm` 32768 bytes); they stayed until an agy was next launched and exited normally |

So a `-wal` or `-shm` is not a sign that agy runs, in either direction: both were
seen absent with agy running and present with no agy. (Windows saw the first
once, right after a response, in one run.) The cause was not determined, and the
absence while running was seen once and not reproduced.

**Reading it (verified; two rows only).** Each read compared the whole of
`~/.gemini` (name, size, mtime and sha256 of every file; for names that look like
credentials, `installation_id` and `history.jsonl` the stat only, no content)
before and after.

| Read | State | What changed under `~/.gemini` |
|---|---|---|
| `immutable=1` | No agy, no sidecars | nothing (130 entries) |
| `immutable=1` | No agy, sidecars left by `kill -9` | nothing (164 entries) |
| `immutable=1` | agy running | nothing (150 entries) |
| `mode=ro` | agy running, sidecars present (1 run) | `conversation_summaries.db-shm` (its sha256); agy was using it too, so the reader's part cannot be told apart |
| `mode=ro` | **no agy, sidecars left behind** (4 runs: one after a 90 s idle exit, three after `kill -9`) | **`conversation_summaries.db-shm`: its mtime and sha256 changed in 4 of 4** (same 32768 bytes); the `-wal` and the main file did not change |

The write also happens with the writer alive. A separate check on a scratch SQLite
database (not agy, not `~/.gemini`; the system SQLite 3.54.0 and the bundled 3.54.1
alike): while its writer was running, the first `mode=ro` read changed the `-shm`'s
bytes (sha256) and **not its mtime**, so a comparison of names, sizes and mtimes
cannot see it. SQLite's design says why: the `-shm` is the WAL's shared index, the
first connection rebuilds it and each reader records its read position there. A
comparison by mtime is also what the Windows measurements used.

The three `kill -9` runs used the open rule banto's agy reader had when they were made
(`open_read_only_never_creating_shm` in `crates/banto-io/src/sqlite_ro.rs`, since
removed: `-wal` without `-shm` is not read; `-wal` present means `mode=ro`;
otherwise `immutable=1`), copied into a scratch program
built with the same bundled SQLite (3.54.1, rusqlite 0.43.0), two seconds after
the kill. Both sidecars were there, so it opened `mode=ro`. In those three runs
the first read changed the `-shm`'s mtime and sha256; a second read of the same
residue changed only its mtime. Both rows came back correctly each time. No agy
was running, so the write was the reader's (SQLite repairing the wal-index). This
is a write under `~/.gemini` by a `mode=ro` open that finds both sidecars and no
writer, a state the Windows measurements did not reach. Whether it happens on
Windows is **not measured**.

After the 90 s idle exit (one run), the rows read with `immutable=1` and with
`mode=ro` were the same (two rows, steps and times equal), so that once nothing
sat in the `-wal` that `immutable=1` missed. How stale an `immutable=1` read can
be while agy writes is **not measured** (as on Windows).

**Columns (verified).** The same 21 columns as Windows. `last_modified_time` is
text in the form `YYYY-MM-DD HH:MM:SS.ffffff+00:00`: **six** fractional digits in
the rows seen (the Windows document says six or seven; whether seven ever occurs
here was not looked for). A conversation with no input has
`0001-01-01 00:00:00+00:00`, as on Windows.

**`workspace_uris` (verified).** A JSON array of `file:///` URIs in a text cell,
as on Windows. For a working folder with a space, Japanese and a voiced kana in
its name under the system temporary directory, the cell held (synthetic example,
same shape):

```
["file:///private/var/folders/xx/yyyy/T/agy%20mac%20%E8%A8%88%E6%B8%AC%20%E3%82%AC/ws1"]
```

- A space is `%20`; non-ASCII characters are UTF-8, percent-encoded in
  **upper-case** hex; `/` is kept.
- **The path is the real path, not the one given.** The temporary directory is
  `/var/folders/…`, a symbolic link to `/private/var/folders/…`. The folder was
  given to agy in the `/var/…` spelling; the trust question on the screen and the
  cell both showed `/private/var/…`.
- The voiced kana (`ガ`) was in the composed form (one code point) in the cell.
  Only a folder created with the composed name was tried (see "Not measured").
- The cell of the conversation that existed before the run was 31 characters
  long (its content is not recorded here).

## Presence

On macOS agy holds a lock on `presence/<id>.lock` for as long as it has the
conversation, as on Windows, and a second agy on the same conversation takes none
("Two agy on one conversation"). Read from another process with `fcntl(F_GETLK)`
(file opened read-only, asking whether an exclusive lock over the whole file,
`l_start` 0 and `l_len` 0, would be blocked), agy's lock reads as:

```
held: type WR (exclusive), start 0, len 0 (the whole file), pid -1
```

**What kind of lock it is (verified).** The `struct flock` layout was taken from
the SDK header (`sys/fcntl.h`: `off_t l_start; off_t l_len; pid_t l_pid; short
l_type; short l_whence`, 24 bytes; Linux orders the fields differently), and the
reading was calibrated against locks of known kinds held by another process on a
scratch file outside `~/.gemini`:

| Holder (another process, scratch file) | `F_GETLK` asking exclusive | `l_pid` | other byte ranges |
|---|---|---|---|
| none | free | | |
| open only | free | | |
| POSIX `fcntl` on byte 0 | held, start 0, len 1 | the holder's pid | byte 5 free |
| POSIX `fcntl` on the whole file | held, len 0 | the holder's pid | all held |
| `flock(LOCK_EX)` | held, start 0, len 0 | **-1** | all held |
| `flock(LOCK_SH)` | held when asking exclusive; free when asking shared | -1 | all held |
| open-file-description lock, byte 0 | held, start 0, len 1 | -1 | byte 5 free |
| open-file-description lock, whole file | held, start 0, len 0 | -1 | all held |

agy's lock gave the same answer for a query at byte 0, 1, 5, 100 and the whole
file, and for a query of either kind (exclusive or shared; a shared `flock` would
read free to a shared query), and `F_OFD_GETLK` returned the same. So it is a
lock on the whole file, exclusive, and not a POSIX `fcntl` byte-range lock (whose
`l_pid` is a real pid). A conflict test made while agy already held the lock (a
try-lock on a second descriptor, released at once) was refused with `EAGAIN` for
all eight forms tried: `flock` exclusive and shared, `fcntl` exclusive on byte 0
and byte 5 and shared on byte 0, open-file-description exclusive on byte 0 and
byte 5 and shared on byte 0. **`flock` and a whole-file open-file-description
lock cannot be told apart from outside**: both gave the same answers everywhere
they were tried. `lsof` showed nothing in its lock column for agy's lock, nor for
any of the calibration holders, so it was no second means. `proc_listpidspath`
(libproc) listed every process that had the file open, whatever it held; it took
about 78 ms a call, against about 17 µs for `F_GETLK`.

**The readings (verified).** `F_GETLK` as above; libproc is the pids that have
the file open.

| State | `F_GETLK` | libproc |
|---|---|---|
| No agy; the file left over from an earlier run | free | none |
| New conversation, launched but no prompt yet | no file | none |
| New conversation, after the first prompt | held | agy's pid |
| An existing conversation resumed (16 runs, read about 5 s after the UI was up) | held in 16 of 16 | agy's pid in 16 of 16 |
| After a clean `/exit` | free; the file stays; the `crashes/` file is removed | none |
| After `kill -9` of agy (4 runs) | free at once; the presence file, the `crashes/` file and the sidecars stay | none |
| Two agy on one conversation, A first, then B | held; only A has the file open | A only |
| Same, B exits first | still held, A's | A |
| Same, A then exits | free | none |

- **The lock is created** about 0.2 to 0.3 s after launch for an existing
  conversation (polled every 30 ms), and for a new one not before the first
  prompt: it was seen around that prompt's response (one run); as on Windows.
- **Two agy on one conversation.** B shows a "Conversation already open" warning
  ("… it was already open in another CLI instance on this machine. Sending
  messages …") and is not refused. B did not open the presence file at all
  (libproc listed A's pid only), so B holds no lock. Verified once, with B
  exiting first.
- **Two agy on one conversation, A (the one that holds the lock) exiting first**
  (agy 1.5.30, one run): the lock was free 1.02 s
  after A's `/exit` and the list's ● went out while B was still open. banto's Enter
  was **not refused**, and a third agy (C) opened in a banto pane and took the lock.
  Closing C freed the lock; closing B changed nothing. With B exiting first, the lock
  stayed with A, the ● stayed, and banto's Enter was refused ("failed to open:
  already running elsewhere"); after A closed the lock was free. This is the named
  limit of invariant 4 (`AGENTS.md`): banto refuses a resume on a positive reading of
  the lock, and with A gone there is none. No detector is built. In the same run
  (agy 1.5.30, once) the three questions this paragraph first left open were
  looked at:
  - C's screen showed neither "Conversation already open" nor a warning sign, and C
    took the lock. (B's own warning, above, is the only one seen.)
  - B opened the conversation's presence file at no point. Listing B's open files
    3 s after A closed: its `brain/<id>` directory and the three entries under it,
    `conversations/<id>.db`, `.db-wal` and `.db-shm`, and `conversation_summaries.db`
    with its `-wal` and `-shm`. At 9 s and 25 s the `conversations/<id>.db*` files
    were closed and the `brain/<id>` four and the index's three were still open.
  - One input to B: B answered and still took no lock. The list showed no ●, banto's
    Enter was not refused, and a fourth agy opened and took the lock. B opened
    `conversations/<id>.db*` again after the input.

  **Why no detector was built from the files agy holds open** (agy 1.5.30, macOS;
  each item measured by listing a running agy's open files, with no model input
  unless said). The idea was to find B by what B holds open, since it holds no lock.
  None of the three candidates tells B's conversation from one nobody has open:
  - **`brain/<id>` stays open too long.** With A on conversation X, a `/resume` to
    another conversation inside A did not close `brain/X`; `/new` and `/fork` did not
    either, and the number of `brain/` directories A held went 2, then 3, then 4. A's
    presence lock was on the one conversation it was in. Opening the picker added
    none. So a refusal that read `brain/<id>` as "open" would refuse resuming a
    conversation that an agy only visited and has left. After A exited, B kept its
    `brain/<id>` open for the whole 30 minutes it was watched.
  - **`conversations/<id>.db` closes too soon.** It was open 3 s after A closed and
    closed by 9 s; 5 minutes after, B held none, and some conversations' files were
    closed where others' stayed open in the same run. A reading of it misses B for
    most of the time B is open.
  - **The presence lock is not taken by B** (above), and is the only file one agy
    holds for the conversation it is in and no other.
  The rest that was measured: `crashes/crash_<pid>_*.log` carries agy's own pid, one
  file for each live agy (three agy alive showed three), also for the agy in a pane
  banto opened; `/exit` removed it and `kill -9` left it. And a resumed conversation's
  `brain/<id>` was opened 115 to 118 ms after launch, about when the lock is taken. So
  the processes can be listed, but what they hold open cannot say which conversation
  each is in. Anyone retrying this should start from that: a reading would have to
  tell the conversation an agy is in from the ones it has been in, and nothing found
  does. The named limit of invariant 4 stays as it was written.
- **A killed agy** leaves its presence file and its `crashes/` file; the lock reads
  free at once. Unlike on Windows, the read that matters (`F_GETLK`) was run after
  the kill, in four runs. The leftover `crashes/` file was gone after the next
  launch (a count only: the names were not compared, so that agy removes old
  crash files at launch is an inference).
- **A reader that only asks `F_GETLK` did not change agy.** It was running before
  agy was launched and read the lock while agy launched and ran. In every run agy
  took its own whole-file lock, the screen and the raw output had no "already
  open" warning, and agy exited normally:

  | Reader | Runs |
  |---|---|
  | `F_GETLK` + libproc, nominal 30 ms (about 230 ms in effect, the libproc call taking most of it) | 5 (3 more runs had such a reader still alive by mistake) |
  | `F_GETLK` only, nominal 1 ms (about 1.35 ms in effect, about 6400 reads a run) | 3 |
  | nominal 100 ms | 2 |
  | `F_GETLK` only, nominal 5 ms (about 5.5 ms in effect, about 1270 reads a run) | 5 |
  | no reader (controls) | 5 |

  The first runs asked about byte 0 only; the 5 ms runs asked about the whole
  file; the answers were the same. The `F_GETLK` was Python's, not Rust's (see
  "Not measured").
- **A reader that takes a lock was not tried** at launch on macOS. The conflict
  test above ran only after agy held its lock. The Windows document found that a
  reader holding a lock at launch changed agy; whether a try-lock does here is
  **not measured**, and is not assumed.

## Watching the directory

Measured with `notify` 8.2.0's `recommended_watcher` as banto-io builds it (on
macOS this is `notify::fsevent::FsEventWatcher`), watching the agy home not
recursively. Two resumes with no input; each delay is the age of the file's
mtime at the moment the event was handled (a lower bound when the file was
written again after).

- **At launch**, about 90 ms after the PTY host started agy: events for the
  `crashes/` file and for `conversation_summaries.db-wal` and `-shm` (created).
  The files' mtimes were 7 to 11 ms old when handled.
- **At a clean exit**, about 1.5 s after `/exit` was sent and about 0.7 s before the
  process ended: events for `conversation_summaries.db-wal` and `-shm` (removed)
  and the main file `conversation_summaries.db` (its mtime 7.5 ms old).
- **A lock taken or released raises no event.** `presence/` had none in either
  run: `flock` on an existing file does not change it. (A new conversation's lock
  file is created, which would; not watched in these runs.)
- **FSEvents reports one path with several kinds at once.** At the exit a single
  `-wal` or `-shm` path was reported as `Create` and `Remove` together. The kind
  does not say whether the file now exists.
- **`kill -9` raised no event for `conversation_summaries.db` or its `-wal`**
  (3 runs; a `-wal` write 10 ms before the kill aside). The `-shm` events that
  followed were caused by the `mode=ro` read above. So an agy that dies this way
  does not move the list by itself.
- The `F_GETLK` reader polling every 1 to 5 ms raised no event.
- **FSEvents does not report a commit to a `-wal` its writer holds open, until
  the writer closes it** (measured with a stand-in writer, and then with a real
  agy, 1.5.30). With `notify` 8.2.0's `FsEventWatcher` watching a
  directory, and a SQLite connection in WAL mode held open in it: four commits,
  1.5 s apart, raised no `Modify` for the `-wal`, and the events came together
  within 10 ms of the connection closing. Watching the `-wal` by its own path did
  the same, and so did a plain file written and `fsync`ed while held open. The
  backend already runs with a latency of 0.0 and with no deferral
  (`notify-8.2.0/src/fsevent.rs`), so no setting of it shortens this. A `stat` of
  the `-wal` saw each commit within 10 to 40 ms (size 4152, 8272, 12392 bytes).
  The `kqueue` backend, given the `-wal`'s own path, reported each commit within
  the same millisecond, but its non-recursive directory watch does not look at the
  files in it, and the `-wal` is made and removed with each agy run; it was not
  adopted. Against a real agy (1.5.30, two runs, a new conversation given its first
  input; a probe with the same backend watching the directory): the only events for
  the `-wal` after the input were a `Modify(Data)` 27.3 s and 33 s after it (and a
  `Create` before it), while the `-wal` itself grew within 1 to 3 s by `stat`. The
  list showed the new row about 28 s after the input, 0.7 s after that event.
- **Not measured:** which close the real agy's late event followed (the turn's
  end, a checkpoint, or something else); and a turn's start and end beyond the
  two runs above.

## What banto does with it

The rules are the code's; the measurements behind each are the ones above, and the
Windows file ("What the list does with it") has the rest of the list's rules, which
macOS shares. Decided on 2026-12-10.

- **agy is listed on macOS** (`banto_io::agy_presence::READABLE_HERE`, which is true
  on Windows and macOS and false elsewhere). Resuming and starting an agy session
  work as on Windows. Being the Director of a Brigade did not at this stage: that
  refusal said "Windows only", so a macOS row was listed and resumable and could not
  be made a Director. The `sh` form of `banto agy install` lifted it
  (`docs/requirements/the-agents-setting.md`, "Setting agy up for a Director"; the
  refusal now says "Windows and macOS only"). Linux stayed unlisted then (it is listed since, read through `/proc`: `agy-data-sources-observed-linux-2026-12-20.md`): `F_GETLK` may not report an `flock`
  there, and a reading that always said "not open" would show a running conversation
  as stopped.
- **Alive is the presence lock.** `FileLockPresence` opens the file read-only and
  asks `fcntl(F_GETLK)` for a whole-file write lock; a conflict is *open*, no
  conflict or no file is *not open*, anything else *cannot tell*. Only *open* makes a
  row alive; the rest are shown by age. A reader that only asks did not change agy
  (counts above), and takes nothing a later agy would find.
- **The index is read as Codex's databases are:** `mode=ro` when a `-wal` exists,
  `immutable=1` when it does not (`banto_io::sqlite_ro::open_read_only`). The
  `mode=ro` read writes the `-shm`'s contents, which was measured here by hash on
  agy's own residue (4 of 4) and with a live writer on a scratch database; the
  operator accepted it as a named exception, as for Codex (`AGENTS.md`, invariant 1).
  The older rule, to refuse a `-wal` with no `-shm`, was removed on every platform: it
  protected nothing, because the residue has both sidecars.
- **The sidecars are not read as "agy runs".** `-wal` and `-shm` were gone for agy's
  last 50 s or so of one 110 s run in which agy ran and held its lock, and were left
  behind after a clean exit (after about 90 s idle) and after `kill -9`. Only the lock says it.
- **A new conversation, and every commit to the index, is noticed by `stat`.** On the
  one-second tick banto takes the size and modification time of the index and of its
  `-wal` (`banto_io::agy_index::index_stamp`) and reloads the list once when they
  differ from the last time (`embedded/agy_index_stat_watch.rs`); a reload the file
  watch asks for in the same moment takes the stamp too, so one commit is not read
  twice. The `-shm`, which is all banto's own read changes, is not stamped, and the
  stamp was identical across five of banto's reads of a database a writer held open
  (a test), so the tick does not keep itself going. A synthetic writer (a SQLite
  connection opened 5 s before its one `INSERT`, closed 15 s after it) showed the
  row in the list 1.4 s after the `INSERT`, where it took 15.9 s and 6.7 s (the writer's
  close) with the watch alone. The cost is two `stat`s a second. macOS only: Windows
  is not stamped (see the Windows file, "Not covered"). Against a real agy (1.5.30,
  banto's UI left running, an agy started outside it and given a first input, no
  write under `~/.claude` and no key pressed): the row and its ● appeared 3.49, 3.02
  and 3.07 s after the input, where the watch alone took 27.8 to 28.1 s. A separate
  `banto list --json` polled each second found the row in the index 2.6 s after the
  input, so the list was about 0.4 to 0.9 s behind the index.
- **A conversation that opened or closed is noticed by reading the lock again.**
  `kill -9` and a clean exit after about 90 s idle write neither the index nor the
  `-wal`, so the watch sees nothing when a conversation closes (above). Nor does it
  when one opens over leftovers: see the next bullet. On the one-second tick banto
  reads the presence of every agy row the list shows (about 17 microseconds a row)
  and, when a reading differs from what the list last read for that row, in either
  direction, reloads the list once (`embedded/agy_presence_watch.rs`). A row is asked
  about once while it stays different. There is no cap on the rows read; revisit it
  when a list holds hundreds. The resume guard still reads the lock again just
  before it spawns, so a list that was late never allowed a double resume.
- **Opening over leftovers wrote nothing the watch counts (measured on 2026-12-11,
  agy 1.5.28).** With `-wal` and `-shm` left by a `kill -9`
  or by the idle exit, an agy started on another conversation changed only a crash
  log and the `-shm`, not the index and not the `-wal` (a probe watching the
  directory, 2 runs); the list showed no ● for 15 s and more in 5 of 5 starts, one
  of them at 8.7 s. Until then the ● had depended on an unrelated reload, which
  anything under the watched Claude directories causes (reproduced without agy, with
  a stand-in that held the lock: no ● for over 10 s, then ● about 0.6 s after a
  write under the Claude home). With no leftovers the `-wal` created at launch
  reloaded the list about 0.2 s after agy took its lock, 12 of 12 within 1 s. That
  margin is a race: a lock taken later than the reload would have failed the same
  way (not measured).
- **Windows has no such tick.** A kill was not measured there, and an exit there always
  wrote the index.

## Hooks, an MCP server and a Stop that waits (second stage)

Measured on 2026-12-10 on the same machine, with the same driver, under agy 1.5.28.
Every plugin, hook script and MCP server was a stand-in made for the measurement
(a Python waiter, a probe server that answers `initialize` and one tool); no
banto binary was run against agy. "Verified" means seen in a run; a sentence that
says "reads as" is an inference. No conversation content, account name or email
is recorded here, and conversation ids are cut to their first 8 characters.

**Which plan.** The first stage (20 launches, one model input) has no record of the
banner's plan label in its report, so this file cannot say which plan it ran
under; the second stage's report cites a note that it was a free account, which is
second-hand and not an observation of the banner. **All 15 model inputs of the
second stage ran under a paid plan**: the banner showed a paid-plan label on every
launch of it, from the first. (The cap on inputs was lifted during the long-wait run,
after the account became a paid one; the runs after it stayed at the planned 15.) No `503` was seen in the second stage, so what agy does on a `503` is
known from the Windows file only, and from neither plan here. The model was the
default throughout (the status line read `auto · Gemini 4 Hydrogen · low`); `/model`
was never used.

**Inputs.** 15 model inputs, counted from the driver's own input log (`/mcp` and
`/exit` are not counted), no retry and no typo: 4 in the hook and MCP shape runs, 2
in the resume run, 2 in the long wait, 1 and 1 in the two Esc runs, 1 in the
timeout run, 2 in the pane-close run, 1 in the `kill -9` run and 1 in the control
that shows the approval screen.

### MCP registration

- **The command is `agy mcp add [flags] <name> <command> [args...]`, flags before the
  name.** `--` is not needed for a command that starts `/bin/sh -c '…'`: it is
  accepted without it and stored identically, and with it `--` is accepted and not
  stored. The entry is stored as `command` plus an `args` array.
- **agy expands nothing.** Not when the server is added (a variable set in the
  `add` environment is stored as the literal `$NAME`) and not when it starts: a
  command `"$VAR"` ended as `✗ "$VAR" is not installed or not on PATH`, and an
  argument `$VAR` arrives as the literal text. A command given as one string with
  spaces (`"a b c"`) is run as one file name (`fork/exec …: no such file`): agy
  starts no shell of its own.
- **The shape that works** is `/bin/sh -c 'if [ -n "${VAR-}" ]; then exec "$VAR"
  _agy_mcp; fi'`, with the path to the program in an environment variable agy
  inherits. It ran with a plain path and with a path containing a space, `$`, a
  backtick, `'` and `"`. With the variable unset `/mcp` shows `✗ … connection
  closed: calling "initialize": EOF` and nothing crashes; with it pointing at a file
  that is not there it shows `✗ … /bin/sh: <path>: …`. The `sh` is replaced by the
  program (`exec`), so the server's parent is agy.
- **The server's process.** Parent agy; its process group is agy's own; its working
  directory is the workspace's real path; the variables of the environment pass.
  It was started about 3 s after agy started, and **started again when `/mcp` was
  opened** (the old one saw its stdin close).

### Hooks

- **A hook command is run through `sh -c`**, from the plugin's folder
  (`~/.gemini/config/plugins/<name>`), not from the workspace (the workspace is in
  the hook's stdin: `cwd` and `workspacePaths`). All of these ran:
  `scripts/hook.sh`, `./scripts/hook.sh`, an absolute path, `sh scripts/hook.sh` and
  `/bin/sh scripts/hook.sh` (the first run was nine plugin variants of three firings
  each).
- **The execute bit.** A bare `scripts/hook.sh` needs it: mode 0755 without a shebang
  ran; mode 0644 with a shebang and mode 0644 without one both failed with
  `sh: scripts/hook.sh: Permission denied`, exit 126, and the hook did not run. A
  shebang is not needed (`sh -c` reads the file). `sh scripts/hook.sh` and
  `/bin/sh scripts/hook.sh` need neither (mode 0644, no shebang, ran).
- **A hook that fails shows nothing on the screen**; the turn goes on. The record is
  `~/.gemini/antigravity-cli/log/cli-*.log` (`command_hook_executor.go` with the
  stderr, and `provider.go` with `… failed … exit status 126`). Output of `{}` is
  accepted as no decision, and a failing stand-in falls through harmlessly.
- **Events and stdin.** `PreInvocation` (11 keys in stdin) once per model call, so
  twice in a turn that calls a tool; `Stop` (the 14 keys of the Windows file);
  `SessionStart` (9 keys) only in a **new** conversation, together with its first
  `PreInvocation`, at the first user input and not at launch. Hooks of one event run
  one after another (about 0.1 to 0.3 s each). Key names only were recorded.
- **The hook's process.** Its parent is agy. It is **its own process group leader**
  (group id equal to its pid), unlike the MCP server. Its stdin and stdout are pipes.
  Its environment is agy's (every variable passes) plus `ANTIGRAVITY_CONVERSATION_ID`.
  Arguments with quotes arrive with the quotes removed by the shell and nothing
  expanded.
- **After a resume** (`--conversation <id>`): no hook fired in 20 s before any input and
  `SessionStart` did not fire on the resume; after the first input both `PreInvocation`
  and `Stop` arrived, with the same conversation id. The resumed screen showed the
  earlier exchange. So a resumed pane that has taken no input gives no hook signal.
  (A new conversation has no presence lock until its first input, as in the first
  stage.)

### `--settings`

- `agy --settings '{"permissions":{"allow":["mcp(<server>/*)"]}}'` started with **no
  approval screen**; the status line read "Auto mode: edits & safe commands
  auto-approved", and an MCP tool call ran unattended.
- Without it (one input) agy showed a per-call screen, "Allow calling this tool?",
  with six choices (yes; yes, always in this conversation; yes, always, persisted to
  `settings.json`; and the three "no"), and reported `blocked` with
  `kind=permission`. It was cancelled with Esc; nothing was persisted (agy's
  `config:*` files were identical by hash).

### A Stop hook that waits

The waiter was `agy → sh → a Python waiter → sleep`, with the hook and the `sleep` in
the `sh`'s process group and the MCP server in agy's. `timeout` in `hooks.json` was
86400 unless a row says otherwise.

- **A long wait is not cut.** 330.0 s with a beat every 30 s, and it ended only when
  released.
- **What is typed is queued.** The screen showed `▸ <text> (alt+m to send immediately)`
  and "Press up to edit queued messages". No `PreInvocation` came while the hook ran,
  and right after the release the line ran as a new turn (one model input).
- **Esc during the wait killed the whole process group of the hook with `SIGKILL`**: the
  `sh`, the waiter, the `sleep`, and a subshell in the same group that had traps for
  HUP INT QUIT ABRT USR1 USR2 PIPE ALRM TERM were all gone within 2 s, and **no trap
  line was written, no handler ran**. The MCP server was untouched. agy's log:
  `Cancelling in-progress response … CancelCascadeInvocation …
  (killBackgroundTasks=false)`. (Two runs.) A waiter that is to clear its own mark
  on a signal cannot do so.
- **The `timeout` running out** (set to 25 s) did the same: by 28 s the `sh`, the
  child in its group and the `sleep` were gone, no trap line, and the turn ended
  normally.
- **Closing the pane in the middle of a wait:** agy exited 0 within about 1.9 s, its
  presence lock was free at +1.1 s, and the `sh`, the waiter and the MCP server were
  gone within 1 to 3 s with no handler trace. A resume of the same conversation
  afterwards worked, and its first input gave `PreInvocation` and `Stop`.
- **`kill -9` of agy in the middle of a wait:** the presence lock was free at +1.0 s
  with no holder. The MCP server died with agy within 1 s, but **the hook's group
  survived as an orphan** (its `sh` with parent 1, the waiter, the `sleep`), kept
  running and finished its 90 s wait on its own; its later write to stdout got
  `BrokenPipe`.
- **Who holds the presence lock while a hook waits:** `F_GETLK` reported a whole-file
  write lock (`type 3 (write), start 0, len 0, pid -1`) and `lsof` showed **agy
  alone** holding the file open: not the hook, not its children, not the MCP
  server. So after a `kill -9` the lock is free at once although the children live.
- **A hold mark file** the waiter wrote stayed after Esc, the pane close and
  `kill -9` (nothing could remove it). The presence lock, not a mark, said agy was gone.
- **Windows differs:** the Windows file records that after Esc and after a `timeout` the
  waiter's process was left running (42 minutes after an Esc, 180 s after a
  timeout). On macOS the same two were killed with the group. The kill of agy was
  not measured on Windows.
- **Not tested:** a hook that moves a child out of its group (`setsid`) or a
  double-forked daemon, so whether such a child survives the kill is not known; and
  the default `timeout` when `hooks.json` gives none (every run set one).

### What the pane reports (OSC 7501)

Read from the raw output of the runs above, with `AGY_CLI_OSC7501=on` and
`AGY_CLI_OSC7501_MESSAGES=brief` (no input of its own).

- agy did **not** send the `?` query in that case; it sent reports. In every run:
  `blocked` with `kind=auth` at +0.14 to +0.47 s after launch (the `msg` base64, 24
  bytes), then `idle`. Then `working` at an input, `done` (with a
  `msg`, 20 bytes) when the turn ends, `blocked` with `kind=permission` when the
  approval screen shows, and `idle` twice a few seconds later.
- **During the 330 s wait there was no report**: the state stayed `working` until `done`,
  after the release. On Esc in the wait, `done` came at the Esc instant and `idle`
  later. On closing the pane, `idle` at the hang-up instant.
- Control with neither variable and no plugin or MCP server (`--no-defaults`, 0
  inputs): agy wrote `ESC ] 7501 ; ?` at +0.144 s and nothing else, so the query is
  how it asks whether to report.
- **How long `blocked kind=auth` lasts** (22 starts of the T3 stage, read from the raw
  output and the driver log, 2026-12-12): the first report was `blocked kind=auth` in
  all 22, at +0.125 to +0.467 s, its `msg` "Sign in required" every time. `idle` came
  in a read of the pty of its own, 48-50 ms later in 19 starts and 15 ms later in
  one, **1.5 s later in one and 2.5 s later in one** (agy drew its spinner every 100
  ms meanwhile). The slowest `idle` came +2.716 s after launch. So the 0.05 s is
  the usual and not the rule, and a pane read as waiting for the length of it can be
  read so for seconds. The `msg` does not tell a signed-in agy from a signed-out
  one: all 22 were signed in. What a signed-out agy reports was not measured.
- Why `blocked kind=auth` comes first at every start is not known. agy's log says
  `Not reloading plugin MCP servers: cannot get the signed-in user: … not logged into
  Antigravity`, although model calls worked. Whether it changes when logged out was
  not tried.
- The Windows file says agy was seen to send `idle`, `working` and `done` and never
  `blocked`. On macOS `blocked` was seen, with both kinds above.

### `~/.gemini` before and after

A snapshot (name, size, mtime and sha256 of every file under `config/`; the top
level of `antigravity-cli` with sha256 for non-database files; one level down names
and sizes; no file named for authentication was opened) before the second stage and
after it.

- **`config/`:** only `mcp_config.json` differed, in bytes only: 0 B to 23 B
  (`{"mcpServers": {}}`), and the same by meaning (no servers). `config/plugins/`
  did not exist before; the measurement made it, removed every plugin it placed, and
  then the directory. No file under `config/` carries the key `trustedWorkspaces`
  (a `grep` count of 0, none changed): it did not grow there; whether it lives
  elsewhere under `~/.gemini` was not searched.
- **agy's own writing:** 12 new conversations (`conversations/<id>.db`, `brain/`,
  `annotations/`, an empty `presence/<id>.lock`), and growth in `history.jsonl`,
  `jetbox_summaries_proto.pb`, `cache/conversation_metadata.json` and
  `conversation_summaries.db`. agy **removed**, itself and at its start, the first
  stage's `crashes/crash_<pid>_*.log`, the `-shm` and `-wal` of a conversation and of
  `conversation_summaries.db`, and 31 old `log/cli-*.log` (54 new ones were made).
- **What agy left that is not its working state:** after `agy mcp remove`, a copy of
  the tool's description stayed at `antigravity-cli/mcp/<server>/<tool>.json` (114
  bytes each, three servers; the model listed one in a turn as an explored file).
  Empty `antigravity-cli/plugin_data/<plugin>` directories appeared after the first
  hook runs and were not there at the end (`plugin_data/` was empty); when they went,
  and what removed them, was not looked at. The measurement then deleted the three
  copies with their directories and the two parent directories, which were empty
  by then (approved), after confirming that agy
  was not running and that neither `mcp/` nor `plugin_data/` had existed in the
  first snapshot; nothing else was deleted. `banto agy uninstall` removes the first
  kind for banto's own name (`docs/DISCIPLINE.md`, Appendix A).

## An agy Worker's hooks on macOS (third stage)

Measured on 2026-12-16 and 2026-12-17 on the same machine, with `ptydrv`, with the banto plugin
at 1.1.0 (`banto agy check` answered ready) and agy 1.5.32 unless a row says
1.5.30: agy updated itself from 1.5.30 to 1.5.32 minutes into the stage, so the one run
before that update (a plain agy) is the only one on 1.5.30. The hook behind
`BANTO_AGY_HOOK` was, except in the rows that say it was banto's own hook, a stand-in that
recorded the structure of what it was given (never the content) and answered `{}` or a
`force_continue`; the model was the default throughout, except in the last run (the rows
on a Worker held by banto's hook), which used `gemini-4-hydrogen-low`. Settings that agy reads (`settings.json`, `mcp_config.json`) did not change in
any run. No conversation id, account name or email is recorded here.

**What this stage covers:** the hooks and the launch an agy Worker is made of, on macOS,
first with a stand-in for banto's hook and then with banto's own hook holding the Worker
(the rows from "An agy Director and an agy Worker" on).

- **A plain agy with the 1.1.0 plugin** (1.5.30, no `BANTO_AGY_*` variable): the hook
  answered `{}` to `PostInvocation` and nothing was added to the turn: no extra step, no
  warning, no delay. agy's log has two `loaded 1 named hooks from 1 hooks.json file(s)`
  lines and no warning about a hook.
- **What `PostInvocation` is given** (1.5.32): eleven keys, the same as `PreInvocation`:
  `artifactDirectoryPath`, `conversationId`, `cwd`, `hookEventName`, `initialNumSteps`,
  `invocationNum`, `lastUserInput`, `modelName`, `rootConversationId`, `transcriptPath` and
  `workspacePaths` (an array of one). `artifactDirectoryPath` is
  `~/.gemini/antigravity-cli/brain/<conversation id>` and `transcriptPath` is
  `<that>/.system_generated/logs/transcript_full.jsonl`. `Stop` has fourteen: the same
  without `initialNumSteps` and `invocationNum`, with `continuationActive`, `error`,
  `executionNum`, `fullyIdle` and `terminationReason`; at an ordinary end they were `0`,
  `true` and `NO_TOOL_CALL`.
- **The hook is called after the response is in the transcript.** At every `PostInvocation`
  the transcript already held the last `PLANNER_RESPONSE`. Whether agy calls it after an
  empty model output, which it retries, was not measured.
- **`force_continue` from `PostInvocation`:** 18 in a row, one every 2.0 to 2.7 s, each with
  a `systemMessage` that the transcript recorded as a `SYSTEM_MESSAGE` row (18 rows); the
  19th answer, `{}`, ended the turn and `Stop` came. Nothing stopped it at 10, the limit
  `Stop` has. A continuation is one `PreInvocation` and one `PostInvocation`.
- **A hold of 600.2 s** in `PostInvocation`, with `timeout` 86400: not cut. A child in the
  hook's process group and a child that had left it with `setsid` were both alive for all of
  it. When the hook then ended by itself, both were gone within 25 s, with no kill from the
  stand-in; who removed them was not measured.
- **Esc during that hold:** the screen said `Interrupted · What should Antigravity CLI do
  instead?`; the hook was killed by `SIGKILL` with its process group (eight signals were
  trapped and none arrived), as in the `Stop` rows above, and the `setsid` child lived on
  with parent 1. agy took the next input normally and fired neither hook again for the
  Esc. The pane's report went from `working` to `idle` 0.12 s after the Esc, so a hold that
  Esc ended does not leave the pane reporting `working`.
- **An agy Worker's launch.** `agy -i "<first line>" --mode auto --model <slug> --settings
  '{"permissions":{"allow":["mcp(banto/*)"]}}'` was run directly with a Worker's
  variables set (`BANTO_BRIGADE`, `BANTO_MEMBER`, `BANTO_ROLE`, the parent's config and data
  directories, `BANTO_AGY_MCP`, `BANTO_AGY_LAUNCHED_AT_MS`): the model slug was accepted,
  the first line was typed as the first input, the `--settings` rule worked (banto's tools
  ran with no approval screen), and banto's MCP server answered `check_messages` and
  `brigade_status` as `worker-1`, a Worker of brigade 1. Its first turn fired
  `PreInvocation`, `PostInvocation`, `PreInvocation`, `PostInvocation`, `Stop`.
- **A Director as banto starts it, with a Claude Worker** (banto's own hook this time): the
  Director's `Stop` held, and the Worker's report started the Director's next turn about one
  second later with nothing typed.
- **Trust** (1.5.32). agy asks `Do you trust the contents of this project?` for a folder
  listed nowhere, and the match is a **case-sensitive comparison of the whole path**:
  a folder under a listed one asked (two cases: one under a listed parent, one under a
  listed project folder), and so did the listed folder itself spelled with another capital
  (the volume ignores case). A listed parent does not cover a child. Which spelling agy takes for the folder: the one
  `getcwd` returns (the real spelling) unless `PWD` names the same folder, in which case
  `PWD`'s own spelling; a `PWD` that names another folder was ignored in two cases (a
  listed parent, an unlisted temporary folder). A banto started from a path with a capital
  the folder does not have therefore got agy asking about that spelling. How agy decides
  that `PWD` names the same folder (`stat` or `realpath`) was not measured, nor whether it
  drops a trailing `/`, nor which spelling a conversation records for it.
- **Rows `decide` has to read** (`auto-relay.md`, "The evidence of idleness"), counted over
  the 39 conversations agy had on the machine, 248 rows, none broken: `GENERIC` with
  `status` `CANCELED` (2 rows: an Esc while a tool ran in the foreground) and `ERROR` (4
  rows: an MCP tool answered with an error, in two conversations; 30 more were made
  on purpose in a later run by calling banto's `update_progress` with arguments it
  refuses, and each was written the same way); a `PLANNER_RESPONSE` with `status`
  `CANCELED` (1 row: Esc during generation; `decide` does not read a response's status);
  and a row of type `ERROR_MESSAGE` (3 rows, each `status` `DONE`, with `error` and
  `content` keys, `content` being `Error: ` and the text of `error`). Each `ERROR_MESSAGE`
  came straight after a `PLANNER_RESPONSE` that had `thinking` and neither `content` nor
  `tool_calls` (agy's empty model output, which it retried), and straight before a
  normal response, in one turn. One more such sequence was seen in a later run (1.5.32);
  whether a hook ran between its rows was not looked at. Two runs made to cause it
  (71 shell commands, then 80 calls to banto's MCP tools) produced none. The agy version that wrote the first three is not settled: one is from the
  day of this stage (1.5.30 or 1.5.32), two are from 2026-12-12 and their version was
  not checked. Of the 116 `PLANNER_RESPONSE` rows in those conversations, 89 ended a turn
  and every one had `content`; the 3 without `content` and without `tool_calls` were
  never the last row of a turn. The Windows file has an `ERROR_MESSAGE` as well, from a
  hook injecting a message, with an empty `content`: another cause.
- **Background tasks** (the rows `decide` waits for). `GENERIC` with `status` `RUNNING` is
  never rewritten and no row for the same step follows. A message in `messages/` from
  `<conversation>/task-<step>` ends it, in the seven cases tried: finished, failed,
  `SIGKILL`ed, `SIGTERM`ed, killed from `/tasks`, and an Esc with the task alive (twice).
  Finished, failed and `SIGKILL`ed ones come with `priority` `HIGH`, and agy starts a turn of
  its own; killed from `/tasks` or `SIGTERM`ed ones come with `LOW` and `hideFromUser: true`,
  and wait in `messages/undelivered/` for the next typed input. After an Esc that interrupted
  a turn agy starts no turn of its own either, so such a message waits in the same way. The
  `messages/` directory, `read.json` and `undelivered/` are in the same places as on
  Windows; `subagents/` was not created.
- **An agy Director and an agy Worker, banto's own hook** (agy 1.5.32, both on
  `gemini-4-hydrogen-low`, `--mode auto`, a build of banto whose only change was that
  `agy_worker_supported_here()` is true on macOS, run under `ptydrv` with a throwaway
  config and data directory; `banto agy check` answered ready and plugin 1.1.0 was unchanged).
  The Worker started from the launch above with no approval screen and read its first mail at
  once. The Director sent it 26 messages; the first 12 were commands to run, mostly `cargo` (one was `git diff --stat`). The Worker
  received all 26 and answered 25: the one it did not answer was the one an Esc cut off
  while its tool ran (below). Whether the `cargo` runs succeeded was not read. Over the
  run the Worker's transcript has 108 `PLANNER_RESPONSE` rows
  and the Director's 88, no row without `content` and without `tool_calls` in either, and no
  `ERROR_MESSAGE`. The sequences in the row above that begin with an empty output
  did not occur, so what banto does after one was not tried on a real agy here.
  - **The Worker waited in `PostInvocation`, not in `Stop`.** The member's `Stop` mark stayed
    empty from first to last, and the `PostInvocation` mark rose to 50. One turn, from its
    first `USER_INPUT` to the next one the operator typed, held 21 `SYSTEM_MESSAGE` rows,
    some of them background-task reports, so not all 21 were mail wakes. That the waiting went
    through `PostInvocation` rests on the two marks above: the `PostInvocation` one rose and the
    `Stop` one stayed empty; 21 rows are more than the 10 continuations `Stop` allows.
  - **Mail that arrived while a background command ran** (`sleep 90`, agy started it in the
    background and the Worker said it was waiting) was read after the command ended: the
    command's report and banto's nudge came as two `SYSTEM_MESSAGE` rows at the same second,
    and one response read both. The mail did not wake the Worker before that. Two commands
    sent one after the other in another run were started side by side and the second mail
    was read during the first command's sleep, so that run says nothing about the order.
  - **An Esc during the hold:** within a second the waiter's mark and the no-recatch mark
    were written and the turn was recorded as not open; the pane said `idle · no turn` and
    the Director's `brigade_status` said `no open turn — type a line in its pane or replace
    it`. banto did not see the Esc: the hold was ended by the tick that read the pane no
    longer `working`. No new hold was set (its generation did not move; the hook's process was
    not watched in this run, and after an empty Enter in the same state it was gone within a
    second). The next mail did not wake the Worker: the tile went to `waiting · no turn` and the
    Director's `send_to_peer` said the Worker had no open turn and would not wake
    automatically. About a minute later the Worker still had not moved. One line typed into
    its pane started a turn that read the mail, answered it and put a hold up again, and
    the next mail was handled through `PostInvocation`.
  - **An Esc while a tool ran in the foreground** (a `sleep 6`, the Esc 0.5 s after the call
    was written): `GENERIC` `CANCELED`, no response after it, no hold, `idle · no turn`;
    after one typed line the Worker held again and the next mail woke it.
  - **An error from banto's own tool** (a `send_to_peer` to a name that does not exist):
    `GENERIC` `ERROR`, and the Worker went on, reported the cause and held again; the next
    mail woke it. An error row is not an end.
  - **An Esc while a background task ran** (`sleep 40`, the Esc 0.2 s after the task's
    `RUNNING` row, before any response): no hold, `idle · no turn`; the task finished and
    its message landed in `undelivered/`, and **agy started no turn of its own**. A mail sent
    then gave `waiting · no turn` and nothing for 45 s. One typed line was read together with
    the task's message and the mail, and the Worker held again. Two earlier tries at the same
    Esc came after the final response was written and changed nothing (the screen said `press
    esc again to rewind`).
  - **A Director's `Stop` hold with a Worker that has no open turn and unread mail:** the
    hook was alive for about 5 to 6 s (watched every 0.5 s) and answered, where a Director
    with its own unread mail got `{}` at once and no hold.
  - **Trust from a path spelled with capitals the folder does not have** (a second banto,
    started with `PWD` `/Users/<name>/Projects/<folder>` while the folder is `projects`):
    `n` started an agy in the real spelling with no trust screen, `PWD` in agy's environment
    was the real spelling and the log's `workspaceDirs` too, and `settings.json` was
    unchanged. That is what the `PWD` rule above leads to once banto sets `PWD` itself; the
    run before it, where banto passed its own `PWD` on, got the screen.
  - **Not done:** a sub-agent finishing during a hold (the Worker's briefing forbids
    sub-agents and it refused).
- **Not measured in this stage:** a Claude or a Codex Director's agy Worker; the hold
  longer than 600 s; Windows with agy 1.5.32; whether agy fires `PostInvocation` after an
  empty model output; what banto's hook does after one (no empty output occurred in the run
  with banto's hook); a `RUNNING` step that never gets its message (the seven cases all got
  one).

## An agy Goinkyo and an agy Planner (fourth stage, agy 1.6.1)

The parts before "Signed in, with a real model" were run on 2026-12-19 and 2026-12-20
**against a stand-in for the model, never a real one**: agy
in its API-key mode with a placeholder key (`GEMINI_API_KEY`), its model endpoint
(`GOOGLE_GEMINI_BASE_URL`) pointed at a local stand-in that answers each turn with scripted
tool calls, and every other connection sent to a proxy that refuses it. Each run had a
throwaway home, where `banto agy install` and `banto agy check` ran first and agy's
`settings.json` named the work folder as trusted (so no trust screen). An e2e scenario of
banto's own drove the UI in a PTY (not checked in). Where it ran: GitHub's `macos-latest`
runner (image `macos-26-arm64`, macOS 26.7.3) and a Mac (Apple silicon, Darwin 27.3.0), one
run per role on each, with the same scenario on GitHub's `windows-latest` (Windows Server
2025) beside it for comparison. Every run below used agy 1.6.1. The behaviour built on it is in
"The `agents` setting", "agy as a Goinkyo and a Planner (Windows, macOS, Linux)".

**A Goinkyo (15 checks, all passed on the runner and on the Mac).** An agy Director with
`inherit` and one agy Worker.
- The first launch had the command line banto builds for a new one (`-i`, `--mode auto`,
  `--model`, `--settings`). Its first turn read the request file the briefing named, which
  came back whole, and answered the Director with `send_to_peer`.
- After its turn it was held (`hold_generation` equal to `wake_waiter`, `agy_turn_open` 1), and
  a mail woke it; the Worker beside it was held and woken the same way. `brigade_status`, as the
  Director, the Goinkyo and the Worker each read it, never showed a live member as `not running`.
- `write_file` and `edit_file` were refused by the deny with `permission check failed for
  write_file "<path>"` (the same words on the Windows runner with 1.6.1), and no file was made
  or changed; `grep` and `ls` ran through the shell. A sub-agent started with `invoke_subagent`
  had its `write_file` refused by the same rule.
- After an Esc: `agy_turn_open` 0, the tile read no turn, and `brigade_status` and the note
  `send_to_peer` returned both said `type a line in its pane, or dismiss and consult again`. The
  hook processes went from 3 to 1 with none left orphaned. One typed line revived it.
- After a banto quit and start it was resumed with the whole `--settings` and no `-i`,
  `--mode` or `--model`; the deny still held and `grep` ran.
- `dismiss_goinkyo` then `consult_goinkyo`: the old conversation was archived, and the new row
  bound the conversation its briefing named, which differed from the old. One old agy process
  was still there right after `dismiss_goinkyo` answered (on both runners and on the Mac); on the
  Mac, where it was also looked at later, none was left once the Director had read the answer.

**A Planner (19 checks, all passed on the runner and on the Mac).**
- The first launch had the same command line, and the first step read the request file under
  the data directory's `mcp/planner/`.
- A one-line Japanese message started a turn, twice.
- A `write_plan` of 12,428 characters was stored unchanged, F5 showed `Draft, version 1 —
  awaits your approval`, and `read_plan` returned the last line (in its second part).
- Approval with `A` in F5 (`approved_via` `key`), then version 2 (`planner_released`) and the
  report of `release_plan`.
- A `write_plan` of 29,433 characters (78,771 bytes) was stored unchanged as version 3. With the
  stand-in answering at once, the typed line to the stored row took 6.7 s on the runner (6.7 s
  on the Windows runner) and 6.8 s on the Mac.
- The deny and the shell search, before and after a restart; the resume line as for the
  Goinkyo.
- After an Esc: no turn on the tile, hook processes from 2 to 1 with none orphaned, and the
  sentence `type a line in its pane` with no "replace". `brigade_status` read the Planner
  `idle`, never `the Planner is not running`.
- A Goinkyo consulted during the draft read it through the second part of `read_plan`, quoted
  its last line, and was archived after `dismiss_goinkyo`.
- `close_planner` archived the conversation and exported the Plan under `plans/` (463 bytes).

**Approval screens.** agy asked in its pane, and the scenario answered `1` each time; no allow
rule for them was set. Two kinds were seen:
- `File access`, `Reason: outside workspace`, `Allow access to this file?`, before reading the
  request file banto writes for the role, which lies under banto's data directory, outside the
  workspace. On macOS it came at the first read of each new conversation: twice in the
  Goinkyo run (the first consultation and the one after `dismiss_goinkyo`) and twice in the
  Planner run (the Planner's request and the reviewing Goinkyo's). Two more runner runs
  repeated the dismiss-then-consult step six more times each, and every new Goinkyo got it. The
  Windows runner never showed it.
- `Command`, `Requesting permission for: <command>`, before each shell command: `grep` and `ls`
  in the first turn and `grep` after the restart, on macOS and on Windows alike.

That made 5 a run for each role on the macOS runner and on the Mac, and 3 on the Windows runner.
The Windows live runs (signed in, agy 1.6.0, a real model; the Windows file) record no approval
screen, and the signed-in run on the Mac (below) showed none either. So the screens go with
the API-key mode or with the stand-in, not with macOS (an inference); which of the two was not
measured.

**Connections the proxy refused.** In the Planner run, 121 on the macOS runner and 108 on the
Windows runner. On the Mac, 111 in the Goinkyo run (to agy's auto-updater, `play.googleapis.com`
and `www.gstatic.com`) and 102 in the Planner run (the last two only). A connection that does
not go through the proxy was not watched.

**Read only after a typed line (counts only).** After `dismiss_goinkyo` then
`consult_goinkyo`, the new Goinkyo's answer was delivered every time, but the agy Director did
not read it until a line was typed in 9 of 15 tries on the macOS runner (three runs: 0 of 1,
6 of 7, 3 of 7), in 3 of 15 on the Windows runner (1 of 1, 1 of 7, 1 of 7) and in 1 of 1 on the
Mac. In the Planner run, the Director read the Planner's and the Goinkyo's reports without a
typed line 0 times, on all three. Signed in with a real model (below), 0 of 1.

**Around the runs on the Mac.** The Mac user's own `~/.gemini` held no file newer than the first
run. The directory that holds the agy executable (`~/.local/bin`, outside the throwaway home)
changed its mtime and ctime to the same second as the last run's auto-updater line in agy's
log, and none of its entries changed. That agy's updater touched it is an inference.

**Signed in, with a real model (2026-12-20, on the Mac, one run of each step).** agy 1.6.1 in
its signed-in mode. banto was built in release from this change (schema 29, plugin 1.1.0) and
used its default data directory, `~/Library/Application Support/banto/`. The Brigade had an
agy Director and one agy Worker, the Goinkyo and the Planner at `inherit` with no model set,
and `plan_reviewer = "crit"`. Approval screens, the model a pane showed and the Planner's
conversation were read off the screen; the rest from banto's database (opened read only), the
processes' command lines and `panes.log`.
- **No approval screen at any step**: not when the Goinkyo or the Planner started, not when the
  Goinkyo read its request file (under the data directory: outside the workspace, in a path
  with a space), not for `rg`, `ls` and `grep` after the restart, and not when the new
  Goinkyo read its request after `dismiss_goinkyo`.
- **The Goinkyo** was launched with `-i "Read the request file named in your banto briefing,
  then answer it." --mode auto --model gemini-4-neon-high --settings
  {"permissions":{"allow":["mcp(banto/*)"],"deny":["write_file(*)"]}}`. The Director read its
  first answer (6,029 characters) 3 s after it came, with no typed line. Then the Goinkyo was
  held (`hold_generation` equal to `wake_waiter`, `agy_turn_open` 1).
- **After a banto restart** it was resumed with `--settings` (the allow and the deny) and
  `--conversation <id>` and nothing else. One typed line brought it back, and the shell ran
  without approval. The resumed conversation ran on agy's default model (a Helium model on
  that Mac), not on `gemini-4-neon-high`, as a resume without `--model` was expected to ("The
  `agents` setting", *A new one's launch*).
- **`dismiss_goinkyo` then `consult_goinkyo`**: the new row bound a new conversation and the
  old one was archived. The new Goinkyo showed a Neon model, and the Director read its answer
  (4,862 characters) with no typed line.
- **The Planner** held a conversation of several turns in Japanese on a real task and stored
  its Plan with `write_plan`, never as an artifact: version 1 of 15,005 characters, then 23,542,
  27,510 and 29,251 characters (45,714 bytes, 35 headings), the last whole to its end marker.
  From the Director's request to version 2 took 4 min 17 s, spent on the turns before the
  Plan; the store itself was quick. Versions 1 and 4 were approved in crit (`approved_via`
  `crit`). A Goinkyo consulted again quoted the last line of version 4 word for word.
  `close_planner` archived the Planner's conversation and exported the Plan under `plans/`
  (46,567 bytes), whole to its end marker.
- **Seen besides.** Once the Brigade went quiet, the quiet rule (5 s) ended the agy Director's
  hold, and a notice that came after it did not wake the Director: the Plan's approval in crit,
  for version 1 and for version 4. Its tile read `idle`, as a held one does. That reads as the
  specified behaviour ("Auto-relay", "Waking an agy Director"), an inference from the code and
  the times: the write that ended the hold is not in `panes.log`. It was seen on Windows too.
  Separately, the agy Director once exited with code 0 one second after input; banto closed
  the Brigade's other panes and started them all again (`PtyExited` and `HangUpPty
  by=PtyExited` in `panes.log`), and the Planner's hold ended with it (`agy_no_recatch` 1).
  Why the Director exited was not found.

**Not measured in this stage:** crit's review for a Planner with no open turn; a signed-in
run more than once, and with a model set in `[brigade.agy]`; the quality of an agy Goinkyo's or
Planner's work; a Claude Code or a Codex Director with an agy Goinkyo or Planner; a
`write_plan` at the full 30,000-character limit; Intel Macs.

## Not measured

- **`F_GETLK` called from Rust against a real agy.** The reading above is
  Python's (`fcntl.fcntl`). banto's reader, `banto_io::agy_presence`, has been run
  only against a holder process of known lock kinds (all six kinds read as held
  while held and free after) and not against agy.
- **banto's list, resume and presence watch against a real agy on macOS.** The
  reader, the gate and the watch are tested with synthetic files and a fake probe; the
  list was not run beside a real agy after they were written, and the watch's
  one-second tick was not timed against a real `kill -9`, an idle exit, or a start
  over leftovers.
- **A start over leftovers on Windows**, where the same race between the reload and
  the lock may exist; the lock is not watched there.
- **Two agy on one conversation, A exiting first**: whether another agy version does
  the same (1.5.30 was the one run), how long B keeps its `brain/<id>` directory
  open past 25 s, and whether B's open files are the same when B was started first
  (the run had A first).
- **A working folder reached through the `/tmp` symbolic link** (`/tmp` is
  `/private/tmp`), and a folder whose name is in the **decomposed** Unicode form
  (a voiced kana as two code points) against one in the composed form: which
  spelling `workspace_uris` gets (the one typed, the real path, or neither) was
  not looked at for either.
- **A reader that takes a lock** (`flock`, `fcntl(F_SETLK)`, or an
  open-file-description lock) at launch.
- **Linux.** `F_GETLK` may not report an `flock` lock there (inferred from the
  documented separation of the two lock kinds; not run). Later measured: `agy-data-sources-observed-linux-2026-12-20.md` found that
  it does not, and reads the lock from `/proc/locks` instead.
- **An agy started from a terminal application** instead of the PTY host, and its
  being ended by closing the terminal (`SIGHUP`) or by a `kill` from another shell.
  The kills here were `SIGKILL` of the agy that the PTY host started.
- A `-wal` that is current while no sidecar exists; a read that overlaps a commit;
  how stale an `immutable=1` read is while agy writes.
- Why the sidecars come and go (above).
- A **model turn**: its start and end as file events, and the index rows during it.
- The index with many rows (it had two), a sub-agent's row, `parent_conversation_id`,
  `nesting_depth`, and `status` of a running conversation (none looked at).
- A network volume or a home directory shared between users, and a second macOS
  user running agy.
- The `agents` setting's behavior beyond what was run, such as what turning a product off
  excludes: the third stage ran with `agents = "agy"` only (the second stage used stand-ins
  for banto's `_agy_hook` and `_agy_mcp`; the third ran the real ones, as a Director's and
  as a Worker's, "An agy Worker's hooks on macOS").
- Several lines queued during a wait (their order) and `alt+m`; a hook command with a
  shell operator (`&&`, a redirection); a shebang naming an interpreter that is not
  there.
- A `503`, and anything that differs between a free and a paid plan: the first
  stage's plan is not recorded and the second stage ran under a paid one throughout.
- Any agy version but 1.5.28 for the first measurement (the first two stages; the later
  follow-ups above name theirs, the third stage ran 1.5.32 and one run on 1.5.30, and the fourth
  1.6.1), a Windows run of the second stage, and Intel Macs.
