# Decision (2026-11-27): a session outside any brigade that goes quiet rings and marks too

A session left in the background that stops without a sound is one the operator has to
poll. A brigade's end of turn rings through its Director; a hosted
session in no brigade, Claude or Codex, would finish its turn and say nothing unless it
was waiting on a prompt or had rung BEL. Behaviour is in the domain files each
paragraph points at.

*Decision.* Every hosted pane that is not a live member of a brigade is watched the way
a brigade is, as a watch of one pane: the same settle, the same arming by real work,
unknown blocking, and a dialog the operator opened reading unknown. Its fire makes the
same kind of record, marks the session's row in the list (and its tile, when it is on
stage) and rings the host bell with a banner, `"<title>" went quiet`, under the
cooldown. Members stay under their brigade's watch and nowhere else, so a turn's end
rings once for a brigade, never per member. *Why a member is judged by the brigade's
membership and not by a bare presence in it:* a disband leaves the surviving Director's
pane open with its membership, and that pane is then alone. Behaviour: *A session in no
brigade* in **The quiet brigade's bell.** in "The emporium: hosted panes".

*The principle, restated.* A turn's end rings only for a pane nobody is in, once per
look, and never per brigade member. *Why the two uses that stay dropped keep
their conclusion:* a child's own idle notice cannot know where the operator is, and is
false in a brigade, where members are idle while the Director works; Codex's own
turn-complete notification would ring for every member's turn, with the operator in the
pane. banto's own record knows both, so it is the one that rings. Behaviour: **A
child's own notifications are dropped.** and **One event, one ring.**, both in "The
emporium: hosted panes".

*Suppression, exactly.* With `F4` off and the pane effectively focused (the focus on the
panes, the pane selected, banto's window focused): no ring, no mark, and the fire is
spent. With `F4` on and the pane effectively focused: the bell only, no mark, under the
cooldown. In every other case (off stage, staged alone with the focus on the list,
banto's window unfocused) the fire is recorded, marked and rung, with `F4` on or off.
"In the background" is only a name for that last case. *Intended consequence:* with
`F4` on and the operator working in a solo pane, every stretch of work rings 5-6 seconds
after it ends; those rings leave no mark, so "one ring per pane per look" does not
bound them and only the cooldown does. That is what `F4` is for. Behaviour: *Effect* in
*A session in no brigade*, and *The switch*, in **The quiet brigade's bell.**

*A background command.* For a session alone, a Claude session whose live file says
`shell` counts as quiet, not as work; inside a brigade it stays work. *Why:* the
failure to prevent is the silent stop, and a turn that ends with a dev server left
running would otherwise never ring; a brigade takes `shell` as work because its
Director can call `request_decision`, and a lone session cannot; the tile already shows
`idle · bg`. *Cost:* a background build ending may ring again, but only if the operator
looked at the pane in between, because the standing mark holds it otherwise. Codex cannot
make the distinction, because its own `working` report includes background terminals,
so a lone Codex pane with one left running is not quiet. Behaviour: *A background
command* in *A session in no brigade*.

*Other costs.* A permission wait within 3 seconds of a quiet ring is marked but silent,
with no banner, being under the cooldown. Focus is judged at the fire, so leaving a
pane within 5 seconds of a turn the operator watched end rings for it. Workers whose
Director is not hosted are watched by nobody, and neither is a brigade lost from the
store by another path, which leaves its panes in neither watch. A solo Codex pane keeps
the key of the thread it was opened on, so the mark and the banner may name the old
thread. Behaviour: *Known costs* in *A session in no brigade*.

*The BEL of a lone session off stage.* A staged pane speaks through its tile and a
member through its Director's row, and a lone session off stage has neither, so a BEL
its child rang would announce nothing: no row mark, no `waiting N`, no bell, no banner.
It speaks through its own list row, the rule the other two follow: the row gets the
waiting-colour dot and counts in `waiting N`, and the host bell rings once, with the
banner `"<title>" rang the bell`. Only a BEL is news for it, because a session that is
Waiting or a Codex pane that is `blocked` already shows on its row. Behaviour:
**Attention.** (**On stage and off.**), and *A BEL while off stage* in *A session in no
brigade*.

*Not built.* Treating a pane as seen if it was focused at any tick of the stretch. It
could only ever withhold the mark and the `F4`-off ring; with `F4` on a seen stretch
would still ring.
