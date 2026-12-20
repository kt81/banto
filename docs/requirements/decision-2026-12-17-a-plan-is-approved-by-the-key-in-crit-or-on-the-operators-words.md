# Decision (2026-12-17): a Plan is approved by the key, in crit, or on the operator's words

A Plan version is put in force by the operator's approval, which has three routes: the
key (`A`) on the reading screen, which needs the operator at banto's own window; crit,
for a Plan read in another tool; and the Director, for an operator who has no key, over
Remote Control. Each version records which route it came by. Behaviour is in the domain
files each item points at.

1. **There are three routes, and the stored version says which.** The key; crit, when
   `[brigade] plan_reviewer` names it (its configuration and flow are in "The emporium:
   hosted panes", **The Plan section.**); and the Director, through the new `approve_plan`
   tool, quoting the operator's words. The kind stays `operator_approved` on all three:
   what the version is does not depend on how it came to be in force, and everything that
   reads the kind (the release rule, `release_plan`, the export) keeps reading it.
   Schema 29 adds `plan_versions.approved_via` (`key`, `crit`, `director`; a row approved
   before it is `key`, the only route there was) and `approved_words` (the Director's
   route only). The route is shown in the version-in-force line of `read_plan`, the head
   of the export and the F5 Plan section, and the Director's approval message from banto
   says it too; the key's message is word for word what it was. Behaviour: *Approval.*
   under **The Plan.** in "Brigade".
2. **`approve_plan(number, version, words)` is the Director's, and `words` is required.**
   `number` and `version` are what the Director read, so that an approval is of one
   version of one Plan and never of whatever is newest when the call lands; a newer draft
   answers "Stale" as `A` does. `words` is the operator's text as it stands, refused when
   empty and refused (not cut) over 500 characters, because a quotation that was cut is
   not what they said. The description tells the Director what counts as the operator's
   words (their text in the Director's pane, over Remote Control included, and their answer
   to `request_decision`) and what does not (another member saying they agreed, a yes given
   before this version existed); that is the narrow reading of "Decision (2026-12-16):
   after approval, what the operator decides and what the Director carries out", item 4,
   now applied to the first approval too. The Director reads the draft it is to approve
   with `read_plan(pending: true)`, which gives it, and nobody else, the newest draft whole
   under a head that says it is not approved and is not to be worked from or passed to a
   Worker. Behaviour: the `approve_plan` and `read_plan` entries of "MCP mediation server".
3. **banto records the Director's report and does not check it.** It checks what the store
   knows: that the caller is this brigade's Director, that the Plan is open with that
   number, that the version is the newest draft, and that `words` is not empty or too long.
   It does not check that the operator wrote them. *Why:* Plans were never enforced. The
   Director could always start the work without one, so a Plan bounds a brigade only as far
   as the Director follows it, and a check of the words would stop only a Director that is
   honest and mistaken, which is the one case the description already addresses. Measured
   (n=2, Claude 2.1.351): the operator sent a Director two lines over Remote Control, and
   both are in its transcript as the operator's own. One sent in the middle of a turn is a
   `type: attachment` record, a `queued_command` whose `attachment.origin.kind` is
   `human`; one sent when the Director was idle is a `type: user` record whose
   `origin.kind` is `human` and `promptSource` is `queued`. Both keep `entrypoint: cli`,
   so no line shows that it came over Remote Control. A check of the words against the
   transcript can therefore be added later; it would pass for a Remote Control line
   as for a typed one. *Why it is not added now:* it would almost always pass, and it
   needs banto to know, for each harness, which record is the operator's typing, which is
   more of a harness's format than banto's other transcript reading. So the words are kept
   and shown, and the operator can see on the reading screen which route a version came by
   and what was said to put it in force.
4. **The words are stored on the approval and nowhere else.** The 2026-12-16 entry
   rejected a field for the operator's words beside a release's summary, because a summary
   of 200 characters carries them. An approval has no summary of its own, so the reason does
   not carry over and the words get their column; the rejection still stands for releases.
5. **Approval in crit is a button in a tool banto does not run.** The operator approves in
   crit's page and banto reads the result. crit's Finish endpoint (`POST /api/finish`)
   has no authentication: it checks only that the Host is loopback and `Sec-Fetch-Site`.
   The port is written in plain text in crit's session file under its state directory, so
   any process of the same user on the machine can approve a review that is waiting, an
   agent in one of banto's panes included. The operator knows this and accepted it. banto's side of it has limits, which are accepted too:
   - banto does not delete a Plan's files in crit.
   - When another process closes the Plan and banto holds no Director for it, banto notices
     at the next glance of its tick or when it exits, not before.
   - A banto that is killed or crashes leaves its daemons running and does not know them
     afterwards, and no ear is on them: a Finish given in such a daemon is heard by nobody,
     because crit drops an event no subscriber waits for. `o` on the same Plan starts a
     client in the daemon in its directory, and `crit stop` run by hand in that directory
     stops it. A banto that exits normally stops its client, daemon and listener, so the
     first `o` after a restart opens a new tab at round 1.
   - `crit stop` with no argument works only from the working directory the Plan's review
     was started in; from any other it answers "no running daemon" (measured with crit
     0.25.1, once, on a plan review).
   - Stopping a waiting client with `crit stop` ends it with exit 0, `approved: false` on
     stderr and `crit daemon shut down before review was finished.` on stdout (measured with
     crit 0.25.1 on Windows, three times). That is the verdict line of a rejection, so banto
     believes a rejection only once the daemon itself has answered (a status that says `running` proves nothing: it says so for the first 0.08 s after a stop).
   - A review is named `banto-<tag>-<brigade>-<number>`, the tag from the resolved path of
     the Plan's directory, because crit keeps a plan's review under its slug in one place
     for every data directory. A data directory deleted and made again at the same path
     meets the old one's review.
6. **`A` on the reading screen is unchanged, and the routes are not ranked.** The first to put a version in force wins, and a second
   attempt on the same version is "nothing to approve" and changes no column.
7. **(2026-12-20) A newer draft is followed by banto in the tab that is open, never in a
   new one.** The operator's expectation, quoted by the Director, is crit's own: a new version
   shows in the tab they have. banto does this only where the page is waiting for the agent
   (the listener is the ear, the comments are read), starts `crit plan --no-open` in the
   daemon that lives, and leaves a round that waits for a Finish as it is, because moving a
   page under a reader loses the form they are writing in. Rejected: moving it in both cases
   (loses the form), stopping the daemon first (a new tab), a delay to batch drafts (the
   Planner writes one draft at a time; nothing measured asks for it). Accepted costs and
   their numbers are in the emporium document, "Following a newer draft" and its known
   limits; the guard against an approval within 2 seconds of a round is the one thing that
   can turn a real approval into a refusal.

*The briefing.* The new tool's name costs 28 bytes in the Codex Director's briefing, which a
test holds under 9,900. The longest briefing is 4 bytes under it, so the next tool added
there must cut wording or move one out.

*What replaces what.* "Rejected: an approval tool outside the reading screen (nothing needs
it yet)" in the 2026-12-16 entry no longer holds: the operator's Remote Control session
needs it. Item 3 of that entry, "the key is needed only for the first approval…", reads
now as the operator's approval: the key, crit, or the Director reporting their words.
Nothing else in that entry changes.

*What would change this.* If a version is found approved on words the operator did not say,
a check of the Director's transcript for Claude Directors is added then, with that incident
as its reason. A standing approval (the operator says once that the Director may approve
what the Planner writes) would be a separate feature, and it would change item 4 of the
2026-12-16 entry, which keeps the narrow reading of words; it is not built.

*Unverified.* That the transcript records above hold for other Claude versions and for
Codex, which was not measured. That a Director quotes the operator's words and does not
paraphrase them: the description asks for them as written and the 500-character limit is
a ceiling, not a measure. How often a Director approves with `approve_plan` while the
operator is at the screen, where the key would have done, is not counted.
