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
never started twice, since resuming a running session forks its history (agy has one
limit, below).

agy (the Antigravity CLI) is listed too, as a **beta**: on Windows, macOS and Linux, read from
the conversation index agy keeps under `~/.gemini`. Its conversations are listed and
resumed like the other two, and a new one can be started from the new-session dialog
(which offers only the products `agents` enables). In a Brigade it can be the Director,
a Worker, the Goinkyo or the Planner (Windows, macOS and Linux), once you have set it up
([agy as a Director](#agy-as-a-director-beta), [agy as a Worker](#agy-as-a-worker-beta),
[agy as a Goinkyo or a Planner](#agy-as-a-goinkyo-or-a-planner-beta));
what was measured, and what was not,
is in [agy data sources](docs/requirements/agy-data-sources-observed-2026-12-08.md)
(Windows), [on macOS](docs/requirements/agy-data-sources-observed-macos-2026-12-10.md)
and [on Linux](docs/requirements/agy-data-sources-observed-linux-2026-12-20.md).
banto sees an agy conversation as open by the lock agy holds on it, and a second agy on
the same conversation takes none. So if the first closes first, the second is still open
and a resume is not refused (measured on macOS with agy 1.5.30 once, and on Linux with
agy 1.6.1 six times; not measured on Windows). On Linux there are two more limits, and a
resume is not refused in either: banto reads the lock through `/proc`, so an agy that its
`/proc` does not show (one in another pid namespace, such as a sibling container sharing
the home, or a system with no `/proc`) reads as not open; and an agy whose open files banto
cannot read, on a filesystem where `/proc/locks` and `stat` disagree on the device (btrfs;
an agy run by another user, such as root in a container), cannot be told. Measured on
ext4, tmpfs, overlayfs, btrfs and WSL2's ext4; nothing else was.
When agy switches conversation inside a pane (`/new`, `/resume <id>`, `/clear`, `/fork`),
banto does not follow it: the pane keeps the id it was bound to, and banto cannot read which
conversation it moved to. A pane that may hold an open conversation comes forward on its
own, marked ` · unidentified`, when you try to open that conversation, and the status line
says how to close it.

### Director/Worker brigades

Press `B` on a session to make it the **Director**; banto spawns fresh **Worker**
sessions beside it. Their count, model and product are configurable, and Workers can
run Claude Code, Codex or agy independently of the Director. A Worker's model and reasoning
effort are given only when its session is created. A restart keeps the model the
session last ran on. Codex keeps the effort too, but Claude Code takes it from your
own Claude settings, so only a level you saved there carries over (`max`, or a level
set for one session only, lasts until the restart).

banto relays messages between members over MCP, wiring each one to `banto _mcp` at
launch. Members get `send_to_peer`, `check_messages` and `brigade_status`. The
Director also gets:

- `consult_goinkyo` / `dismiss_goinkyo`
- `open_planner` / `close_planner`: the Director hands you to a Planner when the work
  spans several errands and is not yet settled (see below)
- `request_decision`: the Director needs a decision only you can make. banto tags it
  `▸ decision` until you press Enter in its pane, and does not stop it. The question
  is read on the reading screen (**ezu**, 絵図, "the plan drawing"; `F5`)
- `update_progress`: the Director records the state of the work (a stage line, tasks
  with their states, a task marked `outside_plan` when it is not the open Plan's
  work), replacing the previous record. The stage shows on the Director's tile and the
  rest on the reading screen (`F5`)
- `interrupt_worker`: delivers the Director's reason to a Worker as a message and
  has banto refuse a Claude Worker's next tool calls (up to 3) until it reads it, only
  with relay `auto`. It cannot stop a turn or cut a call that is running; with relay
  `manual`, and for a Codex Worker, it goes as ordinary mail and nothing is refused
- `name_member`: gives a Worker a display name for its standing role (the token
  stays the address)

The Goinkyo is the advisor session a Director consults with `consult_goinkyo`. It runs
as its Director's own product, so a Codex Director's Goinkyo is Codex by default
(`goinkyo_agent`); `goinkyo_agent = "claude"` keeps it on Claude. An agy Director's
Goinkyo is agy ([below](#agy-as-a-goinkyo-or-a-planner-beta)). A Codex Goinkyo runs
read-only with no approval prompts, so it cannot build or run tests. The first
consultation in a directory Codex has not trusted waits at Codex's own trust question
until you answer it in the Goinkyo's pane.

The Planner is a session the Director opens with `open_planner` when you ask for
work that spans several errands and whose scope or completion conditions are not settled
in your words. It works the Plan out with you in its own pane and writes each draft
with `write_plan`. A Claude Planner reads the code with `Read`, `Grep` and `Glob` only.
It runs as its Director's own product (`planner_agent`), fixed when the Planner is
opened; `planner_agent = "claude"` keeps it on Claude, and an agy
Director's Planner is agy ([below](#agy-as-a-goinkyo-or-a-planner-beta)). A Codex Planner runs read-only
with no approval prompts, like a Codex Goinkyo, and keeps Codex's shell, web search
and apps, so it can still read through read-type app tools, other Codex threads and
fetched web pages. Nothing is
settled until you approve a draft, by one of three routes: you read it on the reading
screen (`F5`) and press `A` (Shift) to approve the version on screen; you finish a crit
review with approval (below); or you tell the Director in words, in its pane or over
Remote Control, and it passes them on with `approve_plan`. banto records the words
of that third route and shows them on `F5` without checking them. If the Planner has
written a newer version than the one being approved, banto refuses on every route and
says to read it first. With
`plan_reviewer = "crit"`, `o` opens that version in crit
instead: finishing the review there with approval approves it, and finishing without
approval hands your comments to the Planner. Any process on the same machine can
finish a crit review and so approve, an agent in one of banto's panes included. That is
known and accepted, and it makes a crit approval weaker than pressing `A`. Approval sends the
Director a message from banto, which also says whether the Plan goes to the Goinkyo for
review, by `goinkyo_consult`; the Director splits the approved Plan into errands.
Starting no Worker on a draft is an instruction in the `read_plan` tool's description,
not a check banto makes. The Director ends the Plan with `close_planner`, and banto
archives the Planner's session and keeps a Markdown export of the Plan.

Each member also gets a role briefing naming its brigade, token and peers (appended
to the system prompt for Claude Code, delivered by banto's own `SessionStart` hook
for Codex). A relayed message is labeled as coming from another AI, never as
operator input. banto's auto-relay wakes idle members with unread messages by using a
Claude Code wake hook, or by queuing a short fixed nudge to a Codex thread with
`codex queue`, so a Director→Worker→Director round trip needs no human in between.
With `relay = "auto"` that wake starts a turn over the member's whole context, so a
message can cost an idle member a turn even when it asks for nothing. This repository
was largely built through that loop.

When every live member has been idle for 5 seconds after real work, the brigade
has gone quiet: your input is wanted. banto marks the Director (a waiting dot on
its list row, a magenta pane border) and rings the terminal bell, except while you
are looking at the Director's pane. `F4` rings even then (bell only, no mark).

A session that belongs to no brigade and sits open in a pane is told the same way:
once it has been idle for 5 seconds after real work, its list row gets the waiting
dot and the bell rings, except while you are in its pane. A session opened only to
read never rings. A Claude session whose turn has ended but whose background command
still runs counts as quiet; Codex cannot make that distinction, so a Codex pane with a
background terminal counts as working.

Before the first Codex brigade forms, banto opens a one-time approval pane: Codex
reviews banto's hook for trust once, at its own startup, and later brigades find it
trusted.

### agy as a Director (beta)

An agy session can be a Brigade's **Director**, a
**Worker** ([below](#agy-as-a-worker-beta)), its **Goinkyo** or its **Planner**
([below](#agy-as-a-goinkyo-or-a-planner-beta)). agy reads MCP servers and hooks from its own home, so banto's side is put there
once, by you:

```sh
banto agy install        # close agy first
banto agy check          # says what is in place; writes nothing, exits 1 if anything is missing
banto agy uninstall
```

`install` runs `agy mcp add banto ...` and writes a small plugin into
`~/.gemini/config/plugins/banto/`. On Windows they go through `cmd`; on macOS and Linux through
`/bin/sh`, which runs the plugin's `scripts/hook.sh`. Neither names banto's executable:
both do nothing unless the environment of an agy that banto started carries the
variables they call.
Until it has run, making an agy session a Director is refused with a sentence that names
`banto agy install`. These two commands are the only writes banto makes under `~/.gemini`.
They stop without changing anything when a `banto` entry or plugin folder is there and
is not banto's.

What to know before you run it:

- `~/.gemini/config/mcp_config.json` is global, and the Antigravity IDE reads it too, so
  banto's entry is listed there as well. It does nothing without banto's variables. In
  an agy you start by hand, `/mcp` shows it with a cross; what the IDE shows was not
  looked at.
- `agy mcp add` rewrites the whole file, so the key order and whitespace of an existing
  `mcp_config.json` can change.
- After `uninstall` the file holds `{"mcpServers": {}}`; it is neither empty nor deleted.
- Close any running agy before `install` or `uninstall`. Whether a running agy reads the
  registration again was not measured.
- Every agy on the machine, banto's or not, runs the plugin's hook script before each
  model call and before each turn ends. Without banto's variable it prints `{}` and
  ends. What that costs a turn was not measured.
- An agy started from inside an agy Director's own shell is expected to inherit banto's
  variables (an inference from how the environment reaches agy's children; not tried).
  Its hook would answer nothing, because it answers only for the conversation the pane
  opened, but its MCP server would serve banto's tools as the Director. Do not start
  agy from a Director's shell.
- While banto's MCP server has to be installed in agy's global configuration, agy
  support stays at beta and goes no further.

While a Director waits for its team (relay `auto`), banto holds agy's `Stop` hook open so
that mail can wake it, for a limited time:

- The agy pane keeps showing "Generating…" and its tile says `idle`.
- When a message arrives, the wait ends and agy starts a turn that reads it. That happens
  up to 10 times for each line you type, and one wait lasts at most 24 hours. When the 10
  are used up, or the wait ended in another way (its time limit, Esc, Ctrl+C, relay not
  `auto`), the Director does not wake itself again, and unread mail shows as `waiting` on
  its tile.
- The wait goes on when the rest of the team has gone quiet. banto rings as it does for
  any quiet Brigade, and a message that comes later (a Plan you approve, a late reply)
  still wakes the Director.
- **Esc or Ctrl+C in a waiting Director cancels the wait.** The Director wakes again only
  after you type a line, and its tile says `no turn` until then, as it does after the
  Director opens or resumes until your first line. agy's Ctrl+C does not clear your draft,
  at the ordinary prompt or in a wait. It exits agy on the second press at the ordinary
  prompt and on the third in a wait, and a Director that exits closes its Brigade
  (measured with agy 1.6.1 in banto's pane, on Windows and macOS).
- A line you type meanwhile is queued by agy (`▸ <line> (alt+m to send immediately)`).
  Pressing Enter ends the wait, and the line becomes the next turn (measured in a turn's
  first wait and in a wait after three wakes, with agy 1.6.1 on Windows and macOS). alt+m
  does not send it and does not end the wait: use Enter.
- A line that starts with `/` runs at once. banto ends the wait on any plain Enter, so
  this ends it too (read from the code; not run).

### agy as a Worker (beta)

An agy session can also be a Brigade's **Worker**. `worker_agent = "agy"`, a
profile's `agent = "agy"`, the picker and the Director's `add_workers` take it, and the
default `worker_agent = "inherit"` under an agy Director now gives agy Workers. The word is
accepted on every OS so that a config file can move between machines, but a Worker is only
started on Windows, macOS and Linux. Model, effort and mode are set in `[brigade.agy]` (see
[Configuration](#configuration)); all three are passed on a new conversation only, as
written, and an empty value passes nothing.

What to do or know:

- **After updating banto, close agy and run `banto agy install` again.** The plugin is now
  version 1.1.0, which adds a `PostInvocation` hook. Version 1.0.0 reads as out of date, so
  until you reinstall, an agy *Director* is refused too, even if you
  use no agy Worker.
- **banto reads `~/.gemini/antigravity-cli/settings.json` (never writes it) before it creates
  an agy Worker.** If the Worker's folder is not in `trustedWorkspaces`, the Worker is not
  created and banto says so; trust the folder in agy first. On macOS the folder itself has
  to be listed, spelled as agy spells it, capitals included: agy 1.5.32 asked about a folder
  under a listed one. On Windows the folder itself has to be listed too: agy 1.6.0 asked
  about a folder under a listed one, in two cases. banto ignores capitals and the `\\?\`
  prefix there; whether agy ignores capitals on Windows was not measured. On Linux banto
  compares the folder exactly, as on macOS: agy 1.6.1 asked about a folder under a listed
  one there too (11 starts in each of two places). A file banto
  cannot read as expected does not stop the Worker.
- **An agy Worker can have no open turn.** A resumed one has none after a banto restart, and
  an Esc leaves the same state, whether it comes while the Worker waits, while a tool runs or
  while a background task runs; so does an empty Enter in a waiting pane (measured on macOS,
  agy 1.5.32). banto does not see the Esc: on macOS it kills the hook, and banto ends the
  hold once the pane stops reporting `working`. Nothing can start such a Worker from outside,
  so mail to it waits, and **the next mail does not wake it**. Its tile says
  `no turn`, and the Director's `brigade_status` and `send_to_peer` say so too. Type one line
  into its pane (an empty Enter does not bring it back), or have the Director replace it.
  After a restart this is needed once per resumed Worker. What an Esc stops during a
  background task is the turn, not the task: the task goes on, and its report reaches the
  Worker only with the next line you type.
- While it has nothing running, a Worker waits in agy's `PostInvocation` hook, and mail wakes
  it; `Stop` is the back-stop (agy cuts `Stop` continuations at 10 per turn, measured on
  agy 1.5.27). `interrupt_worker` has nothing to cut in agy: its text is ordinary mail, and
  says when the Worker has no open turn.

What was measured, on two machines, and what was not (Linux has its own bullet below; Windows 11, agy 1.5.30, Google AI Pro:
[details](docs/requirements/agy-data-sources-observed-2026-12-08.md), "Further observations
(2026-12-13)"; an Apple silicon Mac, agy 1.5.32, plugin 1.1.0:
[details](docs/requirements/agy-data-sources-observed-macos-2026-12-10.md), "An agy Worker's
hooks on macOS"):

- Measured on Windows: a `PostInvocation` hook that returned `force_continue` 200 times in a
  row; one hold of 31 minutes with a 24-hour `timeout`, without a disconnect.
- Measured on macOS, with a stand-in for banto's hook: `PostInvocation` is called with the
  same keys, 18 `force_continue` in a row, a hold of 600 s with a 24-hour `timeout` without a
  disconnect. An Esc during a hold kills the hook with `SIGKILL`; banto then ends the hold
  when the pane stops reporting `working`. The trust check is case-sensitive and a listed
  parent does not cover a child (above).
- Measured on macOS, with banto's own hook, an agy Director and an agy Worker: the Worker
  took 26 messages, waited in `PostInvocation` (one turn held 21 `SYSTEM_MESSAGE` rows, some of them
  background-task reports, where `Stop` allows 10 continuations; the `PostInvocation` mark rose
  and the `Stop` mark stayed empty), and read mail that arrived during a background command after the command
  ended. After an Esc (during a hold, a tool or a background task) it has no open turn and
  the next mail does not wake it: the tile, `brigade_status` and `send_to_peer` say so, and a
  line typed into its pane starts it again.
- Run on Linux (GitHub `ubuntu-latest` runners and one WSL2 Ubuntu machine, agy 1.6.1, a
  disposable home, the unsigned API-key mode against a stand-in for the model, nothing
  signed in): an agy Director's message reached an agy Worker held in `PostInvocation`, the
  Worker's answer woke the Director out of its own hold, and the Worker was briefed and held
  after its first turn (each on 2 runner runs, all passed; [details](docs/requirements/agy-data-sources-observed-linux-2026-12-20.md)).
  Measured apart on Linux, in the same setup: an Esc and a `timeout` kill the hook's whole
  process group, as on macOS, so no handler runs; closing the pane leaves nothing of it; after
  a `kill -9` of agy the hook lives on as an orphan until its own wait ends, and a child that
  left the hook's group with `setsid` survives an Esc as well. A background child of a hook
  that ended by itself is left running too.
- Run by hand on Linux, on WSL2, with a signed-in agy 1.6.1 and a real model, in a release build
  whose product code is this release's: `banto agy install` and `check`; the list (a conversation
  shows as open once a line was sent, and stops when its pane is closed); a resume, and a `/rename`
  typed before the first line; a new Worker whose pane shows its default model, Helium High; a
  Worker's report waking the Director; a Director that could still be entered after a Worker
  started on a model slug agy does not know; and a line typed into a waiting pane, and an Esc.
  All of these passed.
- Not measured: a hold of the full 24 hours, or on macOS longer than 600 s; thousands of
  continuations in one run; whether the briefing survives agy's compaction; a sub-agent that
  finishes during a hold; whether agy on Windows ignores the case of a listed folder.
- **Not confirmed on a real machine:** a Codex Director with an agy Worker. A Claude Code
  Director with an agy Worker was used on Windows and macOS, and no written measurement
  record exists.

### agy as a Goinkyo or a Planner (beta)

`goinkyo_agent = "agy"` and `planner_agent = "agy"` put the Goinkyo
and the Planner on agy. This was run live under an agy Director, on Windows 11 with agy 1.6.0
and on macOS with agy 1.6.1, and on Linux with agy 1.6.1, against a stand-in for the model and
once by hand on WSL2 with a signed-in agy (below).

- **`inherit` follows the Director only where the role can run.** On Windows, macOS and Linux,
  the default `inherit` under an agy Director makes its Goinkyo and its Planner agy. On any
  other OS `inherit` stays Claude. `"agy"` written out on a machine that does not run it is
  refused when the Goinkyo or the Planner is started.
- **Share such a config only between builds that have this change.** An older build (0.8.x
  and similar) refuses the file at startup because it does not know the word.
- **Model.** `[brigade.agy]` `worker_model` defaults to `gemini-helium-high`; an operator's
  value takes precedence. `goinkyo_model` and `planner_model` default to
  `gemini-4-neon-high` and have no effort key. All three are passed only to a new
  conversation; `""` passes no model flag. banto does not check these values. The built-in
  is a request, not a guarantee: a
  slug agy does not know shows nothing on the screen, agy logs a warning and starts on its own
  default model (measured twice on Windows when creating a conversation). A resumed
  conversation carries no `--model`, so it runs on agy's default after a banto restart.
- **Read-only is a deterrent, and the weakest of the three products.** banto passes
  `permissions.deny = ["write_file(*)"]` when it creates the conversation and on every
  resume. That refuses `write_file`, `edit_file` and agy's own writes of an artifact or a
  scratchpad. The shell stays allowed, so that the role can search the code, and **a redirect in a
  shell command can still write**; a write tool that agy adds or renames later passes through.
  A subagent of type `self` was refused its `write_file` and `edit_file` in one run; a
  subagent's shell writes and other subagent types were not measured.
- **A waiting pane shows "Generating…".** After a banto restart, or an Esc, the
  conversation has no open turn and nothing from outside starts one: type one line in its
  pane. The Goinkyo's sentence says `type a line in its pane, or dismiss and consult again`;
  the Planner's says `type a line in its pane` only, and never offers to replace it. The tile,
  `brigade_status` and the note the Director's `send_to_peer` returns all say so, and a live
  member never reads `not running`. If you send crit's comments while the Planner has no open
  turn, the status line says they wait for input in the Planner's pane.

What was run, on Windows 11 with agy 1.6.0 ([details](docs/requirements/agy-data-sources-observed-2026-12-08.md),
"An agy Goinkyo and an agy Planner"), on macOS with agy 1.6.1 ([details](docs/requirements/agy-data-sources-observed-macos-2026-12-10.md),
"An agy Goinkyo and an agy Planner") and on Linux with agy 1.6.1 (a stand-in for the model, and
once by hand on WSL2 with a signed-in agy), and what was not:

- Run on Windows: a Goinkyo's first turn, deny, Esc, restart and `dismiss_goinkyo` then
  `consult_goinkyo` (10 checks, all passed); a Planner's first turn, `write_plan` of 12,724
  and of 28,702 characters, `read_plan`, approval with `A` on `F5`, `release_plan`,
  `close_planner` and a restart (12 checks, all passed). In the pieces they rest on, a
  briefing of 10,002 bytes arrived byte for byte and one of 39,978 bytes was quoted with its
  three markers (one run, `hydrogen-high`); a `send_to_peer` of 24,200 bytes arrived byte for
  byte; the deny also refused a `self` subagent's writes (one run).
- Run on macOS with a signed-in agy and a real model, once each, under an agy Director: a
  Goinkyo's first turn and the hold after it, a restart, and `dismiss_goinkyo` then
  `consult_goinkyo`; a Planner's conversation in Japanese, `write_plan` of up to 29,251
  characters, approval in crit, a Goinkyo reading the Plan, and `close_planner`. No approval
  screen came at any step, reading the request banto writes for the role outside the
  workspace and the shell searches included. After the restart the resumed conversation ran
  on agy's default model, as **Model** above says.
- Run on macOS against a stand-in for the model, in agy's API-key mode with a placeholder key,
  on a GitHub macOS runner and on a Mac: the same Goinkyo and Planner checks and a few more (15
  and 19, all passed), with a `write_plan` of 29,433 characters. In that mode agy asked in its
  pane, and was answered `1`, before each shell command and before reading that request.
- Run on Linux against a stand-in for the model, in agy's API-key mode, on GitHub
  `ubuntu-latest` runners and, for the Goinkyo, on one WSL2 Ubuntu machine, each in a
  disposable home: an agy Director's `consult_goinkyo` was filed, the Goinkyo started on
  agy with its first line, its `write_file` was refused (the file was not created and the
  result said `denied`), its answer reached the Director through `send_to_peer`, and the
  Director woke and read it (1 runner run and 1 WSL2 run, passed); and an agy Director's
  `open_planner`, the Planner's `write_plan`, the draft on `F5`, the key approval after the
  Brigade had gone quiet and the Director reading it with nothing typed (2 runner runs each,
  passed). No approval screen came at any step.
- Run by hand on WSL2 with a signed-in agy 1.6.1 and a real model, under an agy Director: a
  Goinkyo consulted, and a Plan approved. Both passed.
- **Not run:** finishing a crit review for a Planner with no open turn (only the engine's
  unit test covers its status sentence); a Claude Code or Codex Director with an agy Goinkyo
  or Planner; a `write_plan` at the full 30,000 characters; the briefing after
  agy's compaction or on a resume.

### Commands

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
banto agy install        # Windows, macOS, Linux: set agy up for Brigades (Director, Worker, Goinkyo, Planner); also `uninstall` and `check`
```

A script or an agent archives sessions by reading `banto list --json`, narrowing the
list itself with `jq` or `ConvertFrom-Json`, and passing the ids to `banto archive -`.
`archive` and `unarchive` each print one line of JSON, and giving its `changed` ids to
the opposite command undoes the call. `banto --help` has an example in the shell of the
OS the binary was built for (PowerShell on Windows, bash with `jq` elsewhere);
`banto list --help`, `banto archive --help` and `banto unarchive --help` each hold the
JSON shapes, the exit codes and what the command refuses. A running UI shows a change
when it next reloads its list.

The shared memory (`[memory]` in the [Configuration](#configuration)) can be read from a
terminal: `banto memory list` prints the memories of the current directory's project, newest
first, each with the path of its file, and `banto memory search WORD...` finds them by words. Both
read what is on disk even with the setting off, create nothing and register no project.
`banto memory import` prints instructions for an agent session and moves nothing itself. To bring
an agent's own memory of a project into the shared memory, ask a session in that project: "Read
`banto memory import` and move this repository's memory." The session reads the older memory with
its own tools, shows you one list to approve, and saves from it. If it cannot run `banto` in a
shell, run `banto memory import` yourself and paste what it prints.

`banto memory sync` carries a project's shared memory between your machines through the Git
repository named in `[memory] sync_repository` ([Configuration](#configuration)). Use a private
one: memories are sent as plain text, and its history keeps what you remove later. It shows what
would change and asks first; a caller without a terminal gets a code to pass to `--yes` once you
agree. A memory marked `local_only` or holding what looks like a secret is not sent, and marking
one that was already synced removes it from the repository and from your other machines at their
next sync; the machine that marked it keeps it.
On a new machine, set `enabled` and `sync_repository` under `[memory]`, restart banto, and run
`banto memory sync` in each project's directory. Do that before any `banto memory import` there:
a sync tells memories apart by id, so importing the same notes again leaves two of each. Nothing
syncs on its own. `banto memory sync --help` says the rest.

To let your agents use it, add this line to your own `CLAUDE.md` or `AGENTS.md`:

```text
banto's session list can be read and changed with the `banto` command; run `banto --help` first.
```

## Why not just tmux?

tmux is a window manager for terminals. banto is a lifecycle manager for Claude
Code and Codex sessions: it knows their ids, their directories, which are still
running, and how you filed them. Picking a row returns you to one specific
conversation, or to the process already running it, not to a shell that happens
to run `claude`. banto hosts the panes itself because a multiplexer cannot carry a
session list beside the panes, sessions that know their brigade, or relayed messages.

## Why not just herdr?

[herdr](https://github.com/herdrdev/herdr) is a terminal multiplexer built for
coding agents: a background server owns the panes, you can detach and come back, and
it shows which of more than twenty agents is working, blocked or idle. If you want
many agents of any kind kept alive across detaches, machines and SSH, herdr does that
and banto does not. banto's subject is the session: it reads Claude Code's and
Codex's own files read-only, so it knows sessions started before banto or outside it,
and it will not resume one conversation twice. It also relays messages between
Director/Worker sessions itself, where herdr hands scripts and agents a CLI and socket
API. The trade: banto speaks Claude Code and Codex everywhere and agy, as a beta, on Windows,
macOS and Linux, and has no server that outlives it.

## Status & caveats

- A personal tool, pre-1.0, moving fast. Interfaces and the on-disk schema migrate
  forward but nothing is promised yet. Before the UI migrates a database it copies
  it to `banto.db.before-v<N>` beside it (the database as it was at schema `N - 1`;
  `banto --version` shows a build's schema). An older build cannot open a database a
  newer one has migrated: restore a copy, or run the newer build.
- banto has no supervisor, by design. Sessions hosted in banto's panes end when banto
  does, each after an ordinary console-close so `claude` finalizes its history as on
  any window close. banto is a workbench you sit at, not a daemon that keeps work
  running behind you.
- Claude Code's session-file formats are undocumented and may change; banto
  parses leniently, but a future release could still surprise it.

## Read-only guarantee

**banto never writes anything under `~/.claude`, `~/.codex` or `~/.gemini`,** except for two
commands you run by hand, `banto agy install` and `banto agy uninstall` (see
[agy as a Director](#agy-as-a-director-beta)). Session files,
live-state files, history, Codex's `threads` and `logs` sqlite databases, agy's
conversation index and presence files, and, for an agy Worker, agy's `settings.json` trust
list and the message and transcript files of its own conversation: all strictly read-only. banto's own files live under:

- Config: `dirs::config_dir()/banto/config.toml` (Windows: `%APPDATA%\banto\`) by
  default; see [Configuration](#configuration) for the resolution order.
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

## Install & upgrade

You need `claude` (Claude Code), `codex` and/or `agy` (the Antigravity CLI) on
your `PATH`. banto
hosts the real CLIs and does not bundle them. If either lives somewhere else,
name it in `config.toml`:

```toml
[agent_binaries]
claude = "C:/tools/claude.exe"
codex = "C:/tools/codex.exe"
agy = "C:/tools/agy.exe"
```

banto runs on Windows x64, Linux x64 with glibc 2.35 or newer (the release is
built on Ubuntu 22.04, and the build fails if the binary needs a newer glibc;
musl systems such as Alpine build from source), and macOS on Apple silicon. Intel
Macs and Windows on ARM have no prebuilt binary.

macOS is in daily use. Since 2026-11-26 the maintainer's everyday banto has
been a build of main on an Apple silicon Mac, in Ghostty 1.4.0. Resume (across banto
restarts too), brigades with Claude and Codex Workers and a Goinkyo, the list
following session files, the pane keys (newline, word delete and move, the prefix),
copying text out of a pane, and the bell and the desktop notification work there;
Ghostty needs `bell-features = system` for the bell to make a sound. v0.1.0 and
v0.3.0 installed with `install.sh` with no Gatekeeper prompt. With v0.4.0 running,
`install.sh` refused to replace it and installed once that banto had quit. A pane
hang-up ends Claude and Codex in under a second, and a child that ignores it is
force-killed 5 s later. A browser-downloaded v0.4.0 was blocked by Gatekeeper until
its quarantine attribute was removed. Terminal.app and iTerm2, each at its default
settings (2026-11-30), draw banto correctly and run the prefix, and neither shows
the desktop notification: both swallow the OSC 777 without printing anything.
Terminal.app's bell bounces and badges the Dock icon but makes no sound until
Audible bell is ticked (Profiles → Advanced → Bell); iTerm2's sounds at its defaults
but neither bounces nor badges the icon. While Japanese text is being
composed in Terminal.app, the rest of that line, the pane border included, is
pushed right until the text is committed. The keys that need an iTerm2 setting are
under Keys.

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

The installer downloads the archive for your platform and `SHA256SUMS` from the
release and installs nothing if they disagree. (The sums come from the same release,
so this shows the download arrived intact, not who built it; see the attestation
under [Install by hand](#install-by-hand).) It runs the new binary once before replacing anything,
so a build that cannot start here leaves your current banto untouched. It refuses to
overwrite a `banto` that is not a banto, and warns when more than one is on `PATH`:
only the first is replaced. It never edits your `PATH` or any shell profile; when
the directory is not on `PATH` it prints the one line that adds it.

banto lands where the `banto` on your `PATH` already is; failing that in
`BANTO_INSTALL_DIR`; failing that in `%USERPROFILE%\.local\bin\banto.exe` on Windows
or `~/.local/bin/banto` elsewhere. In PowerShell, set these two variables first in
the same window; in a Unix shell, put them on the `sh` side of the pipe:

```powershell
$env:BANTO_VERSION = 'v0.1.0'            # a release tag instead of the latest
$env:BANTO_INSTALL_DIR = 'C:\tools\banto' # where, if no banto is on PATH yet
irm https://github.com/kt81/banto/releases/latest/download/install.ps1 | iex
```

```sh
curl -fsSL https://github.com/kt81/banto/releases/latest/download/install.sh | BANTO_VERSION=v0.1.0 BANTO_INSTALL_DIR="$HOME/bin" sh
```

### Install by hand

Download the archive for your platform (`banto-<tag>-x86_64-pc-windows-msvc.zip`,
`banto-<tag>-x86_64-unknown-linux-gnu.tar.gz` or `banto-<tag>-aarch64-apple-darwin.tar.gz`)
and `SHA256SUMS` from the [Releases page](https://github.com/kt81/banto/releases).
Compare the archive's sha256 with its line in `SHA256SUMS` (`(Get-FileHash <archive>).Hash`
in PowerShell; `grep <archive> SHA256SUMS | sha256sum -c -` on Linux,
`grep <archive> SHA256SUMS | shasum -a 256 -c -` on macOS), then extract the single
`banto` / `banto.exe` into the one directory banto lives in. The binaries are not
signed: a `banto.exe` downloaded with a browser and double-clicked in Explorer meets
SmartScreen's "Windows protected your PC", and "More info" → "Run anyway" starts it.
Started from a terminal, or installed with `install.ps1`, v0.1.0 met no prompt on the
maintainer's machine.

On macOS, a browser-downloaded binary is quarantined and macOS refuses to open it,
saying Apple could not verify it is free of malware. Remove the attribute with
`xattr -d com.apple.quarantine banto` to run it. `install.sh` does not hit this.

Each archive also carries a build-provenance attestation that says which commit and
workflow built it, and it is the only check here that says where the file came from.
With the [GitHub CLI](https://cli.github.com/), run it before you unpack, since it
verifies the archive, not an exe extracted from it:

```sh
gh attestation verify banto-v0.1.0-x86_64-pc-windows-msvc.zip --repo kt81/banto
```

### Install from source

```sh
cargo install --git https://github.com/kt81/banto banto --locked
```

This needs a recent stable Rust toolchain (edition 2024) and a C compiler (the
bundled SQLite is compiled from C), and installs into `~/.cargo/bin`.

For development, from a checkout:

```sh
cargo build --release

# The UI: the session list on the left, banto-hosted panes on the right
cargo run --

# Plain-text session listing
cargo run -- list

# Choose the Claude home before starting banto
CLAUDE_CONFIG_DIR=/path/to/.claude cargo run --
```

### One banto per machine

Keep exactly one banto binary, at one path, with no space in it. Codex trusts
banto's `SessionStart` hook by its full command, which contains banto's own path, so
a copy at another path is a different hook to Codex (what that does to the first
copy's trust is inferred from how the trust hash is built, not observed), and a path
with a space cannot be written into the hook at all (Codex members would launch
without their role briefing). That is why the installer always replaces in place, and warns about a
space or a second banto on `PATH` without refusing. Replacing at the same path kept
the trust in the one case watched (2026-11-18); the evidence is in
[the note](docs/notes/codex-briefing-spike.md#addendum-2026-11-18-replacing-banto-at-the-same-path-keeps-the-trust).

### Upgrading

Quit banto, run the same install line, start banto again (both installers refuse
while a banto is running from the target file; `install.sh` was checked on macOS).
The first start migrates the database in place after copying it to
`banto.db.before-v<N>` (see [Status & caveats](#status--caveats)); going back needs the
older build and that copy.

### Windows Defender

On 2026-11-06 Microsoft Defender flagged a locally built release `banto.exe` as
`Trojan:Win32/Bearfoos.A!ml` (a machine-learning detection) and remediated it, which
ended banto and every session it hosted ([account](docs/notes/windows-defender.md)).
If it flags a release you downloaded, compare its sha256 with `SHA256SUMS` and
[open an issue](https://github.com/kt81/banto/issues) with the detection name and
your definitions version. Please do not add an exclusion: it would also hide a file
that really had been tampered with.

### Uninstall

Delete the one `banto` binary (`where.exe banto` / `command -v banto` finds it). To
remove banto's data too, delete its config directory and its data directory
(`banto.db`, its lock files `banto.db.lock` and `banto.db.lock.pid`, the
`banto.db.before-v<N>` copies, and the working files); `data_dir`, `BANTO_DATA_DIR`,
`--data-dir` or `db_path` may have put them elsewhere. Sessions stay where their agents keep them,
and Codex's `trusted_hash` for banto's hook in `<codex home>/config.toml` is harmless.
If you set agy up for Brigades, run `banto agy uninstall` first (before deleting the
binary), with agy closed.

## Keys

`q`/`Esc` quits at once when every hosted session is known to be idle, or none is
hosted. Otherwise it asks first, naming each session it counts and why in the status
bar, and a second `q`/`Esc` within 3 seconds quits, since quitting ends every hosted
process. Each session is then closed in turn and given up to 5 seconds to finish.

| Key | Action |
|---|---|
| `j`/`k`, arrows, `PgUp`/`PgDn`, `Home`/`End` | Move selection |
| `Enter` / double-click | Open the session in a pane (switch to it if it is already open); on a Director, stage its whole brigade |
| `n` / `/` | New session (pick or type a cwd) / search (fuzzy, title + cwd) |
| `p` / `d` / `g` / `D` | Pin / archive (soft-hide) / join group / restore the selected archived session |
| `Tab` / `a` | Toggle grouped view (Pinned / groups / Ungrouped) / cycle what the list reveals: ordinary sessions → also hidden ones (agent-run) → also archived ones |
| `B` / `b` | Appoint Director + auto-spawn Workers (on a Director: disband) / spawn one more Worker into the staged brigade |
| `x` | End what the selected row runs (confirm). On a Director: close its brigade: every process of the brigade ends, nothing is deleted, and Enter on the Director's row brings it all back. On a single session with an open pane: end its process. It never dismisses a Worker; use `Ctrl+B x` on that Worker's tile |
| `F2` / `F3` / `F4` | Move focus between the list and the panes (from the bench, back to the list) / cycle the Director, open tiles and bench (from the list, cycle open panes and keep list focus) / ring the bell even while the pane that went quiet is focused, a Director's or a lone session's (toggle) |
| `F5` | Read a brigade's open decision, Progress and Plan on a read-only screen (`A` approves the Plan's draft on screen; `o` reads it in crit when `plan_reviewer = "crit"`), from the list (the selected row's brigade, else the staged one) or from a pane or the bench (the staged one). Arrows, `j`/`k`, `PgUp`/`PgDn`, `Home`/`End` scroll; `Esc` closes it; with a decision open, `Enter` closes it and goes to the Director's pane. Opening the screen starts and resumes nothing |
| `Ctrl+B` … | tmux-style prefix (configurable), from the list, bench or a pane: focus, tile order, collapse, solo, jump to pane N. Numbers 1–9 count only open panes, Director first and then open tiles from the top. While it is armed, the status bar shows the full binding table |
| … `x` | dismiss the focused Worker/Goinkyo (or the selected bench member) from its brigade (confirm; it leaves for good, and its session is archived, not deleted); on a Director or a single session, the same as `x` on the list |

Collapsed members appear as one row each in the scrollable bench below the open
stack tiles. Click a row to select it and focus the bench, or use `Ctrl+B o` / Tab
to cycle through the list, Director, open tiles and bench. On the bench:

| Key | Action |
|---|---|
| `j`/`k`, arrows, `PgUp`/`PgDn`, `Home`/`End` | Move the selection |
| `m` / `Enter` | Open the selected member and stay on the bench / open it and focus its pane |
| `z` / `x` | Solo / dismiss the selected member (with confirmation) |
| Shift+Up / Shift+Down | Move the selected member within the bench |

The letter keys and Shift+Up / Shift+Down also work after the prefix. Prefix+`M`
opens all members and Prefix+`=` resets sizes; without the prefix they do nothing. If opening the
last member removes the bench, focus moves to a pane. Scroll the bench with the wheel;
its border shows how many members are hidden and how many need attention. Click an
indicator to reach the nearest hidden member needing attention, or scroll a page.

In a pane, `Ctrl+J` is the newline that works in every terminal. `Shift+Enter` works where the terminal reports the Shift, and not where it sends a bare CR for it; on macOS and Linux banto asks every terminal to report it (xterm's modifyOtherKeys level 1), which is what makes it work in iTerm2. `Alt+Enter` (`Option+Enter` on macOS) is a newline too, where the terminal sends it with the Alt.

Terminal.app needs no setting for the pane keys: Shift+Enter, Option+Backspace and
Option+←/→ work at its defaults. In iTerm2, Shift+Enter is a newline too. Option+Enter is
one only once Profiles → Keys → Left Option key is set to Esc+; at Normal it sends a
plain Enter and submits. Until then Option+Backspace deletes one character; with
Esc+ it deletes a word. Option+←/→ move by word at the defaults.

With the mouse, drag a boundary between panes or tiles to resize, drag a stack tile
by its title to move it, and use `[S]` (solo) or `[_]`/`[+]` (collapse/open) in a
tile's title row or the bench row. Both show the agent and whether it is busy, waiting
or idle; bench rows also show the list row’s time since last write. When all stack
members are collapsed, the bench fills the stack height. Its preferred width defaults to 44 columns, capped at the ordinary stack width. Dragging and Shift+arrows reorder within the bench or open tiles separately.

## Configuration

`config.toml` is optional, and a missing one means defaults. A file that is there
must parse (valid TOML, and a known key given a value of the right type that it
takes: `relay = "typo"` is refused like `relay = 5`), or banto prints the error,
with its line and column, and does not start; unknown keys are ignored. The first hit wins:
`--config <path>` or `$BANTO_CONFIG` (both must also exist), then
`$XDG_CONFIG_HOME/banto/config.toml` and `~/.config/banto/config.toml` when they
exist, then the default `dirs::config_dir()/banto/config.toml` (`%APPDATA%\banto\`
on Windows).

```toml
db_path = "..."                        # optional override; an empty value is a startup error
# Where banto keeps its database and working files; `--data-dir` and `$BANTO_DATA_DIR` win. Keep it
# above the first [section], or it is read as brigade.data_dir and silently ignored.
# Changing it moves nothing: banto opens an empty database in the new place.
data_dir = "D:/banto-data"

# "all" (default) | a comma-separated list of "claude", "codex" and "agy": which products
# banto indexes. agy is listed on Windows, macOS and Linux, and can be a Brigade's Director, Worker,
# Goinkyo or Planner there (the word "agy" is accepted everywhere).
agents = "all"

[agent_binaries]      # a product's binary, when it is not on the PATH
claude = "C:/tools/claude.exe"
codex = "C:/tools/codex.exe"
agy = "C:/tools/agy.exe"

[activity]
today_hours = 24   # activity-dot bucketing
week_days = 7

[brigade]           # Director/Worker brigades
workers = 1         # Workers auto-spawned per brigade (1..=8)
max_workers = 16    # add_workers stops at this many Workers in a brigade
worker_agent = "inherit"   # "inherit" (the Director's product) | "claude" | "codex" | "agy" | "select" (a picker: agent, model, effort)
# A Worker's auto-compact window, passed on every launch: "auto", an integer
# 100000..=1000000, or "" (no flag). Codex takes only a token count. Directors and Goinkyo never get it.
worker_autocompact = 250000
relay = "auto"      # "auto" | "manual" — the wake-up nudge engine
# Read and approve a Plan version in crit: on the F5 screen, o opens the version in crit,
# and finishing the review there approves it or sends your comments to the Planner. Needs
# crit on the PATH. Leave the key out for none; "crit" is the only other value.
# plan_reviewer = "crit"
# Append every brigade message, in full, to <data dir>/logs/brigade-<id>.log. The
# file holds real conversation content and is never rotated or deleted: don't commit it.
message_log = false
# Role briefings for each member. {brigade}, {token} and {peers} are substituted;
# "" launches with no briefing. The defaults are policy you may change.
director_prompt = "..."
worker_prompt = "..."
# How readily a Director consults the Goinkyo unprompted: "off" (only when you ask)
# | "disputes" | "design" | "decisions", each adding to the one before. It is only
# an instruction in the Director's briefing, and does nothing if director_prompt is empty.
# A Claude Director needs a banto restart after an edit; a Codex Director's hook re-reads
# it at its next session start. A running Director never sees a change: tell it in its pane.
goinkyo_consult = "design"
# Which product a Goinkyo runs as: "inherit" (its Director's own; an agy Director's on
# Windows, macOS and Linux only, else Claude) | "claude" | "codex" | "agy" (Windows, macOS
# and Linux only; builds before this word refuse the file).
# Its model and effort are goinkyo_model and goinkyo_effort under its product's table.
goinkyo_agent = "inherit"
# When a Director opens a Planner: "auto" (when work spans several errands and its scope
# or completion is not settled in your words) | "off" (only when you ask). Like
# goinkyo_consult, it does nothing if director_prompt is empty.
planner = "auto"
# Which product a Planner runs as: "inherit" (its Director's own; an agy Director's on
# Windows, macOS and Linux only, else Claude) | "claude" | "codex" | "agy" (Windows, macOS
# and Linux only).
# Fixed when the Planner is opened; an open Planner is not moved by an edit.
# Its model and effort are planner_model and planner_effort under [brigade.claude]
# or [brigade.codex].
planner_agent = "inherit"
# The Planner's role text, which replaces Claude's own system prompt (a Codex Planner gets
# it through banto's hook instead) along with a paragraph banto always adds; {brigade} is
# substituted, and "" leaves that paragraph alone. The default is in English and tells the
# Planner to answer in your language.
planner_prompt = "..."
# A Director's request_decision also marks its row and rings. false: the tag only.
request_attention = true

# What only one product reads lives in a table of its own, below every plain [brigade]
# key above: a plain key written under one belongs to that table, and banto refuses to
# start on one of its own keys written there. Model, effort and permission mode go to a
# NEW Worker or Goinkyo, only at creation; "" passes no flag. The old flat spellings under
# [brigade] still work, and the table wins when both are set.
# Example profile (uncomment the whole table to use it):
# [brigade.worker_profiles.senior-coder]
# agent = "claude"
# model = "opus"
# effort = "xhigh"

[brigade.claude]
worker_model = "sonnet"          # --model
worker_effort = "high"           # --effort (low | medium | high | xhigh | max)
worker_permission_mode = "auto"  # --permission-mode
# Fable and max are opt-ins, not the built-ins: Fable bills usage credits on some
# plans, and Claude cannot save max, so a restart drops it.
goinkyo_model = "opus"
goinkyo_effort = "xhigh"
goinkyo_permission_mode = "auto"
planner_model = "opus"
planner_effort = "xhigh"
planner_permission_mode = "auto"
planner_tools = "Read,Grep,Glob"   # --tools: the built-in tools it gets, besides banto's own

[brigade.codex]
worker_model = "terra"           # a slug, or a family word resolved to its newest slug
worker_effort = "high"           # -c model_reasoning_effort
goinkyo_model = "sol"            # a Codex Goinkyo's model; "" = Codex's own default
goinkyo_effort = "xhigh"         # a Codex Goinkyo's -c model_reasoning_effort; "" = none
planner_model = "sol"            # a Codex Planner's model; "" = Codex's own default
planner_effort = "xhigh"         # a Codex Planner's -c model_reasoning_effort; "" = none

[brigade.agy]                    # an agy Worker, Goinkyo and Planner (Windows, macOS, Linux); passed as written, to a new conversation only
worker_model = "gemini-helium-high" # --model; "" = agy's own default
worker_effort = ""               # --effort; "" = none
worker_mode = "auto"             # --mode; "" = none
goinkyo_model = "gemini-4-neon-high"   # an agy Goinkyo's --model; "" = no flag
planner_model = "gemini-4-neon-high"   # an agy Planner's --model; "" = no flag

[keys]
prefix = "C-b"      # pane prefix chord; a backslash is written 'C-\' or "C-\\" in TOML
                    # on macOS/Linux, portable chords are a-z except i and m, space, \ ] ^ _ and their digit twins 4-7

[attention]
notify = "osc777"   # a desktop notification (OSC 777) with each bell; terminals without it ignore it. "off": the bell only

[memory]
enabled = false   # true: sessions of one project share notes through banto's memory_* tools; banto reads it at start
# sync_repository = "git@github.com:you/banto-memory.git"  # a private Git repository for `banto memory sync`
```

When banto writes a notification, the banner names the session or brigade by its title, and the terminal needs the OS's notification permission.

banto uses `CLAUDE_CONFIG_DIR` and `CODEX_HOME`, or `~/.claude` and `~/.codex` when unset, just as the agents do. agy has no variable: its home is always `~/.gemini/antigravity-cli`. Set these variables before starting banto. The UI refuses relative paths because panes can have different working directories; `list` and `versions` accept them. The former `claude_home` and `codex_home` configuration keys are refused with migration instructions.

A leading `~` is your home directory in `db_path`, `data_dir`, the `[agent_binaries]` entries, `--config`, `--data-dir`, `$BANTO_CONFIG` and `$BANTO_DATA_DIR`. banto expands it itself, because PowerShell hands `~/x` over as typed. `CLAUDE_CONFIG_DIR`, `CODEX_HOME` and `~user` are not expanded. If no home directory can be found, a `~` is a startup error; write `./~/x` for a directory really named `~`.

## Further reading

[docs/REQUIREMENTS.md](docs/REQUIREMENTS.md) holds the design and requirements,
[docs/DISCIPLINE.md](docs/DISCIPLINE.md) the architecture discipline (a pure core,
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
