# Manifests

One manifest per component. A manifest says what the component is for, what it
exposes, which rules it encodes, and what it does not do yet. If code and
manifest disagree, fix whichever is wrong in the same change.

## Components

| Manifest | Code | Role |
|---|---|---|
| [dice](dice.md) | `src/dice.rs` | Roller trait, dice expressions, skill checks |
| [character](character.md) | `src/character.rs`, `src/persistence.rs` | Character sheet, attributes, damage, luck, checks, TOML load/save |
| [health](health.md) | `src/health.rs` | Wound states and their penalties |
| [advantages](advantages.md) | `src/advantages.rs`, `data/advantages.toml` | Dis-/advantages and the modifier system |
| [inventory](inventory.md) | `src/inventory.rs` | Inventory, `Item`, `InventoryItem` trait, persistence |
| [armor](armor.md) | `src/armor.rs` | Armor, hit zones, per-zone degradation |
| [weapons](weapons.md) | `src/weapons.rs` | Weapons, catalog, fire modes, noise |
| [melee](melee.md) | `src/melee.rs` | Melee classes, martial arts, DAM |
| [chargen](chargen.md) | `src/chargen.rs`, `data/lifepath_*.toml` | Creation rules, lifepath, NSC generation |
| [cli](cli.md) | `src/main.rs`, `src/lib.rs` | Demo binary, library surface, workspace, build and test |
| [server](server.md) | `server/` | Web server: campaigns, permissions, player views, JSON API and HTML pages (M7) |
| [news](news.md) | `server/src/news/` | News tracker: editable places and connections (with distance), events per place and month, spreading over connections and travellers with hand-entered stops, limited by each event's newsworthiness, Gnumeric import (#35, #60) |
| [encounters](encounters.md) | `server/src/encounters/`, `data/encounters.toml` | Random encounters: weighted tables edited in the database, seeded from TOML, rolled with an optional NSC and the news where it happens (#37) |
| [loot](loot.md) | `server/src/loot/`, `data/loot.toml` | Loot: weighted items in categories, place types that weight the categories, edited in the database, seeded from TOML, roll N items (#38) |
| [rules-sources](rules-sources.md) | `docs/rules/`, `tools/fandom.py` | Where the rules come from, wiki sync |
| [campaign](campaign.md) | *(planned, M8)* | Workshop trading |

Cross-cutting: [conventions](conventions.md) (units, number types, serde
rules), milestones, issues and open questions live on GitHub:
[milestones](https://github.com/ben-mor/rustedPunk/milestones),
[issues](https://github.com/ben-mor/rustedPunk/issues).

## Dependency direction

```
dice  <-  health  <-  character  ->  inventory  <-  armor, weapons
                          ^   ^
              advantages -+   +- melee, chargen
```

`dice`, `health`, `advantages` and `melee` hold pure rules. `character` ties
them together. The only IO in the library is `persistence` (load/save a
`Character` as a TOML file); randomness always arrives through the `DieRoller`
trait.

The web server (`server/`, package `rusted-punk-server`, M7 #47) depends on
the library, never the other way round:

```
rusted-punk-server  ->  rusted-punk (engine)
inside the server:  api (JSON), web (HTML)  ->  service  ->  access, view, repo  ->  db
                    api, web  ->  news::service  ->  news::{spread, train}, news::store
                    api, web  ->  encounters::service  ->  encounters, encounters::store,
                                                          news::service, engine generate_nsc
                    api, web  ->  loot::service  ->  loot, loot::store
```

## Manifest layout

Each file uses the same headings: Purpose, Public API, Rules encoded, Design
notes, Persistence, Known gaps. Decision tags like *(Q17)* refer to answered
questions; the decision is stated in the manifest itself.

## Running the project

Build, test and the demo binary: [cli](cli.md). The web server:
[server](server.md), in short `cargo run -p rusted-punk-server` and open
http://127.0.0.1:8047/.
