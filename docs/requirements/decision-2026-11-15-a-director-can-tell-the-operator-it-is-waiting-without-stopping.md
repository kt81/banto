# Decision (2026-11-15): a Director can tell the operator it is waiting, without stopping

Decisions of the operator, settled over 2026-11-13 to 2026-11-15, written from the
code as it is in the working tree of 2026-11-15 (still under review): a Director can
tell the operator that it is waiting on a decision only he can make, and carry on.
The reasons marked as his are the ones he gave; the rest are the Director's or the
implementer's.

1. **An MCP tool, `request_decision()`, Director-only, that does not block.** It is
   not an ask, and its result does not claim anyone was notified. *His reason:*
   stopping to ask is what the agent's own question picker is for, and a Director
   that is `waiting` cannot be nudged, so a request must not make it wait.
2. **Two lifetimes.** *His reason:* the mark and the bell mean "not looked yet" and
   the tag means "not answered yet". The mark ends when the operator reaches the
   Director's pane; the tag stays until he answers.
3. **The tag is cleared by Enter, not by any key.** *His reason:* a keystroke in a
   draft he was already typing would otherwise erase a request he had not read.
4. **The switch is a config key, `[brigade] request_attention` (default on), and F4
   stays two-state.** *His reason:* with F4 off and the operator in the Director's
   pane a request does not ring, the same rule as the quiet bell. With the key off a
   request is the tag only.
5. **No text: a short fixed tag only (`▸ decision`).** *His decision, after trying
   the first design:* the behaviour was right in all three situations (in the
   Director's pane, elsewhere in the brigade, the brigade off stage), but neither
   the title row nor the list row is wide enough to read a sentence; the real
   question is on the Director's own screen; and a place wide enough for the full
   text would need list space set aside for it, or scrolling, which he judged not
   worth it. *History:* the first design took one line of up to 200 characters, made
   safe by banto (control and format characters dropped, whitespace folded, cut on a
   cluster boundary), stored on the brigade, carried in the tick and drawn on the
   Director's list row and title row; it was tried and dropped for those reasons,
   with its sanitising, its caps and the text it carried. *Revisited 2026-11-26:* a
   place wide enough now exists, the reading screen, and the question is stored and
   drawn there and nowhere else; the list row and the title row still carry the fixed
   tag only ("Decision (2026-11-26)").
6. **The default Director briefing's second point:** when the operator alone can
   decide and work stops on it, write the question in your own output first and then
   call `request_decision` with that same text as `question`; the list shows only that
   you are waiting, and the call does not block. (Until 2026-11-26 it said to write
   the question in the pane and that the tool "shows the operator that you are
   waiting, not the question".) An operator's own `director_prompt` is not touched.

*What the code does.* The tool records that the brigade is waiting on the operator's
decision. Its one optional parameter, `question`, was added on 2026-11-26 ("Decision
(2026-11-26)"); the Director also writes the question in its own pane, where the
operator answers, and the tool's description and result say so. A caller that still
sends `text` (an agent briefed by an older prompt) has it ignored, and `question` is
the only text of the Director's that this path stores; it is never carried in the
tick and is drawn only on the reading screen. It resolves the caller by the
store's live membership (a Worker or a Goinkyo gets a tool error; outside a brigade,
or in a disbanded one, the usual refusal), and `Store::set_request` re-checks inside
its own transaction that the caller's token is still the brigade's Director, and
writes nothing otherwise. The store keeps it on the brigade: `brigades.request_text`
holds the constant `open` while a request is open and NULL otherwise, `request_seq`
counts requests (so a second call is a new request though nothing in the row
differs), `request_at_ms` stamps the time, it needed no migration when it landed
(v24 later added `request_question` beside it), and an open
request is "not NULL", so a hand-edited value cannot fail the read;
`Store::clear_request` clears only while the sequence is still the one answered, so
a newer request is never wiped, and the sequence stays. It reaches the core in the
per-tick brigade facts as its sequence number alone (`BrigadeNameFacts::request`, a
defaulted field, so an older recording still parses, and a recorded Tick holds no
request question; the Progress stage line is the one other Director-written text it
carries, "Decision (2026-11-26)"); a store read error leaves the brigade out of that tick's
facts and the core keeps what it had. The open state is adopted at every tick. A
request is *new* only when its sequence is above the highest the core acted on; a
request that already stood when this run first saw a brigade is silent: the first
tick that visits it seeds that number without effect, so a stored request is drawn
again after a restart (on its Director's list row even for a brigade nothing hosts
yet) and neither rings nor marks. A brigade formed in this run has seen nothing, so
a request stored before the first tick that visits it is new and marks and rings
under the usual rules (found by the Codex reviewer and confirmed by a test: the tag
showed but nothing rang or was marked). A second request is new again and rings
again; the same sequence seen again does nothing; a sequence at or below the one the
operator answered is not brought back by a late or failed clear.

A new request with `request_attention` on and the Director hosted spends the
brigade's next quiet point: the next moment every hosted member has been idle for
the settle time passes in silence (no ring, no record, no mark), whether or not a
fire was due, and after it the watch works as before. The spending survives the
not-idle readings of the stretch in progress and banto's own nudges, and ends early
when the operator sends a key or a paste (the Enter that answers included) into a
pane of that brigade: from then on the stretch is his and its end rings. A second
request spends again; a Director that is not hosted spends nothing, so no spending
is left to eat a later, unrelated quiet. The spending goes with the quiet watch:
when no Director pane of the brigade is hosted (its process ended and it was not yet
reopened) nothing stays spent, so a reopened Director's first stretch of work is
announced as usual (found by a reviewer's probe: a request, the Director's pane
exiting, a reopen, and the quiet after the reopened Director's work was swallowed);
a Worker's relaunch leaves the Director hosted and keeps the spending. It is the
quiet point that is spent and not the watch's armed flag, because a Director calls
the tool in the middle of a turn and its own not-idle readings re-armed the watch in
the same tick (found by both reviewers and reproduced: the brigade rang twice,
`request` and then `quiet_focused` 8 s later). The request then does what a quiet
fire does under its own bell cause (`request`): with the operator effectively
focused on that Director's pane there is no mark and the bell rings only if F4 is
on; anywhere else the brigade is recorded (the Director's row marked, staged or off
stage), and the bell rings whatever the operator is doing elsewhere. It is one
record per brigade: a quiet fire while a request's mark is still unlooked at does
not ring again, and one after the mark is looked at rings as usual while the tag
stays. The mark counts in `waiting N` like a quiet fire's; the tag alone, once the
mark is gone, does not. With the key off, a request is the tag only: no record, no
mark, no bell, and no quiet point is spent. There is no rate limit beyond the bell
cooldown.

The tag is drawn on the Director's list row whenever its brigade has an open
request, on stage or off, and also on the Director's tile title row while the
brigade is staged ("The title row of a tile" for the layout). The operator's remark
on the trial was that showing it on the list off stage but not on stage was
inconsistent; the Director's reasoning, not his: the list is the overview of every
brigade and what a row says should not depend on which brigade is staged, and "a
pane on stage speaks only through its own tile" is about marks and the `waiting N`
count, which the tag is not, so showing it on the row and on the tile double-counts
nothing. It stays, even while the Director's pane is focused, until the operator
sends Enter into that pane: the key that submits what was typed, which reaches the
child as a carriage return. Another key, a paste, any mouse event, a focus change,
Shift+Enter, Alt+Enter, Ctrl+J, an Enter into another pane, and relay wakes do not clear it.
Clearing removes the tag from the
core and issues the conditional store clear. Disbanding drops all of it with the
brigade's row. There is no collapsed-body rule: a collapsed Director cannot exist
today.

*Evidence (bell log, 2026-11-15, the operator's trial).* One `request` ring per call
in each of the three situations, and no quiet ring after the Director's turn; after
the operator's answering Enter, the end of the Director's next stretch rang as a
quiet fire.

*Not about requests (settled later).* Texts banto did not write used to carry an
unbounded run of combining marks through every helper that cuts or cleans a line,
since a zero-width character costs no column and so neither a width test nor a
budget stopped it. The cap is one function, `banto_core::display_text::cap_zero_width_runs`,
and it cuts every run of zero-width characters to eight (`MAX_ZERO_WIDTH_RUN`),
whether or not the text needed shortening. Real text stacks two or three; the cap
only removes what is not text. It is applied by the core's `display_safe` (and so
`display_name`: a brigade's or a member's name, a session title, the first line of a
message the store strip shows) and `shorten_to_columns` (the quit question's names,
the brigade name in a status, the nudge's prompt), and by the tui's
`truncate_to_width` and `truncate_to_width_leading` (the list's titles and paths,
dialog text), which call the core's function because the dependency runs from the
tui to the core. A line that reaches the screen by a route that uses none of these
is not covered; the routes were not all enumerated. A string cut in the middle of a
cluster, from the left, can still begin with marks whose letter was cut off.

