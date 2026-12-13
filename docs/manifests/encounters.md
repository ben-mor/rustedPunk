# encounters

**Code:** `server/src/encounters/` (in `rusted-punk-server`), `server/migrations/0007_encounters.sql`, `server/templates/encounter*.html`, starter tables `data/encounters.toml` · **Depends on:** `server` (campaigns, `authorize`, objects), the engine (`generate_nsc`, `DieRoller`), `news` (what people know where the encounter happens), `toml` · **Used by:** the GM at the table, by hand and together with AI agents (JSON API).

## Purpose

Session prep (#37, answers in #56): a random encounter at the table in
seconds. Encounter tables are weighted lists, "text + odds" like the GM's
old Night City spreadsheet (roll 1..sum, look the number up). The GM edits
them in the database; a starter set comes from `data/encounters.toml`.
Entries are short and flexible on purpose: the GM adapts them at the table.

One roll gives the encounter, and on request

- an **NSC skeleton** (engine `generate_nsc`: attributes and lifepath),
  kept as a GM-only NSC of the campaign so it can be looked at and reused;
- the **news** where it happens (#35): what people at a place know in a
  month, and which travellers are there with what they bring.

Encounter tables are the GM's: players see nothing of them
(`PrepareSession`, both front doors answer 403).

## Start it locally

```bash
cargo run -p rusted-punk-server -- encounters seed        # load the starter tables
cargo run -p rusted-punk-server -- encounters tables      # tables with their numbers
cargo run -p rusted-punk-server -- encounters roll "Road by day"
cargo run -p rusted-punk-server -- encounters roll 1 --nsc --role Nomad --place Saltmarsh --month 2001-04
cargo run -p rusted-punk-server                           # then open http://127.0.0.1:8047/
```

The campaign page links to "Random encounters" (GM only): the roll form (table,
"with an NSC" with name and role, place and month for the news), the list of
tables, a form for a new table and the button that loads the starter tables.
Each table's page shows its entries with the rolls that land on them and their
chance, each entry a small form (text, weight; save, delete), a form to add an
entry, rename the table or delete it.

## Public API

### Commands

| Command | What it does |
|---|---|
| `encounters seed [FILE.toml]` | Load the starter tables (or those of `FILE`, same layout) the campaign does not have yet; prints which were added and which kept |
| `encounters tables` | Every table with its number, entry count, roll range and description |
| `encounters show TABLE` | A table's entries with their numbers and roll ranges |
| `encounters roll TABLE [--nsc] [--name NAME] [--role ROLE] [--place PLACE] [--month YYYY-MM]` | Roll; `--nsc`, `--name` or `--role` also generate and keep an NSC; `--place` adds the news there (`--month` left out: the latest month with events) |
| `encounters entry add TABLE TEXT [--weight N]` | Add an entry (weight 1 if left out) |
| `encounters entry delete ENTRY` | Remove an entry (its number from `encounters show`) |

`TABLE` is a name (ignoring case) or the number `encounters tables` shows;
`PLACE` as in the news commands. All work on the local GM's first campaign.

### Routes (GM only)

| JSON (`api.rs`), under `/api/campaigns/{c}/encounters` | |
|---|---|
| `GET tables` | Every table `{id, name, description, entries: [{id, table, text, weight}]}`, by name |
| `POST tables` `{name, description}` | 201 with the table; `description` may be left out |
| `GET tables/{t}` | One table |
| `PATCH tables/{t}` `{name, description}` | Either of them |
| `DELETE tables/{t}` | 204; deletes its entries too |
| `POST tables/{t}/entries` `{text, weight}` | 201 with the entry; `weight` 1 if left out |
| `PATCH entries/{e}` `{text, weight}` | Either of them |
| `DELETE entries/{e}` | 204 |
| `POST roll` `{table, nsc: {name, role}, place, month}` | `{table, table_name, roll, total, entry, text, nsc: {id, name, role, age}, news}`; all but `table` may be left out. `news` is the news tracker's place view (`{place, month, known, carriers_here}`), cut to the newest 5 |
| `POST seed` `{toml}` | Load the tables of that text, or (body or `toml` left out) the starter tables; `{added: [...], skipped: [...]}` |

A table name is refused (400) if empty, if it contains braces, or if the
campaign has a table of that name ignoring case. An entry needs a text and a
weight of at least 1. Rolling a table without entries is a 400.

| HTML (`web.rs`) | |
|---|---|
| `GET /campaigns/{c}/encounters` | The roll form, the tables, add a table, load the starter tables |
| `POST /campaigns/{c}/encounters/roll` | Form `table`, `nsc` (checkbox), `name`, `role`, `place`, `month` (all but `table` may be empty): shows the result with the same form below to roll again |
| `POST /campaigns/{c}/encounters/seed` | Load the starter tables, back to the overview |
| `GET /campaigns/{c}/encounters/tables/{t}` | The table's entries as forms |
| `POST /campaigns/{c}/encounters/tables` | Form `name`, `description`: new table, then to its page |
| `POST /campaigns/{c}/encounters/tables/{t}` | Same fields: change it |
| `POST /campaigns/{c}/encounters/tables/{t}/delete` | Delete it (the button asks first), then to the overview |
| `POST /campaigns/{c}/encounters/tables/{t}/entries` | Form `text`, `weight`: add an entry |
| `POST /campaigns/{c}/encounters/entries/{e}` | Same fields: change the entry |
| `POST /campaigns/{c}/encounters/entries/{e}/delete` | Delete the entry |

All form posts are refused if `Origin` names another host, and post without
htmx boosting, so a refused change shows its error page.

### Modules

| Module | What it holds |
|---|---|
| `encounters` | `TableId`, `EntryId`, `Table`, `Entry`, `pick(entries, roller)` (roll 1..sum, the entry it lands on), `fill(text, tables, roller)` (fills `{Table}` references), `find_table`; pure |
| `encounters::store` | Storage functions; no permission checks |
| `encounters::seed` | `STARTER` (the built-in `data/encounters.toml`), `parse`, `apply` (one transaction) |
| `encounters::service` | The encounter part of the service layer: tables and entries, `seed`, `roll`; checks `PrepareSession` (and `CreateObject` for an NSC) |

## Rules encoded

- **Weights.** An entry's chance is its weight over the sum of the table's
  weights. The roll is 1..sum; entries cover consecutive ranges in the GM's
  order (the table page shows them, e.g. `4–9`). Weights are whole numbers,
  at least 1.
- **References.** A table name in braces inside an entry, `{Names}`, is
  filled with a rolled entry of that table (ignoring case), itself filled in.
  So name generators are plain tables: `Names` is `{First names} {Nicknames}`.
  Unknown names and a lone brace stay as written. References are followed
  five deep; a table that names itself stops there.
- **NSC.** `generate_nsc` with the Desaster lifepath, age 16 + 2d10. The
  name may contain references; empty means `{Names}`, and without such a
  table the NSC is called "Stranger". The role is free text (the form offers
  the ten roles). The NSC is stored as a `gm_only` NSC owned by the GM; its
  GM notes hold the encounter (table, roll, text) and the lifepath lines.
- **News.** With a place, the result carries what people there know in the
  month (newest first) and the travellers there with what they bring, each
  cut to the newest 5: encountered people talk about that. Without a month,
  the latest month with events; without any events, no news part. A place
  the campaign does not have is a 404.

## Starter tables

`data/encounters.toml`, written for this in English: road by day, night
camp, settlement by day, ruins, railway; and building blocks filled in by
reference: `Names` (`First names`, `Nicknames`), `Motive` (a one-line
motive), `Goods`, `Crew names` (two parts), `Rumours` (for when the news
tracker has nothing).

The GM's old Night City list (his own, #56) is **not** in the repository:
its words overlap with the GM-secret news spreadsheet, and the mandatory
leak check refuses any such word. #56 allowed replacing it with new
post-apocalyptic entries, which the starter tables are. The GM can load his
list as a seed file of his own (`encounters seed FILE.toml`, same layout),
kept outside the repository, e.g. under the git-ignored `data/private/`.

Loading the starter tables adds only tables the campaign does not have by
name, so the GM's edits are never overwritten; to get a starter table back,
delete or rename his version first.

## Design notes

- Logic lives in the server, like the news tracker: tables are campaign data
  in SQLite; the engine provides the dice (`DieRoller`) and `generate_nsc`.
  `pick` and `fill` are pure and take the roller, so tests script the dice.
- Tables are unique by name ignoring case, because references find them by
  name.
- A roll is not stored; only its NSC, if asked for. The HTML roll is a POST
  (it may create an NSC) that shows the result directly.
- `PrepareSession` covers all GM prep, as planned in the news manifest.

## Persistence

Migration `0007_encounters`: `encounter_tables` (campaign, unique name,
description), `encounter_entries` (table, text, weight ≥ 1, position).
Entries carry the campaign id; a composite foreign key keeps them in their
table's campaign and deletes them with the table.

## Tests

`cargo test -p rusted-punk-server encounters` (pick and fill with scripted
dice, storage incl. campaign separation, seed parsing and applying, the
starter file's references, the service incl. NSC and news) and
`server/tests/encounters.rs` (both front doors: the GM edits and rolls,
players get 403 and never an entry text, a rolled NSC stays hidden from
players, forms refuse other origins).

## Known gaps

- Tables are not split by terrain or time of day as data; the table name and
  description say where it fits. A "which table for here" pick by place
  attributes could come with loot's place types (#38).
- Entries have no structured fields (count, gear, role); everything is text.
- No HTML form to load a seed file other than the starter tables; use
  `encounters seed FILE` or the JSON API.
- No ordering of entries other than the order they were added in.
- No import of the GM's Gnumeric encounter sheet; his Night City list comes
  in as a seed file of his own (see Starter tables).
- The starter tables are in English while the campaign is played in German;
  the GM edits or replaces them.
