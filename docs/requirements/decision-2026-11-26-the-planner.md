# Decision (2026-11-26): the Planner

A request whose scope or completion the operator's words leave unsettled is worked out
with the operator before anyone builds, in a pane of its own and not in the Director's:
the Director weighs a request's size and, for work that spans several errands, opens a
Planner; the operator works the Plan out with it; when it has come together the
Director is told, sends the Plan for a Goinkyo review or does not, the work is built,
and the Director closes the Planner. "Come together" means one thing: **the operator
approved a saved draft with a key on the reading screen.** Behaviour is in the domain
files each item points at.

1. **A role, not a mode.** The Planner is a member role with a token of its own, on
   Claude or Codex (item 14). A brigade has at most one Planner and at most one open
   Plan, and the two lifetimes are one: the Planner opens with its Plan and closes with
   it. **Invariant: the Planner's member row disappears only together with its Plan.**
   The Plan ends by `close_planner`, by prefix-`x` on the Planner's tile, or by a
   disband, and closing a brigade closes nothing: it ends the processes, and opening
   the brigade again resumes the Planner where it was. *Rejected:* a long-lived
   Goinkyo in this seat, because the Goinkyo and the Planner are present at once
   during a review. Behaviour: **The Planner.** in "Brigade".
2. **Addressing.** The Director and the Planner reach each other by `to`. Workers and
   the Goinkyo cannot reach the Planner and it cannot reach them; a broadcast never
   reaches it, and it cannot be named. *Why:* each message wakes the Planner over its
   whole context, and its conversation is with the operator. Behaviour: **The
   Planner.**; the `send_to_peer` and `name_member` entries of "MCP mediation server".
3. **Settings.** `[brigade] planner = "auto" | "off"` changes only the Planner
   paragraph of the Director's briefing, as `goinkyo_consult` changes one paragraph;
   `open_planner` works the same at both and banto enforces neither. `planner_prompt`
   is the operator's role text, and banto always adds a paragraph of its own after it.
   *Why:* an empty or rewritten text then keeps the explanation of banto messaging. The
   Claude model, effort, permission mode and tool list have settings of their own, and
   model and effort reach a new Planner only. Behaviour: **The Planner's settings.**
4. **Launch.** The request goes to the Planner in a file the Planner reads on its first
   turn. *Rejected:* the request in the first prompt, because it is the operator's own
   words, often Japanese, and would go on the command line; and ToolSearch for banto's
   tools, because it fails on the first turn against the real `_mcp`. The system
   prompt is rewritten on every launch, so an edited `planner_prompt` reaches a resumed
   Planner, and a resume passes `--system-prompt-snapshot off` to it (as it has done to
   every resumed member since 2026-12-02). A
   Planner is not given the compaction window, which only Workers get. Behaviour:
   **A Planner's launch.**
5. **Measured, for the launch shape** (against the real `_mcp`, on haiku, one run per
   condition; not seen on the default model; by 2026-11-26): the claude.ai connectors and Chrome's
   tools are kept out; banto's tools are not connected on the first turn, so the request
   is read with `Read` there; a backslash path in the system prompt was misread, so
   paths are written with forward slashes; `--system-prompt-file`, absent from
   `claude --help` on 2.1.332, works in an interactive session. *Unverified:* that
   `write_plan` and `send_to_peer` go through for the real Planner on the default text,
   model and permission mode `auto`. Behaviour: **A Planner's launch.**, *Why the Claude
   shape*.
6. **Unasked exits and the pane.** A crash or an auto-update never closes the Plan and
   never removes the row. *Why:* the Plan is the operator's conversation worked out, and
   an unrequested exit must not end it. Where a Worker's path would give up and
   remove the member, the Planner keeps its row and Plan and only its tile goes, as the
   Director's and the Goinkyo's do. `brigade_status` shows the open Plan and says when
   the Planner is not running. Behaviour: **A Planner that ends on its own.**; the
   `brigade_status` entry of "MCP mediation server".
7. **The Plan.** One open Plan per brigade, kept by the store and not by its callers.
   Bounds are refused rather than cut. *Why:* the Planner writes a shorter one, where
   cutting would leave the operator approving text that stops. The body is Markdown in
   the operator's language; storage, `read_plan` and the export hand it over as written,
   and only the reading screen draws a subset of it (item 11). Behaviour: **The Plan.**
   in "Brigade".
8. **Tools.** `read_plan` is every member's, and tells anyone but the Planner and the
   Goinkyo only that a newer draft awaits approval (the Goinkyo was added by "Decision
   (2026-12-16): the Goinkyo reviews a Plan at its first draft"). *Why:* a Worker must not
   build a draft, and the Director's context should not carry two bodies. Whether a Plan is approved is what
   `read_plan` says; a message that says so only tells the Director to look. A view too
   long for one result comes in parts of the same budget as a `check_messages` page, and
   there is no version argument and no cap on a Plan's size beyond the bounds of item
   7, because what the operator writes is not shaped by one product's display limit.
   `write_plan` never replaces what is in force. `release_plan` serves a Plan the operator
   already approved, without the key, for what "Decision (2026-12-16): after approval, what
   the operator decides and what the Director carries out" lets it carry. `close_planner`
   closes the Plan and removes the row in one step; `completed` is refused when the Plan was
   never approved or its tasks are not done, and prefix-`x` on the Planner's tile closes it
   the same way for the operator. A Codex Director, Planner and Workers have the tools in
   their briefing's tool lists. Behaviour: the `open_planner`, `read_plan`, `write_plan`,
   `release_plan` and `close_planner` entries of "MCP mediation server"; **The
   Planner.** and **The Plan.** in "Brigade"; **Codex has no equivalent flag.**
9. **Approval.** `A` on the reading screen approves exactly the version displayed. The
   approval and a message to the Director are written in one transaction. *Why:* a
   failed second step cannot leave a Plan approved and the Director never woken;
   `release_plan`'s notice is written the same way. banto's own messages come from a
   sender of their own, in a frame saying this is banto's record, so that nothing about
   one looks like it came from the Planner. The approval message tells the Director what
   to do next, including who decides what after approval and a review step that depends on
   `goinkyo_consult`; the text is
   delivered when it matters and costs the briefing nothing. Behaviour: **The Plan.**,
   *Approval* and *Release*; **What a Planner and its Director are told.**, *The
   approval message*; **The Plan section.** in "The emporium: hosted panes".
10. **Export.** On approval and on close banto writes the Plan to a file in its own
    data directory. *Why:* a Plan outlives the brigade it was made for, and never lands
    in the repository. Behaviour: **The Plan.**, *Export*.
11. **The reading screen.** The `F5` screen gains a Plan section after Progress. *Why
    the version in force is a short block above a pending draft:* the draft is hundreds
    of lines, and a block after it would be seen only by scrolling to the end; above it
    the two summaries share the first screen. *Why a subset of Markdown and not
    CommonMark:* its emphasis rules are written for English and read a Japanese
    `。**次の文**` as literal stars. *Rejected:* a generated file as the reading place,
    because an external viewer is awkward and the reading screen is where the operator
    already reads. Behaviour: **The Plan section.** in "The emporium: hosted panes".
12. **The bell.** Typing in the Planner's pane does not arm the brigade's quiet bell and
    does not spend a request's next quiet point; a turn banto started in it arms it as
    before, and so does Worker work. *Why:* when the operator talks to the Planner and
    everyone else goes quiet, the bell must still ring. Behaviour: *The Planner's pane
    is the exception* in **The quiet brigade's bell.**, and *A decision request*, both
    in "The emporium: hosted panes".
13. **Texts.** The default `planner_prompt` is in English whatever the operator
    speaks, and tells the Planner to answer in the operator's language. The Director's
    Planner paragraph is short on purpose: Codex keeps a hook's context over about
    10,000 bytes as a truncated preview that can never be matched again, and a test
    holds the longest briefing under 9,900. For the same reason how to use the Plan
    tools and what to send the Planner is in the tool descriptions and the approval
    message, and "build only from what `read_plan` shows in force" is in that tool's
    description. The default prompt sets no length for the Plan beyond a one-screen
    section for the operator at its head, and nothing refuses a longer Plan under the
    bounds of item 7 ("Decision (2026-12-16): after approval, what the operator
    decides and what the Director carries out", item 5, says why there is no length).
    In the consultation paragraph a Plan is the exception to "a shape the operator has
    approved is settled at this level", because the Planner wrote it and nobody
    reviewed it; the first-draft message or the approval message says per level
    whether it goes to the Goinkyo. Behaviour: **What a Planner and its Director are told.**

*Set aside.* A tool that reads the Planner's transcript, because the Plan is the source
of truth.

14. **A Planner on Codex (2026-11-27).** `[brigade] planner_agent = "inherit" | "claude"
    | "codex"` is a sibling of `goinkyo_agent`. `open_planner` resolves the product once
    and the Planner's row keeps it until the Plan closes, so editing the setting moves
    no open Planner. A product that is refused is never replaced by the other. A Codex
    Planner runs under the Goinkyo's read-only policy and takes its role text through
    the hook, because Codex has no system-prompt file. What that policy does not stop is
    measured and written down. *Unverified:* a real Codex Planner end to end, and the
    archived session's title live. Behaviour: **The Planner's settings.**; **A
    Planner's launch.**, *Codex* and *What read-only does not stop on Codex*; **The
    Planner.**, *Opening*, *Ending*. *Addendum (2026-12-19, macOS 2026-12-20):* `planner_agent`
    also takes `"agy"`, run on Windows, macOS and Linux (`AgySupport.planner`); `inherit` follows an
    agy Director there and stays Claude elsewhere. Behaviour and what was run: "The `agents`
    setting", "agy as a Goinkyo and a Planner (Windows, macOS, Linux)".

*Not built.* Plan metrics (and any count of a Codex Planner's turns), a tile for the
Plan, a mark on Progress that has gone stale, and replacing the Director's own system
prompt. A link from a task id to the Plan is the intent of the ids in the Plan's task
headings, and nothing reads them; the `outside_plan` mark ("Decision (2026-11-30): a
task outside the Plan") is a mark on a task, not that link.
