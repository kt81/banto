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
