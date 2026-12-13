//! Storage of a campaign's loot lists: plain functions on a `Connection`,
//! no permission checks (the service layer does those).

use super::{Category, CategoryId, CategoryWeight, Item, ItemId, PlaceType, PlaceTypeId};
use crate::model::CampaignId;
use crate::repo::{RepoError, RepoResult};
use rusqlite::{params, Connection, OptionalExtension};

/// Fails with a constraint error if the campaign has a category of that name.
pub fn create_category(
    conn: &Connection,
    campaign: CampaignId,
    name: &str,
) -> RepoResult<Category> {
    conn.execute(
        "INSERT INTO loot_categories (campaign_id, name) VALUES (?1, ?2)",
        params![campaign.0, name],
    )?;
    Ok(Category {
        id: CategoryId(conn.last_insert_rowid()),
        name: name.to_string(),
        items: Vec::new(),
    })
}

pub fn rename_category(
    conn: &Connection,
    campaign: CampaignId,
    id: CategoryId,
    name: &str,
) -> RepoResult<()> {
    let changed = conn.execute(
        "UPDATE loot_categories SET name = ?3 WHERE campaign_id = ?1 AND id = ?2",
        params![campaign.0, id.0, name],
    )?;
    found(changed)
}

/// Deletes the category with its items and its place-type weights.
pub fn delete_category(conn: &Connection, campaign: CampaignId, id: CategoryId) -> RepoResult<()> {
    let changed = conn.execute(
        "DELETE FROM loot_categories WHERE campaign_id = ?1 AND id = ?2",
        params![campaign.0, id.0],
    )?;
    found(changed)
}

/// Every category of the campaign by name, each with its items.
pub fn list_categories(conn: &Connection, campaign: CampaignId) -> RepoResult<Vec<Category>> {
    let mut stmt = conn.prepare(
        "SELECT id, name FROM loot_categories
         WHERE campaign_id = ?1 ORDER BY name COLLATE NOCASE, id",
    )?;
    let mut categories = stmt
        .query_map([campaign.0], |row| {
            Ok(Category {
                id: CategoryId(row.get(0)?),
                name: row.get(1)?,
                items: Vec::new(),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut stmt = conn.prepare(
        "SELECT id, category_id, text, weight FROM loot_items
         WHERE campaign_id = ?1 ORDER BY position, id",
    )?;
    for item in stmt.query_map([campaign.0], item_row)? {
        let item = item?;
        if let Some(category) = categories.iter_mut().find(|c| c.id == item.category) {
            category.items.push(item);
        }
    }
    Ok(categories)
}

fn item_row(row: &rusqlite::Row) -> rusqlite::Result<Item> {
    Ok(Item {
        id: ItemId(row.get(0)?),
        category: CategoryId(row.get(1)?),
        text: row.get(2)?,
        weight: row.get(3)?,
    })
}

/// Appends an item to the category. Fails with a foreign-key error if the
/// category is not the campaign's.
pub fn add_item(
    conn: &Connection,
    campaign: CampaignId,
    category: CategoryId,
    text: &str,
    weight: u32,
) -> RepoResult<Item> {
    conn.execute(
        "INSERT INTO loot_items (campaign_id, category_id, text, weight, position)
         VALUES (?1, ?2, ?3, ?4,
                 (SELECT COALESCE(MAX(position), 0) + 1 FROM loot_items WHERE category_id = ?2))",
        params![campaign.0, category.0, text, weight],
    )?;
    Ok(Item {
        id: ItemId(conn.last_insert_rowid()),
        category,
        text: text.to_string(),
        weight,
    })
}

pub fn get_item(conn: &Connection, campaign: CampaignId, id: ItemId) -> RepoResult<Item> {
    conn.query_row(
        "SELECT id, category_id, text, weight FROM loot_items
         WHERE campaign_id = ?1 AND id = ?2",
        params![campaign.0, id.0],
        item_row,
    )
    .optional()?
    .ok_or(RepoError::NotFound)
}

/// Changes text, weight and category; an item moved to another category
/// goes to its end.
pub fn update_item(conn: &Connection, campaign: CampaignId, item: &Item) -> RepoResult<()> {
    let changed = conn.execute(
        "UPDATE loot_items SET text = ?3, weight = ?4,
             position = CASE WHEN category_id = ?5 THEN position
                 ELSE (SELECT COALESCE(MAX(position), 0) + 1 FROM loot_items WHERE category_id = ?5)
             END,
             category_id = ?5
         WHERE campaign_id = ?1 AND id = ?2",
        params![
            campaign.0,
            item.id.0,
            item.text,
            item.weight,
            item.category.0
        ],
    )?;
    found(changed)
}

pub fn delete_item(conn: &Connection, campaign: CampaignId, id: ItemId) -> RepoResult<()> {
    let changed = conn.execute(
        "DELETE FROM loot_items WHERE campaign_id = ?1 AND id = ?2",
        params![campaign.0, id.0],
    )?;
    found(changed)
}

/// Fails with a constraint error if the campaign has a place type of that
/// name.
pub fn create_place_type(
    conn: &Connection,
    campaign: CampaignId,
    name: &str,
    description: &str,
) -> RepoResult<PlaceType> {
    conn.execute(
        "INSERT INTO loot_place_types (campaign_id, name, description) VALUES (?1, ?2, ?3)",
        params![campaign.0, name, description],
    )?;
    Ok(PlaceType {
        id: PlaceTypeId(conn.last_insert_rowid()),
        name: name.to_string(),
        description: description.to_string(),
        weights: Vec::new(),
    })
}

/// Changes name and description and replaces the weights. Several
/// statements: call it inside a transaction.
pub fn update_place_type(
    conn: &Connection,
    campaign: CampaignId,
    place_type: &PlaceType,
) -> RepoResult<()> {
    let changed = conn.execute(
        "UPDATE loot_place_types SET name = ?3, description = ?4
         WHERE campaign_id = ?1 AND id = ?2",
        params![
            campaign.0,
            place_type.id.0,
            place_type.name,
            place_type.description
        ],
    )?;
    found(changed)?;
    conn.execute(
        "DELETE FROM loot_place_type_weights WHERE place_type_id = ?1",
        [place_type.id.0],
    )?;
    for w in &place_type.weights {
        conn.execute(
            "INSERT INTO loot_place_type_weights (campaign_id, place_type_id, category_id, weight)
             VALUES (?1, ?2, ?3, ?4)",
            params![campaign.0, place_type.id.0, w.category.0, w.weight],
        )?;
    }
    Ok(())
}

/// Deletes the place type with its weights.
pub fn delete_place_type(
    conn: &Connection,
    campaign: CampaignId,
    id: PlaceTypeId,
) -> RepoResult<()> {
    let changed = conn.execute(
        "DELETE FROM loot_place_types WHERE campaign_id = ?1 AND id = ?2",
        params![campaign.0, id.0],
    )?;
    found(changed)
}

/// Every place type of the campaign by name, each with its weights in
/// category order.
pub fn list_place_types(conn: &Connection, campaign: CampaignId) -> RepoResult<Vec<PlaceType>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, description FROM loot_place_types
         WHERE campaign_id = ?1 ORDER BY name COLLATE NOCASE, id",
    )?;
    let mut place_types = stmt
        .query_map([campaign.0], |row| {
            Ok(PlaceType {
                id: PlaceTypeId(row.get(0)?),
                name: row.get(1)?,
                description: row.get(2)?,
                weights: Vec::new(),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut stmt = conn.prepare(
        "SELECT w.place_type_id, w.category_id, w.weight
         FROM loot_place_type_weights w JOIN loot_categories c ON c.id = w.category_id
         WHERE w.campaign_id = ?1 ORDER BY c.name COLLATE NOCASE, c.id",
    )?;
    let rows = stmt.query_map([campaign.0], |row| {
        Ok((
            PlaceTypeId(row.get(0)?),
            CategoryWeight {
                category: CategoryId(row.get(1)?),
                weight: row.get(2)?,
            },
        ))
    })?;
    for row in rows {
        let (id, weight) = row?;
        if let Some(place_type) = place_types.iter_mut().find(|p| p.id == id) {
            place_type.weights.push(weight);
        }
    }
    Ok(place_types)
}

fn found(changed: usize) -> RepoResult<()> {
    if changed == 0 {
        return Err(RepoError::NotFound);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{db, repo};

    #[test]
    fn categories_keep_their_items_in_order_and_take_them_along_when_deleted() {
        let conn = db::open_in_memory().unwrap();
        let campaign = repo::create_campaign(&conn, "Test").unwrap().id;
        let other = repo::create_campaign(&conn, "Other").unwrap().id;
        let clothing = create_category(&conn, campaign, "Clothing").unwrap();
        let books = create_category(&conn, campaign, "Books").unwrap();
        add_item(&conn, campaign, clothing.id, "socks", 100).unwrap();
        let coat = add_item(&conn, campaign, clothing.id, "coat", 20).unwrap();
        let novel = add_item(&conn, campaign, books.id, "novel", 10).unwrap();
        assert!(add_item(&conn, other, books.id, "not mine", 1).is_err());
        assert!(create_category(&conn, campaign, "Books").is_err());

        let moved = Item {
            text: "wool coat".into(),
            weight: 5,
            category: books.id,
            ..coat.clone()
        };
        update_item(&conn, campaign, &moved).unwrap();
        let cats = list_categories(&conn, campaign).unwrap();
        assert_eq!(cats[0].name, "Books");
        let texts: Vec<_> = cats[0].items.iter().map(|i| i.text.as_str()).collect();
        assert_eq!(texts, ["novel", "wool coat"]);
        assert_eq!(cats[1].total_weight(), 100);
        assert!(matches!(
            get_item(&conn, other, novel.id),
            Err(RepoError::NotFound)
        ));

        delete_category(&conn, campaign, books.id).unwrap();
        assert!(matches!(
            get_item(&conn, campaign, coat.id),
            Err(RepoError::NotFound)
        ));
        assert_eq!(list_categories(&conn, campaign).unwrap().len(), 1);
    }

    #[test]
    fn place_types_keep_their_weights_and_lose_those_of_deleted_categories() {
        let conn = db::open_in_memory().unwrap();
        let campaign = repo::create_campaign(&conn, "Test").unwrap().id;
        let other = repo::create_campaign(&conn, "Other").unwrap().id;
        let books = create_category(&conn, campaign, "Books").unwrap();
        let food = create_category(&conn, campaign, "Food").unwrap();
        let foreign = create_category(&conn, other, "Foreign").unwrap();
        let mut library = create_place_type(&conn, campaign, "Library", "shelves").unwrap();
        library.weights = vec![
            CategoryWeight {
                category: food.id,
                weight: 1,
            },
            CategoryWeight {
                category: books.id,
                weight: 20,
            },
        ];
        update_place_type(&conn, campaign, &library).unwrap();
        let listed = list_place_types(&conn, campaign).unwrap();
        assert_eq!(listed[0].weight_of(books.id), 20);
        assert_eq!(listed[0].weights[0].category, books.id);

        let mut bad = library.clone();
        bad.weights.push(CategoryWeight {
            category: foreign.id,
            weight: 1,
        });
        let tx = conn.unchecked_transaction().unwrap();
        assert!(update_place_type(&tx, campaign, &bad).is_err());
        drop(tx);
        assert_eq!(
            list_place_types(&conn, campaign).unwrap()[0].weights.len(),
            2
        );

        delete_category(&conn, campaign, books.id).unwrap();
        let listed = list_place_types(&conn, campaign).unwrap();
        assert_eq!(listed[0].weights.len(), 1);
        delete_place_type(&conn, campaign, library.id).unwrap();
        assert!(list_place_types(&conn, campaign).unwrap().is_empty());
        assert!(matches!(
            delete_place_type(&conn, campaign, library.id),
            Err(RepoError::NotFound)
        ));
    }
}
