# Decision (2026-12-16): the Goinkyo reviews a Plan at its first draft

The Goinkyo's review of a Plan used to start after the operator approved it, so a finding
that changed the Plan's scope or completion arrived when the operator had already said yes
and the Director had to ask again. The review now starts when the Planner saves the first
draft, while the operator reads. Behaviour is in the domain files each item points at. No
schema, no table and no tool argument changed.

1. **The Plan's first draft writes a message to the Director, in the transaction that
   stores it, at `design` and `decisions` only.** The message is banto's, like the
   approval message, and carries the review step for the level. *Why only those levels:*
   at `off` and `disputes` a review waits for the operator to ask, and a message that says
   "only if the operator asks" would wake the Director over its whole context to say
   nothing; the approval message already says it. *Why the first draft only:* a later draft
   before the first approval would send the same Plan for review a second time. Behaviour:
   *The first-draft message* in "Brigade"; `write_plan` in "MCP mediation server".
2. **The Goinkyo reads a pending draft with `read_plan`.** Until now only the Planner was
   given a draft's body. The Goinkyo is given it with a line saying it is not approved and
   that a newer one may replace it. The Director and the Workers are not: a Worker must
   not build a draft. Behaviour: `read_plan` in "MCP mediation server".
3. **Findings name the version they read, and go to the Planner through the Director.**
   The Planner may write a newer draft while the review is out, and a finding about one
   draft must not be applied to another unchecked. *Why the Planner asks the operator:*
   until the operator approves, their window is the Planner's pane, so a finding that
   needs them is asked there and the Director puts no `request_decision` to them for it.
   After the approval the rule of "Decision (2026-12-16): after approval, what the
   operator decides and what the Director carries out" holds.
4. **The Director does not wait for the key.** The operator may approve at any time. The
   approval message then says a review already sent is not sent again, and that its
   findings still arrive, so they are checked against the approved version before they are
   passed on. Nothing is built until a review that was sent is answered, as before.
5. **A consultation that is already open stops the send.** The review then comes after the
   approval. The message says so and nothing else handles it: a second consultation
   cannot be opened.
6. **The briefing carries none of this.** A Codex Director's at its longest level is
   within 7 bytes of the 9,900 a test holds, and a Codex Planner's has room but does not
   need it; the words are in the first-draft message and in the result of `write_plan`.

*Unverified:* how a real Planner and Goinkyo behave with the message; the tests hold its
words, the queue and the transaction, not what an agent does with them.

*Rejected.* A message at `off` and `disputes` that says a review is available on request
(it wakes the Director for nothing), a message at every draft (a second review of the same
Plan), and the Goinkyo writing to the Planner itself (it has no way to reach the Planner,
by design).
