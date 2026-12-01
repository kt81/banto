# Decision (2026-11-27): a session outside any brigade that goes quiet rings and marks too

The operator's words, on a session that was open and went to the background and
stopped without a sound: "開いた状態でバックグラウンドに回ったセッションが静かに停止するのは
セッションマルチプレクサとして失格です。ここはBrigade同様にBELL ALWAYS設定を尊重しつつ
「静かになった」ベルとバナーは対応すべき". And, on the focused case: "BELL
ALWAYSを尊重して…ペイン上にフォーカスがあってもベルがなります" (*Bell always honoured:
it rings with the focus on the pane.*)

*What was missing.* Until now the only turn's end that rang was a brigade's, through
its Director. A hosted session that was in no brigade, Claude or Codex, finished its
turn and said nothing unless it was waiting on a prompt or had rung BEL.

*Decision.* Every hosted pane that is not a live member of a brigade is watched the
way a brigade is, as a watch of one pane: the same 5-second settle
(`BRIGADE_QUIET_SETTLE`), the same arming by real work, unknown blocking, a dialog
the operator opened reading unknown, judged at the end of the tick. Its fire makes
the same kind of record, marks the session's row in the list (and its tile, when it
is on stage) and rings the host bell with a banner, `"<title>" went quiet`, under
the 3-second cooldown. Details are under "The quiet brigade's bell", *A session in
no brigade*. *Live member* means banto's own membership maps name a brigade for the
pane and that brigade is not being disbanded, the test the Director's pane is found
by; a bare presence in those maps would not do, because a disband leaves the
surviving Director's pane open with them. Members stay under their brigade's watch
and nowhere else, so a turn's end rings once for a brigade, never per member.

*The principle, restated.* A turn's end rings only for a pane nobody is in, once
until it is looked at, and never per brigade member. *Why the two uses that stay
dropped keep their conclusion* ("A child's own notifications are dropped",
"Codex's session files carry no Waiting state"): the child's own idle notice cannot
know where the operator is, and is false in a brigade, where members are idle while
the Director works; Codex's `agent-turn-complete` would ring for every member's
turn, with the operator in the pane. banto's own record knows both, so it is the one
that rings.

*Suppression, exactly.* With `F4` off and the pane effectively focused (the focus on
the panes, the pane selected, banto's window focused: `effective_focused_pane`): no
ring, no mark, and the fire is spent. With `F4` on and the pane effectively focused:
`pane_quiet_focused`, the bell only, no mark, under the cooldown. In every other case
(off stage, staged alone with the focus on the list, banto's window unfocused) the
fire is recorded, marked and rung (`pane_quiet_recorded`), with `F4` on or off.
"In the background" is only a name for that last case. *Intended consequence:* with
`F4` on and the operator working in a solo pane, every stretch of work rings 5-6
seconds after it ends. Those rings leave no mark, so "one ring per pane per look"
does not bound them; only the 3-second cooldown does. That is what `F4` is for, and
what he asked for. *A refinement that may be built later and is not built:* treat the
pane as seen if it was focused at any tick of the stretch. It may only ever withhold
the mark and the `F4`-off ring; with `F4` on a seen stretch still rings.

*A background command, decided by the operator.* For a session alone, a Claude
session whose live file says `shell` counts as quiet, not as work; inside a brigade
it stays work, as written below. *Why:* the failure he named is the silent stop, and
a turn that ends with a dev server left running would otherwise never ring; a brigade
takes `shell` as work because its Director can call `request_decision`, and a lone
session cannot; the tile already shows `idle · bg`. *Cost:* a background build
ending may ring again, but only if he looked at the pane in between, since the
standing mark holds it otherwise. It is one branch (`solo_reading`) and flips in one
line. Codex cannot make the distinction, since its own `working` report includes
background terminals, so a lone Codex pane with one left running is not quiet.

*Other costs.* A permission wait within 3 seconds of a quiet ring is
marked but silent, with no banner, being under the cooldown. Focus is judged at the
fire, so leaving a pane within 5 seconds of a turn the operator watched end rings for
it. Workers whose Director is not hosted are watched by nobody, and neither is a
brigade lost from the store by another path, which leaves its panes in neither
watch. A solo Codex pane keeps the key of the thread it was opened on ("Codex data
sources", *Not covered*), so the mark and the banner may name the old thread.

*The BEL of a lone session off stage (a gap, now closed).* A BEL a lone session's
child rang while it was off stage was latched and announced by nothing: no row mark,
no `waiting N`, no bell, no banner, because a staged pane speaks through its tile and
a member through its Director's row, and this pane had neither. The operator's words:
"BELの件も直してください" (*fix the BEL too*). It now speaks through its own list
row, the rule the other two follow ("Attention", *On stage and off*): the row gets the
waiting-colour dot and counts in `waiting N`, and the host bell rings once, with the
banner `"<title>" rang the bell` (cause `off_stage_pane_bell`). Staging the pane
moves the mark to its tile with no second ring; a second BEL under the latch is
silent; the latch ends, as any BEL latch does, when the pane is effectively focused,
and with its pane. Only a BEL is news for it: a lone session that is Waiting, or a
Codex pane that is `blocked`, already shows on its row, and the list's own edge rings
for it. A disband leaves the surviving Director's pane open as a lone one, so its BEL
speaks through its own row too, and for the moment a disband is in flight its Workers
read the same way.

