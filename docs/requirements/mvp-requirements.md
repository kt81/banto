# MVP requirements

- Fast search over local session history (Claude Code and Codex CLI)
- Grouping (a session belongs to at most one group), pinning, and archiving
  (soft-hide) — all stored by banto itself, never writing to either agent's
  own files
- Enter on a search result opens the session in a pane on the right, hosted by
  banto itself: banto spawns the agent in a PTY it owns, parses its output
  with a VT emulator and renders the grid (see "The emporium: hosted panes"). A
  session that is already open in one of banto's panes is switched to, not
  opened a second time
- A dedicated dialog also launches a brand-new session (pick or type a
  working directory, with `~` for the home directory and Tab completion of
  what is on disk — "The new-session dialog"), not just resumes an existing
  one — `n`
- If a session is already resumed, refuse to start a second one instead
  (a double resume forks the session history and is therefore forbidden): a
  session open in one of banto's panes is switched to; one running anywhere
  else (another banto, an agent started by hand) is refused with "already
  running elsewhere"
- Activity indicator (colored dot) in the list. Busy sessions get special
  treatment; the rest are bucketed by time since last update
- Mouse support including wheel scrolling
- Runs on Windows; keeps a structure that also builds on macOS / Linux

Out of MVP scope: Claude Desktop (claude.ai) history, remote/SSH. ("Built-in
PTY" was out of the original MVP and came in with the emporium, 2026-07-22.
"Other agents" left the list when Codex support landed (`CodexProvider`,
`AgentKind::Codex`). Neither was an MVP revision; both are later scope layered
on top.)

