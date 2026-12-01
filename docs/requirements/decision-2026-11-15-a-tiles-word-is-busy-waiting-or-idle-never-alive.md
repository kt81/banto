# Decision (2026-11-15): a tile's word is busy, waiting or idle, never alive

The operator's decision, 2026-11-15, in his words: "alive" is a word in contrast to
"dead"; what he wants from a tile is whether the session is working or idle, so the
words converge on "idle" — a hosted session waiting at its prompt reads "idle"
whichever agent it is.

*The incident.* After a restart the four Claude Workers' tiles read "alive" and the
Codex Worker's tile, open and waiting at its prompt with its own report saying idle,
read "idle" (there meaning "no live process proven") for about a minute and then
"alive" when an unrelated list reload happened. Measured from a recording: the title
flipped 59.9 s after the spawn, at the first reload after the operator's Enter in
another pane. The Codex liveness check (of its logs database) runs only on a list
reload, and an idle Codex pane causes none.

*What the code does.* The word of a hosted pane's title row is `waiting`, `busy`,
`idle` or nothing, from a word-only decision (`EmporiumState::pane_word`): waiting
from the existing waiting sources or from the member's live file having said
`waiting` in the latest relay tick (found in review: a hosted Claude Worker whose
row was last loaded as live read busy until the next reload; for that short window
the tile can say waiting before the mark appears), else the single idle decision the
quit question reads, with nothing read yet showing no word and the quit question's
3-second recent-input window not moving it ("The emporium: hosted panes", the strip
and title paragraph). The marks, the count, the bell and the relay still read the
older decision (`displayed_activity`) and are unchanged; the code comment on
`pane_word` gives the reason they are kept apart (a renamed pane whose row has not
arrived is unknown to them, which keeps an announced wait from ringing twice). In
the session list, a row whose session is hosted here but whose own files prove no
live process is shown as live (`App::set_hosted_ids`): a busy or waiting activity
stands, ending the pane gives the row its own state back, a reload does not lose it,
and the rows of sessions not hosted here are unchanged. `banto list` keeps "alive"
for a live process, and `brigade_status` for a Codex peer now reads the rollout's
last turn marker (its words are under `brigade_status()`). A background command
(`shell`) is a not-idle reading that this decision drew busy on a tile and the next
entry draws idle with a mark.

