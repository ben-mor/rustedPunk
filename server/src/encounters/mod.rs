//! Random encounters (#37): weighted tables the GM rolls on at the table.
//!
//! A [`Table`] is a list of [`Entry`]s, each a short text with a weight; an
//! entry's chance is its weight over the sum of the table's weights (the
//! GM's spreadsheet rolls 1..sum and looks the number up, [`pick`] does the
//! same). An entry's text may name another table in braces, `{Crew names}`:
//! rolling fills in an entry of that table, so name generators are tables too.
//!
//! This module is pure; `store` keeps the tables in SQLite, `seed` reads the
//! starter tables (`data/encounters.toml`) and `service` is the encounter part
//! of the service layer (rolling, with an optional NSC and the news where the
//! encounter happens).

pub mod seed;
pub mod service;
pub mod store;

use rusted_punk::DieRoller;
use serde::{Deserialize, Serialize};
use std::fmt;

macro_rules! id_type {
    ($($name:ident),+) => {$(
        #[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub i64);

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }
    )+};
}

id_type!(TableId, EntryId);

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Table {
    pub id: TableId,
    pub name: String,
    /// Where and when the table fits, for the GM ("wasteland by day").
    pub description: String,
    /// In the GM's order.
    pub entries: Vec<Entry>,
}

impl Table {
    pub fn total_weight(&self) -> u32 {
        self.entries.iter().map(|e| e.weight).sum()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Entry {
    pub id: EntryId,
    pub table: TableId,
    pub text: String,
    /// At least 1.
    pub weight: u32,
}

/// The result of one roll on a table.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pick<'a> {
    pub entry: &'a Entry,
    /// 1..=total, as on the GM's spreadsheet.
    pub roll: u32,
    pub total: u32,
}

/// Rolls 1..=sum of weights and returns the entry that number falls on.
/// `None` for a table without entries.
pub fn pick<'a>(entries: &'a [Entry], roller: &mut dyn DieRoller) -> Option<Pick<'a>> {
    let total: u32 = entries.iter().map(|e| e.weight).sum();
    if total == 0 {
        return None;
    }
    let roll = roller.die(total as i32).clamp(1, total as i32) as u32;
    let mut upto = 0;
    let entry = entries.iter().find(|e| {
        upto += e.weight;
        roll <= upto
    })?;
    Some(Pick { entry, roll, total })
}

/// How deep `{Table}` references are followed; deeper ones stay as written,
/// so a table that names itself cannot loop.
const MAX_DEPTH: usize = 5;

/// Fills every `{Table name}` (ignoring case) in `text` with a rolled entry of
/// that table, itself filled in. Unknown names and stray braces stay as they
/// are.
pub fn fill(text: &str, tables: &[Table], roller: &mut dyn DieRoller) -> String {
    fill_at(text, tables, roller, 0)
}

fn fill_at(text: &str, tables: &[Table], roller: &mut dyn DieRoller, depth: usize) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            break;
        };
        out.push_str(&rest[..open]);
        let name = &after[..close];
        let rolled = (depth < MAX_DEPTH)
            .then(|| find_table(tables, name))
            .flatten()
            .and_then(|t| pick(&t.entries, roller));
        match rolled {
            Some(p) => out.push_str(&fill_at(&p.entry.text, tables, roller, depth + 1)),
            None => out.push_str(&rest[open..open + close + 2]),
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}

/// A table by name, ignoring case and surrounding spaces.
pub fn find_table<'a>(tables: &'a [Table], name: &str) -> Option<&'a Table> {
    let name = name.trim().to_lowercase();
    tables.iter().find(|t| t.name.to_lowercase() == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusted_punk::SequenceRoller;

    fn table(id: i64, name: &str, entries: &[(&str, u32)]) -> Table {
        Table {
            id: TableId(id),
            name: name.to_string(),
            description: String::new(),
            entries: entries
                .iter()
                .enumerate()
                .map(|(i, (text, weight))| Entry {
                    id: EntryId(id * 100 + i as i64),
                    table: TableId(id),
                    text: text.to_string(),
                    weight: *weight,
                })
                .collect(),
        }
    }

    #[test]
    fn pick_looks_the_roll_up_in_the_weights() {
        let t = table(
            1,
            "Road",
            &[("dust storm", 2), ("trader", 3), ("raiders", 1)],
        );
        let picked = |roll| {
            let p = pick(&t.entries, &mut SequenceRoller::new(vec![roll])).unwrap();
            (p.entry.text.as_str(), p.roll, p.total)
        };
        assert_eq!(picked(1), ("dust storm", 1, 6));
        assert_eq!(picked(2), ("dust storm", 2, 6));
        assert_eq!(picked(3), ("trader", 3, 6));
        assert_eq!(picked(5), ("trader", 5, 6));
        assert_eq!(picked(6), ("raiders", 6, 6));
    }

    #[test]
    fn pick_on_an_empty_table_is_none() {
        let t = table(1, "Empty", &[]);
        assert_eq!(pick(&t.entries, &mut SequenceRoller::new(vec![1])), None);
    }

    #[test]
    fn fill_rolls_named_tables_ignoring_case() {
        let tables = vec![
            table(1, "Crew", &[("{First} {Second}", 1)]),
            table(2, "First", &[("Rust", 1), ("Glass", 1)]),
            table(3, "Second", &[("Rats", 1), ("Crows", 1)]),
        ];
        let mut roller = SequenceRoller::new(vec![1, 2, 2]);
        assert_eq!(
            fill(
                "3 members of the {crew} block the road",
                &tables,
                &mut roller
            ),
            "3 members of the Glass Crows block the road"
        );
    }

    #[test]
    fn fill_keeps_unknown_names_and_stray_braces() {
        let tables = vec![table(1, "Known", &[("yes", 1)])];
        let mut roller = SequenceRoller::new(vec![1]);
        assert_eq!(
            fill("{Unknown} and {known} and {open", &tables, &mut roller),
            "{Unknown} and yes and {open"
        );
    }

    #[test]
    fn fill_stops_at_a_table_naming_itself() {
        let tables = vec![table(1, "Loop", &[("again {Loop}", 1)])];
        let mut roller = SequenceRoller::new(vec![1; MAX_DEPTH]);
        assert_eq!(
            fill("{Loop}", &tables, &mut roller),
            "again again again again again {Loop}"
        );
    }
}
