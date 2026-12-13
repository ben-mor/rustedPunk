//! The loot part of the service layer, used by both front doors and the
//! command line. Loot lists are session prep, the GM's: every function
//! checks `PrepareSession`.

use super::seed::{self, SeedReport};
use super::{
    find_one, store, Category, CategoryId, CategoryWeight, Found, Item, ItemId, PlaceType,
    PlaceTypeId,
};
use crate::access::{authorize, Action, Actor, Resource};
use crate::repo::RepoError;
use crate::service::{ServiceError, ServiceResult};
use rusqlite::Connection;
use rusted_punk::DieRoller;
use serde::{Deserialize, Serialize};

fn allowed(actor: &Actor) -> ServiceResult<()> {
    authorize(
        actor,
        Action::PrepareSession,
        Resource::Campaign(actor.campaign),
    )
    .map_err(|_| ServiceError::Forbidden)
}

fn bad(why: impl Into<String>) -> ServiceError {
    ServiceError::BadRequest(why.into())
}

/// Every category of the campaign by name, with its items.
pub fn categories(conn: &Connection, actor: &Actor) -> ServiceResult<Vec<Category>> {
    allowed(actor)?;
    Ok(store::list_categories(conn, actor.campaign)?)
}

pub fn category(conn: &Connection, actor: &Actor, id: CategoryId) -> ServiceResult<Category> {
    categories(conn, actor)?
        .into_iter()
        .find(|c| c.id == id)
        .ok_or(ServiceError::NotFound)
}

/// A category by its number or its name (ignoring case), for the command
/// line.
pub fn find_category(conn: &Connection, actor: &Actor, text: &str) -> ServiceResult<Category> {
    let all = categories(conn, actor)?;
    if let Ok(id) = text.trim().parse() {
        if let Some(found) = all.iter().find(|c| c.id == CategoryId(id)) {
            return Ok(found.clone());
        }
    }
    super::find_category(&all, text)
        .cloned()
        .ok_or_else(|| bad(format!("no loot category {:?}", text.trim())))
}

/// Names are unique in a campaign ignoring case, because items and seed
/// files name categories, and cannot hold braces.
fn check_name<'a>(
    names: impl IntoIterator<Item = (i64, &'a str)>,
    kind: &str,
    name: &str,
    except: Option<i64>,
) -> ServiceResult<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(bad(format!("the {kind} needs a name")));
    }
    if name.contains(['{', '}']) {
        return Err(bad(format!("a {kind} name cannot contain braces")));
    }
    let lower = name.to_lowercase();
    match names
        .into_iter()
        .find(|(_, other)| other.to_lowercase() == lower)
    {
        Some((id, other)) if Some(id) != except => {
            Err(bad(format!("there is already a {kind} {other:?}")))
        }
        _ => Ok(name.to_string()),
    }
}

fn category_names(all: &[Category]) -> impl Iterator<Item = (i64, &str)> {
    all.iter().map(|c| (c.id.0, c.name.as_str()))
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct NewCategory {
    pub name: String,
}

pub fn create_category(
    conn: &Connection,
    actor: &Actor,
    new: &NewCategory,
) -> ServiceResult<Category> {
    let all = categories(conn, actor)?;
    let name = check_name(category_names(&all), "category", &new.name, None)?;
    Ok(store::create_category(conn, actor.campaign, &name)?)
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct CategoryChange {
    pub name: String,
}

pub fn rename_category(
    conn: &Connection,
    actor: &Actor,
    id: CategoryId,
    change: &CategoryChange,
) -> ServiceResult<Category> {
    let all = categories(conn, actor)?;
    let mut category = all
        .iter()
        .find(|c| c.id == id)
        .cloned()
        .ok_or(ServiceError::NotFound)?;
    category.name = check_name(category_names(&all), "category", &change.name, Some(id.0))?;
    store::rename_category(conn, actor.campaign, id, &category.name)?;
    Ok(category)
}

/// Deletes the category with its items; place types lose its weight.
pub fn delete_category(conn: &Connection, actor: &Actor, id: CategoryId) -> ServiceResult<()> {
    allowed(actor)?;
    Ok(store::delete_category(conn, actor.campaign, id)?)
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct NewItem {
    pub text: String,
    /// 1 if left out.
    pub weight: Option<u32>,
}

fn check_item(text: &str, weight: u32) -> ServiceResult<String> {
    if text.trim().is_empty() {
        return Err(bad("the item needs a text"));
    }
    if weight == 0 {
        return Err(bad("the weight must be at least 1"));
    }
    Ok(text.trim().to_string())
}

pub fn add_item(
    conn: &Connection,
    actor: &Actor,
    category: CategoryId,
    new: &NewItem,
) -> ServiceResult<Item> {
    let category = self::category(conn, actor, category)?;
    let weight = new.weight.unwrap_or(1);
    let text = check_item(&new.text, weight)?;
    Ok(store::add_item(
        conn,
        actor.campaign,
        category.id,
        &text,
        weight,
    )?)
}

pub fn item(conn: &Connection, actor: &Actor, id: ItemId) -> ServiceResult<Item> {
    allowed(actor)?;
    Ok(store::get_item(conn, actor.campaign, id)?)
}

/// What is left out stays as it was.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ItemChange {
    pub text: Option<String>,
    pub weight: Option<u32>,
    /// Moves the item to the end of that category.
    pub category: Option<CategoryId>,
}

pub fn update_item(
    conn: &Connection,
    actor: &Actor,
    id: ItemId,
    change: &ItemChange,
) -> ServiceResult<Item> {
    let mut item = self::item(conn, actor, id)?;
    item.weight = change.weight.unwrap_or(item.weight);
    item.text = check_item(change.text.as_deref().unwrap_or(&item.text), item.weight)?;
    if let Some(category) = change.category {
        item.category = self::category(conn, actor, category)
            .map_err(|_| bad("no such category"))?
            .id;
    }
    store::update_item(conn, actor.campaign, &item)?;
    Ok(item)
}

pub fn delete_item(conn: &Connection, actor: &Actor, id: ItemId) -> ServiceResult<()> {
    allowed(actor)?;
    Ok(store::delete_item(conn, actor.campaign, id)?)
}

/// Every place type of the campaign by name, with its category weights.
pub fn place_types(conn: &Connection, actor: &Actor) -> ServiceResult<Vec<PlaceType>> {
    allowed(actor)?;
    Ok(store::list_place_types(conn, actor.campaign)?)
}

pub fn place_type(conn: &Connection, actor: &Actor, id: PlaceTypeId) -> ServiceResult<PlaceType> {
    place_types(conn, actor)?
        .into_iter()
        .find(|p| p.id == id)
        .ok_or(ServiceError::NotFound)
}

/// A place type by its number or its name (ignoring case), for the command
/// line.
pub fn find_place_type(conn: &Connection, actor: &Actor, text: &str) -> ServiceResult<PlaceType> {
    let all = place_types(conn, actor)?;
    if let Ok(id) = text.trim().parse() {
        if let Some(found) = all.iter().find(|p| p.id == PlaceTypeId(id)) {
            return Ok(found.clone());
        }
    }
    super::find_place_type(&all, text)
        .cloned()
        .ok_or_else(|| bad(format!("no place type {:?}", text.trim())))
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct NewPlaceType {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Left out: none yet, so nothing is found there until weights are set.
    #[serde(default)]
    pub weights: Vec<CategoryWeight>,
}

pub fn create_place_type(
    conn: &Connection,
    actor: &Actor,
    new: &NewPlaceType,
) -> ServiceResult<PlaceType> {
    let all = place_types(conn, actor)?;
    let names = all.iter().map(|p| (p.id.0, p.name.as_str()));
    let name = check_name(names, "place type", &new.name, None)?;
    let weights = check_weights(conn, actor, &new.weights)?;
    let tx = conn.unchecked_transaction().map_err(RepoError::from)?;
    let created = store::create_place_type(&tx, actor.campaign, &name, new.description.trim())?;
    let place_type = PlaceType { weights, ..created };
    store::update_place_type(&tx, actor.campaign, &place_type)?;
    tx.commit().map_err(RepoError::from)?;
    Ok(place_type)
}

/// Weights of 0 are dropped (never found there); every category must be the
/// campaign's and appear once.
fn check_weights(
    conn: &Connection,
    actor: &Actor,
    weights: &[CategoryWeight],
) -> ServiceResult<Vec<CategoryWeight>> {
    let all = categories(conn, actor)?;
    let mut kept: Vec<CategoryWeight> = Vec::new();
    for w in weights.iter().filter(|w| w.weight > 0) {
        if !all.iter().any(|c| c.id == w.category) {
            return Err(bad(format!("no loot category {}", w.category)));
        }
        if kept.iter().any(|k| k.category == w.category) {
            return Err(bad(format!("category {} is weighted twice", w.category)));
        }
        kept.push(*w);
    }
    Ok(kept)
}

/// What is left out stays as it was; `weights` replaces all weights.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct PlaceTypeChange {
    pub name: Option<String>,
    pub description: Option<String>,
    pub weights: Option<Vec<CategoryWeight>>,
}

pub fn update_place_type(
    conn: &Connection,
    actor: &Actor,
    id: PlaceTypeId,
    change: &PlaceTypeChange,
) -> ServiceResult<PlaceType> {
    let all = place_types(conn, actor)?;
    let mut place_type = all
        .iter()
        .find(|p| p.id == id)
        .cloned()
        .ok_or(ServiceError::NotFound)?;
    if let Some(name) = &change.name {
        let names = all.iter().map(|p| (p.id.0, p.name.as_str()));
        place_type.name = check_name(names, "place type", name, Some(id.0))?;
    }
    if let Some(description) = &change.description {
        place_type.description = description.trim().to_string();
    }
    if let Some(weights) = &change.weights {
        place_type.weights = check_weights(conn, actor, weights)?;
    }
    let tx = conn.unchecked_transaction().map_err(RepoError::from)?;
    store::update_place_type(&tx, actor.campaign, &place_type)?;
    tx.commit().map_err(RepoError::from)?;
    self::place_type(conn, actor, id)
}

pub fn delete_place_type(conn: &Connection, actor: &Actor, id: PlaceTypeId) -> ServiceResult<()> {
    allowed(actor)?;
    Ok(store::delete_place_type(conn, actor.campaign, id)?)
}

/// Loads the categories and place types of a seed file (`None`: the starter
/// list) that the campaign does not have yet; those it has are left alone.
pub fn seed(conn: &Connection, actor: &Actor, file: Option<&str>) -> ServiceResult<SeedReport> {
    allowed(actor)?;
    let file = seed::parse(file.unwrap_or(seed::STARTER)).map_err(bad)?;
    seed::apply(conn, actor.campaign, &file)?.map_err(bad)
}

/// How many items a roll shows if the request does not say.
pub const DEFAULT_COUNT: u32 = 5;
/// The most items one roll may ask for.
pub const MAX_COUNT: u32 = 100;

#[derive(Debug, Clone, Default, Deserialize)]
pub struct RollRequest {
    /// Left out: over all items by their own weights.
    #[serde(default)]
    pub place_type: Option<PlaceTypeId>,
    /// [`DEFAULT_COUNT`] if left out; 1..=[`MAX_COUNT`].
    #[serde(default)]
    pub count: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Rolled {
    pub place_type: Option<PlaceTypeId>,
    pub place_type_name: Option<String>,
    /// Each rolled on its own, so the same item may come up twice.
    pub items: Vec<Found>,
}

/// Rolls `count` items, each on its own.
pub fn roll(
    conn: &Connection,
    actor: &Actor,
    request: &RollRequest,
    roller: &mut dyn DieRoller,
) -> ServiceResult<Rolled> {
    let count = request.count.unwrap_or(DEFAULT_COUNT);
    if !(1..=MAX_COUNT).contains(&count) {
        return Err(bad(format!("roll 1 to {MAX_COUNT} items")));
    }
    let categories = categories(conn, actor)?;
    let place_type = match request.place_type {
        Some(id) => Some(place_type(conn, actor, id)?),
        None => None,
    };
    let items = (0..count)
        .map(|_| find_one(&categories, place_type.as_ref(), roller))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| match &place_type {
            Some(p) => bad(format!(
                "nothing to find at {:?}: give it weights for categories with items",
                p.name
            )),
            None => bad("there are no loot items yet"),
        })?;
    Ok(Rolled {
        place_type: place_type.as_ref().map(|p| p.id),
        place_type_name: place_type.map(|p| p.name),
        items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Role;
    use crate::{db, repo};
    use rusted_punk::SequenceRoller;

    fn setup() -> (Connection, Actor, Actor) {
        let conn = db::open_in_memory().unwrap();
        let campaign = repo::create_campaign(&conn, "Test").unwrap().id;
        let gm = repo::create_user(&conn, "gm").unwrap().id;
        let player = repo::create_user(&conn, "player").unwrap().id;
        repo::set_membership(&conn, gm, campaign, Role::Gm).unwrap();
        repo::set_membership(&conn, player, campaign, Role::Player).unwrap();
        let gm = crate::service::actor(&conn, gm, campaign).unwrap();
        let player = crate::service::actor(&conn, player, campaign).unwrap();
        (conn, gm, player)
    }

    #[test]
    fn players_get_nothing_of_the_loot_lists() {
        let (conn, _, player) = setup();
        let forbidden = |r: ServiceResult<_>| matches!(r, Err(ServiceError::Forbidden));
        assert!(forbidden(categories(&conn, &player).map(|_| ())));
        assert!(forbidden(place_types(&conn, &player).map(|_| ())));
        assert!(forbidden(seed(&conn, &player, None).map(|_| ())));
        assert!(forbidden(
            roll(
                &conn,
                &player,
                &RollRequest::default(),
                &mut SequenceRoller::new(vec![1])
            )
            .map(|_| ())
        ));
        assert!(forbidden(
            create_category(
                &conn,
                &player,
                &NewCategory {
                    name: "Mine".into()
                }
            )
            .map(|_| ())
        ));
    }

    #[test]
    fn names_are_unique_ignoring_case_and_without_braces() {
        let (conn, gm, _) = setup();
        let new = |name: &str| NewCategory { name: name.into() };
        let food = create_category(&conn, &gm, &new("Food")).unwrap();
        assert!(create_category(&conn, &gm, &new("food")).is_err());
        assert!(create_category(&conn, &gm, &new("{Food}")).is_err());
        assert!(create_category(&conn, &gm, &new(" ")).is_err());
        let change = |name: &str| CategoryChange { name: name.into() };
        assert_eq!(
            rename_category(&conn, &gm, food.id, &change("FOOD"))
                .unwrap()
                .name,
            "FOOD"
        );
        let park = NewPlaceType {
            name: "Park".into(),
            ..NewPlaceType::default()
        };
        create_place_type(&conn, &gm, &park).unwrap();
        assert!(create_place_type(&conn, &gm, &park).is_err());
    }

    #[test]
    fn a_place_type_rolls_only_its_categories_and_zero_weights_are_dropped() {
        let (conn, gm, _) = setup();
        seed(
            &conn,
            &gm,
            Some(
                "[[categories]]\nname = \"Books\"\nitems = [{ text = \"novel\" }]\n\
                 [[categories]]\nname = \"Food\"\nitems = [{ text = \"bread\", weight = 99 }]",
            ),
        )
        .unwrap();
        let cats = categories(&conn, &gm).unwrap();
        let books = cats[0].id;
        let food = cats[1].id;
        let library = create_place_type(
            &conn,
            &gm,
            &NewPlaceType {
                name: "Library".into(),
                description: "stacks".into(),
                weights: vec![
                    CategoryWeight {
                        category: books,
                        weight: 5,
                    },
                    CategoryWeight {
                        category: food,
                        weight: 0,
                    },
                ],
            },
        )
        .unwrap();
        assert_eq!(library.weights.len(), 1);
        let request = RollRequest {
            place_type: Some(library.id),
            count: Some(3),
        };
        let rolled = roll(&conn, &gm, &request, &mut SequenceRoller::new(vec![1; 6])).unwrap();
        assert_eq!(rolled.place_type_name.as_deref(), Some("Library"));
        let texts: Vec<_> = rolled.items.iter().map(|f| f.text.as_str()).collect();
        assert_eq!(texts, ["novel", "novel", "novel"]);

        // Without a place type the bread (99 of 100) comes up.
        let anywhere = RollRequest {
            place_type: None,
            count: Some(1),
        };
        let rolled = roll(&conn, &gm, &anywhere, &mut SequenceRoller::new(vec![50])).unwrap();
        assert_eq!(rolled.items[0].text, "bread");

        let no_weights = PlaceTypeChange {
            weights: Some(vec![]),
            ..PlaceTypeChange::default()
        };
        update_place_type(&conn, &gm, library.id, &no_weights).unwrap();
        assert!(matches!(
            roll(&conn, &gm, &request, &mut SequenceRoller::new(vec![1])),
            Err(ServiceError::BadRequest(_))
        ));
        let too_many = RollRequest {
            count: Some(MAX_COUNT + 1),
            ..anywhere
        };
        assert!(roll(&conn, &gm, &too_many, &mut SequenceRoller::new(vec![1])).is_err());
    }

    #[test]
    fn items_move_between_categories_of_the_campaign_only() {
        let (conn, gm, _) = setup();
        let a = create_category(&conn, &gm, &NewCategory { name: "A".into() }).unwrap();
        let b = create_category(&conn, &gm, &NewCategory { name: "B".into() }).unwrap();
        let item = add_item(
            &conn,
            &gm,
            a.id,
            &NewItem {
                text: " rope ".into(),
                weight: None,
            },
        )
        .unwrap();
        assert_eq!((item.text.as_str(), item.weight), ("rope", 1));
        let moved = update_item(
            &conn,
            &gm,
            item.id,
            &ItemChange {
                category: Some(b.id),
                weight: Some(4),
                ..ItemChange::default()
            },
        )
        .unwrap();
        assert_eq!((moved.category, moved.weight), (b.id, 4));
        let elsewhere = ItemChange {
            category: Some(CategoryId(999)),
            ..ItemChange::default()
        };
        assert!(update_item(&conn, &gm, item.id, &elsewhere).is_err());
        let zero = ItemChange {
            weight: Some(0),
            ..ItemChange::default()
        };
        assert!(update_item(&conn, &gm, item.id, &zero).is_err());
    }
}
