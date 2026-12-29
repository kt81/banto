# banto — Requirements & Design

## What banto is

banto (番頭, bantō: the head clerk of a traditional Japanese shop) is a full-screen
terminal program that lists every Claude Code and Codex session on the machine and
runs the ones you open in panes it hosts itself. There is one UI:

- **The list** (the chōba, "the ledger") on the left: every session, read from the
  files Claude Code keeps under `~/.claude`, the index Codex keeps under `~/.codex` and,
  on Windows, macOS and Linux and as a beta, the conversation index agy (the Antigravity CLI) keeps
  under `~/.gemini`. banto never writes to any of them, except that an operator can
  run `banto agy install` and `banto agy uninstall` (`AGENTS.md`, invariant 1; how each
  is opened without writing, and what those two write: `docs/DISCIPLINE.md`, Appendix A).
  Search, pin, group, archive, start a new session.
  `banto list --json`, `banto archive` and `banto unarchive` read and change the same
  list from a script.
- **The panes** (the emporium) on the right: a session you pick is resumed in a pane
  banto owns, and stays alive in the background when you switch away. A session already
  running anywhere else is refused, never started twice, because resuming a running
  session forks its history (agy has one named limit: invariant 4 in `AGENTS.md`).
- **Brigades**: a session made a Director gets Worker sessions beside it. banto wires
  every member to its own MCP server (`banto _mcp`), relays their messages, and wakes
  an idle member that has mail. The Director can also consult the Goinkyo (an advisor
  session), open a Planner (a session that works a Plan out with the operator), record
  Progress and ask the operator for a decision; the Plan, the Progress and the question
  are read on the reading screen (the "ezu", 絵図, "the plan drawing"; `F5`).

banto writes only to its own config file and data directory (an SQLite database for
groups, pins, brigades, messages and plans, and the files of the shared memory when it
is turned on), and, when an operator runs `banto agy install` or `uninstall`, to what
those set up inside `~/.gemini`. Windows is the first platform; the same
code builds and is tested on Linux and macOS. The invariants every change keeps are in
`AGENTS.md`; the architecture discipline (Event → State + Cmd, I/O at the edges) is in
`docs/DISCIPLINE.md`.

This file is the entry: read it whole, then the files below that answer the question
in front of you.

## Writing here

These rules hold for this file and every file under `docs/requirements/`. Text written
before them is not chased down; it is rewritten when the entry it sits in is.

What this document holds
- What banto does, as someone using it or talking to it can observe: keys, words on
  screen, config keys and defaults, tool contracts, what is stored and for how long.
- Why, in a sentence or two beside the behaviour, stated about the product: not who
  asked for it or what they said.
- What was measured about the outside world, as the conclusion with its date and
  version; the run itself goes in `docs/notes/`.
- What is known not to be covered: not measured, inferred, unsupported.

What it does not hold
- How the code does it (functions, locks, columns, constants): that is a comment at
  the code. Name the module and stop.
- How it came to be (since, until then, later the same day): git holds that. A
  decision that reverses another is a new dated entry; the old one gets one status line.
- The same behaviour twice. A decision entry says what was decided, why, and what was
  rejected, and points at the one place the behaviour is written.

## Sections

### How banto behaves

- [The emporium: hosted panes](requirements/the-emporium-hosted-panes.md): What the session list and hosted panes show and do: layout, keys, tile titles, idle and busy words, the quit question, bells and notifications.
- [Brigade (Director/Worker cells)](requirements/brigade-director-worker-cells.md): How a Director, its Workers and a Goinkyo are formed, named, configured, briefed, resumed and ended, and what each `[brigade]` key does.
- [MCP mediation server](requirements/mcp-mediation-server.md): How banto launches its stdio MCP server for each member, what it stores, and the contract of every tool a member can call.
- [Shared memory](requirements/shared-memory.md): The opt-in notes that sessions in one project share: how a project is found, what a memory file is, the five memory tools and who may use them, how each harness is given them, and the `banto memory` commands (`list`, `search`, `import`, the page that tells a session how to move older memory in, and `sync`, which keeps a project's memories the same across machines through a Git repository).
- [Auto-relay](requirements/auto-relay.md): When banto wakes an idle Director or Worker to read unread mail, how Claude and Codex are woken, and how a Worker's turn is interrupted.
- [Activity indicator](requirements/activity-indicator.md): How a session's busy, waiting or idle mark is chosen from the live file, the pane's own report and the transcript, in priority order.
- [Goinkyo's product: `goinkyo_agent` (2026-11-23)](requirements/goinkyos-product-goinkyo-agent-2026-11-23.md): Which agent product a Goinkyo runs as, how the `goinkyo_agent` key resolves, what differs for a Codex Goinkyo, and (2026-12-19) the agy word.
- [The `agents` setting](requirements/the-agents-setting.md): Which agent products banto discovers sessions for, how the `agents` config string is read and refused, what agy is and is not in banto, and what `banto agy install` sets up and warns about.
- [The session list from a script](requirements/the-session-list-from-a-script.md): What `banto list --json`, `banto archive` and `banto unarchive` print and refuse, how they open the database, and where they stop.
- [`banto setup`](requirements/setup.md): The command that writes `config.toml` from a few questions: what it looks for, each question and when it appears, what is written and how an existing file is kept, exit codes, the keys it does not ask about, and why it is shaped this way (2026-12-24).

### Decisions

- [Architecture decision (2026-11-13): one UI — the chōba is retired as a mode](requirements/architecture-decision-2026-11-13-one-ui-the-choba-is-retired-as-a-mode.md): Why banto has one UI, the session list beside hosted panes, and what left with the retired chōba mode: in-place resume, tmux, psmux and Windows Terminal opening, `_wrap`.
- [Decision (2026-11-13): quitting asks about what could be lost; a quiet brigade rings](requirements/decision-2026-11-13-quitting-asks-about-what-could-be-lost-a-quiet-brigade-rings.md): When quitting asks and what its prompt counts, and why a quiet brigade rings: the same-day decisions about when banto speaks up, and the steps after them.
- [Decision (2026-11-14): a model and an effort are given only when a session is created](requirements/decision-2026-11-14-a-model-and-an-effort-are-given-only-when-a-session-is-created.md): Why a model and an effort flag go only to a newly created session, never to a resume, and which built-in defaults that left.
- [Decision (2026-11-14): an off-stage brigade speaks through its Director's row](requirements/decision-2026-11-14-an-off-stage-brigade-speaks-through-its-directors-row.md): How a brigade that is not on stage reaches the operator: its Director's row in the list, and a quiet bell while another brigade is open.
- [Decision (2026-11-14): the default Worker briefing says where each claim rests, not that the working tree is forbidden](requirements/decision-2026-11-14-the-default-worker-briefing-says-where-each-claim-rests.md): Why the default Worker briefing asks which source each claim rests on, instead of forbidding the working tree.
- [Decision (2026-11-14): work given to a session is a key or a paste, not every event forwarded to it](requirements/decision-2026-11-14-work-given-to-a-session-is-a-key-or-a-paste.md): What counts as work given to a session, a key or a paste and never a mouse event, for the quit question and the quiet watch.
- [Decision (2026-11-14): start-up is not work](requirements/decision-2026-11-14-start-up-is-not-work.md): Why a ten-second start-up grace keeps a new process's not-idle reading from arming the quiet watch, what ends the grace early, and why an agy pane's start-up `auth` report is not a wait inside it.
- [Decision (2026-11-15): a tile's word is busy, waiting or idle, never alive](requirements/decision-2026-11-15-a-tiles-word-is-busy-waiting-or-idle-never-alive.md): Why a tile reads busy, waiting or idle and never alive, whichever agent runs in it.
- [Decision (2026-11-15): a Director can tell the operator it is waiting, without stopping](requirements/decision-2026-11-15-a-director-can-tell-the-operator-it-is-waiting-without-stopping.md): How a Director uses `request_decision` to say it waits on the operator without stopping, and how the request is shown and cleared.
- [Decision (2026-11-15): a background command is named, not hidden](requirements/decision-2026-11-15-a-background-command-is-named-not-hidden.md): Why a Claude session with only a background command running reads idle with a `bg` mark, not busy.
- [Decision (2026-11-23): the Goinkyo's built-in is `opus` / `xhigh`, not `fable` / `max`](requirements/decision-2026-11-23-the-goinkyos-built-in-is-opus-xhigh-not-fable-max.md): Why a Goinkyo's built-in model and effort (`goinkyo_model`, `goinkyo_effort`) are `opus` and `xhigh`, not `fable` and `max`.
- [Decision (2026-11-23): per-product settings live in product tables](requirements/decision-2026-11-23-per-product-settings-live-in-product-tables.md): Why settings read by one product moved into `[brigade.claude]` and `[brigade.codex]` tables, which keys moved, and where the tables sit in config.toml.
- [Decision (2026-11-26): Progress, the decision's question, and the reading screen](requirements/decision-2026-11-26-progress-the-decisions-question-and-the-reading-screen.md): Why a Director's state of the work is kept as Progress, why a decision's question is read on the reading screen (F5), why the stage is on the Director's tile, and why the default Director prompt sends there what it would otherwise say in its pane.
- [Decision (2026-11-26): the Planner](requirements/decision-2026-11-26-the-planner.md): Why a request whose scope is unsettled gets a Planner and a Plan, and why the Plan is approved by the operator, released, exported and read on the reading screen the way it is.
- [Decision (2026-11-27): a session outside any brigade that goes quiet rings and marks too](requirements/decision-2026-11-27-a-session-outside-any-brigade-that-goes-quiet-rings-and-marks.md): Why a hosted session in no brigade rings and marks when it goes quiet, and how that follows the bell-always setting.
- [Decision (2026-11-30): a task outside the Plan](requirements/decision-2026-11-30-a-task-outside-the-plan.md): How a Progress task marked `outside_plan` runs in parallel with a Plan and no longer blocks closing it.
- [Decision (2026-12-02): agent homes follow the agent environment](requirements/decision-2026-12-02-agent-homes-follow-the-agent-environment.md): Why banto no longer has separate agent-home settings.
- [Decision (2026-12-02): the session list is reached by commands](requirements/decision-2026-12-02-the-session-list-is-reached-by-commands.md): Why an agent or script reads and archives sessions through `banto` commands, not an MCP server or a skill, with no filters and the UI list's own refusals; what was left out.
- [Decision (2026-12-02): a decision is written last in the turn](requirements/decision-2026-12-02-a-decision-is-written-last-in-the-turn.md): Why a Director calls `request_decision` first and writes the decision as the last text of its turn, and why `update_progress` says nothing of the turn.

- [Decision (2026-12-05): a Director is shown what its team runs with](requirements/decision-2026-12-05-a-director-is-shown-what-its-team-runs-with.md): Why `brigade_status` shows a Director each member's model and effort from the agent's own record, dated, and what was rejected.
- [Decision (2026-12-05): explicit locations reach hosted panes](requirements/decision-2026-12-05-explicit-locations-reach-hosted-panes.md): Why the UI passes explicit data and config locations to panes, and the alternatives rejected.
- [Decision (2026-12-06): a Director adds and dismisses Workers](requirements/decision-2026-12-06-a-director-adds-and-dismisses-workers.md): Why a Director can add and dismiss Workers with `add_workers` and `remove_workers`, what limits and profiles bound it, that a dismissed Worker's session is archived, and what was rejected.
- [Decision (2026-12-06): a crowded stack becomes a bench](requirements/decision-2026-12-06-a-crowded-stack-becomes-a-bench.md): Why collapsed members share a scrollable bench, how focus and space are divided, and what was rejected.
- [Decision (2026-12-06): Codex Goinkyo and Planner defaults](requirements/decision-2026-12-06-codex-goinkyo-and-planner-defaults.md): Why their built-ins are `sol` / `xhigh`, and what happens when a built-in family is absent from the catalog.
- [Decision (2026-12-16): after approval, what the operator decides and what the Director carries out](requirements/decision-2026-12-16-after-approval-what-the-operator-decides-and-what-the-director-carries-out.md): Why the line after a Plan's first approval is drawn at the operator's things (scope, completion conditions, their choices), when words replace the key, and why the default Planner prompt no longer sets a length.
- [Decision (2026-12-16): the Goinkyo reviews a Plan at its first draft](requirements/decision-2026-12-16-the-goinkyo-reviews-a-plan-at-its-first-draft.md): Why the review is sent while the operator reads and not after they approve, who asks the operator about a finding, and what is not built.
- [Decision (2026-12-17): a Plan is approved by the key, in crit, or on the operator's words](requirements/decision-2026-12-17-a-plan-is-approved-by-the-key-in-crit-or-on-the-operators-words.md): Why a Plan version can be approved three ways, why the Director's report of the operator's words is recorded and not checked, and where the route is shown.
- [Decision (2026-12-29): the search ends when the list loses the keys](requirements/decision-2026-12-29-the-search-ends-when-the-list-loses-the-keys.md): Why the search has one state and no filter outlives its box, what was set aside, and why the matching is left as it was.

### What was measured outside banto

- [Data sources (measured 2026-07-19, Claude Code 2.1.215)](requirements/data-sources-measured-2026-07-19-claude-code-2-1-215.md): Where Claude Code keeps sessions, titles and live state on disk, what each file means, and how banto reads and identifies them.
- [Codex data sources (observed 2026-07-26, this machine's installed Codex CLI)](requirements/codex-data-sources-observed-2026-07-26.md): Where Codex keeps threads, rollouts and live state, how banto discovers and watches them, and what the pane's own report (OSC 7501) says.
- [agy data sources (observed 2026-12-08 and 2026-12-09, agy 1.5.26 and 1.5.27, Windows 11)](requirements/agy-data-sources-observed-2026-12-08.md): Where the Antigravity CLI keeps its conversation index and presence locks, how each can be read without changing agy, how a conversation is resumed or started, when an MCP server is declared, how a hook that waits and the input typed meanwhile behave, and what was not measured.
- [agy data sources on macOS (observed 2026-12-10, agy 1.5.28, Darwin 27.2.0, Apple silicon)](requirements/agy-data-sources-observed-macos-2026-12-10.md): The macOS side of the same questions: where agy keeps its files, how its index sidecars come and go (they do not follow "agy is running"), which read of the index wrote under `~/.gemini`, what the presence lock is and how `F_GETLK` reads it, how a file watch sees agy start, exit and be killed, what banto does with it on macOS, how an MCP server, a hook and a Stop hook that waits behave on macOS (and under which plan each was run), what an agy Worker's hooks and launch do there (a third stage, agy 1.5.32: the `PostInvocation` hold, an Esc, the trust screen, the transcript rows `decide` reads), what an agy Goinkyo and an agy Planner do there, against a stand-in for the model and signed in with a real model (a fourth stage, agy 1.6.1), and what was not measured.
- [agy data sources on Linux (observed 2026-12-20, agy 1.6.1, GitHub `ubuntu-latest` runners and WSL2 Ubuntu)](requirements/agy-data-sources-observed-linux-2026-12-20.md): The Linux side of the same questions, never with a signed-in model: where agy keeps its files and what it writes beside its own executable, what the presence lock is (`flock(2)`, which `F_GETLK` cannot see) and how `/proc/locks` and the holders' open files read it on ext4, tmpfs, overlayfs and btrfs (where the device in `/proc/locks` and in `stat` differ), an agy in another pid namespace, what two agy on one conversation hold, how the index sidecars follow the process and what `mode=ro` and `immutable=1` do to them, `workspace_uris` for odd folder names, what inotify reports, and what was not measured.

### How it is built

- [Module layout](requirements/module-layout.md): Which crate holds what, along the boundary between the pure core and the I/O edges.
- [Stack](requirements/stack.md): The Rust edition and the crates banto builds on.

### History

- [MVP requirements](requirements/mvp-requirements.md): The first list of what banto had to do, and the scope later layered on it.
- [Architecture decision (2026-07-19)](requirements/architecture-decision-2026-07-19.md): The original choice of a launcher with no multiplexer of its own; superseded by the 2026-07-22 entry.
- [Architecture decision (2026-07-20): in-place as the default action](requirements/architecture-decision-2026-07-20-in-place-as-the-default-action.md): Why in-place resume was the default action; superseded by the one-UI decision.
- [Architecture decision (2026-07-22): the emporium — banto becomes a multiplexer](requirements/architecture-decision-2026-07-22-the-emporium-banto-becomes-a-multiplexer.md): Why banto became a multiplexer after all, and the spike that showed it viable; its wording on modes is superseded.
- [Architecture decision (2026-07-26): the chōba is feature-frozen](requirements/architecture-decision-2026-07-26-the-choba-is-feature-frozen.md): Why the chōba was frozen, and the incident of a policy sentence misread; moot since the one-UI decision.
- [Phases](requirements/phases.md): The build order, and what each phase shipped.
- [Risks](requirements/risks.md): The one risk still tracked, JSONL format changes, and how it is contained (lenient parsing, fixtures, the daily end-to-end run).
