# An agy Director's hold through a quiet Brigade (2026-12-20)

The runs behind "The Brigade going quiet does not end it" and "Esc and Ctrl+C in a
waiting Director" in `docs/requirements/auto-relay.md`. Every run was the real agy
1.6.1 in banto's pane on a GitHub-hosted runner (macOS and Windows), talking to a
stand-in model on the loopback with a dummy key, from short-lived measurement branches
that were not merged. The scenario code lived only on those branches.

## Before the change: the quiet ended the hold

Runs 50561848554 and 50562686661, banto at main 24c2bbe.

- After the Planner's report had been read and every member was held, the Director's
  hold ended 5.65 to 6 s into the quiet, by the quiet rule.
- The operator then approved the Plan on F5. The approval notice went into the
  Director's mail and its tile said `waiting`, but no model request came from the
  Director in the 32 to 35 s that were watched. It read the notice when a line was
  typed in its pane.
- Ctrl+C at the ordinary prompt: the second press exited agy. In a wait: the first
  press ended the wait, the third exited agy. No press cleared a typed draft. The
  Director exiting closed its Brigade.

## After the change: the hold stays

Run 50565620899, banto with the change (355235b) plus a log of every hook firing of
the Director (event, `executionNum`, the answer). Each scenario ran on both systems;
the figures are Windows / macOS.

1. **Mail after the quiet wakes the Director.** Planner, Worker and Director all held;
   the Director's hold did not end in the 60 s watched after that. The operator's `A`
   on F5 approved the Plan, and the Director's model request came 2.1 / 2.2 s later
   (`wake_issued` 1 to 2), a `check_messages` whose answer carried the approval notice.
   Nothing was typed.
2. **The quiet still rings, once.** With the keys on a Worker, banto's bell log had one
   `quiet_recorded` ring for the Brigade, 3.8 / 4.1 s after every member was seen held,
   with the Director's hold standing before and after it, and no other quiet ring in
   the 60 s.
3. **A line typed into a later wait runs as a new turn.** The Director was woken three
   times by a Worker's mail; each time the hook answered `continue` at `Stop` with
   `executionNum` 0, 1 and 2. In the fourth wait (`executionNum` 3) a line was typed and
   Enter pressed: the hook answered `{}`, and the line's model request followed 108 /
   67 ms after that answer, made the call the line asked for, and the Director's next
   turn ended in a new hold.
4. **A long hold.** The Director held in a quiet Brigade (it and the Worker idle, the
   keys on the Worker) for 3900 s. Its hold stood the whole time, and its `Stop` hook
   ran for 3906 / 3907 s before it answered `continue` with the mail a line typed into
   the Worker then sent; the Director's model request came 4.0 / 4.6 s after that line
   was typed, and it read the mail. No quiet bell rang in this run: the Director's
   turn before the wait lasted 125 / 62 ms (PreInvocation to `Stop`), and the quiet
   rule rings only after it has seen a member working since its last ring, which no
   sample did here (read from the code, not logged). Before the change a settle
   ended the Director's hold whether or not the bell was due (read from main
   24c2bbe's code; this scenario was not run on it).
5. **One Ctrl+C in a wait.** The Director held, the Worker's turn kept open by the stub.
   One Ctrl+C: the Director's tile read `agy · idle · no turn` 263 / 275 ms later, and
   banto ended the hold in the store within 0.8 / 1.1 s. On Windows the hook then
   answered `{}`; on macOS it wrote no line at all, so it did not run to its end there.
   Mail from the Worker came 139 s later: the tile read `agy · waiting · no turn`, and
   there was no wake and no model request from the Director in the 30 s watched. A line
   typed then made the Director read the mail.
