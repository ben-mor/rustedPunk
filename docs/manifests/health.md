# health

**Code:** `src/health.rs` · **Depends on:** character (`Attribute` only) · **Used by:** character.

## Purpose

Maps accumulated damage to a wound state and defines what each state does to
attributes and to the KO check.

## Public API

`WoundState::{Uninjured, Light, Serious, Critical, Mortal(n), Dead}`

| Method | Result |
|---|---|
| `from_damage(d)` | State for a damage total. |
| `ko_malus()` | Stun malus for the KO check. |
| `modify_attribute(attr, value)` | Wound penalty applied to one attribute value. |

## Rules encoded

Health is divided into blocks of 4 damage.

| Damage | State | Attribute effect | KO malus |
|---|---|---|---|
| 0 | Uninjured | none | 0 |
| 1–4 | Light | none | 0 |
| 5–8 | Serious | REF −2 | −1 |
| 9–12 | Critical | REF, INT, COOL halved, round up | −2 |
| 13–32 | Mortal 0–4 | all except LUCK and EMP divided by 3, round up | −(3 + n) |
| 33+ | Dead | as Mortal | 9 (placeholder, never queried) |

Mortal step n = (damage − 13) / 4.

## Design notes

- Pure functions of the damage number; no stored state.
- Rounding is up for both halving and thirding, per the house rules.

## Persistence

None. The state is derived from `Character.current_damage`.

## Known gaps

None known. 4 tests.
