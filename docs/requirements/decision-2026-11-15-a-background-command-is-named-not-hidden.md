# Decision (2026-11-15): a background command is named, not hidden

Written from the code as it is in the working tree of 2026-11-15 (HEAD plus an
uncommitted change, still under review). A Claude session whose live file says
`shell` (the turn has ended, a background command of the session still runs; "Data
sources") was drawn busy by every surface until this change. Two decisions met on
it: item 8 of the first decision of 2026-11-13 made it show busy, so that a command
left running is never overlooked, and the tile decision above says a tile answers
whether the session is working or idle, where "the turn has ended" is idle. *His
words, translated, where there are any:* on the mark, `bg` is fine, "I understand
it"; on keeping the quiet watch as it is, "since the Director can now actively tell
me it is waiting (`request_decision`), the times I want to sense that the brigade
has gone quiet have become relatively fewer". *Not his words:* the choice of `idle`
over `busy` for the tile's word is read off the two decisions above, and no reason
of his for it is recorded here.

1. **A tile says `idle · bg`.** The mark `bg` follows the word, in grey, and sheds
   with it (`Claude · idle · bg`, then without the agent as `idle · bg`, then
   nothing); it never appears
   or disappears without the word, and with a Director's decision tag the pairing
   holds (`idle · bg · ▸ decision`).
2. **The quit question still counts the pane, and says why.** Each counted pane is
   named with its reason: `Esc again to quit — 2 not idle: a (unknown), b (busy)`;
   only background commands: `Esc again to quit — 2 in background: x, y`; both:
   `Esc again to quit — 2 not idle, 1 in background: a (unknown), b (busy), c (bg)`.
   A pane that took input in the last 3 seconds is counted as not idle, and no pane
   is counted twice. The reason words are `unknown`, `input` (the operator's key or
   paste), `nudged` (a relay wake or banto's first prompt given when the process
   spawned), `busy`
   and, apart, `bg`.
3. **`brigade_status` says what it is.** A shell peer prints as `idle (background
   command running)`; a Codex peer prints `busy (turn in progress)` or `idle (turn
   ended; background work not visible)` from its rollout, or `running` or `not
   running` (see `brigade_status()`).
4. **Unchanged.** The list row is still busy (the green dot) and so is `banto
   list`'s tag; the marks, counts and bells; the quiet watch and a request's
   spending of it, which treat `shell` as they treat busy; a shell member is still
   nudgeable; and Codex, which has no such value.

*What the code does.* The quit question's fact gains a value,
`Quiescence::Background`, beside idle, not idle and unknown; it is a kind of not
idle, and every reader that asks whether ending the session loses something asks
`Quiescence::is_working`, so the quit count and the brigade watch hold it exactly as
they hold not idle. It is decided where the live file is read (`claude_quiescence`):
`shell` is background only when it is the whole reason the session is not idle, so a
`shell` entry beside a busy one, any waiting one (a dialog included) or an
unrecognised status is not idle, beside a live idle entry it is background, and a
dead entry says nothing, in whatever order the entries come. A Codex pane's own
report and the rollout never produce it. The tile's word is still
`EmporiumState::pane_word` (background reads idle, a waiting row or live file
outranks it), and the mark is `EmporiumState::pane_background`, true only where
`pane_word` says idle and the sample says background, so waiting never carries it.
The quit count (`EmporiumState::quit_counts`) keeps two numbers from one pass over
the hosted panes. A recording made before this change holds `shell` as not idle and
replays as that, so it cannot show the mark or the new prompt; the new value is
written into recordings made from here on.

*Not measured.* All of it is read from the code and its tests; no observation of it
on a running pane is recorded here (the status `shell` itself was measured on
2026-11-13, "Data sources"). The widths at which the title row sheds are in the
tests, not here.

