# Decision (2026-11-14): a model and an effort are given only when a session is created

Five decisions about what banto tells an agent to run on. What each one does is
written in "Brigade" (**Model and effort: only when a session is created**); this
entry keeps what was decided, why, and what was turned down. The item numbers are
cited from elsewhere; they stay.

1. **A default value has two levels:** the config file's value if the file sets one,
   else banto's built-in. Each key stands alone: setting one product's key leaves
   the other product's built-in as it was. Behaviour: the paragraph of "Brigade"
   that begins "`worker_agent` decides which product".
2. **A model and an effort are passed only when a member's session is created.**
   Re-opening an existing session passes neither, for either product, without
   exception. *Why:* a flag-less resume restores what the session last used,
   including what the operator changed inside it, and a flag on a resume would
   overwrite that. Behaviour and the list of creation and resume sites:
   **Model and effort: only when a session is created.**
3. **The built-ins name no version.** Claude Worker `sonnet` / `high`, Codex Worker
   `terra` (the family) / `high`, Goinkyo `opus` / `xhigh` (the reasons for the
   Goinkyo's pair are in "Decision (2026-11-23): the Goinkyo's built-in is `opus` /
   `xhigh`, not `fable` / `max`"); the Director gets nothing: it is the operator's own
   session, made a Director rather than created for the brigade, so there is no
   setting for it. *Why:* a version written into the built-ins goes stale, as a
   pinned Codex slug did when the next release of its family came out. Behaviour:
   the same "Brigade" paragraph as item 1.
   *Update (2026-12-06):* Codex Goinkyo and Planner built-ins are `sol` / `xhigh`; see [the Codex defaults decision](decision-2026-12-06-codex-goinkyo-and-planner-defaults.md).
4. **A Codex model may be given as a family word,** and banto resolves it to the
   newest slug of that family when the member is created. *Why:* Codex has no alias
   or "latest" for `-m`, so without this a family could only be named by a version.
   Behaviour: **A Codex model as a family word.**
5. **With `worker_agent = "select"` the picker (agent, model, effort) opens on the
   agent chosen last time, with that agent's defaults,** and its words say whether a
   brigade is being formed or a Worker added. With any other value there is no
   picker. Behaviour: the formation gate that begins "`[brigade] worker_agent =
   "select"`".

*Rejected: an exception for Claude's effort on a resume.* Claude does not remember
the effort per session, so a resume could have carried banto's. But an Enter in
Claude's `/effort` or `/model` picker saves the level to the operator's own Claude
settings, so what a session is on is the operator's to say, not banto's.

*Rejected: passing the configured model and effort on every launch, a resume
included,* as `permission_mode` and `disallowed_tools` still are (they answer who is
there to click "allow" and what the role may attempt, not what the session thinks
with). It keeps a resumed member on the brigade's configuration, which a flag-less
resume does not always do: a Worker can come up on the operator's own default model
instead of the brigade's, and a Goinkyo configured for `max` can come up on `xhigh`.
It was turned down because it overwrites what the operator changed in the session
(see "Facts" for what each product does on a resume).

*Facts behind it, by where they come from.*

- *Read in Codex's source at tag `rust-v0.168.0` (not run):* a flag-less `codex
  resume` restores the model and the reasoning effort recorded for the thread; `-m`
  on a resume overrides that, and Codex then writes the new settings into the
  rollout at once, so the in-session choice is gone from the record; an effort-only
  `-c model_reasoning_effort` on a resume also counts as an override and drops the
  thread's model; there is no alias, family name or "latest" for `-m`: the string
  must start with a slug in Codex's model catalog, and an unknown one is sent to the
  API as it stands (a warning in Codex's log, no error at start); `/model`'s Enter
  writes Codex's own config.toml (a new global default), while `s` in the picker and
  `/model <name>` change the session only.
- *Stated in Claude Code's docs and read in its 2.1.323 bundle (not run):* a resumed
  session keeps the model its transcript last used; effort is not restored from the
  session: it comes from the user's own Claude settings, saved per model, then the
  model's default; an Enter in `/effort` or the `/model` picker saves the level to
  those settings, `s` applies it to the session only, and `--effort` is for one run.
- *Read in Claude Code's 2.1.333 bundle (not run):* the settings key `effortLevel`
  takes `low`, `medium`, `high` or `xhigh`, and any other value reads back as unset,
  so `max` cannot be saved to Claude's settings and holds for one process only.
- *Measured on Claude Code 2.1.223, 2026-08-06:* `--effort low` once, then a resume
  with no flag, reverted to the operator's global effort setting; `--model haiku`
  once, then a resume with no flag, stayed on Haiku.
- *Measured on this machine, 2026-11-14:* `codex debug models --bundled` exits 0 in
  50 to 107 ms over five runs, one of them with an empty `CODEX_HOME` and an
  unreachable proxy and the same output, so it needs no network and no auth; it
  prints one line of JSON, a `models` array of 12 objects carrying `slug`,
  `visibility` and `priority` among many other fields; with it `terra` resolves to
  `gpt-6.1-terra`.

*Consequences, stated plainly.*

- A Goinkyo resumed after a banto restart no longer gets the `--effort` it was
  created with: its effort then comes from the operator's own Claude settings, as
  the session's model comes from its transcript. A level Claude cannot save, `max`,
  lasts as long as the process.
- The picker's choice is used once and is not stored (only the agent is). A Worker
  whose process died before its session existed is created again from the
  configured defaults, not from what the picker once said.
- A member's model and effort, once it is created, change only in its own session:
  nothing in banto resets them.
- *Unverified:* whether Claude Code restores the creation model for every session
  that is resumed; the docs say a resume keeps the transcript's model.

*Not done:* banto keeps no record of what a member was created with, so there is
nothing for a recreated Worker to be recreated from but the configuration; and the
Director has no model or effort setting. *Update (2026-12-06):* a Worker made by a
Director's `add_workers` now has its model, effort and profile name stored with its
member row; every other member still has no record. See "Decision (2026-12-06): a
Director adds and dismisses Workers".
