# cli

**Code:** `src/main.rs` (binary), `src/lib.rs` (library) · **Package:** `rusted-punk` · **Depends on:** everything.

## Purpose

The project is a Rust **library** (the rules engine) plus a small **binary**. There
is no server and no UI yet; the web app is milestone M7, see [roadmap](roadmap.md).

`lib.rs` contains only `mod` declarations and `pub use` re-exports. Add a new
public type there or consumers cannot reach it.

## Build, test, run

Requires a Rust toolchain (edition 2018, tested with cargo 1.91).

```bash
cargo build
cargo test          # 109 tests, no network needed
cargo fmt --check
cargo clippy        # one known warning: too_many_arguments on Armor::new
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

`uuid`, `serde`, `serde_with`, `toml`, `rand`; dev: `tempfile`. `Cargo.lock` is
git-ignored although this crate has a binary; commit it if reproducible builds matter.

## Known gaps

- Argument parsing is positional and hand-rolled; no `--help`.
- No command loads or saves a character. Persistence is serde only.
- The demo functions are not tests; they print and assert nothing.
