# Architecture decision (2026-07-20): in-place as the default action

*Status (2026-11-13): superseded — in-place resume and split-into-a-pane/tab
no longer exist; see the 2026-11-13 entry below. Kept as the record of why
they were chosen.*

**In-place resume is the default (Enter); split-into-a-pane/tab remains a
first-class alternate (`s` / `opener` config), not deprecated.** In-place
still needs no PTY emulation and no multiplexer, consistent with the
2026-07-19 decision above — it's the simplest possible case, banto's own
terminal handed straight to a direct child process. Motivated by psmux's
non-uniqueness of window/pane ids across sessions
(the psmux spike note, deleted 2026-11-13 with the code it described; it
remains in git history) making split-mode targeting inherently more
fragile than just running the session where banto already is.

