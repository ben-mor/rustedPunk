# loot

**Code:** `server/src/loot/` (in `rusted-punk-server`), `server/src/web/loot.rs`, `server/migrations/0007_loot.sql`, `server/templates/loot*.html`, starter list `data/loot.toml` · **Depends on:** `server` (campaigns, `authorize`), the engine (`DieRoller`), `toml` · **Used by:** the GM at the table, by hand and together with AI agents (JSON API).

## Purpose

Session prep (#38, answers in #57): what the characters find when they
search a place, rolled in seconds. Looting happens all the time in the
post-apocalyptic setting.

The GM's old spreadsheet was one weighted list: item and odds, roll 1..sum,
show N items. That is kept as the "anywhere" roll. On top, items belong to
**categories** (clothing, household, food, weapons, electronics, tools,
things, personal, medical, books), and **place types** (apartment, library,
park, workshop, vehicle, corpse, shop, clinic) weight the categories, so a
library turns up books and a park does not.

Everything is the GM's and lives in the database: items, categories and
place types are edited in the browser or over the JSON API. A starter list
comes from `data/loot.toml`. Players see nothing of it (`PrepareSession`,
both front doors answer 403).

## Start it locally

```bash
cargo run -p rusted-punk-server -- loot seed               # load the starter list
cargo run -p rusted-punk-server -- loot categories         # categories with their numbers
cargo run -p rusted-punk-server -- loot places             # place types with their weights
cargo run -p rusted-punk-server -- loot roll Library -n 5  # five items found in a library
cargo run -p rusted-punk-server -- loot roll               # five items anywhere
cargo run -p rusted-punk-server                            # then open http://127.0.0.1:8047/
```

The campaign page links to "Loot" (GM only): the roll form (place type or
anywhere, how many items), the place types with their category shares, the
categories with item counts, forms to add a category or place type, and the
button that loads the starter list. A category's page shows its items as
small forms (text, weight, category to move it to; save, delete) with each
item's chance within the category. A place type's page is one form: name,
description and a weight per category (0 or empty: never found there), with
each category's chance.

## Public API

### Commands

| Command | What it does |
|---|---|
| `loot seed [FILE.toml]` | Load the starter list (or that of `FILE`, same layout): categories and place types the campaign does not have yet; prints what was added and what kept |
| `loot categories` | Every category with its number, item count and total weight |
| `loot show CATEGORY` | A category's items with their numbers and weights |
| `loot places` | Every place type with its number and category weights |
| `loot roll [PLACE_TYPE] [-n N]` | Roll N items (5 if left out) at a place type, or anywhere |
| `loot item add CATEGORY TEXT [--weight N]` | Add an item (weight 1 if left out) |
| `loot item delete ITEM` | Remove an item (its number from `loot show`) |

`CATEGORY` and `PLACE_TYPE` are a name (ignoring case) or a number. All work
on the local GM's first campaign.

### Routes (GM only)

| JSON (`api.rs`), under `/api/campaigns/{c}/loot` | |
|---|---|
| `GET categories` | Every category `{id, name, items: [{id, category, text, weight}]}`, by name |
| `POST categories` `{name}` | 201 with the category |
| `PATCH categories/{k}` `{name}` | Rename it |
| `DELETE categories/{k}` | 204; deletes its items, place types lose its weight |
| `POST categories/{k}/items` `{text, weight}` | 201 with the item; `weight` 1 if left out |
| `PATCH items/{i}` `{text, weight, category}` | Any of them; a new `category` moves it to that category's end |
| `DELETE items/{i}` | 204 |
| `GET place-types` | Every place type `{id, name, description, weights: [{category, weight}]}`, by name |
| `POST place-types` `{name, description, weights}` | 201 with the place type; `description` and `weights` may be left out |
| `GET place-types/{p}` | One place type |
| `PATCH place-types/{p}` `{name, description, weights}` | Any of them; `weights` replaces all weights, a weight of 0 drops the category |
| `DELETE place-types/{p}` | 204; categories and items stay |
| `POST roll` `{place_type, count}` | `{place_type, place_type_name, items: [{item, category, category_name, text, roll, total}]}`; both may be left out (anywhere, 5 items) |
| `POST seed` `{toml}` | Load the list of that text, or (body or `toml` left out) the starter list; `{added, added_place_types, skipped}` |

Category and place-type names are refused (400) if empty, if they contain
braces, or if the campaign has one of that name ignoring case. An item needs
a text and a weight of at least 1. A roll asks for 1 to 100 items; a place
type whose categories have no items, or a campaign without items, is a 400.

| HTML (`web/loot.rs`) | |
|---|---|
| `GET /campaigns/{c}/loot` | Roll form, place types, categories, add forms, load the starter list |
| `POST /campaigns/{c}/loot/roll` | Form `place_type` (empty: anywhere), `count`: shows the items with the same form below to roll again |
| `POST /campaigns/{c}/loot/seed` | Load the starter list, back to the overview |
| `GET /campaigns/{c}/loot/categories/{k}` | The category's items as forms |
| `POST /campaigns/{c}/loot/categories` | Form `name`: new category, then to its page |
| `POST /campaigns/{c}/loot/categories/{k}` | Form `name`: rename it |
| `POST /campaigns/{c}/loot/categories/{k}/delete` | Delete it with its items (the button asks first, naming the count) |
| `POST /campaigns/{c}/loot/categories/{k}/items` | Form `text`, `weight`: add an item |
| `POST /campaigns/{c}/loot/items/{i}` | Form `text`, `weight`, `category`: change or move the item, back to the category it was in |
| `POST /campaigns/{c}/loot/items/{i}/delete` | Delete the item |
| `GET /campaigns/{c}/loot/place-types/{p}` | The place type as one form, a weight per category |
| `POST /campaigns/{c}/loot/place-types` | Form `name`, `description`, `weight_{category}`: new place type, then to its page |
| `POST /campaigns/{c}/loot/place-types/{p}` | Same fields: change it (weights 0 or empty: never) |
| `POST /campaigns/{c}/loot/place-types/{p}/delete` | Delete it (the button asks first) |

All form posts are refused if `Origin` names another host, and post without
htmx boosting, so a refused change shows its error page.

### Modules

| Module | What it holds |
|---|---|
| `loot` | `CategoryId`, `ItemId`, `PlaceTypeId`, `Category`, `Item`, `PlaceType`, `CategoryWeight`, `pick_weighted` (roll 1..sum, what it lands on), `find_one` (one item, anywhere or at a place type), `fill` (choices in braces), `find_category`, `find_place_type`; pure |
| `loot::store` | Storage functions; no permission checks |
| `loot::seed` | `STARTER` (the built-in `data/loot.toml`), `parse`, `apply` (one transaction) |
| `loot::service` | The loot part of the service layer: categories, items, place types, `seed`, `roll`; checks `PrepareSession` |

## Rules encoded

- **Anywhere.** Without a place type, an item's chance is its weight over
  the sum of all items' weights: the old spreadsheet's roll 1..sum.
- **Place types.** With a place type, a roll first picks a category by the
  place type's weights, then an item of that category by the item weights.
  A category the place type does not list (weight 0) is never found there;
  neither is a category without items. So a category's share at a place
  does not depend on how many items it has.
- **N items.** Each item is rolled on its own; the same item may come up
  twice. 5 if not said (the form's default), at most 100.
- **Choices in braces**, filled in when rolled, as in the old list:
  - `{1-75: hand, 76-100: push}`: roll 1 to the highest number, take the
    part whose range holds it; `;` separates as well as `,`, and a roll in
    a gap between ranges takes the next part;
  - `{1d100}` (also `{2W6}`): a dice roll, at most 100 dice;
  - `{Food}`: a rolled item of that category (ignoring case), itself filled
    in, five deep at most;
  - anything else in braces, and a lone brace, stays as written.
- Weights are whole numbers, at least 1 (0 on a place type means "never"
  and is not stored).

## Starter list

`data/loot.toml`: the GM's weighted list ("Liste_Gewichtet", #57), all 166
items with their weights, translated into English and sorted into ten
categories (his unfinished grouping sheet suggested clothing, household,
weapons, electronics, food, tools, things, sanitary, literature; medical
items got their own category and "sanitary" became "Personal", with
jewellery and cosmetics). The inline choices of the old list
(`(1-95: ceramic; 96-100: steel)`, `1D100 pieces`) became braces; size
placeholders such as `{n}mm` became plain text (`n mm`), the GM fills them
in. "Grach", "Disks" and "Epas" are kept as written. Eight place types with
invented weights: apartment, library, park, workshop, vehicle, corpse, shop,
clinic.

Why English: the mandatory leak check refuses words shared with the GM-secret
news spreadsheet, and several German item words are among them; the GM
decided the same for the encounter tables (#62). A German version converted
from his sheet can be kept outside the repository, e.g. under the git-ignored
`data/private/`, and loaded with `loot seed FILE.toml`.

Loading the starter list adds only categories and place types the campaign
does not have by name, so the GM's edits are never overwritten. A place type
in a seed file may name categories of the file or of the campaign; one
naming neither stops the whole load.

## Design notes

- Logic lives in the server like the other session prep: the lists are
  campaign data in SQLite; the engine provides the dice. `find_one`, `fill`
  and `pick_weighted` are pure and take the roller, so tests script the dice.
- Two-stage roll for place types (category, then item) rather than
  multiplying item weights: a place type then reads as plain shares
  ("library: books 69 %"), and adding items to a category does not shift
  what is found where.
- Names are unique ignoring case because seed files and `{Category}` find
  categories by name.
- A roll is not stored; the HTML roll is a POST that shows the result.
- The engine's item catalogs (weapons, armour) are not linked: loot items
  are short texts like the encounter entries.

## Persistence

Migration `0007_loot`: `loot_categories` (campaign, unique name),
`loot_items` (category, text, weight ≥ 1, position), `loot_place_types`
(campaign, unique name, description), `loot_place_type_weights` (place
type, category, weight ≥ 1). Rows carry the campaign id; composite foreign
keys keep them in their campaign and delete items and weights with their
category, and weights with their place type.

## Tests

`cargo test -p rusted-punk-server loot` (weighted pick anywhere and per
place type, filling choices with scripted dice, storage incl. campaign
separation, seed parsing and applying incl. the starter file, the service
incl. names and players, the place-type form) and `server/tests/loot.rs`
(both front doors: the GM edits and rolls, players get 403 and never an
item, forms refuse other origins).

## Known gaps

- No rarity or availability from the engine's catalogs, and no prices; an
  item is a text with a weight (#38 mentions both; #57 asked for odds only).
- Place types are not linked to the news tracker's places (a place could
  name its place type, so "search here" needs no choice).
- No HTML form to load a seed file other than the starter list; use
  `loot seed FILE` or the JSON API.
- Items keep the order they were added in; no reordering.
- The starter list is in English while the campaign is played in German;
  the GM edits or replaces it.
