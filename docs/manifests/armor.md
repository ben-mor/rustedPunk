# armor

**Code:** `src/armor.rs` · **Depends on:** inventory (`Item`, `InventoryItem`), weapons (`DamageType`) · **Used by:** character, inventory.

## Purpose

Armor as an inventory item with per-zone protection that degrades when penetrated.

## Public API

| Item | Notes |
|---|---|
| `Armor { protection_max, is_hard, encumberance, item, protection_current }` | `protection_current: BTreeMap<HitZone, i32>`. Only zones present in the map are covered. |
| `Armor::new(item: Item, stats: ArmorStats)` | Starts every covered zone at `protection_max`. |
| `ArmorStats { protection_max, zones, is_hard, encumberance }` | Input to `Armor::new` only. |
| `Armor::hit(damage, zone, damage_type) -> DamageResult` | Mutates the armor. `DamageResult { remaining_damage, absorbed_damage }`. |
| `HitZone` | `Head, LeftHand, RightHand, LeftArm, RightArm, Shoulders, Chest, Stomach, Vitals, Thighs, LeftLeg, RightLeg, LeftFoot, RightFoot`. `FromStr` and `Display`. |
| `Armor::print()` | Debug output used by the demo. |

Armor presets (`flak_vest`, `kev_shirt`, `kevlar_tights`, `braces`,
`long_leather_cloak`, `leather_boots`, `helmet`) exist only as **test fixtures**
inside `#[cfg(test)]`, not as a catalog.

## Rules encoded

`hit` on a zone the armor does not cover passes all damage through.

| Damage type | Effective protection | Damage change |
|---|---|---|
| `Blunt`, `Fire` | full | none |
| `ArmorPiercing` | halved | remaining damage that penetrates is halved |
| `HollowPoint` | full | damage halved **only against hard armor** *(Q17)*; soft armor faces full damage |
| `Slashing` | full vs hard, halved vs soft | remaining damage not halved |

- If protection does not stop the hit, that zone's protection drops by 1, never below 0.
  Worn-through armor (`Some(0)`) stops nothing and adds nothing; it still counts
  as covering the zone for layering encumbrance.
- Soft vs hard decides whether absorbed damage becomes Prellschaden
  (see [character](character.md)).

## Design notes

- Each damage type has a private helper; the full mechanics are in the doc
  comment on `hit()`.
- Layering lives in `Character.worn_armor`, not here.
- `encumberance` is the armor's own Reflexes malus; `Character` handles overlap.

## Persistence

serde with `Armor.protection_current` keyed by `HitZone` display name via
`DisplayFromStr`. Stored in inventories as `ArmorItem`.

## Known gaps

- No armor catalog (only test fixtures) (#52).
- Zones degrade independently; there is no repair rule (#52).
- 6 tests.
