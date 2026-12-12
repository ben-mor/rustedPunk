# cli

**Code:** `src/main.rs` (binary), `src/lib.rs` (library), `server/` · **Packages:** `rusted-punk`, `rusted-punk-server` · **Depends on:** everything.

## Purpose

The project is a Cargo **workspace**:

- `rusted-punk` (repo root, edition 2018): the rules engine as a **library**, plus
  a small demo **binary**.
- `rusted-punk-server` (`server/`, edition 2021): the web app, milestone M7
  (EPIC #33, #47). For now only a placeholder `main`; axum, config and SQLite
  follow in #47 S2. It depends on the engine, never the other way round.

`lib.rs` contains only `mod` declarations and `pub use` re-exports. Add a new
public type there or consumers cannot reach it.

## Build, test, run

Requires a Rust toolchain (edition 2018, tested with cargo 1.91).

```bash
cargo build --workspace
cargo test --workspace          # 138 tests, no network needed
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

## Dependencies

Engine: `uuid`, `serde`, `serde_with`, `toml`, `rand`; dev: `tempfile`.
`Cargo.lock` is committed (the workspace builds binaries, so builds should be
reproducible).

## Known gaps

- Argument parsing is positional and hand-rolled; no `--help`.
- No command loads or saves a character; the library can (`Character::load_from_file`,
  `save_to_file`, see [character](character.md)).
- The demo functions are not tests; they print and assert nothing.
