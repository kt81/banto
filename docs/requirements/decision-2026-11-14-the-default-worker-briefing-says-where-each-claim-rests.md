# Decision (2026-11-14): the default Worker briefing says where each claim rests, not that the working tree is forbidden

**The default Worker briefing asks a Worker to say which source each claim about
the repository rests on,** instead of forbidding the working tree: `git show
HEAD:<path>` for what is committed, and the working tree only for files the Director
has asked it to edit or review. A `worker_prompt` set in `config.toml` replaces the
whole default, so a briefing the operator wrote is not touched. Behaviour: **The
default Worker briefing and its sources** in "Brigade".

*Why:* the rule it replaces said to ground a claim on `git show HEAD:<path>`, "never
on the working tree". The absolute made a Codex Worker refuse to review an
uncommitted change that the Director had pinned by its sha256, and reviewing before
committing is how a brigade works. The reason to keep a rule at all stays: a working
tree can be mid-write, and reading one as if it were settled misleads a brigade.
