//! HTTP routes and the server loop.

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use rusqlite::Connection;
use serde::Serialize;
use std::future::Future;
use std::sync::{Arc, Mutex};
use tokio::net::TcpListener;

/// Shared by all requests. One connection behind a mutex is enough for a
/// handful of users at a table; queries are short.
#[derive(Clone)]
pub struct AppState {
    db: Arc<Mutex<Connection>>,
}

impl AppState {
    pub fn new(conn: Connection) -> AppState {
        AppState {
            db: Arc::new(Mutex::new(conn)),
        }
    }
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .with_state(state)
}

/// Serves until `shutdown` completes, then finishes open requests.
pub async fn serve(
    listener: TcpListener,
    state: AppState,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    axum::serve(listener, router(state))
        .with_graceful_shutdown(shutdown)
        .await
}

#[derive(Debug, Serialize)]
pub struct Health {
    pub status: &'static str,
    pub schema_version: u32,
}

/// Answers 200 only if the database is reachable.
async fn health(State(state): State<AppState>) -> (StatusCode, Json<Health>) {
    let version = state
        .db
        .lock()
        .ok()
        .and_then(|conn| crate::db::schema_version(&conn).ok());
    match version {
        Some(schema_version) => (
            StatusCode::OK,
            Json(Health {
                status: "ok",
                schema_version,
            }),
        ),
        None => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(Health {
                status: "database unavailable",
                schema_version: 0,
            }),
        ),
    }
}
