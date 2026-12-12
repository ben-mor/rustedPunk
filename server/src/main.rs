use rusted_punk::Character;
use rusted_punk_server::{db, local, serve, AppState, Config};
use std::process::ExitCode;
use tokio::net::TcpListener;

const USAGE: &str = "usage: rusted-punk-server            start the server (local mode)
       rusted-punk-server import FILE  add a character TOML as a GM-only NSC";

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.as_slice() {
        [] => run().await,
        [command, file] if command == "import" => import(file),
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

async fn shutdown_signal() {
    // If Ctrl-C cannot be watched, run until killed instead of stopping at once.
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}
