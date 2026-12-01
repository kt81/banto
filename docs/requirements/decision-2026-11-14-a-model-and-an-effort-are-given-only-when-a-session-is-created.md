# Decision (2026-11-14): a model and an effort are given only when a session is created

Decisions of the operator, 2026-11-14, about what banto tells an agent to run on.
Their behaviour is written out under "Brigade" ("Formation", "Config": "Model and
effort: only when a session is created"); this entry records what was decided, why,
and what it replaces.

*What prompted it.* He changes the model inside his Codex sessions to a newer one,
and every banto restart put them back on `gpt-5.6-terra`: banto passed `-m` on every
launch, a resume of an existing session included, from a default
(`worker_model_codex`) written into its code in August.

1. **A default value has two levels:** the config file's value if the file sets one,
   else banto's built-in. Each key stands alone: setting one product's key leaves
   the other product's built-in as it was.
2. **A model and an effort are passed only when a member's session is created.**
   Re-opening an existing session passes neither, for either product, without
   exception. *Why:* a flag-less resume restores what the session last used,
   including what he changed inside it, and a flag on a resume would overwrite that.
   He considered an exception for Claude's effort (Claude does not remember it per
   session) and decided against it after learning that an Enter in Claude's
   `/effort` or `/model` picker saves to his own Claude settings: what a session is
   on is then his to say, not banto's.
3. **The built-ins name no version.** Claude Worker `sonnet` / `high`, Codex Worker
   `terra` (the family) / `high`, Goinkyo `opus` / `xhigh` (*superseded on
   2026-11-23:* this item first said `fable` / `max`; "Decision (2026-11-23)"
   below); the Director gets nothing
   (`BrigadeConfig` has no `director_*` setting: that session is the operator's own,
   started and restarted outside banto's control). *Why:* a version written into the
   code goes stale, as `gpt-5.6-terra` did when 6.1 came out. A test keeps a digit
   out of the three model built-ins.
4. **A Codex model may be given as a family word,** and banto resolves it to the
   newest slug of that family when the Worker is created. *Why:* Codex has no alias
   or "latest" for `-m` (below), so without this a family could only be named by a
   version.
5. **With `worker_agent = "select"` the picker (agent, model, effort) opens on the
   agent chosen last time, with that agent's defaults,** and its words say whether a
   brigade is being formed or a Worker added. With any other value there is no
   picker.

*Status (2026-11-14): the rule quoted here is superseded by this entry, as far as
the model and the effort go.* It was recorded in the commit messages of `46f2b8a`
(2026-07-25, "worker model on resume") and `c34512f` (2026-08-06, "let a resumed
member keep the model and effort its role is given") and in a comment on the
engine's `RoleLaunch`, not in this document; the sentence is kept as `c34512f` wrote
it: "Both are properties of the role, and banto's configuration is authoritative for
what a member is on every launch, the same as `permission_mode` and
`disallowed_tools` already were." What prompted it: on 2026-07-25 a resumed Worker
came up on the operator's own default model instead of the brigade's configured one
(Opus 5 Workers on WSL), and on 2026-08-06 a Goinkyo configured for `max` reported
`xhigh` after a restart, because nothing passed its effort again. Measured then,
claude 2.1.223: `--effort low` once, then resumed with no flag, reverted to the
operator's global effort setting; `--model haiku` once, then resumed with no flag,
stayed on Haiku. `permission_mode` and `disallowed_tools` are not superseded: they
are the role's, are still passed on every launch, a resume included.

*Facts behind it, by where they come from.*

- *Read in Codex's source at tag `rust-v0.168.0` (not run):* a flag-less `codex
  resume` restores the model and the reasoning effort recorded for the thread (the
  `threads` row, `model` and `reasoning_effort`); `-m` on a resume overrides that,
  and core then writes the new settings into the rollout at once, so the in-session
  choice is gone from the record; an effort-only `-c model_reasoning_effort` on a
  resume also counts as an override and drops the thread's model; there is no alias,
  family name or "latest" for `-m`: the string must start with a slug in Codex's
  model catalog, and an unknown one is sent to the API as it stands (a warning in
  Codex's log, no error at start); `/model`'s Enter writes Codex's own config.toml
  (`model` and `model_reasoning_effort`, a new global default), while `s` in the
  picker and `/model <name>` change the session only.
- *Stated in Claude Code's docs and read in its 2.1.323 bundle (not run):* a resumed
  session keeps the model its transcript last used (the bundle's resume module
  exports `lastTranscriptModel` and `restoreModelFromSession`); effort is not
  restored from the session: it comes from the user's own Claude settings, saved per
  model, then the model's default; an Enter in `/effort` or the `/model` picker
  saves the level to those settings, `s` applies it to the session only, and
  `--effort` is for one run. The one measurement already in the repo (the paragraph
  above) agrees.
- *Measured on this machine, 2026-11-14:* `codex debug models --bundled` exits 0 in
  about 50 ms (84 to 107 ms in four later runs, one of them with an empty
  `CODEX_HOME` and an unreachable proxy and the same output, so it needs no network
  and no auth) and prints one line of JSON, a `models` array of 12 objects carrying
  `slug`, `visibility` and `priority` among many other fields; with it `terra`
  resolves to `gpt-6.1-terra`. And after this build was started, every member of the
  running brigade was resumed with no model flag and no effort flag (seen in the
  process list).

*Consequences, stated plainly.*

- A Goinkyo resumed after a banto restart no longer gets the `--effort` it was
  created with (then `max`, built-in `xhigh` since 2026-11-23): its effort then
  comes from the operator's own Claude settings, as the session's model comes from
  its transcript. A level Claude cannot save, `max`, lasts as long as the process.
- The picker's choice is used once and is not stored (only the agent is). A Worker
  whose process died before its session existed is created again from the configured
  defaults, not from what the picker once said.
- Members that existed before this build keep whatever their own records say until
  it is changed in the session: nothing resets them.
- The 2026-07-25 incident above (a resumed Worker on the operator's own default
  model) is not re-tested by this change. Whether Claude Code restores the creation
  model for every session that is resumed is unknown; the docs say a resume keeps
  the transcript's model.

*Not done:* banto keeps no record of what a member was created with, so there is
nothing for a recreated Worker to be recreated from but the configuration; and the
Director has no model or effort setting.

