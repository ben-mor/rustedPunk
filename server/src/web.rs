//! The HTML front door (#47 S5): pages rendered on the server with askama
//! templates (`server/templates/`), htmx from a CDN script tag. Same service
//! layer as the JSON API.
//!
//! - `GET /`: the user's campaigns (straight to the campaign if there is one).
//! - `GET /campaigns/{campaign}`: its characters and NSCs.
//! - `GET /campaigns/{campaign}/objects/{id}`: one object.
//! - `GET /campaigns/{campaign}/news[?month=YYYY-MM]`: the news tracker's
//!   places and how much each knows (GM only, #35).
//! - `GET /campaigns/{campaign}/news/places/{place}[?month=YYYY-MM]`: what
//!   people there know, and which carriers are there with what news.
//! - `POST /campaigns/{campaign}/news/places/{place}/events` (form `month`,
//!   `text`, `newsworthiness`): adds an event there, then back to the place.
//! - `POST /campaigns/{campaign}/news/events/{event}` (form `newsworthiness`,
//!   `month` to come back to): changes how far its news travel.
//! - Places and connections (#35 follow-up), form posts: `.../news/places`
//!   (`name`, `parent`, `attributes`; create), `.../news/places/{id}` (same
//!   fields, edit), `.../news/places/{id}/delete`,
//!   `.../news/places/{id}/connections` (`other`, `delay_months`, `km`,
//!   `travel_days`; add or change) and
//!   `.../news/places/{id}/connections/{other}/delete`.
//! - Travellers (#60): `GET /campaigns/{campaign}/news/travellers/{id}` shows
//!   its stops as forms. Form posts: `.../news/travellers` (`name`, create),
//!   `.../news/travellers/{id}` (`name`, rename), `.../travellers/{id}/delete`,
//!   `.../travellers/{id}/stops` (`place`, `arrive`, `depart`, add),
//!   `.../news/stops/{id}` (same fields, edit), `.../news/stops/{id}/delete`.
//! - Random encounters (#37, GM only): `GET /campaigns/{campaign}/encounters`
//!   (tables and the roll form), `GET .../encounters/tables/{id}` (its
//!   entries as forms). Form posts: `.../encounters/roll` (`table`, `nsc`,
//!   `name`, `role`, `place`, `month`; shows the result),
//!   `.../encounters/seed`, `.../encounters/tables` (`name`, `description`;
//!   create), `.../encounters/tables/{id}` (same fields, edit),
//!   `.../encounters/tables/{id}/delete`, `.../encounters/tables/{id}/entries`
//!   (`text`, `weight`; add), `.../encounters/entries/{id}` (same fields,
//!   edit), `.../encounters/entries/{id}/delete`.
//! - Loot (#38, GM only, in `web/loot.rs`): `GET /campaigns/{campaign}/loot`
//!   (roll form, place types, categories), `GET .../loot/categories/{id}`
//!   (its items as forms), `GET .../loot/place-types/{id}` (its category
//!   weights as one form). Form posts: `.../loot/roll` (`place_type`,
//!   `count`; shows the result), `.../loot/seed`, `.../loot/categories`
//!   (`name`), `.../loot/categories/{id}` (`name`), `.../categories/{id}/delete`,
//!   `.../categories/{id}/items` (`text`, `weight`), `.../loot/items/{id}`
//!   (`text`, `weight`, `category`), `.../loot/items/{id}/delete`,
//!   `.../loot/place-types` and `.../loot/place-types/{id}` (`name`,
//!   `description`, `weight_{category}`), `.../place-types/{id}/delete`.

mod loot;

use crate::app::AppState;
use crate::encounters::{self, service as encounter_service, EntryId, TableId};
use crate::model::{
    Campaign, CampaignId, FactPath, ObjectId, ObjectKind, Role, UserId, Visibility,
};
use crate::news::{self, service as news_service, CarrierId, Day, LineId, Month, PlaceId, StopId};
use crate::service::ServiceResult;
use crate::service::{self, CampaignEntry, ObjectSummary, ServiceError};
use crate::view::{escape_token, ObjectView};
use askama::Template;
use axum::extract::{Form, Path, Query, State};
use axum::http::StatusCode;
use axum::http::{header, HeaderMap};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeSet;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/", get(home))
        .route("/campaigns/{campaign}", get(campaign_page))
        .route("/campaigns/{campaign}/objects/{id}", get(object_page))
        .route("/campaigns/{campaign}/news", get(news_page))
        .route("/campaigns/{campaign}/news/places", post(create_place))
        .route(
            "/campaigns/{campaign}/news/places/{place}",
            get(news_place_page).post(update_place),
        )
        .route(
            "/campaigns/{campaign}/news/places/{place}/delete",
            post(delete_place),
        )
        .route(
            "/campaigns/{campaign}/news/places/{place}/connections",
            post(set_connection),
        )
        .route(
            "/campaigns/{campaign}/news/places/{place}/connections/{other}/delete",
            post(delete_connection),
        )
        .route(
            "/campaigns/{campaign}/news/places/{place}/events",
            post(news_add_event),
        )
        .route(
            "/campaigns/{campaign}/news/events/{event}",
            post(update_event),
        )
        .route(
            "/campaigns/{campaign}/news/travellers",
            post(create_traveller),
        )
        .route(
            "/campaigns/{campaign}/news/travellers/{traveller}",
            get(traveller_page).post(rename_traveller),
        )
        .route(
            "/campaigns/{campaign}/news/travellers/{traveller}/delete",
            post(delete_traveller),
        )
        .route(
            "/campaigns/{campaign}/news/travellers/{traveller}/stops",
            post(add_stop),
        )
        .route(
            "/campaigns/{campaign}/news/lines/{line}/runs",
            post(add_train_run),
        )
        .route("/campaigns/{campaign}/news/stops/{stop}", post(update_stop))
        .route(
            "/campaigns/{campaign}/news/stops/{stop}/delete",
            post(delete_stop),
        )
        .merge(encounter_routes())
        .merge(loot::routes())
}

#[derive(Template)]
#[template(path = "campaigns.html")]
struct CampaignsPage {
    campaigns: Vec<CampaignEntry>,
}

#[derive(Template)]
#[template(path = "campaign.html")]
struct CampaignPage {
    campaign: Campaign,
    role: Role,
    characters: Vec<ObjectSummary>,
    nscs: Vec<ObjectSummary>,
}

#[derive(Template)]
#[template(path = "object.html")]
struct ObjectPage {
    campaign: Campaign,
    name: String,
    kind: ObjectKind,
    /// Only in the outside view; the sheet shows it among the rows.
    appearance: Option<String>,
    rows: Vec<DataRow>,
    gm: Option<GmPart>,
}

/// What only the GM sees on an object page.
struct GmPart {
    owner: UserId,
    visibility: Visibility,
    notes: String,
    hidden_facts: Vec<String>,
    updated_at: String,
}

/// One line of an object's data, flattened for a table.
#[derive(Debug, Clone, PartialEq)]
struct DataRow {
    depth: usize,
    key: String,
    /// Empty for objects and arrays; their members follow one level deeper.
    value: String,
    /// GM view only: the GM's players do not see this line.
    hidden: bool,
}

#[derive(Template)]
#[template(path = "error.html")]
struct ErrorPage {
    status: u16,
    message: String,
}

/// A [`ServiceError`] or a template failure as an HTML page.
pub struct PageError(ServiceError);

impl From<ServiceError> for PageError {
    fn from(e: ServiceError) -> PageError {
        PageError(e)
    }
}

impl IntoResponse for PageError {
    fn into_response(self) -> Response {
        let status = match &self.0 {
            ServiceError::NotFound => StatusCode::NOT_FOUND,
            ServiceError::Forbidden => StatusCode::FORBIDDEN,
            ServiceError::BadRequest(_) => StatusCode::BAD_REQUEST,
            ServiceError::Internal(e) => {
                eprintln!("rusted-punk-server: {e}");
                StatusCode::INTERNAL_SERVER_ERROR
            }
        };
        let message = match self.0 {
            ServiceError::BadRequest(why) => why,
            _ => status.canonical_reason().unwrap_or("Error").to_string(),
        };
        let page = ErrorPage {
            status: status.as_u16(),
            message,
        };
        (status, render(&page)).into_response()
    }
}

/// Renders a page; a template error becomes a bare 500.
fn render(page: &impl Template) -> Response {
    match page.render() {
        Ok(html) => Html(html).into_response(),
        Err(e) => {
            eprintln!("rusted-punk-server: template error: {e}");
            (StatusCode::INTERNAL_SERVER_ERROR, "internal server error").into_response()
        }
    }
}

type PageResult = Result<Response, PageError>;

async fn home(State(state): State<AppState>) -> PageResult {
    let user = state.user();
    let campaigns = state.with_db(|conn| service::my_campaigns(conn, user))?;
    if let [only] = campaigns.as_slice() {
        return Ok(Redirect::to(&format!("/campaigns/{}", only.id.0)).into_response());
    }
    Ok(render(&CampaignsPage { campaigns }))
}

async fn campaign_page(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
) -> PageResult {
    let user = state.user();
    let page = state.with_db(|conn| {
        let actor = service::actor(conn, user, campaign)?;
        Ok(CampaignPage {
            campaign: service::campaign(conn, &actor)?,
            role: actor.role,
            characters: service::list_objects(conn, &actor, Some(ObjectKind::Character))?,
            nscs: service::list_objects(conn, &actor, Some(ObjectKind::Nsc))?,
        })
    })?;
    Ok(render(&page))
}

async fn object_page(
    State(state): State<AppState>,
    Path((campaign, id)): Path<(CampaignId, ObjectId)>,
) -> PageResult {
    let user = state.user();
    let (campaign, view) = state.with_db(|conn| {
        let actor = service::actor(conn, user, campaign)?;
        Ok((
            service::campaign(conn, &actor)?,
            service::get_object(conn, &actor, id)?,
        ))
    })?;
    Ok(render(&object_page_for(campaign, view)))
}

/// Built from the view alone: whatever the view left out cannot reach the page.
fn object_page_for(campaign: Campaign, view: ObjectView) -> ObjectPage {
    let no_secrets = BTreeSet::new();
    match view {
        ObjectView::Gm(v) => ObjectPage {
            campaign,
            rows: data_rows(&v.data, &v.hidden_facts),
            name: v.name,
            kind: v.kind,
            appearance: None,
            gm: Some(GmPart {
                owner: v.owner_id,
                visibility: v.visibility,
                notes: v.gm_notes,
                hidden_facts: v.hidden_facts.iter().map(|p| p.to_string()).collect(),
                updated_at: v.updated_at,
            }),
        },
        ObjectView::Sheet(v) => ObjectPage {
            campaign,
            rows: data_rows(&v.data, &no_secrets),
            name: v.name,
            kind: v.kind,
            appearance: None,
            gm: None,
        },
        ObjectView::Outside(v) => ObjectPage {
            campaign,
            rows: Vec::new(),
            name: v.name,
            kind: v.kind,
            appearance: Some(v.appearance),
            gm: None,
        },
    }
}

/// Flattens JSON into table rows, depth-first. Array elements are numbered
/// from 1. Rows at or below a hidden fact path are marked `hidden`.
fn data_rows(data: &Value, hidden: &BTreeSet<FactPath>) -> Vec<DataRow> {
    let hidden: BTreeSet<&str> = hidden.iter().map(FactPath::as_str).collect();
    let mut rows = Vec::new();
    add_rows(data, 0, "", false, &hidden, &mut rows);
    rows
}

fn add_rows(
    value: &Value,
    depth: usize,
    pointer: &str,
    parent_hidden: bool,
    hidden: &BTreeSet<&str>,
    rows: &mut Vec<DataRow>,
) {
    let children: Vec<(String, String, &Value)> = match value {
        Value::Object(members) => members
            .iter()
            .map(|(key, child)| (key.clone(), escape_token(key), child))
            .collect(),
        Value::Array(elements) => elements
            .iter()
            .enumerate()
            .map(|(index, child)| ((index + 1).to_string(), index.to_string(), child))
            .collect(),
        _ => return,
    };
    for (label, token, child) in children {
        let child_pointer = format!("{pointer}/{token}");
        let is_hidden = parent_hidden || hidden.contains(child_pointer.as_str());
        rows.push(DataRow {
            depth,
            key: label,
            value: scalar_text(child),
            hidden: is_hidden,
        });
        add_rows(child, depth + 1, &child_pointer, is_hidden, hidden, rows);
    }
}

fn scalar_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(flag) => flag.to_string(),
        Value::Null => "–".to_string(),
        Value::Array(_) | Value::Object(_) => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(depth: usize, key: &str, value: &str, hidden: bool) -> DataRow {
        DataRow {
            depth,
            key: key.to_string(),
            value: value.to_string(),
            hidden,
        }
    }

    #[test]
    fn data_rows_flatten_nested_values_and_mark_hidden_facts() {
        let data = json!({
            "name": "Rex",
            "gun": { "reliability": "UR", "ammo": 6 },
            "tags": ["a", null],
            "a/b": true,
        });
        let hidden = ["/gun", "/a~1b"]
            .iter()
            .map(|p| FactPath::new(*p).unwrap())
            .collect();

        assert_eq!(
            data_rows(&data, &hidden),
            [
                row(0, "a/b", "true", true),
                row(0, "gun", "", true),
                row(1, "ammo", "6", true),
                row(1, "reliability", "UR", true),
                row(0, "name", "Rex", false),
                row(0, "tags", "", false),
                row(1, "1", "a", false),
                row(1, "2", "–", false),
            ]
        );
    }
}

#[derive(Template)]
#[template(path = "news.html")]
struct NewsPage {
    campaign: Campaign,
    month: Month,
    event_count: usize,
    places: Vec<NewsPlaceRow>,
    carriers: Vec<NewsCarrierRow>,
    /// For the parent of a new place.
    place_options: Vec<PlaceOption>,
    lines: Vec<LineView>,
}

/// A train line with its stations in order, and a form for a run along it.
struct LineView {
    id: LineId,
    name: String,
    km_per_day: u32,
    stations: Vec<StationRow>,
}

struct StationRow {
    place: PlaceId,
    name: String,
    /// From the first station of the line.
    km: u32,
    stay_days: u32,
    /// From the station before; none for the first.
    travel_days: Option<u32>,
}

fn line_view(world: &news::World, line: &news::train::Line) -> LineView {
    LineView {
        id: line.id,
        name: line.name.clone(),
        km_per_day: line.km_per_day,
        stations: line
            .stations
            .iter()
            .enumerate()
            .map(|(i, s)| StationRow {
                place: s.place,
                name: world.place_name(s.place).to_string(),
                km: s.km,
                stay_days: s.stay_days,
                travel_days: (i > 0).then(|| line.travel_days(i - 1, i)),
            })
            .collect(),
    }
}

struct NewsPlaceRow {
    id: PlaceId,
    depth: usize,
    name: String,
    attributes: String,
    known: usize,
    /// The places it is connected to, by name.
    connected: String,
}

struct NewsCarrierRow {
    id: CarrierId,
    name: String,
    stops: usize,
    span: Option<String>,
}

#[derive(Template)]
#[template(path = "news_place.html")]
struct NewsPlacePage {
    campaign: Campaign,
    news: news_service::PlaceNews,
    previous: Month,
    next: Month,
    parent: Option<PlaceOption>,
    sub_areas: Vec<PlaceOption>,
    connections: Vec<ConnectionRow>,
    /// Where it may move: every place but itself and its sub-areas.
    parent_options: Vec<PlaceOption>,
    /// What a new connection may lead to: places it is not connected to yet.
    connect_options: Vec<PlaceOption>,
    /// What happened here, in any month, oldest first.
    events: Vec<news::Event>,
    /// What deleting it takes along, for the confirmation.
    delete_warning: String,
    has_sub_areas: bool,
}

/// A connection of the place, with form values (empty: not known).
struct ConnectionRow {
    other: PlaceId,
    name: String,
    delay_months: u32,
    km: String,
    travel_days: String,
}

fn place_options(world: &news::World, keep: impl Fn(&news::Place) -> bool) -> Vec<PlaceOption> {
    world
        .places
        .iter()
        .filter(|p| keep(p))
        .map(|p| PlaceOption {
            id: p.id,
            label: format!("{}{}", "· ".repeat(depth(world, p)), p.name),
        })
        .collect()
}

fn optional_number(n: Option<u32>) -> String {
    n.map_or(String::new(), |n| n.to_string())
}

#[derive(Debug, Deserialize)]
struct MonthParam {
    month: Option<String>,
}

/// The asked month, else the latest one with events, else January 2001.
fn month_or_default(param: &MonthParam, world: &news::World) -> ServiceResult<Month> {
    match param.month.as_deref().map(str::trim) {
        Some(text) if !text.is_empty() => text
            .parse()
            .map_err(|e: news::ParseDateError| ServiceError::BadRequest(e.to_string())),
        _ => Ok(news_service::default_month(world).unwrap_or(Month(2001 * 12))),
    }
}

async fn news_page(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
    Query(param): Query<MonthParam>,
) -> PageResult {
    let user = state.user();
    let page = state.with_db(|conn| {
        let actor = service::actor(conn, user, campaign)?;
        let world = news_service::world(conn, &actor)?;
        let month = month_or_default(&param, &world)?;
        let counts = news::spread::known_counts(&world, month);
        let places = world
            .places
            .iter()
            .map(|p| NewsPlaceRow {
                id: p.id,
                depth: depth(&world, p),
                name: p.name.clone(),
                attributes: p.attributes.clone(),
                known: counts.get(&p.id).copied().unwrap_or(0),
                connected: world
                    .links
                    .iter()
                    .filter_map(|l| l.other_end(p.id))
                    .map(|other| world.place_name(other))
                    .collect::<Vec<_>>()
                    .join(", "),
            })
            .collect();
        let carriers = world
            .carriers
            .iter()
            .map(|c| NewsCarrierRow {
                id: c.id,
                name: c.name.clone(),
                stops: c.stops.len(),
                span: c
                    .stops
                    .first()
                    .zip(c.stops.last())
                    .map(|(first, last)| format!("{} to {}", first.arrive, last.depart)),
            })
            .collect();
        Ok(NewsPage {
            campaign: service::campaign(conn, &actor)?,
            month,
            event_count: world.events.len(),
            place_options: place_options(&world, |_| true),
            lines: news_service::lines(conn, &actor)?
                .iter()
                .map(|line| line_view(&world, line))
                .collect(),
            places,
            carriers,
        })
    })?;
    Ok(render(&page))
}

/// How deep a sub-area sits under its top-level place.
fn depth(world: &news::World, place: &news::Place) -> usize {
    let mut depth = 0;
    let mut parent = place.parent;
    while let Some(id) = parent {
        depth += 1;
        parent = world.place(id).and_then(|p| p.parent);
        if depth > world.places.len() {
            break; // a cycle; the schema does not allow one, but do not hang
        }
    }
    depth
}

async fn news_place_page(
    State(state): State<AppState>,
    Path((campaign, place)): Path<(CampaignId, PlaceId)>,
    Query(param): Query<MonthParam>,
) -> PageResult {
    let user = state.user();
    let page = state.with_db(|conn| {
        let actor = service::actor(conn, user, campaign)?;
        let world = news_service::world(conn, &actor)?;
        let month = month_or_default(&param, &world)?;
        let news = news_service::place_news_in(&world, place, month)?;
        let option = |id: PlaceId| PlaceOption {
            id,
            label: world.place_name(id).to_string(),
        };
        let links: Vec<&news::Link> = world
            .links
            .iter()
            .filter(|l| l.other_end(place).is_some())
            .collect();
        let connections = links
            .iter()
            .filter_map(|l| {
                let other = l.other_end(place)?;
                Some(ConnectionRow {
                    other,
                    name: world.place_name(other).to_string(),
                    delay_months: l.delay_months,
                    km: optional_number(l.km),
                    travel_days: optional_number(l.travel_days),
                })
            })
            .collect();
        let connected = |p: &news::Place| links.iter().any(|l| l.other_end(place) == Some(p.id));
        let used = news_service::place_use(&world, place);
        Ok(NewsPlacePage {
            campaign: service::campaign(conn, &actor)?,
            previous: Month(month.0 - 1),
            next: month.plus(1),
            parent: news.place.parent.map(option),
            sub_areas: world
                .places
                .iter()
                .filter(|p| p.parent == Some(place))
                .map(|p| option(p.id))
                .collect(),
            connections,
            events: world
                .events
                .iter()
                .filter(|e| e.place == place)
                .cloned()
                .collect(),
            parent_options: place_options(&world, |p| !world.is_within(p.id, place)),
            connect_options: place_options(&world, |p| p.id != place && !connected(p)),
            delete_warning: format!(
                "Delete {} with its {} events, {} connections and {} traveller stops?",
                news.place.name, used.events, used.links, used.stops
            ),
            has_sub_areas: used.sub_areas > 0,
            news,
        })
    })?;
    Ok(render(&page))
}

#[derive(Debug, Deserialize)]
struct EventForm {
    month: String,
    text: String,
    /// Empty: the default (5).
    #[serde(default)]
    newsworthiness: String,
}

fn newsworthiness(text: &str) -> ServiceResult<Option<u32>> {
    match text.trim() {
        "" => Ok(None),
        text => text.parse().map(Some).map_err(|_| {
            ServiceError::BadRequest(format!(
                "newsworthiness must be a whole number from 0 up, not {text:?}"
            ))
        }),
    }
}

async fn news_add_event(
    State(state): State<AppState>,
    Path((campaign, place)): Path<(CampaignId, PlaceId)>,
    headers: HeaderMap,
    Form(form): Form<EventForm>,
) -> PageResult {
    if !same_origin(&headers) {
        return Err(ServiceError::Forbidden.into());
    }
    let user = state.user();
    let month: Month = form
        .month
        .trim()
        .parse()
        .map_err(|e: news::ParseDateError| ServiceError::BadRequest(e.to_string()))?;
    let worth = newsworthiness(&form.newsworthiness)?;
    state.with_db(|conn| {
        let actor = service::actor(conn, user, campaign)?;
        let new = news_service::NewEvent {
            place,
            month,
            text: form.text,
            newsworthiness: worth.unwrap_or(news::DEFAULT_NEWSWORTHINESS),
        };
        news_service::add_event(conn, &actor, &new)
    })?;
    Ok(Redirect::to(&format!(
        "/campaigns/{}/news/places/{}?month={month}",
        campaign.0, place
    ))
    .into_response())
}

#[derive(Debug, Deserialize)]
struct EventChangeForm {
    newsworthiness: String,
    /// The month the place page showed, to go back to it.
    #[serde(default)]
    month: String,
}

async fn update_event(
    State(state): State<AppState>,
    Path((campaign, event)): Path<(CampaignId, news::EventId)>,
    headers: HeaderMap,
    Form(form): Form<EventChangeForm>,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        let change =
            news_service::EventChange {
                newsworthiness: Some(newsworthiness(&form.newsworthiness)?.ok_or_else(|| {
                    ServiceError::BadRequest("newsworthiness is empty".to_string())
                })?),
            };
        let event = news_service::update_event(conn, actor, event, &change)?;
        let month = form.month.trim().parse::<Month>().unwrap_or(event.month);
        Ok(format!(
            "{}?month={month}",
            place_url(campaign, event.place)
        ))
    })
}

/// Refuses form posts from other sites (CSRF): browsers send `Origin` with
/// a cross-site POST, and it must name this server's host.
fn same_origin(headers: &HeaderMap) -> bool {
    let header = |name| headers.get(name).and_then(|v| v.to_str().ok());
    match (header(header::ORIGIN), header(header::HOST)) {
        (None, _) => true,
        (Some(origin), Some(host)) => {
            origin
                .strip_prefix("http://")
                .or_else(|| origin.strip_prefix("https://"))
                == Some(host)
        }
        (Some(_), None) => false,
    }
}

#[derive(Template)]
#[template(path = "news_traveller.html")]
struct TravellerPage {
    campaign: Campaign,
    traveller: news::Carrier,
    places: Vec<PlaceOption>,
    /// Where the next stop most likely starts: the day it left the last one.
    next_arrive: String,
}

struct PlaceOption {
    id: PlaceId,
    /// The name, indented by a dot per level for sub-areas.
    label: String,
}

async fn traveller_page(
    State(state): State<AppState>,
    Path((campaign, traveller)): Path<(CampaignId, CarrierId)>,
) -> PageResult {
    let user = state.user();
    let page = state.with_db(|conn| {
        let actor = service::actor(conn, user, campaign)?;
        let world = news_service::world(conn, &actor)?;
        let traveller = world
            .carrier(traveller)
            .cloned()
            .ok_or(ServiceError::NotFound)?;
        let places = place_options(&world, |_| true);
        Ok(TravellerPage {
            campaign: service::campaign(conn, &actor)?,
            next_arrive: traveller
                .stops
                .last()
                .map_or(String::new(), |s| s.depart.to_string()),
            traveller,
            places,
        })
    })?;
    Ok(render(&page))
}

#[derive(Debug, Deserialize)]
struct NameForm {
    name: String,
}

#[derive(Debug, Deserialize)]
struct StopForm {
    place: String,
    arrive: String,
    #[serde(default)]
    depart: String,
}

impl StopForm {
    fn times(&self) -> ServiceResult<news::StopTimes> {
        let bad = |e: &dyn std::fmt::Display| ServiceError::BadRequest(e.to_string());
        let place = self
            .place
            .trim()
            .parse()
            .map_err(|_| ServiceError::BadRequest("choose a place".to_string()))?;
        let arrive: Day = self.arrive.trim().parse().map_err(|e| bad(&e))?;
        let depart = match self.depart.trim() {
            "" => None,
            text => Some(text.parse::<Day>().map_err(|e| bad(&e))?),
        };
        Ok(news::StopTimes {
            place: PlaceId(place),
            arrive,
            depart,
        })
    }
}

fn traveller_url(campaign: CampaignId, traveller: CarrierId) -> String {
    format!("/campaigns/{}/news/travellers/{traveller}", campaign.0)
}

/// Runs a form post as the request's user in `campaign`, refusing posts from
/// other sites, and redirects to where `f` says.
fn form_post(
    state: &AppState,
    headers: &HeaderMap,
    campaign: CampaignId,
    f: impl FnOnce(&rusqlite::Connection, &crate::access::Actor) -> ServiceResult<String>,
) -> PageResult {
    if !same_origin(headers) {
        return Err(ServiceError::Forbidden.into());
    }
    let user = state.user();
    let target = state.with_db(|conn| {
        let actor = service::actor(conn, user, campaign)?;
        f(conn, &actor)
    })?;
    Ok(Redirect::to(&target).into_response())
}

async fn create_traveller(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
    headers: HeaderMap,
    Form(form): Form<NameForm>,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        let carrier = news_service::create_traveller(conn, actor, &form.name)?;
        Ok(traveller_url(campaign, carrier.id))
    })
}

async fn rename_traveller(
    State(state): State<AppState>,
    Path((campaign, traveller)): Path<(CampaignId, CarrierId)>,
    headers: HeaderMap,
    Form(form): Form<NameForm>,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        news_service::rename_traveller(conn, actor, traveller, &form.name)?;
        Ok(traveller_url(campaign, traveller))
    })
}

async fn delete_traveller(
    State(state): State<AppState>,
    Path((campaign, traveller)): Path<(CampaignId, CarrierId)>,
    headers: HeaderMap,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        news_service::delete_traveller(conn, actor, traveller)?;
        Ok(format!("/campaigns/{}/news", campaign.0))
    })
}

async fn add_stop(
    State(state): State<AppState>,
    Path((campaign, traveller)): Path<(CampaignId, CarrierId)>,
    headers: HeaderMap,
    Form(form): Form<StopForm>,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        news_service::add_stop(conn, actor, traveller, &form.times()?)?;
        Ok(traveller_url(campaign, traveller))
    })
}

#[derive(Debug, Deserialize)]
struct TrainForm {
    carrier: String,
    from: String,
    to: String,
    arrive: String,
}

async fn add_train_run(
    State(state): State<AppState>,
    Path((campaign, line)): Path<(CampaignId, LineId)>,
    headers: HeaderMap,
    Form(form): Form<TrainForm>,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        let bad = |e: &dyn std::fmt::Display| ServiceError::BadRequest(e.to_string());
        let station = |text: &str| -> ServiceResult<PlaceId> {
            text.trim()
                .parse()
                .map(PlaceId)
                .map_err(|_| ServiceError::BadRequest("choose both stations".to_string()))
        };
        let arrive: Day = form.arrive.trim().parse().map_err(|e| bad(&e))?;
        let carrier = news_service::add_train_run_at(
            conn,
            actor,
            &form.carrier,
            line,
            station(&form.from)?,
            station(&form.to)?,
            arrive,
        )?;
        Ok(traveller_url(campaign, carrier.id))
    })
}

async fn update_stop(
    State(state): State<AppState>,
    Path((campaign, stop)): Path<(CampaignId, StopId)>,
    headers: HeaderMap,
    Form(form): Form<StopForm>,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        news_service::update_stop(conn, actor, stop, &form.times()?)?;
        let traveller = news_service::traveller_of_stop(conn, actor, stop)?;
        Ok(traveller_url(campaign, traveller))
    })
}

async fn delete_stop(
    State(state): State<AppState>,
    Path((campaign, stop)): Path<(CampaignId, StopId)>,
    headers: HeaderMap,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        let traveller = news_service::traveller_of_stop(conn, actor, stop)?;
        news_service::delete_stop(conn, actor, stop)?;
        Ok(traveller_url(campaign, traveller))
    })
}

#[derive(Debug, Deserialize)]
struct PlaceForm {
    name: String,
    /// A place id, or empty for a top-level place.
    #[serde(default)]
    parent: String,
    #[serde(default)]
    attributes: String,
}

impl PlaceForm {
    fn parent(&self) -> ServiceResult<Option<PlaceId>> {
        match self.parent.trim() {
            "" => Ok(None),
            text => text
                .parse()
                .map(|id| Some(PlaceId(id)))
                .map_err(|_| ServiceError::BadRequest(format!("no place {text:?}"))),
        }
    }
}

fn place_url(campaign: CampaignId, place: PlaceId) -> String {
    format!("/campaigns/{}/news/places/{place}", campaign.0)
}

async fn create_place(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
    headers: HeaderMap,
    Form(form): Form<PlaceForm>,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        let new = news_service::NewPlace {
            parent: form.parent()?,
            name: form.name,
            attributes: form.attributes,
        };
        let place = news_service::create_place(conn, actor, &new)?;
        Ok(place_url(campaign, place.id))
    })
}

async fn update_place(
    State(state): State<AppState>,
    Path((campaign, place)): Path<(CampaignId, PlaceId)>,
    headers: HeaderMap,
    Form(form): Form<PlaceForm>,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        let change = news_service::PlaceChange {
            parent: Some(form.parent()?),
            name: Some(form.name),
            attributes: Some(form.attributes),
        };
        news_service::update_place(conn, actor, place, &change)?;
        Ok(place_url(campaign, place))
    })
}

async fn delete_place(
    State(state): State<AppState>,
    Path((campaign, place)): Path<(CampaignId, PlaceId)>,
    headers: HeaderMap,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        news_service::delete_place(conn, actor, place)?;
        Ok(format!("/campaigns/{}/news", campaign.0))
    })
}

#[derive(Debug, Deserialize)]
struct ConnectionForm {
    other: String,
    #[serde(default)]
    delay_months: String,
    #[serde(default)]
    km: String,
    #[serde(default)]
    travel_days: String,
}

impl ConnectionForm {
    fn link(&self, place: PlaceId) -> ServiceResult<news::Link> {
        let number = |what: &str, text: &str| -> ServiceResult<Option<u32>> {
            match text.trim() {
                "" => Ok(None),
                text => text.parse().map(Some).map_err(|_| {
                    ServiceError::BadRequest(format!("{what} must be a whole number, not {text:?}"))
                }),
            }
        };
        let other = self
            .other
            .trim()
            .parse()
            .map_err(|_| ServiceError::BadRequest("choose a place".to_string()))?;
        Ok(news::Link {
            a: place,
            b: PlaceId(other),
            delay_months: number("delay", &self.delay_months)?.unwrap_or(0),
            km: number("km", &self.km)?,
            travel_days: number("travel days", &self.travel_days)?,
        })
    }
}

async fn set_connection(
    State(state): State<AppState>,
    Path((campaign, place)): Path<(CampaignId, PlaceId)>,
    headers: HeaderMap,
    Form(form): Form<ConnectionForm>,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        let link = form.link(place)?;
        // A place that is not in the campaign is the form's mistake, not a
        // missing page.
        news_service::set_link(conn, actor, &link).map_err(|e| match e {
            ServiceError::NotFound => ServiceError::BadRequest("no such place".to_string()),
            e => e,
        })?;
        Ok(place_url(campaign, place))
    })
}

async fn delete_connection(
    State(state): State<AppState>,
    Path((campaign, place, other)): Path<(CampaignId, PlaceId, PlaceId)>,
    headers: HeaderMap,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        news_service::delete_link(conn, actor, place, other)?;
        Ok(place_url(campaign, place))
    })
}

// --------------------------------------------------------------------------
// Random encounters (#37)
// --------------------------------------------------------------------------

fn encounter_routes() -> Router<AppState> {
    Router::new()
        .route("/campaigns/{campaign}/encounters", get(encounters_page))
        .route(
            "/campaigns/{campaign}/encounters/roll",
            post(roll_encounter),
        )
        .route(
            "/campaigns/{campaign}/encounters/seed",
            post(seed_encounters),
        )
        .route(
            "/campaigns/{campaign}/encounters/tables",
            post(create_encounter_table),
        )
        .route(
            "/campaigns/{campaign}/encounters/tables/{table}",
            get(encounter_table_page).post(update_encounter_table),
        )
        .route(
            "/campaigns/{campaign}/encounters/tables/{table}/delete",
            post(delete_encounter_table),
        )
        .route(
            "/campaigns/{campaign}/encounters/tables/{table}/entries",
            post(add_encounter_entry),
        )
        .route(
            "/campaigns/{campaign}/encounters/entries/{entry}",
            post(update_encounter_entry),
        )
        .route(
            "/campaigns/{campaign}/encounters/entries/{entry}/delete",
            post(delete_encounter_entry),
        )
}

/// The roles of the rules, offered for a rolled NSC (any text is fine).
const ROLES: &[&str] = &[
    "Solo",
    "Rocker",
    "Netrunner",
    "Media",
    "Nomad",
    "Fixer",
    "Cop",
    "Corp",
    "Techie",
    "Medtech",
];

#[derive(Debug, Clone, Default, Deserialize)]
struct RollForm {
    #[serde(default)]
    table: String,
    /// Present (`on`) when the box is ticked.
    nsc: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    role: String,
    #[serde(default)]
    place: String,
    #[serde(default)]
    month: String,
}

impl RollForm {
    fn request(&self) -> ServiceResult<encounter_service::RollRequest> {
        let bad = |why: &str| ServiceError::BadRequest(why.to_string());
        let table = self
            .table
            .trim()
            .parse()
            .map_err(|_| bad("choose a table"))?;
        let place = match self.place.trim() {
            "" => None,
            text => Some(PlaceId(text.parse().map_err(|_| bad("choose a place"))?)),
        };
        let month = match self.month.trim() {
            "" => None,
            text => Some(
                text.parse::<Month>()
                    .map_err(|e| ServiceError::BadRequest(e.to_string()))?,
            ),
        };
        Ok(encounter_service::RollRequest {
            table: TableId(table),
            nsc: self.nsc.as_ref().map(|_| encounter_service::NscRequest {
                name: self.name.clone(),
                role: self.role.clone(),
            }),
            place,
            month,
        })
    }
}

#[derive(Template)]
#[template(path = "encounters.html")]
struct EncountersPage {
    campaign: Campaign,
    tables: Vec<encounters::Table>,
    places: Vec<PlaceOption>,
    roles: &'static [&'static str],
    form: RollForm,
}

#[derive(Template)]
#[template(path = "encounter_roll.html")]
struct EncounterRollPage {
    campaign: Campaign,
    rolled: encounter_service::Rolled,
    news_shown: usize,
    tables: Vec<encounters::Table>,
    places: Vec<PlaceOption>,
    roles: &'static [&'static str],
    form: RollForm,
}

#[derive(Template)]
#[template(path = "encounter_table.html")]
struct EncounterTablePage {
    campaign: Campaign,
    table: encounters::Table,
    rows: Vec<EntryRow>,
}

struct EntryRow {
    entry: encounters::Entry,
    /// The rolls that land on it, "4" or "5–9".
    range: String,
    /// Percent, one decimal.
    chance: String,
}

fn entry_rows(table: &encounters::Table) -> Vec<EntryRow> {
    let total = table.total_weight().max(1);
    let mut upto = 0;
    table
        .entries
        .iter()
        .map(|entry| {
            let first = upto + 1;
            upto += entry.weight;
            EntryRow {
                range: if first == upto {
                    upto.to_string()
                } else {
                    format!("{first}–{upto}")
                },
                chance: format!(
                    "{:.1} %",
                    f64::from(entry.weight) * 100.0 / f64::from(total)
                ),
                entry: entry.clone(),
            }
        })
        .collect()
}

fn encounters_url(campaign: CampaignId) -> String {
    format!("/campaigns/{}/encounters", campaign.0)
}

fn encounter_table_url(campaign: CampaignId, table: TableId) -> String {
    format!("/campaigns/{}/encounters/tables/{table}", campaign.0)
}

async fn encounters_page(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
) -> PageResult {
    let user = state.user();
    let page = state.with_db(|conn| {
        let actor = service::actor(conn, user, campaign)?;
        let tables = encounter_service::tables(conn, &actor)?;
        let world = news_service::world(conn, &actor)?;
        Ok(EncountersPage {
            campaign: service::campaign(conn, &actor)?,
            form: RollForm {
                table: tables.first().map_or(String::new(), |t| t.id.to_string()),
                name: encounter_service::DEFAULT_NSC_NAME.to_string(),
                ..RollForm::default()
            },
            tables,
            places: place_options(&world, |_| true),
            roles: ROLES,
        })
    })?;
    Ok(render(&page))
}

/// Shows the result instead of redirecting: a roll is not stored (only its
/// NSC, if asked for), so there is no page to redirect to.
async fn roll_encounter(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
    headers: HeaderMap,
    Form(form): Form<RollForm>,
) -> PageResult {
    if !same_origin(&headers) {
        return Err(ServiceError::Forbidden.into());
    }
    let user = state.user();
    let page = state.with_db(|conn| {
        let actor = service::actor(conn, user, campaign)?;
        let request = form.request()?;
        let rolled =
            encounter_service::roll(conn, &actor, &request, &mut rusted_punk::RandomRoller)?;
        let world = news_service::world(conn, &actor)?;
        Ok(EncounterRollPage {
            campaign: service::campaign(conn, &actor)?,
            rolled,
            news_shown: encounter_service::NEWS_SHOWN,
            tables: encounter_service::tables(conn, &actor)?,
            places: place_options(&world, |_| true),
            roles: ROLES,
            form,
        })
    })?;
    Ok(render(&page))
}

async fn seed_encounters(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
    headers: HeaderMap,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        encounter_service::seed(conn, actor, None)?;
        Ok(encounters_url(campaign))
    })
}

async fn encounter_table_page(
    State(state): State<AppState>,
    Path((campaign, table)): Path<(CampaignId, TableId)>,
) -> PageResult {
    let user = state.user();
    let page = state.with_db(|conn| {
        let actor = service::actor(conn, user, campaign)?;
        let table = encounter_service::table(conn, &actor, table)?;
        Ok(EncounterTablePage {
            campaign: service::campaign(conn, &actor)?,
            rows: entry_rows(&table),
            table,
        })
    })?;
    Ok(render(&page))
}

#[derive(Debug, Deserialize)]
struct TableForm {
    name: String,
    #[serde(default)]
    description: String,
}

async fn create_encounter_table(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
    headers: HeaderMap,
    Form(form): Form<TableForm>,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        let new = encounter_service::NewTable {
            name: form.name,
            description: form.description,
        };
        let table = encounter_service::create_table(conn, actor, &new)?;
        Ok(encounter_table_url(campaign, table.id))
    })
}

async fn update_encounter_table(
    State(state): State<AppState>,
    Path((campaign, table)): Path<(CampaignId, TableId)>,
    headers: HeaderMap,
    Form(form): Form<TableForm>,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        let change = encounter_service::TableChange {
            name: Some(form.name),
            description: Some(form.description),
        };
        encounter_service::update_table(conn, actor, table, &change)?;
        Ok(encounter_table_url(campaign, table))
    })
}

async fn delete_encounter_table(
    State(state): State<AppState>,
    Path((campaign, table)): Path<(CampaignId, TableId)>,
    headers: HeaderMap,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        encounter_service::delete_table(conn, actor, table)?;
        Ok(encounters_url(campaign))
    })
}

#[derive(Debug, Deserialize)]
struct EntryForm {
    text: String,
    weight: String,
}

impl EntryForm {
    fn weight(&self) -> ServiceResult<u32> {
        self.weight
            .trim()
            .parse()
            .map_err(|_| ServiceError::BadRequest("the weight is a whole number".to_string()))
    }
}

async fn add_encounter_entry(
    State(state): State<AppState>,
    Path((campaign, table)): Path<(CampaignId, TableId)>,
    headers: HeaderMap,
    Form(form): Form<EntryForm>,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        let new = encounter_service::NewEntry {
            weight: Some(form.weight()?),
            text: form.text,
        };
        encounter_service::add_entry(conn, actor, table, &new)?;
        Ok(encounter_table_url(campaign, table))
    })
}

async fn update_encounter_entry(
    State(state): State<AppState>,
    Path((campaign, entry)): Path<(CampaignId, EntryId)>,
    headers: HeaderMap,
    Form(form): Form<EntryForm>,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        let change = encounter_service::EntryChange {
            weight: Some(form.weight()?),
            text: Some(form.text),
        };
        let entry = encounter_service::update_entry(conn, actor, entry, &change)?;
        Ok(encounter_table_url(campaign, entry.table))
    })
}

async fn delete_encounter_entry(
    State(state): State<AppState>,
    Path((campaign, entry)): Path<(CampaignId, EntryId)>,
    headers: HeaderMap,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        let table = encounter_service::entry(conn, actor, entry)?.table;
        encounter_service::delete_entry(conn, actor, entry)?;
        Ok(encounter_table_url(campaign, table))
    })
}
