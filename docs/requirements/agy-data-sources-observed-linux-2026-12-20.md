# agy data sources on Linux (observed 2026-12-20, agy 1.6.1)

What the Antigravity CLI (`agy`) keeps on disk and does around a conversation on
Linux, as far as it was measured, set beside the Windows measurements in
`agy-data-sources-observed-2026-12-08.md` and the macOS ones in
`agy-data-sources-observed-macos-2026-12-10.md`. This document answers what a
Linux reader of agy's presence and conversation index needs; it does not repeat
what those two say and the Linux run did not differ on (the agy home layout, the
index columns, the hooks).

Everything was run with agy 1.6.1, on two kinds of machine, never with a signed-in
model:

- **GitHub-hosted `ubuntu-latest` runners**, four runs on 2026-12-20 (kernels
  `7.0.0-1021-aws` for two runs and `7.0.0-1024-azure` for two), one disposable home
  per filesystem under test, agy installed by its own `install.sh` into a scratch
  directory of the runner.
- **One WSL2 Ubuntu 26.04.1 machine** (kernel `6.18.58.1-microsoft-standard-WSL2`)
  whose real home and `/var/tmp` are one ext4 volume; the runs used a disposable home
  under `/var/tmp` (same filesystem as the real home) and, for one comparison, under
  `/tmp` (tmpfs).

agy talked to a stand-in for the model (the "stub": a local HTTP endpoint answering
as the Gemini API) in the unsigned API-key mode, with `HTTP_PROXY`/`HTTPS_PROXY` set
to a proxy that refuses every connection, so nothing left the machine. The agy
home was `$HOME/.gemini/antigravity-cli` of a throw-away `$HOME` with `XDG_*` set
inside it; the real home of the WSL machine was compared before and after (below).

"Verified" below means seen in a run. "Not measured" means no run looked. A
sentence that says "reads as" or "should" is an inference and is marked. Counts
are runs: a fact with no count rests on every run that exercised it, and the
count says how many that were. Paths are synthetic, and no conversation id of any
machine is given. The SQLite used to read the index in these runs was the system
Python's **3.46.1**, not the SQLite that banto bundles; where a result depends on
that, it says so.

## What was run

| Part | Where | Count |
|---|---|---|
| Presence lock against `/proc/locks` and the descriptors of the holder, per filesystem | runner: ext4 (the runner's root), tmpfs, btrfs (top level and a subvolume, on a loop device), overlayfs (a Docker container, `--network none`) | 4 runs each |
| The same on the WSL machine | ext4 (`/var/tmp`), tmpfs (`/tmp`) | 1 run each |
| agy in another pid namespace (a container) read from the host and from a sibling container | runner, as the runner's uid and as root in the container | 4 runs each |
| The timeline: a new conversation, a resume, `kill -9`, two agy on one conversation (each of the two exiting first), the index read in both modes, `workspace_uris` for odd folder names, a copied `onboarding.json` | runner ext4 and btrfs; WSL ext4 | 2 runs each (runner: runs 3 and 4) |
| First measurement (the observation of the agy home, the installer, the unsigned mode) | runner ext4; WSL tmpfs | 4 completed runs (and 2 that stopped at the first-run screens); 1 |

The timeline records an inotify watch on the agy home (added to each directory as
it appears), a 50 ms sampler of the presence files, of `/proc/locks` rows on their
inodes and of the sizes of the index files, and a fingerprint (size, mtime in
nanoseconds, a SHA-256) of the index files around each read. inotify carries no
pid, so an event the measurement's own read caused was told apart by the time of
the read, not by an owner.

## Where things are

The agy home and the `~/.gemini/config/` of the Windows and macOS documents are
laid out the same way. Under `$HOME/.gemini/antigravity-cli` the runs left, after a
new conversation and a resume (names only):

`annotations/`, `brain/<id>/…` (the transcript and its chunks), `builtin/`,
`cache/onboarding.json`, `conversations/`, `conversation_summaries.db` (with
`-wal` and `-shm` while agy runs), `crashes/crash_<pid>_<uuid>.log`,
`history.jsonl`, `implicit/`, `installation_id`, `jetski_state.pbtxt`,
`last_check.timestamp`, `log/`, `media_cas/`, `presence/<id>.lock`,
`settings.json`, `updater/`, `cli.log`. Under `$HOME/.gemini/config/`: `.migrated`,
`config.json`, `mcp_config.json`, `projects/`.

Two things that differ from the other platforms and matter for a measurement:

- **Where agy writes besides `$HOME`.** At every launch agy creates and removes
  `.update_test<N>` in **the directory of its own executable** (verified: three
  files over a run set). With agy installed into `~/.local/bin`, that is the real
  `~/.local/bin`. A disposable home therefore needs its own copy of the binary
  (these runs copied it into the disposable `~/.local/bin`). With `$HOME` and
  `XDG_*` disposable, everything else was under `$HOME/.gemini`: a before/after
  listing of the runner's home showed no change outside the disposable
  directories (95 entries, names only, 4 of 4 runs).
- **The installer** (`install.sh`) rewrites `~/.bashrc`, `~/.bash_profile` and
  `~/.profile` and creates `~/.local/bin/agy` and `~/.cache/antigravity/staging`.
  Verified, 4 of 4 runs and the WSL machine's disposable home.

The index has the Windows and macOS shape: SQLite in WAL mode, 21 columns,
`status` `CASCADE_RUN_STATUS_IDLE` after a turn, `source` empty, `project_id`
`default-cli-project`, `app_data_dir` `antigravity-cli`, `last_modified_time`
with nine fractional digits and a UTC offset. The other tables seen
(`conversations_fts`, `conversation_parents` among them) were not looked at beyond
their names.

## First run, and the unsigned mode used here

agy 1.6.1 shows two first-run pages (a colour scheme, then a terms page with a
checkbox, whose buttons are reached with Down and Right) and sends terminal
queries that a driver has to answer (DECRQM, OSC 10 and 11, the kitty keyboard
query); a driver that does not answer them sits at the first page. **Copying
`cache/onboarding.json` into a fresh home skipped both pages** (verified, 4 of 4
timeline runs; the file held `{"consumerOnboardingComplete": true,
"enterpriseOnboardingComplete": false, "onboardingComplete": true}`), and a turn
was made.

The unsigned mode needs `settings.json` with `modelProvider` `"gemini"` and the
workspace in `trustedWorkspaces`, and the environment `GEMINI_API_KEY` (any
text), `GOOGLE_GEMINI_BASE_URL` (the stub), a refusing `HTTP(S)_PROXY` and
`NO_PROXY` for the loopback. A first turn made two requests to the stub (all
runs). agy tried `www.gstatic.com`, `play.googleapis.com` and a host of its
auto-updater (all refused by the proxy; no visible effect).

## The presence lock

### What kind of lock it is (verified)

Held on `presence/<conversation id>.lock` (0 bytes) for as long as the main
process has the conversation. It is `flock(2)` (`FLOCK ADVISORY WRITE` over the
whole file in `/proc/locks`); the file is open read-write (descriptor flags
`02100002`). **`fcntl(F_GETLK)` and `fcntl(F_OFD_GETLK)` cannot see it** and
answer "unlocked", which is why the macOS reader (`F_GETLK` reading a
`flock`-like lock as a conflict) cannot be carried to Linux. Calibrated against
holders of known kinds on a scratch file (4 runner runs and the WSL machine):

| Holder (another process) | `F_GETLK` | `F_OFD_GETLK` | `/proc/locks` |
|---|---|---|---|
| `flock(LOCK_EX)` (and agy's) | unlocked | unlocked | `FLOCK ADVISORY WRITE`, the holder's pid |
| POSIX `fcntl` write lock | write lock, the holder's pid | write lock | `POSIX ADVISORY WRITE` |
| open-file-description write lock | write lock, pid -1 | write lock | `OFDLCK ADVISORY WRITE` |

A `flock(LOCK_SH|LOCK_NB)` from another process was refused while agy held the
lock and granted after it released (verified). A reader that must not take locks
cannot use that as the probe: it changes what a second agy sees.

The lock file stays on disk after a clean exit and after `kill -9`; the next
resume takes it again, with a new pid.

### Reading it without taking it

`/proc/locks` lists every lock on the machine with the holder's pid and the
**device and inode** of the file, in the form `MAJOR:MINOR:INODE`. The reader that
the measurements support is: take the `FLOCK` rows (skip `->` waiter rows) whose
**inode** equals the presence file's, and confirm the owner with `stat` of
`/proc/<pid>/fd/*` against `stat` of the file. Verified per filesystem (4 runs
each, WSL ×1):

| Filesystem | `/proc/locks` device equals `stat` `st_dev` | inode equal | `/proc/<pid>/fd/*` `stat` equals the file's `stat` |
|---|---|---|---|
| ext4 (runner root; WSL `/var/tmp`) | yes | yes | yes |
| tmpfs (runner; WSL `/tmp`) | yes | yes | yes |
| overlayfs (the container's root) | yes | yes | yes |
| **btrfs, top level and a subvolume** | **no** (4 of 4 runs, both) | yes | yes |

On btrfs the file's `st_dev` was an anonymous per-subvolume device (a different
value for the top level and for a subvolume, and different between runs), while
the row carried one device in all of them, which was equal, in decimal, to the
mount's device in `/proc/self/mountinfo`. That the row shows the superblock's
device and `stat` the subvolume's is an inference from those numbers, not
something looked up in the kernel. **A reader that requires the device and the
inode to be equal reads a btrfs home as "not open" in every state** (it matched
nothing in these runs); selecting by inode and then confirming by the descriptor's
`stat` was right in every state on every filesystem tried. An inode number alone
is not unique across filesystems, so the descriptor `stat` is what makes the match
safe; whether a bare inode match could alone point at the wrong file was not
measured.

After the holder exits, no row matched and no descriptor did (verified, same
runs). While two or more rows carry the same inode, they are not distinguished by
the device in a filesystem like btrfs; the descriptors do.

### Another pid namespace

agy ran in a container (its own pid namespace), the reader outside. With agy
started as the **runner's uid** in the container (4 of 4):

- a reader on the host sees the row with the **host's pid**, not the pid agy has
  inside the container (for example 3176 against 18), and `stat` of
  `/proc/<host pid>/fd/*` matches the file;
- a reader in a **sibling container** (another pid namespace) saw **no
  `/proc/locks` rows at all** for the whole machine's locks (zero rows in total,
  with agy holding a lock for 40 s). On Linux that reads as "not open". Why the
  other namespace sees none was not looked up.

With agy as the container's **root** (4 of 4), the host-side reader (the runner's
uid) still sees the row but gets `Permission denied` listing
`/proc/<pid>/fd`, so the descriptor check is impossible for it: the row says
held, and the match cannot be confirmed. A reader running as root was **not
measured**.

### The readings

For a conversation, as the descriptor-confirmed `/proc/locks` match reads
(timeline runs; per-run timings are the extremes over six runs, WSL ×2, runner ×4
across ext4 and btrfs):

| State | Lock row |
|---|---|
| New conversation, launched, no prompt yet | **no file and no `presence/` directory**; both appear at the first Enter (CREATE 0.01–0.26 s after it) and the row is seen 0.05–0.3 s after it |
| New conversation, after the first prompt and its reply | held |
| `/exit` | row gone and `CLOSE_WRITE` on the file 1.05–1.1 s after `/exit` was sent; the file stays |
| Existing conversation resumed (`agy --conversation <id>`) | **held right at launch, before any input**: the first row 0.17–0.78 s after launch, and still held after 8 s idle at the prompt |
| `kill -9` | row gone 0.03–0.06 s after the signal (the kernel closing the descriptor); the file and the index sidecars stay |

On a resume the file is opened, closed (`CLOSE_WRITE`) and opened again within
about 20 ms of launch before the row appears (6 of 6). That the first open is a
probe, as it looks, is an inference.

### Two agy on one conversation

A second agy on a conversation another agy has open **starts**: it shows
`⚠ Conversation already open` and `When you opened this conversation it was
already open in another CLI instance on this machine. Sending messages …`, it is
not refused, and a prompt typed in it still calls the model (6 of 6). It opens
and closes the lock file twice at launch and **keeps none**:

- **Only the first-opened agy holds the flock**, at both prompts, after the second
  typed and after the first typed (6 of 6). No waiter row (`->`) was seen.
- **The first-opened agy exits first (6 of 6):** the row is gone 1.08–1.11 s after
  its exit while the other agy is still open; the other never takes it. The index
  sidecars stay until the other exits too.
  So banto reads the conversation as **not open** while an agy has it.
- **The second-opened agy exits first (6 of 6):** the row stays the first agy's;
  after both exit it is gone.

This is the gap `CLAUDE.md`'s invariant 4 (a) names for macOS, here measured on
Linux with agy 1.6.1 on ext4 and btrfs (the first-opened agy closing first leaves
the conversation open and reading as not open).

## The conversation index

### Sidecars come and go with the process, not with the conversation

`conversation_summaries.db` is created 0.11–0.42 s after a launch, and its `-wal`
and `-shm` 0.11–0.55 s after launch, **before any prompt** (6 of 6, new
conversation and resume alike). At the prompt of a new conversation the main
file is 4096 bytes and holds no table's rows (the schema and the first row are
read only through the `-wal`: 103032 bytes) with a 32768-byte `-shm`.

| Event | Sidecars | Main file |
|---|---|---|
| `/exit` | **both deleted** 1.05–1.3 s after `/exit` (at the same time as the lock row) | grows (53248 B in the run), the `-wal` checkpointed |
| `kill -9` | **stay**, nothing deleted (`-wal` 37112 B) | as it was |
| A second agy exiting while the first is open | stay | |
| Both exit | deleted | |

On macOS the sidecars appeared at launch and did not follow "agy is running"; on
Linux (6 of 6) they follow the process: present from launch to a clean exit, and
left behind only by `kill -9`. The byte sizes of the `-wal` were the same on every
host in the same step (for example 103032, 119512, 24752, 37112), which says the
step is deterministic under the stub, not that real sizes are those.

### `mode=ro` against `immutable=1`

The index was opened by Python's `sqlite3` with `file:<path>?mode=ro` and with
`file:<path>?immutable=1` (SQLite **3.46.1**), each time reading the rows, with
the fingerprints of the three files before and after.

| State of the index | `immutable=1` | `mode=ro` |
|---|---|---|
| agy running, first turn done, rows still only in the `-wal` | **fails: `no such table: conversation_summaries`** (the 4096-byte main file has no table); changes no file | reads the row; **changes the `-shm`** (SHA-256 and mtime) |
| agy running after an earlier checkpoint (rows in the main file) | reads the row; changes nothing | reads the row; changes the `-shm` |
| After `kill -9`, sidecars left | reads, but **misses what is in the `-wal`** (the step count was 2 against 5); changes nothing | reads all (5); changes the `-shm` |
| After `kill -9`, only the `-wal` left | as above (misses the `-wal`); changes nothing | reads all; **creates a 32768-byte `-shm`** |
| After a clean exit, or neither sidecar | reads; changes nothing | reads; **creates an empty `-wal` (0 bytes) and a 32768-byte `-shm`** |

(Each row 6 of 6 timeline runs unless a count is given; "changes" was by size,
mtime and SHA-256.)

What this says about banto's rule in `banto_io::sqlite_ro` ("`mode=ro` when a
`-wal` exists, `immutable=1` otherwise"), as a reading, not as a test of banto's
code:

- The rule is right for the state it was written for: a `-wal` that exists and may
  hold rows is read with `mode=ro` (it sees them) and `immutable=1` would miss or
  fail on them.
- With **no `-wal`** (a clean exit, or nothing yet) `immutable=1` read the whole
  index and wrote nothing; `mode=ro` would have created an empty `-wal` and a
  `-shm` **in the agy home**. That is the case the invariant's exception (a) says
  it avoids; it held in these runs.
- While agy runs, a `mode=ro` read changes the `-shm`, as the invariant says, but
  agy also uses that file, so this run could not separate the reader's part from
  agy's.

On Linux the `-wal` exists exactly while agy runs (or after a `kill -9`), so
"a `-wal` exists" is a good stand-in for "an agy has the index open", and the
exception (a) applies for that time only.

### `workspace_uris`

A JSON array of `file:///` URIs. For working folders of these names (each a
separate conversation, 6 of 6 runs; the runner paths differ only in their prefix):

| Folder name | URI path |
|---|---|
| `has space` | `has%20space` |
| `日本語` | `%E6%97%A5%E6%9C%AC%E8%AA%9E` (UTF-8, **upper-case** hex) |
| `ガ` composed (U+30AC) | `%E3%82%AC` |
| `ガ` decomposed (U+30AB U+3099) | `%E3%82%AB%E3%82%99` — **kept as given, not normalised** |
| `a%b#c?d&e+f` | `a%25b%23c%3Fd&e+f` (`%`, `#`, `?` escaped; `&` and `+` raw) |
| a symbolic link, agy started with `PWD` set to the link | **the link's path** |
| the same link, `PWD` not set | **the real path** |

Decoding the URI (percent-decoding, UTF-8) gave back exactly the given path in
every row (the decomposed one is equal to what was given, not to its composed
form). **Unlike macOS, which always showed the real path, Linux shows the link
when the process was started with `PWD` set to it.** A reader that compares the
decoded URI with a folder should compare against the spelling the user's shell
had, and also against the real path.

## Watching the directory

inotify, on the agy home with each directory watched as it appears. Verified in
6 of 6 timeline runs unless a count is given:

- **Launch** (0.1–0.6 s): `cli.log` rotated, `settings.json` opened, a
  `crashes/` file created, `conversation_summaries.db` created with its journal,
  then the `-wal` and `-shm` created.
- **A lock acquired on an existing file** gives only `OPEN`; there is no event for
  the lock itself. A new conversation's lock gives `CREATE` and `OPEN`. A
  release is **`CLOSE_WRITE` on the lock file**, for a clean exit and for
  `kill -9` alike (the kernel closing the descriptor).
- **Commits to the `-wal` while the writer is open give `MODIFY` events on
  `conversation_summaries.db-wal`** and its size grows; the main file changes only
  at the checkpoint on exit. This differs from macOS, where FSEvents did not
  report a `-wal` commit until the writer closed it.
- **`kill -9`** gives `CLOSE_WRITE` for the descriptors the process held (lock, db,
  `-wal`, `-shm`) and no `DELETE`; a clean exit gives `DELETE` of the `-wal` and
  `-shm` about 1.1 s after `/exit`.
- agy rewrote `settings.json` (a temporary file, then a rename) about 11 s after
  launch in the first run looked at; the other runs were not checked for it.
- **A watch added after the `presence/` directory was created can miss the
  lock file's `CREATE`.** One WSL run missed it, though the 50 ms sampler saw the
  lock row 0.22 s after Enter. This was a limit of how the measurement added
  watches (it added one after seeing a directory's `CREATE`). It reads as:
  watch the agy home (the parent of `presence/`) and re-list `presence/` on a
  `CREATE` of it, rather than rely on a watch on `presence/` created later.

inotify has no pid: events caused by the measurement's own reads (listing the
directory, the index read) appear in the same stream.

## What the reader does and does not touch

The measurement's own sampler read `/proc/locks` and `stat`ed the lock file and the
index files every 50 ms through every run, and took no lock; agy's lock row
stayed the holder's throughout and no change in agy's behaviour was seen (6 of 6
timeline runs). Whether `stat` of `/proc/<pid>/fd/*` leaves the agy home's access
times alone was **not looked at**. The `flock(LOCK_SH|LOCK_NB)` probe of the
calibration did take a lock for the instant it was granted and was **only** used
on a scratch file outside the agy home.

## What banto should do with it (a reading)

These are inferences from the tables above, not measured behaviours of banto's code:

- **Presence**: select `FLOCK` rows by inode, confirm by the `stat` of the
  descriptors of the row's pid; treat "row, descriptor not readable" as held and
  say so (a container's root agy); treat no row as not open (this includes agy in
  another pid namespace than the reader). Do not use `F_GETLK` or `flock` here.
- **Gap**: with two agy on one conversation, the first-opened exiting first leaves
  the second open and reads as not open (measured on Linux). The invariant 4
  limit applies on Linux as on macOS.
- **Index**: keep the `mode=ro` when a `-wal` exists, `immutable=1` otherwise; a
  home left by `kill -9` has the sidecars and reads fully only with `mode=ro`.
- **Watch**: the lock release (`CLOSE_WRITE` on `presence/<id>.lock`) and the
  `-wal` `MODIFY` events are on Linux, which makes a watch cheaper than on macOS;
  the one-second tick is still the bound for an event the watch misses.

## banto's own scenarios on Linux

Separate from the measurements above: the scenarios of `crates/banto/tests/e2e/`
(the real banto in a PTY, the real agy 1.6.1, a stand-in for the model) were run on
Linux. The numbers are runs, and every one of them passed.

- **Where.** The `e2e-agy` job on GitHub's `ubuntu-latest` (runs 50578861472 and
  50579888290, 2026-12-20, the second one the only run of `agy_list_resume`, `agy_install_lifecycle` and the Goinkyo lab; the macOS leg of the same runs gave the same results), and
  `agy_list_resume`, `agy_install_lifecycle` and `lab_agy_goinkyo` (those three only) on the WSL2 Ubuntu machine above. Each ran in a throw-away world
  with its own `HOME`, agy copied into it and started from there, unsigned
  API-key mode, and no route out of the machine.
  The runner's home was compared before and after each run (528 entries, names, types
  and sizes, identical both times); the WSL machine's real home was not written to.
- **The list and the resume** (`agy_list_resume`, 1 runner run and 1 WSL run): a
  conversation agy has open is listed as alive and with today's activity; after `kill -9`
  of that agy it reads as not open; with another agy on it the resume is refused with
  "already running elsewhere"; and a resume of a conversation no agy has open starts in the pane.
- **`banto agy install`, `check`, `uninstall`** (`agy_install_lifecycle`, 1 runner
  run, 1 WSL run): the registration and the plugin directory were written inside
  the throw-away home and removed again; `hook.sh` runs as `/bin/sh scripts/hook.sh`.
- **A Director and a Worker** (`agy_forming`, `agy_relay_round_trip`, 2 runner runs
  each, none on WSL): the Director's message reached the Worker held in
  `PostInvocation` and woke it, and the Worker's answer woke the Director out of its
  `Stop` hook; the cursors moved.
- **A Planner** (`agy_planner`, `agy_plan_approval_after_quiet`, 2 runner runs each):
  the Director's `open_planner` started an agy Planner, its `write_plan` filed a draft as
  version 1, the Director was woken to read it, and a Plan approved after the
  brigade had gone quiet reached the held Director with nothing typed. No screen
  asked for an approval at any step.
- **A Goinkyo** (`lab_agy_goinkyo`, 1 runner run and 1 WSL run): `consult_goinkyo`
  was accepted, the Goinkyo started on agy with its first line, a `write_file` it
  tried was refused (no file was made, and the result carried "denied"), and its answer reached the Director,
  which woke and read it. agy offered the Goinkyo 18 tools. This one is a lab
  scenario, not in the daily run.

What this does not show: a signed-in agy and a real model; an Esc, a Stop hook's
`timeout`, a closed pane or a `kill -9` of agy while a hook waits (what each leaves
behind was measured on Windows and macOS only; the scenarios here do not cause
one); `trustedWorkspaces` on Linux (what agy does with a folder under a listed
one); a Worker whose profile names a model slug agy does not know, and the Worker
banto starts with no model chosen (agy's built-in default), neither of which a
scenario here ran.

## Not measured

- Any agy version but 1.6.1; a signed-in model (all turns went to the stub); a
  real model's longer turns and their index rows (only one row per conversation was
  looked at, and no sub-agent's).
- Other kernels, filesystems and mount setups than the five measured: **NFS and
  FUSE**, `btrfs` with other mount options, bind-mounted or lower/upper-layer files
  on overlayfs, a `/home` on another volume than the agy home, a network home.
- A reader running as **root** against a root container's descriptors; a reader
  inside the same pid namespace as agy but another user; a descriptor held by a
  process that is not the lock's holder (a fork) — the pid in the row is the holder.
- A lock's `->` waiter rows (none appeared; nothing waited on it).
- Why a sibling container sees no `/proc/locks` rows (the kernel's reason).
- What `btrfs` shows for `/proc/locks` and `stat` on other kernels (the
  superblock/subvolume explanation above is inferred from the numbers).
- The index read by **banto's own bundled SQLite** (these runs used 3.46.1).
- An agy started from a terminal and ended by `SIGHUP` or a `kill` from another
  shell (the kills were `SIGKILL` of the process the driver started); a power loss.
- A **resume** over the sidecars `kill -9` left (the index was read in that state,
  and a conversation resumed after it was not).
- agy on **Windows or macOS**: nothing here was run there; no agy was started on
  the Windows machine that held these scripts.
- The WSL machine's real home was compared before and after each of its runs
  (names, types, sizes and mtimes of 108379 entries). The first measurement, the
  filesystem runs and the first timeline run found it unchanged. **The second
  timeline run reported one difference**: a top-level directory of the real home
  (a build-output directory of another job on that machine, by its name) whose
  modification time had moved. It is not under the disposable home and not an agy
  path; its cause was **not verified**, so whether agy touched it is not
  excluded by a measurement, only unlikely (agy ran with `HOME` and `XDG_*` in the
  disposable directory).
