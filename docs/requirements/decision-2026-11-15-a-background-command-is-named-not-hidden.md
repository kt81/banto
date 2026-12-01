# Decision (2026-11-15): a background command is named, not hidden

A Claude session whose live file says `shell` (the turn has ended, a background
command of the session still runs; "Data sources") sits between two decisions. The
list shows it busy, so that a command left running is never overlooked (item 8 of
"Decision (2026-11-13): quitting asks about what could be lost; a quiet brigade
rings"). A tile says whether the session is working or idle, and a turn that has
ended is idle ("Decision (2026-11-15): a tile's word is busy, waiting or idle, never
alive"). banto keeps the command named on each surface instead of hiding it behind
either word.

1. **A tile says `idle · bg`.** The mark `bg` follows the word, in grey, and goes
   with it; it never appears or disappears without the word. *Why:* the word follows
   the second decision and the mark keeps the first. Behaviour: the `bg`
   sentences of **The title row of a tile.**, and the strip sentences of **Layout.**
2. **The quit question still counts the pane, and says why.** The prompt names each
   counted pane with its reason, and `bg` is a reason of its own, apart from the
   others. *Why:* ending the session would end the command. Behaviour: **Is it idle?
   (the quit question).**, its Claude Code bullet and the paragraph that follows the
   bullets.
3. **`brigade_status` says what it is.** A `shell` peer prints as `idle (background
   command running)`. *Why:* the bare word told a Director nothing, and `idle` alone
   would say nothing is running. Behaviour: the `brigade_status()` entry of "MCP
   mediation server", and the last paragraph of "Activity indicator".
4. **Every other surface keeps its reading of `shell`.** The list row is busy (the green dot)
   and so is `banto list`'s tag; the marks, the counts and the bells; the quiet watch
   and a Director request's spending of it, which treat `shell` as they treat busy; a
   `shell` member is still nudgeable; and Codex has no such value. *Why the quiet
   watch stays as it is:* a Director can say it is waiting with
   `request_decision`, so the occasions on which the operator needs to sense that the
   brigade has gone quiet are fewer. Behaviour: "Activity indicator"; the
   *A background command* bullet of **The quiet brigade's bell.**

*Not measured.* All of it is read from the code and its tests; no observation of it on
a running pane is recorded (the status `shell` itself was measured on 2026-11-13,
"Data sources").
