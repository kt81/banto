# Decision (2026-12-06): a Director adds and dismisses Workers

*Status (2026-12-06): the collapsed-tile display measured here is superseded by [the bench decision](decision-2026-12-06-a-crowded-stack-becomes-a-bench.md).*

**A Director adds Workers with `add_workers` and dismisses them with `remove_workers`,
only when the operator asked or gave permission in advance.** What each tool does is
written in "MCP mediation server"; the limit and the profiles are in "Brigade"; this
entry keeps why, and what was turned down.

*Why:* until now the size of a brigade's roster was changed only by the operator, with
`b` and `Ctrl+B x`, and the roster was set up before the work began. How many Workers
can usefully run in parallel differs from one piece of work to the next, and some work
is given to several agents at once to compare what each makes (image generation is the
typical case); a roster fixed in advance fits neither. This reverses that. The rule
that the operator asked or allowed it is written in the two tools' descriptions, which
is what a Director reads; banto puts no confirmation between the call and the change.

**What was decided.**

1. **The tools.** `add_workers(count, profile?)` adds Workers; `remove_workers(members)`
   dismisses the named ones, all or none. They run in the Director's `_mcp` process,
   which cannot open a pane, so they only write or delete member rows and the UI
   starts or ends the panes from those rows.
2. **A limit and named profiles.** `[brigade] max_workers` (default 16) is the number
   of Workers `add_workers` stops at. Every Worker of the brigade counts, including
   the ones the operator added with `b`; `b` itself is not held to it.
   `[brigade.worker_profiles.<name>]` gives an agent and optionally a model and an
   effort, and `add_workers` takes one profile name per call.
3. **A Worker's choice is stored with it.** A Worker made by `add_workers` has the
   agent, model and effort it was created with, and its profile name, stored beside
   its member row. A Worker the operator adds, or that is started with the brigade,
   has no such record.
4. **A Worker's session is archived in the same write that ends it,** whether it is
   dismissed (by the operator, by `remove_workers`, or after an exit that could not
   be started again) or its brigade is disbanded. It is not deleted, and `D`
   restores it. A Goinkyo's and a Planner's sessions are treated the same way; the
   Director's is not, and stays an ordinary row.
5. **A Worker made by the tool appears collapsed** among the staged tiles.
6. **banto makes no worktree.** Workers start in the Director's working directory, as
   before; a Director that wants them in separate checkouts tells them to make their
   own.

*Rejected:*

- **banto creates a worktree for a Worker.**
- **A location given when the Worker is created.** A directory the agent has not
  been opened in before can stop at its trust prompt, and the Worker's pane would
  wait for a key nobody is there to press.
- **A profile in `b`, `B` or the selection screen.** Out of scope: those keep what
  they had.
- **A view rebuilt for a brigade of many Workers.** A separate Plan.

*Measured:* sixteen collapsed Workers on a 24-row, 120-column terminal are each drawn
as a tile of one or two rows whose title row carries the Worker's name and its status
word (`busy`, `waiting`, `idle`), at the 36-column stack that width gives (a render
test in `crates/banto/src/embedded/emporium.rs`). With less room the agent label
goes first and then the word; the name stays. The two message rows a collapsed tile shows when it has four rows are
not drawn at that size.

*Not covered:* a brigade of more Workers than that, or a narrower terminal, is not
measured. `max_workers` and the profiles are read again for each `add_workers` call,
while `b` keeps the settings read at start.

*Changes:* "Decision (2026-11-14): a model and an effort are given only when a session
is created" says banto keeps no record of what a member was created with, and "Decision
(2026-12-05): a Director is shown what its team runs with" names the missing record as
a known gap; item 3 above is the record, for Workers made by `add_workers` only.
