# Decision (2026-11-23): per-product settings live in product tables

Decision of the operator, 2026-11-23, after a Goinkyo design consultation: the
settings that only one product reads move from flat `[brigade]` keys into a table
per product, `[brigade.claude]` and `[brigade.codex]`. His words: "製品ごとに
なってたほうがTOMLを生かしてるっぽくてステキに見えます。それでGo".

*Why.* A third product is likely (Antigravity). The flat keys told the products
apart by a suffix that only Codex had (`worker_model_codex`), so every further
product would have added a suffix to every key, and the Claude keys, which have none,
would have kept reading as the default for products that are not Claude. And the
knobs differ by product: Claude has a permission mode and a tool denylist, Codex has
neither, and each product's model and effort words belong to that product. A table
holds exactly the keys its product has, and a product with no table yet costs
nothing.

*The shape.* `[brigade]` keeps what is not about one product: `workers`,
`worker_agent`, `goinkyo_agent`, `planner_agent`, `worker_autocompact`, `relay`, the prompts,
`goinkyo_consult`, `message_log`, `request_attention`. The rest move, with the key
names inside a table losing their suffix:

| Legacy flat key | Now |
| --- | --- |
| `worker_model`, `worker_effort`, `worker_permission_mode` | the same names under `[brigade.claude]` |
| `goinkyo_model`, `goinkyo_effort`, `goinkyo_permission_mode`, `goinkyo_disallowed_tools` | the same names under `[brigade.claude]` |
| `worker_model_codex`, `worker_effort_codex` | `worker_model`, `worker_effort` under `[brigade.codex]` |

`[agent_binaries]`, `claude_home` and `codex_home` stay where they are, because they
apply to solo sessions as well as to a brigade.

*Resolution, per setting:* the table's value if the table sets it, else the legacy
flat key if the file sets it, else the built-in. A table value of `""` is set: it is
the escape hatch (no flag) and beats a legacy key. The accessors
(`BrigadeConfig::worker_model_for`, `worker_effort_for`, `worker_permission_mode`,
`goinkyo_model`, `goinkyo_effort`, `goinkyo_permission_mode`,
`goinkyo_disallowed_tools`) keep their signatures, so nothing that launches a
member changed. In the struct the flat fields stay as they were and hold the legacy
value, or the built-in when the file writes none; the tables are `Option`s, `None`
when absent. A product table banto does not know (`[brigade.antigravity]`) is an
unknown key and is ignored, and so is a key a known table does not have, with the
one exception under "Placement" below.

*Values are not validated,* here as before: banto passes a model, an effort or a
permission mode on as written and the agent says what it thinks of it. A value of the
wrong TOML type is refused under a table and under a legacy key alike ("A config
file that is there must be usable", under Brigade).

*The legacy keys are an alias, not a deprecation with a date.* A file that only has
them reads exactly as it did. When the file writes any, startup shows one notice
(`BrigadeConfig::legacy_key_notice`, carried by `startup::boot_notices`) that names
the keys and nothing more, for example
``config: legacy [brigade] keys (worker_model_codex) moved to [brigade.claude]/[brigade.codex]; see README``;
after the first three names it says `and N more`, and `; N ignored (the table
wins)` follows when the table also sets some of them. It is short on purpose: the
status line draws one unwrapped span and clips it at the terminal's width, and a
sentence per key was ~96 characters for one key and ~690 for nine, most of it lost.
Which keys the file wrote is read from the parsed table by
`banto_io::config::load` (`BrigadeConfig::legacy_keys`, not deserialized): the flat
fields hold the built-in when a key is absent, so the parsed struct cannot say
whether the file wrote the built-in itself. `_hook`, which loads leniently, fills it
the same way and shows no notice.

*Placement.* In the TOML text every plain `[brigade]` key has to come before the first
`[brigade.…]` sub-table: a plain key written below one belongs to that table. Left
there it would vanish without a word, `relay = "typo"` included, which is a value
the file's own rule would have refused. So a `[brigade.claude]` or `[brigade.codex]`
holding a key that is a plain `[brigade]` key (`workers`, `relay`, `worker_agent`,
`goinkyo_agent`, `planner_agent`, `worker_autocompact`, `request_attention`, `message_log`,
`goinkyo_consult`, the three prompts), or a legacy flat name its table does not have
(`worker_model_codex` under `[brigade.claude]`, `goinkyo_permission_mode` under
`[brigade.codex]`), is refused at the offending value, with `toml`'s own line,
column and echoed line, like a value of the wrong type: ``"`relay` is a [brigade] key,
but it is written under [brigade.claude]; move it above the first [brigade.*] table"``.
Every other unknown key inside a product table stays ignored. The refusal is a
custom `Deserialize` on the two fields (`guarded_table`, in `banto-core`, which stays
free of I/O), raised from inside the value's own deserialization so that `toml`
attaches the span. The key lists it checks are constants, held to the structs by a
test that fails to compile when a field is added. The README's example is written
with the plain keys first and says so.

*Added later (2026-11-23).* `[brigade.codex]` also holds a
Codex Goinkyo's `goinkyo_model` and `goinkyo_effort`. They are new keys, so they have
no legacy flat spelling (a flat `goinkyo_model` is, and stays, the Claude Goinkyo's)
and their built-in is the empty string, not a word: a Codex Goinkyo runs the
operator's own Codex default unless a key says otherwise. See "Goinkyo's product"
below.

