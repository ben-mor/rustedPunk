//! Loot pages (#38, GM only): the roll form, categories with their items and
//! place types with their category weights, all editable.

use super::{form_post, render, same_origin, PageResult};
use crate::app::AppState;
use crate::loot::{self, service as loot_service, CategoryId, CategoryWeight, ItemId, PlaceTypeId};
use crate::model::{Campaign, CampaignId};
use crate::service::{self, ServiceError, ServiceResult};
use askama::Template;
use axum::extract::{Form, Path, State};
use axum::http::HeaderMap;
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/campaigns/{campaign}/loot", get(loot_page))
        .route("/campaigns/{campaign}/loot/roll", post(roll_loot))
        .route("/campaigns/{campaign}/loot/seed", post(seed_loot))
        .route(
            "/campaigns/{campaign}/loot/categories",
            post(create_category),
        )
        .route(
            "/campaigns/{campaign}/loot/categories/{category}",
            get(category_page).post(rename_category),
        )
        .route(
            "/campaigns/{campaign}/loot/categories/{category}/delete",
            post(delete_category),
        )
        .route(
            "/campaigns/{campaign}/loot/categories/{category}/items",
            post(add_item),
        )
        .route("/campaigns/{campaign}/loot/items/{item}", post(update_item))
        .route(
            "/campaigns/{campaign}/loot/items/{item}/delete",
            post(delete_item),
        )
        .route(
            "/campaigns/{campaign}/loot/place-types",
            post(create_place_type),
        )
        .route(
            "/campaigns/{campaign}/loot/place-types/{place_type}",
            get(place_type_page).post(update_place_type),
        )
        .route(
            "/campaigns/{campaign}/loot/place-types/{place_type}/delete",
            post(delete_place_type),
        )
}

fn bad(why: &str) -> ServiceError {
    ServiceError::BadRequest(why.to_string())
}

fn loot_url(campaign: CampaignId) -> String {
    format!("/campaigns/{}/loot", campaign.0)
}

fn category_url(campaign: CampaignId, category: CategoryId) -> String {
    format!("/campaigns/{}/loot/categories/{category}", campaign.0)
}

fn place_type_url(campaign: CampaignId, place_type: PlaceTypeId) -> String {
    format!("/campaigns/{}/loot/place-types/{place_type}", campaign.0)
}

/// Percent, one decimal.
fn percent(part: u32, total: u32) -> String {
    format!("{:.1} %", f64::from(part) * 100.0 / f64::from(total.max(1)))
}

#[derive(Debug, Clone, Deserialize)]
struct RollForm {
    /// Empty: anywhere (all items by their own weights).
    #[serde(default)]
    place_type: String,
    #[serde(default)]
    count: String,
}

impl Default for RollForm {
    fn default() -> Self {
        RollForm {
            place_type: String::new(),
            count: loot_service::DEFAULT_COUNT.to_string(),
        }
    }
}

impl RollForm {
    fn request(&self) -> ServiceResult<loot_service::RollRequest> {
        let place_type = match self.place_type.trim() {
            "" => None,
            text => Some(PlaceTypeId(
                text.parse().map_err(|_| bad("choose a place type"))?,
            )),
        };
        let count = match self.count.trim() {
            "" => None,
            text => Some(
                text.parse()
                    .map_err(|_| bad("the number of items is a whole number"))?,
            ),
        };
        Ok(loot_service::RollRequest { place_type, count })
    }
}

/// A place type as the overview lists it.
struct PlaceTypeRow {
    place_type: loot::PlaceType,
    /// "Books 60 %, Things 15 %, ..." by weight, highest first.
    shares: String,
}

fn place_type_rows(
    place_types: Vec<loot::PlaceType>,
    categories: &[loot::Category],
) -> Vec<PlaceTypeRow> {
    place_types
        .into_iter()
        .map(|place_type| {
            let total: u32 = place_type.weights.iter().map(|w| w.weight).sum();
            let mut weights = place_type.weights.clone();
            weights.sort_by(|a, b| b.weight.cmp(&a.weight));
            let shares = weights
                .iter()
                .filter_map(|w| {
                    let category = categories.iter().find(|c| c.id == w.category)?;
                    Some(format!(
                        "{} {}",
                        category.name,
                        percent(w.weight, total).replace(".0 %", " %")
                    ))
                })
                .collect::<Vec<_>>()
                .join(", ");
            PlaceTypeRow { place_type, shares }
        })
        .collect()
}

#[derive(Template)]
#[template(path = "loot.html")]
struct LootPage {
    campaign: Campaign,
    categories: Vec<loot::Category>,
    place_types: Vec<PlaceTypeRow>,
    form: RollForm,
}

#[derive(Template)]
#[template(path = "loot_roll.html")]
struct LootRollPage {
    campaign: Campaign,
    rolled: loot_service::Rolled,
    place_types: Vec<PlaceTypeRow>,
    form: RollForm,
}

async fn loot_page(State(state): State<AppState>, Path(campaign): Path<CampaignId>) -> PageResult {
    let user = state.user();
    let page = state.with_db(|conn| {
        let actor = service::actor(conn, user, campaign)?;
        let categories = loot_service::categories(conn, &actor)?;
        let place_types = loot_service::place_types(conn, &actor)?;
        Ok(LootPage {
            campaign: service::campaign(conn, &actor)?,
            place_types: place_type_rows(place_types, &categories),
            categories,
            form: RollForm::default(),
        })
    })?;
    Ok(render(&page))
}

/// Shows the result instead of redirecting: a roll is not stored.
async fn roll_loot(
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
        let rolled = loot_service::roll(
            conn,
            &actor,
            &form.request()?,
            &mut rusted_punk::RandomRoller,
        )?;
        let categories = loot_service::categories(conn, &actor)?;
        let place_types = loot_service::place_types(conn, &actor)?;
        Ok(LootRollPage {
            campaign: service::campaign(conn, &actor)?,
            rolled,
            place_types: place_type_rows(place_types, &categories),
            form,
        })
    })?;
    Ok(render(&page))
}

async fn seed_loot(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
    headers: HeaderMap,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        loot_service::seed(conn, actor, None)?;
        Ok(loot_url(campaign))
    })
}

#[derive(Template)]
#[template(path = "loot_category.html")]
struct CategoryPage {
    campaign: Campaign,
    category: loot::Category,
    /// Every category, to move an item.
    categories: Vec<loot::Category>,
    rows: Vec<ItemRow>,
}

struct ItemRow {
    item: loot::Item,
    /// Within the category.
    chance: String,
}

async fn category_page(
    State(state): State<AppState>,
    Path((campaign, category)): Path<(CampaignId, CategoryId)>,
) -> PageResult {
    let user = state.user();
    let page = state.with_db(|conn| {
        let actor = service::actor(conn, user, campaign)?;
        let category = loot_service::category(conn, &actor, category)?;
        let total = category.total_weight();
        Ok(CategoryPage {
            campaign: service::campaign(conn, &actor)?,
            rows: category
                .items
                .iter()
                .map(|item| ItemRow {
                    chance: percent(item.weight, total),
                    item: item.clone(),
                })
                .collect(),
            category,
            categories: loot_service::categories(conn, &actor)?,
        })
    })?;
    Ok(render(&page))
}

#[derive(Debug, Deserialize)]
struct NameForm {
    name: String,
}

async fn create_category(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
    headers: HeaderMap,
    Form(form): Form<NameForm>,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        let new = loot_service::NewCategory { name: form.name };
        let category = loot_service::create_category(conn, actor, &new)?;
        Ok(category_url(campaign, category.id))
    })
}

async fn rename_category(
    State(state): State<AppState>,
    Path((campaign, category)): Path<(CampaignId, CategoryId)>,
    headers: HeaderMap,
    Form(form): Form<NameForm>,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        let change = loot_service::CategoryChange { name: form.name };
        loot_service::rename_category(conn, actor, category, &change)?;
        Ok(category_url(campaign, category))
    })
}

async fn delete_category(
    State(state): State<AppState>,
    Path((campaign, category)): Path<(CampaignId, CategoryId)>,
    headers: HeaderMap,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        loot_service::delete_category(conn, actor, category)?;
        Ok(loot_url(campaign))
    })
}

#[derive(Debug, Deserialize)]
struct ItemForm {
    text: String,
    weight: String,
    /// Only when editing: the category to move it to.
    category: Option<String>,
}

impl ItemForm {
    fn weight(&self) -> ServiceResult<u32> {
        self.weight
            .trim()
            .parse()
            .map_err(|_| bad("the weight is a whole number"))
    }

    fn category(&self) -> ServiceResult<Option<CategoryId>> {
        match self.category.as_deref().map(str::trim) {
            None | Some("") => Ok(None),
            Some(text) => Ok(Some(CategoryId(
                text.parse().map_err(|_| bad("choose a category"))?,
            ))),
        }
    }
}

async fn add_item(
    State(state): State<AppState>,
    Path((campaign, category)): Path<(CampaignId, CategoryId)>,
    headers: HeaderMap,
    Form(form): Form<ItemForm>,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        let new = loot_service::NewItem {
            weight: Some(form.weight()?),
            text: form.text,
        };
        loot_service::add_item(conn, actor, category, &new)?;
        Ok(category_url(campaign, category))
    })
}

/// Back to the category the item was in, also when it moved.
async fn update_item(
    State(state): State<AppState>,
    Path((campaign, item)): Path<(CampaignId, ItemId)>,
    headers: HeaderMap,
    Form(form): Form<ItemForm>,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        let was_in = loot_service::item(conn, actor, item)?.category;
        let change = loot_service::ItemChange {
            weight: Some(form.weight()?),
            category: form.category()?,
            text: Some(form.text),
        };
        loot_service::update_item(conn, actor, item, &change)?;
        Ok(category_url(campaign, was_in))
    })
}

async fn delete_item(
    State(state): State<AppState>,
    Path((campaign, item)): Path<(CampaignId, ItemId)>,
    headers: HeaderMap,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        let category = loot_service::item(conn, actor, item)?.category;
        loot_service::delete_item(conn, actor, item)?;
        Ok(category_url(campaign, category))
    })
}

#[derive(Template)]
#[template(path = "loot_place_type.html")]
struct PlaceTypePage {
    campaign: Campaign,
    place_type: loot::PlaceType,
    rows: Vec<WeightRow>,
}

struct WeightRow {
    category: loot::Category,
    /// 0 if the category is never found here.
    weight: u32,
    /// Its share among the place type's categories.
    chance: String,
}

async fn place_type_page(
    State(state): State<AppState>,
    Path((campaign, place_type)): Path<(CampaignId, PlaceTypeId)>,
) -> PageResult {
    let user = state.user();
    let page = state.with_db(|conn| {
        let actor = service::actor(conn, user, campaign)?;
        let place_type = loot_service::place_type(conn, &actor, place_type)?;
        let total: u32 = place_type.weights.iter().map(|w| w.weight).sum();
        let rows = loot_service::categories(conn, &actor)?
            .into_iter()
            .map(|category| {
                let weight = place_type.weight_of(category.id);
                WeightRow {
                    chance: if weight == 0 {
                        "never".to_string()
                    } else {
                        percent(weight, total)
                    },
                    weight,
                    category,
                }
            })
            .collect();
        Ok(PlaceTypePage {
            campaign: service::campaign(conn, &actor)?,
            place_type,
            rows,
        })
    })?;
    Ok(render(&page))
}

/// `name`, `description` and `weight_{category}` per category; a form is
/// a list of pairs because the weight fields depend on the categories.
fn place_type_change(fields: &[(String, String)]) -> ServiceResult<loot_service::PlaceTypeChange> {
    let mut change = loot_service::PlaceTypeChange::default();
    let mut weights = Vec::new();
    for (key, value) in fields {
        match key.as_str() {
            "name" => change.name = Some(value.clone()),
            "description" => change.description = Some(value.clone()),
            _ => {
                let Some(id) = key.strip_prefix("weight_") else {
                    continue;
                };
                let category = CategoryId(id.parse().map_err(|_| bad("unknown field"))?);
                let weight = match value.trim() {
                    "" => 0,
                    text => text
                        .parse()
                        .map_err(|_| bad("a weight is a whole number, 0 for never"))?,
                };
                weights.push(CategoryWeight { category, weight });
            }
        }
    }
    if !weights.is_empty() {
        change.weights = Some(weights);
    }
    Ok(change)
}

async fn create_place_type(
    State(state): State<AppState>,
    Path(campaign): Path<CampaignId>,
    headers: HeaderMap,
    Form(fields): Form<Vec<(String, String)>>,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        let change = place_type_change(&fields)?;
        let new = loot_service::NewPlaceType {
            name: change.name.unwrap_or_default(),
            description: change.description.unwrap_or_default(),
            weights: change.weights.unwrap_or_default(),
        };
        let place_type = loot_service::create_place_type(conn, actor, &new)?;
        Ok(place_type_url(campaign, place_type.id))
    })
}

async fn update_place_type(
    State(state): State<AppState>,
    Path((campaign, place_type)): Path<(CampaignId, PlaceTypeId)>,
    headers: HeaderMap,
    Form(fields): Form<Vec<(String, String)>>,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        let change = place_type_change(&fields)?;
        loot_service::update_place_type(conn, actor, place_type, &change)?;
        Ok(place_type_url(campaign, place_type))
    })
}

async fn delete_place_type(
    State(state): State<AppState>,
    Path((campaign, place_type)): Path<(CampaignId, PlaceTypeId)>,
    headers: HeaderMap,
) -> PageResult {
    form_post(&state, &headers, campaign, |conn, actor| {
        loot_service::delete_place_type(conn, actor, place_type)?;
        Ok(loot_url(campaign))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(fields: &[(&str, &str)]) -> Vec<(String, String)> {
        fields
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn the_place_type_form_reads_weights_per_category_and_empty_as_never() {
        let change = place_type_change(&pairs(&[
            ("name", "Library"),
            ("description", "stacks"),
            ("weight_3", "20"),
            ("weight_4", ""),
        ]))
        .unwrap();
        assert_eq!(change.name.as_deref(), Some("Library"));
        assert_eq!(
            change.weights.unwrap(),
            [
                CategoryWeight {
                    category: CategoryId(3),
                    weight: 20
                },
                CategoryWeight {
                    category: CategoryId(4),
                    weight: 0
                }
            ]
        );
        assert!(place_type_change(&pairs(&[("weight_3", "lots")])).is_err());
        assert!(place_type_change(&pairs(&[("weight_x", "1")])).is_err());
    }
}
