# character

**Code:** `src/character.rs` · **Depends on:** dice, health, advantages, melee, inventory, armor, weapons · **Used by:** chargen, cli, persistence.

## Purpose

The character sheet and everything that changes it during play: attributes,
skills, damage, healing, luck, and every roll a character makes. The central
component; most rules land here.

## Public API

### Data

| Type | Notes |
|---|---|
| `Character` | name, role, age, `appearance` (free text; other players see only name and this, #47; defaults to empty in older saves), `current_damage`, `current_bruise`, `pending_roll_malus`, `healing_progress` (quarter-days), `current_luck`, `damage_notes`, `worn_armor: Vec<Uuid>` (index 0 = innermost), `skills`, `advantages`, `attributes`, `inventory`. |
| `Attribute` | `Attractiveness, Move, Coolness, Empathy, Luck, Intelligence, Body, Reflexes, Tech`. `FromStr` is case-insensitive. |
| `Attributes` | Newtype over `BTreeMap<Attribute, AttributeValue>`, derefs to the map. |
| `AttributeValue { original, permanent }` | Stored levels *(Q36)*. `original` = born or built that way, set at creation, never changes. `permanent` = sheet value: original plus lifepath, critical wounds, cyberware, permanent trauma, training. `new(original, permanent)`. |
| `ConstructorAttributes` | Nine named `i32` fields (`att`, `mov`, `coo`, `emp`, `luck`, `int`, `body`, `refl`, `tec`). Input to `Character::new` only. |
| `Skill { name, attribute, level, level_up_modifier }` | `attribute` is the governing `Attribute` (Pistole → REF). |
| `List(Vec<Skill>)` | Display wrapper for skill lists. Not used by `Character`. |
| `HitOutcome` | `real_damage`, `bruise_added`, `converted_bruise_damage`, `ko_check_required`, `through_and_through`. |

### Derived values

| Method | Result |
|---|---|
| `permanent_attribute(attr)` | Permanent level *(Q36)*: `permanent` + dis-/advantage modifiers. Never wound-reduced. KO, complication, DAM, BTM. |
| `effective_attribute(attr)` | Effective level *(Q36)*, the value for rolls: permanent level → wound penalty → encumbrance → clamp at 0. |
| `btm()` | Damage reduction by permanent BODY *(Q36)*, so dis-/advantages count, wounds don't: ≤2→0, 3–4→1, 5–7→2, 8–9→3, 10→4, 11+→5. |
| `dam()` | Hand-to-hand damage bonus from permanent BODY (see [melee](melee.md)). Not the same as BTM. |
| `wound_state()` | From `current_damage` (see [health](health.md)). |
| `encumberance()` | 0/−1/−2/−4/−6/−8 by carried weight ÷ capacity. |
| `carry_capacity()`, `deadlift()` | Effective BODY × 10 000 g, and 4× that *(Q36)*. Wounds lower it; effective BODY has no encumbrance malus, so no loop. |
| `calculate_armor_encumberance()` | Sum over worn armor; overlapping zones cost at least 1. |
| `bruise_capacity()` | 5 + `prellschaden` tag. |
| `modifier_for_attribute / _skill / _tag` | Sums over advantages (see [advantages](advantages.md)). |

### Actions

| Method | What it does |
|---|---|
| `check_skill(name, luck, difficulty, roller)` | Effective governing attribute + skill + skill modifiers. `Err` if the skill is missing. |
| `check_attribute(attr, luck, difficulty, roller)` | Untrained roll. |
| `check_melee`, `check_dodge`, `check_martial_arts`, `martial_arts_damage` | See [melee](melee.md). |
| `check_ranged_attack(weapon, skill, …)`, `weapon_damage(weapon, roller)` | See [weapons](weapons.md). |
| `roll_initiative(roller)` | 1d10 + effective REF + `initiative` tag. |
| `hit(damage, zone, damage_type, is_gunshot, roller)` | Through worn armor, then into the body. |
| `take_damage(damage, zone)` | Bypasses armor. |
| `ko_check(luck, roller)` | After real damage. |
| `crippling_check(medical_care, roller)` | Once per critical-or-worse injury, after the fight. |
| `rest_day(healer_present)`, `complication_check(healer_present, luck, roller)` | Healing. |
| `wear_armor(uuid, underneath)` | Layer armor. Panics on unknown uuid or armor not worn. |
| `remove_item(uuid) -> Option<Box<dyn InventoryItem>>` | Takes an item out of the inventory and hands it back; worn armor is taken off first. `None` for an unknown uuid. |
| `spend_luck`, `start_session`, `sacrifice_luck` | Luck pool. |

## Rules encoded

**Every player check** (skill, attribute, melee, dodge, martial arts, ranged) goes
through one private helper, `roll_check`: it deducts committed luck (also on
auto-success), consumes `pending_roll_malus`, and errors without rolling if the
luck pool is too small. The KO check and the complication check also take
committed luck (same deduction), but don't go through `roll_check`: the pending
malus hinders active decisions, not the body's reaction, so it never applies to
them *(Q35)*.

**Attribute levels** *(Q36)*: **original** (born or built that way), **permanent**
(gained or lost through life, plus permanent dis-/advantages), **effective**
(right now: wounds, encumbrance, drugs). Modifiers that apply to one roll only
(situational tags, the pending bruise malus, weapon accuracy) have no stored
level; situational tags are not applied yet (#40).

**Luck has three levels.** Original LUCK (`AttributeValue.original`, never
changes). Permanent LUCK (`AttributeValue.permanent`, reducible by `sacrifice_luck`
for "the world turns in your favor" events). Current pool (`current_luck`,
persists across sessions). `start_session()` regenerates ceil(permanent / 2),
capped at permanent. Example: permanent 9, 1 left → +5 → 6.

**Hit processing** (`hit`):
1. Armor layers outside-in. Damage absorbed by **soft** armor becomes Prellschaden
   point for point; **hard** armor absorbs without consequence *(Q20)*.
2. Hollow point: damage that reaches flesh doubles and the shot never exits *(Q17)*.
3. Other gunshots: more than 4 remaining rolls 1d10; max damage is 4 + 1d10, the
   rest exits (`through_and_through`).
4. `resolve_damage` (shared with `take_damage`).

**`resolve_damage`:**
- BTM is subtracted and converted to Prellschaden, minimum 1 real damage remains:
  `converted = btm.min(damage - 1)`.
- Prellschaden scale (`current_bruise`, capacity 5): every full scale converts to
  1 real damage and requires a KO check. A hit that causes *only* Prellschaden
  sets `pending_roll_malus` instead. `rest_day` clears both the scale and the
  pending malus *(Q35)*.
- Crippling: 8+ real damage in one zone, measured **before** head doubling.
  Head/Chest/Vitals → instant death (`current_damage = 100`). Other zones → at
  least Mortal 0 (`current_damage` raised to 13). Fire never cripples.
- Head hits double damage afterwards.
- Real damage sets `ko_check_required`.

**KO check** *(Q21, Q35)*: permanent BODY − the wound state's stun malus,
against 10. Reason: adrenaline keeps a fighter at their personal maximum; the
wound penalty must not feed back into "do you go down". Failure = out of the fight, may
retry each round. Critical failure = GM decides.

**Crippling roll** *(Q22)*: per-mille roll. 5 % without medical care, 0.5 % with;
Schnelle Heilung 1 % / 0.1 %. "Crippled" has no mechanical meaning; the GM decides.

**Healing** *(Q18)*: `rest_day` heals 1/day with a healer, 1 per two days without
(progress counted in quarter-days). Schnelle Heilung doubles, Langsame Heilung
halves *(Q37: no healing roll; the wiki text was corrected)*. Healing drugs
("Heildrogen wirken normal") are not modeled yet. `complication_check` *(Q35)*: one roll per day the morning after, for
all current damage: permanent BODY vs 10 + current damage, no wound
reduction and no stun malus (it measures how the body handles hardship). Worse
wounds only raise the target. `Ok(None)` with a healer.

**Encumbrance** is the implemented table (it is the house rule; the wiki does not
have it). Reflexes lose inventory + armor encumbrance, Move loses inventory
encumbrance only. Capacity comes from the effective BODY, so a Mortal wound
(BODY thirded) can push a character into a higher encumbrance step *(Q36)*.
Integer math in `i64`: `weight * 10 / capacity`. Effective BODY 0 means
no capacity: any load gives the maximum malus (−8), no load gives 0.

## Design notes

- Effective values are computed on demand, never cached (see [conventions](conventions.md)).
- Wound penalties apply **before** encumbrance *(Q19)*.
- `Character::new(name, role, age, ConstructorAttributes { att, mov, coo, emp, luck,
  int, body, refl, tec })`. Named fields so values can't be passed in the wrong
  order. The struct exists only for the constructor; the sheet itself stores the
  `Attributes` map.
- Armor handling downcasts `Box<dyn InventoryItem>` to `Armor` and panics if a
  worn uuid is missing or not armor. That is a corrupted-data case.

## Persistence

`Character` derives serde. Attributes are keyed by `Display` name.

Load and save as TOML live in `src/persistence.rs` (the only file in the library
that does IO):

| Method | What it does |
|---|---|
| `to_toml()` / `Character::from_toml(&str)` | String round trip. |
| `save_to_file(path)` / `Character::load_from_file(path)` | File round trip; `save_to_file` replaces an existing file. |

All four return `Result<_, PersistenceError>` with the variants `Io`, `Parse`
and `Serialize`. The file format is plain serde TOML of `Character` (inventory
format: see [inventory](inventory.md)); it carries no version number yet.

## Known gaps

- Aging rules for characters older than 28 are unwritten (#22).
- Situational advantage tags (`hören`, …) are not applied automatically; callers
  use `modifier_for_tag` (#40).
- No function raises a skill or attribute in play (#41); edit `permanent` by hand.
- 63 tests, the largest suite. File is ~2 200 lines; splitting out damage resolution
  would be the first refactor if it grows.
