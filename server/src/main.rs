use rusted_punk_server::{db, serve, AppState, Config};
use std::process::ExitCode;
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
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
    let listener = TcpListener::bind(config.bind).await?;
    println!(
        "rusted-punk-server listening on http://{} (database: {})",
        listener.local_addr()?,
        config.db_path.display()
    );
    serve(listener, AppState::new(conn), shutdown_signal()).await?;
    println!("rusted-punk-server stopped");
    Ok(())
}

async fn shutdown_signal() {
    // If Ctrl-C cannot be watched, run until killed instead of stopping at once.
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}
