# Director/Worker brigades

[README](../README.md) · [日本語](brigades.ja.md)

## Messages and tools

banto relays messages between members over MCP, wiring each one to `banto _mcp` at
launch. Members get `send_to_peer`, `check_messages` and `brigade_status`.

## Director

Press `B` on a session to make it the **Director**; banto spawns fresh **Worker**
sessions beside it.

The Director also gets:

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

## Workers

The count, model and product of Workers are configurable, and Workers can
run Claude Code, Codex or agy independently of the Director. A Worker's model and reasoning
effort are given only when its session is created. A restart keeps the model the
session last ran on. Codex keeps the effort too, but Claude Code takes it from your
own Claude settings, so only a level you saved there carries over (`max`, or a level
set for one session only, lasts until the restart).

## Goinkyo

The Goinkyo is the advisor session a Director consults with `consult_goinkyo`. It runs
as its Director's own product, so a Codex Director's Goinkyo is Codex by default
(`goinkyo_agent`); `goinkyo_agent = "claude"` keeps it on Claude. An agy Director's
Goinkyo is agy ([agy as a Goinkyo](agy.md#agy-as-a-goinkyo-or-a-planner-beta)). A Codex Goinkyo runs
read-only with no approval prompts, so it cannot build or run tests. The first
consultation in a directory Codex has not trusted waits at Codex's own trust question
until you answer it in the Goinkyo's pane.

## Planner

The Planner is a session the Director opens with `open_planner` when you ask for
work that spans several errands and whose scope or completion conditions are not settled
in your words. It works the Plan out with you in its own pane and writes each draft
with `write_plan`. A Claude Planner reads the code with `Read`, `Grep` and `Glob` only.
It runs as its Director's own product (`planner_agent`), fixed when the Planner is
opened; `planner_agent = "claude"` keeps it on Claude, and an agy
Director's Planner is agy ([agy as a Planner](agy.md#agy-as-a-goinkyo-or-a-planner-beta)). A Codex Planner runs read-only
with no approval prompts, like a Codex Goinkyo, and keeps Codex's shell, web search
and apps, so it can still read through read-type app tools, other Codex threads and
fetched web pages.

### Approving a Plan

Nothing is
settled until you approve a draft, by one of three routes: you read it on the reading
screen (`F5`) and press `A` (Shift) to approve the version on screen; you finish a crit
review with approval (below); or you tell the Director in words, in its pane or over
Remote Control (not available with a Codex Director), and it passes them on with
`approve_plan`. banto records the words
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

## Permissions

A Claude Worker, Goinkyo or Planner starts with `--permission-mode auto` by default, so it
acts without asking for most things; `worker_permission_mode`, `goinkyo_permission_mode` and
`planner_permission_mode` under `[brigade.claude]` change it. An agy Worker, Goinkyo or
Planner is created with `--mode auto` by default (`[brigade.agy] worker_mode` changes the
Worker's). A Codex Worker gets no such flag and follows your own Codex settings, except that
banto's own tools are approved; a Codex Goinkyo or Planner runs read-only and never asks.

## Briefing and relay

Each member also gets a role briefing naming its brigade, token and peers (appended
to the system prompt for Claude Code, delivered by banto's own `SessionStart` hook
for Codex). A relayed message is labeled as coming from another AI, never as
operator input. banto's auto-relay wakes idle members with unread messages by using a
Claude Code wake hook, or by queuing a short fixed nudge to a Codex thread with
`codex queue`, so a Director→Worker→Director round trip needs no human in between.
With `relay = "auto"` that wake starts a turn over the member's whole context, so a
message can cost an idle member a turn even when it asks for nothing. This repository
was largely built through that loop.

When a member has unread mail that banto has not been able to wake it for, banto
says `unread mail` on its tile and tells the other members through `brigade_status`
and `send_to_peer`. Type a line into that member's pane asking it to check its
messages; the mark goes once the mail is read.

## When a brigade goes quiet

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

For the bell to make a sound, Ghostty needs `bell-features = system` and Terminal.app needs
Audible bell ticked (Profiles → Advanced → Bell).

## The Codex trust pane

Before the first Codex brigade forms, banto opens a one-time approval pane: Codex
reviews banto's hook for trust once, at its own startup, and later brigades find it
trusted.

Codex trusts that hook by its full command, which contains banto's own path. So a copy of banto at
another path is a different hook to Codex, and a path with a space cannot be written into the
hook at all: Codex members would launch without their role briefing.
