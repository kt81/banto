# Decision (2026-11-26): the Planner

The operator's flow, written from the code as built: he gives the Director a request;
the Director weighs its size and, for work that spans several errands and whose scope
or completion is not settled in his words, opens a Planner; he moves to the Planner's pane and works the plan out with it; when it has
come together the Director is told; the Director sends the Plan for a Goinkyo review or
does not; the work is built; the Director closes the Planner. "Come together" means one
thing: **the operator approved a saved draft with a key on the reading screen.** The
reasons are the Director's and the implementer's unless marked as his.

1. **A role, not a mode.** `BrigadeRole::Planner`, token `planner`, on Claude or Codex
   (item 14). A
   brigade has at most one Planner and at most one open Plan, and the two lifetimes are
   one: the Planner opens with its Plan and closes with it. Opening is refused with a
   reason when the caller is not the Director, when a Planner or an open Plan exists,
   and, as `consult_goinkyo` is, when the Planner's product is disabled in `agents`, its
   home cannot be resolved, or (Codex) the hook cannot be launched or is not trusted.
   Those are checks of `open_planner` only. A later launch of the open Planner (the UI
   side) refuses, with a status line, only a product that is no longer enabled in
   `agents`; otherwise it follows what any Codex member's relaunch does (for instance a
   banto path with spaces leaves the hook out, and startup warns of it). **Invariant: the Planner's member row disappears only
   inside the transaction that closes its Plan** (`close_open_plan_on`).
   `dismiss_worker` refuses a Planner, and deleting a brigade (the disband) closes the Plan
   first, as `abandoned` by the operator. Closing a brigade does not: that ends the
   processes and deletes nothing, the Planner's row and the Plan stay, and reopening the
   brigade resumes the Planner where it was. The Plan ends only by `close_planner`, by
   prefix-`x` on the Planner's tile, or by a disband. Store tests pin it.
2. **Addressing.** The Director and the Planner reach each other by `to`. Workers and
   the Goinkyo cannot reach the Planner and it cannot reach them; a broadcast never
   reaches it. The MCP descriptions of `send_to_peer` and `name_member` say so (the
   Planner cannot be named).
3. **Settings.** `[brigade] planner = "auto" | "off"`: only the Director briefing's
   Planner paragraph changes, as `goinkyo_consult` changes one paragraph; `open_planner`
   works the same at both and banto enforces neither. `[brigade] planner_prompt` is the
   operator's role text (`{brigade}` substituted). The file banto writes has two parts:
   that text, then a banto-owned paragraph that is always there (the request file's
   path with forward slashes, the first-turn rule, `write_plan` and `release_plan`,
   approval on `F5`, what `send_to_peer` is for). An empty `planner_prompt` leaves only
   that paragraph and never Claude's default prompt, which also keeps the explanation of
   banto messaging in place when the operator rewrites the text. `[brigade.claude]`
   `planner_model` / `planner_effort` / `planner_permission_mode` / `planner_tools`
   default to `opus`, `xhigh`, `auto` (the Goinkyo's) and `Read,Grep,Glob` and are passed
   through unvalidated. Model and effort go to a new Planner only at creation; permission
   mode and tools are on the command line of every launch, a resume included, so an
   edit reaches an existing Planner at its next launch.
4. **Launch.** `open_planner(title, request, known?)` writes the request file under the
   data directory first, then in one transaction creates the Plan (state `drafting`)
   and the member row; if the file cannot be written nothing is created. The next tick
   launches the row by the path the Goinkyo uses, off stage too when the Director is
   hosted. The command line, on create and on every resume: `--system-prompt-file`
   (rewritten on each launch, so an edited `planner_prompt` reaches a resumed Planner),
   `--tools <planner_tools>`, `--mcp-config` with `--strict-mcp-config`, `--no-chrome`,
   and the wake hooks' `--settings`. On create also model, effort, permission mode and
   a fixed ASCII first prompt after `--`. On resume always `--system-prompt-snapshot
   off`, since the replaced prompt is not always the last section and the "compare the
   last section" rule does not apply. A Planner never gets `--autocompact` (the
   operator ruled it Workers-only), `--disallowedTools` or `--append-system-prompt`.
5. **Measured, for the launch shape** (by worker-14 against the real `_mcp`, on haiku,
   one run per condition; not seen on the default model):
   - `--strict-mcp-config` drops the claude.ai connectors (65 tools), but not Chrome's
     20 tools or their system-prompt section; `--no-chrome` does.
   - On the first turn banto's MCP tools are not connected; from the second turn they
     are. So the Planner reads the request file with `Read` on turn one, and is told to
     say so, not to write the Plan into its answer, if the tools are still missing later.
   - A Windows backslash path in the system prompt was misread by the model, so the
     path is written with forward slashes.
   - The auto-mode classifier refused `send_to_peer` once in a session with no banto
     briefing. *Unverified:* whether `write_plan` and `send_to_peer` go through for the
     real Planner on the default text, model and permission mode `auto`.
   - `--system-prompt-file` is absent from `claude --help` on 2.1.332, but in an
     interactive session driven through `ptydrv`, with banto's real `_mcp`, `--tools`,
     `--strict-mcp-config`, `--no-chrome` and a first prompt after `--`, it started, the
     replacement prompt reached the model, and turn one read the request file with `Read`.
6. **Unasked exits and the pane.** A crash or an auto-update never closes the Plan and
   never removes the row. The Planner is relaunched like a Worker, but where the Worker
   path gives up and removes the row (nothing to resume, or a second death within the
   cooldown) the Planner keeps its row and Plan and only its pane is unstaged, as the
   Director's and Goinkyo's are; a Planner that never talked is re-created with the
   first prompt, the request file still being there. `brigade_status` shows the open
   Plan (title, state, version, age) and says when the Planner is not running.
7. **The Plan.** Tables in schema v25 (`banto.db.before-v25` is taken on the first
   open): `plans` (one row per Plan a brigade ever opened, numbered by position in its
   history; state `drafting` / `approved` / `closed`; result `completed` / `abandoned`;
   who closed it) and `plan_versions` (body, a one-line summary, kind `draft` /
   `operator_approved` / `planner_released`, times). `plans_one_open` is a partial
   unique index: the database, not the callers, keeps one open Plan per brigade, and a
   row in any state but `closed` counts as open. `consultations` gains `role`, so a
   Planner's ended session is titled `Planner: <title>` and a Goinkyo's is not; every
   earlier row is a Goinkyo's. Bounds, refused rather than cut: body 30000 characters,
   summary 200, request and `known` 20000 each, 100 versions per Plan. The body is
   Markdown in the operator's language. Storage, `read_plan` and the `plans/` export
   do not interpret it and hand it over as written; only the reading screen draws a
   subset of it (item 11). Deleted with the brigade; dismissing a Worker does not
   touch it.
8. **Tools.** `read_plan` (every member) returns the request and the version in force,
   saying whether the operator approved it or the Planner released it, and tells anyone
   but the Planner only that a newer draft awaits approval: a Worker must not build a
   draft, and the Director's context should not carry two bodies. Whether a Plan is
   approved is what `read_plan` says; a message that says so only tells the Director to
   look. A view too long for one result (the same 32,000-byte budget as a
   `check_messages` page, for the same reason: Codex cuts the middle out of a tool
   output over about 40,000 bytes, silently) comes in parts. `read_plan(part?)` takes a
   whole number from 1 and, without one, returns part 1. banto renders the view as it
   always did and cuts it at line boundaries (a line longer than a part, at a character
   boundary), so a view that fits is one part and unchanged. Every part of a longer one
   begins `[banto] Plan N, version in force V, part i of n`, with `, draft D` after the
   version for the Planner when it has a pending draft, and every part but the last ends
   `[banto] More of this Plan follows: call read_plan with part = i+1.` A `part` past n
   is an error that says n, and one that is not a whole number of 1 or more is an
   argument error. The versions are in the header because the Plan can change between
   two calls and nothing holds a reader's place: the tool description tells a reader
   whose header shows another version than the previous part's to start again from
   part 1. There is no version argument, and no cap on a Plan's size beyond the limits
   above: what the operator writes is not shaped by one product's display limit.
   `write_plan(body, summary)` (Planner) records a new draft version and never
   replaces what is in force. `release_plan` (Planner) puts the latest draft in force
   without the operator, for a Plan he already approved and only to split or reorder its
   tasks; scope and completion conditions go back to his key. `close_planner(result)`
   (Director) closes the Plan and removes the row in one transaction, archives the
   session and keeps the export; `completed` is refused when the Plan was never
   approved, when Progress has no task, when every task is marked `outside_plan`, or when
   a task without the mark is `todo`, `doing` or `blocked` (marked tasks are never
   counted, whatever their state; `abandoned` is never refused). The role is checked at call time and again inside
   each write's transaction. Prefix-`x` on the Planner's tile closes it the same way by
   the operator: `completed` if those conditions hold, otherwise `abandoned`, and the
   Director is told. A Codex Director and Codex Workers have the tools in their
   briefing's tool lists.
9. **Approval.** On the reading screen `A` (Shift; `a` does nothing) approves exactly
   the version displayed. If the Planner wrote a newer one since the screen read, the
   key refuses with a short message and the screen re-reads. The hint names the key only
   while something can be approved. The UI process writes the approval and, **in the
   same transaction**, a message to the Director, so a failed second step cannot leave a
   Plan approved and the Director never woken; `release_plan`'s notice is written the
   same way. banto's own messages have their own sender (`BANTO_SENDER`, a reserved
   word that cannot be a display name) and their own inbox frame saying this is banto's
   record, not another AI's words; nothing about one looks like it came from the Planner.
   The approval notice also tells the Director what to do next: read the Plan, copy its
   tasks into Progress under the Plan's ids, set `outside_plan` only on a task that is not
   this Plan's work, ask the Planner for an amendment for a task still open from before
   that the Plan should cover but does not name, start no work outside the Plan on its
   own initiative from now on, and a review step that depends on the operator's
   `goinkyo_consult`, which the UI process knows and passes into the same transaction.
   At `off` and `disputes` (and an empty setting) the Plan goes to the Goinkyo only if
   the operator asks; at `design` it goes, with kind `design`, if it contains a lasting
   change; at `decisions` it always goes. At every level, while a review is out nothing
   is built, and its findings go to the Planner with `send_to_peer` and to Progress, and
   those touching scope or completion conditions also go to the operator with
   `request_decision`. `release_plan`'s notice starts no review and says only that one
   already out still blocks the build. The text is delivered when it matters and costs
   the briefing nothing. A failed export is a status line and never undoes the
   approval.
10. **Export.** On approval and on close (including a close forced by a disband; closing
    a brigade closes nothing, so it writes nothing) banto writes `<data dir>/plans/<brigade>-<number>.md`,
    overwriting it: the title, the state, the body (the version in force, or the latest
    draft marked as one when none was ever approved) and, on close, the final Progress.
    It stays after a disband, in banto's own directory, never the repository.
11. **The reading screen.** `F5` gains a **Plan** section after Progress: title and
    state, the version shown and whether it is in force (by approval or by release) or a
    pending draft, then the body drawn as a subset of Markdown (below), its lines kept and
    wrapped by display width. While
    a draft newer than the version in force exists, the version in force is a short
    block above it: its header, its whole summary (wrapped, never cut: a summary is up
    to 200 characters) and one dim line saying its body is not shown while a draft
    awaits approval. The draft follows in full, marked as awaiting approval; it is what
    the approval key approves. The block goes first because the draft is hundreds of
    lines, and a block after it would be seen only by scrolling to the end; above it,
    the two summaries share the first screen. With no draft the version in force is
    shown in full. The section's data is fed as Progress's is: a Plan glance in the
    tick facts, and the body read only while the screen is open. In Progress, while a
    version is in force, the Plan's tasks come first and the tasks marked `outside_plan`
    follow under a heading "Outside the Plan", in the same line format with their states;
    with no Plan, or one still drafting, there is one list and the mark is not drawn.
    The body is drawn by a hand-written line parser in the core, not CommonMark (whose
    emphasis rules are written for English and read a Japanese `。**次の文**` as
    literal stars). It recognises: headings (one to six `#` and a space; `#tag` and
    `#123` are not), in a tone of their own per level that is not the screen's section
    titles'; list items, which keep their marker and wrap under their text, nested by
    their indent; `**strong**`, paired two by two within one line; code spans, cut out
    first, closing only at as many backticks as opened them; fenced code, only when a
    closing fence follows, not reflowed and broken by character; and tables. A span has
    one tone and never two (code inside strong is code). Everything else, a single `*`,
    `_`, an unpaired `**`, a backslash, a link, is shown as its characters. The only
    characters taken out are a heading's `#`s and the space after them, paired `**`, a
    code span's backticks, a fence's lines with their language name, and a table's
    cell `|`, delimiter row and the spaces around cells. A test over many widths and
    odd inputs (header-only and empty-celled tables and emoji with a variation
    selector among them) checks that no other character is lost and that no line is
    wider than the room unless one grapheme cluster is. The width is the one the
    screen's buffer gives: a cluster is counted whole (`U+2764 U+FE0F` is one cluster
    of two columns, where its characters add up to one), the same in wrapping, in
    code and in table cells, and the test reads it back from a buffer rather than
    from the core's own count. What a terminal draws that emoji in is the terminal's,
    and was not measured.
    A table is a header row directly followed by a delimiter row, and as many columns
    as its widest row has. Its columns are aligned by display width, narrowest first,
    each getting the lesser of its text's width and an even share of what is left. A
    cell that does not fit wraps inside its column, and a rule separates the rows once
    any does; the header is strong and the rules and gaps dim. When a column would
    get fewer than eight cells (or fewer than its own text, if that is shorter), or
    the gaps between the columns are wider than the room, the columns are dropped and
    each row is drawn as a block of `name: value` lines, wrapped under the value, for
    the cells the row has. A name no row has a cell under is said once after the
    rows, so a header alone keeps its cells; only a table of empty cells too wide for
    the room draws nothing. The work is in the cells that exist, not rows times
    columns. A `\|` does not end a cell, and keeps its backslash.
12. **The bell.** Typing in the Planner's pane does not arm the brigade's quiet bell and
    does not spend a request's next quiet point; a turn banto started in it (the first
    prompt, a relay wake) arms it as before, and so does Worker work. So when the
    operator talks to the Planner and everyone else goes quiet, the bell still rings.
    Today's code already kept the operator's input and banto's prompts as separate
    stamps (`last_given_input`, `last_prompted`); the rule reads the later of the two.
13. **Texts.** The default `planner_prompt` is written from scratch, in English whatever
    the operator speaks, and tells the Planner to answer in his language. The Director
    briefing gets a short Planner paragraph after the consultation paragraph, for every
    Director with a non-empty template, varying with `planner`. `auto` says to open a
    Planner only when both hold: the work spans several errands or commits, and what to
    build, how far or when it is done is not settled in the operator's words; it names
    what is not for a Planner (one more of a kind, a repair, a mechanical edit, an
    investigation, one errand), says the operator's word overrides either way, and asks
    for a one-line reason when a borderline case is done without one. `off` says only
    when asked. The default `planner_prompt` carries a length target: about 5,000
    characters, what the operator needs to judge the Plan and what a Worker could not
    learn from the code, and to say so before writing if it will not fit, since a brigade
    holds one open Plan and a second opens only after this one closes (a Planner told
    only "it is two Plans" could call `write_plan` twice, and the second half would
    become version 2 of the same Plan). It is a target in the default text, not a limit:
    item 8 says a Plan has no size limit, and nothing refuses a longer one. The Director
    paragraph is short on purpose: Codex keeps a hook's context over
    about 10,000 bytes as a truncated preview that can never be matched again, and the
    longest consultation level on the shipped template with nine peers is 9892 bytes
    with it, against the test's 9900. For the same reason "build only from what
    `read_plan` shows in force" is in that tool's description, not the briefing. How to
    use the Plan tools and what to send the Planner (an answer to a check it asked for,
    an amendment, a review finding, batched, never status) is in the tool descriptions
    and the approval notice. The Planner's banto-owned paragraph, which survives a rewritten
    `planner_prompt`, also says that work already under way that the request covers is a
    task of the Plan (written with the rest, saying that it began before the Plan and what
    done means; its state is Progress's and not written into the Plan; never listed as out
    of scope because someone is already doing it), that the Planner asks the operator,
    who is in its pane, when unsure whether work belongs, and that adopting work after
    approval is a new version for the operator's `A`, never `release_plan`, whose summary
    says exactly what was added. In the consultation paragraph a Plan is the exception to
    "a shape the operator has approved is settled at this level": the Planner wrote it
    and nobody reviewed it, so whether it goes to the Goinkyo before the first errand
    that builds it is said by the approval notice (item 9), per level, because the
    briefing had no room to say it per level. An existing Claude Director's recorded
    briefing differs from the new one by this paragraph, so its next resume takes the
    Director's `--system-prompt-snapshot off` path; *unverified here:* that path on a
    real resume.

*Set aside.*
- A long-lived Goinkyo, because the Goinkyo and the Planner are present at once during
  a review.
- The request in the first prompt, because it is the operator's own words, often
  Japanese, and would go on the command line; a file read on turn one carries it.
- ToolSearch for banto's tools, because it fails on the first turn against the real
  `_mcp`.
- A tool that reads the Planner's transcript, because the Plan is the source of truth.
- A generated file as the reading place, because the operator found an external viewer
  awkward; the reading screen is.

14. **A Planner on Codex (2026-11-27 decision, built 2026-11-28).** `[brigade]
    planner_agent = "inherit" | "claude" | "codex"` (default `inherit`: the Director's
    own product), a sibling of `goinkyo_agent`; a typo is a startup error.
    - **Where the product lives.** `open_planner` resolves it once and writes it on the
      Planner's member row, and the row is the authority until the Plan closes: editing
      the setting moves no open Planner, and a resume uses the row's agent. It refuses,
      as `consult_goinkyo` does (`goinkyo_launch_refusal`), when that product is not in
      `agents`, has no home, or for Codex has no launchable, trusted hook; it never
      falls back to the other product.
    - **Launch.** The Codex arm of `build_open_launch` covers Goinkyo and Planner alike,
      with `GOINKYO_CODEX_POLICY` (`-s read-only -a never`) and no Planner flags of its
      own. `[brigade.codex] planner_model` / `planner_effort` default to empty (Codex's
      own) and go to a new Planner only at creation; a model slug is checked against
      the catalog as a Worker's is. There is no tool-list key for Codex: it keeps its
      shell, web search and apps.
    - **Texts.** A Codex Planner has no `--system-prompt-file`; its role text and the
      banto-owned paragraph arrive in the `SessionStart` hook's context, composed by the
      same `compose` as every Codex briefing (no roster; `BRIEFING_LAST_SENTENCE` stays
      last), 4009 bytes on the shipped text against the 9900 test and Codex's
      ~10,000-byte limit. The request stays in its file. Codex cuts a tool's output at
      about 40,000 bytes, so the Codex paragraph says a file may not come back whole
      and must be read to the end in ranges.
    - **What read-only does not stop.** Source read on upstream `main` on 2026-11-27 (not
      the 0.172.0 tag): under `-s read-only -a never`, a non-banto MCP tool runs without
      approval only if it advertises `readOnlyHint`, or both `destructiveHint: false`
      and `openWorldHint: false`, and is denied otherwise. Separately, measured on
      0.172.0 and only three calls: `codex_tui` `create_thread` was refused, and
      `read_thread` and `codex_apps` `pets_list_pets` ran. So a Codex Planner can still
      read through read-type app tools, other Codex threads and fetched web pages.
    - **Unchanged.** The bell rule of item 12, resume, and the Codex Director's tool
      list. The ended session is archived and titled `Planner: <title>` by session id,
      as for Claude (store and `apply_consultation_titles` tests with a Codex row);
      *unverified live.*
    - *Unverified:* a real Codex Planner end to end (the hook-delivered text reaching
      the model, `write_plan` through the policy, the first prompt reading the request
      file).

*Not built.* Plan metrics (and any count of a Codex Planner's turns), a tile for the Plan, a mark on Progress that
has gone stale, and replacing the Director's own system prompt. A link from a task id to
the Plan is still the intent of the ids in the Plan's task headings, and nothing reads
them yet; the `outside_plan` mark ("Decision (2026-11-30): a task outside the Plan") is a
mark on a task, not that link.

