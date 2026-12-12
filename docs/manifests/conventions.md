# Conventions

Applies to every component.

## Language and units

- Code and doc comments: English. Rule names, skill names, advantage names and
  lifepath text: German, as on the table's wiki (`Nahkampf`, `Prellschaden`).
- Currency: `eb` (Eurobucks). Only meaningful at character creation; the
  campaign world barters.
- Weight: grams (`weight_grams`).
- Display for enums delegates to Debug (e.g. `HitZone`).

## Number types (#18)

- All game values are `i32`: attributes, damage, protection, encumbrance, skill
  levels, amounts, weights, prices. Allows direct subtraction.
- Non-negativity of `Item` quantities (`amount`, `weight_grams`, `price_eb`) is
  validated explicitly: `Item::new` panics with a message, deserialization
  fails via `#[serde(try_from = "UncheckedItem")]`.
- Sums that can outgrow `i32` use `i64`: `Inventory::calculate_total_weight()`.
- `effective_attribute()` clamps at 0. `take_damage` keeps the "minimum 1 real
  damage after BTM" rule.

## Attribute abbreviations

`att` Attractiveness, `mov` Move, `coo` Cool, `emp` Empathy, `luck` Luck,
`int` Intelligence, `body` Body, `refl` Reflexes (avoids the `ref` keyword),
`tec` Tech.

## Randomness

All dice go through `DieRoller` (see [dice](dice.md)). Production code passes
`RandomRoller`; tests pass `SequenceRoller` with scripted values. No function
calls `rand` directly.

## Serialization (serde + TOML)

- Field order matters for TOML: scalar fields must come before table-like
  fields. Example: `Weapon.item` is last, `Modifier.value` comes before
  `Modifier.target`.
- Maps with non-string keys use `serde_as(DisplayFromStr)`
  (`Attributes`, `Armor.protection_current`).
- Every persisted type needs a round-trip test.
- Embedded data (`data/*.toml`) is loaded with `include_str!` and parsed with
  `expect`: a broken data file fails the first test run, not production.

## Effective values are computed, never cached

`AttributeValue { original, permanent }` is stored. Dis-/advantage modifiers
are added on demand by `Character::permanent_attribute()`; anything temporary
(wounds, encumbrance) by `Character::effective_attribute()`. Each rule names
the level it uses. Reason: several
modifier sources, no sync problems. Naming of the levels: see
[character](character.md) *(Q36)*.

## Tests

Colocated in each module (`#[cfg(test)]`). `cargo test` must pass before a PR.
`cargo fmt` clean. `cargo clippy --all-targets` clean. Prefer a struct with named fields over long lists of same-typed
positional arguments (see `ConstructorAttributes`, `ArmorStats`).

## Workflow

No direct pushes to `main`. Work goes through feature branches and PRs.
