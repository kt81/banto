# agy data sources on macOS (observed 2026-12-10, agy 1.5.28, Darwin 27.2.0, Apple silicon)

What the Antigravity CLI (`agy`) keeps on disk and does around a conversation on
macOS, as far as it was measured, set beside the Windows measurements in
`agy-data-sources-observed-2026-12-08.md`. Everything here was observed on one
machine on one evening: agy 1.5.28 on Apple silicon (Darwin 27.2.0), driven in a
PTY by `crates/banto/examples/ptydrv`, with the default model and a `~/.gemini`
created that same day. Counts are given where they matter; most facts rest on
one to a dozen runs and say so. Nothing here was measured on Linux, on Windows
with this agy version, with a signed-in paid plan, or with an agy other than
1.5.28. Only these questions were asked (where things are, the index,
presence, watching); how an MCP server, a hook or a plugin behaves on macOS is
not in this file.

"Verified" below means seen in a run on that machine. "Not measured" means no run
looked. A sentence that says "reads as" or "should" is an inference and is marked.
Paths below are synthetic examples, and no conversation id of the machine is given.

The measurement made about 25 agy launches in all: 20 in the first pass (one new
conversation and 19 resumes) and 5 resumes in a second pass (two for the file
watch, three for the `kill -9` read). **One** input called the model (a one-word
reply, in the new conversation). A resume with no input does not call the model.
The machine's `~/.gemini` held one conversation that already existed (no steps)
and the one the measurement made.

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
conversation, as on Windows. Read from another process with `fcntl(F_GETLK)`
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
  exiting first. Whether B takes a lock after A exits, and A exiting first, were
  **not measured** (as on Windows).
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
- **Not measured:** the start and end of a model turn (no prompt was sent during a
  watch).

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
  refusal now says "Windows and macOS only"). Linux stays unlisted: `F_GETLK` may not report an `flock`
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
- **A closed conversation is noticed by reading the lock again.** `kill -9` and a
  clean exit after about 90 s idle write neither the index nor the `-wal`, so the
  watch sees nothing (above). On the one-second tick banto reads the presence of each
  agy row the list last read as alive (about 17 microseconds a row) and, when one no
  longer reads as open, reloads the list once
  (`embedded/agy_presence_watch.rs`). A row is asked about once while it stays
  closed. Opening is not polled: a resume's open arrives by an event, and the
  resume guard reads the lock again just before it spawns.
- **Windows has no such tick.** A kill was not measured there, and an exit there always
  wrote the index.

## Not measured

- **`F_GETLK` called from Rust against a real agy.** The reading above is
  Python's (`fcntl.fcntl`). banto's reader, `banto_io::agy_presence`, has been run
  only against a holder process of known lock kinds (all six kinds read as held
  while held and free after) and not against agy.
- **banto's list, resume and presence watch against a real agy on macOS.** The
  reader, the gate and the watch are tested with synthetic files and a fake probe; the
  list was not run beside a real agy after they were written, and the watch's
  one-second tick was not timed against a real `kill -9` or idle exit.
- **Two agy on one conversation, A exiting first** (and whether the survivor, or B,
  takes a lock afterwards). Only B exiting first was run.
- **A working folder reached through the `/tmp` symbolic link** (`/tmp` is
  `/private/tmp`), and a folder whose name is in the **decomposed** Unicode form
  (a voiced kana as two code points) against one in the composed form: which
  spelling `workspace_uris` gets (the one typed, the real path, or neither) was
  not looked at for either.
- **A reader that takes a lock** (`flock`, `fcntl(F_SETLK)`, or an
  open-file-description lock) at launch.
- **Linux.** `F_GETLK` may not report an `flock` lock there (inferred from the
  documented separation of the two lock kinds; not run).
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
- MCP servers, hooks, plugins, `--settings`, the `agents` setting and the
  Brigade's Director on macOS.
- Any agy version but 1.5.28, a paid plan, and Intel Macs.
