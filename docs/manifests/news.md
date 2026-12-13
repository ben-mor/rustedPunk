# news

**Code:** `server/src/news/` (in `rusted-punk-server`), `server/migrations/0003_news.sql`, `server/templates/news*.html` · **Depends on:** `server` (campaigns, `authorize`, service errors), `flate2` and `roxmltree` for the import · **Used by:** the GM, by hand and together with AI agents (JSON API).

## Purpose

Session prep (#35, answers in #55): track world events and **which place
knows which news when**. In the Desaster setting news travel physically; the
trains of the line are the main carriers and are modelled as travelling
traders. Replaces the GM's Gnumeric sheet, which is imported once and then
kept in the database.

The news tracker is the GM's: players see nothing of it (`PrepareSession` is
GM only, both front doors answer 403).

## Start it locally

```bash
cargo run -p rusted-punk-server -- news import /path/to/events.gnumeric
cargo run -p rusted-punk-server -- news train "Train 1" LINE "FROM" "TO" 2002-03-25
cargo run -p rusted-punk-server                    # then open http://127.0.0.1:8047/
```

The campaign page links to the news tracker (GM only). `news import` refuses
a campaign that already has news; `--replace` deletes the campaign's whole
news tracker (also events added since) and imports again. Both commands work
on the local GM's first campaign, like `import`.

## Public API

### Commands

| Command | What it does |
|---|---|
| `news import FILE [--replace]` | Read the GM's spreadsheet (layout below) and print what it did: counts, which station names were matched to which place, stations that got a new place, warnings, and the literal train dates found on the line sheet |
| `news train CARRIER LINE FROM TO YYYY-MM-DD` | A train run: arrive at station `FROM` on the date, then every station to `TO` (either direction). Appended to the carrier's stops (created if new); a round trip is two runs. Stations are given by place name |

### Routes (GM only)

| JSON (`api.rs`), under `/api/campaigns/{c}/news` | |
|---|---|
| `GET` | Everything: `{places, events, links, carriers}` |
| `GET lines` | Train lines with stations |
| `GET places/{p}?month=YYYY-MM` | `{place, month, known: [...], carriers_here: [{name, arrive, depart, brings: [...]}]}`; without `month` the latest month with events |
| `POST events` `{place, month, text}` | 201 with the event |
| `DELETE events/{id}` | 204 |
| `GET events/{id}/spread` | `[{place, name, since, via}]`, earliest first |
| `PUT links` `{a, b, delay_months}` | Add a link or change its delay |
| `POST trains` `{carrier, line, from, to, arrive}` | Same as `news train`; 201 with the carrier |

A known event is `{event, origin, origin_name, month, text, since, via, how}`:
`how` is readable ("happened here", "from X", "with Train 1 from X"), `via`
the same as data: `{"how": "origin"}`, `{"how": "link", "from": place}` or
`{"how": "carrier", "carrier": id, "from": place}`.

| HTML (`web.rs`) | |
|---|---|
| `GET /campaigns/{c}/news[?month=]` | Places as a tree with how many events each knows in the month, attributes, carriers |
| `GET /campaigns/{c}/news/places/{p}[?month=]` | What people there know (month, where, what, since when and how), carriers present with what they bring, previous/next month, a form to add an event |
| `POST /campaigns/{c}/news/places/{p}/events` | The form (`month`, `text`); refused if `Origin` names another host |

### Modules

| Module | What it holds |
|---|---|
| `news` | `Month` (`YYYY-MM`), `Day` (`YYYY-MM-DD`, own calendar code, no date crate), ids, `Place`, `Event`, `Link`, `Carrier`, `Stop`, `World` |
| `news::spread` | `spread(world, origin, month)`, `knowledge(world, place, month)`, `known_counts`, `carried(world, carrier, stop)`; pure |
| `news::train` | `Line`, `Station`, `Line::schedule(from, to, arrive)`; pure |
| `news::gnumeric` | Reads the cells of a `.gnumeric` file (gzip + XML); pure |
| `news::import` | `plan(sheets)` (pure) and `apply(conn, campaign, plan, km_per_day)` (one transaction) |
| `news::store` | Storage functions; no permission checks |
| `news::service` | The news part of the service layer; checks `PrepareSession` |

## Rules encoded

### How news spread

An event is known where it happened from its month on. From a place that
knows it by month `t`:

- every **link** passes it on `delay_months` later (links work both ways,
  default delay 0);
- every **carrier stop** there that departs in month `t` or later takes it
  along; every later stop of that carrier knows it from the month the carrier
  arrives. A carrier never brings news backwards along its route, and news
  that reach a place after the carrier left miss it.

`spread` finds the earliest month for every place (shortest path over months;
both rules only move forward in time) and remembers how it got there.
"What do people at X know in month M" is every event that reached X by M,
newest first. A carrier at X in M brings everything it took on at earlier
stops.

Months are the unit for news, days for carriers: a stop counts for the month
of its arrival (delivering) and of its departure (picking up).

### Trains

A line is its stations in order, each with its distance in km from the first
and the days trains stay. A leg takes `ceil(km / km_per_day)` days (imported
lines: 150 km per day). A run arrives at the first
station on the given day, stays, travels, and so on; it also stays at the last
station.

### Import layout

- **First sheet, events.** Row 1 holds the months from column C on (German or
  English month names, the first three letters count, and `'01` or `2001`).
  Columns are consecutive months counted from the first header that parses; a
  header that does not match gets a warning.
  From row 2 on each row is a place: column B the name, indented with spaces
  for a sub-area of the place above (deeper indentation, deeper level);
  column A its attributes; each month cell one event; empty cells and `-` are
  nothing. Each sub-area gets a link to its parent, delay 0.
- **Second sheet, a train line.** A1 the line's name; each row with a name in
  A and a number in B is a station (B = km from the first station); the stay
  in days comes from the column headed `Aufenthalt` or `Stay` (else E). The
  train schedules in that sheet are formulas over each other, which the
  import does not evaluate; it lists the literal dates it finds so the GM can
  add the trains with `news train`.
- Station names are matched to places: same name ignoring case, punctuation
  and w/v; else a top-level place within two letters; else a top-level place
  whose name contains the station's. A station without a place gets a new
  top-level place without links.

## Design notes

- The GM's spreadsheet holds secrets. Its path is given at runtime; it is
  never copied into the repository, and the tests use invented fixtures
  (`gnumeric::fixture`).
- `spread` is pure and runs per request; with a few hundred events and a few
  dozen places a page takes milliseconds, so nothing is cached.
- Places are one table for cities, sub-areas and groups; a sub-area is a place
  with a parent. Every row that points at a place carries the campaign id, and
  composite foreign keys keep it inside the campaign.
- Lines are kept after the import so trains can be added later; carriers keep
  their computed stops, so editing a line does not move existing trains.
- `PrepareSession` is a campaign action for all GM prep (also meant for
  encounters #37 and loot #38).

## Persistence

Tables (migration `0003_news`): `news_places` (parent, name, attributes,
position), `news_events` (place, month, text), `news_links` (place pair stored
once with `place_a < place_b`, `delay_months`), `news_carriers`, `news_stops`
(position, place, arrive/depart day), `news_lines` (`km_per_day`),
`news_stations` (position, place, km, stay days). Months are stored as
`year * 12 + month - 1`, days as days since 1970-01-01.

## Tests

`cargo test -p rusted-punk-server news` (calendar, spreading over links and
carriers, train schedules, storage incl. campaign separation, Gnumeric reading,
the import on an invented fixture, the service) and `server/tests/news.rs`
(both front doors: the GM reads and writes, players get 403 and never an
event text, the form refuses other origins).

## Known gaps

- No HTML forms yet for links, trains, editing or deleting events, or places;
  the JSON API and the commands cover links, trains and deleting events.
  There is no way yet to add or rename places except the import.
- Train schedules are not read from the sheet's formulas; the GM adds runs
  with `news train` from the dates the import lists.
- The import does not link stations to each other or to anything but their
  sub-areas; trains carry news along the line, other routes need links.
- Delays are whole months. A link cannot be one-way.
- Events have no "who carries it" or reliability fields yet; #55 did not ask
  for them.
- Players never see news. Showing a player what their character heard would
  need a player-facing projection, not planned yet.
