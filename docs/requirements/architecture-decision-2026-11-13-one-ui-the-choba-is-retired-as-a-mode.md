# Architecture decision (2026-11-13): one UI — the chōba is retired as a mode

**banto has one UI.** `banto` with no subcommand starts the session list on
the left and banto-hosted panes beside it. The chōba as a mode — the default
list, which opened a session by handing over banto's own terminal ("in-place"),
or into a tmux/psmux pane or a Windows Terminal tab through the `_wrap` helper
— is retired, together with every way of opening a session outside banto's own
panes. This supersedes the 2026-07-20 decision (in-place as the default
action), the reading of the 2026-07-22 decision that made the emporium "a
separate, additional top-level mode", and the 2026-07-26 feature freeze, which
has nothing left to freeze. Those entries stay above as the record of what
banto was.

*Gone:* in-place resume; split/tab opening (tmux, psmux, Windows Terminal) and
the `_wrap` subcommand that supervised those panes; the `[opener]` config
section and `BANTO_WRAP_LOG`; the `panes` table (dropped by store migration v17: see "Module layout");
the chōba's key table as a separate thing. *Unchanged:* the list's own features
(search, grouping, pinning, archive/reveal, new session), everything about
panes, brigades and MCP, the hand-off of resolved paths to `_mcp` and `_hook`,
the message log, `banto list` and `banto versions`.

"Chōba" remains only as the nickname of the session list on the left (the
ledger); "emporium" as the name of the hosted-panes UI. `--emporium` and its
alias `--oodana` were removed in 0.5.0: clap now refuses both as unknown
arguments.

*Why* (the operator's reasons, 2026-11-13):

- Tmux-like multiplexers could not carry what the emporium does, so banto ended
  up hosting panes itself anyway; driving an external multiplexer was a second,
  weaker road to the same place.
- In-place resume had no demand: the agents' own pickers already list sessions
  across projects.
- banto does not intend to support many agent products, so "one list across
  every agent" is not a demand it can answer.
- Nobody used the external paths, and every cross-cutting change had to carry
  them untested.

