# Decision (2026-11-14): an off-stage brigade speaks through its Director's row

*Status (2026-12-06): item 5’s collapsed-tile message rows are superseded by [the bench decision](decision-2026-12-06-a-crowded-stack-becomes-a-bench.md).*

Five decisions about how a brigade that is not on stage reaches the operator, and
about the message rows of a tile. What each one does is written in "The emporium:
hosted panes" (**Attention**, **The quiet brigade's bell**); this entry keeps what
was decided, why, and what was turned down. The item numbers stay.

1. **An off-stage brigade speaks through its Director's row.** The Director's row is
   in the list whether or not the brigade is on stage; it gets the waiting-colour
   dot and counts in `waiting N`. A hosted member whose pane is not on stage has no
   row of its own (members are hidden from the list), so its Director's row speaks
   for it: Claude `waiting`, Codex `blocked`, or a child BEL marks the row and rings
   once; a dialog the operator opened (`dialog open`) does neither. Behaviour:
   **Attention**, the part that begins "**On stage and off.**".
2. **An off-stage quiet fire rings, even while the operator works in another
   brigade.** It is suppressed only while the operator is effectively on that
   Director's pane. *Why:* the operator runs several brigades at once, and a brigade
   that goes quiet is waiting on the operator while the operator is in another
   brigade; a bell that waited for the brigade to be staged would never ring. The reason is the one of
   item 3 of "Decision (2026-11-13): quitting asks about what could be lost; a quiet
   brigade rings". Behaviour: the *Effect* bullet of **The quiet brigade's bell**.
3. **One event, one ring.** The bell is rung when an event first happens (a wait
   first announced, a quiet fire first recorded), not when a row mark appears.
   *Why:* staging a brigade, leaving it for another, or a search that hides the row
   moves a mark but is not an event, so none of them rings again or silences a ring.
   Behaviour: **One event, one ring.**
4. **A pane on stage speaks only through its own tile.** A staged brigade's panes,
   and a pane staged alone, never also mark their Director's row. *Why:* counting
   both would count one waiting member twice. Behaviour: the same **On stage and
   off.** part as item 1.
5. **The join point of a member is a message id, not a time.** It bounds the two
   message rows of a collapsed tile, so a member does not show a broadcast sent
   before it joined, and a new Goinkyo does not show the previous one's lines, even
   before its first observation (its token is reused by every consultation, so what
   was read about the previous one is forgotten when a consultation ends and when
   the next is summoned). *Why:* clocks differ between processes and can step back;
   message ids are never reused and are ordered across processes. Behaviour: the
   collapsed tile's two body rows, `←` and `→`, in "The emporium: hosted panes".

*Rejected: marking the Director's pane instead of its row.* A quiet fire latched a
mark on the Director's pane, but only a staged pane draws one, and staging the
brigade puts the focus on that Director's tile, which clears the latch in the same
update. So with banto's window focused an off-stage fire left neither a mark nor a
bell, and a quiet brigade reached the operator only if it was already on stage.

*Consequences and limits.* The row's mark is display only: it is a set kept apart
from the session's own activity, so the tile's word, the quit question, the quiet
watch and the relay never read it. It is memory only, so a restart starts with none.
A member that joined before the join point existed has none and shows what it
showed before. The store's columns for a Director's open decision request are in
"Module layout"; the request itself is "Decision (2026-11-15): a Director can tell
the operator it is waiting, without stopping".
