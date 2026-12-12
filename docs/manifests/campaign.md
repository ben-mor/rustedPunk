# campaign

**Status: planned (M8, #54). No code yet.** Intended file: `src/campaign.rs`.

## Purpose

Workshop trading ("Handel in der Werkstattrunde"): an equipment-token economy
simulator for the group's workshop between adventures.

XP and Punktevergabe tracking is **out of scope**; that is a player matter.

## Rules to encode

**Phase 1, what the day offers:**
- Roll LUCK against 10, using the average LUCK of the participants.
- Points over 10, times the number of workers, are the potential tokens.
- A natural 10 triggers a special trade situation (re-roll LUCK, once per day at most).

**Phase 2, realization:**
- Average of Menschenkenntnis, Verhandeln and Tech across the round. Each worker
  contributes at least one value; each skill is present at least once.
- Rolled against 15, no botches or crits. Result × number of workers.

**Day's tokens** = min(phase 1, phase 2).

**Upkeep:** the workshop loses 1 token per day for each person that needs
support (food included).

**Acquiring an item:** roll LUCK + existing tokens (capped at 15) against item
rarity: common 10, rare 20, legendary 40. Then reduce tokens by 1.
`Availability` in [weapons](weapons.md) maps to these rarities.

## Design constraints

- Pure engine like the rest: all dice through `DieRoller` ([dice](dice.md)).
- State (token pool, workers) must be serializable.

## Open

- No open questions recorded. Detailed requirements to be confirmed with Ben when work starts.
