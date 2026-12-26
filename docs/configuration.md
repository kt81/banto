# Configuration

[README](../README.md) · [日本語](configuration.ja.md)

`config.toml` is optional, and a missing one means defaults. A file that is there
must parse (valid TOML, and a known key given a value of the right type that it
takes: `relay = "typo"` is refused like `relay = 5`), or banto prints the error,
with its line and column, and does not start; unknown keys are ignored. The first hit wins:
`--config <path>` or `$BANTO_CONFIG` (both must also exist, except for `banto setup`, which
makes the file), then
`$XDG_CONFIG_HOME/banto/config.toml` and `~/.config/banto/config.toml` when they
exist, then the default `dirs::config_dir()/banto/config.toml` (`%APPDATA%\banto\`
on Windows).

`banto setup` asks a few questions and writes this file. A file that is already there is edited:
your comments and the other lines stay, only what an answer changes is written, and no key is
removed. It shows the result and asks before writing. `banto setup --help` says the rest.

```toml
db_path = "..."                        # optional override; an empty value is a startup error
# Where banto keeps its database and working files; `--data-dir` and `$BANTO_DATA_DIR` win. Keep it
# above the first [section], or it is read as brigade.data_dir and silently ignored.
# Changing it moves nothing: banto opens an empty database in the new place.
data_dir = "D:/banto-data"

# "all" (default) | a comma-separated list of "claude", "codex" and "agy": which products
# banto indexes. agy is listed on Windows, macOS and Linux, and can be a Brigade's Director, Worker,
# Goinkyo or Planner there (the word "agy" is accepted everywhere).
agents = "all"
# The product the new-session screen (`n`) starts on: "claude" (default), "codex" or "agy". One
# the screen does not offer (left out of `agents`, or not listed on this OS) is no error: it starts
# on the first it offers. Like data_dir, keep it above the first [section].
default_agent = "claude"

[agent_binaries]      # a product's binary, when it is not on the PATH
claude = "C:/tools/claude.exe"
codex = "C:/tools/codex.exe"
agy = "C:/tools/agy.exe"

[activity]
today_hours = 24   # activity-dot bucketing
week_days = 7

[brigade]           # Director/Worker brigades
workers = 1         # Workers auto-spawned per brigade (1..=8)
max_workers = 16    # add_workers stops at this many Workers in a brigade
worker_agent = "inherit"   # "inherit" (the Director's product) | "claude" | "codex" | "agy" | "select" (a picker: agent, model, effort)
# A Worker's auto-compact window, passed on every launch: "auto", an integer
# 100000..=1000000, or "" (no flag). Codex takes only a token count. Directors and Goinkyo never get it.
worker_autocompact = 250000
relay = "auto"      # "auto" | "manual" — the wake-up nudge engine
# Read and approve a Plan version in crit: on the F5 screen, o opens the version in crit,
# and finishing the review there approves it or sends your comments to the Planner. Needs
# crit on the PATH. Leave the key out for none; "crit" is the only other value.
# plan_reviewer = "crit"
# Append every brigade message, in full, to <data dir>/logs/brigade-<id>.log. The
# file holds real conversation content and is never rotated or deleted: don't commit it.
message_log = false
# Role briefings for each member. {brigade}, {token} and {peers} are substituted;
# "" launches with no briefing. The defaults are policy you may change.
director_prompt = "..."
worker_prompt = "..."
# How readily a Director consults the Goinkyo unprompted: "off" (only when you ask)
# | "disputes" | "design" | "decisions", each adding to the one before. It is only
# an instruction in the Director's briefing, and does nothing if director_prompt is empty.
# A Claude Director needs a banto restart after an edit; a Codex Director's hook re-reads
# it at its next session start. A running Director never sees a change: tell it in its pane.
goinkyo_consult = "design"
# Which product a Goinkyo runs as: "inherit" (its Director's own; an agy Director's on
# Windows, macOS and Linux only, else Claude) | "claude" | "codex" | "agy" (Windows, macOS
# and Linux only; builds before this word refuse the file).
# Its model and effort are goinkyo_model and goinkyo_effort under its product's table.
goinkyo_agent = "inherit"
# When a Director opens a Planner: "auto" (when work spans several errands and its scope
# or completion is not settled in your words) | "off" (only when you ask). Like
# goinkyo_consult, it does nothing if director_prompt is empty.
planner = "auto"
# Which product a Planner runs as: "inherit" (its Director's own; an agy Director's on
# Windows, macOS and Linux only, else Claude) | "claude" | "codex" | "agy" (Windows, macOS
# and Linux only).
# Fixed when the Planner is opened; an open Planner is not moved by an edit.
# Its model and effort are planner_model and planner_effort under [brigade.claude]
# or [brigade.codex].
planner_agent = "inherit"
# The Planner's role text, which replaces Claude's own system prompt (a Codex Planner gets
# it through banto's hook instead) along with a paragraph banto always adds; {brigade} is
# substituted, and "" leaves that paragraph alone. The default is in English and tells the
# Planner to answer in your language.
planner_prompt = "..."
# A Director's request_decision also marks its row and rings. false: the tag only.
request_attention = true

# What only one product reads lives in a table of its own, below every plain [brigade]
# key above: a plain key written under one belongs to that table, and banto refuses to
# start on one of its own keys written there. Model, effort and permission mode go to a
# NEW Worker or Goinkyo, only at creation; "" passes no flag. The old flat spellings under
# [brigade] still work, and the table wins when both are set.
# Example profile (uncomment the whole table to use it):
# [brigade.worker_profiles.senior-coder]
# agent = "claude"
# model = "opus"
# effort = "xhigh"

[brigade.claude]
worker_model = "sonnet"          # --model
worker_effort = "high"           # --effort (low | medium | high | xhigh | max)
worker_permission_mode = "auto"  # --permission-mode
# Fable and max are opt-ins, not the built-ins: Fable bills usage credits on some
# plans, and Claude cannot save max, so a restart drops it.
goinkyo_model = "opus"
goinkyo_effort = "xhigh"
goinkyo_permission_mode = "auto"
planner_model = "opus"
planner_effort = "xhigh"
planner_permission_mode = "auto"
planner_tools = "Read,Grep,Glob"   # --tools: the built-in tools it gets, besides banto's own

[brigade.codex]
worker_model = "terra"           # a slug, or a family word resolved to its newest slug
worker_effort = "high"           # -c model_reasoning_effort
goinkyo_model = "sol"            # a Codex Goinkyo's model; "" = Codex's own default
goinkyo_effort = "xhigh"         # a Codex Goinkyo's -c model_reasoning_effort; "" = none
planner_model = "sol"            # a Codex Planner's model; "" = Codex's own default
planner_effort = "xhigh"         # a Codex Planner's -c model_reasoning_effort; "" = none

[brigade.agy]                    # an agy Worker, Goinkyo and Planner (Windows, macOS, Linux); passed as written, to a new conversation only
worker_model = "gemini-helium-high" # --model; "" = agy's own default
worker_effort = ""               # --effort; "" = none
worker_mode = "auto"             # --mode; "" = none
goinkyo_model = "gemini-4-neon-high"   # an agy Goinkyo's --model; "" = no flag
planner_model = "gemini-4-neon-high"   # an agy Planner's --model; "" = no flag

[keys]
prefix = "C-b"      # pane prefix chord; a backslash is written 'C-\' or "C-\\" in TOML
                    # on macOS/Linux, portable chords are a-z except i and m, space, \ ] ^ _ and their digit twins 4-7
kitty_keyboard = "auto" # macOS/Linux: ask for Shift+Enter by the kitty keyboard protocol. "auto": in Windows Terminal; "on": in any terminal (ssh); "off"

[attention]
notify = "osc777"   # a desktop notification (OSC 777) with each bell; terminals without it ignore it. "off": the bell only

[memory]
enabled = false   # true: sessions of one project share notes through banto's memory_* tools; banto reads it at start
# sync_repository = "git@github.com:you/banto-memory.git"  # a private Git repository for `banto memory sync`
```

With the kitty keyboard protocol asked for (`kitty_keyboard`), a keypad's `,` types `.`, and Ctrl with a key whose character is not ASCII (Ctrl+C on a Russian layout, Ctrl+é on AZERTY) types that character. `kitty_keyboard = "off"` is the way out, at the price of Shift+Enter in Windows Terminal.

When banto writes a notification, the banner names the session or brigade by its title, and the terminal needs the OS's notification permission.

banto uses `CLAUDE_CONFIG_DIR` and `CODEX_HOME`, or `~/.claude` and `~/.codex` when unset, just as the agents do. agy has no variable: its home is always `~/.gemini/antigravity-cli`. Set these variables before starting banto. The UI refuses relative paths because panes can have different working directories; `list` and `versions` accept them. The former `claude_home` and `codex_home` configuration keys are refused with migration instructions.

A leading `~` is your home directory in `db_path`, `data_dir`, the `[agent_binaries]` entries, `--config`, `--data-dir`, `$BANTO_CONFIG` and `$BANTO_DATA_DIR`. banto expands it itself, because PowerShell hands `~/x` over as typed. `CLAUDE_CONFIG_DIR`, `CODEX_HOME` and `~user` are not expanded. If no home directory can be found, a `~` is a startup error; write `./~/x` for a directory really named `~`.
