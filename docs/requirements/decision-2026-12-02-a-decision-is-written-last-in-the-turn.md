# Decision (2026-12-02): a decision is written last in the turn

**A Director calls `request_decision` as the last tool call of its turn and then ends
the turn by writing the decision in full in its pane, once.** It no longer writes the
decision first and passes the same text to the call. This reverses item 6 of "Decision
(2026-11-15): a Director can tell the operator it is waiting, without stopping" and the
order that "Decision (2026-11-26): Progress, the decision's question, and the reading
screen" kept. The one wording is the same for Claude and Codex. Behaviour is in the
files each item points at.

1. **The decision is written after the call, in the turn's last text.** *Why:* text
   written before a tool call is not reliably shown to the operator in full, and the
   last text of a turn always is. Counted in one Director's Claude Code transcript
   (2.1.327 to 2.1.334, from 2026-11-18): of 119 `request_decision` calls, 63 had no
   text before them, only a summarised thinking block; of 1201 completed turns, all 1201
   ended in a text block (14 that tried to end without one were made to write one by
   the harness). Codex records the text before a tool call as commentary and the
   turn's last text as the final answer. Behaviour: the `request_decision` entry of
   "MCP mediation server"; the paragraph beginning "The shipped defaults tell a
   Director" in "Brigade".
2. **The result of `request_decision` says to write now, once, and not again in later
   turns, with or without a `question`.** *Why:* the result is the last thing the
   Director reads before it writes. Behaviour: the same entry.
3. **The result of `update_progress` says nothing of how the turn ends.** It says that
   the operator reads Progress on the reading screen, so nothing about it needs writing
   in the pane. *Why:* it often stands
   beside a `request_decision` result in one message (22 of 50 calls in the same
   transcript), and a closing sentence about stopping would be the last one read before
   the decision is written. Behaviour: the `update_progress` entry of "MCP mediation
   server".

*Rejected:*

- **A result that depends on what the Director wrote** ("if you have not written it
  yet"). The Director's belief about whether it wrote was wrong in the failure this
  decision answers.
- **A hook that checks the end of the turn.** It would need banto to know how each
  product runs its hooks, which is more knowledge of the harness than a sentence in
  a tool's description.
- **The reading screen alone.** The operator answers in the Director's pane, so the
  question has to be there too.

*Cost during the change:* a Director that still writes first, from habit or from an
operator's own `director_prompt` that says so, and whose text is kept, shows the
decision twice. Seen twice was taken over not seen. An operator's own `director_prompt`
is not touched.

*Not measured:* that a Director's transcript now runs from the call to a text at the
end of the turn, and how Codex's TUI draws commentary.
