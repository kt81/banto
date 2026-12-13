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
list. Today no state is unreadable on purpose: agy's index once declined a `-wal`
without its `-shm` (the instant of a normal agy exit), and reads it now, as Codex's
does; the reason and the measurement are in "agy data sources".

**agy.** Listed on Windows and macOS, and only as sessions: `agents` accepts the name on
every platform, and elsewhere it finds nothing (`banto_io::agy_presence::READABLE_HERE`). It is an alpha. What banto does with
it and what it does not:
- A conversation is a row; it reads *alive* while agy holds its presence lock and is
  shown by age otherwise. It is never *busy* or *waiting* from the list's side; an
  agy pane's own report (OSC 7501) gives the tile's word.
- It can be a Brigade's Director and nothing else: `worker_agent`, `goinkyo_agent`,
  `planner_agent` and a worker profile's `agent` refuse `"agy"` when the file is read,
  with the reason and the products they do take. A Director is started only where agy's
  side of a Brigade is installed (`banto agy install`) and only on Windows and macOS, and is
  refused with a sentence otherwise ("Brigade, Director and Worker cells").
- Its binary comes from `[agent_binaries]` `agy`, as for the other two; `banto agy
  install`, `uninstall` and `check` find it the same way.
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
  lock even after the script released it. A second agy takes no lock of its own on
  macOS either, so once the first has exited it is not detectable: the list can only
  read the presence lock, and a resume is then not refused (measured once on macOS,
  agy 1.5.30; not measured on Windows; `AGENTS.md`, invariant 4's named limit).
  banto refuses a double resume itself when the lock reads as held ("agy data
  sources", "Presence").
- Measurements, the one-run caveats and what was not measured are in "agy data
  sources" (`agy-data-sources-observed-2026-12-08.md`), not repeated here. `~/.gemini` is
  an agent home and read-only like the other two (`AGENTS.md`, invariant 1).

**Setting agy up for a Director (`banto agy install`).** agy reads MCP servers and hooks
from its own home and from nowhere banto can hand it per launch, so a Director needs them
installed there once, by an operator, on Windows or macOS. agy starts both commands
without a shell, so each form names its own (`banto_core::agy_hook::AgyShell`):
- `banto agy install` runs `agy mcp add banto cmd /d /c if defined BANTO_AGY_MCP
  %BANTO_AGY_MCP%` on Windows, and `agy mcp add banto /bin/sh -c 'if [ -n
  "${BANTO_AGY_MCP-}" ]; then exec "$BANTO_AGY_MCP" _agy_mcp; fi'` on macOS (no `--`:
  agy keeps only what follows it; and agy expands no `$VAR` in `command` or `args`, at
  `add` or at start, measured on macOS, agy 1.5.28) (so it is agy that writes
  `mcp_config.json`; banto never does) and writes a plugin into
  `~/.gemini/config/plugins/banto/`: `hooks.json`, the script (`scripts/hook.cmd`, or
  `scripts/hook.sh` run as `/bin/sh scripts/hook.sh`, which needs neither a shebang nor
  an execute bit), and `plugin.json` last. Neither names banto's executable. On
  Windows each variable holds the whole command line; on macOS it holds the path alone
  and is quoted and run, never evaluated, so a path with a space, `$`, a quote or a
  backtick is carried as it is (the script, or the registration, holds the
  subcommand). `hook.sh` prints `{}` and exits 0 whenever the variable is unset, the
  executable is missing or it fails.
  A registration banto wrote in the other form (a `~/.gemini` kept in sync between a
  Windows and a macOS machine) is banto's, not foreign: `install` registers again in
  the form of this platform, `uninstall` removes it, and `check` says it is not ready.
  On a platform with neither shell (Linux) every one of the three commands declines.
  The panes banto starts carry the variables the two commands call (`BANTO_AGY_MCP`,
  `BANTO_AGY_HOOK`, and the pane's conversation and launch time); an agy banto did not
  start has none of them, and both commands end at once having done nothing. The
  measurements are in "agy data sources" ("MCP servers and when a first turn can use
  them", "Hooks, injected steps and tool approval").
- A newer banto plugin in the same major version, with this platform's hooks and
  script present, is usable by an older banto. Install preserves it and repairs the
  MCP registration if needed. An incomplete newer plugin or a newer major version
  is not ready, and an older banto will not overwrite it. For the same plugin version,
  all three files must match; an older or unrecognizable version is not ready.
  Uninstall removes any version carrying banto's mark.
- `banto agy uninstall` runs `agy mcp remove banto` and removes the plugin folder,
  `plugins/` if that leaves it empty, and the copies agy made under
  `antigravity-cli/mcp/banto` and `antigravity-cli/plugin_data/banto`. `banto agy check`
  reads files only and starts no process; a Director is refused with a sentence when it
  says anything is missing. These two commands are the only writes banto makes under
  `~/.gemini` (`AGENTS.md`, invariant 1; `docs/DISCIPLINE.md`, Appendix A).
- Install and uninstall refuse, changing nothing, when a `banto` MCP entry is not the one
  banto registers, when the plugin folder is not banto's (no banto manifest, or a link
  or a wrong kind of entry inside it), when `mcp_config.json` cannot be read, and when
  the `agy` found is a `.cmd` or `.bat` shim (install only).

What an operator who sets agy up should be told, and where it is said (`README.md`,
"agy as a Director"):
1. `~/.gemini/config/mcp_config.json` is global, and the Antigravity IDE reads it too, so
   banto's entry is there as well (Google's MCP page says so; the IDE was not
   started here, and what it shows was not looked at). In an agy run by
   hand in a terminal, with no variable, `/mcp` shows it with a cross (measured, "agy data sources") and the
   launch screen says nothing.
2. `agy mcp add` rewrites the whole file: key order and layout of an existing
   `mcp_config.json` change in meaning-preserving ways (measured, "agy data sources").
3. After `uninstall` the file is `{"mcpServers": {}}`, not empty and not deleted.
4. Whether a running agy reads the registration again after install or uninstall was not
   measured: close agy first.
5. Every agy on the machine runs the plugin's `hook.cmd` (macOS: `hook.sh`), banto's or not: before each
   model call (`PreInvocation`) and before each turn ends (`Stop`). Without the variable
   it reads its stdin, prints `{}` and ends. What that costs a turn was not measured.
6. An agy started from an agy Director's own shell inherits the environment, and with it
   the variables: this is an inference from the environment reaching an agy's hook and
   MCP children (measured), not something that was run. The hook is then harmless,
   because it answers only for the conversation the pane opened (`BANTO_AGY_CONVERSATION`
   against the `conversationId` on its stdin). **The MCP server is not guarded the same
   way:** `banto _agy_mcp` takes its member identity from the environment alone, so such an
   agy would serve banto's tools as the Director.
7. agy as a Director is an alpha. The install being global is a property of how agy
   registers servers, not a promise of more support.
8. What the operator sees while an agy Director waits for its team ("Waking an agy
   Director" in `auto-relay.md` has the mechanism; the measurements are in "agy data
   sources", "A Stop hook that waits"):
   - The pane keeps showing "Generating…", because agy reports `working` for as long as
     its `Stop` hook is held; the tile says `idle` (the tile reads a held Director that
     way).
   - A wake ends the hold and starts a turn that reads the mail: up to 10 times in one
     turn, the limit agy puts on continuing one. After those, or after the wait ended
     another way (its time limit, Esc, relay not `auto`, the Brigade closing), nothing
     wakes the Director and unread mail reads as `waiting` on its tile. When the rest of
     the team goes quiet the hold ends and the quiet-Brigade bell rings. The time limit is
     24 hours (`timeout` 86400 s in the plugin's `hooks.json`; the waiter ends itself a
     minute short of it). agy was measured to hold a wait for 2 h 52 min with that
     setting; whether it holds one for the full 24 hours was not measured.
   - A line typed while it waits is queued by agy. A plain Enter forwarded to the pane
     ends the hold (Shift+Enter and other keys do not), so the line then runs as the next
     turn; that was measured only in the first wait of a turn, not in the second and
     later waits after a continuation. alt+m, which agy offers for sending a queued line at once, did not skip the
     wait when measured, and banto does not treat it as a release; Enter is the key.
   - A line that starts with `/` runs at once in agy (measured with `/mcp`, the wait
     continuing). With banto in front, the Enter that submits it also ends the hold,
     which was read from the code and not run; what a `/` command then does to the
     turn was not measured.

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
agy on Windows and macOS), and starts on the first of them. With `agents = "codex"` the dialog
offers Codex alone, and its starting product is Codex rather than Claude. This changes
Claude's and Codex's behaviour too: before, the dialog always offered both. When that
leaves nothing (`agents = "agy"` where agy cannot be listed) the dialog offers Claude
Code and Codex as before.
