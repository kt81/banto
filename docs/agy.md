# agy (the Antigravity CLI), beta

[README](../README.md) · [日本語](agy.ja.md)

agy (the Antigravity CLI) is listed beside Claude Code and Codex, as a **beta**: on Windows, macOS and Linux, read from
the conversation index agy keeps under `~/.gemini`. Its conversations are listed and
resumed as Claude Code and Codex sessions are, and a new one can be started from the new-session dialog
(which offers only the products `agents` enables). In a Brigade it can be the Director,
a Worker, the Goinkyo or the Planner (Windows, macOS and Linux), once you have set it up
([agy as a Director](#agy-as-a-director-beta), [agy as a Worker](#agy-as-a-worker-beta),
[agy as a Goinkyo or a Planner](#agy-as-a-goinkyo-or-a-planner-beta));
what was measured, and what was not,
is in [agy data sources](requirements/agy-data-sources-observed-2026-12-08.md)
(Windows), [on macOS](requirements/agy-data-sources-observed-macos-2026-12-10.md)
and [on Linux](requirements/agy-data-sources-observed-linux-2026-12-20.md).

## Open conversations and resume limits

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

## agy as a Director (beta)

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
`banto agy install`. Apart from SQLite's `-shm` beside agy's `conversation_summaries.db`
([What banto reads and writes](read-only.md)), these two commands are the only writes banto
makes under `~/.gemini`.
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

## agy as a Worker (beta)

An agy session can also be a Brigade's **Worker**. `worker_agent = "agy"`, a
profile's `agent = "agy"`, the picker and the Director's `add_workers` take it, and the
default `worker_agent = "inherit"` under an agy Director now gives agy Workers. The word is
accepted on every OS so that a config file can move between machines, but a Worker is only
started on Windows, macOS and Linux. Model, effort and mode are set in `[brigade.agy]` (see
[Configuration](configuration.md)); all three are passed on a new conversation only, as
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
[details](requirements/agy-data-sources-observed-2026-12-08.md), "Further observations
(2026-12-13)"; an Apple silicon Mac, agy 1.5.32, plugin 1.1.0:
[details](requirements/agy-data-sources-observed-macos-2026-12-10.md), "An agy Worker's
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
  after its first turn (each on 2 runner runs, all passed; [details](requirements/agy-data-sources-observed-linux-2026-12-20.md)).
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

## agy as a Goinkyo or a Planner (beta)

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

What was run, on Windows 11 with agy 1.6.0 ([details](requirements/agy-data-sources-observed-2026-12-08.md),
"An agy Goinkyo and an agy Planner"), on macOS with agy 1.6.1 ([details](requirements/agy-data-sources-observed-macos-2026-12-10.md),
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
