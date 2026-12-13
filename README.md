# rustedPunk
A cyberpunk 2020 RPG project in rust

# Scope
This is a software for the tabletop role playing game Cyberpunk 2020.
It incorporates the home rules of our gaming table, so if you plan to play vanilla you will need to make adaptations.

The project is a Cargo workspace:

- `rusted-punk` (repo root): the rules engine, a pure library, plus a small demo binary.
- `rusted-punk-server` (`server/`): a web server for running a campaign (characters, NSCs, GM secrets), built on the engine.

# Getting started
Requires a Rust toolchain (cargo).

```bash
cargo test --workspace                     # run all tests
cargo run -- chargen --desaster Rex Nomad 27   # roll a random NSC
```

## Web server (local mode)
```bash
cargo run -p rusted-punk-server            # then open http://127.0.0.1:8047/
```

The server runs in local mode: it only listens on 127.0.0.1 and everyone using it acts as the GM (there is no login yet).
On the first start it creates its SQLite database at `~/.local/share/rustedpunk/rustedpunk.sqlite` (outside the repository, because it holds GM secrets), a user `gm` and a campaign `Desaster`.
Stop it with Ctrl-C; back it up by copying the database file while the server is stopped.

To have something to look at, roll an NSC and import it:

```bash
cargo run -- chargen --desaster --save /tmp/rex.toml Rex Nomad 27
cargo run -p rusted-punk-server -- import /tmp/rex.toml
```

The same data is available as JSON under `/api/` (e.g. `curl http://127.0.0.1:8047/api/campaigns`).
`RUSTEDPUNK_BIND` and `RUSTEDPUNK_DB` change port and database path; details in [docs/manifests/server.md](docs/manifests/server.md).

The GM's news tracker (which place knows which news when) is filled from the news spreadsheet, then linked from the campaign page:

```bash
cargo run -p rusted-punk-server -- news import /path/to/events.gnumeric
```

Places and the connections between them (news delay, km, travel days) can be added and changed on the place pages or with `news place add|edit|delete` and `news connect`; news only pass between connected places.
Travellers (trains, expeditions, …) carry news; enter where each one will be when on its page in the news tracker or with `news stop add TRAVELLER PLACE ARRIVE [DEPART]`.
Each event has a newsworthiness (default 5): one less per connection or traveller leg, and at 0 the news stop; set it on the place page or with `news event edit EVENT --worth N`.
Details, trains and the JSON API for agents: [docs/manifests/news.md](docs/manifests/news.md).

Random encounters (also linked from the campaign page) start from the starter tables in `data/encounters.toml`; after loading they are edited in the browser:

```bash
cargo run -p rusted-punk-server -- encounters seed
cargo run -p rusted-punk-server -- encounters roll "Road by day" --nsc --place PLACE
```

A roll can also generate an NSC (kept GM-only in the campaign) and list what people at a place know. Details and the JSON API: [docs/manifests/encounters.md](docs/manifests/encounters.md).

Loot (also linked from the campaign page) starts from the starter list in `data/loot.toml`: the old weighted item list in categories, and place types (library, park, workshop, …) that weight the categories. After loading, everything is edited in the browser:

```bash
cargo run -p rusted-punk-server -- loot seed
cargo run -p rusted-punk-server -- loot roll Library -n 5
```

Details and the JSON API: [docs/manifests/loot.md](docs/manifests/loot.md).

# Documentation
Component manifests: [docs/manifests/](docs/manifests/README.md)
