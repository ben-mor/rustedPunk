use rusted_punk::Character;
use rusted_punk_server::{db, local, news, serve, service, AppState, Config};
use std::process::ExitCode;
use tokio::net::TcpListener;

const USAGE: &str = "usage: rusted-punk-server            start the server (local mode)
       rusted-punk-server import FILE  add a character TOML as a GM-only NSC
       rusted-punk-server news import FILE.gnumeric [--replace]
                                       read the GM's news spreadsheet
       rusted-punk-server news train CARRIER LINE FROM TO YYYY-MM-DD
                                       add a train run (FROM and TO are stations)";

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

async fn shutdown_signal() {
    // If Ctrl-C cannot be watched, run until killed instead of stopping at once.
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}
