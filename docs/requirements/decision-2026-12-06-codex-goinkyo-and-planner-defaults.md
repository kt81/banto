# Decision (2026-12-06): Codex Goinkyo and Planner defaults

**A new Codex Goinkyo or Planner has the built-in model `sol` and effort
`xhigh`.** The model names a family and is resolved against the installed Codex
catalog at creation. An empty setting passes no flag. Behaviour is in "Brigade"
(**A Codex model as a family word.** and the Planner settings).

*Why:* the Goinkyo's existing rule calls for a model a paid plan runs by default,
with effort above the product's default and below its extreme. In the bundled
catalog read on 2026-12-06, `sol` was the first visible model and offered `xhigh`
above its default `low` and below `max` and `ultra`. Whether every paid plan
includes it was not measured. A family word also avoids pinning a version. It
follows the newest model in that family, not the newest generation overall.

Leaving the model empty also leaves it to Codex's global default, which an
in-session model selection can change for other sessions. A role-specific built-in
keeps that unrelated choice from selecting the next Goinkyo or Planner's model.

**An absent built-in family does not prevent a launch.** If the catalog can be
read but does not contain a match for a built-in family, banto starts without
`-m` and says so in the status line. This applies to the Worker's built-in `terra`
too. An operator-supplied unmatched value retains the existing pass-through rule.
For a Worker, if `[brigade.codex] worker_model` is absent, a picker or profile
value spelled the same as the built-in is treated as built-in too.
An unknown model can otherwise reach the API and fail the unattended first turn.

*Rejected:* leaving the built-ins empty, because the roles then depend on the
global default; a full model slug, because it goes stale when its family advances;
and setting effort alone, because the model would still depend on the global
default.

*Not measured:* whether `sol` is available on every paid plan, what a different
`model_provider` offers, and the cost of one consultation at `xhigh`.
