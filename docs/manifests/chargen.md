# chargen

**Code:** `src/chargen.rs` · **Data:** `data/lifepath_classic.toml`, `data/lifepath_desaster.toml` · **Depends on:** character, advantages, dice · **Used by:** cli.

## Purpose

Character creation rules as validators, the lifepath tables, and random NSC generation.

## Public API

| Item | Notes |
|---|---|
| `validate_attributes(&Character)` | 60 points, each base 2..=9, INT and REF ≥ 5. Returns all errors. |
| `ATTRIBUTE_POINTS` | 60. |
| `age_points(age)` | Skill points from age. |
| `skill_point_pool(&Character)` | INT + REF + 40 + age points (original values). |
| `skill_cost(level)` | `level × (level + 1) / 2`. |
| `validate_skill_caps(&[Skill])` | One skill at 8, one at 7, two at 6; tradeable 1:2 downward. Above 8 is rejected. |
| `validate_skill_budget(&Character)` | Skills + advantage CP against the pool. Returns points left. |
| `validate_character(&Character)` | All of the above, errors collected. |
| `starting_money(&Character, [&str; 3])` | Sum of three profession skill levels × 350 eb. |
| `LifepathVariant` | `Classic`, `Desaster`. |
| `roll_background(variant, roller)` | One-time tables. |
| `roll_life_events(variant, age, roller)` | One master roll per year from 16 to `age`. |
| `generate_nsc(name, role, age, variant, roller)` | Returns `(Character, Vec<LifepathEvent>)`. |
| `LifepathEvent { age, table, text }` | `age` 0 = background. |

## Rules encoded

- **Age points** (`docs/rules/Alterspunkte.wiki`): ≤15 → 0; 16–24 → age − 15;
  25→11, 26→13, 27→15, 28→17, 29→20, 30→23, 31→26, 32→29; beyond 32 continues +3/year.
  Characters older than 28 hit the unwritten aging rules (#22).
- **Skill costs:** each level costs its number cumulatively (level 3 = 1+2+3 = 6).
  Advantages cost CP 1:1; disadvantages grant points.
- **Budget:** `validate_budget` in [advantages](advantages.md) applies as well.
- **Starting money:** the `reich` advantage tag doubles the factor per level.
  The last 100 eb can be converted to cigarettes/ammo (the real currency in play); not modeled.
- **Higher education** (15 CP) gates academic skills; reading/writing is a 5/10
  CP advantage. Not enforced by code.
- **In-play skill raises** *(Q32)*: target level × 10 CP (7→8 = 80 CP). Not
  implemented; skill and attribute training is issue #41.
- **Lifepath** *(Q29)*: data-driven d10 tables. Background (family, childhood,
  personality) once, then a yearly event roll for each year over 15. Entries can
  `goto` another table (loops abort at depth 10); `repeat = N` rolls that table
  N times, each result its own event, so the sibling relationship is rolled once
  per sibling (#44). RAW lifepath, interpreted into
  the post-apocalyptic setting by the GM.
- **NSC generation:** all attributes start at 2 (INT and REF at 5), the remaining
  points are spread randomly, capped at 9. Skills, advantages and gear stay empty.

## Data files

Table format (both lifepath files):

```toml
background = ["family_ranking", "parents", ...]   # rolled once, in order
yearly = "life_event"                             # rolled once per year over 15

[tables.parents]
title = "Eltern"
entries = [
    { min = 1, max = 6, text = "...", goto = "optional_table" },
    { min = 7, max = 10, text = "...", goto = "optional_table", repeat = 2 },
]
```

`goto` and `repeat` are optional; `repeat` (default 1) only makes sense next to a `goto`.

- `lifepath_classic.toml`: transcription of the RAW tables, reviewed by Ben
  against CP2020 Core p.35ff (PR #32).
- `lifepath_desaster.toml`: starts as a copy of classic. Meant to be edited into
  the post-apocalyptic setting (e.g. "Konzern" → "Dom").
- Both are embedded with `include_str!`; invalid data panics at first use.
- `test_lifepath_tables_are_complete_and_connected` checks both files without
  rolling: every d10 result hits exactly one entry per table, every `goto` exists,
  every `repeat` is ≥ 1 and has a `goto`, every table is reachable, no `goto` loops. Run `cargo test` after editing a file.
- The rolling logic (table order, `goto`, `repeat`, one event roll per year) is tested
  against a small table set inside the tests, never against these files: their
  content is meant to change.

## Known gaps

- Aging rules (#22).
- Per sibling only the relationship is rolled; RAW gender and relative age of
  each sibling are not in the tables.
- The desaster variant is still identical to classic.
- 19 tests.
