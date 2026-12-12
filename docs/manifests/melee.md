# melee

**Code:** `src/melee.rs` · **Depends on:** dice · **Used by:** character, weapons.

## Purpose

Definitions for melee skills, martial arts styles and actions, and the DAM
table. The rolls themselves live on `Character`.

## Public API

| Item | Notes |
|---|---|
| `SKILL_MELEE_GENERAL` = `"Nahkampf"`, `MELEE_GENERAL_CAP` = 3 | General melee skill; includes Dodge. |
| `MeleeClass` | `Short`, `Medium`, `Long`. `skill_name()`: `Nahkampf Kurz / Mittel / Lang`. |
| `MartialArtsStyle` | `Pruegeln`, `Boxen`, `Ringen`. `skill_name()`: `Kampfkunst Prügeln / Boxen / Ringen`. `key_attack_bonus(action)`. |
| `MartialArtsAction` | `Punch, Kick, Sweep, Block, Dodge, Disarm, Grapple, Throw, Hold, Escape, Choke`. `base_damage()`, `applies_dam()`. |
| `dam_for_body(body)` | Hand-to-hand damage modifier. |

Used through `Character::melee_level`, `check_melee`, `check_dodge`,
`check_martial_arts`, `martial_arts_damage`, `dam`.

## Rules encoded

- **General melee** caps at level 3. Above that, specializations by weapon class
  **continue the scale independently** *(Q23)*. Example: general 3, Kurz bought to 4
  → short weapons roll +4, medium and long still +3. Raising Mittel is a separate purchase.
- `melee_level(class)` = the specialization if the character has it, else general capped at 3.
- **Dodge** always uses the general level, capped at 3 *(Q24)*. Whether the explicit
  Ausweichen skill should base on general melee is undecided; it does not.
- **Unfamiliar weapon** within a known class: target +3 *(Q25)*.
- **Martial arts styles** *(Q26)*:

  | Style | Key attack bonuses |
  |---|---|
  | Prügeln | none |
  | Boxen | Punch +3, Sweep +3, Block +1 |
  | Ringen | Sweep +2, Grapple +4, Throw +3, Hold +4, Choke +2, Escape +4 |

  Key-attack bonus adds to the attack roll. Skill level adds 1:1 to damage.
- **Martial arts damage:** Punch 1d3, Kick 1d6, Throw 1d6, Choke 1d6, each + skill
  level; + DAM for everything except Choke. Minimum 0. Throw: stun check −2.
  Hold: +1 per round. Dodge: −2 on the attack.
- **DAM** (RB5 table, from the permanent BODY): ≤2 → −2, 3–4 → −1, 5–7 → 0,
  8–9 → +1, 10 → +2, 11–12 → +4, 13–14 → +6, 15+ → +8. Different from BTM.

## Design notes

- Role special abilities are abolished: they are ordinary skills, advantages,
  or replaced by reputation (Authority → COOL, Interface → INT, Jury Rig/Meditech
  → TECH, Streetdeal → Streetwise, …).

## Persistence

Enums derive serde. Skills are stored on the character by name.

## Known gaps

- Throw's stun check, Hold's per-round bonus and Dodge's −2 are stated in the
  action docs but not enforced by code.
- Skills with side effects beyond checks (Streetwise, Interface) are #42.
- 3 tests.
