# weapons

**Code:** `src/weapons.rs` · **Depends on:** dice (`DiceExpr`), inventory, melee · **Used by:** character, armor, inventory.

## Purpose

Weapons as inventory items, the RAW-based starter catalog, fire modes, and shot noise.

## Public API

| Item | Notes |
|---|---|
| `Weapon` | `category`, `weapon_accuracy` (WA), `concealability`, `availability`, `damage: DiceExpr`, `damage_type`, `magazine`, `rate_of_fire`, `reliability`, `range_m`, `silencer`, `scope`, `item`. Melee weapons use 0 for magazine and ROF, and `range_m` is reach. |
| `Weapon::catalog()` | One entry per category (below). |
| `WeaponCategory` | `Knife, Club, Axe, Spear, BrassKnuckles, Pistol, Smg, Rifle, Shotgun, Bow, RocketLauncher, Sling, Shuriken, Molotov`. `melee_class()`, `is_gunshot()`. |
| `DamageType` | `Blunt, Slashing, ArmorPiercing, HollowPoint, Fire`. |
| `Concealability` | `Pocket, Jacket, LongCoat, NoHide` (P/J/L/N). |
| `Availability` | `Excellent, Common, Poor, Rare` (E/C/P/R). |
| `Reliability` | `VeryReliable, Standard, Unreliable`. |
| `autofire_attack_modifier(bullets, close)` | ±1 per 10 bullets. |
| `autofire_hits(total, target, bullets)` | Margin over target, capped at bullets. |
| `BURST_ATTACK_BONUS` (+3), `burst_hits(roller)` | 3-round burst, 1d2 hits. |
| `shot_noise_bonus(weapon, bullets, distance_m, walls, soundproofed_walls)` | Bonus on the hearing check. |

## Rules encoded

- **Catalog** *(Q27)*: one middle RAW representative per category, from
  Reference Book 5 (`docs/pdf/`, local only). The RB5 source line is in a comment on
  each entry. Entries: Combat Knife, Club, Axe, Speer, Brass Knuckles, Militech
  Arms Avenger, Uzi Miniauto 9, AK-47 (5d6), Ithaca Stakeout, TomKatt Hunting
  Bow, LAW, Schleuder, Bo-Shuriken, Molotov-Cocktail.
- **BEST GUESS, no RB5 entry:** Schleuder (sling) and Molotov-Cocktail. Marked in
  comments, need review.
- **AK damage:** the classic AK-47 is 5d6. The wiki's "6d6+2" is the Czar AK-47
  / A-80 variant; the wiki page conflated them.
- Availability and cost stay in the model so the tool can serve classic CP2020
  campaigns too *(Q28)*.
- **Autofire:** +1 attack per 10 bullets when close, −1 per 10 when far; one
  bullet hits per point over the target, capped at bullets fired; no precision
  bonuses.
- **Burst:** +3, single target only, 1d2 bullets hit on success.
- **Noise:** hearing check vs 15 with bonus = average damage × 3 (silencer
  halves that), −2 per wall, −6 per soundproofed wall, −2 per 50 m, +2 per
  bullet fired that round. Direction is known if the check succeeds by 10+.
  The wiki's 200 m examples (AK 37, 9mm 16) are tests. Its 1200 m examples count
  per 100 m instead (Q34, open).
- **Silencer** *(Q33)*: basis = (floor(sides / 2) × dice + bonus) × 3; a silencer
  gives floor(basis / 2). Rounded down at every step: AK 22, 9mm 12.
- `DamageType::Fire`: armor protects like Blunt, never cripples.
- Gunshot categories (Pistol, SMG, Rifle, Shotgun) get the penetration cap in
  `Character::hit`.

## Design notes

- Attack math lives on `Character`: `check_ranged_attack` adds WA (+1 with
  scope); `weapon_damage` adds DAM for melee-class weapons.
- Aiming and precision modifiers (head shot −4, aim +1/round up to +3, ambush +5,
  prone +1, tripod +2, laser +1, scope +1/+2 at extreme range, motionless target +4)
  are **not** encoded. The caller applies them.
- Field order in `Weapon` matters for TOML: `item` last.

## Persistence

serde; stored in inventories as `WeaponItem`.

## Known gaps

- Aiming/precision modifiers, quick-draw initiative (+3 for −3 on the action).
- Attachments beyond the `silencer` and `scope` flags.
- Distance steps, see Q34 in `OPEN-QUESTIONS.md`.
- 8 tests.
