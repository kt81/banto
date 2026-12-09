# The `agents` setting

`Config.agents` (a plain string, default `""`) selects which agent products
banto discovers sessions for: `"all"` — also what an absent or empty string
means — or a comma-separated list of product names (`claude`, `codex`, `agy`).
`banto_core::config::resolve_agents` resolves it into a `ResolvedAgents`
(`enabled: BTreeSet<AgentKind>`); `"all"` means every product this build currently
supports (`AgentKind::ALL`, agy included), not a wildcard reserved for products that
don't exist yet. A name that is not a product (`"claude,made-up"`, and an empty entry such as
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
exception for in the first place. The same holds for agy: with `agents` leaving it
out, nothing under `~/.gemini` is read or watched.

**A product that cannot be read.** One product failing to be read is that product's
alone; the others' sessions are listed as usual.
- At startup the product's rows are left out and banto starts anyway.
- On a reload the rows it had stay listed, so a failure that lasts an instant costs
  no rows.
- The status line says so once per failure, in one line naming the product and the
  reason (`<product>: sessions could not be read — <reason>`); when the product reads
  again the notice is forgotten, so a later failure is told again.
- `banto list` and `banto list --json` print the rows they read and end with exit 5
  ("The session list from a script").

The rule is the same for all three products. Before it, a failure of Claude's or
Codex's read failed the whole read: banto refused to start, and a reload emptied the
list. Today only agy's index has a state that is known to be unreadable on purpose (a
`-wal` without its `-shm`, which is also the instant of a normal agy exit); the
reason and the measurement are in "agy data sources".

**agy.** Listed on Windows only, and only as sessions: `agents` accepts the name on
every platform, and elsewhere it finds nothing. It is an alpha. What banto does with
it and what it does not:
- A conversation is a row; it reads *alive* while agy holds its presence lock and is
  shown by age otherwise. It is never *busy* or *waiting* from the list's side; an
  agy pane's own report (OSC 7501) gives the tile's word.
- It is not a member of a Brigade: `worker_agent`, `goinkyo_agent`, `planner_agent`
  and a worker profile's `agent` refuse `"agy"` when the file is read, with the
  reason and the products they do take.
- Its binary comes from `[agent_binaries]` `agy`, as for the other two.
- A new agy session can be started from the new-session dialog (below).
- Resuming a conversation from the list is refused when the folder it was made in is
  gone, or when its row records none: agy resumes in the folder it is started in and
  a different folder would be a different place, so banto does not open it elsewhere.
- The conversations folder is not watched, and neither is the folder `antigravity-cli/`
  when it is absent at startup: one created later is not picked up until banto is
  restarted.
- An end of turn can be missed by the list. In one of two measured runs the row of the
  turn's last step came only at agy's exit; the cause is not identified, and there is
  no periodic fallback.
- agy allows a second process to open the same conversation, with a warning. In one
  test with a script holding a shared lock before launch, agy did not acquire its own
  lock even after the script released it. Whether a second agy remains detectable after
  the first agy exits was not tested; the list can only read the presence lock.
  banto therefore refuses a double resume itself ("agy data sources", "Presence").
- Measurements, the one-run caveats and what was not measured are in "agy data
  sources" (`agy-data-sources-observed-2026-12-08.md`), not repeated here. `~/.gemini` is
  an agent home and read-only like the other two (`AGENTS.md`, invariant 1).

**The empty-list case:** a valid, non-restricting-looking setting (e.g.
`agents = "codex"` on a machine with no Codex sessions yet) can legitimately
discover zero rows, which looks identical to a genuinely empty machine.
`App::restricted_agents_label` (set once at startup via
`App::with_enabled_agents`, never re-filtered) lets
`banto_tui::view::render_list`'s existing empty-list placeholder say why —
`"No sessions found (agents = Codex)."` instead of the bare default — only
when `total_len() == 0`; a search query narrowing an otherwise-populated
list to nothing keeps its own unrelated "No matching sessions." message.

**Starting a new agy session, and finding its conversation.** agy gives a new
conversation an id of its own after the first prompt, so banto cannot name it at launch
("agy data sources", "Resuming and starting a conversation"). The pane is joined to its
conversation by watching agy's index while the pane waits:
- Before the pane has taken its prompt, every conversation the index shows is noted as
  one it already knew, whether or not its folder is known.
- The set is fixed the first time the pane reports `working`, `blocked` or `done`, even
  when the pane is back to `idle` in the same chunk of output. A pane for which one
  read of the index failed before that does not bind at all (the safe side).
- After that, a row binds to the pane when exactly one row is in the pane's folder, is
  open (its presence lock is held), is not one the pane knew, and belongs to no other
  pane; sub-agent rows never count. Nothing binds when more than one row fits or two
  panes claim the same row.
- A pane in the same folder that could own the row also stops the bind: one that has
  taken input and is not fixed yet, one fixed whose set does not hold the row (or that
  first saw the row after its input), and one whose set cannot be trusted. A pane that
  has taken no input and is not fixed does not. The cost is a delay only: while a pane
  has typed something that is not a prompt (`/help`, say), the other new panes in that
  folder stay "new session" tiles until it is fixed or closed.
- The index is read once a second, and only while an agy pane is waiting to be joined.
  Presence is read only for rows that appeared after the set was fixed and are not in it.
- A pane that never binds stays a "new session" tile and has no row in the list: the
  same treatment as a Codex pane whose id is not yet known.
- Limits. Whether agy's first `working` report or the index row comes first was not
  measured (the real-machine check will see it); if the row is seen first it counts as
  already known and the pane does not bind (the safe side). An agy started by hand in
  an ordinary terminal in the same folder, creating its conversation after the pane's
  set was fixed, can be taken for the pane's. A double resume is stopped separately, by
  the presence check just before a resume.

**The new-session dialog follows `agents`.** It offers only the products `agents`
enables whose sessions this machine can list (Claude Code, Codex, agy, in that order;
agy on Windows only), and starts on the first of them. With `agents = "codex"` the dialog
offers Codex alone, and its starting product is Codex rather than Claude. This changes
Claude's and Codex's behaviour too: before, the dialog always offered both. When that
leaves nothing (`agents = "agy"` where agy cannot be listed) the dialog offers Claude
Code and Codex as before.
