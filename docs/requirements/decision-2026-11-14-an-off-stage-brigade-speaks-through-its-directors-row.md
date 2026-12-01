# Decision (2026-11-14): an off-stage brigade speaks through its Director's row

Decisions of the operator, 2026-11-14, about how a brigade that is not on stage
reaches him. His own words were these: off-stage brigades should speak through the
Director's row in the list; an off-stage quiet fire should ring even while he works
in another brigade ("please ring it"); and he runs several brigades at once. The
reasons below beyond that are the Director's and the implementers', not his. This is
the first stage of a larger change to how brigades get his attention; only what is
built is described. The behaviour is written out under "The emporium: hosted panes"
("Attention", "The quiet brigade's bell"); this entry records what was decided and
why.

*What prompted it.* The quiet brigade's bell had a known defect (recorded in "The
quiet brigade's bell" until now): for a brigade that was not on stage nothing
reached him. Its fire latched a mark on the Director's pane, only a staged pane
draws one, and staging the brigade put the focus on that Director's tile, which
cleared the latch in the same update, so with banto's window focused there was no
mark and no bell at all.

1. **An off-stage brigade speaks through its Director's row.** The Director's row is
   in the list whether or not the brigade is on stage; it gets the waiting-colour
   dot and counts in `waiting N`. A hosted member whose pane is not on stage has no
   row of its own (members are hidden from the list), so its Director's row speaks
   for it: Claude `waiting`, Codex `blocked`, or a child BEL marks the row and rings
   once; a dialog the operator opened (`dialog open`) does neither.
2. **An off-stage quiet fire rings, even while he works in another brigade.** It is
   suppressed only while he is effectively on that Director's pane. *Why (his):* he
   runs several brigades at once and asked for it to ring. *(The implementers' added
   reasoning: it is the reason of the 2026-11-13 decision, a brigade going quiet is
   the moment his input is wanted, and a bell that waited for the brigade to be
   staged never came.)*
3. **One event, one ring.** The bell is rung when an event first happens (a wait
   first announced, a quiet fire first recorded), not when a row mark appears.
   Staging the brigade later does not ring again: the mark moves from the row to the
   tile of the member that is still waiting (a quiet fire's mark ends, since staging
   puts him on the Director's pane); nor does leaving a brigade for another with a
   wait that began on stage still standing, which marks the row without a ring. A
   second member's wait rings even while the Director's row is already marked; a
   second quiet fire under a quiet mark that is still standing does not.
4. **A pane on stage speaks only through its own tile.** A staged brigade's panes,
   and a pane staged alone, never also mark their Director's row. *Why (the
   implementers' reasoning, not his words):* counting both would count one waiting
   member twice.
5. **The join point of a member is a message id, not a time** (schema v18,
   `brigade_members.joined_after_id`). *Why (the implementers' reasoning, not his
   words):* clocks differ between processes and can step back; message ids are never
   reused and are ordered across processes. It bounds the two message rows of a
   collapsed tile, so a member no longer shows a broadcast sent before it joined and
   a new Goinkyo no longer shows the previous one's lines, even before its first
   observation (its token is reused by every consultation, so what was read about
   the previous one is forgotten when a consultation ends and when the next is
   summoned).

*Consequences and limits.* The row's mark is display only: it is a set kept apart
from the session's own activity, so the tile's word, the quit question, the quiet
watch and the relay never read it. It is memory only, so a restart starts with none.
A member that joined before v18 has no join point and shows what it showed before.
Schema v18 also adds `brigades.request_text`, `request_seq` and `request_at_ms`, a
Director's open decision request: `request_text` holds the constant `open` while one
is open and NULL otherwise (never anything an agent wrote), `request_seq` counts
requests ("Decision (2026-11-15)").

