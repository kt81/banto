# Decision (2026-12-06): a crowded stack becomes a bench

**One view keeps the Director beside the stack; collapsed members become rows in a
scrollable bench below the open tiles.** The behaviour belongs in "The emporium:
hosted panes"; this entry records the decision, its reasons and the alternatives.

*Why:* a brigade can grow while it works. Four rows per collapsed tile leave too
little room to read an open pane, and a stack taller than the terminal leaves members
unreachable. A bench keeps names and states reachable while leaving room to read a
Worker, Goinkyo or Planner. There is no member-count switch or display limit.

**What was decided.**

1. **One view at every size.** The Director stays on the left and the stack on the
   right. Dragging, ordering, collapsing, opening, solo and saved layout preferences
   remain. Collapsed members, including those collapsed by solo, occupy one row each
   in a framed bench below the open tiles. Its title is `bench (N)`; N is the member
   count. Rows show a plain name, the list row's age, product and state, and `[S]` /
   `[+]`. Waiting colours the name, state and buttons. A selected row is one reversed band,
   waiting-coloured when waiting; a dragged row takes priority in yellow. Age is
   from the list row's last write, not a pane's output; open tile titles have no age.
   As room runs out the product, age, then state disappear, and the name stays. Age
   reserves at least three columns when fitting. Without collapsed members there is
   no bench. Without open tiles its frame takes the column's full height, and that
   column has a preferred width of 44 columns by default, capped at the ordinary stack
   width. A saved width other than the old default of 36 stays as chosen; the old
   default was stored as NULL and now reads as 44. Prefix+`=` resets the preference to 44. The former received and sent message rows (`←` and `→`) are no longer
   shown anywhere on screen.
2. **Space for the bench and open tiles.** Let the stack have height H, with c
   collapsed members and k open tiles. If H is at least c + 2 + 12k, the bench
   shows all c rows plus its two border rows, and the open tiles share the rest by
   weight; with no open tiles the frame fills the column instead. Otherwise the bench
   scrolls: it takes H − 12k rows, at least five rows
   including its borders and three members, or c + 2 when c is less than three. Open
   tiles share the remainder by weight and may have less than 12 rows. Their existing
   four-row minimum and equal division when space is too short remain. At extremely
   small heights the bench frame can take all rows, leaving an open tile at zero height:
   it is not drawn or clickable, though it may retain focus. The values 12 and 5 may change after
   checking on a real terminal.
3. **Scrolling and hidden members.** The wheel over the bench moves its window;
   members outside it are neither drawn nor clickable. The position is not saved and
   is discarded when the brigade closes. It moves automatically only to follow the
   selection or to bring an out-of-range position back within bounds after a count or
   height change. The top and bottom borders show the number hidden on each side and,
   in the waiting colour, the number among them that are waiting. Clicking an
   indicator scrolls to the next waiting member on that side, or one window in that
   direction when none there is waiting. On the top edge, fit title plus full indicator,
   full indicator alone, short indicator alone, then nothing, without cutting text.
4. **Bench focus.** Focus can be on the session list, the bench or a pane. The bench
   has one selection per brigade, initially the first member; selection and scroll
   position follow member tokens and are not saved. A cyan frame and a single reversed row
   mark bench focus and selection. No key is sent to an agent while the bench has
   focus, including Prefix+Prefix and Prefix+`b`.

   | Key on the bench | Action |
   |---|---|
   | `j` / `k`, Up / Down, PageUp / PageDown, Home / End | Move the selection; the window follows. |
   | `m` | Open the selection and keep bench focus if members remain; otherwise focus the pane. |
   | Enter | Open the selection and focus its pane. |
   | `z` | Solo the selection. |
   | `x` | Close or dismiss the selection with the existing confirmation. |
   | Shift+Up / Shift+Down | Move the selection one place within the bench. |

   The table's letter keys and Shift+Up / Shift+Down do the same with Prefix, on the
   selected member. Prefix+arrows move between places from any focus: the bench is one
   place, with the last open tile above it and the Director to its left. Director right
   reaches the first open tile, or the bench when none is open. Prefix+`o` or Tab
   cycles list → Director → open tiles → bench. Clicking a bench row selects it and
   focuses the bench; clicking the title or empty frame focuses it. On entry, the
   window stays put and selection moves to its nearest edge if outside it; boundary drags, indicators and buttons take precedence; its buttons and name dragging remain available. `q` and
   Esc do nothing on the bench; F2 returns to the list, and F5 reads the displayed brigade. F3 cycles Director → open tiles → bench →
   Director; from the list it keeps list focus and skips the bench. `M` and `=`
   work only with Prefix, including on the bench. A wheel over an open tile is handled
   as when the list has focus. At the ends, a bench move is refused with a reason.
5. **Keep focus and selection valid.** If the bench disappears while focused, focus
   moves to the focused pane, or to the list if there is none. This also applies when
   opening the last member, restoring all, dismissing or removing members, or ending
   solo removes the bench. When the selected member leaves the bench, selection
   moves to the next member below, or to the one above if there is none below. Wheel
   scrolling while focused pulls the selection into the visible window. Hidden waiting counts and
   indicator clicks use the same attention set as tile colouring. On Windows, a burst
   of two or more character, Enter or Tab events within 25 ms is discarded as a paste;
   unmodified `j` and `k` bypass the guard, and a single character or a slower burst
   cannot be distinguished from typing.
6. **Opening from the bench during solo.** Opening with `m`, Enter or `[+]`, or bringing a collapsed pane forward from the
   list, ends solo and leaves only the soloed member and the newly opened member open. The rest
   stay collapsed, and their saved open/closed state becomes collapsed. Other ways of
   ending solo retain their existing restoration rule.
7. **Numbers and order.** Prefix+`1`–`9` counts open panes only: 1 is the Director,
   followed by the open tiles from the top. It does not address bench members. Dragging and
   Shift+Up / Shift+Down reorder within the bench or within the open tiles only. One
   order is saved, and a move exchanges only positions occupied by that side, so it
   leaves the other side's members in their own positions. Dragging does not scroll
   the bench window.

*Rejected:*

- **Switch between two views with the crowding.** The screen would rearrange at the
  threshold and layout features would need two implementations.
- **Keep four-row collapsed tiles while they fit.** The two message rows would vanish
  together as the brigade grows, and appearance would depend on terminal height; the
  message rows were not being read in practice.
- **Always show every member in one list and one reading pane.** Two or three Workers
  could no longer be kept open beside one another.
- **Sort waiting members first or scroll to them automatically.** Order and position
  should change when the operator moves them, not when a member's state changes.
- **Limit the number of open tiles.** That would let banto override open and closed
  choices.
- **Give the bench no minimum height.** Opening tiles would make it disappear.
- **Restore every member's saved open/closed state when opening during solo.** Many
  previously open members could open at once.
- **Number bench rows before open tiles.** Eight or more collapsed members would make
  open tiles unreachable by prefix number.

- **Put the bench above the open tiles, or size a bench-only frame to its rows.**
  The lower bench keeps open panes above it; a full-height frame holds empty space.
- **Draw names as tabs or mark selection with `▸`.** Plain names and a full-row band
  make the selected member easier to follow.
- **Accept `M` and `=` without Prefix.** They remain prefix commands everywhere.
- **Put age to the right of the state word.** Its changing width would move the word.
- **Keep the default width at 36, or omit the product.** The wider default has room
  for age, product and state together.
- **Reverse each selected cell in its own colour.** That produces several colour bands
  rather than one continuous selection.

*Not covered:* multiple columns or a grid for comparing Workers; grouping Workers
created by the same call (until real work shows a need); dragging the boundary between
bench and open tiles; a key for the next waiting member (the indicator click is to be
tried first); showing message text, profile names or models in bench rows; changes to
the default `max_workers`, the database schema, or the list.

*Changes:* item 10 of "Decision (2026-11-13): quitting asks about what could be lost;
a quiet brigade rings" specified four-row collapsed tiles, and item 5 of "Decision
(2026-11-14): an off-stage brigade speaks through its Director's row" described their
message rows. Those display decisions are replaced here. Opening from the bench during
solo is an exception to restoring the previous open/closed state when solo ends.
