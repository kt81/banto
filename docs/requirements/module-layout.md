# Module layout

Four crates, split along the TEA / sans-IO boundary
(`docs/DISCIPLINE.md`) — `banto-core` is UI-free *and* I/O-free; the
provider/status/store/config modules once sketched here as
`banto-core` submodules live in `banto-io`, not there:

```
crates/
├─ banto-core/          # pure: Event -> State + Cmd (TEA/sans-IO), no I/O — app/engine/model/status/screen/program_state/codex_model (a family word → a Codex slug)/search/replay, listing (the row `list --json` prints, and its refusal texts), agy_bind (which conversation a new agy pane made: the rule that matches it to one row of agy's index, or to none) and archiving (the ids `archive` reads and the line it prints)
├─ banto-io/            # the outside world: everything that touches a filesystem, spawns a process, or talks to sqlite
│  ├─ provider/         # SessionProvider trait + claude_code impl (JSONL) + codex impl (sqlite)
│  ├─ status/           # live state (sessions/<pid>.json + PID liveness) — Claude Code only so far
│  ├─ store/            # rusqlite: groups/pins/archived, brigades, UI preferences; migrations, and backup.rs (the copy taken before one), and ledger.rs (everything the list needs from the store, in one read)
│  ├─ watch/            # filesystem watching (notify) for live TUI updates — `LiveWatch` (debounced reload trigger) + the raw change source
│  ├─ data_dir.rs       # banto's own data directory (default `dirs::data_local_dir()/banto`, or the one the operator names): where each working file lives, the database included, and the sweep of ended members' files
│  ├─ instance_lock.rs  # the exclusive lock beside the database that keeps a second banto UI off it, and its pid sidecar
│  ├─ file_identity.rs  # which directory or file a path leads to by the filesystem's own identity: the agent-home check, and the executable a UI resolved at start
│  ├─ claude_home.rs    # the Claude Code home root + its projects/sessions subdirs
│  ├─ codex_home.rs     # the Codex home root + its threads/logs db paths and rollout tree
│  ├─ codex_catalog.rs  # the model catalog compiled into the installed Codex: `codex debug models --bundled` behind a trait, bounded by a timeout
│  ├─ agy_home.rs, agy_index.rs, agy_presence.rs  # the Antigravity CLI: its home's paths, the conversation index read without writing to it (and the `file://` URI → path conversion), and whether a conversation is open, read from its presence file without taking a lock; `provider/agy.rs` turns the index into the list's rows (Windows only)
│  ├─ pty.rs            # PTY host abstraction (portable-pty)
│  └─ config.rs         # config.toml: loading it, and where it is looked for (--config/BANTO_CONFIG/XDG/~/.config/dirs::config_dir)
├─ banto-tui/           # rendering from &State (ratatui, no terminal backend) — view (session list, summary), paint (vt100 screen → buffer cells), render_modal, strip (title status for tiles and bench rows; the Director’s stage line), hints, text
└─ banto/               # bin: clap subcommands (banto, banto _mcp, banto _hook, banto list, banto archive, ...), the one UI's event loop and executors
   ├─ main.rs           # clap CLI and dispatch
   ├─ exe.rs            # the banto executable, resolved once at UI start with its file identity, and re-checked at each member open
   ├─ build_info.rs     # what `banto --version` prints: package version, build commit, database schema
   ├─ single_instance.rs # the claim `main`'s UI arm makes on the database before opening the store, and what a refusal or an unchecked claim says
   ├─ startup.rs        # where config, database, data dir and the agent homes are (and what a child is handed)
   ├─ session.rs        # discovery + activity classification into list rows, and the store loaders the list needs (pins, groups, archive, hidden members, Directors)
   ├─ launch.rs         # how an agent is started: AgentLaunch argv per product (`SessionStart`: a resume carries no model or effort, a creation may), CodexBrigade's `-c` overrides, [agent_binaries] selection, OpenContext, and `is_live` — the double-resume guard
   ├─ embedded/         # the UI: event loop + executors (emporium.rs), per-pane PTY handling, crossterm conversion, paste synthesis
   ├─ list_json.rs, archive_cli.rs, ledger_cli.rs # `banto list --json`, `banto archive` / `unarchive`, and what they share: opening the existing database and reading the list
   ├─ help.rs           # the text of the help pages of `banto`, `list`, `archive` and `unarchive`
   ├─ mcp.rs            # `banto _mcp`, the brigade mediation server
   ├─ hook.rs           # `banto _hook`, Codex's SessionStart hook (with briefing.rs, the shared role-briefing renderer)
   └─ codex_trust.rs    # the argv of the one-time approval pane for banto's own Codex hook
```

**The store's schema** is versioned by `PRAGMA user_version`; `store/migrations.rs`
holds one script per version (21 today) and the UI's open applies what is pending,
under the write lock, after a copy of the database (see "Upgrading banto"). An older
build cannot open a database a newer one has migrated: it reports `unsupported database
schema version <n>` rather than guess, with the way out in the same line. v17 dropped `panes`, the map of a session to
its external-terminal pane, which nothing records or reads once banto opens sessions
only in its own panes; any rows went with it. v19 dropped `session_lineage`, the
child → parent links of auto-compaction continuations: Claude Code 2.1.318 and later
compacts in place, in the same file under the same session id, so there is no
continuation to link, and the list no longer hides "superseded" ancestors, so after the
upgrade the ancestors of compactions made before 2.1.318 show in the ordinary list
beside their continuations (the migration took `banto.db.before-v19` first, which still
holds the links). v20 added `brigade_members.consult_title` (nullable; the title the
Director gave a consultation, on the Goinkyo's own row so a dismissal takes it along;
NULL is "no title", which is every consultation filed before v20) and the
`consultations` table (`session_id` primary key, `title`, `ended_at_ms`), where the
dismissal's transaction copies the title before it deletes the row ("Ending a
consultation"). v21 added `brigade_messages.interrupt` (INTEGER NOT NULL DEFAULT 0;
a Director's `interrupt_worker` request, 0 for every message before v21) and
`brigade_messages.interrupt_outcome` (nullable TEXT; NULL until the UI decides, and
non-NULL also means taken; the Worker's `_mcp` later writes over it what its gate
did; "Interrupting a Worker's turn" under "Auto-relay"), with a
partial index on the undecided requests, which the UI looks up every tick. v18 added
`brigade_members.joined_after_id`, the highest message id that existed when the
member joined (0 for a member that joined before v18, which means no bound; it lives
on the member's own row, so a dismissed member's value goes with it, and a migration
that rebuilds `brigade_members` must copy it), and, on `brigades`, `request_text`,
`request_seq` and `request_at_ms`, a Director's open decision request (NULL, 0 and NULL
are "none"; `request_text` holds the constant `open` while one is open; one per
brigade, on `brigades` so that disbanding deletes it; `request_decision`, "Decision
(2026-11-15): a Director can tell the operator it is waiting, without stopping"). v24
added `brigades.request_question` (nullable TEXT; the question a Director attached to its
open request, with that column's lifetime: set by the request, cleared by the answer,
deleted with the brigade; NULL is "no question", which is every request made before v24)
and the `brigade_progress` table (one row per brigade: `stage`, `tasks` as JSON text and
`off_plan`, a column kept and no longer read since 2026-11-30 (a write sets it to `'[]'`),
`seq` counting the writes, `updated_at_ms`), deleted with its brigade and left alone when
a Worker is dismissed ("Decision (2026-11-26): Progress, the decision's question, and the
reading screen").

