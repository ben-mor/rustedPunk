//! HTTP routes and the server loop.

use crate::model::UserId;
use crate::service::ServiceResult;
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
    /// Who every request acts as. In local mode the local GM
    /// ([`crate::local`]); the login (#48) replaces this with the user of the
    /// request's session. Each request still turns it into an
    /// [`crate::access::Actor`] per campaign and passes `authorize()`.
    user: UserId,
}

impl AppState {
    pub fn new(conn: Connection, user: UserId) -> AppState {
        AppState {
            db: Arc::new(Mutex::new(conn)),
            user,
        }
    }

    /// The same database, acting as another user. Stands in for a login
    /// until #48, e.g. to test what a player gets to see.
    pub fn acting_as(&self, user: UserId) -> AppState {
        AppState {
            db: Arc::clone(&self.db),
            user,
        }
    }

    pub fn user(&self) -> UserId {
        self.user
    }

    /// Runs `f` with the database. Keep `f` short and free of `.await`: the
    /// lock blocks every other request meanwhile.
    pub fn with_db<T>(&self, f: impl FnOnce(&Connection) -> ServiceResult<T>) -> ServiceResult<T> {
        // A panic in another request poisons the lock, but SQLite rolled back
        // whatever that request had open, so the connection is still sound.
        let conn = self
            .db
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        f(&conn)
    }
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .merge(crate::api::routes())
        .merge(crate::web::routes())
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
