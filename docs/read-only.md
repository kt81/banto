# What banto reads and writes

[README](../README.md) · [日本語](read-only.ja.md)

## The agents' homes

**banto never writes anything under `~/.claude`, `~/.codex` or `~/.gemini`,** except for two
commands you run by hand, `banto agy install` and `banto agy uninstall` (see
[agy as a Director](agy.md#agy-as-a-director-beta)). Session files,
live-state files, history, Codex's `threads` and `logs` sqlite databases, agy's
conversation index and presence files, and, for an agy Worker, agy's `settings.json` trust
list and the message and transcript files of its own conversation: all strictly read-only.

There is one named exception to reading without writing. Reading a sqlite database while
its agent might be writing it (Codex's `state_5.sqlite` for the session index and
`logs_2.sqlite` for liveness, and agy's `conversation_summaries.db`) uses SQLite's own
read-only machinery: `mode=ro` when a `-wal` file exists, `immutable=1` when it does not.
`immutable=1` writes nothing. `mode=ro` writes into the `-shm` beside the `-wal`: the
contents change on the first read, whether or not the agent is running, because every
reader records where it is reading in that file; and when only the `-wal` was left behind
(crash residue), the first read makes a fresh `-shm`, about 32KB. It is SQLite's own
coordination index, not banto's data, and the agent's next run rewrites it anyway. It is
named here because "banto never writes" should mean what it says everywhere. (It was
measured on macOS by comparing the file's hash; comparing names, sizes and modification
times, as earlier checks did, does not see it, and Windows has not been compared that
way.) banto never takes the lock on agy's presence files: on Windows it opens them with
full sharing and reads one byte, on macOS it asks `fcntl(F_GETLK)`, and on Linux it reads
`/proc/locks` and the holders' open files under `/proc`, so it writes nothing there.

The UI, the agent hooks, `banto agy check` and `banto memory` write nothing under any agent's home. What
`install` and `uninstall` write and remove is listed in `docs/DISCIPLINE.md`, Appendix A.

The agents banto starts write there as they always do.

## banto's own files

banto's own files live under:

- Config: `dirs::config_dir()/banto/config.toml` (Windows: `%APPDATA%\banto\`) by
  default; see [Configuration](configuration.md) for the resolution order. Only `banto setup`,
  which you run by hand, writes it, and only once you say yes to what it shows (Enter counts).
  It refuses a file inside an agent's home.
- Data (sqlite and working files): `dirs::data_local_dir()/banto/banto.db`
  (Windows: `%LOCALAPPDATA%\banto\`) by default; `data_dir` in the config,
  `$BANTO_DATA_DIR` or `--data-dir` names another place. A data directory or `db_path` inside
  `~/.claude`, `~/.codex` or `~/.gemini` (by any name, links included) is refused: the UI and
  `banto _mcp` fail to start, `banto list --json`, `banto archive`, `banto unarchive`,
  `banto memory list`, `banto memory search` and `banto memory sync` stop with an error, and the agent hook silently opens no store.

One banto UI per database: a second `banto` that would open a database a running
one already uses refuses to start, naming the database and, when it can, the
holder's process id (the lock is `banto.db.lock` beside the database). To run a
second one, give it its own data directory or database (`--data-dir`, `BANTO_DATA_DIR`,
`data_dir`, or `db_path`).

`banto archive` and `banto unarchive` write the archive marks into that database and take
no lock, so they run beside the UI. They never create or migrate a database: a missing one,
or one at another schema, is refused with exit code 3. The UI passes explicitly selected
data and config locations to its panes as absolute `BANTO_DATA_DIR` and `BANTO_CONFIG`
values. Commands resolve their own flags and environment; a relative `data_dir` or
`db_path` inside a config is resolved from the command's working directory and can select
another database. Check `db_path` in the output.
