# Phases

1. Indexer + search + TUI list (mouse support) — useful on its own — done
2. Opener (psmux / WT) + `_wrap` + double-resume prevention + focus — done;
   the opener and `_wrap` were retired 2026-11-13 (below), double-resume
   prevention stays
3. Activity dots + notify live updates — done
4. Groups / pins — done
5. In-place resume as the default action (Enter hands off banto's own
   terminal directly; `s` still splits into a psmux pane / WT tab) — done;
   retired 2026-11-13 (below)
6. The emporium (2026-07-22 decision above): embedded multiplexer, brigade
   Director/Worker cells, MCP mediation, auto-relay (see "The emporium: hosted
   panes" / "Brigade" / "MCP mediation server" / "Auto-relay" above) — done. Its
   architecture was formalized separately as `docs/DISCIPLINE.md`'s TEA /
   sans-IO discipline — a five-phase migration (Phase 0 through Phase 4;
   Phases 2 and 3 each landed as two commits), all completed 2026-07-24
   through 2026-07-25 (`docs/DISCIPLINE.md` §10) — done.
7. One UI (2026-11-13 decision above): the chōba as a mode, in-place resume,
   the external openers and `_wrap` retired; the list and the hosted panes are
   the only UI.

Delivered alongside groups: a new-session modal (`n`), session archiving
(`d`, soft-hide only — the real session file on disk is never touched), and
an always-visible summary panel below the list.

