# Decision (2026-11-30): a task outside the Plan

The operator's request, after a Goinkyo design consultation: his own requests made while
a Plan is being built run in parallel by default, and must not block the Plan's close.
Progress is one record per brigade, so before this `close_planner(completed)` and
prefix-`x` refused whenever any task was `todo`, `doing` or `blocked`, including work that
is not the open Plan's. The reasons are the Director's and the implementer's unless
marked as his.

1. **The mark.** A Progress task may carry `outside_plan: true`. Absent means false: the
   Plan's own task. It is a field of the task, so old stored rows and old recordings
   parse as unmarked with no migration, and a task that is not marked is written without
   the key (unmarked rows keep their old bytes). banto only reads the mark: it never sets
   it and never clears it, and `update_progress` accepts it in every Plan state (none,
   drafting, closed), since a refusal that depended on the Plan would make the Director
   guess. It has an effect only while a version is in force.
2. **The gate.** With a version in force, `completion_refusal` sets the marked tasks aside
   whatever their state, then applies the old tests to the rest: no task at all, and a
   task `todo`, `doing` or `blocked`. If tasks exist but every one is marked, the refusal
   is its own (none of them is this Plan's, so there is nothing of the Plan's to call
   done), not "no task at all". The open-tasks refusal says that a task which is not
   this Plan's work is marked `outside_plan` in Progress and the call repeated. The
   operator's prefix-`x` goes through the same function, so it gives `completed` when
   only marked tasks are open. `close_planner` takes no new argument. A Plan never
   approved is refused whatever the marks say.
3. **`off_plan` is removed**, from the Progress type, the tool schema, the reading screen,
   the export and the store's reading. It held three different things (a decision's
   reason, a status summary, a backlog of work not started), and none of them was
   read. Each now has one home: work running outside the Plan is a task with the
   mark and a state; a decision's reason is at most one line in the Director's pane;
   work not started and waiting for later is the Director's to keep, and it tells the
   operator when asked. A top-level `off_plan` in `update_progress` is refused with a
   sentence saying so. The `brigade_progress.off_plan` column is **kept and no longer
   read**: v24 made it `NOT NULL` without a default, no earlier migration has dropped a
   column, and a rebuild of the table would copy every brigade's row for nothing; a write
   sets it to `'[]'`, which also empties the items an old row held. Old recordings that
   still carry the key parse, since the Progress types ignore unknown fields.
4. **Strict arguments.** `update_progress` refuses a key it does not list, at the top
   level and in a task, naming the keys it takes; `outside_plan` must be a JSON boolean
   (the string `"true"` is refused). A misspelt mark that was ignored would silently make
   its task count against the Plan.
5. **The reading screen and the export** draw the groups described in item 11 of "Decision
   (2026-11-26): the Planner" and item 10 there; the export's "Outside the Plan:" label now
   holds the marked tasks.
6. **Texts.** The `update_progress` description and fields say what a task note is for (a
   reader who has not seen the conversation; an id never carries the meaning alone; a
   Plan's task keeps the Plan's id) and what the mark is. `open_planner` says the request
   goes to the Planner whole, that work already under way which it covers is named in
   `known` (its Progress id, what it is, what is left), and that other work in flight is
   finished first or kept in Progress in words. `close_planner` says completion is judged
   on the tasks without the mark, and `release_plan` that it is not for adopting work.
   The approval notice (its opening words unchanged, since the measurement scripts match
   them) and the Planner paragraph say what items 8, 9 and 13 of the Planner decision now
   say. Nothing was added to the Director or Worker briefing: a Codex Director's is 9892
   bytes against a test of 9900; a Codex Planner's, with the paragraph added (596 bytes),
   is 4982 against the same 9900 test and the 10,000 bytes Codex keeps.

