# banto

A resident TUI that searches and groups local Claude Code and Codex sessions and
resumes them in panes it hosts itself. There is one UI: the session list on the
left (the "chōba" is only its nickname — the ledger) and, beside it, the
sessions as live embedded panes (the "emporium" is the name of that
hosted-panes side, and of the shop metaphor). A read-only screen over the list, the
reading screen on `F5` (nicknamed the "ezu", 絵図, "the plan drawing"), shows a
brigade's open decision, Progress and Plan. banto opens no session outside its
own panes. It also has commands that read and change that list from a script
(`banto --help`).

The design and requirements start at `docs/REQUIREMENTS.md`: read it before starting work, then read the files under `docs/requirements/` that describe the behaviour you are about to change.
The architecture discipline (TEA / sans-IO: Event → State + Cmd, I/O at the edges) is `docs/DISCIPLINE.md` — new code must land inside it.

`CLAUDE.md` is a symlink to this file, not a second document — more than one
agent works in this repo and they look for different names. Edit this one.

## Commands

- Build: `cargo build`
- Test: `cargo test --workspace`
- Lint: `cargo clippy --workspace --all-targets -- -D warnings`
- Format: `cargo fmt --all`
- Scenarios (the real banto in a PTY, judged by its screen; not in `--workspace`): `cargo test -p banto --test e2e`, lint `cargo clippy -p banto --test e2e -- -D warnings`; see `crates/banto/tests/e2e/README.md`. The workflow `.github/workflows/e2e.yml` runs them daily against the newest real Claude Code and Codex (the only check that sees upstream change; `docs/DISCIPLINE.md` §8), and the README says how to sort a red run

## Layout

Four crates. The dependency direction is the discipline, not a preference —
`docs/DISCIPLINE.md` §2 lists, per crate, the dependency it must never carry.

- `crates/banto-core` — pure: `Event` → `State`, `Cmd` production. No I/O of any
  kind, enforced by dependency (`crossterm` / `rusqlite` / `notify` / `sysinfo` /
  `portable-pty` / `dirs` are forbidden here)
- `crates/banto-io` — the outside world: filesystem, process spawning, sqlite,
  clock, input events, fs watch, MCP stdio (provider / store / pty)
- `crates/banto-tui` — rendering from `&State`: pure `(frame, state, area)`
  widgets, no key handling and no terminal setup
- `crates/banto` — bin: clap CLI, raw crossterm, the one UI's event loop, and the
  wiring between the other three
  (`crates/banto/examples/` holds diagnostic tools, not product: `inspect_input_capture`
  and `ptydrv`, which drives a program in banto's PTY host through files; both run their
  tests under `cargo test` through `test = true`)
- `crates/banto/tests/e2e/` — the scenario harness: a throwaway world (`env.rs`), a PTY
  driver (`driver.rs`), a stand-in model (`stub/`) and a stand-in `crit`; its README
  holds the rules a scenario follows and how to sort a red run of the E2E workflow
- `tools/measure` — not a crate: stdlib-only Python scripts that measure token use
  and review quality from transcripts and git, with synthetic-fixture tests; see
  `tools/measure/README.md` before running them, since they read real transcripts
- `tools/keyprobe` — not a crate: stdlib-only Python that measures what a terminal
  sends for a list of keys (`keyprobe.py`, run in the terminal under test) and,
  on macOS, types them at Terminal.app, iTerm2 or Ghostty unattended
  (`keydrive.py`, which sends keys only to a window carrying a one-off title
  token); see `tools/keyprobe/README.md` before running the driver, since it
  takes the keyboard. Results go to the system temp directory, never the repo
- `tools/macrun` — not a crate: stdlib-only Python that sends the working tree to
  the operator's Mac over SSH and runs a command there (`macrun.py run -- cargo test
  --workspace`), writing on the Mac only inside one marked directory; see
  `tools/macrun/README.md` before using it, since the Mac is the operator's own
  account and the key may be their everyday one

## Invariants (never violate)

1. Every agent's own home is **read-only** — `~/.claude`, `~/.codex` (or `$CODEX_HOME`) since Codex sessions are indexed the same way, and `~/.gemini` (no variable moves it) since agy keeps its sessions under it (how each is read without writing: `docs/DISCIPLINE.md` Appendix A; the agy measurements: `docs/requirements/agy-data-sources-observed-2026-12-08.md` (Windows), `docs/requirements/agy-data-sources-observed-macos-2026-12-10.md` and `docs/requirements/agy-data-sources-observed-linux-2026-12-20.md` (Linux), listed in `docs/REQUIREMENTS.md`). banto may write only to its own config file and data directory — by default `banto/` under dirs::config_dir / data_local_dir, or the data directory (`data_dir` / `BANTO_DATA_DIR` / `--data-dir`) and `db_path` the operator chose — and the UI and `_mcp` refuse to start, and `list --json`, `archive` and `unarchive` refuse to run, with any of those inside an agent's home (the hook silently opens no store). There are two named exceptions. **(a)** Reading a SQLite database its agent may be writing — Codex's `state_5.sqlite` and `logs_2.sqlite`, agy's `conversation_summaries.db` (`banto_io::sqlite_ro`) — opens `mode=ro` when a `-wal` exists, and that open writes into the `-shm`, SQLite's own coordination index: its contents (a reader's position, measured by hash, which a comparison of names, sizes and mtimes does not see), and a fresh file when only the `-wal` was left. With no `-wal` it opens `immutable=1`, which writes nothing. The README's read-only section names it. **(b)** `banto agy install` and `banto agy uninstall` write inside `~/.gemini` as `docs/DISCIPLINE.md` Appendix A lists. No banto process runs them on its own: an operator runs them by hand, and an E2E scenario or a measurement runs them inside a throwaway home, never the real one. No other banto process or command writes there, `banto agy check` included.
2. **Never bring real session data into the repository.** Tests must use hand-made synthetic fixtures
3. Parse JSONL leniently: ignore unknown record types and fields, skip broken lines instead of erroring
4. Never allow a double resume of the same session (it forks the session history). There is one named limit: banto refuses a resume only when it reads the session as open, and lets through what it cannot read (`launch::is_live`; the Codex and agy readers say so in their own docs). **(a)** For agy that leaves a gap, measured once on macOS (agy 1.5.30) and 6 times on Linux (agy 1.6.1, ext4 and btrfs, the same shape): when two agy have one conversation open, only the first holds its presence lock, so if that one closes first, the other is still open and banto reads the conversation as not open, and a resume is not refused. With the second closing first it was refused. Windows was not measured, and no detector is built (on macOS the files an agy holds open were measured and cannot tell which conversation it is in; `docs/requirements/agy-data-sources-observed-macos-2026-12-10.md`, "Two agy on one conversation", and `docs/requirements/agy-data-sources-observed-linux-2026-12-20.md`, the section of the same name). **(b)** On Linux banto reads agy's lock through `/proc` (`/proc/locks` and the holder's open files). A holder that banto's `/proc` does not show (an agy in another pid namespace, such as a sibling container sharing the home, or a system with no `/proc`) reads as not open. A holder whose open files banto cannot read, on a filesystem where `/proc/locks` and `stat` disagree on the device (btrfs; an agy run by another user, such as root in a container), cannot be told. In both cases a resume is not refused. Measured on ext4, tmpfs, overlayfs, btrfs and WSL2's ext4; nothing else was.
5. Do not break cross-platform builds: isolate Windows-specific code behind cfg, use PathBuf for all path handling. **Gate the I/O, not the logic** — a pure helper reachable only from a `cfg(target_os)` arm is dead code on the other platform, and a `clippy -D warnings` run here can only judge the code its own cfgs left standing. CI's Windows job is the only gate that sees the other half

## Conventions

- Documentation, commit messages, identifiers, and code comments are all written in English.
  The one exception is the Japanese translations the operator asked for:
  `README.ja.md` of `README.md`, and `docs/<name>.ja.md` of `docs/<name>.md` for
  `brigades`, `agy`, `configuration`, `keys` and `read-only`. The English file stays the source. A change
  to it updates its translation in the same commit, leaving code blocks
  byte-identical except for the comments in the configuration examples
  (`README.md`, `docs/configuration.md`), which are translated (their keys, values
  and section headers stay identical)
- One line per command in the README; the paragraph goes in `--help`
- `site/index.html` is the one-page site (`.github/workflows/pages.yml`). It repeats
  parts of `README.md`: the opening pitch and the line under it, the meaning of the
  name, the hero image, the summaries under "What it does", the demo and its caption,
  the supported platforms and the install lines. When one of those changes, update it
  in the same commit. It carries no version number. The pitch is also the `description`
  in `crates/banto/Cargo.toml`
- Keep clippy clean with `-D warnings`
- A request for the operator to check a change by hand says which scenarios passed,
  on which working tree (the HEAD, and whether it had uncommitted changes). With no
  scenario that covers the change, it says so and why
- Put every external process invocation (the agent processes, liveness probes, etc.) behind an abstraction (trait) and mock it in unit tests
- **Comments earn their place.** Say what the code cannot: why it has this
  shape, a fact measured on a real machine, an incident that happened, a
  constraint an innocent edit would break, a rejected alternative someone
  would retry. Not the signature restated, not history git already holds,
  not what another comment in the crate already says. Length is proportional
  to surprise — obvious code gets none. Judge by content, not tense: the
  best comments here are past tense because their reason is a past event.
  Cite checked-in docs (`docs/DISCIPLINE.md §3`), never round numbers or
  card ids a reader cannot resolve. **A comment that has gone false costs
  more than a verbose one** — when behaviour lands, reread whatever
  described it as future.
