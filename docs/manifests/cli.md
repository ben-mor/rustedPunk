# cli

**Code:** `src/main.rs` (binary), `src/lib.rs` (library), `server/` · **Packages:** `rusted-punk`, `rusted-punk-server` · **Depends on:** everything.

## Purpose

The project is a Cargo **workspace**:

- `rusted-punk` (repo root, edition 2018): the rules engine as a **library**, plus
  a small demo **binary**.
- `rusted-punk-server` (`server/`, edition 2021): the web app, milestone M7
  (EPIC #33, #47). So far: axum + tokio, config from environment variables,
  SQLite with embedded migrations and a `/health` route (#47 S2), data model
  and repository (#47 S3), permissions and player views (#47 S4), service
  layer with a JSON API and HTML pages, local mode (#47 S5). It depends on
  the engine, never the other way round. Its own manifest follows in #47 S6; until then the server
  is described here.

`lib.rs` contains only `mod` declarations and `pub use` re-exports. Add a new
public type there or consumers cannot reach it.

## Build, test, run

Requires a Rust toolchain (edition 2018, tested with cargo 1.91).

```bash
cargo build --workspace
cargo test --workspace          # 206 tests, no network needed
cargo fmt --all --check
cargo clippy --all-targets --workspace
```

### Demo

```bash
cargo run
```

Runs hard-coded scenarios: armor getting hit, a character with inventory taking a
shot, a skill print, a skill list, and three skill checks against Easy/Normal/Hard.
Output is random for the shot and the checks. Good for a smoke test, nothing more.

### Random NSC

```bash
cargo run -- chargen [--classic|--desaster] [--save FILE] [name] [role] [age]
```

Defaults: classic variant, name `NSC`, role `Ganger`, age 22. Prints the character
(attributes only) and the lifepath, one line per rolled table entry.
`--save FILE` also writes the character as TOML (`Character::save_to_file`),
e.g. to import it into the server.

```bash
cargo run -- chargen --desaster Rex Nomad 27
cargo run -- chargen --desaster --save /tmp/rex.toml Rex Nomad 27
```

### Web server

```bash
cargo run -p rusted-punk-server                       # then open http://127.0.0.1:8047/
curl http://127.0.0.1:8047/health                     # {"status":"ok","schema_version":2}
cargo run -p rusted-punk-server -- import /tmp/rex.toml   # add a character as GM-only NSC
```

Stops cleanly on Ctrl-C.

**Local mode** (the only mode until the login, #48): on start the server finds
or creates the user `gm` and, if `gm` runs no campaign yet, a campaign
`Desaster` with `gm` as GM. Every request acts as `gm`, but still turns that
user into an `Actor` per campaign and passes `authorize()`. Because everyone
is GM, the server refuses to bind anything but a loopback address
(`127.0.0.0/8`, `::1`). `import FILE` reads a character TOML (as written by
`chargen --save` or `Character::save_to_file`) and adds it as a `gm_only` NSC
to the first campaign `gm` runs; it works while the server is running. Configuration via environment variables (empty counts
as unset):

| Variable | Default | Meaning |
|---|---|---|
| `RUSTEDPUNK_BIND` | `127.0.0.1:8047` | Address and port, must be `ip:port` on loopback |
| `RUSTEDPUNK_DB` | `$XDG_DATA_HOME/rustedpunk/rustedpunk.sqlite`, else `~/.local/share/rustedpunk/rustedpunk.sqlite` | SQLite file; missing directories are created |

The database defaults to a path **outside the repository** because it will hold
GM secrets. Backup = copy the file (while the server is stopped, or together
with its `-wal` file).

Code: `server/src/config.rs` (config), `server/src/db.rs` (open, migrations),
`server/src/app.rs` (router, `serve`), `server/src/model.rs` (data model),
`server/src/repo.rs` (storage functions), `server/src/main.rs` (wiring),
`server/tests/health.rs` (starts the app on a real socket).

Migrations are plain SQL files in `server/migrations/`, embedded with
`include_str!` and listed in `db::MIGRATIONS`. A migration's version is its
position in that list; the database stores the version it reached in
`PRAGMA user_version`. Each migration runs in its own transaction. A database
from a newer server (higher version than known) is refused. Only ever append
migrations; never edit one that has reached `main`. Connections run with
`foreign_keys = ON`, files with `journal_mode = WAL`.

#### Data model (#47 S3)

| Table | Holds |
|---|---|
| `users` | `id`, unique non-empty `name` |
| `campaigns` | `id`, `name` |
| `memberships` | `(user_id, campaign_id)` → `role` `gm` / `player`; the role is per campaign |
| `objects` | everything a campaign holds, see below |

An object (`model::Object`) has: a random UUID `id` (sequential ids would
reveal how many hidden objects exist), `campaign_id`, `kind` (`character` =
player character, `nsc`; both store a serialized engine `Character`),
`owner_id`, `visibility` (`gm_only` / `owner_and_gm` / `group`), `name`,
`data` (the engine object as JSON), `gm_notes` and `hidden_facts` (a set of
JSON Pointers into `data`, RFC 6901, e.g. `/inventory/items/0/data/reliability`;
the empty pointer is refused, hide a whole object with `gm_only`). Enums are
stored as their snake_case serde names, so database and JSON agree; the
schema refuses unknown roles and visibilities and invalid JSON.

The owner must be a member of the object's campaign (composite foreign key
onto `memberships`); a membership cannot be removed while the user still owns
objects there, and deleting a user who still owns objects fails.

`repo` offers plain functions on a `&Connection`: `create_user`, `get_user`,
`find_user_by_name`, `create_campaign`, `get_campaign`, `campaigns_of_user`,
`set_membership` (add or change role), `remove_membership`,
`role_in_campaign`, `members_of_campaign`, `create_object`, `get_object`,
`list_objects` (by campaign, optional kind), `update_object` (owner,
visibility, name, data, GM notes, hidden facts), `delete_object`.
`NewObject::from_character` and `Object::character` / `set_character` convert
between an engine `Character` and an object. The repository checks **no
permissions** and returns objects with their secrets; `access` and `view`
below decide what leaves the server.

#### Permissions and views (#47 S4)

`access::authorize(actor, action, resource)` is the one permission check. It
is pure (no database), so the whole rule set is one test table. An `Actor` is
a user acting in one campaign with their role there (`Actor::load` reads the
membership; non-members get none). Resources are a campaign or an object
(described by campaign, owner and visibility). Anything in another campaign,
and any action on the wrong kind of resource, is denied.

| Object action | GM | Owner (player) | Other player |
|---|---|---|---|
| `ViewOutside` (name + appearance) | yes | unless `gm_only` | only `group` |
| `ViewSheet` (without secrets) | yes | unless `gm_only` | no |
| `ViewSecrets` (GM notes, hidden facts) | yes | no | no |
| `Edit` (data) | yes | unless `gm_only` | no |
| `ManageSecrets` (notes, hidden facts, visibility, owner) | yes | no | no |
| `Delete` | yes | no | no |

On a campaign: `ListObjects` for every member (each object is still filtered),
`CreateObject` and `ManageMembers` for the GM only.

`view::view(actor, object)` is how an object leaves the server: it returns the
most the actor may see, or `None`. Shapes (serialized untagged):
`GmView` (everything), `SheetView` (id, campaign, kind, owner, visibility,
name, data without hidden facts; no GM notes, no hidden-fact list, no
timestamps) and `OutsideView` (id, kind, name, appearance). Hidden facts are
removed **without a trace**: members are left out, array elements are left out
and the rest close up, paths that point nowhere change nothing. A sheet with
secrets serializes byte for byte like one that never had them (tested with a
hidden advantage, a hidden weapon fact and GM notes). If `/name` is hidden the
view's name is empty, so the `name` column cannot give it away; the appearance
comes from `/appearance` in the projected data. `view::visible` filters a list.

#### Front doors (#47 S5)

`service` is the one layer both front doors call: `my_campaigns(user)`,
`actor(user, campaign)` (non-members get `NotFound`), `campaign(actor)`,
`list_objects(actor, kind)` (`ObjectSummary { id, kind, name }` of what the
actor may see, name from the view) and `get_object(actor, id)` (the
`ObjectView`). Errors: `NotFound` (missing, hidden, other campaign, not a
member: all the same), `Forbidden`, `Internal`. The front doors never touch
`repo` for objects, so whatever the view leaves out cannot reach them.

| JSON (`api.rs`) | HTML (`web.rs`, askama templates in `server/templates/`) |
|---|---|
| `GET /api/campaigns` → `[{id, name, role}]` | `GET /` → campaign list, or a redirect to the only campaign |
| `GET /api/campaigns/{c}/objects[?kind=character\|nsc]` → `[{id, kind, name}]` | `GET /campaigns/{c}` → characters and NSCs |
| `GET /api/campaigns/{c}/objects/{id}` → the view | `GET /campaigns/{c}/objects/{id}` → the view as a page |

JSON errors are `{"error": "not found"}` etc. with the matching status; a
hidden object answers exactly like an id that never existed (tested through
both doors). The object page is rendered from the view alone: the data is
flattened into a table (one row per value, nested values indented); in the GM
view rows under a hidden fact path are tinted and GM notes, owner, visibility
and the hidden paths are shown in a box. Other players get name and
appearance. Pages load htmx 2.0.4 from unpkg with a `<script>` tag and use
`hx-boost`; they work the same without it. askama escapes all values.

`AppState` holds the connection and the acting user; `AppState::acting_as`
gives the same database as another user (stands in for the login in tests).
`server/tests/front_doors.rs` runs both doors as GM, owner, other player and
non-member and checks that GM notes, hidden facts and hidden objects never
show up for players.

## Dependencies

Engine: `uuid`, `serde`, `serde_with`, `toml`, `rand`; dev: `tempfile`.
Server: `axum`, `tokio`, `rusqlite` (feature `bundled`: SQLite is compiled in,
no system library needed), `askama` (templates, compiled into the binary),
`serde`, `serde_json`, `uuid`; dev: `tempfile`, `tower` (to call the router
in tests). htmx comes from a CDN, nothing is vendored.
`Cargo.lock` is committed (the workspace builds binaries, so builds should be
reproducible).

## Known gaps

- Argument parsing is positional and hand-rolled; no `--help`.
- The demo binary only saves characters (`chargen --save`); loading is in the
  library (`Character::load_from_file`) and in `rusted-punk-server import`.
- The demo functions are not tests; they print and assert nothing.
- Server: one SQLite connection behind a mutex, shared by all requests. Enough
  for a table of players; switch to a pool if it ever shows up as a bottleneck.
- Server: no config file yet; one comes with the login (#48), which needs SMTP
  credentials.
- Server: hidden facts that point into arrays use indices
  (`/inventory/items/3/...`); removing or reordering entries shifts them. The
  code that edits object data must keep the paths in step (or a later step
  switches to stable ids such as item UUIDs).
- Server: no functions to delete users or campaigns yet; nobody needs them.
- Server: when a player's edit is written back, the hidden facts they never
  saw must be kept (merge, not replace). Nothing writes player edits yet (the
  front doors are read-only); whoever adds it must handle this.
- Server: removing a hidden fact leaves the data without that key, so a
  hidden required field (e.g. a weapon's reliability) cannot be read back
  into an engine type from a sheet view. Views are JSON; render from that.
- Server: the object page is a generic table of the JSON data, not a
  character sheet layout; that comes with the character UI (#34). Owners show
  as user ids.
- Server: the htmx `<script>` tag has no `integrity` hash (computing one would
  mean downloading the file); add it when pinning htmx for real.
- Server: no forms yet; objects come in via `import` or the repository.
- Server: players cannot create objects yet (`CreateObject` is GM only);
  revisit with the character UI (#34).
