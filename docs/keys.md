# Keys

[README](../README.md) · [日本語](keys.ja.md)

`q`/`Esc` quits at once when every hosted session is known to be idle, or none is
hosted. Otherwise it asks first, naming each session it counts and why in the status
bar, and a second `q`/`Esc` within 3 seconds quits, since quitting ends every hosted
process. Each session is then closed in turn and given up to 5 seconds to finish.

| Key | Action |
|---|---|
| `j`/`k`, arrows, `PgUp`/`PgDn`, `Home`/`End` | Move selection |
| `Enter` / double-click | Open the session in a pane (switch to it if it is already open); on a Director, stage its whole brigade |
| `n` / `/` | New session (pick or type a cwd) / search (fuzzy, title + cwd). In the search box, Enter opens the selected hit and Esc ends the search with it selected |
| `p` / `d` / `g` / `D` | Pin / archive (soft-hide) / join group / restore the selected archived session |
| `Tab` / `a` | Toggle grouped view (Pinned / groups / Ungrouped) / cycle what the list reveals: ordinary sessions → also hidden ones (agent-run) → also archived ones |
| `B` / `b` | Appoint Director + auto-spawn Workers (on a Director: disband) / spawn one more Worker into the staged brigade |
| `x` | End what the selected row runs (confirm). On a Director: close its brigade: every process of the brigade ends, nothing is deleted, and Enter on the Director's row brings it all back. On a single session with an open pane: end its process. It never dismisses a Worker; use `Ctrl+B x` on that Worker's tile |
| `F2` / `F3` / `F4` | Move focus between the list and the panes (from the bench, back to the list) / cycle the Director, open tiles and bench (from the list, cycle open panes and keep list focus) / ring the bell even while the pane that went quiet is focused, a Director's or a lone session's (toggle) |
| `F5` | Read a brigade's open decision, Progress and Plan on a read-only screen (`A` approves the Plan's draft on screen; `o` reads it in crit when `plan_reviewer = "crit"`), from the list (the selected row's brigade, else the staged one) or from a pane or the bench (the staged one). Arrows, `j`/`k`, `PgUp`/`PgDn`, `Home`/`End` scroll; `Esc` closes it; with a decision open, `Enter` closes it and goes to the Director's pane. Opening the screen starts and resumes nothing |
| `Ctrl+B` … | tmux-style prefix (configurable), from the list, bench or a pane: focus, tile order, collapse, solo, jump to pane N. Numbers 1–9 count only open panes, Director first and then open tiles from the top. While it is armed, the status bar shows the full binding table |
| … `x` | dismiss the focused Worker/Goinkyo (or the selected bench member) from its brigade (confirm; it leaves for good, and its session is archived, not deleted); on a Director or a single session, the same as `x` on the list |

Collapsed members appear as one row each in the scrollable bench below the open
stack tiles. Click a row to select it and focus the bench, or use `Ctrl+B o` / Tab
to cycle through the list, Director, open tiles and bench. On the bench:

| Key | Action |
|---|---|
| `j`/`k`, arrows, `PgUp`/`PgDn`, `Home`/`End` | Move the selection |
| `m` / `Enter` | Open the selected member and stay on the bench / open it and focus its pane |
| `z` / `x` | Solo / dismiss the selected member (with confirmation) |
| Shift+Up / Shift+Down | Move the selected member within the bench |

The letter keys and Shift+Up / Shift+Down also work after the prefix. Prefix+`M`
opens all members and Prefix+`=` resets sizes; without the prefix they do nothing. If opening the
last member removes the bench, focus moves to a pane. Scroll the bench with the wheel;
its border shows how many members are hidden and how many need attention. Click an
indicator to reach the nearest hidden member needing attention, or scroll a page.

In a pane, `Ctrl+J` is the newline that works in every terminal. `Shift+Enter` works where the terminal reports the Shift, and not where it sends a bare CR for it; on macOS and Linux banto asks every terminal to report it (xterm's modifyOtherKeys level 1), which is what makes it work in iTerm2, and asks Windows Terminal (under WSL) through the kitty keyboard protocol. Over ssh, or in another terminal that speaks that protocol, set [`[keys] kitty_keyboard`](configuration.md) to `"on"`. Asked that way, a keypad's `,` types `.`, and Ctrl with a non-ASCII key (Ctrl+C on a Russian layout) types the character; `kitty_keyboard = "off"` is the way out, without that `Shift+Enter`. `Alt+Enter` (`Option+Enter` on macOS) is a newline too, where the terminal sends it with the Alt.

On macOS and Linux, `Ctrl+Z` is not sent to a pane, and the status line says so: an agent
that takes it suspends itself, and nothing in a pane could bring it back.

Terminal.app needs no setting for the pane keys: Shift+Enter, Option+Backspace and
Option+←/→ work at its defaults. In iTerm2, Shift+Enter is a newline too. Option+Enter is
one only once Profiles → Keys → Left Option key is set to Esc+; at Normal it sends a
plain Enter and submits. Until then Option+Backspace deletes one character; with
Esc+ it deletes a word. Option+←/→ move by word at the defaults.

With the mouse, drag a boundary between panes or tiles to resize, drag a stack tile
by its title to move it, and use `[S]` (solo) or `[_]`/`[+]` (collapse/open) in a
tile's title row or the bench row. Both show the agent and whether it is busy, waiting
or idle; bench rows also show the list row’s time since last write. When all stack
members are collapsed, the bench fills the stack height. Its preferred width defaults to 44 columns, capped at the ordinary stack width. Dragging and Shift+arrows reorder within the bench or open tiles separately.
