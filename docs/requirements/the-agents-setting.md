# The `agents` setting

`Config.agents` (a plain string, default `""`) selects which agent products
banto discovers sessions for: `"all"` — also what an absent or empty string
means — or a comma-separated list of product names (`claude`, `codex`).
`banto_core::config::resolve_agents` resolves it into a `ResolvedAgents`
(`enabled: BTreeSet<AgentKind>`); `"all"` means every product this build currently
supports (`AgentKind::ALL`), not a wildcard reserved for products that don't exist
yet. A name that is not a product (`"claude,made-up"`, and an empty entry such as
`"claude,"`) is refused when the file is read, like any value a key does not take
("A config file that is there must be usable", under Brigade), so the setting never
quietly becomes `all`. Case and surrounding spaces do not matter, and `""` stays
valid: it is documented as `all`. `resolve_agents` itself stays total for a `Config`
built in code, where an unrecognised name is dropped and a setting with none left
resolves to `all` rather than to an empty set that would discover nothing.

**Startup notices.** What banto has to say at startup that is not a refusal (the
Codex hook-trust notice, see "Brigade", formation gate 3; what startup found about
the database and the executable; the config's legacy `[brigade]` keys, see "Decision
(2026-11-23): per-product settings live in product tables") is computed by the shell and handed to the core as
one event (`Event::StartupNotices`; nothing is sent when there is none). The core
shows them on the status line one after the other, each for the status line's
normal duration, the next taking the line when it becomes free, a notice waiting
rather than replacing some other status already showing; they block no input. The
`list` subcommand has no status line and computes none. A config value banto cannot
use is not one of them: it stops the start.

**Applies at discovery, not display — deliberately breaking precedent.**
Every other row filter in this codebase (`App::show_agents`, the
archive/reveal filter) filters rows already read off disk.
`enabled_agents` instead gates which `SessionProvider` runs at all, inside
`session::discover_all` — the one place both providers' `discover()` calls
live. A disabled product's provider is never constructed, let alone called:
an operator who has switched Codex off gets banto never touching
`state_5.sqlite`, not banto reading it and discarding the result — the same
read-only discipline this file's Codex section had to earn a documented
exception for in the first place.

**The empty-list case:** a valid, non-restricting-looking setting (e.g.
`agents = "codex"` on a machine with no Codex sessions yet) can legitimately
discover zero rows, which looks identical to a genuinely empty machine.
`App::restricted_agents_label` (set once at startup via
`App::with_enabled_agents`, never re-filtered) lets
`banto_tui::view::render_list`'s existing empty-list placeholder say why —
`"No sessions found (agents = Codex)."` instead of the bare default — only
when `total_len() == 0`; a search query narrowing an otherwise-populated
list to nothing keeps its own unrelated "No matching sessions." message.

