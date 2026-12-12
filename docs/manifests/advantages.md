# advantages

**Code:** `src/advantages.rs` · **Data:** `data/advantages.toml` (654 lines) · **Depends on:** character (`Attribute`) · **Used by:** character, chargen.

## Purpose

GURPS-style advantages and disadvantages with a generic modifier system.
Mechanical traits carry modifiers the engine applies; narrative traits carry
none and the GM plays them out.

## Public API

| Item | Notes |
|---|---|
| `Advantage { name, kind, cp, level, description, modifiers }` | `cp` is always positive, also for disadvantages. `Advantage::new` panics on negative `cp`. Builders: `with_modifier`, `with_level`. |
| `AdvantageKind` | `Advantage`, `Disadvantage`. |
| `Modifier { value, target }` | |
| `ModifierTarget` | `Attribute(a)`, `Skill(name)`, `Tag(string)`. serde: `{ type = "...", of = "..." }`. |
| `TAG_INITIATIVE`, `TAG_BRUISE_SCALE`, `TAG_HEALING_RATE` | Tags the engine knows. |
| `advantage_catalog()` | All wiki traits, parsed from the embedded TOML. |
| `validate_budget(&[Advantage])` | Creation budget check. |

## Rules encoded

- **Budget:** up to 30 CP in total, or exactly one trait above 30 plus at most 5
  CP of others. 1 CP = 1 skill point at creation.
- **Applied automatically:** attribute modifiers inside `permanent_attribute()`,
  so also in `effective_attribute()` (before wound penalties); skill modifiers inside `check_skill()` and
  `check_ranged_attack()`.
- **Engine tags:**
  - `initiative`: added to initiative (Kampfreflexe).
  - `prellschaden`: enlarges the bruise scale (Erhöhte Ausdauer).
  - `heilrate`: +1 doubles, −1 halves the healing rate; +1 also lowers the
    crippling chance (Schnelle/Langsame Heilung).
  - `reich`: read by chargen, doubles the starting-money factor per level.
- **Situational tags** (`hören`, `musik`, …) are not applied; callers ask
  `Character::modifier_for_tag`. No check takes a situation yet (#40).

## Design notes

- Leveled traits are stored at their **smallest** level. Use `with_level` and
  scale the modifiers for higher levels.
- TOML field order: `Modifier.value` before `Modifier.target`.
- Comments in the data file: `GUESS` marks a modifier interpretation that needs
  Ben's review; `ENGINE-TODO` marks a rule that needs an engine hook that does
  not exist.

## Persistence

`Advantage` is serde. The catalog is embedded with `include_str!` and parsed on
each `advantage_catalog()` call.

## Known gaps

- `ENGINE-TODO` rules: half-Prellschaden, RUN factor, Pech's always-fail-on-1,
  Bluter.
- The `GUESS` lines in `data/advantages.toml` are unreviewed (review item for PR #32).
- 7 tests.
