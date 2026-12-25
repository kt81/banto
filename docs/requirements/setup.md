# `banto setup`

`banto setup` asks a few questions on the terminal and writes `config.toml` from the answers.
It is optional: with no file banto uses its defaults ([Configuration](../configuration.md)).
The command takes no arguments of its own, and its text is English in ASCII. `banto setup --help`
is its manual. It opens no database and starts no agent, `crit`, `git` or network connection.

The modules: `banto_core::setup` (the questions and what each answer changes),
`banto_io::config_edit` (the edit and the write) and `setup.rs` in the `banto` crate.

## The file

It is the one file banto reads: `--config`, else `$BANTO_CONFIG`, else the usual place. A file
named there that does not exist is made; elsewhere in banto that is an error. A file that cannot
be loaded stops the command with the error start-up gives, before any question, and so does
`BANTO_CONFIG` set to nothing. A file that loads but that start-up refuses all the same (an empty
`data_dir` or `db_path`, say) stops it too, with start-up's reason.

## What it looks for

Claude Code, Codex and agy, each one that `agents` leaves on: at its `[agent_binaries]` entry if
there is one, else on `PATH`. Each is printed with the path found or as not found, so that a
program from somewhere unexpected (a Windows one seen from WSL) is noticed. With none found it
says how to name one and ends without writing. `crit` is looked for on `PATH`. A pane's `PATH`
can differ from the command's (on Windows a pane takes it from the registry), so what a pane
finds can differ too.

## The questions

Enter keeps what the brackets show: the value in force, or the built-in one. A choice is answered
by its number or its word, `y`/`n` questions by `y`, `yes`, `n` or `no`; anything else asks
again, as does a line with a control character in it (only Windows can hand one over). Free text is taken as typed, with the surrounding spaces dropped: nothing checks a model,
an effort or a URL, and none is suggested. What was typed before a question appeared is thrown away.

Under Unix (Linux and macOS) a line is edited with Backspace and Ctrl+U (clear it), and at its end
only: the arrow keys and Tab do nothing, and neither do Ctrl+W, Ctrl+Z and Ctrl+\, with which the
terminal's own editing takes back a word, suspends and quits. Ctrl+C, or Ctrl+D on an empty line,
is not Enter: it cancels. On Windows the line is the console's own, edited as there; Ctrl+Z on an
empty line is the end of input and cancels, and Ctrl+C ends the program as the console does. A
banto started by something that turned Ctrl+C off (`start /b` in `cmd`, for one) is not ended by
it, as no program would be: what was typed on the line is dropped though it stays on the screen,
and Ctrl+Z on an empty line still cancels.

| Question | Key | Asked |
|---|---|---|
| Which agent do you use most? | `default_agent` | when there are two or more to choose from; with one, that one is used and said |
| Which agent should a Worker be? | `[brigade] worker_agent` | always |
| Customize the Worker, Goinkyo and Planner? (`y/N`; reworded as a change when something is already set) | none | always |
| Use shared memory? | `[memory] enabled` | always |
| Sync repository (optional) | `[memory] sync_repository` | after a typed `y` to the one above |
| Review plans with crit? (`y/N`) | `[brigade] plan_reviewer = "crit"` | when `crit` is found and the key is not set |

Enter all the way through is at most five questions: four without the `crit` one, and one fewer
with a single agent.

*Choices.* The first question offers the agents found, agy only on a system where the
new-session screen lists it. The role questions offer `inherit`, the agents found that can fill
the role on this system, and, for a Worker, `select`. A value already configured stays among the
choices when its program is not found, but not when `agents` turns it off, since banto starts
no such agent. A role question whose value is turned off still shows it in the brackets, says
that it is turned off, and keeps it on Enter.

*Shared memory.* The question says what it is and that it is apart from each agent's own memory.
The sync question says that it is optional, that shared memory works on this machine without it,
that it wants a private Git repository, and how to skip it: it is not checked against the
network (`banto memory sync` does that). A repository already set is shown without any password
and Enter keeps it. When shared memory is already on and Enter leaves it so, the sync question is
not asked; one line shows the repository, or that there is none, and how to change it. `n` turns
shared memory off and leaves the memories and `sync_repository` where they are.

*crit.* `n` writes nothing: the key has no value for "none". When it is already set, one line says
so and that removing the line stops it.

### On a `y` to customizing

At most ten more questions, each kept by Enter.

| Role | Asked, in order |
|---|---|
| Worker | model, effort |
| Goinkyo | agent (`goinkyo_agent`), model, effort, when the Director consults it on its own (`goinkyo_consult`: `off`, `disputes`, `design`, `decisions`) |
| Planner | agent (`planner_agent`), model, effort, whether the Director opens one on its own (`planner`: `auto`, `off`) |

- A model and an effort go to the table of the product that fills the role
  (`[brigade.claude]`, `[brigade.codex]`, `[brigade.agy]`).
- Where the role is `inherit`, the product is the one it comes to with the agent of the first
  question as the Director, and the question says so. `inherit` follows the Director at run
  time, not `default_agent`.
- With `worker_agent = "select"` the Worker's two are not asked: each addition asks for them.
- An agy Goinkyo or Planner has no effort key, so none is asked.
- With `director_prompt` empty, `goinkyo_consult` and `planner` do nothing, so neither is asked.

## Colour

The text is coloured so that its kinds are told apart at a glance: headings, paths, the agents
(in the session list's colours), a found or missing program, the question, a choice's number,
word and meaning, the bracket that Enter takes, warnings, what was written, old and new values,
the preview of a new file and the commands to run afterwards. Apart from the agents' colours the
16 ANSI colours are used, so the terminal's theme applies. Colour only adds escape sequences:
the text is the same without it, and the file written never has any. Each piece is reset on its
own line, so what is typed is not coloured and a run that stops leaves nothing set.

There is none where `NO_COLOR` is set to a non-empty value or `TERM` is `dumb`. On Windows there
is also none where the console will not turn escape processing on and `TERM` is unset; with
`TERM` set and not `dumb` it is taken to understand the sequences (crossterm's check). On
standard error only `banto setup:` is marked, when that is a terminal.

Text that did not come from banto is not printed as it is: a control character in a path, a
configured value or an error that repeats one is printed as `?` (a newline or a tab in an error
message stays).

## What is written

- A new file gets every choice answered, built-in values and `enabled = false` included, so
  Enter all the way still makes a file. `default_agent` is in it even when it was not asked.
  A question that was not asked writes nothing else, and free text is written only when typed.
  The file starts with a comment: that `banto setup` wrote it, that every key is optional and
  where they are described.
- In a file that is there, only an answer that changes what is in force is written.
  `default_agent` is written when the answer, however it was given (typed, Enter, or the one
  agent found), is neither what the file already names nor the agent the new-session screen
  would start on now.
- A free-text value left to Enter is not written, so a later build's default applies.
- No key is removed, and no answer empties one, since Enter keeps. Clearing a setting is done
  by editing the file.

Before writing, the command shows the whole of a new file, or each changed key with its value
before and after (a sync repository without any password, saying so when one was hidden), and asks `Write it? [Y/n]`; Enter is
yes. With nothing to change it says so and asks nothing.

### Safety of the write

- Only the keys being set are touched. Other lines, comments (one at the end of a changed line
  included), their order, CRLF endings and a byte-order mark stay. A table the file has no
  heading for is appended at its end. A new top-level key follows the last one there; in a file
  with none, it goes below the leading comments, above a comment that sits directly on the first
  table.
- The text about to be written must load as exactly the old settings with the answers applied,
  and every line of the old file other than a changed value's must still be in it, in order.
  Where that fails, or the file writes a table on the way to a key inline
  (`brigade = { ... }`), nothing is written: the lines to set are printed to be added by hand,
  saying that top-level keys go above the first table, and that keys of a table the file has go
  in it rather than under a second heading.
- A file that changed while the questions were on screen is left alone; run the command again.
- The new text replaces the file in one step. On Unix the file's permissions are kept.
- A symlink stays one: the file it leads to is written.
- A file inside `~/.claude`, `~/.codex` or `~/.gemini`, by name or through a link, is refused.

## Afterwards

After a write it says which file, and that banto reads it at its next start, then, where they
apply, one line each, run by nobody:

- `banto agy install`, when some role or the first question is agy and agy is not set up;
- `banto memory sync`, when this run set or changed the sync repository;
- `banto memory import`, when shared memory was off and is now on. It comes after the sync
  line: notes imported before the first sync may end up there twice.

## Exit codes

| Code | When |
|---|---|
| 0 | written, or there was nothing to change |
| 1 | no terminal on standard input and output, no agent found, a config file that cannot be used or written (changed meanwhile, or only editable by hand), or one inside an agent's home |
| 2 | wrong usage |
| 3 | `n` at the confirmation, or a question cancelled ("The questions"); nothing was written |

## Keys it does not ask about

| Key | Why |
|---|---|
| `workers`, `max_workers` | a Director can add Workers later |
| `worker_autocompact`, `relay` | the defaults work; worth changing only once they get in the way |
| the permission modes (`worker_permission_mode` and the like) | away from the default `auto`, a member stops to wait for approval more often |
| the role prompts (`director_prompt` and the like), `planner_tools` | not something to write at a one-line prompt |
| `worker_profiles` | named tables do not fit a question |
| `message_log` | it keeps the full text of conversations in a file; for someone who knows that and wants it |
| `request_attention`, `notify` | on by default, and a terminal that cannot notify ignores it |
| `keys.prefix`, `[activity]` | taste, with nothing to decide up front |
| `agents`, `[agent_binaries]` | detection is enough, and a failure says what to do |
| `db_path`, `data_dir` | changing them moves nothing, and banto opens an empty list |

## Decisions (2026-12-24)

- *The name is `setup`.* `init` reads as initializing the directory one is in.
- *It edits a file that is there*, rather than only writing new ones, so that it can be run
  again to change an answer. Writing the file anew would lose comments and keys it does not ask
  about.
- *Answers are numbers or words typed on a line*, not a menu moved with arrow keys. The words
  are accepted too because the numbers depend on which agents were found.
- *Under Unix banto reads the line itself.* It puts the terminal in raw mode for the one line,
  and so does `banto memory sync` for its question. Left to the tty, a Backspace after a
  full-width character takes one byte of it where the tty was not told its input is UTF-8, and one
  column of it on screen anywhere. One limit is kept: a Backspace back over a wrapped line leaves
  the upper row's text on screen, as the tty's own editing does; the answer is right. Raw mode is
  put back at every end inside the process, but not when a signal from outside kills it at a
  question. With SIGHUP ignored, closing the terminal at a question leaves the process running at
  full CPU, since crossterm's reader does not return at a hangup. Both are accepted.
- *On Windows the console reads the line.* The fault above is the Unix tty's. Under ConPTY, banto's
  raw reader lost `・`, `×` and `✗` written as UTF-8, as a paste gives them, where the
  console's own reading keeps them, and it left the upper row on screen at a Backspace across a
  wrap, where the console goes back up.
- *No model or effort is checked or suggested.* What they accept belongs to the agent and
  changes with it, so banto passes them as typed.
