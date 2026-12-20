# Goinkyo's product: `goinkyo_agent` (2026-11-23)

A Goinkyo runs as Claude Code or as Codex, and on Windows, macOS and Linux as agy (the last section). The
key is `[brigade] goinkyo_agent`: `inherit`, `claude`, `codex` or `agy`, read like `worker_agent` (trimmed, case-insensitive;
anything else, `""` included, is refused when the file is read). The built-in is
`inherit`: the Goinkyo runs as its Director's own product, so a Codex Director's
Goinkyo is Codex and a Claude Director's is Claude. `goinkyo_agent = "claude"` keeps
every Goinkyo on Claude, as before the key existed. What was run and measured on a
Codex Goinkyo is in `docs/notes/codex-goinkyo-spike-2026-11-23.md`.

Where the product is decided:

- One pure function, `banto_core::config::resolve_goinkyo_agent(setting,
  director's product)`, resolves `inherit`.
- The Goinkyo's member row is the source of truth. `consult_goinkyo` (the
  Director's `_mcp` process) calls the resolver with the product on the caller's own
  Director row and writes the answer to the Goinkyo's row
  (`Store::add_goinkyo_member_with_agent`). The emporium spawns whatever the row
  says and resolves it itself only for a row that records none, from the setting
  and the Director's product (`GoinkyoSpawnCandidate::{agent, director_agent}`,
  both `serde(default)`, so an older capture replays as before). The refusal and the
  spawn therefore cannot disagree after the config is edited: `_mcp` reads the
  config once, when the Director starts.
- A Director row with no recorded product (one written before banto recorded it),
  under `inherit`, refuses nothing and records no product on the Goinkyo's row; the
  emporium then resolves it from the Director's session, and from Claude when that
  says nothing either. The operator's live database had 2 such Director rows of 12
  on 2026-11-23. A live Director cannot normally be one of them: its pane is opened
  through `execute_open_embedded`, the only place a member's MCP wiring is built,
  and that writes the opened product onto the row after the spawn, ignoring a
  failed write. The branch is kept for that failed write, and for a call that beats
  it.

`consult_goinkyo` refuses, before it reads the request and before it files or
writes anything, when the resolved product is Codex and banto's hook cannot be
launched (banto's own path has a space in it, which a hook command cannot carry;
checked first, as formation does, since a trust record for a hook that never runs
settles nothing) or is not trusted (`hook_trust_state` is not `Primed`; unreadable
counts as not primed), when the `agents` setting leaves the product out, or when
its home did not resolve (only a Codex home can fail to; `_mcp` does not start
without a Claude one). Each error names the failed condition, `goinkyo_agent` and
what the operator can change. The Codex hook error points at the trust pane, which
has no direct entry: it opens when a brigade with a Codex member is formed.
Directory trust is not a condition: Codex writes no trust key outside a git
repository, so a missing one does not mean it will ask. When it does ask, the
Goinkyo waits at Codex's own question until it is answered in its pane. Its first
prompt is on its command line, so no key is typed once it is answered. Measured:
a positional prompt survives Codex's first-run dialogs (folder trust, hook trust)
and its turn runs once they are answered, with banto's SessionStart hook firing
on it as on any other (`docs/notes/codex-wake-spike-2026-11-23.md`).

What a Codex Goinkyo is:

- It is started by the first prompt it is created with, the one a Claude
  Goinkyo gets too (`GOINKYO_FIRST_PROMPT`), not by the Codex Worker's.
- Launch policy. It is launched with no permission mode or denylist: those two
  settings hold Claude flags. It always carries Codex's own `-s read-only -a never`
  (`--sandbox read-only --ask-for-approval never`), on a creation and on a resume
  alike, since banto does not count on a resumed session remembering a launch flag.
  Both flags are listed by `codex --help` and `codex resume --help` at 0.171.0.
  Workers and Directors carry neither.
- The cost of that policy: a Codex Goinkyo cannot build or run tests, and its shell
  has no network. Reads, `git log`/`git status` and banto's three MCP tools worked
  under the flags in four runs on Windows with no prompt. The write block was
  measured in Codex's sandbox alone (`codex sandbox`, three shells refused, a
  workspace-write control succeeded); a Goinkyo that was asked to write declined in
  both runs that asked, so a refused write from a running Goinkyo was not observed.
- Its model and effort are its own keys, `[brigade.codex] goinkyo_model` and
  `goinkyo_effort`, built-in `sol` / `xhigh`, never the Claude Goinkyo's and never
  on a resume. An empty value passes no flag. The model may be a
  slug or a family word and is held for the catalog like a Codex Worker's (see "A
  Codex model as a family word"). Values are not validated.
- Its briefing comes from the `SessionStart` hook like any Codex member's. The hook
  names the consultation request file by reading the data directory from a third
  `BANTO_PARENT_*` variable (`BANTO_PARENT_DATA_DIR`), which keeps the hook's command
  string, and so Codex's trust hash for it, unchanged.
- Its `banto` MCP server launches with `default_tools_approval_mode="approve"` like
  every Codex member's: under `approval_policy = "never"` a tool that needs
  approval is denied, not asked about.
- A consultation costs about 160k input tokens, mostly cached, and under 1k output
  (measured).
- Known and unhandled: a window of up to ~40 ms in which a banto restart or a pane
  death loses the first prompt (the paragraph on re-staging a Goinkyo below says
  why, and the note has the timeline).


## agy (2026-12-19)

`goinkyo_agent = "agy"` is a fourth word, accepted on every OS like `worker_agent = "agy"`;
the file is read by builds that contain the word, and an older build refuses it at startup.
Whether a machine runs an agy Goinkyo is the fact `AgySupport.goinkyo`, true on Windows,
macOS and Linux. `resolve_goinkyo_agent` takes it as a third argument: `inherit` follows the
Director's product only where `AgentKind::can_run_here(Goinkyo, ...)` holds, so an agy
Director's Goinkyo is agy on Windows, macOS and Linux and Claude elsewhere, and `"agy"` set
explicitly on a machine that does not run it is refused at the launch with `agy can be a
Brigade's Goinkyo on Windows, macOS and Linux only for now`. Model is `[brigade.agy] goinkyo_model`
(built-in `gemini-4-neon-high`, creation only, `""` passes no flag). The launch, the
write deny (`permissions.deny = ["write_file(*)"]`, a deterrent and the weakest of the three
products), the no-open-turn sentence (`type a line in its pane, or dismiss and consult
again`) and what was run and not run are in "The `agents` setting", "agy as a Goinkyo and a
Planner (Windows, macOS, Linux)". Not run: a Claude Code or a Codex Director with an agy Goinkyo.
