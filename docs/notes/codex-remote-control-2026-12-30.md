# Codex remote control for banto's Codex panes (2026-12-30)

Codex 0.180.0 has a remote control (`/rc` in the TUI, `codex remote-control`
on the command line) that lets a phone or another client continue a
conversation. This note records why it does not work in a Codex pane banto
opens, which ways of making it work were examined and why none was built, and
what to watch upstream before looking again.

**Decision (2026-12-30): build nothing and track upstream.** The README's
"Status & caveats" states the limit; this note is the record behind it. No code
was changed.

Each fact is marked **source** (read in the Codex source, tag `rust-v0.180.0`,
commit `cc8ab2ea56`, paths relative to `codex-rs/`; the binary was not run for
it), **issue** (a report in openai/codex, not reproduced here, and often made on
another version), **measured** (observed on a machine, with a stand-in model and
no login, in a throwaway `CODEX_HOME`) or **inference** (reasoned from those,
not observed). Nothing here copies a conversation, a path of the machine it ran
on, or a person's name.

## Why remote control does not work in a banto pane

- Remote control reaches only conversations that Codex's shared background
  server (the managed `app-server` daemon) runs. A conversation run by any
  other process is not offered: a maintainer says so in openai/codex #61627
  (**issue**), and the TUI's `/rc` is defined as managing "the local background
  server" (`tui/src/slash_command.rs`, **source**).
- A plain `codex` connects to that server, starting it if needed:
  `DaemonAutoStart` is `Stable` and on by default
  (`features/src/lib.rs`, `tui/src/startup_orchestration.rs`, **source**).
- banto always passes `-c` overrides: the three notification settings for every
  Codex pane, and for a brigade member also the hook, the MCP server, effort and
  the auto-compact threshold. A `-c` key outside a short allowlist
  (`suppress_unstable_features_warning`, `tui.fullscreen_transcript`, boolean
  `features.*`) makes the TUI run its own in-process server instead
  (`tui/src/daemon_startup.rs`, `config_exclusion`, **source**). It does so
  without a message (openai/codex #65994, **issue**). That a banto-style `-c`
  gives "Not connected to the local background server" was **measured** on
  0.171.0 (`codex-wake-spike-2026-11-23.md`).
- In such a pane `/rc` shows one disabled entry ("Remote control requires the
  local background server"), alone or in a brigade (**measured**, 0.180.0,
  Windows). The in-process server has no remote-control handle at all
  (`app-server/src/in_process.rs`, **source**), and no setting, feature flag or
  TUI argument turns it on: the `remote_control` feature is `Removed`, and
  `--remote-control` belongs to `codex app-server` (**source**; hidden paths of
  managed or cloud configuration were not examined).
- Claude Code and agy are not affected. Whether agy's remote control works, and
  under which conditions, was not looked at.

## The unit of remote control

- **One server process per home and account at a time (issue).** The
  registration is keyed by `(websocket_url, account_id, client_name)` in the
  home's state database, and `client_name` is empty for every transport except
  stdio, so every server on one `CODEX_HOME` shares one registration
  (`state/src/runtime/remote_control.rs`, **source**; sharing is an
  **inference**). Many reports say that a second server on the same home and
  account is refused with HTTP 409 `Remote app server already online`
  (openai/codex #39547, #52099, #69341, **issue**). The client code has no
  special case for 409 (**source**); the refusal is the backend's and was not
  reproduced on 0.180.0. A separate `CODEX_HOME` would separate registrations,
  but it also separates history, login and settings (#33750, **issue**), which
  does not suit "one brigade".
- **The connected side sees every conversation of the home.** `thread/list`
  reads the home's whole store, not only loaded threads, and nothing filters it
  by how the client connected (`app-server/src/request_processors/thread_processor.rs`,
  **source**). A phone that reconnects resumes the threads it touched
  (#44449, **issue**).
- **A second process cannot take a conversation another process holds.** A
  resume of a held conversation fails with `-32600 ... already has an active
  writer`, and an upstream test pins it
  (`app-server/tests/suite/v2/thread_resume.rs:653`; the lock is
  `rollout/src/writer_lock.rs`, **source**). The TUI falls back to a read-only
  snapshot (`tui/src/app_server_session.rs`, **source**). So two writers on one
  conversation do not happen. The 409 above is a different thing: it is about
  servers, not conversations.
- **The lock lasts as long as the conversation is loaded, not as long as a
  turn.** It is taken at create or resume and released when the server unloads
  the thread (`thread-store/src/local/live_writer.rs`, **source**). A thread is
  never unloaded while it is running or has a subscriber; after the last
  subscriber leaves it is unloaded `thread_unload_delay_secs` later, 60 s by
  default (`app-server/src/request_processors/thread_lifecycle.rs`,
  `core/src/config/mod.rs`, **source**). A turn in progress therefore goes on
  after the client is gone. Users report the lock outliving the client for many
  minutes (#44449, #37450, **issue**).
- In a banto pane the server is the pane's own process, so closing the pane
  releases the lock (**inference**: the process exit releases an OS lock).

## The four forms examined

All four aim at remote control for brigade members (a single pane would be
simpler, but a member is what is wanted). The ideal would be every member on one
server; the bar is not to stand on a fragile base. Three tests were applied
to each: (1) does it rely on something undocumented (a hidden argument, a
`CODEX_INTERNAL_*` variable, an experimental API); (2) does it break silently;
(3) does Codex's own behaviour (restart, update, reconnect, `/new`, `/clear`,
`/fork`, in-TUI `/resume`) lose the configuration or the member's identity,
where only timing could win.

| Form | Result | Reason |
|---|---|---|
| A. Enable it in the pane's own process | Impossible | No setting, feature or argument does it (above). |
| B. One `app-server --remote-control` per member, panes attach with `--remote` | Rejected | Only one remote-controlled server per home and account (409, **issue**). `--remote-control` is a hidden argument (**source**). `/rc` in a `--remote` pane is disabled too, and `codex remote-control start` refuses a server the daemon did not start (#33750, **issue**). `--remote` resumes also drop sandbox and permission settings (**source**). |
| P. banto speaks the app-server protocol to the shared server and passes each conversation its config | Rejected | `thread/start` and `thread/resume` take a per-conversation `config` (`app-server-protocol/src/protocol/v2/thread.rs`, **source**), but it lives only while the conversation stays loaded: after a daemon restart or update Codex resumes the conversations itself, with no `config`, and a resume of a loaded conversation ignores one (`app-server/src/message_processor.rs`, `thread_processor.rs`, **source**). The TUI's own `thread/start`, resume, reconnect and fork send only an allowlist that has no `mcp_servers` or `hooks` (`tui/src/app_server_session/launch_overrides.rs`, **source**), so after `/new` a member would run with no banto tools, silently (**inference**: not run). The whole of `codex app-server` is marked `[experimental]` in its help (**source**). |
| G. Register banto's MCP server and hooks once in the operator's `config.toml`, tell members apart by conversation id | Set aside | Needs no hidden argument, and the ids are there: the hook gets `session_id` and a model-started MCP call gets `_meta.threadId` and `sessionId` (`hooks/src/schema.rs`, `core/src/mcp_tool_call.rs`, **source**). But: `/new`, `/clear` and `/fork` start a new thread id, and neither the hook input nor the MCP meta names the previous one, so the member is lost (`tui/src/app/session_lifecycle.rs`, **source**; the consequence is an **inference**). The ids are unknown at MCP `initialize` and `tools/list`, so tool lists cannot differ by role and every Codex conversation of the operator would carry banto's tools. A first prompt can carry a token that the `UserPromptSubmit` hook reads, but SessionStart's input has no prompt (**source**; not run). Per-launch effort and a Workers-only auto-compact threshold have no route that keeps the pane on the shared server (**source**). The bell would have to come from OSC 7501 or from a `[tui]` setting that applies to every Codex run. Registering in `config.toml` needs an exception to the rule that banto does not write an agent's home (the kind `banto agy install` has). |

The `-c` route itself is at risk: an upstream change says Codex is "phasing out
`--config`" and measures when overrides alone keep the TUI off the shared server
(openai/codex PR #65578, merged 2026-12-03; **issue**, taken from its
description). See the third condition below.

Change rate over `rust-v0.170.0..rust-v0.180.0` (about 10 releases,
2026-11-17..2026-12-23; **source**, `git log` limited to each path):
`tui/src/daemon_startup.rs` 4 commits (each widened what stays on the shared
server), `tui/src/app_server_session/launch_overrides.rs` 6 (the file is new
as of 2026-11-30), `hooks/src/schema.rs` 2 (optional fields added), the function
that adds the ids to MCP calls 0. Whether that rate is acceptable was not
decided.

Not examined: whether a daily E2E could cover a form (starting a shared server
in a throwaway home may download or need the network, **not checked**), and the
phone's own screens (what it shows for several registrations, **not checked**).

## What any form would need first

- **Knowing whether a conversation is open, from Codex's lock.** banto today
  reads it from the newest row of Codex's log database (the process id in
  `process_uuid`), which says which process logged last, not whether the thread
  is loaded. The lock file `CODEX_HOME/thread-writer-locks/<thread id>.lock` is
  empty and is never written to, and an OS-level whole-file lock holds it
  (**source**). It can be read without writing and without taking a lock:
  - Windows: open it read-only with full sharing and read one byte; while held
    the read fails with error 33 (**measured**, with a program that takes the
    same lock call Codex does, not a real Codex; the way agy's presence lock is
    already read).
  - Linux: `/proc/locks` plus `stat` of the file shows the holder's pid
    (**measured** the same way, ext4 under WSL2). The existing agy reader
    (`crates/banto-io/src/agy_presence.rs`) applies with its documented limits
    (a holder in another pid namespace, or btrfs with unreadable fds).
  - macOS: **not measured.** The same `flock(2)` call is used, and an
    `fcntl(F_GETLK)` read may see it (**inference** from banto's agy notes).
  - **Never probe with a try-lock.** Codex takes the same lock with an exclusive
    try-lock on a free file for its own resume and housekeeping, so a probe that
    holds it for an instant makes Codex's resume fail with "already has an
    active writer": 1810 of 3000 Codex-style attempts failed against a tight
    probe loop on Linux, and about 2900 of 3000 on Windows (**measured**; an
    extreme rate that shows the mechanism, not the real one). An open that can
    create the file is also unsafe, since Codex's sweep deletes unheld lock
    files.
  - The lock file may remain with no holder, so its presence means nothing.
  - Every conversation has had the lock since 0.147.0. Its path has not changed
    since it first shipped in 0.146.0; who takes it, and the coordination around
    it, changed five times, last in 0.179.0 (**source**, git history).
- **The lifetime of a conversation on a resident server.** The lock says only
  "loaded somewhere" (see "The unit of remote control"). With the shared server,
  banto's current reading refuses a resume of a conversation long after its TUI
  closed. **Measured** on 0.180.0, Windows, throwaway homes: a thread made by
  plain `codex` stayed refused after the TUI closed, at once, about 2 minutes
  later and about 9.5 minutes later (longer not measured); the daemon wrote its
  "Agent loop exited" row a minute after the close and banto still refused;
  `codex app-server daemon stop` ended it. About 40 s after the close, before
  that row, Codex itself refused the resume ("This conversation is open in
  another app"). The details are in
  `docs/requirements/codex-data-sources-observed-2026-07-26.md`, "Shared daemon
  liveness limit". Reading the lock instead would show the holder
  (the daemon), not whether anyone is using the conversation.

## What to watch upstream, and when to look again

Watch openai/codex issues #61627 (remote control for an existing CLI
conversation), #65994 (a `-c` silently stops using the shared server), #44449,
#39547 and #69341 (the lock outlives its client; two servers on one home), #33750
(SSH and remote-control clients sharing one server), and PR #65578 (`--config`
being phased out). At 0.181.0-alpha.34 (2026-12-28) none of the files that hold
this (`rollout/src/writer_lock.rs`, `app-server-daemon/`,
`app-server-transport/`) had changed, but `tui/src/lib.rs` and
`tui/src/daemon_startup.rs` had, and the change to the embedded fallback was not
read.

Look at this again if any of these happens:

1. A conversation started with a `-c` outside the allowlist (at least
   `mcp_servers.*` and `hooks.*`) runs on the shared server, that is,
   `config_exclusion` in `tui/src/daemon_startup.rs` changes.
2. Remote control becomes usable for a conversation that the shared server does
   not run (#61627).
3. Codex removes `-c` or makes it ineffective (the direction of PR #65578).
   Then banto's Codex launch has to be rebuilt whatever remote control does,
   and the examination of form G above is the starting point.
4. The lock of a merely loaded conversation is released, or ownership can be
   handed over (#44449, #39547, #69341).

Nothing was posted upstream.
