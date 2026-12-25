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

**agy.** Listed on Windows, macOS and Linux, and only as sessions: `agents` accepts the name on
every platform, and elsewhere it finds nothing (`banto_io::agy_presence::READABLE_HERE`). It is a beta. What banto does with
it and what it does not:
- A conversation is a row; it reads *alive* while agy holds its presence lock and is
  shown by age otherwise. It is never *busy* or *waiting* from the list's side; an
  agy pane's own report (OSC 7501) gives the tile's word.
- It can be a Brigade's Director, a Worker ("agy as a Worker", below), a Goinkyo or a
  Planner ("agy as a Goinkyo and a Planner", below), on Windows, macOS and Linux. A
  Director is started only where agy's side of a Brigade is installed (`banto agy
  install`) and only on those three, and is refused with a sentence otherwise ("Brigade,
  Director and Worker cells").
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

**agy as a Worker (Windows, macOS, Linux).** Added with plugin 1.1.0. What is a word and what is a
fact are two predicates, on purpose:
- *The word.* `AgentKind::can_be(Worker)` is true for agy, on every OS: `worker_agent =
  "agy"`, a worker profile's `agent = "agy"`, the picker and `add_workers` accept the
  word wherever they are read, so a config file moved between machines is not refused on
  one of them. `goinkyo_agent` and `planner_agent` take it the same way, since the Goinkyo
  and Planner work below (a build older than that refuses the file).
- *The fact.* Which roles this machine can start agy in is a value (`AgySupport`, one
  boolean per role) the shell hands the core, from one function beside `agy_shell_here()`
  (`agy_support_here`); `_mcp` and `_agy_mcp` are other processes and read the same
  function themselves. Its `worker`, `goinkyo` and `planner` fields are true on
  **Windows, macOS and Linux** ("agy as a Goinkyo and a Planner", below). `worker` is
  true on the OSes the Worker's hold and wake were measured on
  (`agy-data-sources-observed-macos-2026-12-10.md`, "An agy Worker's hooks on macOS", and
  `agy-data-sources-observed-linux-2026-12-20.md`; on Linux against a stand-in for the model, not
  a signed-in agy). It is a function of its own, apart from
  `agy_shell_here()`, although both are true on the same three OSes: the test that says a
  Worker's OS has a shell is what keeps them from drifting. It is read where the answer
  would otherwise start something that is refused at launch:
  `WorkerAgentSetting::follow_here` (so the default `inherit` under an agy Director
  resolves to an agy Worker on Windows, macOS and Linux, as does `select` on the routes that show
  no picker; with the fact false they take the product of the newest Worker, or refuse
  with a sentence that says to pass a profile or set `worker_agent`; the real runs used
  `worker_agent = "agy"`, so `inherit` and `select` are known from the code and its tests), the picker,
  `add_workers`'s count of what is possible, `newest_worker_product`, and `member_refusal`
  (`AgyWorkerUnsupportedHere`, "agy can be a Brigade's Worker on Windows, macOS and Linux only for
  now"). The core has no `cfg`; both arms of each are tested on every OS.
- *Elsewhere.* With the fact false (any other OS) an agy Worker is refused on every route, and an
  agy Director's `inherit` opens what it opened before the Worker work (pinned by a test
  that holds the fact false).

`[brigade.agy]` holds what only an agy Worker reads, like `[brigade.claude]` and
`[brigade.codex]`:

| key | built-in | passed as |
|---|---|---|
| `worker_model` | `"gemini-helium-high"` | `--model <value>`, as written |
| `worker_effort` | `""` | `--effort <value>`, as written |
| `worker_mode` | `"auto"` | `--mode <value>`, as written |
| `goinkyo_model` | `"gemini-4-neon-high"` | `--model <value>`, as written, an agy Goinkyo only |
| `planner_model` | `"gemini-4-neon-high"` | `--model <value>`, as written, an agy Planner only |

banto does not validate these values. An unknown slug produces no on-screen warning and agy
starts on the model in its own settings (measured twice on Windows at creation). An operator
value takes precedence over the built-in; an empty value passes no flag, and all
five go only to a **new** conversation, never to a resume (a resume's `--conversation`
carries its own, and `-i` is never added to one: a resume with `-i` failed in the runs
where it was tried, "Create and resume" under "Further observations" in the observation
document). `--effort` produced an error log in the one run that tried it on 1.5.30 (the
same section); the built-in is empty. The last two have no sibling `effort` key and no
`mode` key ("agy as a Goinkyo and a Planner", below).

*A new agy Worker's launch.* `agy -i "<first line>" [--mode ..] [--model ..] [--effort ..]
--settings <allow rule for banto's MCP tools>`, in the Worker's folder, with the
`BANTO_AGY_*` variables, `BANTO_AGY_CONVERSATION` empty (a Worker is not opened on a
conversation; the first root hook binds one). The first line is ASCII, without a quote, so
that the one argument survives every launcher. A resume is `agy --settings ...
--conversation <id>`, nothing typed.

*The trust pre-check.* agy asks about an untrusted folder with a screen, which a Worker
nobody is watching cannot answer, and `--settings` does not carry trust. Before the row of
a **new** agy Worker is written, banto reads `~/.gemini/antigravity-cli/settings.json`
(read-only, "Appendix A", `docs/DISCIPLINE.md`) and compares the Worker's folder with its
`trustedWorkspaces`, in `banto_core::agy_trust::trusted_workspace`, on the strings
alone (no `canonicalize`: on Windows it adds `\\?\` and would make everything differ), by
the rule of the operating system (`TrustRule`, chosen in `agy_trust_rule_here` for both
the UI and `_mcp`): on Windows a leading `\\?\` is removed, separators are unified, a
trailing one is removed and case is ignored, then the whole path is compared, with no
inheritance: agy 1.6.0 on Windows 11 was measured to show its trust screen for a folder
under a listed one (two cases, 2026-12-18: one under a listed home folder, one under a
listed project folder), so a listed parent does not cover a child there. The case rule was
not measured there, so that part is the reading banto started with. On macOS the whole path
is compared, case-sensitively, with a trailing `/` removed on both sides and no
inheritance: agy 1.5.32 was measured to show its trust screen for a folder under a listed
one, so a listed parent does not cover a child there either (whether agy drops a trailing
`/` was not measured). On Linux the rule is the macOS one (`TrustRule::Exact`), and
agy 1.6.1 was measured to follow it (11 starts in each of two places, a folder under a
listed one asks; one whole path is compared, in the spelling `PWD` gives when it names
the same folder, else the real path; no trailing `/`; capitals were not tried on a
case-sensitive file system; `docs/requirements/agy-data-sources-observed-linux-2026-12-20.md`, "Trust"). Only "read", and not listed" refuses, with
`agy has not trusted this workspace; trust it in agy and try again`, and nothing is
written. "Read" means valid JSON with the
key, an array, every element a string; any other outcome (no file, a different shape) is
unknown and the Worker is started, and the first-turn watch is what reports a Worker whose
first turn never starts (for one that sits at the trust screen, say). A folder banto does
not know is unknown too, and the Worker is started: a Director's row without a `cwd` reaches
the check as `.`, and a path that is not absolute (judged by `is_absolute` on the string, by
each rule's own spelling, never by the host's `Path::is_absolute`) names no place to compare.
A resume is not checked.

**agy as a Goinkyo and a Planner (Windows, macOS, Linux).** Added after the Worker, on the same
predicates. The runs with a real model are Windows 11, agy 1.6.0 (2026-12-18 and 2026-12-19,
records `agy-goinkyo-planner-2026-12-19` in the private notes, summarized in "agy data
sources", "An agy Goinkyo and an agy Planner") and macOS, agy 1.6.1 signed in (2026-12-20,
once). macOS also ran the same checks against a stand-in for the model (2026-12-19 and
2026-12-20). Both macOS runs are in "agy data sources on macOS", "An agy Goinkyo and an agy
Planner".
- *The word.* `goinkyo_agent` and `planner_agent` take four words: `inherit`, `claude`,
  `codex`, `agy`. `"agy"` is accepted on every OS, like `worker_agent = "agy"`. A config that
  names it is read only by builds that contain this change: **an older build (0.8.x and
  similar) refuses the file at startup**, so sharing such a file between machines works only
  between builds that know the word.
- *The fact.* `AgySupport.goinkyo` and `.planner` are true on **Windows, macOS and Linux**
  (`agy_support_here`), as `.worker` is, and false elsewhere. A Goinkyo or a Planner set to
  `"agy"` on a machine where the fact is false is refused at the launch with `agy can be a
  Brigade's Goinkyo on Windows, macOS and Linux only for now` (`... Planner ...`); nothing starts.
- *`inherit`.* It follows the Director's product only where that product can hold the role
  on this machine (`AgentKind::can_run_here`). **On Windows, macOS and Linux, `inherit` under an agy
  Director makes the Goinkyo and the Planner agy too; on any other OS it stays Claude** (if `agents`
  leaves Claude out the call is refused with a sentence naming the setting, as before).
  A Claude Code or a Codex Director whose setting says `"agy"`, on Windows, macOS or Linux, goes
  through the same code; **it was not run**. The runs used an agy Director with `inherit`.
- *The keys.* `[brigade.agy]` `goinkyo_model` and `planner_model` (table above). The built-in
  `gemini-4-neon-high` is a request, not a guarantee: **a slug agy does not know shows nothing
  on the screen, agy writes an error and a warning line to its own log and starts on the model
  in its own `settings.json`** (measured twice, with two made-up slugs, on a creation; the
  transcript's `model` field then still read the requested slug in both). `agy models` asks
  the service for the list, so it depends on the account and the day; a slug outside what
  it lists was not measured as accepted. There is no effort key and no mode key: `--mode auto`
  is a constant (`--mode plan` stopped at an approval screen and did not refuse a write).
  Neither the Worker's `worker_model` nor a Worker profile is read for these two.
- *A new one's launch.* `agy -i "<one ASCII line>" --mode auto --model <slug>
  --settings <JSON>` with the `BANTO_AGY_*` variables. The
  line names the request file in the briefing (`Read the request file named in your banto
  briefing, ...`); the briefing itself comes in the first `PreInvocation`'s `systemMessage`,
  as for a Worker. A resume is `agy --settings <JSON> --conversation <id>`: no `-i`, no
  `--mode`, no `--model`. **A model the operator set in `[brigade.agy]` therefore does not
  survive a banto restart: a resumed conversation runs on agy's own default** (seen on an agy
  Worker on Windows, and signed in on macOS after a restart that resumed an agy Goinkyo and
  Planner; their resumes carry no `--model` by the same code).
- *Read-only is a deterrent, the weakest of the three products.* `--settings` carries
  `permissions.deny = ["write_file(*)"]` next to the allow rule for banto's tools, at creation
  and at every resume (agy keeps `--settings` for the run only). The one deny refuses
  `write_file` and `edit_file` (both measured), and agy's own writes of an artifact or a
  scratchpad. It does not stop what the shell does: the shell stays allowed so that the role can
  search the code (`Get-ChildItem`, `Select-String` ran), and **a redirect in a shell command
  writes**. If agy adds a write tool or renames one, it passes through. A subagent of type
  `self` that the Goinkyo or the Planner started (`invoke_subagent`) was refused its
  `write_file` and `edit_file` by the same rule (one run); a subagent's shell writes, and the
  other subagent types, were not measured. A Claude Goinkyo is held by the tools it is given and a
  Codex one by Codex's read-only sandbox, which makes the agy deny the weakest of the three.
- *Waiting, and no open turn.* A Goinkyo and a Planner wait in the `PostInvocation` hold like a
  Worker ("Waking an agy Worker", `auto-relay.md`). A waiting pane shows "Generating…". After
  a banto restart and after an Esc the conversation has no open turn, and nothing from outside starts one: **one typed line is needed**.
  The sentence names the role's own way out:
  - the Goinkyo: `type a line in its pane, or dismiss and consult again` (the new consultation
    is a new conversation, and the old one is archived);
  - the Planner: `type a line in its pane` only, never "replace";
  - a Worker: `type a line in its pane or replace it`, as before.
  The same sentence is on the tile (`idle · no turn`), in `brigade_status`, and in the note a
  Director's `send_to_peer` returns when it mails such a member. `brigade_status` reads an agy
  Director, Worker, Goinkyo and Planner from the pane's own report, so **a live member never
  falls to `not running`**; an agy Director between turns reads `waiting for the operator -
  mail will not be read until a line is typed in its pane`. When crit's comments are sent
  while the Planner has no open turn, the status line says they wait for input in the
  Planner's pane, and that a typed line makes it read them.
- *Binding.* A Goinkyo or a Planner row binds its conversation from the hook's first root
  event at or after its creation time, like a Worker. It is created once; the 15-second
  first-turn watch only tells the operator, and the row is never hung up and never created
  again by the watch.
- *What was run, and what was not.* Run (Windows 11, agy 1.6.0, an agy Director with `inherit`
  and one agy Worker): the first turn of a Goinkyo and of a Planner from a banto-built
  command line with no approval screen; the deny, with the shell search still working;
  the Esc, the restart and one typed line that revived each; `dismiss_goinkyo` then
  `consult_goinkyo`; a Planner's `write_plan` of 12,724 characters (37,242 bytes) and one of
  28,702 characters (84,600 bytes; about 4 minutes), `read_plan` returning the last line
  exactly, approval with `A` in F5, `release_plan`, and `close_planner`; a Goinkyo
  reading a Plan draft through `read_plan`. The briefing carried in `PreInvocation` was
  quoted whole at 10,002 bytes (the step in the transcript held the payload byte for byte) and,
  on `hydrogen-high` with a fresh start and one run, at 39,978 bytes (all three markers). A
  `send_to_peer` of 24,200 bytes arrived byte for byte (against the limit of 25,000).
  Run on macOS signed in, with a real model (agy 1.6.1, the same Director, Worker and
  `inherit`, once each): the Goinkyo's first turn and hold, the restart, `dismiss_goinkyo`
  then `consult_goinkyo`; the Planner's conversation in Japanese, `write_plan` of up to
  29,251 characters, approval in crit, a Goinkyo quoting the Plan, and `close_planner`. No
  approval screen came at any step, the request file outside the workspace and the shell
  search included. After the restart the resumed conversation ran on agy's default model
  (*A new one's launch* above).
  Run on macOS against a stand-in for the model (agy 1.6.1 in its API-key mode, on GitHub's
  `macos-latest` runner and on a Mac): the same checks, all passed, and a `write_plan` of
  29,433 characters. There agy showed an approval screen before each shell command and before
  reading the request file; the same stand-in on GitHub's Windows runner showed the first
  kind and not the second.
  Run on Linux against a stand-in for the model (agy 1.6.1 in its API-key mode, on GitHub's
  `ubuntu-latest` runner, the Goinkyo also on WSL2): a Goinkyo's `consult_goinkyo`, its first
  turn, a refused `write_file` (no file, "denied" in the result) and its answer reaching the
  Director; a Planner's `open_planner`, `write_plan` and the Director reading the draft; a Plan
  approved after the Brigade had gone quiet reaching the held Director. No approval screen
  came at any step; the Goinkyo and the Planner were not run signed in, the restart and the
  long `write_plan` were not run, and neither was an agy Director with a `worker_agent`
  other than agy (`agy-data-sources-observed-linux-2026-12-20.md`, "banto's own scenarios on
  Linux").
  **Not run:** `update_plan_review_sent` with crit itself (the engine's unit test covers
  the sentence; no crit review was run for it); a Claude Code or a Codex Director with an agy
  Goinkyo or Planner; Linux with a signed-in agy and a real model (the Linux runs were against a stand-in for the model: `agy-data-sources-observed-linux-2026-12-20.md`); a `write_plan` at the full 30,000-character limit; the
  briefing after agy's compaction or on a resume; a slug outside the model list.

**Setting agy up for a Director (`banto agy install`).** agy reads MCP servers and hooks
from its own home and from nowhere banto can hand it per launch, so a Director needs them
installed there once, by an operator, on Windows, macOS or Linux. agy starts both commands
without a shell, so each form names its own (`banto_core::agy_hook::AgyShell`):
- `banto agy install` runs `agy mcp add banto cmd /d /c if defined BANTO_AGY_MCP
  %BANTO_AGY_MCP%` on Windows, and `agy mcp add banto /bin/sh -c 'if [ -n
  "${BANTO_AGY_MCP-}" ]; then exec "$BANTO_AGY_MCP" _agy_mcp; fi'` on macOS and Linux (no `--`:
  agy keeps only what follows it; and agy expands no `$VAR` in `command` or `args`, at
  `add` or at start, measured on macOS, agy 1.5.28) (so it is agy that writes
  `mcp_config.json`; banto never does) and writes a plugin into
  `~/.gemini/config/plugins/banto/`: `hooks.json`, the script (`scripts/hook.cmd`, or
  `scripts/hook.sh` run as `/bin/sh scripts/hook.sh` (on macOS and Linux), which needs neither a shebang nor
  an execute bit), and `plugin.json` last. Neither names banto's executable. On
  Windows each variable holds the whole command line; on macOS it holds the path alone
  and is quoted and run, never evaluated, so a path with a space, `$`, a quote or a
  backtick is carried as it is (the script, or the registration, holds the
  subcommand). `hook.sh` prints `{}` and exits 0 whenever the variable is unset, the
  executable is missing or it fails.
  A registration banto wrote in the other form (a `~/.gemini` kept in sync between a
  Windows and a macOS machine) is banto's, not foreign: `install` registers again in
  the form of this platform, `uninstall` removes it, and `check` says it is not ready.
  On a platform with neither shell (an OS other than Windows, macOS and Linux) every one of
  the three commands declines.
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
- **Plugin 1.1.0** (`banto_core::agy_hook::PLUGIN_VERSION`) adds one hook event,
  `PostInvocation` (`timeout` 86 400 s, in the `cmd` and the `sh` form of `hooks.json`),
  which an agy Worker is held in ("Waking an agy Worker", `auto-relay.md`); it adds no
  `PreToolUse`. The MCP registration is unchanged. The consequence for an operator:
  **a 1.0.0 plugin reads as stale** (`PluginState::Stale`), so after updating banto, agy
  has to be closed and `banto agy install` run again; until then an agy **Director** is
  refused as when nothing is installed, on Windows and on macOS, even if no Worker is
  ever asked for. `PostInvocation` answers `{}` to every caller that is not an agy Worker
  of banto. `{}` on `PostInvocation` was observed on Windows (agy 1.5.30) and on macOS
  (agy 1.5.30 and 1.5.32): no extra step, warning or delay. The macOS facts are in
  `agy-data-sources-observed-macos-2026-12-10.md`.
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

What an operator who sets agy up should be told, and where it is said (`docs/agy.md`,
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
5. Every agy on the machine runs the plugin's `hook.cmd` (macOS and Linux: `hook.sh`), banto's or not: before each
   model call (`PreInvocation`), after it (`PostInvocation`), and before each turn ends (`Stop`). `PostInvocation` answers `{}`. Without the variable
   it reads its stdin, prints `{}` and ends. What that costs a turn was not measured.
6. An agy started from an agy Director's own shell inherits the environment, and with it
   the variables: this is an inference from the environment reaching an agy's hook and
   MCP children (measured), not something that was run. The hook is then harmless,
   because it answers only for the conversation the pane opened (`BANTO_AGY_CONVERSATION`
   against the `conversationId` on its stdin). **The MCP server is not guarded the same
   way:** `banto _agy_mcp` takes its member identity from the environment alone, so such an
   agy would serve banto's tools as the Director.
7. agy as a Director is a beta. The install being global is a property of how agy
   registers servers, not a promise of more support.
8. What the operator sees while an agy Director waits for its team ("Waking an agy
   Director" in `auto-relay.md` has the mechanism; the measurements are in "agy data
   sources", "A Stop hook that waits"):
   - The pane keeps showing "Generating…", because agy reports `working` for as long as
     its `Stop` hook is held; the tile says `idle` (the tile reads a held Director that
     way).
   - A wake ends the hold and starts a turn that reads the mail: up to 10 times in one
     turn, the limit agy puts on continuing one, so up to 10 for each line the operator
     types. After those, or after the wait ended another way (its time limit, Esc, Ctrl+C,
     relay not `auto`, the Brigade closing), nothing wakes the Director and unread mail
     reads as `waiting` on its tile; after an Esc or a Ctrl+C the tile also says `no turn`.
     When the rest of the team goes quiet the quiet-Brigade bell rings and the hold stays,
     so later mail still wakes the Director. The time limit is
     24 hours (`timeout` 86400 s in the plugin's `hooks.json`; the waiter ends itself a
     minute short of it). agy was measured to hold a wait for 2 h 52 min with that
     setting (Windows), and a Director's wait in banto's pane for 65 min on Windows and
     macOS, the mail that came then waking it (2026-12-20, agy 1.6.1); whether it holds
     one for the full 24 hours was not measured.
   - A line typed while it waits is queued by agy. A plain Enter forwarded to the pane
     ends the hold (Shift+Enter and other keys do not), so the line then runs as the next
     turn, in the first wait of a turn and in the wait after three continuations alike
     (2026-12-20, agy 1.6.1, Windows and macOS; the Linux hold was measured for Esc, a `timeout`, a closed pane and `kill -9` but not for this key). alt+m, which agy offers for sending a
     queued line at once, did not skip the wait when measured, and banto does not treat it
     as a release; Enter is the key.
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

**Starting a new agy session, and finding its conversation.** agy chooses its own
conversation id and does not report it to banto. A first `/rename` can create a
conversation before any prompt, so a pane started with `n` stays a "new session"
tile until banto can bind it from the index and presence lock (agy 1.6.1 on Windows
and macOS, against a stand-in model). For each waiting pane:

- Until its first prompt report, every index id is collected in `known`, even if
  hidden, in another folder, or without a folder. An id first seen after an Enter or
  paste was sent to the pane also enters `late`: that line may have created it.
- The first `working`, non-auth `blocked`, or `done` report fixes `known`. No read
  at all, or a last read before that report that failed, leaves the set untrusted
  and the pane unbound. A read that works after a failed one mends the set, since
  every read holds every id, unless an Enter or paste was sent while the reads were
  failing: an id first seen after that line may be another agy's, made before it,
  or the line's own. A read that fails after such a line costs nothing, since what
  it missed enters `late`.
  A `done` report is latched even if another report follows in the same output.
- An index whose schema is empty is read as one with no conversation, not as a
  failed read; one whose schema holds other tables and not `conversation_summaries`
  is a failed read, so that a renamed table is heard. Measured with agy 1.6.1 on
  Linux and macOS CI runners (Windows not measured): of 72 new agy panes, 6 met a
  read that failed, all on Linux and all with `no such table:
  conversation_summaries`. The file was 0 bytes (5 of them) or 4096 bytes (1), and
  `sqlite_master`, read on the same connection, held no table and no index. No read
  found another table made first: the schema went from empty, to
  `conversation_summaries` alone with its three indexes, to the whole of it. A
  second agy started while a first pane waited made none of that pane's reads fail
  (0 in 72 pairs).
- A candidate is an open, unclaimed row in the pane's folder outside `known`.
  If none fits, once the pane has reported `done`, a row in `late` can be a
  candidate instead. A fresh row takes precedence over a late row. The shell asks
  for presence of both kinds after the set is fixed, including rows hidden from
  the list. The index is read once a second while a pane waits, and just after a
  spawn. The shell passes a read on only when it differs from the last one, so a
  pane's prompt or `done` report, which changes nothing in the index, is decided
  again on the last read.
- Exactly one candidate must fit, and no other pane in its folder may be able to
  own it. Another waiting pane can own a row when it was typed into and has not
  fixed its set, when its fixed set is untrusted, when it took its prompt with no
  Enter or paste seen sent (a member's first prompt, or a key such as Ctrl+M that
  also sends a carriage return), or when that row is outside its known set or in
  its late set. Two candidates or possible owners bind nothing.

**A pane whose current conversation is not known.** agy can switch conversations
inside a pane (`/new`, `/resume <id>`, `/clear`, `/fork`) and a bound pane keeps
its original id. A running agy pane given a key or paste is therefore out of sight
when its key is still a placeholder or the last list read did not find its own
conversation's presence lock held. This uses the list's underlying lock reading,
not the displayed activity overlaid by a hosted pane. No folder comparison is made:
`/resume` can move to a conversation in another folder.

When an agy row is open, no pane is hosted under that row's own id, and at least
one agy pane is out of sight, banto brings a possible holder forward as a solo pane,
marks its tile ` · unidentified`, and explains in the status line that it may hold
the row, that closing it frees the row, and that otherwise the row is open outside
banto. Repeating the request cycles through possible holders.
For `B` on an unassigned row and staging a saved Brigade whose Director has no pane,
banto reads that row's presence again before deciding; the event waits for the
answer. Enter attempts the resume and uses the shell's fresh `AlreadyRunning` answer;
`x` on a row without a pane uses the list reading. If the shell refuses a Director
open, the possible holder comes forward as a solo pane and the explanation is on the
status line only. Neither the guard nor a refusal proves which pane holds the row.
Claude and Codex rows do not use this rule.

Limits of the binding and guard:

1. A different agy in the same folder can create an open row during the binding
   window; if it is the only candidate, banto can assign its id to the wrong pane.
2. A pane bound before an internal conversation switch retains its original id:
   its tile name, the row it is shown as, and the Director record of a Brigade it
   leads stay as they were when it was opened or joined. banto cannot read which
   conversation it switched to, including across folders.
3. The out-of-sight test uses the last list read for a pane's original lock: a stale
   or unreadable reading may name a pane unnecessarily or fail to notice a switch
   until a later reload. The target lock is read again for `B`, staging and resume.
4. A lock that cannot be read is not a positive `open` reading, and a second agy
   can hold the same conversation without its own lock (invariant 4). The guard
   cannot identify or refuse every open conversation. A double resume is separately
   refused when the pre-resume presence read is positive.
5. A pane that moved away from its own conversation leaves the out-of-sight set when
   another agy, outside banto, opens that conversation: its own lock then reads held
   again.
6. When the index row of a conversation that was not renamed first appears was not
   measured: seen before the pane's first prompt report it is in `late` and binds at
   `done`, seen after it binds as a fresh row. Whether agy holds the presence lock
   between a `/rename` and the first prompt was not measured either; nothing rests
   on it, since a late row is taken only after `done`, when the renamed row was seen
   open.

**The new-session dialog follows `agents`.** It offers only the products `agents`
enables whose sessions this machine can list (Claude Code, Codex, agy, in that order;
agy on Windows, macOS and Linux), and starts on `default_agent` if that is one of them,
else on the first ("The new-session dialog"). With `agents = "codex"` the dialog
offers Codex alone, and its starting product is Codex rather than Claude. This changes
Claude's and Codex's behaviour too: before, the dialog always offered both. When that
leaves nothing (`agents = "agy"` where agy cannot be listed) the dialog offers Claude
Code and Codex as before.
