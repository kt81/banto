# Decision (2026-11-23): the Goinkyo's built-in is `opus` / `xhigh`, not `fable` / `max`

A Goinkyo is created with `--model opus --effort xhigh`. `fable` and `max` are what a
`config.toml` can ask for, not the built-ins. This is the Goinkyo's pair in item 3 of
"Decision (2026-11-14): a model and an effort are given only when a session is
created"; the Worker and Codex built-ins in that item, and its items 1, 2 and 4,
are unchanged. `goinkyo_model` and `goinkyo_effort` keep their meaning: given only
when the Goinkyo's session is created, `""` passes no flag.

1. **The built-ins are `opus` and `xhigh`.** *Why, by where each reason comes from:*
   - *Money, Fable.* claude.com/pricing says a Pro seat gets "Fable, paid with usage
     credits". Claude Code's docs (model-config, "Fable and usage credits") say that
     on some plans and seat tiers Fable bills to usage credits, that an interactive
     session shows a consent prompt first, and that after the user continues once the
     prompt is not shown again. The same page gives an expiry (`dialogExpiry`, five
     minutes by default) for Remote Control, background, teammate and Agent SDK
     sessions and none for an interactive terminal session, which a banto pane is. So
     an unattended Goinkyo on Fable can sit on a question about money with nothing to
     end it, and once someone answers, every later Goinkyo spends credits without
     asking. The wait with no expiry is read from that omission, not observed in a
     pane.
   - *Cost, `max`.* Measured on this machine from the transcripts with
     `tools/measure`: 25 consultations from 2026-11-10 on; the median Goinkyo took
     15.2 minutes to its first `send_to_peer`, made 31 calls and wrote 80k output
     tokens; it was 26% of this project's usage under that tool's assumed weights
     (Fable's 4 among them, "not verified" in `tools/measure/README.md`), and over
     50% on 2026-11-17, 2026-11-18 and 2026-11-22. Claude Code's docs say of `max`
     that it "may show diminishing returns and is prone to overthinking".
   - *`max` does not last.* It cannot be saved to Claude's settings, so a Goinkyo
     resumed after a banto restart is on whatever level the operator's settings hold
     for its model, never `max` ("Decision (2026-11-14): a model and an effort are
     given only when a session is created", *Facts behind it*). A built-in that names
     `max` names a level that holds for one process only.
   - *`opus` is what a paid plan runs.* model-config: "Pro, Max, Ultra, Team,
     Enterprise, and Anthropic API: defaults to Opus 5.5". `xhigh` is one level below
     `max` and above Claude's default effort (`medium`), and unlike `max` Claude can
     save it.

   *Rejected:* `fable` / `max` as the built-ins. Behaviour: the built-in values are in
   "Brigade", the paragraph beginning "`worker_agent` decides which product", and
   creation only is **Model and effort: only when a session is created.**
2. **The rule: a built-in names what every paid plan of the product includes and runs
   by default, at an effort above the product's default and below its extreme.**
   Fable, `max` and the other product are opt-ins in `config.toml`. The Worker
   built-in, `sonnet` / `high`, obeys it. A built-in that stops obeying it is a
   decision to record here, not a value to change in the code.
3. **Whoever wants `fable` / `max` writes `goinkyo_model = "fable"` and
   `goinkyo_effort = "max"` under `[brigade.claude]`.** The flat `[brigade]` spelling
   still works ("Decision (2026-11-23): per-product settings live in product
   tables"), and the README's configuration example names both keys. A Goinkyo that
   already has a session keeps what its own record says: nothing is passed on a
   resume.

`tools/measure/what_ran.py` keeps its own copy of the built-ins, which no test
compares with the config's; a change to a built-in changes that copy too.
