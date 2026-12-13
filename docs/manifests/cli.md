# cli

**Code:** `src/main.rs` (binary), `src/lib.rs` (library), `server/` · **Packages:** `rusted-punk`, `rusted-punk-server` · **Depends on:** everything.

## Purpose

The project is a Cargo **workspace**:

- `rusted-punk` (repo root, edition 2018): the rules engine as a **library**, plus
  a small demo **binary**.
- `rusted-punk-server` (`server/`, edition 2021): the web app, milestone M7
  (EPIC #33, #47). It depends on the engine, never the other way round. Its
  own manifest is [server](server.md).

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
cargo run -p rusted-punk-server       # then open http://127.0.0.1:8047/
```

Local mode, configuration, routes and the data model: see [server](server.md).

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
