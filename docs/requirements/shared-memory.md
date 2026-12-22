# Shared memory

Notes that sessions in one project share, kept by banto in its own data directory
and offered to the agents as five MCP tools on banto's `banto` server. A session
opened on its own gets it as a Brigade member does, in Claude Code, Codex and agy.
It is separate from each agent's own memory, which banto neither reads nor writes.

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
ignored, so a config written for a later build still loads.

With it off, nothing is registered or written for it, no pane is given a memory tool,
a session outside any Brigade is given no banto server, and agy's tool list is the
Brigade tools alone, with no server instructions.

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
`remote_namespace`, which this build keeps and does not use.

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
`local_only` is kept for a later build that syncs memories and changes nothing now.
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
- There is no import of an agent's own memory, no command for reading or editing
  memories, and no sync between machines.
