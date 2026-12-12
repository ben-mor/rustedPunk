# cli

**Code:** `src/main.rs` (binary), `src/lib.rs` (library), `server/` · **Packages:** `rusted-punk`, `rusted-punk-server` · **Depends on:** everything.

## Purpose

The project is a Cargo **workspace**:

- `rusted-punk` (repo root, edition 2018): the rules engine as a **library**, plus
  a small demo **binary**.
- `rusted-punk-server` (`server/`, edition 2021): the web app, milestone M7
  (EPIC #33, #47). So far: axum + tokio, config from environment variables,
  SQLite with embedded migrations and a `/health` route (#47 S2); data model,
  permissions and pages follow in S3-S5. It depends on the engine, never the
  other way round. Its own manifest follows in #47 S6; until then the server
  is described here.

`lib.rs` contains only `mod` declarations and `pub use` re-exports. Add a new
public type there or consumers cannot reach it.

## Build, test, run

Requires a Rust toolchain (edition 2018, tested with cargo 1.91).

```bash
cargo build --workspace
cargo test --workspace          # 151 tests, no network needed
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
cargo run -- chargen [--classic|--desaster] [name] [role] [age]
```

Defaults: classic variant, name `NSC`, role `Ganger`, age 22. Prints the character
(attributes only) and the lifepath, one line per rolled table entry.

```bash
cargo run -- chargen --desaster Rex Nomad 27
```

### Web server

```bash
cargo run -p rusted-punk-server
curl http://127.0.0.1:8047/health   # {"status":"ok","schema_version":1}
```

Stops cleanly on Ctrl-C. Configuration via environment variables (empty counts
as unset):

| Variable | Default | Meaning |
|---|---|---|
| `RUSTEDPUNK_BIND` | `127.0.0.1:8047` | Address and port, must be `ip:port` |
| `RUSTEDPUNK_DB` | `$XDG_DATA_HOME/rustedpunk/rustedpunk.sqlite`, else `~/.local/share/rustedpunk/rustedpunk.sqlite` | SQLite file; missing directories are created |

The database defaults to a path **outside the repository** because it will hold
GM secrets. Backup = copy the file (while the server is stopped, or together
with its `-wal` file).

Code: `server/src/config.rs` (config), `server/src/db.rs` (open, migrations),
`server/src/app.rs` (router, `serve`), `server/src/main.rs` (wiring),
`server/tests/health.rs` (starts the app on a real socket).

Migrations are plain SQL files in `server/migrations/`, embedded with
`include_str!` and listed in `db::MIGRATIONS`. A migration's version is its
position in that list; the database stores the version it reached in
`PRAGMA user_version`. Each migration runs in its own transaction. A database
from a newer server (higher version than known) is refused. Only ever append
migrations; never edit one that has reached `main`. Connections run with
`foreign_keys = ON`, files with `journal_mode = WAL`.

## Dependencies

Engine: `uuid`, `serde`, `serde_with`, `toml`, `rand`; dev: `tempfile`.
Server: `axum`, `tokio`, `rusqlite` (feature `bundled`: SQLite is compiled in,
no system library needed), `serde`, `serde_json`; dev: `tempfile`.
`Cargo.lock` is committed (the workspace builds binaries, so builds should be
reproducible).

## Known gaps

- Argument parsing is positional and hand-rolled; no `--help`.
- No command loads or saves a character; the library can (`Character::load_from_file`,
  `save_to_file`, see [character](character.md)).
- The demo functions are not tests; they print and assert nothing.
- Server: one SQLite connection behind a mutex, shared by all requests. Enough
  for a table of players; switch to a pool if it ever shows up as a bottleneck.
- Server: no config file yet; one comes with the login (#48), which needs SMTP
  credentials.
