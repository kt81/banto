# Decision (2026-11-14): start-up is not work

**For 10 seconds after a member's process starts, a not-idle reading does not arm
the quiet watch** through the "sampled idle before" rule. Being given work arms at
any age (the operator's key or paste, banto's own nudge, or the first prompt given
when the process spawned), and work still going when the grace ends arms at the
first reading past it. *Why:* a process reports not idle for a moment while it
starts up, with nothing asked of anyone, and taking that for work rang the bell
after a restart. Behaviour, with what a relaunch, a rename, the Director and a
pane with no recorded start do: the *Armed by real work* bullet of **The quiet
brigade's bell**.

*What was measured.* In a recorded run the bell rang 9.4 s after a restart with
nothing asked of anyone: a quiet fire with the Director's pane focused and the
"bell always" switch on. A replay of the same recording reproduced it to the
millisecond. The Codex Worker's pane read idle on banto's first sample at 1.05 s,
reported `working` by itself at 2.06 s and `idle` 75 ms later, and that report was
taken for work. In another recorded run the same report lasted 2.34-2.97 s and fell
between samples, so nothing armed: the bell rang only when a sample landed inside the
window. The start-up reports ended 1.4 and 2.0 s after the spawn in those two runs
and the Claude panes settled within about 3.5 s; 10 s is a margin, not a derived
value.

*Unexplained:* one earlier ring at a resume. That run had no bell log, and a replay
of its recording shows no ring near the resume.

## Start-up is not a wait either (2026-12-12, agy's `auth`)

**For the same 10 seconds, an agy pane's `blocked` with `kind=auth` is read as
nothing reported yet.** Past them it is read as said: a pane that is still blocked
for `auth` shows as waiting and rings once. *Why:* agy 1.5.28 on macOS says
`blocked kind=auth` first at every start, and `idle` once it has checked its
sign-in, so a pane that was never asked anything showed as waiting, counted, marked
and rang for the time between. Only the `auth` of agy: a `permission` or a question
is a real wait at any age, and Codex was not measured to say it.

The rule is the same clock and the same constant, with the same four answers: per
process, a relaunch starts it over, a key rename keeps what is left of it, and a
pane with no recorded start has none. The pane is held as `starting_up` from its
spawn, and a tick takes it out when `process_started` is 10 s old, so that what a
pane shows stays a function of the state ("Armed by real work" says the rest of the
clock).

*What was measured.* 22 starts, every one with `blocked kind=auth` first, at +0.125
to +0.467 s, and a read of the pty of its own for `idle` after it: 48-50 ms later in
19, 15 ms in one, 1.5 s and 2.5 s in two, the slowest +2.716 s after launch. A grace
of 2 s would have rung for the slowest two; 10 s is the one this decision already had.
No start was signed out, and **what a signed-out agy reports was not measured**: the
reading past the grace is there for it, and costs one line of a tick.

*Not decided:* a `blocked` for `auth` in the middle of a session that lasts a moment
(not seen), and a Codex that says it at its start (not seen).
