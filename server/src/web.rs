//! The HTML front door (#47 S5): pages rendered on the server with askama
//! templates (`server/templates/`), htmx from a CDN script tag. Same service
//! layer as the JSON API.
//!
//! - `GET /`: the user's campaigns (straight to the campaign if there is one).
//! - `GET /campaigns/{campaign}`: its characters and NSCs.
//! - `GET /campaigns/{campaign}/objects/{id}`: one object.

use crate::app::AppState;
use crate::model::{
    Campaign, CampaignId, FactPath, ObjectId, ObjectKind, Role, UserId, Visibility,
};
use crate::service::{self, CampaignEntry, ObjectSummary, ServiceError};
use crate::view::{escape_token, ObjectView};
use askama::Template;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::Router;
use serde_json::Value;
use std::collections::BTreeSet;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/", get(home))
        .route("/campaigns/{campaign}", get(campaign_page))
        .route("/campaigns/{campaign}/objects/{id}", get(object_page))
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
            ServiceError::Internal(e) => {
                eprintln!("rusted-punk-server: {e}");
                StatusCode::INTERNAL_SERVER_ERROR
            }
        };
        let page = ErrorPage {
            status: status.as_u16(),
            message: status.canonical_reason().unwrap_or("Error").to_string(),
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
