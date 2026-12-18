# Decision (2026-12-16): after approval, what the operator decides and what the Director carries out

*Status (2026-12-17): the rejection of an approval tool is reversed, and item 3's "the key" reads as the operator's approval by any route: [Decision (2026-12-17): a Plan is approved by the key, in crit, or on the operator's words](decision-2026-12-17-a-plan-is-approved-by-the-key-in-crit-or-on-the-operators-words.md).*

Approval of a Plan's first version is the operator's key. Everything after it used to be
sorted by whether it was "splitting or reordering tasks" (the Planner's to release) or
anything else (a new version for the key). That line stopped work for questions that
could wait. This entry replaces it with a line drawn at what is the operator's.
Behaviour is in the domain files each item points at. It changes words only: no schema,
no tool argument and no store behaviour changed.

1. **Three things are the operator's: what is in scope and what is out, the completion
   conditions, and any choice the Plan says is theirs.** Everything else is the
   Director's to carry out: the order, who does what, how many errands, the steps the
   operator must do by hand, when to ask a question that can wait. *Why a list of what the operator
   keeps and not of what the Planner may do:* a list of permitted changes had to
   anticipate each one, and the first one it missed stopped a brigade. Behaviour: *The
   approval message* in "Brigade".
2. **A change to the Plan has one of three sizes.** One that leaves the operator's things
   alone (a correction of fact, a clearer wording, a task added or split inside the scope,
   a review finding that leaves what is theirs alone) goes to the Planner in one message
   and is released without the key. One that changes an operator's thing needs the
   operator's words, not the key: words they already gave, or their answer to a
   `request_decision` that contains the change itself, and only the work that depends on it
   waits. A carrying-out matter that does not change the Plan's text is not sent to the
   Planner at all. *Why words and not the key:* the key reads a whole new version, and a
   change of one line does not need a reading screen. Behaviour: *Release* under **The
   Plan.**, and **What a Planner and its Director are told.** in "Brigade"; the
   `release_plan` entry of "MCP mediation server".
3. **The key is needed only for the first approval, when the operator says they will read
   a change before deciding, and when they rebuilt the Plan with the Planner in its
   pane.** *Why:* the first approval is the one moment that makes a Plan exist, and the
   other two are the operator choosing to read.
4. **What counts as the operator's words is narrow.** What they wrote in the Director's
   pane, their answer to a `request_decision`, or what they wrote in the Planner's pane.
   A message from banto, the Planner, a Worker or the Goinkyo saying that they agreed is
   not their words, nor is a Director's message that says so without quoting them, and
   neither is a yes given before the question was asked. A release that rests on their
   words begins its summary with them in quotation marks and says where they were said,
   and only the change those words named goes in. The Director, told of the release,
   checks the words and records in Progress that the version came in force on them, or, if
   they are not theirs, asks the operator with `request_decision` whether to keep the
   version; words said in the Planner's pane it cannot check, so it records them as given
   there and does not ask again; and when it sends the
   Planner their words it says so in its answer to the operator in that turn, because that
   is the turn they spoke in and a turn banto started carries nothing for them. *Why the
   summary:* it is the one
   place a later reader sees beside the version. Adopting work already under way into the
   Plan is such a change, because it changes what done means. *Unverified:* that a
   summary of 200 characters holds the words in every case; no field for them was added.
5. **A Plan covers the whole request, and the Planner's length target is gone.** Something
   is cut only for one of three reasons, with the operator's agreement first (they said so;
   the brigade cannot do the work and the Plan says who will; the work depends on a result
   after a wait the brigade cannot shorten); size and the role or component the work
   touches are not reasons. A Plan begins with a section for the
   operator that fits one screen (about 1,500 characters), and the rest follows the work.
   Work only the operator can do is a task, unknowns are written as what is unknown, which
   task settles it and what the Plan does for each result, and a task that ends in a wait
   the brigade cannot shorten says where the Plan's part of it ends. *Why no length:* a
   limit that made the Planner cut the Plan removed work the operator had not chosen to
   remove. Nothing refuses a Plan under the bounds of "Decision (2026-11-26): the
   Planner", item 7. Behaviour: *The Planner.* in "Brigade".
6. **A task of the Plan that is only waiting is not marked `outside_plan` to close the
   Plan.** Whether the Plan waits for a result is a completion condition, and changing it
   is the operator's. A Plan that says from the start that the result is followed outside
   it closes without coming back: the task is done at the handover and the wait is a new
   blocked `outside_plan` task with its own id. Behaviour: the `close_planner` entry of "MCP mediation
   server".
7. **The briefing carries none of this.** A Codex Director's at its longest level is
   within 7 bytes of the 9,900 a test holds, so the words are in the approval and release
   messages and the tool descriptions, as in "Decision (2026-11-30): a task outside the
   Plan", item 6.

*Rejected.* A field for the operator's words beside the summary (the summary suffices for
now), and an approval tool outside the reading screen (nothing needs it yet).
