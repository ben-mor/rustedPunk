# Roadmap

Helper tool for a Cyberpunk 2020 campaign with extensive homebrew rules
(post-apocalyptic barter world, GURPS advantages, custom dice and damage rules).
Status as of 2026-07-10, branch `m4-m6` (PR #32, open).

## Milestones

| | Milestone | Issues | State | Manifests |
|---|---|---|---|---|
| M0 | Consolidate: merges, `usize` → `i32` | #18 | done, merged | [conventions](conventions.md) |
| M1 | Dice engine | #11 | done, merged | [dice](dice.md) |
| M2 | Damage details, injuries, healing | #19, #13 | done, merged (PR #28) | [character](character.md), [health](health.md) |
| M3 | Dis-/advantages | #10 | done, merged (PR #29, KO check PR #30) | [advantages](advantages.md) |
| M4 | Skills with special functions | #15 | done, **PR #32** | [melee](melee.md) |
| M5 | Weapons | #21 | done, **PR #32** | [weapons](weapons.md) |
| M6 | Character generation | #9 | done, **PR #32** | [chargen](chargen.md) |
| M7 | Web frontend | EPIC #33 | **on hold**, hosting/auth undecided (Q31) | — |
| M8 | Campaign tools | — | planned, no decisions blocking | [campaign](campaign.md) |
| — | Aging rules for characters over 28 | #22 | backlog, rules never written | [chargen](chargen.md) |
| — | Situational dis-/advantage tags in rolls | #40 | backlog | [advantages](advantages.md) |
| — | Training: raise skills and attributes with CP | #41 | backlog, attribute cost rule open | [character](character.md), [chargen](chargen.md) |

PR #32 closes #9, #15 and #21 when merged.

**Review focus for PR #32:** `data/lifepath_classic.toml` (transcription from a
text-less scan), the `GUESS` lines in `data/advantages.toml`, Sling and Molotov stats.

## M7: web frontend (EPIC #33)

Vision: a web service on Ben's server where the GM prepares sessions and players
maintain characters, live or as PDF printout, as each player prefers. AI agents
can interact with it.

**Blocked on Q31:** hosting (Docker or bare) and auth (per-user accounts or shared secret).

Sub-issues in priority order. Ben has detailed requirements for each; collect
them when the sub-issue starts, **do not begin without them**.

| Issue | Feature |
|---|---|
| #34 | Character maintenance UI, live and PDF. **First.** |
| #35 | News tracker with propagation: merchants carry news, replaces a Gnumeric sheet, AI-agent collaboration |
| #37 | Quick NSC / random encounters, post-apocalyptic adaptation; builds on `generate_nsc` |
| #38 | Loot generation, data-driven tables, refresh the ~150-item list |
| #39 | Session log with tags, unified with the character sheet; replaces the Fandom diary |
| #36 | Automated full-auto rolls in the UI. **Lowest.** The engine part exists. |

Ground rule: the rules engine stays a pure library; the web layer is a thin,
agent-friendly API on top (clean HTTP, possibly MCP).

**Prerequisites the engine does not have yet:**
- Loading and saving a `Character` (serde exists, no file functions).
- Skill advancement (target level × 10 CP, Q32).
- Anything with state across a session beyond `Character` fields.

## M8: campaign tools

Workshop token trading, see [campaign](campaign.md). No XP tracking.

## Engine gaps collected from the manifests

- `ENGINE-TODO` rules in the advantage catalog (half-Prellschaden, RUN factor, Pech, Bluter).
- Situational advantage tags are not applied to rolls (#40).
- No skill or attribute raises in play (#41).
- Aiming and precision modifiers, quick-draw, multiple-action penalty.
- Armor catalog and repair.
- Aging rules (#22).
- Inventory removal and iteration.

## Decided questions

Answered questions are written into the manifest of the component they affect.
`OPEN-QUESTIONS.md` holds only open ones; currently none.
