# Architecture decision (2026-11-13): one UI — the chōba is retired as a mode

**banto has one UI.** `banto` with no subcommand starts the session list on the
left and banto-hosted panes beside it ("What banto is" in `docs/REQUIREMENTS.md`
says what each side shows). The chōba as a mode — the default list, which opened a
session by handing over banto's own terminal ("in-place"), or into a tmux/psmux pane
or a Windows Terminal tab through the `_wrap` helper — is retired, together with
every way of opening a session outside banto's own panes.

This supersedes "Architecture decision (2026-07-20): in-place as the default
action", the reading of "Architecture decision (2026-07-22): the emporium — banto
becomes a multiplexer" that made the emporium a separate, additional top-level mode,
and "Architecture decision (2026-07-26): the chōba is feature-frozen", which has
nothing left to freeze. Those entries are kept as the record of what banto was.

*Gone:* in-place resume; split/tab opening (tmux, psmux, Windows Terminal) and the
`_wrap` subcommand that supervised those panes; the `--emporium` and `--oodana`
flags, which are refused as unknown, as `_wrap` is; the `[opener]`
config section, which is read as any unknown key is, ignored with no error, and
`BANTO_WRAP_LOG`; the chōba's key table as a separate thing. *Unchanged:* the list's
own features (search, grouping, pinning, archive/reveal, new session), everything
about panes, brigades and MCP, the hand-off of resolved paths to `_mcp` and `_hook`,
the message log, `banto list` and `banto versions`.

"Chōba" is only the nickname of the session list on the left (the ledger);
"emporium" is the name of the hosted-panes UI.

*Why:*

- Tmux-like multiplexers could not carry what the emporium does, so banto ended up
  hosting panes itself anyway; driving an external multiplexer was a second, weaker
  road to the same place.
- In-place resume had no demand: the agents' own pickers already list sessions
  across projects.
- banto does not aim at many agent products, so "one list across every agent" is not
  a demand it has to answer.
- The external paths had no users, and every cross-cutting change had to carry them
  untested.
