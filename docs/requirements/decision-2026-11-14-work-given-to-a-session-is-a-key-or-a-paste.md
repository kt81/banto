# Decision (2026-11-14): work given to a session is a key or a paste, not every event forwarded to it

Work given to a session is a key forwarded to the pane (one that encodes to no
bytes included, and the prefix sent through literally) or a paste. No mouse event
is work given: a press, release, drag or wheel turn is excluded. The quit
question's recent-input window and the quiet watch read `last_given_input`.
Forwarded input does not hold a relay wake.

*The incidents, in order.* (a) The operator reads a pane's history with the mouse
wheel. Having scrolled the Director's pane, he clicked the list and pressed Esc, and
banto asked "1 session(s) not idle" for three seconds with nobody working. The same
over-broad notion let a wheel notch over a freshly resumed pane count as work given,
so that process's first not-idle reading armed the quiet watch: established by a
test at the engine level. Whether that is what rang the bell he heard after a
restart is not established: what a resumed pane reports at start is unmeasured. (b)
The first fix kept a button press as work given, and he then got the same question
every time he clicked into the Director's pane and back to the list: a click is how
he moves into a pane and out of it, not an instruction to the agent. So no mouse
event counts.

