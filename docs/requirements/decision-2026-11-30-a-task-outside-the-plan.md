# Decision (2026-11-30): a task outside the Plan

Work the operator asks for while a Plan is being built runs in parallel by default and
must not block the Plan's close. Progress is one record per brigade, so a close that
waited for every task would wait for work that is not the Plan's. Behaviour is in the
domain files each item points at.

1. **A task may be marked `outside_plan`.** Absent means the Plan's own task. *Why a field
   of the task:* a stored row or recording written without the mark reads as unmarked
   with nothing to migrate, and a task that is not marked is stored as it always was. banto
   only reads the mark; the Director sets it. *Why it is accepted in every Plan state
   (none, drafting, closed):* a refusal that depended on the Plan would make the Director
   guess. It has an effect only while a version is in force. Behaviour: the
   `update_progress` entry of "MCP mediation server".
2. **The close of a Plan does not wait for a marked task.** With a version in force
   `completed` sets the marked tasks aside whatever their state and applies the old tests
   to the rest; the operator's prefix-`x` follows the same rule, so it gives `completed`
   when only marked tasks are open. A Plan never approved is refused whatever the marks
   say. *Why every task marked has its own refusal:* none of them is the Plan's, so
   there is nothing of the Plan's to call done, which "no task at all" would not say.
   Behaviour: *Closing with `completed`* under **The Plan.** in "Brigade"; the
   `close_planner` entry of "MCP mediation server".
3. **`off_plan` is removed.** The list held three different things (a decision's reason,
   a status summary, a backlog of work not started), and nothing read any of them. Each
   has one home: work running outside the Plan is a task with the mark and a state; a
   decision's reason is at most one line in the Director's pane; work not started and
   waiting for later is the Director's to keep, and it tells the operator when asked. A
   Director that still sends the list is refused with a sentence saying so. *Why the
   store keeps its old column, unread:* dropping it would rebuild the table and copy every
   brigade's row for nothing, and a write empties the items an old row held. Behaviour:
   the `update_progress` entry of "MCP mediation server"; "Module layout".
4. **Arguments are strict.** `update_progress` refuses a key it does not list, at the
   top level and in a task, naming the keys it takes, and `outside_plan` must be a JSON
   boolean. *Why:* a misspelt mark that was ignored would silently make its task count
   against the Plan. Behaviour: the `update_progress` entry of "MCP mediation server".
5. **The reading screen and the export draw the marked tasks apart**, the screen under
   their own heading and the export under "Outside the Plan:". Behaviour: **The reading
   screen.** and **The Plan section.** in "The emporium: hosted panes"; *Export* under
   **The Plan.** in "Brigade".
6. **The texts say what the mark is, and the briefing carries none of them.** The
   `update_progress`, `open_planner`, `close_planner` and `release_plan` descriptions,
   the approval notice and the Planner's paragraph each say their part: what a task's
   note is for and what the mark is; that work already under way which a request covers
   is named in `known`; that completion is judged on the tasks without the mark; that
   adopting work takes the operator's words ("Decision (2026-12-16): after approval, what
   the operator decides and what the Director carries out"). *Why the briefing is left
   alone:* a Codex Director's at its longest consultation level is within a few bytes of
   the 9,900 a test holds (9,892 when measured on 2026-12-01), and a Codex Planner's was
   4,982 then (7,983 after that decision) against the same test and the 10,000 bytes Codex keeps. The approval notice keeps its
   opening words, because the scripts under `tools/measure` match them. Behaviour: the
   tool entries of "MCP mediation server"; **What a Planner and its Director are told.**
   (*The approval message*, *The Planner*) in "Brigade".
