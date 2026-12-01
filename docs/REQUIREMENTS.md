# banto — Requirements & Design

A resident TUI tool that manages local Claude Code and Codex session
history with Claude-Desktop-like listing and grouping, and resumes a
selected session in a pane banto hosts itself: the session list (the chōba,
the ledger) on the left, live embedded sessions on the right. One UI, no
other way of opening a session. Windows-first.

Name origin: 番頭 (bantō) — the head clerk of a traditional Japanese shop, who
stays on the premises and directs and watches over the guests (sessions).

## Sections

- [MVP requirements](requirements/mvp-requirements.md)
- [Architecture decision (2026-07-19)](requirements/architecture-decision-2026-07-19.md)
- [Architecture decision (2026-07-20): in-place as the default action](requirements/architecture-decision-2026-07-20-in-place-as-the-default-action.md)
- [Architecture decision (2026-07-22): the emporium — banto becomes a multiplexer](requirements/architecture-decision-2026-07-22-the-emporium-banto-becomes-a-multiplexer.md)
- [Architecture decision (2026-07-26): the chōba is feature-frozen](requirements/architecture-decision-2026-07-26-the-choba-is-feature-frozen.md)
- [Architecture decision (2026-11-13): one UI — the chōba is retired as a mode](requirements/architecture-decision-2026-11-13-one-ui-the-choba-is-retired-as-a-mode.md)
- [Decision (2026-11-13): quitting asks about what could be lost; a quiet brigade rings](requirements/decision-2026-11-13-quitting-asks-about-what-could-be-lost-a-quiet-brigade-rings.md)
- [Decision (2026-11-14): a model and an effort are given only when a session is created](requirements/decision-2026-11-14-a-model-and-an-effort-are-given-only-when-a-session-is-created.md)
- [Decision (2026-11-14): an off-stage brigade speaks through its Director's row](requirements/decision-2026-11-14-an-off-stage-brigade-speaks-through-its-directors-row.md)
- [Decision (2026-11-14): the default Worker briefing says where each claim rests, not that the working tree is forbidden](requirements/decision-2026-11-14-the-default-worker-briefing-says-where-each-claim-rests.md)
- [Decision (2026-11-14): work given to a session is a key or a paste, not every event forwarded to it](requirements/decision-2026-11-14-work-given-to-a-session-is-a-key-or-a-paste.md)
- [Decision (2026-11-14): start-up is not work](requirements/decision-2026-11-14-start-up-is-not-work.md)
- [Decision (2026-11-15): a tile's word is busy, waiting or idle, never alive](requirements/decision-2026-11-15-a-tiles-word-is-busy-waiting-or-idle-never-alive.md)
- [Decision (2026-11-15): a Director can tell the operator it is waiting, without stopping](requirements/decision-2026-11-15-a-director-can-tell-the-operator-it-is-waiting-without-stopping.md)
- [Decision (2026-11-15): a background command is named, not hidden](requirements/decision-2026-11-15-a-background-command-is-named-not-hidden.md)
- [Decision (2026-11-23): the Goinkyo's built-in is `opus` / `xhigh`, not `fable` / `max`](requirements/decision-2026-11-23-the-goinkyos-built-in-is-opus-xhigh-not-fable-max.md)
- [Decision (2026-11-23): per-product settings live in product tables](requirements/decision-2026-11-23-per-product-settings-live-in-product-tables.md)
- [Decision (2026-11-26): Progress, the decision's question, and the reading screen](requirements/decision-2026-11-26-progress-the-decisions-question-and-the-reading-screen.md)
- [Decision (2026-11-26): the Planner](requirements/decision-2026-11-26-the-planner.md)
- [Decision (2026-11-30): a task outside the Plan](requirements/decision-2026-11-30-a-task-outside-the-plan.md)
- [Decision (2026-11-27): a session outside any brigade that goes quiet rings and marks too](requirements/decision-2026-11-27-a-session-outside-any-brigade-that-goes-quiet-rings-and-marks.md)
- [Goinkyo's product: `goinkyo_agent` (2026-11-23)](requirements/goinkyos-product-goinkyo-agent-2026-11-23.md)
- [Data sources (measured 2026-07-19, Claude Code 2.1.215)](requirements/data-sources-measured-2026-07-19-claude-code-2-1-215.md)
- [Codex data sources (observed 2026-07-26, this machine's installed Codex CLI)](requirements/codex-data-sources-observed-2026-07-26.md)
- [The `agents` setting](requirements/the-agents-setting.md)
- [Module layout](requirements/module-layout.md)
- [The emporium: hosted panes](requirements/the-emporium-hosted-panes.md)
- [Brigade (Director/Worker cells)](requirements/brigade-director-worker-cells.md)
- [MCP mediation server](requirements/mcp-mediation-server.md)
- [Auto-relay](requirements/auto-relay.md)
- [Activity indicator](requirements/activity-indicator.md)
- [Stack](requirements/stack.md)
- [Phases](requirements/phases.md)
- [Risks](requirements/risks.md)
