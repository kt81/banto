# Decision (2026-11-15): a tile's word is busy, waiting or idle, never alive

**A tile's word is `busy`, `waiting` or `idle`, or none while nothing has been read
yet. It is never "alive", for either agent.** A hosted session waiting at its prompt
reads `idle`, whichever agent runs in it. The tile takes its idleness from the one
decision the quit question reads, and its waiting from the same sources as the
marks, the count and the bell, plus the member's own live file for the short window
before a list reload catches up. The quit question's 3-second recent-input window
does not move the word.

*Addition:* an agy Director whose report says it is idle or done while mail addressed to
it is unread reads `waiting` although its own report is not `blocked`: the one
combination in which the word says waiting and the pane is idle, because the relay
does not wake it and the operator's next line is what makes it read ("The emporium:
hosted panes", **Attention**). While its Stop hook is held open for mail the tile reads
`idle` and not `waiting`: the relay can wake it ("Waking an agy Director", auto-relay). It is a wait of the operator's to answer, so the word
and the marks take it and the quit question, which reads the pane's state, does not.

*Why:* "alive" is a word in contrast to "dead", and a tile answers whether the
session is working or idle. The list row's own word did not answer that for a
hosted Codex pane: it said "idle" when no live process was proven, and the proof
comes only from a list reload, which a pane waiting at its prompt never causes.
After a restart a Codex Worker waiting at its prompt, with its own report saying
idle, read "idle" for 59.9 s (measured from a recording), then "alive" at the first
reload, which came from an Enter in another pane. The four Claude Workers' tiles read
"alive" after the same restart.

*Rejected:* keeping "alive" for a session whose process is up. It says nothing about
working or idle, and two panes in the same state read differently by agent.

Behaviour: the strip sentences of **Layout.** (the word is one of three) and **The
title row of a tile.** in "The emporium: hosted panes"; the paragraph beginning
"This is the display of the session list" in "Activity indicator", for what the
list and `banto list` say of a hosted session; the Codex peer's state in the
`brigade_status` entry of "MCP mediation server". A background command reads `idle`
with a mark: "Decision (2026-11-15): a background command is named, not hidden".
