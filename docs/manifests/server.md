# server

**Code:** `server/` (package `rusted-punk-server`, edition 2021) · **Depends on:** the engine (`rusted-punk`), `axum`, `tokio`, `rusqlite`, `askama`, `flate2` + `roxmltree` (news import), `toml` (encounter tables, loot list) · **Used by:** Ben in the browser, later players and AI agents.

## Purpose

The web app of milestone M7 (EPIC #33, foundation #47): campaigns, their
characters and NSCs, and who may see what. The GM screens (news #35,
encounters #37, loot #38) and the character UI (#34) build on it.

The server depends on the engine, never the other way round: the engine stays
a pure rules library and knows nothing about users, permissions or the web.

So far it serves one read-only vertical slice (list and view the characters
and NSCs of a campaign), the GM's news tracker (#35, own manifest
[news](news.md)), random encounters (#37, own manifest
[encounters](encounters.md)) and loot (#38, own manifest [loot](loot.md))
through two front doors, HTML pages and a JSON API, in
**local mode** only (no login yet, #48).

## Start it locally

```bash
cargo run -p rusted-punk-server            # then open http://127.0.0.1:8047/
```

The first start creates the database (default
`~/.local/share/rustedpunk/rustedpunk.sqlite`), the user `gm` and the campaign
`Desaster`. Stop with Ctrl-C. To have something to look at, roll an NSC with
the engine and import it (works while the server runs):

```bash
cargo run -- chargen --desaster --save /tmp/rex.toml Rex Nomad 27
cargo run -p rusted-punk-server -- import /tmp/rex.toml
curl http://127.0.0.1:8047/health                 # {"status":"ok","schema_version":2}
curl http://127.0.0.1:8047/api/campaigns          # [{"id":1,"name":"Desaster","role":"gm"}]
curl http://127.0.0.1:8047/api/campaigns/1/objects
```

Other port or a throwaway database:

```bash
RUSTEDPUNK_BIND=127.0.0.1:9000 RUSTEDPUNK_DB=/tmp/rp-test.sqlite cargo run -p rusted-punk-server
```

### Configuration

Environment variables only (empty counts as unset):

| Variable | Default | Meaning |
|---|---|---|
| `RUSTEDPUNK_BIND` | `127.0.0.1:8047` | Address and port, must be `ip:port` on loopback |
| `RUSTEDPUNK_DB` | `$XDG_DATA_HOME/rustedpunk/rustedpunk.sqlite`, else `~/.local/share/rustedpunk/rustedpunk.sqlite` | SQLite file; missing directories are created |

The database defaults to a path **outside the repository** because it holds
GM secrets.

### Commands

| Command | What it does |
|---|---|
| `rusted-punk-server` | Start the server in local mode |
| `rusted-punk-server news import FILE [--replace]`, `news places`, `news place ...`, `news connect ...`, `news disconnect ...`, `news train ...`, `news travellers`, `news stop ...`, `news events`, `news event ...` | News tracker, see [news](news.md) |
| `rusted-punk-server encounters seed [FILE]`, `encounters tables`, `encounters show ...`, `encounters roll ...`, `encounters entry ...` | Random encounters, see [encounters](encounters.md) |
| `rusted-punk-server loot seed [FILE]`, `loot categories`, `loot show ...`, `loot places`, `loot roll ...`, `loot item ...` | Loot, see [loot](loot.md) |
| `rusted-punk-server import FILE` | Read a character TOML (as written by `chargen --save` or `Character::save_to_file`) and add it as a `gm_only` NSC to the first campaign `gm` runs |

## Public API

### Routes

| JSON (`api.rs`) | HTML (`web.rs`, askama templates in `server/templates/`) |
|---|---|
| `GET /api/campaigns` → `[{id, name, role}]` | `GET /` → campaign list, or a redirect to the only campaign |
| `GET /api/campaigns/{c}/objects[?kind=character\|nsc]` → `[{id, kind, name}]` | `GET /campaigns/{c}` → characters and NSCs |
| `GET /api/campaigns/{c}/objects/{id}` → the view | `GET /campaigns/{c}/objects/{id}` → the view as a page |

The news tracker's routes (`/api/campaigns/{c}/news/...`,
`/campaigns/{c}/news/...`, GM only) are listed in [news](news.md), the
random encounters' (`/api/campaigns/{c}/encounters/...`,
`/campaigns/{c}/encounters/...`, GM only) in [encounters](encounters.md), the
loot's (`/api/campaigns/{c}/loot/...`, `/campaigns/{c}/loot/...`, GM only) in
[loot](loot.md).

`GET /health` → `{"status":"ok","schema_version":N}`, 503 if the database is
unreachable. JSON errors are `{"error": "not found"}` etc. with the matching
status; a 400 carries the reason (`{"error": "text is empty"}`).

### Modules

| Module | What it holds |
|---|---|
| `config` | `Config::from_env` / `from_lookup` (tests never touch the process environment), loopback check (`ConfigError::NotLoopback`) |
| `db` | `open` (pragmas, migrations), `MIGRATIONS` |
| `model` | Typed ids (`UserId`, `CampaignId`, `ObjectId`), `Role`, `Visibility`, `ObjectKind { Character, Nsc }`, `FactPath`, `User`, `Campaign`, `Membership`, `Object`, `NewObject` |
| `repo` | Storage functions on a `&Connection`, error `RepoError { Sqlite, Json, NotFound }` |
| `access` | `Actor`, `Action`, `Resource`, the one `authorize(actor, action, resource)` |
| `view` | `view(actor, object) -> Option<ObjectView>`, `visible()` |
| `service` | The one layer both front doors call |
| `api`, `web` | The two front doors (`web/loot.rs` holds the loot pages) |
| `local` | Local mode: `local_gm`, `import_nsc` |
| `app` | `AppState`, `router`, `serve` (graceful shutdown) |
| `news` | The news tracker (#35), see [news](news.md) |
| `encounters` | Random encounters (#37), see [encounters](encounters.md) |
| `loot` | Loot (#38), see [loot](loot.md) |

`main.rs` only wires these together.

### Repository (`repo`)

Plain functions: `create_user`, `get_user`, `find_user_by_name`,
`create_campaign`, `get_campaign`, `campaigns_of_user`, `set_membership` (add
or change role), `remove_membership`, `role_in_campaign`,
`members_of_campaign`, `create_object`, `get_object`, `list_objects` (by
campaign, optional kind), `update_object` (owner, visibility, name, data, GM
notes, hidden facts), `delete_object`. `NewObject::from_character` and
`Object::character` / `set_character` convert between an engine `Character`
and an object. The repository checks **no permissions** and returns objects
with their secrets; `access` and `view` decide what leaves the server.

### Service (`service`)

`my_campaigns(user)`, `actor(user, campaign)` (non-members get `NotFound`),
`campaign(actor)`, `list_objects(actor, kind)` (`ObjectSummary { id, kind,
name }` of what the actor may see, name from the view) and
`get_object(actor, id)` (the `ObjectView`). Errors: `NotFound` (missing,
hidden, other campaign, not a member: all the same), `Forbidden`,
`BadRequest(reason)`, `Internal`.
The front doors never touch `repo` for objects, so whatever the view leaves
out cannot reach them.

## Rules encoded

### Roles and permissions

`Membership(user, campaign, role)` with role `Gm | Player`, per campaign. An
`Actor` is a user acting in one campaign with their role there (`Actor::load`
reads the membership). `authorize` is pure (no database), so the whole rule
set is one test table (`object_rules_table` in `access.rs`). Anything in
another campaign, and any action on the wrong kind of resource, is denied.

| Object action | GM | Owner (player) | Other player |
|---|---|---|---|
| `ViewOutside` (name + appearance) | yes | unless `gm_only` | only `group` |
| `ViewSheet` (without secrets) | yes | unless `gm_only` | no |
| `ViewSecrets` (GM notes, hidden facts) | yes | no | no |
| `Edit` (data) | yes | unless `gm_only` | no |
| `ManageSecrets` (notes, hidden facts, visibility, owner) | yes | no | no |
| `Delete` | yes | no | no |

On a campaign: `ListObjects` for every member (each object is still filtered),
`CreateObject`, `ManageMembers` and `PrepareSession` (session prep such as the
news tracker, random encounters and loot) for the GM only.

### Hidden information leaves no trace

`view` returns the most an actor may see, or `None`. Shapes (serialized
untagged, so a player's JSON carries no hint that a fuller view exists):

- `GmView`: everything.
- `SheetView`: id, campaign, kind, owner, visibility, name, data without
  hidden facts. No GM notes, no hidden-fact list, no timestamps (`updated_at`
  moves when the GM edits a secret).
- `OutsideView`: id, kind, name, appearance (from `/appearance` in the
  projected data, so hiding it as a fact works).

Hidden facts are removed without a trace: members are left out, array
elements are left out and the rest close up, paths that point nowhere change
nothing. A sheet with secrets serializes byte for byte like one that never
had them. If `/name` is hidden, the view's name is empty, so the `name`
column cannot give it away. Denied objects answer `404` exactly like an id
that never existed, in both front doors.

### Local mode

On start the server finds or creates the user `gm` and, if `gm` runs no
campaign yet, a campaign `Desaster` with `gm` as GM. Every request acts as
`gm`, but still turns that user into an `Actor` per campaign and passes
`authorize()`. Because everyone is GM, the server refuses to bind anything
but a loopback address (`127.0.0.0/8`, `::1`).

## Design notes

- One **service layer**, two front doors: HTML for people, JSON for agents
  (MCP possible later). Both call the same functions, so a permission rule
  cannot hold in one and not in the other; `server/tests/front_doors.rs`
  checks both as GM, owner, other player and non-member.
- URLs carry the campaign; the actor is loaded per request from (user,
  campaign). With the login (#48) only the source of the user changes.
- `AppState` holds the connection and the acting user;
  `AppState::acting_as(user)` gives the same database as another user (stands
  in for the login in tests).
- HTML pages are rendered on the server (askama, compiled into the binary,
  escapes all values). htmx 2.0.4 comes from unpkg with a `<script>` tag;
  only `hx-boost` is used, pages work the same without it. Nothing is
  vendored, there is no JS build chain.
- The object page is rendered from the view alone: the data is flattened
  into a table (one row per value, nested values indented). In the GM view
  rows under a hidden fact path are tinted and GM notes, owner, visibility
  and the hidden paths are shown in a box.
- Object ids are random UUIDs (sequential ids would let a player count
  GM-only objects from the gaps); users and campaigns keep integer ids.
- One SQLite connection behind a `std::sync::Mutex`, shared by all requests:
  queries are short and there are a handful of users.
- No logging crate yet; the server prints its address on start and a line on
  stop.

## Persistence

SQLite via `rusqlite` (feature `bundled`: compiled in, no system library
needed). One file; backup = copy it (while the server is stopped, or together
with its `-wal` file). Connections run with `foreign_keys = ON`, 5 s busy
timeout, files with `journal_mode = WAL`.

Migrations are plain SQL files in `server/migrations/`, embedded with
`include_str!` and listed in `db::MIGRATIONS`. A migration's version is its
position in that list; the database stores the version it reached in
`PRAGMA user_version`. The number in a migration's name is its version (a
test checks this), so it is the same on every branch. Each migration runs in
its own transaction. A database
from a newer server is refused. **Only ever append migrations; never edit one
that has reached `main`.**

| Table | Holds |
|---|---|
| `server_meta` | key/value (`created_at`) |
| `users` | `id`, unique non-empty `name` |
| `campaigns` | `id`, `name` |
| `memberships` | `(user_id, campaign_id)` → `role` `gm` / `player` |
| `objects` | everything a campaign holds, see below |
| `news_*` | the news tracker (migrations `0003_news`, `0004_news_stop_ids`, `0005_news_link_distance`, `0006_news_newsworthiness`), see [news](news.md) |
| `encounter_*` | random encounter tables (migration `0007_encounters`), see [encounters](encounters.md) |
| `loot_*` | loot categories, items and place types (migration `0008_loot`), see [loot](loot.md) |

An object has: `id` (UUID), `campaign_id`, `kind` (`character` = player
character, `nsc`; both store a serialized engine `Character`), `owner_id`,
`visibility` (`gm_only` / `owner_and_gm` / `group`), `name` (so lists need not
parse every object), `data` (the engine object as JSON text), `gm_notes` and
`hidden_facts` (a JSON array of JSON Pointers into `data`, RFC 6901, e.g.
`/inventory/items/0/data/reliability`; the empty pointer is refused, hide a
whole object with `gm_only`). Enums are stored as their snake_case serde
names, so database and JSON agree; the schema refuses unknown roles and
visibilities and invalid JSON. `kind` has no `CHECK` constraint, so a new kind
needs no migration; an unknown value read back is an error, not a panic.

The owner must be a member of the object's campaign (composite foreign key
onto `memberships`); a membership cannot be removed while the user still owns
objects there, and deleting a user who still owns objects fails.

## Tests

`cargo test -p rusted-punk-server`: unit tests per module (config, migrations,
repository, the full permission table, projection, service, local mode, row
flattening), `server/tests/health.rs` (starts the app on a real socket) and
`server/tests/front_doors.rs` (both doors as every kind of actor; GM notes,
hidden facts and hidden objects never reach players) and
`server/tests/news.rs` (the news tracker through both doors) and
`server/tests/encounters.rs` (random encounters through both doors) and
`server/tests/loot.rs` (loot through both doors).

## Known gaps

- No login: local mode only, loopback only (#48). No config file yet; one
  comes with the login, which needs SMTP credentials.
- Objects cannot be edited: no forms for them. They come in via `import`,
  the repository, or as the GM-only NSC an encounter roll keeps. The news
  tracker, random encounters and loot have the first writes (events, places,
  connections, travellers; tables and entries; categories, items and place
  types); their HTML forms check
  `Origin` against `Host` so other sites cannot post to the local server.
- When a player's edit is written back, the hidden facts they never saw must
  be kept (merge, not replace). Whoever adds writes must handle this.
- Hidden facts that point into arrays use indices (`/inventory/items/3/...`);
  removing or reordering entries shifts them. The code that edits object data
  must keep the paths in step (or switch to stable ids such as item UUIDs).
- Removing a hidden fact leaves the data without that key, so a hidden
  required field (e.g. a weapon's reliability) cannot be read back into an
  engine type from a sheet view. Views are JSON; render from that.
- The object page is a generic table of the JSON data, not a character sheet
  layout; that comes with the character UI (#34). Owners show as user ids.
- Players cannot create objects yet (`CreateObject` is GM only); revisit with
  the character UI (#34).
- No functions to delete users or campaigns yet; nobody needs them. Campaign
  deletion would not cascade to objects.
- The htmx `<script>` tag has no `integrity` hash (computing one would mean
  downloading the file); add it when pinning htmx for real.
- One connection behind a mutex; switch to a pool if it ever shows up as a
  bottleneck.
- UI text is English.
