# Decision (2026-11-14): work given to a session is a key or a paste, not every event forwarded to it

**Work given to a session is a key forwarded to the pane or a paste, and nothing
else.** A key counts even if it encodes to no bytes, and so does the prefix sent
through literally. A key banto withholds is one it takes, so it is not work given: the
suspend key where a pane could not be resumed (**The suspend key**, in the emporium's
keys). No mouse event is work given: a press, a release, a drag or a
wheel turn is excluded, though all of them are still forwarded to the child. The
quit question's recent-input window and the quiet watch's arming both count this
notion, beside banto's own prompts and wakes. Forwarded input does not hold a relay
wake.

*Why:* the operator reads a pane's history with the mouse wheel, and clicks into a
pane and back to the list to move around. Neither is an instruction to the agent.
Counted as work, a wheel turn made the quit question answer "1 session(s) not idle"
for three seconds with nobody working, and a wheel notch over a freshly resumed pane
could arm the quiet watch from that process's first not-idle reading. A button press
is not work given either: every click into the Director's pane and back to the list
would bring the same question.

Behaviour: the *Recent input* bullet of **Is it idle? (the quit question)**, and the
*Armed by real work* bullet of **The quiet brigade's bell**. What a wake is held for
is in "Auto-relay".
