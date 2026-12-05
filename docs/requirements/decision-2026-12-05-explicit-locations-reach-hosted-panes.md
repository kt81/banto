# Decision (2026-12-05): explicit locations reach hosted panes

The UI passes explicitly selected data and config locations to every hosted pane.
The behavior and its limits are in [The session list from a script](the-session-list-from-a-script.md).

Claude Code 2.1.337 and Codex CLI 0.174.0 were measured in hosted panes on Windows:
both passed the UI's `BANTO_DATA_DIR` to their shell, where `banto list --json`
resolved the same database. Passing explicit locations makes this work for UI flags too.

Rejected:

- Have commands read `BANTO_PARENT_*`: those are hook handoffs, and would override a
  command's own `--data-dir`, potentially writing to the parent's real database.
- Add a variable naming only the UI's database: the set of rows also depends on config.
- Change nothing: delivery to both agents' shells was measured, so documentation alone
  would leave an avoidable mismatch.
- Always pass the resolved locations: a default config may not exist and would fail as
  an explicit override; an unconditional data variable would override a command's config
  `data_dir`.
