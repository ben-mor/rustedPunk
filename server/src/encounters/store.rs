//! Storage of a campaign's encounter tables: plain functions on a
//! `Connection`, no permission checks (the service layer does those).

use super::{Entry, EntryId, Table, TableId};
use crate::model::CampaignId;
use crate::repo::{RepoError, RepoResult};
use rusqlite::{params, Connection, OptionalExtension};

/// Fails with a constraint error if the campaign has a table of that name.
pub fn create_table(
    conn: &Connection,
    campaign: CampaignId,
    name: &str,
    description: &str,
) -> RepoResult<Table> {
    conn.execute(
        "INSERT INTO encounter_tables (campaign_id, name, description) VALUES (?1, ?2, ?3)",
        params![campaign.0, name, description],
    )?;
    Ok(Table {
        id: TableId(conn.last_insert_rowid()),
        name: name.to_string(),
        description: description.to_string(),
        entries: Vec::new(),
    })
}

pub fn update_table(
    conn: &Connection,
    campaign: CampaignId,
    id: TableId,
    name: &str,
    description: &str,
) -> RepoResult<()> {
    let changed = conn.execute(
        "UPDATE encounter_tables SET name = ?3, description = ?4
         WHERE campaign_id = ?1 AND id = ?2",
        params![campaign.0, id.0, name, description],
    )?;
    found(changed)
}

/// Deletes the table with its entries.
pub fn delete_table(conn: &Connection, campaign: CampaignId, id: TableId) -> RepoResult<()> {
    let changed = conn.execute(
        "DELETE FROM encounter_tables WHERE campaign_id = ?1 AND id = ?2",
        params![campaign.0, id.0],
    )?;
    found(changed)
}

/// Every table of the campaign by name, each with its entries.
pub fn list_tables(conn: &Connection, campaign: CampaignId) -> RepoResult<Vec<Table>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, description FROM encounter_tables
         WHERE campaign_id = ?1 ORDER BY name COLLATE NOCASE, id",
    )?;
    let mut tables = stmt
        .query_map([campaign.0], |row| {
            Ok(Table {
                id: TableId(row.get(0)?),
                name: row.get(1)?,
                description: row.get(2)?,
                entries: Vec::new(),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut stmt = conn.prepare(
        "SELECT id, table_id, text, weight FROM encounter_entries
         WHERE campaign_id = ?1 ORDER BY position, id",
    )?;
    let entries = stmt.query_map([campaign.0], entry_row)?;
    for entry in entries {
        let entry = entry?;
        if let Some(table) = tables.iter_mut().find(|t| t.id == entry.table) {
            table.entries.push(entry);
        }
    }
    Ok(tables)
}

fn entry_row(row: &rusqlite::Row) -> rusqlite::Result<Entry> {
    Ok(Entry {
        id: EntryId(row.get(0)?),
        table: TableId(row.get(1)?),
        text: row.get(2)?,
        weight: row.get(3)?,
    })
}

/// Appends an entry to the table. Fails with a foreign-key error if the
/// table is not the campaign's.
pub fn add_entry(
    conn: &Connection,
    campaign: CampaignId,
    table: TableId,
    text: &str,
    weight: u32,
) -> RepoResult<Entry> {
    conn.execute(
        "INSERT INTO encounter_entries (campaign_id, table_id, text, weight, position)
         VALUES (?1, ?2, ?3, ?4,
                 (SELECT COALESCE(MAX(position), 0) + 1 FROM encounter_entries WHERE table_id = ?2))",
        params![campaign.0, table.0, text, weight],
    )?;
    Ok(Entry {
        id: EntryId(conn.last_insert_rowid()),
        table,
        text: text.to_string(),
        weight,
    })
}

pub fn get_entry(conn: &Connection, campaign: CampaignId, id: EntryId) -> RepoResult<Entry> {
    conn.query_row(
        "SELECT id, table_id, text, weight FROM encounter_entries
         WHERE campaign_id = ?1 AND id = ?2",
        params![campaign.0, id.0],
        entry_row,
    )
    .optional()?
    .ok_or(RepoError::NotFound)
}

pub fn update_entry(
    conn: &Connection,
    campaign: CampaignId,
    id: EntryId,
    text: &str,
    weight: u32,
) -> RepoResult<()> {
    let changed = conn.execute(
        "UPDATE encounter_entries SET text = ?3, weight = ?4 WHERE campaign_id = ?1 AND id = ?2",
        params![campaign.0, id.0, text, weight],
    )?;
    found(changed)
}

pub fn delete_entry(conn: &Connection, campaign: CampaignId, id: EntryId) -> RepoResult<()> {
    let changed = conn.execute(
        "DELETE FROM encounter_entries WHERE campaign_id = ?1 AND id = ?2",
        params![campaign.0, id.0],
    )?;
    found(changed)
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
    fn tables_keep_their_entries_in_order_and_take_them_along_when_deleted() {
        let conn = db::open_in_memory().unwrap();
        let campaign = repo::create_campaign(&conn, "Test").unwrap().id;
        let other = repo::create_campaign(&conn, "Other").unwrap().id;
        let road = create_table(&conn, campaign, "Road", "by day").unwrap();
        let camp = create_table(&conn, campaign, "Camp", "").unwrap();
        add_entry(&conn, campaign, road.id, "dust storm", 2).unwrap();
        let trader = add_entry(&conn, campaign, road.id, "trader", 3).unwrap();
        add_entry(&conn, campaign, camp.id, "fire goes out", 1).unwrap();
        assert!(add_entry(&conn, other, road.id, "not mine", 1).is_err());
        assert!(create_table(&conn, campaign, "Road", "").is_err());

        update_entry(&conn, campaign, trader.id, "scrap trader", 4).unwrap();
        let tables = list_tables(&conn, campaign).unwrap();
        assert_eq!(
            tables.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            ["Camp", "Road"]
        );
        let texts: Vec<_> = tables[1].entries.iter().map(|e| e.text.as_str()).collect();
        assert_eq!(texts, ["dust storm", "scrap trader"]);
        assert_eq!(tables[1].total_weight(), 6);
        assert_eq!(get_entry(&conn, campaign, trader.id).unwrap().weight, 4);
        assert!(matches!(
            get_entry(&conn, other, trader.id),
            Err(RepoError::NotFound)
        ));

        delete_table(&conn, campaign, road.id).unwrap();
        assert!(matches!(
            get_entry(&conn, campaign, trader.id),
            Err(RepoError::NotFound)
        ));
        assert_eq!(list_tables(&conn, campaign).unwrap().len(), 1);
        assert!(matches!(
            delete_table(&conn, campaign, road.id),
            Err(RepoError::NotFound)
        ));
    }
}
