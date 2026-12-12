# dice

**Code:** `src/dice.rs` · **Depends on:** `rand` · **Used by:** everything that rolls.

## Purpose

All randomness and the check mechanics of the house rules. Pure: no state, no IO.

## Public API

| Item | What it does |
|---|---|
| `trait DieRoller` | `die(sides)`, provided `d10()`. The only source of randomness. |
| `RandomRoller` | Real dice (`rand`). Used by the binary. |
| `SequenceRoller::new(vec)` | Scripted values for tests and future replay. |
| `DiceExpr` | `"5d6+2"`: `new`, `roll`, `average`, `FromStr`, `Display`, serde as string. |
| `Difficulty` | `Easy` 10, `Normal` 15, `Hard` 20, `Custom(n)`. `target()`. |
| `skill_check(attr, skill, luck, difficulty, roller)` | Returns `CheckResult`. |
| `open_roll(attr, skill, luck, roller)` | Same mechanics, no target. Returns `OpenRollResult`. |
| `roll_per_mille(roller)` | Three d10 digits, 0–999. For the crippling check. |
| `Outcome` | `AutoSuccess`, `Success`, `Failure`, `EmbarrassingFailure`, `CriticalFailure`. |
| `CheckResult` | outcome, total, target, `die_rolls` (explosions included), `fumble_confirmation`. |

## Rules encoded

- Check = attribute + skill + 1d10 against the target.
- **Auto-success:** attribute + skill + committed luck ≥ target means no roll,
  always, even in combat.
- **Exploding 10:** a (luck-adjusted) 10 adds and rerolls, cascading. The wiki's
  "natural 10 earns 1 CP" rule is dropped; the table does not play it.
- **Fumble:** a (luck-adjusted) 1 always fails. Confirmation die: 1 critical,
  2–5 embarrassing, 6–10 normal failure.
- **Luck** is committed before the roll and modifies the first die directly:
  9 + 1 luck is a natural 10 and explodes; 1 + 1 luck is a 2 and no fumble.
- `DiceExpr::average` is the house rule's "mittlerer Schaden", not the
  statistical mean: each die counts as half its sides, rounded down, plus the
  bonus. The wiki writes the noise examples that way (`(5*(6/2))` for 5d6 = 15).
  A d6 counts 3, a d10 5, a d3 1. Used only by the shot-noise formula.

## Design notes

- `skill_check` does not enforce the luck budget. `Character` does
  (see [character](character.md)).
- `SequenceRoller` panics when its values run out; tests must script every die.
- The "multiple actions: −3 per extra action" rule is not implemented; the
  caller applies it.

## Persistence

`DiceExpr` serializes as its string form (`"1d6+2"`).

## Known gaps

None known. 17 tests.
