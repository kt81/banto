# Activity indicator

1. `sessions/<pid>.json` exists, PID alive, and `status=busy` → **busy**
   (special color, highest priority)
2. `sessions/<pid>.json` exists, PID alive, and `status=waiting` → **waiting**
   (human input is required, whatever `waitingFor` says; only the bell tells a
   dialog apart). A hosted Codex pane that reports `blocked` (OSC 7501)
   is shown as waiting too, and one that reports `working` as busy — laid over the
   row for as long as the report holds ("Codex data sources"). An agy pane's
   `blocked` with `kind=auth` is not read in the first 10 s after its process started
   (agy says it at every start and `idle` after it, usually 50 ms later: "Decision
   (2026-11-14): start-up is not work"); a `permission` or a question is read at any age
3. `sessions/<pid>.json` exists, PID alive, and `status=shell` (the turn ended with
   a background command still running) → **busy** in the list, `banto list`, and
   through the list the counts and marks (a tile says `idle` with a mark: "The
   emporium: hosted panes"); a waiting entry outranks it, a person being needed
4. PID alive with any other status → **alive** (`idle` itself, and unknown upstream
   statuses, which deliberately degrade here): the list's word for a session whose
   process is up and doing nothing
5. Otherwise bucket by jsonl mtime: today / this week / older
   (thresholds and colors configurable)

This is the display of the session list (the list row and its dot, `banto list`'s
tags, and through the display decision `displayed_activity` the counts and marks;
`banto_core::model::Activity`). A tile's word is a separate decision, `pane_word`,
which says busy, waiting or idle and never "alive" ("The emporium: hosted panes",
the bench and title paragraphs). One more step applies to the list for the sessions
banto itself hosts: a row of such a session whose own activity says there is no live
process (step 5, dormant) is shown as live (`Alive`) while the pane lasts
(`App::set_hosted_ids`), since the process is the one banto started; the Codex check
of the logs database runs only on a list reload, which a pane at its prompt never
causes. A busy or waiting activity stands, a reload does not lose it, and ending the
pane gives the row its own word back; the rows of sessions not hosted here, and
`banto list` and `banto list --json` (whose `activity` is this decision's word), are unchanged.
The stricter question "is this session known to be doing
nothing?" — asked by the quit confirmation and the quiet bell (see "The emporium:
hosted panes") — reads the same file the other way round: only `idle` is idle,
`shell` is not (it is told apart as *background*, not idle for that one reason
only), and an unrecognised status is not either, so the list's drawing and the
decision still agree about `shell`; a tile says the same fact in more words (`idle`
with the mark `bg`) and the quit prompt names the command ("Is it idle? (the quit
question)"). (Why `shell` shows busy in the list: the operator
restarted banto without knowing a command was still running in a pane that said
"alive".) The relay, which asks whether a member can be nudged, still treats `shell`
as idle enough: the turn has ended and the member can take a message; it never
nudges a `waiting` session, `dialog open` included. The same classification without its last step, the
transcript's age (`live_activity`), is what the marks, the count and the bell read
for a member with no list row, and what its tile reads through the shell's sample: a
Claude Worker that has not run a turn has a live file and no transcript, so it is
read from the file as the relay read it this tick, and goes with the tick that does
not see it. A Director's row is the one place a brigade's attention shows in the
list: its dot reads Waiting whatever its own state while its brigade is marked
("Attention"); the row's activity itself, which the tile's word and the decisions
read, is untouched. The raw status stays visible in one place: the `brigade_status`
MCP tool prints the live file's own word (`busy`, `waiting`, `idle`) for a Claude
peer, and for `shell` `idle (background command running)`, since the bare word told
a Director nothing and `idle` alone would say nothing is running.

Watch `projects/` and `sessions/` with `notify` for realtime updates — plus,
when a Codex home resolves, its rollout tree and filtered name-index events
(see "Codex data sources" above).

An access is not a change: an event that only reports a file or directory being
opened, read or closed triggers no reload under any watched root. `notify`'s
inotify backend reports every open, and while those were forwarded a reload's own
reads of these trees re-armed the next one — measured on WSL on 2026-11-21, banto
reloaded the whole list about every 265ms with nothing being written, and each
reload cleared the sidebar's pending double-click. The Windows backend asks for no
access notifications, so the loop never existed there. The filter is a deny-list
of access events, not an allow-list of create, modify and remove: what other kinds
the Windows and macOS backends send is not established, and an allow-list could
drop a real change there. On Linux a write still arrives as a modify as well as a
close-after-write.

