//! Starter tables from a TOML file. The repository's `data/encounters.toml`
//! is built into the binary; the GM may load his own file the same way.
//!
//! ```toml
//! [[tables]]
//! name = "Road by day"
//! description = "between two places, in daylight"
//! entries = [
//!     { text = "A dust storm comes up", weight = 2 },
//!     { text = "{Trader} with a handcart" },   # weight 1
//! ]
//! ```

use super::store;
use crate::model::CampaignId;
use crate::repo::RepoResult;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// The starter tables of the repository.
pub const STARTER: &str = include_str!("../../../data/encounters.toml");

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeedFile {
    pub tables: Vec<SeedTable>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeedTable {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub entries: Vec<SeedEntry>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeedEntry {
    pub text: String,
    #[serde(default = "one")]
    pub weight: u32,
}

fn one() -> u32 {
    1
}

/// Reads and checks a seed file: names and texts not empty, weights at least
/// 1, no name twice (ignoring case).
pub fn parse(text: &str) -> Result<SeedFile, String> {
    let file: SeedFile = toml::from_str(text).map_err(|e| e.to_string())?;
    let mut names = std::collections::BTreeSet::new();
    for table in &file.tables {
        if table.name.trim().is_empty() {
            return Err("a table has no name".to_string());
        }
        if !names.insert(table.name.trim().to_lowercase()) {
            return Err(format!("table {:?} appears twice", table.name));
        }
        for entry in &table.entries {
            if entry.text.trim().is_empty() {
                return Err(format!("table {:?} has an empty entry", table.name));
            }
            if entry.weight == 0 {
                return Err(format!(
                    "table {:?}: weight 0 for {:?}",
                    table.name, entry.text
                ));
            }
        }
    }
    Ok(file)
}

/// What [`apply`] did.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct SeedReport {
    /// Tables added, with their entries.
    pub added: Vec<String>,
    /// Tables left alone because the campaign already has one of that name
    /// (ignoring case): the GM's edits are never overwritten.
    pub skipped: Vec<String>,
}

/// Adds every table of the file the campaign does not have yet, in one
/// transaction.
pub fn apply(conn: &Connection, campaign: CampaignId, file: &SeedFile) -> RepoResult<SeedReport> {
    let tx = conn.unchecked_transaction()?;
    let existing = store::list_tables(&tx, campaign)?;
    let mut report = SeedReport::default();
    for table in &file.tables {
        let name = table.name.trim();
        if super::find_table(&existing, name).is_some() {
            report.skipped.push(name.to_string());
            continue;
        }
        let created = store::create_table(&tx, campaign, name, table.description.trim())?;
        for entry in &table.entries {
            store::add_entry(&tx, campaign, created.id, entry.text.trim(), entry.weight)?;
        }
        report.added.push(name.to_string());
    }
    tx.commit()?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{db, repo};

    #[test]
    fn the_starter_file_parses_and_every_reference_names_a_table() {
        let file = parse(STARTER).unwrap();
        assert!(file.tables.len() >= 5);
        let names: Vec<String> = file.tables.iter().map(|t| t.name.to_lowercase()).collect();
        for table in &file.tables {
            assert!(!table.entries.is_empty(), "{} is empty", table.name);
            for entry in &table.entries {
                let mut rest = entry.text.as_str();
                while let Some(open) = rest.find('{') {
                    let close = rest[open..].find('}').expect("closing brace") + open;
                    let name = rest[open + 1..close].trim().to_lowercase();
                    assert!(names.contains(&name), "{:?} names no table", entry.text);
                    rest = &rest[close + 1..];
                }
            }
        }
    }

    #[test]
    fn parse_refuses_bad_files() {
        assert!(parse("tables = 3").is_err());
        assert!(
            parse("[[tables]]\nname = \"A\"\nentries = [{ text = \"x\", weight = 0 }]").is_err()
        );
        assert!(parse("[[tables]]\nname = \"A\"\nentries = [{ text = \" \" }]").is_err());
        let twice =
            "[[tables]]\nname = \"A\"\nentries = []\n[[tables]]\nname = \"a\"\nentries = []";
        assert!(parse(twice).is_err());
        assert!(parse("[[tables]]\nname = \"A\"\nentries = [{ text = \"x\", odds = 2 }]").is_err());
    }

    #[test]
    fn apply_adds_missing_tables_and_keeps_existing_ones() {
        let conn = db::open_in_memory().unwrap();
        let campaign = repo::create_campaign(&conn, "Test").unwrap().id;
        let mine = store::create_table(&conn, campaign, "road", "").unwrap();
        store::add_entry(&conn, campaign, mine.id, "my own entry", 1).unwrap();
        let file = parse(
            "[[tables]]\nname = \"Road\"\nentries = [{ text = \"theirs\" }]\n\
             [[tables]]\nname = \"Camp\"\ndescription = \"at night\"\n\
             entries = [{ text = \"fire\", weight = 3 }, { text = \"rain\" }]",
        )
        .unwrap();
        let report = apply(&conn, campaign, &file).unwrap();
        assert_eq!(report.added, ["Camp"]);
        assert_eq!(report.skipped, ["Road"]);

        let tables = store::list_tables(&conn, campaign).unwrap();
        assert_eq!(tables[0].name, "Camp");
        assert_eq!(tables[0].description, "at night");
        assert_eq!(tables[0].total_weight(), 4);
        assert_eq!(tables[1].entries[0].text, "my own entry");

        let again = apply(&conn, campaign, &file).unwrap();
        assert!(again.added.is_empty());
    }
}
