# news

**Code:** `server/src/news/` (in `rusted-punk-server`), `server/migrations/0003_news.sql`, `0004_news_stop_ids.sql`, `0005_news_link_distance.sql` and `0006_news_newsworthiness.sql`, `server/templates/news*.html` · **Depends on:** `server` (campaigns, `authorize`, service errors), `flate2` and `roxmltree` for the import · **Used by:** the GM, by hand and together with AI agents (JSON API).

## Purpose

Session prep (#35, answers in #55): track world events and **which place
knows which news when**. In the Desaster setting news travel physically, with
travelling traders: the trains of the line, expeditions and the like. Each
such **traveller** (in the code: `Carrier`) has a route of dated stops that
the GM enters by hand, "where each traveller will be when" (#60): travel
times change with events such as landslides, so there is no automatic
timetable. Places and the **connections** between them are the GM's too: he
adds, renames, moves and deletes places, and enters which places are
connected, with a news delay and a distance (km, travel days), so routes
exist only where he says. Replaces the GM's Gnumeric sheet, which is imported
once and then kept in the database.

The news tracker is the GM's: players see nothing of it (`PrepareSession` is
GM only, both front doors answer 403).

## Start it locally

```bash
cargo run -p rusted-punk-server -- news import /path/to/events.gnumeric
cargo run -p rusted-punk-server -- news place add "Saltmarsh" --attributes "salt, fish"
cargo run -p rusted-punk-server -- news connect Saltmarsh OTHER --delay 1 --km 120 --days 4
cargo run -p rusted-punk-server -- news places     # places with numbers and connections
cargo run -p rusted-punk-server -- news stop add "Caravan North" PLACE 2002-03-25 2002-04-02
cargo run -p rusted-punk-server -- news travellers  # stops with their numbers
cargo run -p rusted-punk-server                    # then open http://127.0.0.1:8047/
```

The campaign page links to the news tracker (GM only); its overview lists the
places with their connections (and a form to add one) and the travellers.
Each place's page has its connections as forms (delay, km, travel days;
save, remove, connect to another place), its sub-areas with a form for a new
one, and a form to rename, move or delete it. Each traveller's page has its stops as forms (add, change,
delete; rename or delete the traveller). `news import` refuses
a campaign that already has news; `--replace` deletes the campaign's whole
news tracker (also events added since) and imports again. Both commands work
on the local GM's first campaign, like `import`.

## Public API

### Commands

| Command | What it does |
|---|---|
| `news import FILE [--replace]` | Read the GM's spreadsheet (layout below) and print what it did: counts, which station names were matched to which place, stations that got a new place, warnings, and the literal train dates found on the line sheet |
| `news places` | Every place as a tree, with its number, attributes and connections |
| `news place add NAME [--in PLACE] [--attributes TEXT]` | A new place; with `--in` a sub-area of `PLACE` (connected to it, delay 0) |
| `news place edit PLACE [--name NAME] [--in PLACE \| --top] [--attributes TEXT]` | Rename, move under another place or to the top, change the attributes; what is not given stays |
| `news place delete PLACE` | Delete the place with its events, connections and traveller stops; refused while it has sub-areas |
| `news connect PLACE PLACE [--delay MONTHS] [--km KM] [--days DAYS]` | Connect two places or change their connection; what is not given stays as it was (new: delay 0, no distance) |
| `news disconnect PLACE PLACE` | Remove the connection |
| `news events [PLACE]` | Every event (of the place) with its number, month, place and newsworthiness |
| `news event add PLACE YYYY-MM TEXT [--worth N]` | A new event; newsworthiness `N`, default 5 |
| `news event edit EVENT --worth N` | Change how far the news of event number `EVENT` travel |
| `news travellers` | Every traveller with its stops (number, arrival, departure, place) |
| `news stop add TRAVELLER PLACE ARRIVE [DEPART]` | The traveller is at the place from `ARRIVE` to `DEPART` (`YYYY-MM-DD`; without `DEPART` it passes through that day). A new traveller name creates the traveller; names ignore case |

`PLACE` is a name (ignoring case) or the number `news places` shows; a name
several places share (two sub-areas called "Near") is refused, give the
number then.
| `news stop edit STOP PLACE ARRIVE [DEPART]` | Moves stop number `STOP` to another place or other days |
| `news stop delete STOP` | Removes the stop |
| `news train CARRIER LINE FROM TO YYYY-MM-DD` | Convenience for trains: arrive at station `FROM` on the date, then every station to `TO` (either direction), using the line's distances and stays. Adds those stops to the traveller (created if new); a round trip is two runs. Stations are given by place name |

### Routes (GM only)

| JSON (`api.rs`), under `/api/campaigns/{c}/news` | |
|---|---|
| `GET` | Everything: `{places, events, links, carriers}` |
| `GET lines` | Train lines with stations |
| `GET places/{p}?month=YYYY-MM` | `{place, month, known: [...], carriers_here: [{name, arrive, depart, brings: [...]}]}`; without `month` the latest month with events |
| `POST places` `{name, parent, attributes}` | 201 with the place; `parent` (for a sub-area, which gets a connection to it with delay 0) and `attributes` may be left out |
| `PATCH places/{p}` `{name, parent, attributes}` | Any of them; `"parent": null` moves it to the top. Refused if it would lie inside itself |
| `DELETE places/{p}` | 204; deletes its events, connections and traveller stops (and its station on a line). 400 while it has sub-areas |
| `POST events` `{place, month, text, newsworthiness}` | 201 with the event; `newsworthiness` may be left out (5) |
| `PATCH events/{id}` `{newsworthiness}` | The changed event |
| `DELETE events/{id}` | 204 |
| `GET events/{id}/spread` | `[{place, name, since, via, left}]`, earliest first; `left` is what is left of the newsworthiness when the place first hears of it |
| `PUT links` `{a, b, delay_months, km, travel_days}` | Add a connection or replace its values; all but `a` and `b` may be left out (delay 0, distance unknown) |
| `DELETE links/{a}/{b}` | 204; either order |
| `POST trains` `{carrier, line, from, to, arrive}` | Same as `news train`; 201 with the carrier |
| `GET travellers` | Every traveller `{id, name, stops: [{id, place, arrive, depart}]}`, stops in date order |
| `POST travellers` `{name}` | 201 with the new traveller |
| `GET travellers/{t}` | One traveller |
| `PATCH travellers/{t}` `{name}` | Rename |
| `DELETE travellers/{t}` | 204; deletes its stops too |
| `POST travellers/{t}/stops` `{place, arrive, depart}` | 201 with the stop; `depart` may be left out (passing through) |
| `PUT stops/{s}` `{place, arrive, depart}` | Change a stop |
| `DELETE stops/{s}` | 204 |

A stop is refused (400) if it leaves before it arrives, names a place the
campaign does not have, or overlaps another stop of the same traveller (a
traveller cannot be in two places at once; leaving one place and arriving at
the next on the same day is fine). A train run is refused as a whole if one
of its stops overlaps.

A known event is `{event, origin, origin_name, month, text, newsworthiness,
since, via, left, how}`: `newsworthiness` is the event's, `left` the most of
it that has reached the place by the month (for a carrier: on arrival);
`how` is readable ("happened here", "from X", "with Train 1 from X"), `via`
the same as data: `{"how": "origin"}`, `{"how": "link", "from": place}` or
`{"how": "carrier", "carrier": id, "from": place}`.

| HTML (`web.rs`) | |
|---|---|
| `GET /campaigns/{c}/news[?month=]` | Places as a tree with how many events each knows in the month, attributes, carriers; each train line with its stations (km from the first, travel days from the one before, stay) and a form for a train run |
| `POST /campaigns/{c}/news/lines/{l}/runs` | Form `carrier`, `from`, `to` (station place numbers), `arrive`: the same as `news train`, then to the traveller's page |
| `GET /campaigns/{c}/news/places/{p}[?month=]` | What people there know (month, where, what, since when and how, newsworthiness left of the event's), carriers present with what they bring, previous/next month, a form to add an event, the events that happened there with their newsworthiness as small forms |
| `POST /campaigns/{c}/news/places/{p}/events` | The form (`month`, `text`, `newsworthiness`, empty: 5); refused if `Origin` names another host |
| `POST /campaigns/{c}/news/events/{e}` | Form `newsworthiness` (and `month`, to come back to): change it, then back to the event's place |
| `POST /campaigns/{c}/news/places` | Form `name`, `parent` (empty: top level), `attributes`: new place, then to its page |
| `POST /campaigns/{c}/news/places/{p}` | Same fields: change the place |
| `POST /campaigns/{c}/news/places/{p}/delete` | Delete it (the button asks first, naming what goes with it), then to the overview |
| `POST /campaigns/{c}/news/places/{p}/connections` | Form `other`, `delay_months`, `km`, `travel_days` (empty: unknown): add or change a connection |
| `POST /campaigns/{c}/news/places/{p}/connections/{o}/delete` | Remove the connection |
| `GET /campaigns/{c}/news/travellers/{t}` | A traveller's stops, each a small form (place, arrives, leaves; save, delete, link to the news there), a form to add a stop, rename and delete |
| `POST /campaigns/{c}/news/travellers` | Form `name`: new traveller, then to its page |
| `POST /campaigns/{c}/news/travellers/{t}` | Form `name`: rename |
| `POST /campaigns/{c}/news/travellers/{t}/delete` | Delete the traveller, then to the overview |
| `POST /campaigns/{c}/news/travellers/{t}/stops` | Form `place`, `arrive`, `depart` (may be empty): add a stop |
| `POST /campaigns/{c}/news/stops/{s}` | Same fields: change the stop |
| `POST /campaigns/{c}/news/stops/{s}/delete` | Delete the stop |

All form posts are refused if `Origin` names another host. The traveller,
place, connection and newsworthiness forms post without htmx boosting, so a refused change
shows its error page instead of silently doing nothing.

### Modules

| Module | What it holds |
|---|---|
| `news` | `Month` (`YYYY-MM`), `Day` (`YYYY-MM-DD`, own calendar code, no date crate), ids, `Place`, `Event`, `Link` (a connection), `Carrier` (a traveller), `Stop` (stored, with id), `StopTimes` (place, arrive, optional depart; input and overlap check), `World` (`is_within` for sub-areas), `tree_order` |
| `news::spread` | `spread(world, event)`, `knowledge(world, place, month)`, `known_counts`, `carried(world, carrier, stop)`; pure |
| `news::train` | `Line`, `Station`, `Line::schedule(from, to, arrive)`; pure |
| `news::gnumeric` | Reads the cells of a `.gnumeric` file (gzip + XML); pure |
| `news::import` | `plan(sheets)` (pure) and `apply(conn, campaign, plan, km_per_day)` (one transaction) |
| `news::store` | Storage functions; no permission checks |
| `news::service` | The news part of the service layer; checks `PrepareSession` |

## Rules encoded

### How news spread

An event is known where it happened from its month on. From a place that
knows it by month `t`:

- every **link** (connection) passes it on `delay_months` later (links work
  both ways, default delay 0). Places pass news only along links the GM
  entered; there is no implied connection between all places. A link's
  `km` and `travel_days` are for planning routes and do not change how news
  spread;
- every **traveller stop** there that departs in month `t` or later takes it
  along; every later stop of that traveller knows it from the month it
  arrives. "Later" is date order: a traveller's stops are always sorted by
  arrival (then departure), whatever order the GM entered them in. A carrier never brings news backwards along its route, and news
  that reach a place after the carrier left miss it.

**Newsworthiness** (Ben, 2026-12-13): every event has one, an integer the GM
sets (the program never guesses it); new and imported events get 5, since
most news travel about five stations along a train line. It drops by one
per **hop**, and at 0 the news stop travelling:

- crossing a connection between two places is one hop;
- each leg of a traveller from one stop to the next is one hop (a train that
  takes news three stops on uses three);
- the connection between a place and its own sub-area (its direct parent or
  child) is **no hop**, whatever its delay: the news pass it even at 0, so a
  city and its quarters know the same. A 0 event (weather such as a winter)
  thus stays within its city.

`spread` finds the earliest month for every place and remembers how it got
there and what is left. A place may hear of an event early with little left
(by a long way) and later with more (by a shorter but slower one), and only
the latter may get further; so the search keeps, per place, every arrival
that no other beats in both month and newsworthiness left (a shortest-path
search over month, place and what is left; both rules only move forward in
time).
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
  nothing. Each sub-area gets a link to its parent, delay 0. Events get
  newsworthiness 5, except a cell whose whole text is `Winter` (any case):
  0, as nobody elsewhere cares that others had winter too.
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
  with a parent, and it may be moved under another place or to the top.
  Lists show places as a tree (`tree_order`): top-level places in the order
  they were added, each followed by its sub-areas.
- A connection's distance is both km and travel days, each optional: km is
  the way itself, travel days what it usually takes (by train, on foot, ...),
  which the GM judges. Neither is computed from the other.
- A new sub-area is connected to its place with delay 0, as the import does.
  Moving a place does not touch its connections.
- Deleting a place takes its events, connections and traveller stops with it
  (the HTML button names how many); a place with sub-areas cannot be deleted. Every row that points at a place carries the campaign id, and
  composite foreign keys keep it inside the campaign.
- Lines are kept after the import so trains can be added later; carriers keep
  their computed stops, so editing a line does not move existing trains.
- `PrepareSession` is a campaign action for all GM prep (also used by
  encounters #37, meant for loot #38). An encounter rolled at a place shows
  what people there know ([encounters](encounters.md)).

## Persistence

Tables (migrations `0003_news`, `0004_news_stop_ids`, `0005_news_link_distance`, `0006_news_newsworthiness`): `news_places` (parent, name, attributes,
position), `news_events` (place, month, text, `newsworthiness`; `0006` gave
existing events 5 and those whose text is `Winter` 0, as the import does),
`news_links` (place pair stored
once with `place_a < place_b`, `delay_months`, optional `km` and
`travel_days`), `news_carriers` (travellers), `news_stops`
(own id, place, arrive/depart day; `0004` replaced the earlier position
column, keeping existing stops), `news_lines` (`km_per_day`),
`news_stations` (position, place, km, stay days). Months are stored as
`year * 12 + month - 1`, days as days since 1970-01-01.

## Tests

`cargo test -p rusted-punk-server news` (calendar, spreading over links and
travellers, newsworthiness per hop and its free sub-area links, a later
arrival with more left, train schedules, storage incl. campaign separation and the stop
and newsworthiness migrations, Gnumeric reading, the import on an invented fixture (winter cells get 0), the service
incl. overlapping stops, editing and deleting places, cycles, connections
with distance) and `server/tests/news.rs` (both front doors: the GM
reads and writes, places, connections, travellers and their stops through
the API and the forms,
players get 403 and never an event text or traveller, forms refuse other
origins).

## Known gaps

- No HTML forms yet for train runs or for deleting events; the JSON API and
  the commands cover trains, the API deleting events. Of an event only the
  newsworthiness can be changed; text, month and place need delete and add.
- Place names need not be unique (several sub-areas may be called "Near");
  the commands then want the place's number.
- Train schedules are not read from the sheet's formulas, and there is no
  repeating timetable: the GM enters stops by hand (#60) or adds train runs
  with `news train` from the dates the import lists. No HTML form for train
  runs; the traveller page covers single stops.
- A travel leg is not checked against distances: the GM decides how long the
  way from one stop to the next takes. Connections' travel days are shown,
  not used: stops need not follow connections, and nothing suggests a
  stop's dates from them yet.
- The import does not link stations to each other or to anything but their
  sub-areas; trains carry news along the line, other routes need links.
- Delays are whole months. A link cannot be one-way.
- Events have no "who carries it" or reliability fields yet; #55 did not ask
  for them.
- Players never see news. Showing a player what their character heard would
  need a player-facing projection, not planned yet.
