# banto (番頭)

[日本語](README.ja.md)

![The bantō at his counter, writing in a ledger whose rows glow like a
terminal list, while clerks carry boxed sessions between the shelves,
one box glowing mid-handoff](docs/assets/banto-hero.png)

**A full-screen terminal UI for Claude Code and Codex: every session on your
machine in one searchable list, several of them running side by side, and a Director
session that hands work to Worker sessions.**

Spec-driven orchestration: an orchestrator–workers setup anchored to a plan of record,
with a progress ledger gated at plan completion.

*番頭 (bantō) is the head clerk of a traditional Japanese merchant house, who
stays on the premises and runs the shop.*

![banto on WSL: a new session is renamed and made a Director with three Workers, two
Claude Code and one Codex; the Director gives them role names, they report back over
banto's relay, the Director consults the Goinkyo, and you pick one of the options the
Director lays out](docs/assets/brigade-demo.gif)

*Recorded on WSL and sped up 3 to 5×, and 40× while the Goinkyo (an advisor session
the Director consults) is thinking.*

## What it does

The list on the left is the **chōba** (帳場, "the shop counter"): every session,
built read-only from the session files Claude Code writes under `~/.claude` and the
session index Codex keeps under `~/.codex`. Search it, pin, group and archive, and
start a new session in a directory you pick or type. Pick a session to resume it, no
id needed: it opens in a pane on the right (大店, the *emporium*), swapped like Vim
buffers and kept alive in the background. One already open is switched to. One
running anywhere else (another banto, a bare `claude`) is refused with a message and
never started twice, since resuming a running session forks its history (agy has
[limits](docs/agy.md#open-conversations-and-resume-limits)).

agy (the Antigravity CLI) is partly supported, as a **beta**. [agy in banto](docs/agy.md) says
what works, how to set it up and what the limits are.

### Director/Worker brigades

A brigade is a Director session and the sessions that work for it. banto relays their messages,
so a round trip between them needs no human in between.

- **Director**: the session you press `B` on. It splits the work into errands for Workers, and
  can add Workers (up to `max_workers`, 16 by default).
- **Worker**: a fresh session banto spawns beside the Director, running Claude Code, Codex or
  agy (beta). It takes errands and reports back.
- **Goinkyo**: an advisor the Director opens with `consult_goinkyo`, by default also without
  being asked, on disputes and design questions (`goinkyo_consult`).
- **Planner**: a session the Director opens with `open_planner` for work that spans several
  errands and is not yet settled. It works out a Plan with you in its own pane.

Nothing in a Plan is settled until you approve it: press `A` on the reading screen (`F5`), or
tell the Director in words ([approving a Plan](docs/brigades.md#approving-a-plan)).

By default a Claude or agy member that banto starts acts without asking for most things
([permissions](docs/brigades.md#permissions)). A Codex Worker follows your own Codex settings.

With `relay = "auto"` (the default) a relayed message wakes an idle member, which starts a turn
over its whole context, so a message can cost a turn even when it asks for nothing. Before the
first Codex brigade, banto opens a pane once for you to approve its hook in Codex.

[Brigades](docs/brigades.md) has each member's tools, approval, the quiet bell and the rest.

## Status & caveats

- A personal tool, pre-1.0, moving fast. Interfaces and the on-disk schema migrate
  forward but nothing is promised yet. An older build cannot open a database a newer
  one has migrated ([Upgrading](#upgrading)).
- banto has no supervisor, by design. Sessions hosted in banto's panes end when banto
  does, each after an ordinary console-close so `claude` finalizes its history as on
  any window close. banto is a workbench you sit at, not a daemon that keeps work
  running behind you.
- Claude Code's session-file formats are undocumented and may change; banto
  parses leniently, but a future release could still surprise it.
- Codex's remote control (`/rc`) is not available in a Codex pane banto opens, alone or
  in a brigade: Codex offers it only for conversations its background server runs, and
  the settings banto passes on the command line make Codex run the conversation in the
  pane's own process. Claude Code and agy are not affected.
  [What was looked at](docs/notes/codex-remote-control-2026-12-30.md).

## Read-only guarantee

**banto never writes anything under `~/.claude`, `~/.codex` or `~/.gemini`,** with two exceptions:

- `banto agy install` and `banto agy uninstall`, which you run by hand
  ([agy as a Director](docs/agy.md#agy-as-a-director-beta)).
- SQLite's `-shm` file. Reading Codex's `state_5.sqlite` and `logs_2.sqlite` or agy's
  `conversation_summaries.db` while a `-wal` file is beside it goes through SQLite's own
  `mode=ro`, which rewrites the `-shm` there, and makes one (about 32KB) when it is missing.
  It is SQLite's reader index, not banto's data.

banto's own files are its config (`dirs::config_dir()/banto/config.toml`; Windows:
`%APPDATA%\banto\`) and its data directory (`dirs::data_local_dir()/banto/`; Windows:
`%LOCALAPPDATA%\banto\`), and it will not use a data directory or database inside one of those
homes. [What banto reads and writes](docs/read-only.md) has the rest.

## Install & upgrade

You need `claude` (Claude Code), `codex` and/or `agy` (the Antigravity CLI) on your `PATH`, or
[named in `config.toml`](docs/configuration.md). banto hosts the real CLIs and does not bundle
them.

banto runs on Windows x64, Linux x64 with glibc 2.35 or newer (musl systems such as Alpine
build from source), and macOS on Apple silicon. Intel Macs and Windows on ARM have no prebuilt
binary.

### One-line install

Windows: type this into an open PowerShell (Windows PowerShell 5.1 or PowerShell
7; no `-ExecutionPolicy` wrapper is needed):

```powershell
irm https://github.com/kt81/banto/releases/latest/download/install.ps1 | iex
```

Linux and macOS:

```sh
curl -fsSL https://github.com/kt81/banto/releases/latest/download/install.sh | sh
```

The installer runs the new binary once before replacing anything, so a build that cannot start
here leaves your current banto untouched. It refuses to overwrite a `banto` that is not a banto,
and warns when more than one is on `PATH`: only the first is replaced. It never edits your
`PATH` or any shell profile; when the directory is not on `PATH` it prints the one line that
adds it.

Then run `banto`.

`banto setup` can write [`config.toml`](docs/configuration.md) for you from a few questions, though
banto runs without one.

banto lands where the `banto` on your `PATH` already is; failing that in
`BANTO_INSTALL_DIR`; failing that in `%USERPROFILE%\.local\bin\banto.exe` on Windows
or `~/.local/bin/banto` elsewhere. `BANTO_VERSION` names a release tag instead of the latest.
In PowerShell, set these two variables first in the same window; in a Unix shell, put them on
the `sh` side of the pipe.

### Install by hand

Download the archive for your platform from the
[Releases page](https://github.com/kt81/banto/releases) and extract the single `banto` /
`banto.exe` into the one directory banto lives in.

The binaries are not signed, so one downloaded with a browser may be stopped:

- Windows: SmartScreen may appear. "More info" → "Run anyway" starts it.
- macOS: Gatekeeper may block it. `xattr -d com.apple.quarantine banto` lets it run.

### Install from source

```sh
cargo install --git https://github.com/kt81/banto banto --locked
```

This needs a recent stable Rust toolchain (edition 2024) and a C compiler (the
bundled SQLite is compiled from C), and installs into `~/.cargo/bin`.

### One banto per machine

Keep exactly one banto binary, at one path with no space in it: Codex trusts banto's hook by its
full command, banto's path included
([replacing it in place](docs/notes/codex-briefing-spike.md#addendum-2026-11-18-replacing-banto-at-the-same-path-keeps-the-trust)).
The installer replaces in place, and warns about a space or a second banto on `PATH`.

### Upgrading

Quit banto, run the same install line, start banto again (both installers refuse
while a banto is running from the target file).
The first start migrates the database in place after copying it to `banto.db.before-v<N>`
beside it (the database as it was at schema `N - 1`; `banto --version` shows a build's schema).
Going back needs the older build and that copy.

### Windows Defender

Microsoft Defender may flag `banto.exe` as malware and end it, with every session it hosts
([a past case](docs/notes/windows-defender.md)). If it flags a release you downloaded,
[open an issue](https://github.com/kt81/banto/issues) with the detection name and your
definitions version. Please do not add an exclusion: it would also hide a file that really had
been tampered with.

### Uninstall

If you set agy up for Brigades, run `banto agy uninstall` first, with agy closed. Then delete
the one `banto` binary (`where.exe banto` / `command -v banto`) and, to remove its data, its
[config and data directories](docs/read-only.md#bantos-own-files). Sessions stay with their
agents, and Codex's `trusted_hash` for banto's hook in `<codex home>/config.toml` is harmless.

## Keys

The status bar names the keys for where the focus is.

| Key | Action |
|---|---|
| `j`/`k`, arrows | Move the selection |
| `Enter` | Open the session in a pane; on a Director, its whole brigade |
| `n` / `/` | New session / search |
| `p` / `d` / `g` | Pin / archive / join a group |
| `Tab` / `a` | Grouped view / also show hidden and archived sessions |
| `B` | Make a Director and spawn its Workers (on a Director: disband) |
| `x` | End what the selected row runs: ends the processes, deletes nothing |
| `F2` | Move between the list and the panes |
| `F5` | Read a brigade's decision, Progress and Plan, and approve the Plan |
| `Ctrl+B` … | Pane and tile commands |
| `q` / `Esc` | Quit, which ends every hosted session; asks unless all are idle |

In a pane, `Ctrl+J` is the newline that works in every terminal. [Keys](docs/keys.md) has every
key, the bench, the mouse and the notes for each terminal.

## Commands

```sh
banto                    # the UI
banto list               # sessions as plain text, newest first; reads the session files only
banto list --json        # the UI's list as one line of JSON: archive marks, pins, groups, roles
banto archive ID...      # archive sessions; `-` reads the ids from standard input
banto unarchive ID...    # put archived sessions back
banto versions           # the agent versions Claude Code and Codex keep on record
banto memory list        # the shared memory of this directory's project as text, newest first
banto memory search WORD...  # the memories that have all the words, best first
banto memory import      # print the steps for an agent session to move older memory in; moves nothing
banto memory sync        # sync this project's shared memory with a Git repository; asks before anything changes
banto setup              # write config.toml from a few questions
banto agy install        # set agy up for Brigades (beta); also `uninstall` and `check`
```

`list --json`, `archive` and `unarchive` are for scripts and agents; the `--help` of each has the
JSON shapes, the exit codes and what it refuses. To let your agents use them, add this line to
your own `CLAUDE.md` or `AGENTS.md`:

```text
banto's session list can be read and changed with the `banto` command; run `banto --help` first.
```

With `[memory] enabled = true`, sessions of one project share notes through banto. To bring an
agent's own memory of a project in, ask a session in that project: "Read `banto memory import`
and move this repository's memory." `banto memory sync` carries the notes between your machines
through a Git repository you name. Use a private one: they are sent as plain text, and its
history keeps what you remove later. It asks before anything changes, and nothing syncs on its
own.

## Configuration

`config.toml` is optional, by default in `dirs::config_dir()/banto/` (`%APPDATA%\banto\` on
Windows). A file that does not parse stops banto with the line and column of the error.

```toml
agents = "all"              # which products are listed: "all", or some of "claude", "codex", "agy"

[brigade]
workers = 1                 # Workers spawned with a new brigade (1..=8)
relay = "auto"              # "auto" wakes idle members, each wake a turn; "manual" does not

[brigade.claude]
worker_model = "sonnet"

[brigade.codex]
worker_model = "terra"

[memory]
enabled = false             # true: sessions of one project share notes
```

[Configuration](docs/configuration.md) has a longer example, the variables that move the
agents' homes and how `~` is read. The model and effort keys decide what each role costs (Fable
bills usage credits on some plans), and `message_log = true` writes brigade messages to a file
in full.

## Further reading

For using banto: [agy in banto](docs/agy.md), [Brigades](docs/brigades.md),
[Configuration](docs/configuration.md), [Keys](docs/keys.md) and
[What banto reads and writes](docs/read-only.md).

For working on it: [docs/REQUIREMENTS.md](docs/REQUIREMENTS.md) holds the design and
requirements, [docs/DISCIPLINE.md](docs/DISCIPLINE.md) the architecture discipline (a pure core,
I/O at the edges), [docs/notes/](docs/notes/) the on-device verification notes, and
[tools/measure/](tools/measure/README.md) Python scripts that measure what a team of
agents spends and how its changes fare in review (not part of the build).

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in the work by you, as defined in the Apache-2.0
license, shall be dual licensed as above, without any additional terms or
conditions.
