# Decision (2026-12-02): the session list is reached by commands

**An agent or a script reads and changes the session list through `banto` commands:
`list --json` to read it and `archive` / `unarchive` to change it.** Four choices
make that so, each with its reason; what the commands do is written in "The session
list from a script".

1. **Commands, not an MCP server.** *Why:*
   - A server has to be registered in the configuration inside each agent's home,
     where banto may not write (`AGENTS.md`, invariant 1). The operator would edit
     each product's configuration by hand, which is more knowledge of the harness
     than banto asks of anyone.
   - A server lives as long as the agent's session and is bound to the schema it
     started with, so after banto is upgraded it would keep refusing until that
     session restarts. A command opens the database, acts and ends, every time.
   - A resumed Claude session keeps the tool definitions recorded when its
     conversation was created ("Brigade (Director/Worker cells)", measured on Claude
     Code 2.1.334, for banto's own server). That a server the operator registered
     behaves the same is inferred and not measured.
   - The operator types the same command at a PowerShell prompt.
   - What a server alone would give is two things: tools an agent finds without
     being told, and use by an agent with no shell. Neither applies to Claude Code or
     Codex. The operations are plain functions, so a server can be put over them
     later.
2. **No filters.** `list --json` prints the whole list and the caller narrows it with
   `jq` or `ConvertFrom-Json`; the help page says so and shows the one of the OS the
   binary was built for (PowerShell on Windows, bash with `jq` elsewhere), and points a
   reader of another shell at the keys on `banto list --help`. *Why:* every flag is a
   promise to programs, and these commands are the first machine-facing promise banto
   makes; the caller can already state any condition. If the same condition is asked for
   three times, that one condition is added, and not before.
3. **No skill; the help is the manual, one page per command.** An operator who wants
   agents to use it adds one line to their own `CLAUDE.md` or `AGENTS.md` that points
   at `banto --help`. *Why:* the help is the binary's own text, so it cannot differ
   from the command, and a test fails when it stops naming a key the commands print. A
   skill is a copy that has to be installed by hand for each product and goes stale
   after it is installed, and banto cannot install one, since it may not write into an
   agent's home. Each page is written for a reader who has never seen banto and is
   complete for its own command: `banto --help` for the one job in its example (reading
   the list, narrowing it, archiving the ids, and undoing it), and `list`, `archive` and
   `unarchive` each for what they print, their exit codes and what they refuse. Split
   on 2026-12-03 from one page that held all of it, so that a reader needing one
   command reads that command's page. `banto --help` stays within 40 lines and names
   the other three; an option is described on one line on every page.
4. **The commands refuse what the list does not show.** An id has to be a row of
   `list --json`, which is the UI's list at its widest level; any other id is
   refused (exit 4) with nothing written. *Why:*
   - The commands do what the list does and no more, and the `d` key has no further
     guard, so the same rule leaves nothing to get around.
   - A narrowing such as "the sessions of this directory" would always catch that
     brigade's Workers. A current member is not in the list, so an agent that narrows
     wrongly cannot break the brigade.
   - A Director's row and a live row are accepted because the `d` key accepts them
     (2026-12-02).

*Rejected:*

- **Doing nothing.** Archiving was a key on one selected row, so clearing many old
  sessions took a key press each, and an agent asked to do it had no way to. Writing
  the database by hand needs the schema and goes around the store's own functions;
  for groups it can put one session in two groups, which the store's replace of a
  session's membership prevents.
- **Tools on the brigade's `_mcp` server.** Only a member of a brigade has that
  server, and it is bound to the member's identity; the session that needs to tidy
  the list is usually in no brigade.
- **Selecting several rows in the UI.** It serves the operator at the keyboard and
  not an agent or a script, and leaves the operator to select by eye what a one-line
  condition says exactly.
- **A skill.** Choice 3.

*Left out of scope:* writing groups and pins. The UI reads pins and groups once at
start, not at each reload as it does the archive marks, so a command that wrote them
would show nothing in a running UI until a restart. They wait for a change that makes
the UI re-read them at a reload.

*Not measured:* that a write to the database alone reaches a running UI promptly; the
reload is caused by agent-home changes and the UI's own actions, not by that write.
Said as a limit in "The session list from a script".
