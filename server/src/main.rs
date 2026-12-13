use rusted_punk::Character;
use rusted_punk_server::{db, local, news, serve, service, AppState, Config};
use std::collections::HashMap;
use std::process::ExitCode;
use tokio::net::TcpListener;

const USAGE: &str = "usage: rusted-punk-server            start the server (local mode)
       rusted-punk-server import FILE  add a character TOML as a GM-only NSC
       rusted-punk-server news import FILE.gnumeric [--replace]
                                       read the GM's news spreadsheet
       rusted-punk-server news train CARRIER LINE FROM TO YYYY-MM-DD
                                       add a train run (FROM and TO are stations)
       rusted-punk-server news travellers
                                       list the travellers with their stops
       rusted-punk-server news stop add TRAVELLER PLACE ARRIVE [DEPART]
                                       the traveller is at PLACE from ARRIVE to
                                       DEPART (YYYY-MM-DD; new travellers are created)
       rusted-punk-server news stop edit STOP PLACE ARRIVE [DEPART]
       rusted-punk-server news stop delete STOP
                                       change or remove a stop (STOP: its number
                                       from `news travellers`)
       rusted-punk-server news places  list the places with their numbers and
                                       connections
       rusted-punk-server news place add NAME [--in PLACE] [--attributes TEXT]
       rusted-punk-server news place edit PLACE [--name NAME] [--in PLACE | --top]
                                       [--attributes TEXT]
       rusted-punk-server news place delete PLACE
                                       add, change or remove a place (PLACE: its
                                       name or number; --in makes a sub-area)
       rusted-punk-server news connect PLACE PLACE [--delay MONTHS] [--km KM]
                                       [--days DAYS]
                                       connect two places or change the connection
                                       (what is not given stays as it was)
       rusted-punk-server news disconnect PLACE PLACE
       rusted-punk-server news events [PLACE]
                                       list the events (of PLACE) with their
                                       numbers and newsworthiness
       rusted-punk-server news event add PLACE YYYY-MM TEXT [--worth N]
       rusted-punk-server news event edit EVENT --worth N
                                       add an event, or change how many hops its
                                       news travel (newsworthiness, default 5)
       rusted-punk-server encounters seed [FILE.toml]
                                       load the starter encounter tables (or
                                       those of FILE) the campaign does not have yet
       rusted-punk-server encounters tables
                                       list the encounter tables with their numbers
       rusted-punk-server encounters show TABLE
                                       a table's entries with numbers, weights, rolls
       rusted-punk-server encounters roll TABLE [--nsc] [--name NAME] [--role ROLE]
                                       [--place PLACE] [--month YYYY-MM]
                                       roll an encounter, optionally with a kept
                                       GM-only NSC and the news at PLACE
       rusted-punk-server encounters entry add TABLE TEXT [--weight N]
       rusted-punk-server encounters entry delete ENTRY
                                       add or remove an entry (TABLE: name or number)
       rusted-punk-server loot seed [FILE.toml]
                                       load the starter loot list (or that of FILE):
                                       categories and place types the campaign
                                       does not have yet
       rusted-punk-server loot categories
                                       list the loot categories with their numbers
       rusted-punk-server loot show CATEGORY
                                       a category's items with numbers and weights
       rusted-punk-server loot places  list the place types with their category weights
       rusted-punk-server loot roll [PLACE_TYPE] [-n N]
                                       roll N items (default 5), at a place type or
                                       anywhere
       rusted-punk-server loot item add CATEGORY TEXT [--weight N]
       rusted-punk-server loot item delete ITEM
                                       add or remove an item (CATEGORY: name or number)";

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.as_slice() {
        [] => run().await,
        [command, file] if command == "import" => import(file),
        [news, command, file] if news == "news" && command == "import" => news_import(file, false),
        [news, command, file, flag]
            if news == "news" && command == "import" && flag == "--replace" =>
        {
            news_import(file, true)
        }
        [news, command, carrier, line, from, to, arrive]
            if news == "news" && command == "train" =>
        {
            news_train(carrier, line, from, to, arrive)
        }
        [news, command] if news == "news" && command == "travellers" => news_travellers(),
        [news, stop, verb, rest @ ..] if news == "news" && stop == "stop" => {
            match (verb.as_str(), rest) {
                ("add", [traveller, place, arrive]) => {
                    news_stop_add(traveller, place, arrive, None)
                }
                ("add", [traveller, place, arrive, depart]) => {
                    news_stop_add(traveller, place, arrive, Some(depart))
                }
                ("edit", [stop, place, arrive]) => news_stop_edit(stop, place, arrive, None),
                ("edit", [stop, place, arrive, depart]) => {
                    news_stop_edit(stop, place, arrive, Some(depart))
                }
                ("delete", [stop]) => news_stop_delete(stop),
                _ => {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                }
            }
        }
        [news, command] if news == "news" && command == "places" => news_places(),
        [news, place, verb, rest @ ..] if news == "news" && place == "place" => {
            news_place(verb, rest)
        }
        [news, command, a, b, rest @ ..] if news == "news" && command == "connect" => {
            news_connect(a, b, rest)
        }
        [news, command, a, b] if news == "news" && command == "disconnect" => news_disconnect(a, b),
        [news, command, rest @ ..] if news == "news" && command == "events" && rest.len() <= 1 => {
            news_events(rest.first())
        }
        [news, event, verb, rest @ ..] if news == "news" && event == "event" => {
            news_event(verb, rest)
        }
        [enc, rest @ ..] if enc == "encounters" => encounters(rest),
        [cmd, rest @ ..] if cmd == "loot" => loot(rest),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("rusted-punk-server: {e}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::from_env()?;
    let conn = db::open(&config.db_path)?;
    let gm = local::local_gm(&conn)?;
    let listener = TcpListener::bind(config.bind).await?;
    println!(
        "rusted-punk-server listening on http://{} (local mode, everyone acts as GM \"{}\"; database: {})",
        listener.local_addr()?,
        local::LOCAL_GM,
        config.db_path.display()
    );
    serve(listener, AppState::new(conn, gm), shutdown_signal()).await?;
    println!("rusted-punk-server stopped");
    Ok(())
}

/// Adds a character saved by the engine (`cargo run -- chargen --save FILE`)
/// to the local GM's campaign. Works while the server runs (SQLite locks).
fn import(file: &str) -> Result<(), Box<dyn std::error::Error>> {
    let character = Character::load_from_file(file)?;
    let config = Config::from_env()?;
    let conn = db::open(&config.db_path)?;
    let gm = local::local_gm(&conn)?;
    let object = local::import_nsc(&conn, gm, &character)?;
    println!(
        "imported {:?} as NSC {} into {}",
        object.name,
        object.id,
        config.db_path.display()
    );
    Ok(())
}

/// Reads the GM's news spreadsheet into the local GM's campaign. The file
/// stays where it is; only the database gets its content.
fn news_import(file: &str, replace: bool) -> Result<(), Box<dyn std::error::Error>> {
    let sheets = news::gnumeric::read_file(std::path::Path::new(file))?;
    let plan = news::import::plan(&sheets);
    let config = Config::from_env()?;
    let conn = db::open(&config.db_path)?;
    let gm = local::local_gm(&conn)?;
    let campaign = local::gm_campaign(&conn, gm)?;
    if news::store::has_news(&conn, campaign)? {
        if !replace {
            return Err(
                "the campaign already has news; add --replace to delete them and import again"
                    .into(),
            );
        }
        news::store::clear(&conn, campaign)?;
    }
    let report = news::import::apply(&conn, campaign, &plan, news::import::KM_PER_DAY)?;
    println!(
        "imported {} places, {} sub-areas (each linked to its place, delay 0) and {} events into {}",
        report.places,
        report.sub_areas,
        report.events,
        config.db_path.display()
    );
    if let Some(line) = &plan.line {
        println!(
            "line {:?}: {} stations, {} km per travel day",
            line.name,
            line.stations.len(),
            news::import::KM_PER_DAY
        );
    }
    for (station, place) in &report.matched_stations {
        println!("  station {station:?} is place {place:?}");
    }
    for station in &report.new_places {
        println!("  station {station:?} matched no place; added it as a new place without links");
    }
    for warning in &plan.warnings {
        println!("warning: {warning}");
    }
    if !plan.dates.is_empty() {
        println!("dates found next to stations (add trains with `news train`):");
        for (header, station, day) in &plan.dates {
            println!("  {header:?}: {station} on {day}");
        }
    }
    Ok(())
}

/// Adds a train run along a line of the local GM's campaign.
fn news_train(
    carrier: &str,
    line: &str,
    from: &str,
    to: &str,
    arrive: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let run = news::service::TrainRun {
        carrier: carrier.to_string(),
        line: line.to_string(),
        from: from.to_string(),
        to: to.to_string(),
        arrive: arrive.parse()?,
    };
    let config = Config::from_env()?;
    let conn = db::open(&config.db_path)?;
    let gm = local::local_gm(&conn)?;
    let campaign = local::gm_campaign(&conn, gm)?;
    let actor = service::actor(&conn, gm, campaign)?;
    let carrier = news::service::add_train_run(&conn, &actor, &run)?;
    let world = news::store::load_world(&conn, campaign)?;
    println!("{} now has {} stops:", carrier.name, carrier.stops.len());
    for stop in &carrier.stops {
        println!(
            "  {} to {}  {}",
            stop.arrive,
            stop.depart,
            world.place_name(stop.place)
        );
    }
    Ok(())
}

type CommandResult = Result<(), Box<dyn std::error::Error>>;

/// The local database with the local GM acting in their first campaign.
fn local_gm_actor(
) -> Result<(rusqlite::Connection, rusted_punk_server::access::Actor), Box<dyn std::error::Error>> {
    let config = Config::from_env()?;
    let conn = db::open(&config.db_path)?;
    let gm = local::local_gm(&conn)?;
    let campaign = local::gm_campaign(&conn, gm)?;
    let actor = service::actor(&conn, gm, campaign)?;
    Ok((conn, actor))
}

fn print_traveller(carrier: &news::Carrier, world: &news::World) {
    println!("{} ({} stops)", carrier.name, carrier.stops.len());
    for stop in &carrier.stops {
        println!(
            "  stop {:>4}: {} to {}  {}",
            stop.id,
            stop.arrive,
            stop.depart,
            world.place_name(stop.place)
        );
    }
}

fn news_travellers() -> CommandResult {
    let (conn, actor) = local_gm_actor()?;
    let world = news::service::world(&conn, &actor)?;
    if world.carriers.is_empty() {
        println!("no travellers yet; add one with `news stop add`");
    }
    for carrier in &world.carriers {
        print_traveller(carrier, &world);
    }
    Ok(())
}

fn parse_depart(depart: Option<&String>) -> Result<Option<news::Day>, news::ParseDateError> {
    depart.map(|d| d.parse()).transpose()
}

fn news_stop_add(
    traveller: &str,
    place: &str,
    arrive: &str,
    depart: Option<&String>,
) -> CommandResult {
    let (arrive, depart) = (arrive.parse()?, parse_depart(depart)?);
    let (conn, actor) = local_gm_actor()?;
    let (carrier, _) =
        news::service::add_stop_by_name(&conn, &actor, traveller, place, arrive, depart)?;
    print_traveller(&carrier, &news::service::world(&conn, &actor)?);
    Ok(())
}

fn news_stop_edit(stop: &str, place: &str, arrive: &str, depart: Option<&String>) -> CommandResult {
    let stop = news::StopId(stop.parse()?);
    let (arrive, depart) = (arrive.parse()?, parse_depart(depart)?);
    let (conn, actor) = local_gm_actor()?;
    let place = news::service::find_place(&conn, &actor, place)?;
    let times = news::StopTimes {
        place: place.id,
        arrive,
        depart,
    };
    news::service::update_stop(&conn, &actor, stop, &times)?;
    let traveller = news::service::traveller_of_stop(&conn, &actor, stop)?;
    let world = news::service::world(&conn, &actor)?;
    if let Some(carrier) = world.carrier(traveller) {
        print_traveller(carrier, &world);
    }
    Ok(())
}

fn news_stop_delete(stop: &str) -> CommandResult {
    let stop = news::StopId(stop.parse()?);
    let (conn, actor) = local_gm_actor()?;
    let traveller = news::service::traveller_of_stop(&conn, &actor, stop)?;
    news::service::delete_stop(&conn, &actor, stop)?;
    let world = news::service::world(&conn, &actor)?;
    if let Some(carrier) = world.carrier(traveller) {
        print_traveller(carrier, &world);
    }
    Ok(())
}

/// Splits `--name value` options (and the `flags`, which take no value)
/// from the other arguments. Unknown options are refused.
fn options<'a>(
    args: &'a [String],
    known: &[&str],
    flags: &[&str],
) -> Result<(Vec<&'a str>, HashMap<&'a str, &'a str>), String> {
    let mut plain = Vec::new();
    let mut found = HashMap::new();
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let arg = arg.as_str();
        if flags.contains(&arg) {
            found.insert(arg, "");
        } else if known.contains(&arg) {
            let value = rest.next().ok_or(format!("{arg} needs a value"))?;
            found.insert(arg, value.as_str());
        } else if arg.starts_with("--") {
            return Err(format!("unknown option {arg}\n{USAGE}"));
        } else {
            plain.push(arg);
        }
    }
    Ok((plain, found))
}

fn news_places() -> CommandResult {
    let (conn, actor) = local_gm_actor()?;
    let world = news::service::world(&conn, &actor)?;
    if world.places.is_empty() {
        println!("no places yet; add one with `news place add` or `news import`");
    }
    for place in &world.places {
        let mut depth = 0;
        let mut parent = place.parent;
        while let Some(id) = parent.filter(|_| depth < world.places.len()) {
            depth += 1;
            parent = world.place(id).and_then(|p| p.parent);
        }
        let attributes = if place.attributes.is_empty() {
            String::new()
        } else {
            format!("  ({})", place.attributes)
        };
        println!(
            "{:>4}  {}{}{attributes}",
            place.id,
            "  ".repeat(depth),
            place.name
        );
        for link in &world.links {
            if let Some(other) = link.other_end(place.id) {
                println!(
                    "        {}-> {}",
                    "  ".repeat(depth),
                    describe_link(link, world.place_name(other))
                );
            }
        }
    }
    Ok(())
}

fn describe_link(link: &news::Link, other: &str) -> String {
    let months = if link.delay_months == 1 {
        "month"
    } else {
        "months"
    };
    let mut text = format!("{other}: news after {} {months}", link.delay_months);
    if let Some(km) = link.km {
        text.push_str(&format!(", {km} km"));
    }
    if let Some(days) = link.travel_days {
        text.push_str(&format!(", {days} travel days"));
    }
    text
}

fn news_place(verb: &str, args: &[String]) -> CommandResult {
    let (plain, opts) = options(args, &["--in", "--attributes", "--name"], &["--top"])?;
    let (conn, actor) = local_gm_actor()?;
    let find = |text: &str| news::service::find_place(&conn, &actor, text);
    let parent = match (opts.get("--in"), opts.contains_key("--top")) {
        (Some(_), true) => return Err("give --in or --top, not both".into()),
        (Some(text), false) => Some(Some(find(text)?.id)),
        (None, true) => Some(None),
        (None, false) => None,
    };
    let attributes = opts.get("--attributes").map(|a| a.to_string());
    match (verb, plain.as_slice()) {
        ("add", [name]) if !opts.contains_key("--name") && !opts.contains_key("--top") => {
            let new = news::service::NewPlace {
                name: name.to_string(),
                parent: parent.flatten(),
                attributes: attributes.unwrap_or_default(),
            };
            let place = news::service::create_place(&conn, &actor, &new)?;
            println!("added place {} {:?}", place.id, place.name);
        }
        ("edit", [place]) => {
            let id = find(place)?.id;
            let change = news::service::PlaceChange {
                name: opts.get("--name").map(|n| n.to_string()),
                parent,
                attributes,
            };
            let place = news::service::update_place(&conn, &actor, id, &change)?;
            println!("place {} is now {:?}", place.id, place.name);
        }
        ("delete", [place]) if opts.is_empty() => {
            let place = find(place)?;
            let used = news::service::place_use(&news::service::world(&conn, &actor)?, place.id);
            news::service::delete_place(&conn, &actor, place.id)?;
            println!(
                "deleted {:?} with {} events, {} connections and {} traveller stops",
                place.name, used.events, used.links, used.stops
            );
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

fn news_connect(a: &str, b: &str, args: &[String]) -> CommandResult {
    let (plain, opts) = options(args, &["--delay", "--km", "--days"], &[])?;
    if !plain.is_empty() {
        return Err(USAGE.into());
    }
    let (conn, actor) = local_gm_actor()?;
    let a = news::service::find_place(&conn, &actor, a)?;
    let b = news::service::find_place(&conn, &actor, b)?;
    let world = news::service::world(&conn, &actor)?;
    let mut link = world
        .links
        .iter()
        .find(|l| l.other_end(a.id) == Some(b.id))
        .copied()
        .unwrap_or_else(|| news::Link::new(a.id, b.id, 0));
    let number = |name: &str| -> Result<Option<u32>, String> {
        opts.get(name)
            .map(|v| {
                v.parse()
                    .map_err(|_| format!("{name} needs a whole number"))
            })
            .transpose()
    };
    if let Some(delay) = number("--delay")? {
        link.delay_months = delay;
    }
    if let Some(km) = number("--km")? {
        link.km = Some(km);
    }
    if let Some(days) = number("--days")? {
        link.travel_days = Some(days);
    }
    let link = news::service::set_link(&conn, &actor, &link)?;
    println!(
        "{} {}",
        a.name,
        describe_link(&link, &format!("-> {}", b.name))
    );
    Ok(())
}

fn news_disconnect(a: &str, b: &str) -> CommandResult {
    let (conn, actor) = local_gm_actor()?;
    let a = news::service::find_place(&conn, &actor, a)?;
    let b = news::service::find_place(&conn, &actor, b)?;
    news::service::delete_link(&conn, &actor, a.id, b.id)?;
    println!("{} and {} are no longer connected", a.name, b.name);
    Ok(())
}

fn news_events(place: Option<&String>) -> CommandResult {
    let (conn, actor) = local_gm_actor()?;
    let place = place
        .map(|p| news::service::find_place(&conn, &actor, p))
        .transpose()?;
    let world = news::service::world(&conn, &actor)?;
    let events = world
        .events
        .iter()
        .filter(|e| place.as_ref().is_none_or(|p| p.id == e.place));
    for event in events {
        print_event(event, &world);
    }
    Ok(())
}

fn print_event(event: &news::Event, world: &news::World) {
    println!(
        "{:>5}  {}  {}  worth {}: {}",
        event.id,
        event.month,
        world.place_name(event.place),
        event.newsworthiness,
        event.text
    );
}

fn news_event(verb: &str, args: &[String]) -> CommandResult {
    let (plain, opts) = options(args, &["--worth"], &[])?;
    let worth = opts
        .get("--worth")
        .map(|v| {
            v.parse::<u32>()
                .map_err(|_| "--worth needs a whole number from 0 up".to_string())
        })
        .transpose()?;
    let (conn, actor) = local_gm_actor()?;
    let event = match (verb, plain.as_slice()) {
        ("add", [place, month, text]) => {
            let new = news::service::NewEvent {
                place: news::service::find_place(&conn, &actor, place)?.id,
                month: month.parse()?,
                text: text.to_string(),
                newsworthiness: worth.unwrap_or(news::DEFAULT_NEWSWORTHINESS),
            };
            news::service::add_event(&conn, &actor, &new)?
        }
        ("edit", [event]) if worth.is_some() => {
            let id = news::EventId(event.parse()?);
            let change = news::service::EventChange {
                newsworthiness: worth,
            };
            news::service::update_event(&conn, &actor, id, &change)?
        }
        _ => return Err(USAGE.into()),
    };
    print_event(&event, &news::service::world(&conn, &actor)?);
    Ok(())
}

fn encounters(args: &[String]) -> CommandResult {
    use rusted_punk_server::encounters::service as enc;
    let (conn, actor) = local_gm_actor()?;
    match args {
        [seed] if seed == "seed" => print_seed(&enc::seed(&conn, &actor, None)?),
        [seed, file] if seed == "seed" => {
            let text = std::fs::read_to_string(file)?;
            print_seed(&enc::seed(&conn, &actor, Some(&text))?)
        }
        [tables] if tables == "tables" => {
            let tables = enc::tables(&conn, &actor)?;
            if tables.is_empty() {
                println!("no encounter tables yet; load the starter tables with `encounters seed`");
            }
            for t in tables {
                println!(
                    "{:>4}  {} ({} entries, roll 1–{}){}",
                    t.id,
                    t.name,
                    t.entries.len(),
                    t.total_weight(),
                    if t.description.is_empty() {
                        String::new()
                    } else {
                        format!(": {}", t.description)
                    }
                );
            }
        }
        [show, table] if show == "show" => print_table(&enc::find_table(&conn, &actor, table)?),
        [roll, table, rest @ ..] if roll == "roll" => {
            let (plain, opts) = options(
                rest,
                &["--name", "--role", "--place", "--month"],
                &["--nsc"],
            )?;
            if !plain.is_empty() {
                return Err(USAGE.into());
            }
            let table = enc::find_table(&conn, &actor, table)?;
            let place = match opts.get("--place") {
                Some(place) => Some(news::service::find_place(&conn, &actor, place)?.id),
                None => None,
            };
            let wants_nsc = ["--nsc", "--name", "--role"]
                .iter()
                .any(|o| opts.contains_key(o));
            let request = enc::RollRequest {
                table: table.id,
                nsc: wants_nsc.then(|| enc::NscRequest {
                    name: opts.get("--name").unwrap_or(&"").to_string(),
                    role: opts.get("--role").unwrap_or(&"").to_string(),
                }),
                place,
                month: opts.get("--month").map(|m| m.parse()).transpose()?,
            };
            let rolled = enc::roll(&conn, &actor, &request, &mut rusted_punk::RandomRoller)?;
            print_rolled(&rolled);
        }
        [entry, add, table, text, rest @ ..] if entry == "entry" && add == "add" => {
            let (plain, opts) = options(rest, &["--weight"], &[])?;
            if !plain.is_empty() {
                return Err(USAGE.into());
            }
            let table = enc::find_table(&conn, &actor, table)?;
            let new = enc::NewEntry {
                text: text.clone(),
                weight: opts.get("--weight").map(|w| w.parse()).transpose()?,
            };
            enc::add_entry(&conn, &actor, table.id, &new)?;
            print_table(&enc::table(&conn, &actor, table.id)?);
        }
        [entry, delete, id] if entry == "entry" && delete == "delete" => {
            let id = rusted_punk_server::encounters::EntryId(id.parse()?);
            let table = enc::entry(&conn, &actor, id)?.table;
            enc::delete_entry(&conn, &actor, id)?;
            print_table(&enc::table(&conn, &actor, table)?);
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

fn print_seed(report: &rusted_punk_server::encounters::seed::SeedReport) {
    for name in &report.added {
        println!("added    {name}");
    }
    for name in &report.skipped {
        println!("kept     {name} (the campaign already has a table of that name)");
    }
}

fn print_table(table: &rusted_punk_server::encounters::Table) {
    println!("{} (roll 1–{})", table.name, table.total_weight());
    let mut upto = 0;
    for entry in &table.entries {
        let first = upto + 1;
        upto += entry.weight;
        println!(
            "  entry {:>5}  {:>4}–{:<4} {}",
            entry.id, first, upto, entry.text
        );
    }
}

fn print_rolled(rolled: &rusted_punk_server::encounters::service::Rolled) {
    println!(
        "{} ({} of {})",
        rolled.table_name, rolled.roll, rolled.total
    );
    println!("  {}", rolled.text);
    if let Some(nsc) = &rolled.nsc {
        let role = if nsc.role.is_empty() {
            "no role"
        } else {
            &nsc.role
        };
        println!(
            "NSC {:?}, {role}, {} years: kept as GM-only NSC {}",
            nsc.name, nsc.age, nsc.id
        );
    }
    if let Some(news) = &rolled.news {
        println!("people at {} know in {}:", news.place.name, news.month);
        if news.known.is_empty() {
            println!("  nothing yet");
        }
        for k in &news.known {
            println!(
                "  {}, {}: {} ({})",
                k.known.month, k.origin_name, k.known.text, k.how
            );
        }
        for c in &news.carriers_here {
            println!(
                "  {} is here ({} to {}) and brings:",
                c.name, c.arrive, c.depart
            );
            for k in &c.brings {
                println!("    {}, {}: {}", k.known.month, k.origin_name, k.known.text);
            }
        }
    }
}

fn loot(args: &[String]) -> CommandResult {
    use rusted_punk_server::loot::service as loot;
    let (conn, actor) = local_gm_actor()?;
    match args {
        [seed] if seed == "seed" => print_loot_seed(&loot::seed(&conn, &actor, None)?),
        [seed, file] if seed == "seed" => {
            let text = std::fs::read_to_string(file)?;
            print_loot_seed(&loot::seed(&conn, &actor, Some(&text))?)
        }
        [categories] if categories == "categories" => {
            let categories = loot::categories(&conn, &actor)?;
            if categories.is_empty() {
                println!("no loot list yet; load the starter list with `loot seed`");
            }
            for c in categories {
                println!(
                    "{:>4}  {} ({} items, total weight {})",
                    c.id,
                    c.name,
                    c.items.len(),
                    c.total_weight()
                );
            }
        }
        [show, category] if show == "show" => {
            print_category(&loot::find_category(&conn, &actor, category)?)
        }
        [places] if places == "places" => {
            let categories = loot::categories(&conn, &actor)?;
            for p in loot::place_types(&conn, &actor)? {
                let weights: Vec<String> = p
                    .weights
                    .iter()
                    .filter_map(|w| {
                        let c = categories.iter().find(|c| c.id == w.category)?;
                        Some(format!("{} {}", c.name, w.weight))
                    })
                    .collect();
                println!("{:>4}  {}: {}", p.id, p.name, weights.join(", "));
            }
        }
        [roll, rest @ ..] if roll == "roll" => {
            let (plain, opts) = options(rest, &["-n"], &[])?;
            let place_type = match plain.as_slice() {
                [] => None,
                [name] => Some(loot::find_place_type(&conn, &actor, name)?.id),
                _ => return Err(USAGE.into()),
            };
            let request = loot::RollRequest {
                place_type,
                count: opts.get("-n").map(|n| n.parse()).transpose()?,
            };
            let rolled = loot::roll(&conn, &actor, &request, &mut rusted_punk::RandomRoller)?;
            if let Some(name) = &rolled.place_type_name {
                println!("found at: {name}");
            }
            for found in &rolled.items {
                println!(
                    "  {} ({}, {} of {})",
                    found.text, found.category_name, found.roll, found.total
                );
            }
        }
        [item, add, category, text, rest @ ..] if item == "item" && add == "add" => {
            let (plain, opts) = options(rest, &["--weight"], &[])?;
            if !plain.is_empty() {
                return Err(USAGE.into());
            }
            let category = loot::find_category(&conn, &actor, category)?;
            let new = loot::NewItem {
                text: text.clone(),
                weight: opts.get("--weight").map(|w| w.parse()).transpose()?,
            };
            loot::add_item(&conn, &actor, category.id, &new)?;
            print_category(&loot::category(&conn, &actor, category.id)?);
        }
        [item, delete, id] if item == "item" && delete == "delete" => {
            let id = rusted_punk_server::loot::ItemId(id.parse()?);
            let category = loot::item(&conn, &actor, id)?.category;
            loot::delete_item(&conn, &actor, id)?;
            print_category(&loot::category(&conn, &actor, category)?);
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

fn print_loot_seed(report: &rusted_punk_server::loot::seed::SeedReport) {
    for name in &report.added {
        println!("added    category {name}");
    }
    for name in &report.added_place_types {
        println!("added    place type {name}");
    }
    for name in &report.skipped {
        println!("kept     {name} (the campaign already has one of that name)");
    }
}

fn print_category(category: &rusted_punk_server::loot::Category) {
    println!(
        "{} (total weight {})",
        category.name,
        category.total_weight()
    );
    for item in &category.items {
        println!("  item {:>5}  {:>4}  {}", item.id, item.weight, item.text);
    }
}

async fn shutdown_signal() {
    // If Ctrl-C cannot be watched, run until killed instead of stopping at once.
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}
