# Shared memory

Notes that sessions in one project share, kept by banto in its own data directory
and offered to the agents as five MCP tools on banto's `banto` server. A session
opened on its own gets it as a Brigade member does, in Claude Code, Codex and agy.
It is separate from each agent's own memory, which banto neither reads nor writes. A session
can move that memory in with its own tools; `banto memory import` says how ("Commands").

The measurements about the three harnesses that this entry rests on are dated
2026-12-22 (Claude Code 2.1.355, Codex 0.179.0, agy 1.6.2, Linux only, a stand-in for
the model): `docs/notes/memory-mcp-spike-2026-12-22.md`.

## Turning it on

```toml
[memory]
enabled = false   # the default
```

It is off unless asked for, because with it on banto registers the directories you
work in and hands every agent it starts a server that reads and writes. banto reads
the key when it starts. A key under `[memory]` that this build does not know is
ignored, so a config written for a later build still loads. `banto setup` asks whether to turn
it on and, on a typed `y`, for the sync repository ([`banto setup`](setup.md)).

With it off, nothing is registered or written for it, no pane is given a memory tool,
a session outside any Brigade is given no banto server, and agy's tool list is the
Brigade tools alone, with no server instructions.

The commands `banto memory list` and `search` read what is on disk whether it is on or off,
`import` prints a page, and `sync` works on what is on disk: none of them is behind the setting
("Commands").

## Projects

A memory belongs to one project, and the project of a session is found from the
directory it is opened in:

- A directory inside a git repository belongs to the repository's working tree: the
  nearest directory upward that holds `.git`. banto reads the `.git` entry itself and
  runs no `git`.
- A linked worktree belongs to its repository, so every worktree shares one memory.
  A worktree of a bare repository belongs to the bare repository. The repository has
  to confirm the worktree: its `<repository>/worktrees/<name>` directory must be the
  one the worktree's `.git` file names, and name that file back. A `.git` file that
  arrived with copied or unpacked files cannot attach a directory to another
  project's memory.
- A submodule, and a `.git` file that leads nowhere or is not confirmed, is a project
  of its own at the directory that holds it.
- A directory with no `.git` upward is a project of its own.
- The filesystem root is never a project, and neither is the home directory unless it
  is itself a repository.

Paths are compared as the platform compares them (case ignored on Windows and macOS),
after links are resolved. Moving or renaming a directory makes it a new project.

`<data dir>/memories/projects.toml` gives each project its id:

```toml
version = 1

[projects.01ARZ3NDEKTSV4RRFFQ69G5FAV]
root = "/home/you/src/thing"
```

The file may be edited by hand, for instance to point an id at a directory that moved.
A file banto cannot read, or one with another `version`, is left as it is, and no
session opened from then on is given a memory until it is fixed. An entry may also hold
`remote_namespace`, the project's folder in the sync repository ("Sync").

## Memories

Each memory is one file, `<data dir>/memories/projects/<project id>/<id>.md`: TOML
front matter between two `+++` lines, then Markdown. People may write these by hand.

```markdown
+++
id = "01ARZ3NDEKTSV4RRFFQ69G5FAV"
title = "One line"
description = "One line saying what a reader needs to decide to read it"
created_at = "2026-12-22T10:00:00.000Z"
updated_at = "2026-12-22T10:00:00.000Z"
tags = ["build"]
local_only = false
+++
The content.
```

`id`, `title`, `description`, `created_at` and `updated_at` are required; `id` must be
the file's name without `.md`, spelled exactly. An id is 1 to 64 of the letters,
digits, `_` and `-`, and not a Windows device name; banto's own are ULIDs.
`local_only = true` says that the memory must not leave this machine. It says nothing else: a
memory about this machine or about the user is not marked for that alone. Only `banto memory
sync` sends memories off the machine, and it never sends one marked so.
The times are ordered as instants, whatever offset or precision they are written
with.

A file that does not parse is counted as corrupt and reported, and the rest are
served. So is a symbolic link where a memory file would be: it is not followed, read,
saved over or forgotten. A project directory or its lock file that is a link is
refused. A file whose name starts with `.tmp-` is not a memory.

A memory's **revision** is the SHA-256 of its file as it is on disk, so an edit by hand
changes it. Changing or forgetting a memory takes the revision the caller read; if the
file has changed, nothing is done. Two banto processes cannot overwrite each other's
change unnoticed. An editor takes no part in that: an edit saved before banto reads
the file is caught, and one saved while banto is writing is not.

banto never deletes memories on its own. Turning the setting off leaves them on disk.

## Tools

Answers are JSON in the tool result's text, at most 32,000 bytes. Arguments a tool
does not take are refused. A `limit` below 1 is an error; one above the maximum is
read as the maximum.

| Tool | Arguments | What it does |
|---|---|---|
| `memory_list` | `cursor?`, `limit?` (50, at most 200) | Metadata without content, newest `updated_at` first, then by id. `next_cursor` means there are more. A save or a forget between pages does not shift the rest. |
| `memory_search` | `query?`, `tags?`, `limit?` (20, at most 50); at least one of `query` and `tags` | A memory must have every one of `tags` and every word of `query` in its title, tags, description or content. ASCII case is ignored; other text, Japanese included, matches as written. Best first: a memory with more of the words in its title or tags comes first, then one with more in its description, then in its content; among equals, one holding the words side by side, then the newer. Each hit carries a snippet. `truncated` means hits were left out for size. |
| `memory_read` | `ids` (1 to 50) | Whole memories. `missing` and `corrupt` name ids with no readable file; `unread_ids` names those left out for size. A memory written by hand with a field or content too large to fit is cut and carries a `warning`; it should not be saved back. |
| `memory_save` | `id?`, `expected_revision?`, `title`, `description`, `content`, `tags?`, `local_only?` | Without `id` and `expected_revision`, a new memory. With both, replaces `title`, `description` and `content`; omitted `tags` and `local_only` stay. Answers `id`, `revision`, `updated_at`. |
| `memory_forget` | `id`, `expected_revision` | Deletes the file for good. |

`memory_save` takes a `title` of 1 to 200 characters and a `description` of 1 to 500,
each one line, `content` of 1 to 24,000 bytes, and at most 20 tags of 1 to 50
characters. A memory that could not be read back whole in one result is refused. An
error an agent can act on is told to it; a fault of the machine is told in general
words, and its path goes to the server's standard error only.

`memory_list`, `memory_search` and `memory_read` are annotated read-only, and
`memory_forget` destructive.

## Who may do what

| Caller | Tools |
|---|---|
| A session outside any Brigade | all five |
| A Director | all five |
| A Worker, Goinkyo or Planner | `memory_list`, `memory_search`, `memory_read` |

One writer per team keeps what a team remembers under the session that answers to
the operator. A refused caller is told to ask its Director. The role is read from
banto's store at every call, so a dismissed Worker whose process is still running is
refused every memory tool, and so is a member whose directory has no project. Each
member's memory is that of its own directory's project.

## How each harness is given it

With the setting on:

- **Claude Code** is passed `--mcp-config` with banto's server, and `--allowedTools`
  for the memory tools its role has, so that using memory does not stop at an
  approval. A session outside any Brigade gets a config file of its project,
  `<data dir>/mcp/standalone/<project id>.json`. A resumed session outside a Brigade
  keeps the system prompt it was created with, and Claude Code does not send it
  changed server instructions. A session started with its first prompt on the command
  line, as banto starts some Brigade members, sends that prompt before an MCP server
  has connected, so that first turn has no memory tools.
- **Codex** is given the server by `-c` overrides, with its tool calls approved. A
  session outside any Brigade gets no `SessionStart` hook and does not require the
  server: one that fails leaves a session that works without memory. Codex shows the
  model only the first line of a server's instructions, at most 250 characters, so
  the instructions are one such line.
- **agy** reaches banto only through the registration `banto agy install` made, so a
  session outside a Brigade has a memory only once that is run. agy keeps one copy of
  a server's tool files for all panes, and a server listing fewer tools would delete
  the files the others read, so every agy pane is shown the same tools: all the
  Brigade tools and the five memory tools. What a pane may call is decided at each
  call. A session outside a Brigade is opened with a rule allowing banto's tools.

None of the memory tools is marked for Claude Code to load at the start: they are
found when wanted. How often a real model uses them unprompted was not measured.

The server of a session outside a Brigade opens no banto database: it needs only the
data directory, and answers the memory tools alone. A data directory inside an agent's
home is refused, as for the rest of banto.

## When a session cannot be given it

A session outside a Brigade is opened either way. When it gets no memory, the status
line says why once it is running:

| Status line | Reason |
|---|---|
| `Opened without shared memory: banto has no data directory` | no data directory |
| `… banto's executable cannot be used; restart banto` | banto's executable was moved, replaced or cannot be read |
| `… this directory never has one (a root, or home)` | the root or home directory |
| `… its directory is not there` | the directory is missing |
| `… the project could not be looked up` | `projects.toml` or `.git` could not be read |
| `… banto could not write its MCP config` | the config file could not be written |
| `` … run `banto agy install` `` | agy is not set up |
| `… banto cannot wire agy on this system` | an OS agy is not wired on |

A server that starts and then cannot open its project's memory still lists the tools,
and answers every call to them with an error.

The pane log (`panes.log`) records the reason as a fixed word, with no path or content.
A Brigade member whose directory gets no project is opened without memory and says
nothing.

## Commands

`banto memory` has four subcommands. `list` and `search` print the memories of the project of the
working directory, found as the tools find it ("Projects"), for a person at a terminal or an agent
with a shell; an agent that has the tools uses those. `import` prints instructions and reads
nothing. `sync` is described under "Sync".

**`list` and `search WORD...`** print text only: there is no `--json`, no filtering flag, and no
`show` or `edit`, because each entry gives the path of its file, which is the whole memory and may
be opened or edited by hand. Both print every match, without the tools' `limit` and 32,000-byte
bounds. `list` is newest first; `search` matches and ranks as `memory_search` does, over the words
given. An entry shows the time of its last change, its title, its tags, its description and the
path of its file, with a mark if it is `local_only`; a search adds a snippet. A control character
in a hand-written file is not sent to the terminal.

They work with `[memory] enabled = false`, as turning it off leaves the memories on disk. They
create no file and no directory and register no project: where `memories/`, `projects.toml` or the
project's directory is missing, they say that the project is not registered, or has no memories,
and write nothing. The lock files of `projects.toml` and of the project are taken (shared) only if
they exist, and are opened for writing, so where the data directory cannot be written (a Codex
`workspace-write` sandbox, for instance) they can fail, and the error names the place. They read
no agent's home and open no `banto.db`; a data directory inside an agent's home is refused as for
the rest of banto.

| Exit | When |
|---|---|
| 0 | Done, including a project not registered, with no memories, or with no match |
| 1 | Any other failure: the root or home directory (no project there), a working directory that is gone, a lock file that cannot be opened, a symbolic link where the memory directory or its lock file belongs, a data directory inside an agent's home |
| 2 | Wrong usage, among them `search` with no word |
| 5 | Everything readable was printed, but some files are not memories; standard error says how many, as for `banto list` |

**`import`** prints one page of instructions for an AI agent session on standard output and exits
0, the same for `banto memory import` and `banto memory import --help`. It is chosen before the
config is read, so a `config.toml` that cannot be parsed does not change it, and it reads and
writes nothing. The page is written for a session that has never heard of banto and has only the
page. It moves nothing itself: the session reads the project's memory in its own harness, or a
folder the user named, with its own tools; sorts the originals from their names and one-line
descriptions, opening a body only to decide; gets one OK from the user; saves a record of what
became of each original before the first memory; and then saves the memories a few at a time with
`memory_save`. A session that cannot run `banto` in a shell is given the page by the user, who
runs the command and pastes what it prints. The page holds the limits `memory_save` enforces, and
a test fails if they differ from the constants in the code.

The page fixes these so that a run that stopped and a run that starts again derive the same ones:

- *The origin word* of an original is `[SOURCE:name]`, brackets included, each space written as
  `-`. `SOURCE` is `claude-code`, `codex` or `agy` for the harness's own memory, and `folder-`
  followed by the last part of the path for a folder the user named. The word ends the content of
  each memory made from that original: several words for a memory merged from several, the same
  word on each part of a split. Search matches parts of words, so without the brackets `a.md`
  would find `a.md.bak`, and `[claude-code:a]` would not find `[claude-code:a.md]`.
- *The record* is one memory per `SOURCE`, with the tag `memory-import` (tags match whole, so the
  tag finds it), the title `Import record: SOURCE`, and as content a first line `[SOURCE:`, then
  one line per original that holds all a session that picks the job up needs, since it does not
  sort again: `name: keep`, `name: split N: part; part; part` (a few words for each part, so
  that the parts still missing can be told), `name: merge into other-name`, `name: drop`,
  `name: drop, after reading` (dropped in the move after the user's OK) or `name: have`
  (already in the shared memory); `, local_only` ends the line of an original whose memories are
  marked so. The heading is the front of the word and no word is written in the record, nor a
  bracket in a part, so a search for a word does not find it.
- *Starting again.* A session finds the record by its tag and heading, sorts only the originals
  it does not list, and for each original that is kept skips what a search for its own whole
  word already finds. It does not search for the front `[SOURCE:` alone and compare the hits
  with the record: `memory_search` returns 20 hits by default and 50 at most, has no cursor,
  and does not say when more matched (`truncated` is only for size). For a folder whose
  record exists the session asks whether it is the same folder as last time, and goes on with
  that record if it is and asks for another name if not. A run repeated after one that finished
  has nothing left to save.
- *A second version of the record.* A record found with the tag `sync-conflict` is one of two
  versions of what was done, so the session stops and asks the user. This line and the page's
  wording for `local_only` were added after the runs below and have not been run with a model.
- *Drops after reading.* The list the user said OK to is made from names and descriptions. An
  original found to hold only a secret or a stale statement once read is dropped and its line
  changed, which departs from that list, so the final report names each one.

Measured on 2026-12-23 with real models, on Linux, in Claude Code 2.1.355 and Codex 0.179.0, in
print and exec mode and not in a hosted pane: an invented folder of 30 files, and 120 files for a
run that was stopped and resumed. A first import, a stop in the middle of a split, a second run
and an empty start all held. The wording of the two steps above that ask about a folder and look
up each original was changed after those runs; with it, only a stop in the middle of a split was run
again, and it held in both.

The same day, a Claude Code session in a hosted pane moved its own memory of 119 originals into
91 memories. Its context was compacted automatically in the middle of the saving, and it went on
without a duplicate or a gap: every line of the record matched the store. The shortened texts were
less sound: of 88 originals condensed, 18 came out with something wrong or missing, such as a rule
without its limit or a reported fact as a measured one. Step 5 of the page now says what a
shortened body keeps; that sentence was added after this import and has not been run.

### Why banto collects no files

The first design had `import` read each agent's memory files, read-only, and stage them. It was
dropped after what was seen on one Linux machine (WSL) on 2026-12-22:

- Claude Code's local memory was an empty `MEMORY.md`, and the backup records under
  `~/.claude/.cloud-memory-backups/` were marked as moved: the memory is kept on the server and
  the session reads it with its own tools.
- Codex's `memories_1.sqlite` had no rows in its `stage1_outputs` and `jobs` tables, and
  `~/.codex/memories/` did not exist.
- agy: no store of its own was found. A folder of files the user keeps (a plugin's `references/`,
  for instance) is read by the session as a folder the user named.

How a session reads its own memory is something that harness's session knows; banto holds the
steps and the place to save.

*To revisit:* on Windows or macOS, Claude's memory is found as local files that the session's own
tools cannot read. Then a collector can be added as `banto memory import <folder>`.

## Sync

`banto memory sync [--yes <code>]` makes the project's memories and its folder in a Git
repository of the user's alike. It is the only part of banto that uses the network, and only
when a person or their agent runs it. The repository is `[memory] sync_repository` (an empty
string is as if absent); it is read by this command alone, so it changes nothing about panes, the
tools or the screen. banto runs the `git` on the path, with the user's own SSH keys or
credential helper, against a clone of its own under `<data dir>/memories/sync/`. It never forces
a push.

**The commits carry your Git name and address**, as Git takes them in that clone (the global and
system configuration and `GIT_AUTHOR_*` / `GIT_COMMITTER_*`, not a project's own configuration),
dated in UTC. None is made up from the login and host names: with none set, a sync that has
something to send fails before the list, and one that only receives needs none.

**The repository** is banto's own: it holds a marker file, `banto-shared-memory.toml`, with a
format version, and one folder per project with one file per memory. An empty repository gets the
marker with the first confirmed sync that sends something. A repository that is neither empty nor
marked, or marked with a newer format, is refused before any list.

**The folder** is `remote_namespace` in the project's `projects.toml` entry if there is one, else
it comes from the URL of the repository's `origin`, as it is in the Git config, and it is recorded
after the first sync that finished. With no usable origin the command says to write
`remote_namespace` and stops.

**The order** of a sync: fetch; check the marker; read both sides; read the base; decide, which is
pure (`banto_core::memory::sync`); print the list; ask; commit and push; apply here; record the
base. The **base** is the revisions both sides held after the last sync, kept per project in the
data directory. It tells a deletion from a memory the other side has not received. It is used only
if its repository URL and folder match and its commit is in the history of the fetched head, and
otherwise counts as empty. What both sides already hold alike is recorded without asking. A
memory changed on both sides is kept twice: the repository's text under the id, this machine's as
a new memory. **Marking a memory `local_only` after it was synced removes it from the repository**
at the next sync, and the other machines remove it at their next sync; the machine that marked it
keeps it. The repository's history still holds its text. A memory marked `local_only`, one that looks like it holds a secret, and a file
banto cannot read are left alone, and the list says so.

**Agreeing.** Nothing is pushed and no memory changes here without `y` at a terminal, or `--yes`
with the code of the list as it is now. If standard input or output is not a terminal, the command
never asks: it prints the list, the code and the command to run, with a sentence asking an agent
to show the list to the user first. A code that no longer fits, a repository that changed before
the push, and a list that changed while the person was reading it change nothing and show the new
list. The command does not hold its sync lock while it waits for the answer: after `y` it reads
everything again and carries out only the list with the code the person was shown. The answer is
read as `banto setup` reads its own (`docs/requirements/setup.md`, "Decisions"). Under Unix,
Ctrl+C, or Ctrl+D on an empty line, ends with 3 and sends nothing; Ctrl+C does not kill the
process by a signal, so a shell loop over several projects goes on to the next one. On Windows,
Ctrl+Z on an empty line ends with 3, and Ctrl+C ends the program as the console does.

A push that fails leaves this machine as it was. A failure after the push says what was sent and
what is not yet applied here, and running the command again finishes it. A memory a session
changed after the list was made is not overwritten or removed; the command names it, and the base
keeps what it needs for the next sync to lose nothing. The project's lock is never held during a
call of `git`.

An unregistered project is registered, a directory that can be no project is refused as `list`
refuses it, and `[memory] enabled = false` does not matter.

| Exit | When |
|---|---|
| 0 | Synced, or there was nothing to change |
| 1 | Failed, including a change skipped because the file changed here: run it again |
| 2 | Wrong usage |
| 3 | The person did not answer `y`, or cancelled the question (above) |
| 5 | Done, or nothing to do, but some files are not memories and were left alone |
| 6 | The list was printed and nothing changed: it waits for `--yes <code>` |

## Known limits

- Two banto UIs running with the setting on in one and off in the other, sharing one
  agy home: an agy Brigade member of the one with it off lists only the Brigade tools,
  so agy deletes the `memory_*.json` tool files under
  `~/.gemini/antigravity-cli/mcp/banto/` that the other's panes read.
- An agy started by hand from inside a hosted agy pane inherits its variables and
  would serve that pane's memory, as that pane's caller. This is inferred as for a
  Director ("The `agents` setting"), not run.
- The harness behaviour was measured on Linux only, and with a stand-in for the model.
  Windows and macOS were not measured.
- banto collects no agent's own memory: `banto memory import` only tells a session how, so a
  harness whose memory its session cannot read with its own tools is not covered. Apart from `sync`, no command
  changes or forgets a memory: the file whose path `list` prints is opened and edited by hand.
- Sync without a base cannot tell a memory deleted elsewhere from a new one here, so one still
  in this machine's directory is offered to be sent back. There is no base on a new machine
  (the directory copied there, say), after the repository was made anew, and after the
  project's directory moved, which gives it a new project id.
- If a project's memory directory loses most of its files while the base record survives, the
  missing ones are listed as removals like any deletion; only an entirely empty directory is
  recognised. Read the list before `y`.
- Sync needs the network, so a sandbox without it cannot run it.
- The repository's history keeps what was removed or rewritten, secrets included.
- The confirmation code stops a changed list from being carried out, not an agent with a shell
  from running the listing command and then `--yes`.
- The folder comes from the `origin` URL as it is spelled. Another spelling of the same
  repository (another case, an ssh host alias, `ssh.github.com:443`) gives another folder, and
  two scp-style paths or ports on one host can give the same one. `remote_namespace` in
  `projects.toml` settles both; the list's heading says whether the folder is new or how many
  memories it holds.
- Deleting a project's last memory here is not sent: an empty store is read as a machine that
  has nothing yet, and receives the memories again.
- A memory marked `local_only` and removed from the repository on one machine comes back there
  if another machine had changed it meanwhile: the changed side survives.
- There is one base record per project. Running a sync against another banto repository
  replaces it even if the list is then declined, so going back to the first one compares without
  a base: nothing is removed, but memories deleted elsewhere can come back.
- TOML comments in a memory's front matter are not compared, and a replacement for dates only,
  or a conflict copy, drops them.
- After a sync that was interrupted (killed, Ctrl-C, connection lost), run it again at once on
  that machine. If another machine deletes or changes one of the same memories and syncs before
  that, this machine's next sync can offer the deleted one as new to send, or make a conflict
  copy of its own older text. Nothing is lost, and the list shows it before `y`.
- The workspace tests and the shared memory scenarios ran on Linux, macOS and Windows on
  2026-12-23, against local bare repositories. On the same day a private GitHub repository over
  SSH took 92 memories from one machine, gave them to the other two, and carried one change
  between all three. HTTPS and a prompt for a password or passphrase were not tried.
- The `import` page was not tried with agy: a real model there needs the user's sign-in.
