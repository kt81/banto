# Decision (2026-11-23): per-product settings live in product tables

The settings that only one product reads live in a table per product,
`[brigade.claude]` and `[brigade.codex]`, not in flat `[brigade]` keys. Behaviour is in
the domain files each item points at.

1. **A table per product.** *Why:* the flat keys told the products apart by a suffix
   that only Codex had (`worker_model_codex`), so every further product would have
   added a suffix to every key, and the Claude keys, which have none, would have kept
   reading as the default for products that are not Claude. The knobs also differ by
   product: Claude has a permission mode and a tool denylist, Codex has neither, and
   each product's model and effort words belong to that product. A table holds
   exactly the keys its product has, and a product with no table yet costs nothing.
   *Rejected:* a suffix per product on every flat key. Behaviour: **Product tables.**
   in "Brigade".
2. **The flat spellings stay as an alias, with no date for removing them.** A file
   that has only them reads exactly as it always did, and startup shows one short
   notice that names them. *Why short:* the status line clips one unwrapped span at
   the terminal's width. Behaviour: **Product tables.**
3. **A table's value beats the flat key, and `""` in a table is a value** (no flag).
   Values are passed as written, not validated. Behaviour: **Product tables.**, and
   the paragraph beginning "`worker_agent` decides which product" in "Brigade".
4. **A plain `[brigade]` key written under a product table is refused, not
   ignored.** *Why:* TOML ends `[brigade]` at the first `[brigade.…]` header, so such
   a key would vanish without a word, a mistyped value included. Behaviour:
   *Placement.* under **Product tables.**
5. **`[agent_binaries]` stays where it is.** *Why:*
   it applies to solo sessions as well as to a brigade. Behaviour: **Product
   tables.**
6. **A Codex Goinkyo's `goinkyo_model` and `goinkyo_effort` are table keys with no
   flat spelling,** and their built-in is empty: a Codex Goinkyo runs the operator's
   own Codex default unless a key says otherwise. A flat `goinkyo_model` stays the
   Claude Goinkyo's. Behaviour: "Goinkyo's product: `goinkyo_agent` (2026-11-23)".
   *Status (2026-12-06): the empty built-in is superseded by [the Codex defaults decision](decision-2026-12-06-codex-goinkyo-and-planner-defaults.md); the absence of flat spellings remains.*
