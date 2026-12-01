# Decision (2026-11-14): start-up is not work

For 10 s after a member's process started (`PROCESS_START_GRACE`), a not-idle
reading does not arm the quiet watch through the "sampled idle before" rule. Being
given work (the operator's key or paste, banto's own nudge, or a first prompt given
when the process spawned) arms at any
age; work still going when the grace ends arms at the first reading past it; a
relaunch under the same key gets a new grace, and on `Spawned` the stamps of work
given to the previous process under that key (the operator's keys and pastes,
banto's own nudges and first prompts) are dropped, so work given to a process that was
replaced never counts for the new one, including when both fall in the same
event-loop drain; a rename keeps the
process's start; the Director is covered like any member; a pane with no recorded
start has no grace to wait out.

*What was measured.* On the operator's trial the bell rang 9.4 s after a restart
with nothing asked of anyone (bell log: `quiet_focused`, a quiet fire with the
Director's pane focused and the "bell always" switch on); a replay of the same run's
recording reproduced it to the millisecond. The Codex Worker's pane read idle on the
shell's first sample at 1.05 s, reported `working` by itself at 2.06 s and `idle` 75
ms later, and that report was taken for work. In another recorded run the same
report lasted 2.34-2.97 s and fell between samples, so nothing armed: the bell rang
only when a sample landed inside the window. The start-up reports ended 1.4 and 2.0
s after the spawn in those two runs and the Claude panes settled within about 3.5 s;
10 s is a margin, not a derived value. *Unexplained:* one earlier ring at a resume.
That run had no bell log, and a replay of its recording shows no ring near the
resume.

