# Roadmap

Helper tool for a Cyberpunk 2020 campaign with extensive homebrew rules
(post-apocalyptic barter world, GURPS advantages, custom dice and damage rules).
Status as of 2026-12-12: M4–M6 merged (PR #32).

## Milestones

| | Milestone | Issues | State | Manifests |
|---|---|---|---|---|
| M0 | Consolidate: merges, `usize` → `i32` | #18 | done, merged | [conventions](conventions.md) |
| M1 | Dice engine | #11 | done, merged | [dice](dice.md) |
| M2 | Damage details, injuries, healing | #19, #13 | done, merged (PR #28) | [character](character.md), [health](health.md) |
| M3 | Dis-/advantages | #10 | done, merged (PR #29, KO check PR #30) | [advantages](advantages.md) |
| M4 | Skills with special functions | #15 | done, merged (PR #32) | [melee](melee.md) |
| M5 | Weapons | #21 | done, merged (PR #32) | [weapons](weapons.md) |
| M6 | Character generation | #9 | done, merged (PR #32) | [chargen](chargen.md) |
| M7 | Web frontend | EPIC #33 | architecture decided (Q31); next: foundation #47 | — |
| M8 | Campaign tools | — | planned, no decisions blocking | [campaign](campaign.md) |
| — | Aging rules for characters over 28 | #22 | backlog, rules never written | [chargen](chargen.md) |
| — | Situational dis-/advantage tags in rolls | #40 | backlog | [advantages](advantages.md) |
| — | Training: raise skills and attributes with CP | #41 | backlog, attribute cost rule open | [character](character.md), [chargen](chargen.md) |
| — | Skills with side effects (Streetwise, Interface) | #42 | backlog, split from #15 | [melee](melee.md) |
| — | Grenades and Molotov area damage | #43 | backlog, split from #21 | [weapons](weapons.md) |
| — | Lifepath: sibling relationship per sibling | #44 | backlog | [chargen](chargen.md) |
| — | Silent weapons need no silencer | #45 | backlog | [weapons](weapons.md) |

**PR #32 review results:** `data/lifepath_classic.toml` confirmed by Ben; Sling
stats set by Ben; Molotov is thrown, otherwise a guess until #43; the `GUESS`
lines in `data/advantages.toml` are resolved with #40.

## M7: web frontend (EPIC #33)

Vision: a web service on Ben's server where the GM prepares sessions and players
maintain characters, live or as PDF printout, as each player prefers. AI agents
can interact with it.

**Decided 2026-12-12 (Q31 resolved):**
- **Hosting:** bare install on Ben's server. Docker is not planned.
- **Structure:** Cargo workspace with the engine library plus a `rusted-punk-server`
  binary (axum + SQLite). One service layer, two front doors: HTML (rendered on the
  server, htmx, live pushes via server-sent events) and JSON for agents.
- **Roles:** per-user accounts; `Membership(user, campaign, role)` with role GM or
  Player per campaign. Objects have an owner and a visibility (GM only / owner + GM /
  group). One central `authorize(actor, action, resource)` with a full test table.
- **Hidden information:** single facts (e.g. the reliability of a found gun) and whole
  dis-/advantages can be GM-only; objects get GM notes. The player view omits hidden
  facts and leaves no trace of them. Other players see name and appearance only.
- **Rolls:** the player requests, the GM picks modifiers, the server rolls and pushes
  the result. Hidden modifiers are folded into the result; known ones are listed.
- **Login (#48):** username and password, plus magic email link via an SMTP account.
  Until then the server runs local-only (127.0.0.1) and logs in as GM automatically.

Sub-issues in priority order. Ben has detailed requirements for each; collect
them when the sub-issue starts, **do not begin without them**.

| Issue | Feature |
|---|---|
| #47 | Foundation: server skeleton, SQLite, roles and hidden information, local mode. **First.** |
| #35 | News tracker with propagation: merchants carry news, replaces a Gnumeric sheet, AI-agent collaboration |
| #37 | Quick NSC / random encounters, post-apocalyptic adaptation; builds on `generate_nsc` |
| #38 | Loot table lookup / generation, data-driven tables, refresh the ~150-item list |
| #48 | Login: username/password + magic email link. **Before players get access.** |
| #34 | Character maintenance UI, live and PDF |
| #39 | Session log with tags, unified with the character sheet; replaces the Fandom diary |
| #36 | Automated full-auto rolls in the UI. **Lowest.** The engine part exists. |

Ground rule: the rules engine stays a pure library; the web layer is a thin,
agent-friendly API on top (clean HTTP, possibly MCP).

**Prerequisites the engine does not have yet:**
- Loading and saving a `Character` (serde exists, no file functions); part of #47.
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
