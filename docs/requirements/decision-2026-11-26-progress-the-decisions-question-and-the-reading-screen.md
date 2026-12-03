# Decision (2026-11-26): Progress, the decision's question, and the reading screen

What a Director says to the operator moves out of its pane. A pane that narrates the
state of the work becomes the only record of it and fills with relayed reports, which
the operator scrolls past to find the line to act on. The state of the work is kept apart as
Progress, a decision's question is read on a screen of its own, and the default
Director prompt sends everything but answers and requests to Progress. Behaviour is in
the domain files each item points at.

1. **Progress: the state of the work, written by the Director, replaced whole.** One
   per brigade, through `update_progress`; every call replaces the whole, so Progress
   shows the latest state and not a history. *Why structured, a stage line and tasks
   and not prose:* so that banto can draw a stage line and a task list without parsing
   text, and so that a Plan's tasks can be recorded under the Plan's ids. *Rejected:* a
   separate list of off-plan items beside the tasks; a task marked `outside_plan` takes
   its place ("Decision (2026-11-30): a task outside the Plan"). Behaviour: the
   `update_progress` entry of "MCP mediation server".
2. **A limit exceeded is refused, not cut.** *Why:* the Director writes a shorter one,
   where cutting would leave the operator reading a sentence that stops. The limits are
   counted in characters and not columns, and the stage's limit is low because the
   stage is drawn on one line of the Director's tile (item 7). Behaviour: the `update_progress` and
   `request_decision` entries of "MCP mediation server".
3. **Progress belongs to the brigade.** Disbanding or deleting the brigade deletes it,
   and dismissing a Worker does not touch it. A write that changes nothing is still a
   write. *Why:* its time says when the Director last looked. Behaviour: the
   `update_progress` entry of "MCP mediation server"; the schema paragraph of "Module
   layout".
4. **`request_decision` takes an optional `question`, read on the reading screen and
   nowhere else.** This revises item 5 of "Decision (2026-11-15): a Director can tell the
   operator it is waiting, without stopping", which kept the text
   off the rows because neither row is wide enough to read a sentence; the reading
   screen is wide enough. The list row and the title row keep the fixed `▸ decision`
   tag. The question has the request's lifetime, and without one the screen says the
   question is in the Director's pane. Behaviour: the `request_decision` entry of "MCP
   mediation server"; the schema paragraph of "Module layout".
5. **`F5` opens a read-only reading screen** (the "ezu", 絵図, "the plan drawing") of one
   brigade's open decision and its Progress. *Why F5:* an agent never received anything for `F5`, so taking it costs
   the agents nothing. *Why the task states have colours of their own:* the waiting
   magenta means "wants the operator" everywhere else. *Why `Enter` goes to the
   Director's pane when a decision is open:* the operator answers there. The screen
   works for a brigade that is not staged and stages and resumes nobody. Behaviour:
   **The reading screen.** in "The emporium: hosted panes", and its `F5` row of the key
   table.
6. **The screen is read from the store only while it is open.** It is read when it
   opens and again when the facts show that the request, the Progress or the Plan changed, so
   that what is on screen is what the store holds and the store is read only while
   someone looks. A reading for another brigade, or for a decision already answered, is
   dropped, and a failed read is shown with its reason without hiding the brigade.
   Behaviour: the *Feeding* sentences of **The reading screen.**
7. **The stage is on the Director's tile, not on the list row.** *Why:* the sidebar is 36
   columns until moved and a stage may be 80 characters. *Rejected:* the stage on line two of the Director's
   row. *Why the bottom border row, a chip, and the cell of border after the corner:*
   the measured reasons are in the paragraph. Behaviour: **The Director's stage line.**
   in "The emporium: hosted panes".
8. **A quieter Director, by text only.** The default Director prompt and the preface a
   Director reads on `check_messages` say that the Director's pane is for answers and
   decision requests, that a Worker's report, what the Director did next and the state
   of the work go to Progress, and that a turn banto started is not the operator
   speaking; the result of `update_progress` says that the operator reads Progress on the
   reading screen (before 2026-12-02 it also told the Director it may end its turn;
   see "Decision (2026-12-02): a decision is written last in the turn"). Nothing is
   enforced. *Rejected:* a
   change to the relay nudge's line, which Workers read too; and any edit to an
   operator's own `director_prompt`, which is never touched. Behaviour: the paragraph
   beginning "The shipped defaults tell a Director" in "Brigade"; the `check_messages`
   and `update_progress` entries of "MCP mediation server". A Codex Director is told
   about `update_progress` with the other Director-only tools (the **Codex has no
   equivalent flag.** bullet of "Brigade").

*Not built.* A link from a task id to a Plan (`outside_plan` is a mark on a task, not a
link), and a mark on lines that changed after the screen was last closed. The Plan section
of the screen is **The Plan section.** in "The emporium: hosted panes".
