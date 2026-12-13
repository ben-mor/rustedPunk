//! The JSON front door (#47 S5), for scripts and AI agents. Same service
//! layer as the HTML pages, so both show exactly the same things.
//!
//! - `GET /api/campaigns`: the user's campaigns with their role.
//! - `GET /api/campaigns/{campaign}/objects[?kind=character|nsc]`: what the
//!   user may see there, as `{id, kind, name}`.
//! - `GET /api/campaigns/{campaign}/objects/{id}`: the user's view of one
//!   object ([`crate::view::ObjectView`]).
//!
//! - News tracker (#35, GM only), under `/api/campaigns/{campaign}/news`:
//!   `GET` everything; `GET lines`; `GET places/{place}?month=YYYY-MM` (what
//!   people there know, and carriers present); `POST events` `{place, month,
//!   text, newsworthiness}` (`newsworthiness` optional, 5); `PATCH
//!   events/{id}` `{newsworthiness}`; `DELETE events/{id}`; `GET
//!   events/{id}/spread` (with what is left of the newsworthiness); `PUT links`
//!   `{a, b, delay_months, km, travel_days}`; `DELETE links/{a}/{b}`; `POST
//!   trains` `{carrier, line, from, to, arrive}`.
//! - Places and connections (#35 follow-up), same prefix: `POST places`
//!   `{name, parent, attributes}`; `PATCH places/{id}` (any of those;
//!   `parent: null` moves it to the top); `DELETE places/{id}`.
//! - Travellers (#60), same prefix: `GET travellers`; `POST travellers`
//!   `{name}`; `GET`, `PATCH` `{name}` and `DELETE travellers/{id}`; `POST
//!   travellers/{id}/stops` `{place, arrive, depart}` (`depart` optional:
//!   passing through); `PUT` and `DELETE stops/{id}`.
//! - Random encounters (#37, GM only), under
//!   `/api/campaigns/{campaign}/encounters`: `GET tables`; `POST tables`
//!   `{name, description}`; `GET`, `PATCH` (same fields) and `DELETE
//!   tables/{id}`; `POST tables/{id}/entries` `{text, weight}`; `PATCH` and
//!   `DELETE entries/{id}`; `POST roll` `{table, nsc: {name, role}, place,
//!   month}` (all but `table` optional); `POST seed` `{toml}` (left out: the
//!   starter tables).
//! - Loot (#38, GM only), under `/api/campaigns/{campaign}/loot`: `GET
//!   categories`; `POST categories` `{name}`; `PATCH` `{name}` and `DELETE
//!   categories/{id}`; `POST categories/{id}/items` `{text, weight}`; `PATCH`
//!   `{text, weight, category}` and `DELETE items/{id}`; `GET place-types`;
//!   `POST place-types` `{name, description, weights: [{category, weight}]}`;
//!   `GET`, `PATCH` (same fields; `weights` replaces all) and `DELETE
//!   place-types/{id}`; `POST roll` `{place_type, count}` (both optional);
//!   `POST seed` `{toml}` (left out: the starter list).
//!
//! Errors are `{"error": "..."}` with 404 (missing or hidden), 403, 400 or 500.

use crate::app::AppState;
use crate::encounters::{self, seed::SeedReport, service as encounter_service};
use crate::loot::{self, service as loot_service};
use crate::model::{CampaignId, ObjectId, ObjectKind};
use crate::news::{self, service as news_service};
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
        .merge(news_routes())
        .merge(encounter_routes())
        .merge(loot_routes())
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
            ServiceError::BadRequest(why) => {
                return (StatusCode::BAD_REQUEST, Json(json!({ "error": why }))).into_response();
            }
            ServiceError::Internal(e) => {
                eprintln!("rusted-punk-server: {e}");
                StatusCode::INTERNAL_SERVER_ERROR
            }
        };
        let message = status.canonical_reason().unwrap_or("error").to_lowercase();
        (status, Json(json!({ "error": message }))).into_response()
    }
}

pub(crate) type ApiResult<T> = Result<Json<T>, ApiError>;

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

fn news_routes() -> Router<AppState> {
    use axum::routing::{delete, post, put};
    Router::new()
        .route("/api/campaigns/{campaign}/news", get(news_world))
        .route("/api/campaigns/{campaign}/news/lines", get(news_lines))
        .route(
            "/api/campaigns/{campaign}/news/events",
            post(news_add_event),
        )
        .route(
            "/api/campaigns/{campaign}/news/events/{event}",
            delete(news_delete_event).patch(news_update_event),
        )
        .route(
            "/api/campaigns/{campaign}/news/events/{event}/spread",
            get(news_spread),
        )
        .route(
            "/api/campaigns/{campaign}/news/places",
            post(news_create_place),
        )
        .route(
            "/api/campaigns/{campaign}/news/places/{place}",
            get(news_place)
                .patch(news_update_place)
                .delete(news_delete_place),
        )
        .route("/api/campaigns/{campaign}/news/links", put(news_set_link))
        .route(
            "/api/campaigns/{campaign}/news/links/{a}/{b}",
            delete(news_delete_link),
        )
        .route(
            "/api/campaigns/{campaign}/news/trains",
            post(news_add_train),
        )
        .route(
            "/api/campaigns/{campaign}/news/travellers",
            get(travellers).post(create_traveller),
        )
        .route(
            "/api/campaigns/{campaign}/news/travellers/{traveller}",
            get(traveller)
                .patch(rename_traveller)
                .delete(delete_traveller),
        )
        .route(
            "/api/campaigns/{campaign}/news/travellers/{traveller}/stops",
            post(add_stop),
        )
        .route(
            "/api/campaigns/{campaign}/news/stops/{stop}",
            put(update_stop).delete(delete_stop),
        )
}

/// Runs `f` as the request's user acting in `campaign`.
fn as_actor<T>(
    state: &AppState,
    campaign: CampaignId,
    f: impl FnOnce(&rusqlite::Connection, &crate::access::Actor) -> service::ServiceResult<T>,
) -> ApiResult<T> {
    let user = state.user();
    let value = state.with_db(|conn| {
        let actor = service::actor(conn, user, campaign)?;
        f(conn, &actor)
    })?;
    Ok(Json(value))
}

async fn news_world(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
) -> ApiResult<news::World> {
    as_actor(&state, campaign, news_service::world)
}

async fn news_lines(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
) -> ApiResult<Vec<news::train::Line>> {
    as_actor(&state, campaign, news_service::lines)
}

#[derive(Debug, Deserialize)]
pub struct MonthQuery {
    pub month: Option<news::Month>,
}

async fn news_place(
    State(state): State<AppState>,
    Path((campaign, place)): Path<(CampaignId, news::PlaceId)>,
    Query(query): Query<MonthQuery>,
) -> ApiResult<news_service::PlaceNews> {
    as_actor(&state, campaign, |conn, actor| {
        let world = news_service::world(conn, actor)?;
        let month = query
            .month
            .or_else(|| news_service::default_month(&world))
            .ok_or_else(|| ServiceError::BadRequest("month missing (YYYY-MM)".to_string()))?;
        news_service::place_news_in(&world, place, month)
    })
}

async fn news_add_event(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
    Json(new): Json<news_service::NewEvent>,
) -> Result<(StatusCode, Json<news::Event>), ApiError> {
    let event = as_actor(&state, campaign, |conn, actor| {
        news_service::add_event(conn, actor, &new)
    })?;
    Ok((StatusCode::CREATED, event))
}

async fn news_update_event(
    State(state): State<AppState>,
    Path((campaign, event)): Path<(CampaignId, news::EventId)>,
    Json(change): Json<news_service::EventChange>,
) -> ApiResult<news::Event> {
    as_actor(&state, campaign, |conn, actor| {
        news_service::update_event(conn, actor, event, &change)
    })
}

async fn news_delete_event(
    State(state): State<AppState>,
    Path((campaign, event)): Path<(CampaignId, news::EventId)>,
) -> Result<StatusCode, ApiError> {
    let Json(()) = as_actor(&state, campaign, |conn, actor| {
        news_service::delete_event(conn, actor, event)
    })?;
    Ok(StatusCode::NO_CONTENT)
}

async fn news_spread(
    State(state): State<AppState>,
    Path((campaign, event)): Path<(CampaignId, news::EventId)>,
) -> ApiResult<Vec<news_service::SpreadEntry>> {
    as_actor(&state, campaign, |conn, actor| {
        news_service::event_spread(conn, actor, event)
    })
}

async fn news_set_link(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
    Json(link): Json<news::Link>,
) -> ApiResult<news::Link> {
    as_actor(&state, campaign, |conn, actor| {
        news_service::set_link(conn, actor, &link)
    })
}

async fn news_delete_link(
    State(state): State<AppState>,
    Path((campaign, a, b)): Path<(CampaignId, news::PlaceId, news::PlaceId)>,
) -> Result<StatusCode, ApiError> {
    let Json(()) = as_actor(&state, campaign, |conn, actor| {
        news_service::delete_link(conn, actor, a, b)
    })?;
    Ok(StatusCode::NO_CONTENT)
}

async fn news_create_place(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
    Json(new): Json<news_service::NewPlace>,
) -> Result<(StatusCode, Json<news::Place>), ApiError> {
    let place = as_actor(&state, campaign, |conn, actor| {
        news_service::create_place(conn, actor, &new)
    })?;
    Ok((StatusCode::CREATED, place))
}

async fn news_update_place(
    State(state): State<AppState>,
    Path((campaign, place)): Path<(CampaignId, news::PlaceId)>,
    Json(change): Json<news_service::PlaceChange>,
) -> ApiResult<news::Place> {
    as_actor(&state, campaign, |conn, actor| {
        news_service::update_place(conn, actor, place, &change)
    })
}

async fn news_delete_place(
    State(state): State<AppState>,
    Path((campaign, place)): Path<(CampaignId, news::PlaceId)>,
) -> Result<StatusCode, ApiError> {
    let Json(()) = as_actor(&state, campaign, |conn, actor| {
        news_service::delete_place(conn, actor, place)
    })?;
    Ok(StatusCode::NO_CONTENT)
}

async fn news_add_train(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
    Json(run): Json<news_service::TrainRun>,
) -> Result<(StatusCode, Json<news::Carrier>), ApiError> {
    let carrier = as_actor(&state, campaign, |conn, actor| {
        news_service::add_train_run(conn, actor, &run)
    })?;
    Ok((StatusCode::CREATED, carrier))
}

async fn travellers(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
) -> ApiResult<Vec<news::Carrier>> {
    as_actor(&state, campaign, news_service::travellers)
}

async fn create_traveller(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
    Json(body): Json<news_service::TravellerName>,
) -> Result<(StatusCode, Json<news::Carrier>), ApiError> {
    let carrier = as_actor(&state, campaign, |conn, actor| {
        news_service::create_traveller(conn, actor, &body.name)
    })?;
    Ok((StatusCode::CREATED, carrier))
}

async fn traveller(
    State(state): State<AppState>,
    Path((campaign, id)): Path<(CampaignId, news::CarrierId)>,
) -> ApiResult<news::Carrier> {
    as_actor(&state, campaign, |conn, actor| {
        news_service::traveller(conn, actor, id)
    })
}

async fn rename_traveller(
    State(state): State<AppState>,
    Path((campaign, id)): Path<(CampaignId, news::CarrierId)>,
    Json(body): Json<news_service::TravellerName>,
) -> ApiResult<news::Carrier> {
    as_actor(&state, campaign, |conn, actor| {
        news_service::rename_traveller(conn, actor, id, &body.name)
    })
}

async fn delete_traveller(
    State(state): State<AppState>,
    Path((campaign, id)): Path<(CampaignId, news::CarrierId)>,
) -> Result<StatusCode, ApiError> {
    let Json(()) = as_actor(&state, campaign, |conn, actor| {
        news_service::delete_traveller(conn, actor, id)
    })?;
    Ok(StatusCode::NO_CONTENT)
}

async fn add_stop(
    State(state): State<AppState>,
    Path((campaign, id)): Path<(CampaignId, news::CarrierId)>,
    Json(times): Json<news::StopTimes>,
) -> Result<(StatusCode, Json<news::Stop>), ApiError> {
    let stop = as_actor(&state, campaign, |conn, actor| {
        news_service::add_stop(conn, actor, id, &times)
    })?;
    Ok((StatusCode::CREATED, stop))
}

async fn update_stop(
    State(state): State<AppState>,
    Path((campaign, id)): Path<(CampaignId, news::StopId)>,
    Json(times): Json<news::StopTimes>,
) -> ApiResult<news::Stop> {
    as_actor(&state, campaign, |conn, actor| {
        news_service::update_stop(conn, actor, id, &times)
    })
}

async fn delete_stop(
    State(state): State<AppState>,
    Path((campaign, id)): Path<(CampaignId, news::StopId)>,
) -> Result<StatusCode, ApiError> {
    let Json(()) = as_actor(&state, campaign, |conn, actor| {
        news_service::delete_stop(conn, actor, id)
    })?;
    Ok(StatusCode::NO_CONTENT)
}

fn encounter_routes() -> Router<AppState> {
    use axum::routing::post;
    Router::new()
        .route(
            "/api/campaigns/{campaign}/encounters/tables",
            get(encounter_tables).post(create_encounter_table),
        )
        .route(
            "/api/campaigns/{campaign}/encounters/tables/{table}",
            get(encounter_table)
                .patch(update_encounter_table)
                .delete(delete_encounter_table),
        )
        .route(
            "/api/campaigns/{campaign}/encounters/tables/{table}/entries",
            post(add_encounter_entry),
        )
        .route(
            "/api/campaigns/{campaign}/encounters/entries/{entry}",
            axum::routing::patch(update_encounter_entry).delete(delete_encounter_entry),
        )
        .route(
            "/api/campaigns/{campaign}/encounters/roll",
            post(roll_encounter),
        )
        .route(
            "/api/campaigns/{campaign}/encounters/seed",
            post(seed_encounters),
        )
}

async fn encounter_tables(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
) -> ApiResult<Vec<encounters::Table>> {
    as_actor(&state, campaign, encounter_service::tables)
}

async fn create_encounter_table(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
    Json(new): Json<encounter_service::NewTable>,
) -> Result<(StatusCode, Json<encounters::Table>), ApiError> {
    let table = as_actor(&state, campaign, |conn, actor| {
        encounter_service::create_table(conn, actor, &new)
    })?;
    Ok((StatusCode::CREATED, table))
}

async fn encounter_table(
    State(state): State<AppState>,
    Path((campaign, table)): Path<(CampaignId, encounters::TableId)>,
) -> ApiResult<encounters::Table> {
    as_actor(&state, campaign, |conn, actor| {
        encounter_service::table(conn, actor, table)
    })
}

async fn update_encounter_table(
    State(state): State<AppState>,
    Path((campaign, table)): Path<(CampaignId, encounters::TableId)>,
    Json(change): Json<encounter_service::TableChange>,
) -> ApiResult<encounters::Table> {
    as_actor(&state, campaign, |conn, actor| {
        encounter_service::update_table(conn, actor, table, &change)?;
        encounter_service::table(conn, actor, table)
    })
}

async fn delete_encounter_table(
    State(state): State<AppState>,
    Path((campaign, table)): Path<(CampaignId, encounters::TableId)>,
) -> Result<StatusCode, ApiError> {
    let Json(()) = as_actor(&state, campaign, |conn, actor| {
        encounter_service::delete_table(conn, actor, table)
    })?;
    Ok(StatusCode::NO_CONTENT)
}

async fn add_encounter_entry(
    State(state): State<AppState>,
    Path((campaign, table)): Path<(CampaignId, encounters::TableId)>,
    Json(new): Json<encounter_service::NewEntry>,
) -> Result<(StatusCode, Json<encounters::Entry>), ApiError> {
    let entry = as_actor(&state, campaign, |conn, actor| {
        encounter_service::add_entry(conn, actor, table, &new)
    })?;
    Ok((StatusCode::CREATED, entry))
}

async fn update_encounter_entry(
    State(state): State<AppState>,
    Path((campaign, entry)): Path<(CampaignId, encounters::EntryId)>,
    Json(change): Json<encounter_service::EntryChange>,
) -> ApiResult<encounters::Entry> {
    as_actor(&state, campaign, |conn, actor| {
        encounter_service::update_entry(conn, actor, entry, &change)
    })
}

async fn delete_encounter_entry(
    State(state): State<AppState>,
    Path((campaign, entry)): Path<(CampaignId, encounters::EntryId)>,
) -> Result<StatusCode, ApiError> {
    let Json(()) = as_actor(&state, campaign, |conn, actor| {
        encounter_service::delete_entry(conn, actor, entry)
    })?;
    Ok(StatusCode::NO_CONTENT)
}

async fn roll_encounter(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
    Json(request): Json<encounter_service::RollRequest>,
) -> ApiResult<encounter_service::Rolled> {
    as_actor(&state, campaign, |conn, actor| {
        encounter_service::roll(conn, actor, &request, &mut rusted_punk::RandomRoller)
    })
}

#[derive(Debug, Default, Deserialize)]
pub struct SeedBody {
    /// A seed file's text; left out: the starter tables.
    pub toml: Option<String>,
}

async fn seed_encounters(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
    body: Option<Json<SeedBody>>,
) -> ApiResult<SeedReport> {
    let body = body.map(|Json(b)| b).unwrap_or_default();
    as_actor(&state, campaign, |conn, actor| {
        encounter_service::seed(conn, actor, body.toml.as_deref())
    })
}

// --------------------------------------------------------------------------
// Loot (#38)
// --------------------------------------------------------------------------

fn loot_routes() -> Router<AppState> {
    use axum::routing::{patch, post};
    Router::new()
        .route(
            "/api/campaigns/{campaign}/loot/categories",
            get(loot_categories).post(create_loot_category),
        )
        .route(
            "/api/campaigns/{campaign}/loot/categories/{category}",
            patch(rename_loot_category).delete(delete_loot_category),
        )
        .route(
            "/api/campaigns/{campaign}/loot/categories/{category}/items",
            post(add_loot_item),
        )
        .route(
            "/api/campaigns/{campaign}/loot/items/{item}",
            patch(update_loot_item).delete(delete_loot_item),
        )
        .route(
            "/api/campaigns/{campaign}/loot/place-types",
            get(loot_place_types).post(create_loot_place_type),
        )
        .route(
            "/api/campaigns/{campaign}/loot/place-types/{place_type}",
            get(loot_place_type)
                .patch(update_loot_place_type)
                .delete(delete_loot_place_type),
        )
        .route("/api/campaigns/{campaign}/loot/roll", post(roll_loot))
        .route("/api/campaigns/{campaign}/loot/seed", post(seed_loot))
}

async fn loot_categories(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
) -> ApiResult<Vec<loot::Category>> {
    as_actor(&state, campaign, loot_service::categories)
}

async fn create_loot_category(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
    Json(new): Json<loot_service::NewCategory>,
) -> Result<(StatusCode, Json<loot::Category>), ApiError> {
    let created = as_actor(&state, campaign, |conn, actor| {
        loot_service::create_category(conn, actor, &new)
    })?;
    Ok((StatusCode::CREATED, created))
}

async fn rename_loot_category(
    State(state): State<AppState>,
    Path((campaign, category)): Path<(CampaignId, loot::CategoryId)>,
    Json(change): Json<loot_service::CategoryChange>,
) -> ApiResult<loot::Category> {
    as_actor(&state, campaign, |conn, actor| {
        loot_service::rename_category(conn, actor, category, &change)
    })
}

async fn delete_loot_category(
    State(state): State<AppState>,
    Path((campaign, category)): Path<(CampaignId, loot::CategoryId)>,
) -> Result<StatusCode, ApiError> {
    let Json(()) = as_actor(&state, campaign, |conn, actor| {
        loot_service::delete_category(conn, actor, category)
    })?;
    Ok(StatusCode::NO_CONTENT)
}

async fn add_loot_item(
    State(state): State<AppState>,
    Path((campaign, category)): Path<(CampaignId, loot::CategoryId)>,
    Json(new): Json<loot_service::NewItem>,
) -> Result<(StatusCode, Json<loot::Item>), ApiError> {
    let created = as_actor(&state, campaign, |conn, actor| {
        loot_service::add_item(conn, actor, category, &new)
    })?;
    Ok((StatusCode::CREATED, created))
}

async fn update_loot_item(
    State(state): State<AppState>,
    Path((campaign, item)): Path<(CampaignId, loot::ItemId)>,
    Json(change): Json<loot_service::ItemChange>,
) -> ApiResult<loot::Item> {
    as_actor(&state, campaign, |conn, actor| {
        loot_service::update_item(conn, actor, item, &change)
    })
}

async fn delete_loot_item(
    State(state): State<AppState>,
    Path((campaign, item)): Path<(CampaignId, loot::ItemId)>,
) -> Result<StatusCode, ApiError> {
    let Json(()) = as_actor(&state, campaign, |conn, actor| {
        loot_service::delete_item(conn, actor, item)
    })?;
    Ok(StatusCode::NO_CONTENT)
}

async fn loot_place_types(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
) -> ApiResult<Vec<loot::PlaceType>> {
    as_actor(&state, campaign, loot_service::place_types)
}

async fn create_loot_place_type(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
    Json(new): Json<loot_service::NewPlaceType>,
) -> Result<(StatusCode, Json<loot::PlaceType>), ApiError> {
    let created = as_actor(&state, campaign, |conn, actor| {
        loot_service::create_place_type(conn, actor, &new)
    })?;
    Ok((StatusCode::CREATED, created))
}

async fn loot_place_type(
    State(state): State<AppState>,
    Path((campaign, place_type)): Path<(CampaignId, loot::PlaceTypeId)>,
) -> ApiResult<loot::PlaceType> {
    as_actor(&state, campaign, |conn, actor| {
        loot_service::place_type(conn, actor, place_type)
    })
}

async fn update_loot_place_type(
    State(state): State<AppState>,
    Path((campaign, place_type)): Path<(CampaignId, loot::PlaceTypeId)>,
    Json(change): Json<loot_service::PlaceTypeChange>,
) -> ApiResult<loot::PlaceType> {
    as_actor(&state, campaign, |conn, actor| {
        loot_service::update_place_type(conn, actor, place_type, &change)
    })
}

async fn delete_loot_place_type(
    State(state): State<AppState>,
    Path((campaign, place_type)): Path<(CampaignId, loot::PlaceTypeId)>,
) -> Result<StatusCode, ApiError> {
    let Json(()) = as_actor(&state, campaign, |conn, actor| {
        loot_service::delete_place_type(conn, actor, place_type)
    })?;
    Ok(StatusCode::NO_CONTENT)
}

async fn roll_loot(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
    body: Option<Json<loot_service::RollRequest>>,
) -> ApiResult<loot_service::Rolled> {
    let request = body.map(|Json(r)| r).unwrap_or_default();
    as_actor(&state, campaign, |conn, actor| {
        loot_service::roll(conn, actor, &request, &mut rusted_punk::RandomRoller)
    })
}

async fn seed_loot(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
    body: Option<Json<SeedBody>>,
) -> ApiResult<loot::seed::SeedReport> {
    let body = body.map(|Json(b)| b).unwrap_or_default();
    as_actor(&state, campaign, |conn, actor| {
        loot_service::seed(conn, actor, body.toml.as_deref())
    })
}
