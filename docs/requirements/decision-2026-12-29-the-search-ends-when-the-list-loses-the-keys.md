# Decision (2026-12-29): the search ends when the list loses the keys

**The search belongs to the list, has one state (its box), and ends when the list
loses the keys.** No filter outlives the box, and Enter opens the selected hit at
once. Behaviour is in "The emporium: hosted panes" (**The search box.**).

*Why:* opening a hit needed Enter twice, and the first left a filter the screen did
not show, in which Esc was the quit key. The box also kept taking keys after the
focus had gone to a pane.

*Set aside:*

- A filter kept on with no box, for acting on several hits. Assumed not needed:
  `banto archive` covers bulk work. If it is wanted, the title has to show it as long
  as it is on, and it has to be reached by its own key.
- Keeping the query for a return to the list.

**The matching is left as it is.** Measured on 2026-12-29: at the ordinary reveal
level (27 rows) the wanted row was in the first 3 for every query taken from its
title. With archived rows shown (397 rows) equal titles and equal scores bury it,
and other nucleo settings did not help.
