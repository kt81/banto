# Decision (2026-11-14): the default Worker briefing says where each claim rests, not that the working tree is forbidden

The operator approved a rewording of one sentence of the default Worker briefing
(`DEFAULT_WORKER_PROMPT` in `crates/banto-core/src/config.rs`; `worker_prompt` in
config.toml replaces the whole default, and a briefing the operator wrote is not
touched).

- *Before:* "Ground a claim about this repository on `git show HEAD:<path>`, never
  on the working tree — a tree can be mid-write, and reading one has misled this
  brigade before."
- *Now:* "Say which source each claim about this repository rests on: `git show
  HEAD:<path>` for what is committed, and the working tree only for files the
  Director has asked you to edit or review — a tree can be mid-write, and reading
  one as if it were settled has misled this brigade before."

*Why.* The absolute "never" made a Codex Worker refuse to review an uncommitted
change that the Director had pinned by sha256; reviewing before committing is how a
brigade works. The reasoning about why the operator could not simply override it is
the Director's diagnosis from the Worker's own quoted refusal, not the operator's
words: Codex receives the briefing as developer instructions, so what he typed could
not lift it. The wording was approved by the operator. A test pins what the sentence
must keep saying (the "which source" opening, `git show HEAD:<path>` for what is
committed, the working tree for files the Director asked for) and that "never on the
working tree" is gone.

