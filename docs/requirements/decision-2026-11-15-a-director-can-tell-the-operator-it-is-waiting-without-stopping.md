# Decision (2026-11-15): a Director can tell the operator it is waiting, without stopping

A Director can tell the operator that it is waiting on a decision only the operator
can make, and carry on. Behaviour is in the domain files each item points at.

1. **An MCP tool, `request_decision`, Director-only, that does not block.** It is not
   an ask, and its result does not claim anyone was notified. *Why:* stopping to ask
   is what the agent's own question picker is for, and a Director that is `waiting`
   cannot be nudged, so a request must not make it wait. Behaviour: the
   `request_decision` entry of "MCP mediation server".
2. **Two lifetimes.** The mark and the bell mean "not looked yet", and the tag means
   "not answered yet". The mark ends when the operator reaches the Director's pane;
   the tag stays while the request is unanswered. Behaviour: the mark, in **Attention.**;
   the tag, in **The title row of a tile.** (the Director's list row included).
3. **The tag is cleared by Enter, not by any key.** *Why:* a keystroke in a draft the
   operator was already typing would otherwise erase a request not yet read.
   Behaviour: **The title row of a tile.**
4. **The switch is a config key, `[brigade] request_attention` (default on), and F4
   stays two-state.** *Why:* with F4 off and the operator in the Director's pane a
   request does not ring, the same rule as the quiet bell. With the key off a request
   is the tag only. Behaviour: the `request_attention` setting in "Brigade"; the
   *Effect* and *A decision request* bullets of **The quiet brigade's bell.**
5. **No text: a short fixed tag only (`▸ decision`), on the list row and the title
   row.** *Why:* the request behaves right in all three situations (in the Director's pane,
   elsewhere in the brigade, the brigade off stage), but neither row is wide enough
   to read a sentence; the real question is on the Director's own screen; and a place
   wide enough for the full text would need list space set aside for it, or
   scrolling, which is not worth it. *Rejected:* one line of up to 200 characters,
   made safe by banto, carried in the tick and drawn on both rows. The question
   itself is read on the reading screen, which is wide enough: "Decision
   (2026-11-26): Progress, the decision's question, and the reading screen".
   Behaviour: **The title row of a tile.**
6. **The default Director briefing's second point:** when the operator alone can
   decide and work stops on it, call `request_decision` with the question as `question`
   as the last tool call of the turn, then end the turn by writing the question in
   full in your pane, once; the list shows only that you are waiting, and the call does
   not stop the Workers (before 2026-12-02: write the question first and pass the same
   text; see "Decision (2026-12-02): a decision is written last in the turn"). An operator's own `director_prompt`
   is not touched. Behaviour: the paragraph beginning "The shipped defaults tell a
   Director" in "Brigade".
7. **A new request spends the brigade's next quiet point, not the watch's armed
   state.** *Why:* a Director calls the tool in the middle of a turn, so its own
   not-idle readings re-arm the watch for as long as the stretch lasts, and clearing
   the armed state would be undone by the next sample. *Rejected:* clearing the armed
   state. Reproduced: the brigade rang twice, a request ring and then a quiet ring 8 s
   later. Behaviour: the *A decision request* bullet.
8. **A request that already stood when a run first saw its brigade is silent; one
   made in this run is new.** *Why:* a restart draws the stored request's tag again
   but must not ring for it. A brigade formed in this run has seen nothing, so its
   first request is new. *Rejected:* treating every request stored before the first
   look as already seen. Behaviour: the *A decision request* bullet.
9. **The tag shows on the Director's list row on stage or off, and on its tile's title
   row while staged.** *Why:* the list is the overview of every brigade, so what a row
   says should not depend on which brigade is staged; "a pane on stage speaks only
   through its own tile" is about marks and the `waiting N` count, which the tag is
   not, so showing it on the row and on the tile counts nothing twice. *Rejected:* the
   tag on the list row off stage only. Behaviour: **The title row of a tile.**

*Measured* (a recorded run's bell log, 2026-11-15): one `request` ring per call in
each of the three situations of item 5, and no quiet ring after the Director's turn;
after the answering Enter, the end of the Director's next stretch rang as a quiet
fire.
