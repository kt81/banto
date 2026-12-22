# Memory MCP spike — what reaches the model, per harness (2026-12-22)

## Question

A memory served by banto over MCP has to work in a session opened on its own, not
only in a Brigade member, and it has to do so in Claude Code, Codex and `agy`.
Before planning it:

1. Without a SessionStart hook, what of an MCP server's `instructions` and tools
   does Codex show the model?
2. The same for Claude Code, on a new session and on a resumed one.
3. What does `agy` do with one `banto` server whose tool list differs between
   two panes?
4. What can a session's sandbox read and write when it imports existing memory,
   and what local memory is on disk?

## Environment and method

WSL2, Linux 6.18.58.1, Ubuntu 26.04.1, Python 3.14.4. `codex-cli 0.179.0`,
Claude Code 2.1.355, `agy` 1.6.2. Linux only.

For spikes 1–3 and the Claude Code part of spike 4, every run was inside
`bwrap`: no network but loopback, `/home`, `/tmp` and `/run` on tmpfs, only the
binary under test bound in read-only, and a throwaway home
(`CODEX_HOME`, `CLAUDE_CONFIG_DIR` or `HOME`). The model was a stand-in on
`127.0.0.1` that logged each request body and answered with scripted replies, so
no real tokens were spent. The MCP server was a throwaway stdio one that logged
every inbound line and put a distinct token in each channel (`instructions`,
tool description, schema property description). Findings come from request
bodies, server logs, the filesystem and the screen, never from asking a model
what it can see.

One caveat: before the sandbox existed, `codex --version`, `codex --help`,
`codex exec --help`, `codex features list`, `claude --version` and
`claude --help` were run on the host, against the real homes. Whether they wrote
there was not established. No spike run could reach the real homes.

Because the model was a stand-in, "a tool call works" below means the harness
executed a scripted call. It says nothing about whether a real model chooses to
make one.

## Spike 1 — Codex 0.179.0

Models from the bundled catalog: the default `gpt-6.3-astra`
(`tool_mode = code_mode_only`) and `gpt-5.5` (`tool_mode` null). The server
receives `server/discover`, `initialize`, `notifications/initialized` and
`tools/list` (about 0.2 s).

### What a hookless `codex exec` sends

- MCP tools are deferred. No tool name, description or schema text is in the
  request.
- `initialize.instructions` is there in part, in a developer message:
  `<tools>\nDeferred tool namespaces:` … `- mcp__<server>: <text>`. The text is
  the **first non-blank line only, capped at 250 characters** (characters, not
  bytes), `...` included. With no instructions, only the namespace name appears.
- `-c developer_instructions=…` arrives as a developer message of its own; MCP
  stays deferred. `model_instructions_file` and `instructions` arrive too, but
  **replace** the base instructions.
- No effect on exposure: `enabled_tools`, `default_tools_approval_mode`,
  `features.code_mode.excluded_tool_namespaces`, `--enable` of
  `prefer_search_mcp`, `code_mode_tool_search`, `non_prefixed_mcp_tool_names` or
  `code_mode_all_tools_schema`, `--disable code_mode` or `code_mode_only`.

### Getting full declarations into the first request

Both keys were found in the binary; no documentation for them was found.

| Setting | `gpt-6.3-astra` | `gpt-5.5` |
|---|---|---|
| `features.code_mode.direct_only_tool_namespaces=["mcp__<server>"]` | declared | declared |
| `mcp_servers.<server>.omit_tools_from=["deferred","code_mode"]` | declared | declared |
| `omit_tools_from=["deferred"]` | inside the `exec` tool's description | declared |
| `omit_tools_from=["code_mode"]` | declared | still deferred |

With both `omit_tools_from` values, the namespace description carried the whole
`instructions` (40,000 characters, not truncated, newlines kept).

### Startup

The first request waits only about 1 s for a server that is not `required`.
A server delayed 0.3 or 0.7 s was included; at 1.5, 3, 20 or 45 s the request
went at about 1.19 s without it (deferred or declared, `exec` or TUI).
`mcp_servers.<server>.required=true` makes the request wait (3.2 s and 20.2 s
measured). `startup_readiness` did not.

### Resume

For a session made without the server and resumed with it, the server is
announced in a later developer message. **Changed `instructions` are announced
again** on resume ("Updated instructions for the … namespace:"; on `gpt-5.5`
with declared tools, `tools[]` carries the new text). A changed tool description
was also sent, for declared tools.

### Approval

`exec`, with `on-request` and read-only, and with `-a never -s read-only` (same
results). A refused call reads "MCP tool call cancelled: interactive approval is
unavailable in exec mode".

| Tool annotation | Runs under approval mode |
|---|---|
| `readOnlyHint: true` | unset, `auto`, `writes`, `approve` (not `prompt`) |
| `readOnlyHint: false` | `approve` only |
| none | `approve` only |

`mcp_servers.<server>.default_tools_approval_mode` sets the mode for a server and
`mcp_servers.<server>.tools.<tool>.approval_mode="approve"` for one tool. In the
TUI, a write tool with no mode set prompts; a `readOnlyHint: true` tool and an
approved one run unprompted.

### SessionStart hook output

The 10,000-byte limit still holds. 9,900 and 10,000 B arrived whole; 10,001 B
was cut to a preview of about 10,100 B (head and tail) plus the path of a file
holding all of it. The limit counts bytes. Same on `gpt-5.5`.

## Spike 2 — Claude Code 2.1.355

`ANTHROPIC_BASE_URL` pointed at the stand-in. Runs set
`_CLAUDE_CODE_ASSUME_FIRST_PARTY_BASE_URL=1`; without it the tool-search shape
was the same, with fewer beta headers.

### New session

- Inline JSON `--mcp-config` is accepted on Linux, as is a file path.
- With `-p` (opus, sonnet and haiku alike): a tool carrying
  `_meta: {"anthropic/alwaysLoad": true}` is declared in `tools[]`; any other
  appears **by name only**, in a `role: system` message's deferred list.
  `initialize.instructions` is in that message, under
  `# MCP Server Instructions`.
- `instructions` are **cut above 4,096 characters**. A 10,000-character tool
  description was cut too (exact boundary not probed); a 10,000-character schema
  property description was not.
- `-p` waits for MCP: servers delayed 0.5, 3 and 8 s were included. At 40 s the
  request went at 30.1 s with no tools, instructions or names.
- **Interactive TUI: a first prompt passed on the command line (`-- <prompt>`,
  as `crates/banto/src/launch.rs` does for new sessions) is sent about 0.19 s
  after spawn, before MCP connects.** That request has no MCP tools and no
  instructions, only a notice that the server is still connecting. Server-level
  `alwaysLoad` and `MCP_CONNECTION_NONBLOCKING=0` did not change this. The
  second turn has them. A prompt typed 5 s after start had them when the server
  was up.

### Resume with `--mcp-config` newly attached

- **Without** `--system-prompt-snapshot off`, the tools do appear: an
  `alwaysLoad` tool in `tools[]` (`defer_loading: true`) plus a late system
  message with the deferred names and the instructions. The system blocks are
  those of turn 1, so a new `--append-system-prompt` is **not** sent.
- With it off, the tool is declared plainly, the system blocks are rebuilt and
  the new appended prompt is sent.

With the server attached on both turns, **changed `instructions` are not sent
again**, with or without the flag. A changed tool description keeps its old text
by default and is sent with the flag off.

### Approval

- `-p`, default mode: every MCP call is refused until allowed, `readOnlyHint` or
  not.
- `--allowedTools` allows with `mcp__<server>`, `mcp__<server>__*` or
  `mcp__<server>__memory_*`; not with `mcp__*`, another tool's name or another
  server's pattern. `permissions.allow` in `--settings` with the exact name
  works.
- `dontAsk` denies unless allowed. `acceptEdits` still refuses.
- `plan`: a `readOnlyHint: false` tool is refused even when allowed. A
  `readOnlyHint: true` tool runs when allowed, and otherwise goes to the
  auto-mode check. An unannotated tool is refused.
- Interactive with `--permission-mode default` or `manual`: both kinds prompt;
  `--allowedTools` removes the prompt.

## Spike 3 — `agy` 1.6.2

The server was registered as `banto` with `agy mcp add` and the wrapper of
`crates/banto-core/src/agy_install.rs`, which starts it only when
`BANTO_AGY_MCP` is set. It listed 23 stand-in tools in a "brigade" mode (18
brigade names and 5 `memory_*`) and 5 in a "standalone" mode (the `memory_*`
alone), with different `instructions`.

### Standalone, one pane

- With `BANTO_AGY_MCP` set and no `BANTO_AGY_HOOK`, `agy` connects and lists
  tools about 0.15 s after spawn. It writes
  `antigravity-cli/mcp/banto/<tool>.json` for each tool and `instructions.md`.
- The request (about 51 KB) has an `<mcp_servers>` section with `# banto`,
  `Instructions: instructions.md` and `Lazy:` followed by **tool names only**.
  Neither the instructions text nor any description or schema is in it. The
  model is told to read those files.
- With `--settings` allowing `mcp(banto/*)`, a `call_mcp_tool` runs without a
  prompt. Without it, `agy` asks "Allow calling this tool?" and nothing reaches
  the server.
- With `-i <prompt>`, the first request already lists the tools and the call
  runs: `agy` waits for MCP.

### Brigade (23) first, then standalone (5), same home

- The second `agy` **deletes all 18 brigade `.json` files** and overwrites
  `instructions.md` and the five `memory_*.json`. Nothing restores them: not
  later turns in either pane, not the second pane exiting.
- The first pane's prompt still lists all 23, and its brigade calls still reach
  its own server.
- But its `read_file` of a brigade schema, which worked before, now returns
  "file does not exist". The files it would read for `memory_*` and
  `instructions.md` are the standalone ones.

### Standalone first, then brigade

- The directory grows to 24 files. **Nothing leaks into the standalone pane's
  prompt**, which still lists 5. Its `instructions.md` on disk is now the
  brigade's.
- A call to a tool it does not list is **forwarded to its own server** anyway
  (also when no schema file for it exists), so `agy` does not filter tool names.
- A further standalone pane shrinks the directory to 6 files again.

In short, the directory holds the tool list of whichever `agy` listed last, at
its startup. Turns do not rewrite it.

### `BANTO_AGY_MCP` unset

The pane starts with a clean screen. Its request has no `<mcp_servers>` section
and no `call_mcp_tool`. Schema files left by an earlier pane stay on disk and do
not enter the prompt. The only trace seen is in `/mcp`:
`✗ banto error: connection closed: calling "initialize": EOF`. No matching line
was found in `agy`'s logs.

## Spike 4 — Import sandboxes and local memory

### Codex, `workspace-write` sandbox

Measured in a separate run on Linux and recorded here as reported; not re-run for
this note. `mktemp -d /tmp/…`, then write, read and delete, succeeded. On
`~/.claude`, `~/.codex`, `~/.gemini` and `~/.local/share`, `test -d`, `test -r`
and `test -w` exited 0, 0 and 1: readable, not writable.

### `agy`, default sandbox

Also from a separate run, recorded as reported and not re-run. Staging under
`/tmp` (write, `cat`, `read_file`, delete) succeeded. `~/.claude` and `~/.codex`
were **not there at all** ("No such file or directory", a synthetic mount
namespace), and most of `~/.gemini/antigravity-cli` was hidden, including
`conversation_summaries.db` and `settings.json`.

### Claude Code 2.1.355, `-p`, default permission mode, no settings

- Its Bash sandbox is off. The host had `bwrap` but not `socat`; with
  `sandbox.enabled=true` Claude Code warns that `socat` is missing and runs
  commands unsandboxed.
- `cat` inside the workspace works. `cat` of a file outside it is blocked.
  Reading outside it, writing under `/tmp`, and a `mkdir`/`echo`/`cat` staging
  command under `/tmp` all need approval, which `-p` cannot give.
- With `--allowedTools Bash`, the outside read and the `/tmp` staging both
  succeed. The only barrier seen is the permission rules.

### Local memory on disk (structure only)

- **Claude Code:** `~/.claude/projects/<encoded-cwd>/memory/`. On this Linux
  host those directories held no notes, only one empty `MEMORY.md`.
  `~/.claude/.cloud-memory-backups/<hash>/` held an empty `import-started` and
  `record-1/record.json`, with keys `version`, `sequence`, `move`, `state`,
  `folder`, `project`, `account`, `organization`, `folderRef`, `folderClaim`
  (`kind`, `identity_version`, `digest`, `checkout`), `began`, `importRound`,
  `backup`, `asides` and `files` (`path`, `sha256`). Another shape,
  `memory-import.json` with `original-<uuid>/*.md`, has been reported from
  Windows; it was not observed here.
- **Codex:** `~/.codex/memories_1.sqlite` exists (not opened). There is no
  `memories/` directory.
- **`agy`:** no built-in local memory store was found on disk. It does ship a
  built-in `memory` skill (`antigravity-cli/builtin/skills/memory/SKILL.md`)
  behind `/memory`, which asks the agent to summarize and edit "what is currently
  saved" and names no path. Where that is kept was not determined.

## Not measured

- Quoting of inline JSON `--mcp-config` for Claude Code on Windows (`.cmd`
  shims, `CreateProcess`).
- Import sandboxes on Windows, for all three.
- Anything on macOS.
- Claude Code's `auto` permission mode (the stand-in cannot act as its
  classifier), its interactive prompts for reads outside the workspace, and its
  Bash sandbox actually running.
- How often a real model recalls or calls the memory tools unprompted, without
  `alwaysLoad`.
- What a real `agy` model does when `mcp/banto/<tool>.json` is missing.
- Whether a second server name in `agy` avoids the collision.
- Real accounts' model catalogs and server-side flags; every run was offline.

## Design implications

These are choices taken in the design discussion from the results above, not
further measurements.

- **`agy`:** `_agy_mcp` lists the same 23 tools with the same `instructions` in
  every pane, and the check in `tools/call` is the only authorization boundary.
  A shorter standalone list would delete a Brigade pane's schema files, and
  `agy` forwards unlisted names anyway.
- **Codex and Claude Code:** keep the first line of `initialize.instructions` at
  250 characters or fewer, since it is all a hookless Codex session shows.
- **Claude Code, standalone:** pass `--mcp-config` as a file, and do not add
  `--system-prompt-snapshot off` on resume. The accepted cost: a resumed session
  does not see changed `instructions`.
- **Claude Code:** no `alwaysLoad` at first.
- **Codex:** `default_tools_approval_mode="approve"`, without `required=true`.
