# Decision (2026-11-26): Progress, the decision's question, and the reading screen

Decisions of the operator of 2026-11-26, written from the code as built. The
reasons are the Director's and the implementer's unless marked as his. Together they move what a Director says to the
operator out of its pane: the pane had become the only record of the state of the
work, and it filled with relayed reports the operator had to scroll past to find the
line he had to act on.

1. **Progress: the state of the work, written by the Director, replaced whole.** One
   per brigade, through `update_progress(stage, tasks?)`. `stage` is one line
   of what phase the work is in (required); `tasks` are `{id, state, note?, outside_plan?}`
   in the order to show them, the state one of banto's five words (`todo`, `doing`,
   `blocked`, `done`, `dropped`), ids unique; `outside_plan` is the Director's mark that a
   task is not the open Plan's work (see "Decision (2026-11-30): a task outside the
   Plan"). Every call replaces the whole Progress: it shows the latest state,
   not a history, so a Director sends everything that still matters. *Why structured:* so
   that banto can draw a stage line and a task list without parsing prose, and so that a
   later Plan can be linked to a task by its id. Until 2026-11-30 Progress also held an
   `off_plan` list of one-line items; it was removed, and the call now refuses it.
2. **Bounds, and a refusal rather than a cut.** `stage` 80 characters (it was 200
   until the stage was given one line of the Director's tile, item 7; a stored stage
   longer than that is still read and drawn, cut by width, since the limit is on
   writes), task id 16, task note 200, at most 40 tasks, a
   decision question 4000. Counted in characters, not columns. Over a limit the call is
   refused with the field and the limit named, and nothing is written, so the Director
   writes a shorter one instead of the operator reading a sentence that stops. Control
   and invisible characters are dropped and every field but the question is folded to
   one line; the operator's language is kept as written.
3. **Stored on the brigade, and kept when a Worker leaves.** `brigade_progress` holds one
   row per brigade (schema v24, with `banto.db.before-v24` taken on the first open);
   `seq` counts the writes and the stamp is banto's clock at the write. A write that
   changes nothing is still a write, since the stamp says when the Director last looked.
   Disbanding or deleting the brigade deletes it; dismissing a Worker does not touch it.
   The write checks inside its own transaction that the caller is still the brigade's
   Director, like `Store::set_request`.
4. **`request_decision` takes an optional `question`.** This revisits item 5 of
   "Decision (2026-11-15)" ("No text: a short fixed tag only"). *His reason then:* no
   place was wide enough to read a sentence. The reading screen below is that place, so
   the text now exists, and only there: the list row and the title row keep the fixed
   `▸ decision` tag as before. The question is stored beside the open request
   (`brigades.request_question`) with the request's lifetime: set by the call, replaced
   by a second call, cleared by the operator's Enter in the Director's pane, deleted
   with the brigade; the sequence rules are unchanged. Line breaks are kept (a
   line-preserving sanitiser, `display_lines`, beside the one-line one, which is
   unchanged). Without a question the request works as it did, and the screen says the
   question is in the Director's pane.
5. **The reading screen, `F5`.** A read-only modal in the `Modal` family
   (`Modal::Reading`), drawn by `banto-tui` from the state, up to 100 columns wide with a
   two-column margin, over the list. `F5` was free: from a pane it reached the child as
   no bytes (the `F1`, `F5`..`F12` group), and now it is banto's key like `F2`..`F4`.
   *Which brigade:* from a pane, the staged one; from the list, the brigade of the
   selected row when it belongs to one (a Director's row, or a hosted member's), otherwise
   the staged one; with none, a status line (`no brigade to read: select a Director or
   stage a brigade first`) and no modal. It works for a brigade that is not staged, and
   opening it stages and resumes nobody. *Content, top to bottom:* Decision (how long ago,
   and the question; or that the question is in the Director's pane; or that no decision
   is open) and Progress (when it was last written, the stage, each task as its state
   word, id and note; or that none has been written yet. While a Plan version is in force
   the tasks marked `outside_plan` are drawn apart, under their own heading). Ages are
   told as of the moment of drawing, so they advance while the screen stays open. The
   text wraps by display width (a Japanese line breaks at half as many characters), and
   a hanging indent keeps a long note under its text, not under its state word.
   *Keys:* `Up`/`k`, `Down`/`j`, `PgUp`, `PgDn`, `Home`, `End` scroll, never past the text
   (the wrapping is computed in the core so the key handler knows where the end is);
   `Esc` closes; with a decision open, `Enter` closes the screen and goes to the
   Director's pane the way `Enter` on the Director's row does (the same
   membership resolution, so it needs that row in the list, and says so in the status
   line when it is not there); any other key does nothing, reaches no pane and swaps no
   dialog in. A refresh keeps the scroll position. Task states have their own colours
   (the waiting magenta is not one of them: it means "wants the operator" everywhere
   else).
6. **How the screen is fed.** The per-tick brigade facts carry a `ProgressGlance` (the
   write count, the stage line and its write time; the last a defaulted field, so an
   older recording still parses and reads as written long ago), next to the request's sequence number. While the screen is open the core
   emits one `Cmd` to read the bodies when it opens and again whenever the facts show
   that the request or the Progress of that brigade changed; the shell answers with an
   `Event` carrying the readings, with ages computed by the shell so that the core never
   reads a clock. While it is closed nothing is read. An answer for a brigade other than
   the one on screen is dropped, and so is a decision the operator has already answered.
   A store read error is shown on the screen with its reason; on the tick it leaves the
   brigade's Progress out for that tick without hiding the brigade from the roster.
7. **The stage is on the Director's tile, not on the list row.** The Progress `stage`
   was first drawn on the Director's row, on line two after the `▸ decision` tag, and
   was taken out again after the operator looked at it in a real sidebar: the sidebar is
   too narrow for a stage line (he found it "completely crushed"). The row is as it was,
   the tag or the cwd. The operator then approved the bottom border row of the
   Director's tile: `└─ ▸ 5m Phase 2 の実機確認待ち ───┘`, drawn by
   `banto_tui::strip::render_stage_line` after the tile's title row, which it never
   touches. It is a chip: one space of padding each side and all of it on the named
   `DarkGray` background, with the marker and the age (`humanize_age_compact`) in `Gray`
   on it and the stage in the normal text colour; the rest of the row is the border, and
   one cell of it separates the left corner from the chip. *Why the background and the
   cell (the operator's live checks, 2026-11-26):* on the Director's bottom border,
   right under a busy Claude statusline, the bare line read as part of that statusline;
   with the background but flush against the corner it still stood out, and its `▸`
   fell in the column of the `⏵⏵` that opens the statusline's own line above. Two cells
   of margin were tried and were more than wanted. A long stage also turns the chip into
   a band across the row (a Director's ~40 Japanese characters did), so the tool
   description asks for a few words naming the phase and the detail in the tasks; the
   80-character limit is unchanged. The age is the
   write time the tick carries (`ProgressGlance::updated_at_ms`) against the same clock
   the frame's list age column uses, so the core reads none. The stage is cut by display
   width with a `…`, by grapheme; the chip, padding included, is at most the tile's
   width less eleven (two corners, the cell after the left one, eight of line), so
   at least eight cells of line stay before the right corner. The tile is the one whose
   member token is the Director's, wherever it stands in the stack; a Worker's tile never carries it. Nothing is drawn when the brigade has no
   Progress or when the tile is under three rows high.
8. **A quieter Director, by text only.** The default Director briefing says that in its
   own pane the Director writes answers to what the operator asked there and decision
   requests, and that a Worker's report, what it did next and the state of the work go to
   Progress, when state changes and not on every report; a turn banto started is not the
   operator speaking, and when it leaves nothing for him it ends after `update_progress`,
   or with no call at all. The same change reaches the consultation paragraph (it said to
   tell the operator in one line), the preface a Director reads on `check_messages`
   (conditional: "if banto started this turn and not the operator"), and the result of
   `update_progress`. `RELAY_NUDGE_LINE` is unchanged, since Workers read it too, and an
   operator's own `director_prompt` is never edited. A Codex Director is told about
   `update_progress` with the other Director-only tools.

*Not built.* A link from a task id to a Plan (the `outside_plan` mark of "Decision
(2026-11-30): a task outside the Plan" is a mark on a task, still not a link), and a mark on lines changed since the screen
was last closed. The Planner role and the Plan, which were also listed here, are
"Decision (2026-11-26): the Planner". The screen's sections and the facts' sequence number
are kept easy to extend.

