//! The starter list from a TOML file. The repository's `data/loot.toml` is
//! built into the binary; the GM may load his own file the same way.
//!
//! ```toml
//! [[categories]]
//! name = "Clothing"
//! items = [
//!     { text = "Leather jacket", weight = 10 },
//!     { text = "Socks" },                         # weight 1
//! ]
//!
//! [[place_types]]
//! name = "Library"
//! description = "reading room, stacks, office"
//! weights = { Books = 20, Things = 3 }            # other categories: never
//! ```

use super::{find_category, find_place_type, store, CategoryWeight, PlaceType};
use crate::model::CampaignId;
use crate::repo::RepoResult;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The starter list of the repository.
pub const STARTER: &str = include_str!("../../../data/loot.toml");

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeedFile {
    #[serde(default)]
    pub categories: Vec<SeedCategory>,
    #[serde(default)]
    pub place_types: Vec<SeedPlaceType>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeedCategory {
    pub name: String,
    pub items: Vec<SeedItem>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeedItem {
    pub text: String,
    #[serde(default = "one")]
    pub weight: u32,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeedPlaceType {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Category name → weight.
    pub weights: BTreeMap<String, u32>,
}

fn one() -> u32 {
    1
}

fn unique(seen: &mut BTreeSet<String>, kind: &str, name: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err(format!("a {kind} has no name"));
    }
    if name.contains(['{', '}']) {
        return Err(format!("{kind} {name:?}: a name cannot contain braces"));
    }
    if !seen.insert(name.trim().to_lowercase()) {
        return Err(format!("{kind} {name:?} appears twice"));
    }
    Ok(())
}

/// Reads and checks a seed file: names and texts not empty, weights at least
/// 1, no name twice (ignoring case). Place-type weights may name categories
/// of the file or ones the campaign already has; [`apply`] checks those.
pub fn parse(text: &str) -> Result<SeedFile, String> {
    let file: SeedFile = toml::from_str(text).map_err(|e| e.to_string())?;
    let mut names = BTreeSet::new();
    for category in &file.categories {
        unique(&mut names, "category", &category.name)?;
        for item in &category.items {
            if item.text.trim().is_empty() {
                return Err(format!("category {:?} has an empty item", category.name));
            }
            if item.weight == 0 {
                return Err(format!(
                    "category {:?}: weight 0 for {:?}",
                    category.name, item.text
                ));
            }
        }
    }
    let mut names = BTreeSet::new();
    for place_type in &file.place_types {
        unique(&mut names, "place type", &place_type.name)?;
        if let Some((category, _)) = place_type.weights.iter().find(|(_, w)| **w == 0) {
            return Err(format!(
                "place type {:?}: weight 0 for {category:?} (leave it out instead)",
                place_type.name
            ));
        }
    }
    Ok(file)
}

/// What [`apply`] did.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct SeedReport {
    /// Categories added, with their items.
    pub added: Vec<String>,
    /// Place types added, with their weights.
    pub added_place_types: Vec<String>,
    /// Categories and place types left alone because the campaign already
    /// has one of that name (ignoring case): the GM's edits are never
    /// overwritten.
    pub skipped: Vec<String>,
}

/// Adds every category and place type of the file the campaign does not
/// have yet, in one transaction. Fails (and adds nothing) if a new place
/// type names a category neither the file nor the campaign has.
pub fn apply(
    conn: &Connection,
    campaign: CampaignId,
    file: &SeedFile,
) -> RepoResult<Result<SeedReport, String>> {
    let tx = conn.unchecked_transaction()?;
    let existing = store::list_categories(&tx, campaign)?;
    let mut report = SeedReport::default();
    for category in &file.categories {
        let name = category.name.trim();
        if find_category(&existing, name).is_some() {
            report.skipped.push(name.to_string());
            continue;
        }
        let created = store::create_category(&tx, campaign, name)?;
        for item in &category.items {
            store::add_item(&tx, campaign, created.id, item.text.trim(), item.weight)?;
        }
        report.added.push(name.to_string());
    }
    let categories = store::list_categories(&tx, campaign)?;
    let existing = store::list_place_types(&tx, campaign)?;
    for seed in &file.place_types {
        let name = seed.name.trim();
        if find_place_type(&existing, name).is_some() {
            report.skipped.push(name.to_string());
            continue;
        }
        let mut weights = Vec::new();
        for (category, weight) in &seed.weights {
            let Some(found) = find_category(&categories, category) else {
                return Ok(Err(format!(
                    "place type {name:?} names the category {category:?}, which does not exist"
                )));
            };
            weights.push(CategoryWeight {
                category: found.id,
                weight: *weight,
            });
        }
        let created = store::create_place_type(&tx, campaign, name, seed.description.trim())?;
        store::update_place_type(&tx, campaign, &PlaceType { weights, ..created })?;
        report.added_place_types.push(name.to_string());
    }
    tx.commit()?;
    Ok(Ok(report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{db, repo};

    #[test]
    fn the_starter_file_parses_and_every_place_type_names_its_categories() {
        let file = parse(STARTER).unwrap();
        assert!(file.categories.len() >= 8);
        assert!(file.place_types.len() >= 5);
        let names: BTreeSet<String> = file
            .categories
            .iter()
            .map(|c| c.name.to_lowercase())
            .collect();
        for category in &file.categories {
            assert!(!category.items.is_empty(), "{} is empty", category.name);
        }
        for place_type in &file.place_types {
            assert!(!place_type.weights.is_empty(), "{}", place_type.name);
            for category in place_type.weights.keys() {
                assert!(
                    names.contains(&category.to_lowercase()),
                    "{}: no category {category}",
                    place_type.name
                );
            }
        }
        let conn = db::open_in_memory().unwrap();
        let campaign = repo::create_campaign(&conn, "Test").unwrap().id;
        let report = apply(&conn, campaign, &file).unwrap().unwrap();
        assert_eq!(report.added.len(), file.categories.len());
        assert!(report.skipped.is_empty());
    }

    #[test]
    fn parse_refuses_bad_files() {
        assert!(parse("categories = 3").is_err());
        assert!(
            parse("[[categories]]\nname = \"A\"\nitems = [{ text = \"x\", weight = 0 }]").is_err()
        );
        assert!(parse("[[categories]]\nname = \"A\"\nitems = [{ text = \" \" }]").is_err());
        assert!(parse(
            "[[categories]]\nname = \"A\"\nitems = []\n[[categories]]\nname = \"a\"\nitems = []"
        )
        .is_err());
        assert!(parse("[[categories]]\nname = \"{A}\"\nitems = []").is_err());
        assert!(parse("[[place_types]]\nname = \"P\"\nweights = { A = 0 }").is_err());
        assert!(parse("[[place_types]]\nname = \"P\"\nodds = { A = 1 }").is_err());
    }

    #[test]
    fn apply_adds_what_is_missing_and_keeps_the_gms_edits() {
        let conn = db::open_in_memory().unwrap();
        let campaign = repo::create_campaign(&conn, "Test").unwrap().id;
        let mine = store::create_category(&conn, campaign, "books").unwrap();
        store::add_item(&conn, campaign, mine.id, "my own book", 1).unwrap();
        let file = parse(
            "[[categories]]\nname = \"Books\"\nitems = [{ text = \"theirs\" }]\n\
             [[categories]]\nname = \"Food\"\n\
             items = [{ text = \"bread\", weight = 3 }, { text = \"pickles\" }]\n\
             [[place_types]]\nname = \"Library\"\ndescription = \"stacks\"\n\
             weights = { BOOKS = 20, food = 1 }",
        )
        .unwrap();
        let report = apply(&conn, campaign, &file).unwrap().unwrap();
        assert_eq!(report.added, ["Food"]);
        assert_eq!(report.added_place_types, ["Library"]);
        assert_eq!(report.skipped, ["Books"]);

        let cats = store::list_categories(&conn, campaign).unwrap();
        assert_eq!(cats[0].items[0].text, "my own book");
        assert_eq!(cats[1].total_weight(), 4);
        let library = &store::list_place_types(&conn, campaign).unwrap()[0];
        assert_eq!(library.description, "stacks");
        assert_eq!(library.weight_of(mine.id), 20);

        let again = apply(&conn, campaign, &file).unwrap().unwrap();
        assert!(again.added.is_empty() && again.added_place_types.is_empty());
    }

    #[test]
    fn apply_refuses_a_place_type_naming_an_unknown_category_and_adds_nothing() {
        let conn = db::open_in_memory().unwrap();
        let campaign = repo::create_campaign(&conn, "Test").unwrap().id;
        let file = parse(
            "[[categories]]\nname = \"Food\"\nitems = [{ text = \"bread\" }]\n\
             [[place_types]]\nname = \"Park\"\nweights = { Leaves = 3 }",
        )
        .unwrap();
        assert!(apply(&conn, campaign, &file).unwrap().is_err());
        assert!(store::list_categories(&conn, campaign).unwrap().is_empty());
    }
}
