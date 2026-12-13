//! The JSON front door (#47 S5), for scripts and AI agents. Same service
//! layer as the HTML pages, so both show exactly the same things.
//!
//! - `GET /api/campaigns`: the user's campaigns with their role.
//! - `GET /api/campaigns/{campaign}/objects[?kind=character|nsc]`: what the
//!   user may see there, as `{id, kind, name}`.
//! - `GET /api/campaigns/{campaign}/objects/{id}`: the user's view of one
//!   object ([`crate::view::ObjectView`]).
//!
//! Errors are `{"error": "..."}` with 404 (missing or hidden), 403, 400 or 500.

use crate::app::AppState;
use crate::model::{CampaignId, ObjectId, ObjectKind};
use crate::service::{self, CampaignEntry, ObjectSummary, ServiceError};
use crate::view::ObjectView;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/campaigns", get(campaigns))
        .route("/api/campaigns/{campaign}/objects", get(objects))
        .route("/api/campaigns/{campaign}/objects/{id}", get(object))
}

#[derive(Debug, Deserialize)]
pub struct KindFilter {
    pub kind: Option<ObjectKind>,
}

/// A [`ServiceError`] as a JSON response.
pub struct ApiError(ServiceError);

impl From<ServiceError> for ApiError {
    fn from(e: ServiceError) -> ApiError {
        ApiError(e)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = match &self.0 {
            ServiceError::NotFound => StatusCode::NOT_FOUND,
            ServiceError::Forbidden => StatusCode::FORBIDDEN,
            ServiceError::Internal(e) => {
                eprintln!("rusted-punk-server: {e}");
                StatusCode::INTERNAL_SERVER_ERROR
            }
        };
        let message = status.canonical_reason().unwrap_or("error").to_lowercase();
        (status, Json(json!({ "error": message }))).into_response()
    }
}

type ApiResult<T> = Result<Json<T>, ApiError>;

async fn campaigns(State(state): State<AppState>) -> ApiResult<Vec<CampaignEntry>> {
    let user = state.user();
    Ok(Json(
        state.with_db(|conn| service::my_campaigns(conn, user))?,
    ))
}

async fn objects(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
    Query(filter): Query<KindFilter>,
) -> ApiResult<Vec<ObjectSummary>> {
    let user = state.user();
    let list = state.with_db(|conn| {
        let actor = service::actor(conn, user, campaign)?;
        service::list_objects(conn, &actor, filter.kind)
    })?;
    Ok(Json(list))
}

async fn object(
    State(state): State<AppState>,
    Path((campaign, id)): Path<(CampaignId, ObjectId)>,
) -> ApiResult<ObjectView> {
    let user = state.user();
    let view = state.with_db(|conn| {
        let actor = service::actor(conn, user, campaign)?;
        service::get_object(conn, &actor, id)
    })?;
    Ok(Json(view))
}
