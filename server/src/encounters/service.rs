//! The encounter part of the service layer, used by both front doors and
//! the command line. Encounter tables are session prep, the GM's: every
//! function checks `PrepareSession`.

use super::seed::{self, SeedReport};
use super::{fill, pick, store, Entry, EntryId, Table, TableId};
use crate::access::{authorize, Action, Actor, Resource};
use crate::model::{NewObject, ObjectId, ObjectKind, Visibility};
use crate::news::service::{self as news_service, PlaceNews};
use crate::news::{Month, PlaceId};
use crate::repo;
use crate::service::{ServiceError, ServiceResult};
use rusqlite::Connection;
use rusted_punk::{generate_nsc, DieRoller, LifepathVariant};
use serde::{Deserialize, Serialize};

fn allowed(actor: &Actor, action: Action) -> ServiceResult<()> {
    authorize(actor, action, Resource::Campaign(actor.campaign))
        .map_err(|_| ServiceError::Forbidden)
}

fn bad(why: impl Into<String>) -> ServiceError {
    ServiceError::BadRequest(why.into())
}

/// Every table of the campaign by name, with its entries.
pub fn tables(conn: &Connection, actor: &Actor) -> ServiceResult<Vec<Table>> {
    allowed(actor, Action::PrepareSession)?;
    Ok(store::list_tables(conn, actor.campaign)?)
}

pub fn table(conn: &Connection, actor: &Actor, id: TableId) -> ServiceResult<Table> {
    tables(conn, actor)?
        .into_iter()
        .find(|t| t.id == id)
        .ok_or(ServiceError::NotFound)
}

/// A table by its number or its name (ignoring case), for the command line.
pub fn find_table(conn: &Connection, actor: &Actor, text: &str) -> ServiceResult<Table> {
    let tables = tables(conn, actor)?;
    if let Ok(id) = text.trim().parse() {
        if let Some(table) = tables.iter().find(|t| t.id == TableId(id)) {
            return Ok(table.clone());
        }
    }
    super::find_table(&tables, text)
        .cloned()
        .ok_or_else(|| bad(format!("no encounter table {:?}", text.trim())))
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct NewTable {
    pub name: String,
    #[serde(default)]
    pub description: String,
}

/// Names are unique in a campaign, ignoring case, because entries name
/// tables in braces.
fn check_name(tables: &[Table], name: &str, except: Option<TableId>) -> ServiceResult<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(bad("the table needs a name"));
    }
    if name.contains(['{', '}']) {
        return Err(bad("a table name cannot contain braces"));
    }
    match super::find_table(tables, name) {
        Some(other) if Some(other.id) != except => {
            Err(bad(format!("there is already a table {:?}", other.name)))
        }
        _ => Ok(name.to_string()),
    }
}

pub fn create_table(conn: &Connection, actor: &Actor, new: &NewTable) -> ServiceResult<Table> {
    let name = check_name(&tables(conn, actor)?, &new.name, None)?;
    Ok(store::create_table(
        conn,
        actor.campaign,
        &name,
        new.description.trim(),
    )?)
}

/// What is left out stays as it was.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct TableChange {
    pub name: Option<String>,
    pub description: Option<String>,
}

pub fn update_table(
    conn: &Connection,
    actor: &Actor,
    id: TableId,
    change: &TableChange,
) -> ServiceResult<Table> {
    let all = tables(conn, actor)?;
    let mut table = all
        .iter()
        .find(|t| t.id == id)
        .cloned()
        .ok_or(ServiceError::NotFound)?;
    if let Some(name) = &change.name {
        table.name = check_name(&all, name, Some(id))?;
    }
    if let Some(description) = &change.description {
        table.description = description.trim().to_string();
    }
    store::update_table(conn, actor.campaign, id, &table.name, &table.description)?;
    Ok(table)
}

/// Deletes the table with its entries.
pub fn delete_table(conn: &Connection, actor: &Actor, id: TableId) -> ServiceResult<()> {
    allowed(actor, Action::PrepareSession)?;
    Ok(store::delete_table(conn, actor.campaign, id)?)
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct NewEntry {
    pub text: String,
    /// 1 if left out.
    pub weight: Option<u32>,
}

fn check_entry(text: &str, weight: u32) -> ServiceResult<String> {
    if text.trim().is_empty() {
        return Err(bad("the entry needs a text"));
    }
    if weight == 0 {
        return Err(bad("the weight must be at least 1"));
    }
    Ok(text.trim().to_string())
}

pub fn add_entry(
    conn: &Connection,
    actor: &Actor,
    table: TableId,
    new: &NewEntry,
) -> ServiceResult<Entry> {
    let table = self::table(conn, actor, table)?;
    let weight = new.weight.unwrap_or(1);
    let text = check_entry(&new.text, weight)?;
    Ok(store::add_entry(
        conn,
        actor.campaign,
        table.id,
        &text,
        weight,
    )?)
}

pub fn entry(conn: &Connection, actor: &Actor, id: EntryId) -> ServiceResult<Entry> {
    allowed(actor, Action::PrepareSession)?;
    Ok(store::get_entry(conn, actor.campaign, id)?)
}

/// What is left out stays as it was.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct EntryChange {
    pub text: Option<String>,
    pub weight: Option<u32>,
}

pub fn update_entry(
    conn: &Connection,
    actor: &Actor,
    id: EntryId,
    change: &EntryChange,
) -> ServiceResult<Entry> {
    let mut entry = self::entry(conn, actor, id)?;
    entry.weight = change.weight.unwrap_or(entry.weight);
    entry.text = check_entry(change.text.as_deref().unwrap_or(&entry.text), entry.weight)?;
    store::update_entry(conn, actor.campaign, id, &entry.text, entry.weight)?;
    Ok(entry)
}

pub fn delete_entry(conn: &Connection, actor: &Actor, id: EntryId) -> ServiceResult<()> {
    allowed(actor, Action::PrepareSession)?;
    Ok(store::delete_entry(conn, actor.campaign, id)?)
}

/// Loads the tables of a seed file (`None`: the starter tables) that the
/// campaign does not have yet; tables it has are left alone.
pub fn seed(conn: &Connection, actor: &Actor, file: Option<&str>) -> ServiceResult<SeedReport> {
    allowed(actor, Action::PrepareSession)?;
    let file = seed::parse(file.unwrap_or(seed::STARTER)).map_err(bad)?;
    Ok(seed::apply(conn, actor.campaign, &file)?)
}

/// The name an NSC gets when none is given: a roll on the table "Names" if
/// the campaign has one.
pub const DEFAULT_NSC_NAME: &str = "{Names}";

#[derive(Debug, Clone, Default, Deserialize)]
pub struct RollRequest {
    pub table: TableId,
    /// Also generate an NSC and keep it in the campaign (GM only).
    #[serde(default)]
    pub nsc: Option<NscRequest>,
    /// Where the encounter happens: the result then tells what people there
    /// know and which travellers are there (news tracker, #35).
    #[serde(default)]
    pub place: Option<PlaceId>,
    /// The month for the news; the latest month with events if left out.
    #[serde(default)]
    pub month: Option<Month>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct NscRequest {
    /// May name tables in braces; empty: [`DEFAULT_NSC_NAME`].
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub role: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Rolled {
    pub table: TableId,
    pub table_name: String,
    /// 1..=total, as on the GM's spreadsheet.
    pub roll: u32,
    pub total: u32,
    pub entry: EntryId,
    /// The entry's text with `{Table}` references rolled.
    pub text: String,
    pub nsc: Option<RolledNsc>,
    pub news: Option<PlaceNews>,
}

/// The NSC a roll generated; it is stored as a GM-only NSC of the campaign.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RolledNsc {
    pub id: ObjectId,
    pub name: String,
    pub role: String,
    pub age: i32,
}

/// At most this many news are listed with an encounter (the newest), and as
/// many per traveller there.
pub const NEWS_SHOWN: usize = 5;

/// Rolls on a table, fills in the tables its entry names, and optionally
/// generates an NSC and looks up the news where it happens.
pub fn roll(
    conn: &Connection,
    actor: &Actor,
    request: &RollRequest,
    roller: &mut dyn DieRoller,
) -> ServiceResult<Rolled> {
    let tables = tables(conn, actor)?;
    let table = tables
        .iter()
        .find(|t| t.id == request.table)
        .ok_or(ServiceError::NotFound)?;
    let picked = pick(&table.entries, roller)
        .ok_or_else(|| bad(format!("table {:?} has no entries", table.name)))?;
    let text = fill(&picked.entry.text, &tables, roller);
    let news = match request.place {
        Some(place) => news_here(conn, actor, place, request.month)?,
        None => None,
    };
    let mut rolled = Rolled {
        table: table.id,
        table_name: table.name.clone(),
        roll: picked.roll,
        total: picked.total,
        entry: picked.entry.id,
        text,
        nsc: None,
        news,
    };
    if let Some(nsc) = &request.nsc {
        rolled.nsc = Some(make_nsc(conn, actor, nsc, &rolled, &tables, roller)?);
    }
    Ok(rolled)
}

/// `None` if no month is given and the campaign has no news yet: there is
/// nothing to tell then.
fn news_here(
    conn: &Connection,
    actor: &Actor,
    place: PlaceId,
    month: Option<Month>,
) -> ServiceResult<Option<PlaceNews>> {
    let world = news_service::world(conn, actor)?;
    let Some(month) = month.or_else(|| news_service::default_month(&world)) else {
        return Ok(None);
    };
    let mut news = news_service::place_news_in(&world, place, month)?;
    news.known.truncate(NEWS_SHOWN);
    for carrier in &mut news.carriers_here {
        carrier.brings.truncate(NEWS_SHOWN);
    }
    Ok(Some(news))
}

/// Generates the NSC skeleton (engine: attributes and lifepath) and keeps it
/// as a GM-only NSC; its GM notes hold the encounter and the lifepath.
fn make_nsc(
    conn: &Connection,
    actor: &Actor,
    request: &NscRequest,
    rolled: &Rolled,
    tables: &[Table],
    roller: &mut dyn DieRoller,
) -> ServiceResult<RolledNsc> {
    allowed(actor, Action::CreateObject)?;
    let wanted = match request.name.trim() {
        "" => DEFAULT_NSC_NAME,
        name => name,
    };
    let mut name = fill(wanted, tables, roller).trim().to_string();
    if name.is_empty() || name == DEFAULT_NSC_NAME {
        name = "Stranger".to_string();
    }
    let role = request.role.trim().to_string();
    let age = 16 + roller.die(10) + roller.die(10);
    let (character, lifepath) = generate_nsc(
        name.clone(),
        role.clone(),
        age,
        LifepathVariant::Desaster,
        roller,
    );
    let mut notes = format!(
        "Encounter ({}, {} of {}): {}\n\nLifepath:",
        rolled.table_name, rolled.roll, rolled.total, rolled.text
    );
    for event in &lifepath {
        let when = match event.age {
            0 => "background".to_string(),
            age => format!("age {age}"),
        };
        notes.push_str(&format!("\n- {when}, {}: {}", event.table, event.text));
    }
    let mut new = NewObject::from_character(
        actor.campaign,
        ObjectKind::Nsc,
        actor.user,
        Visibility::GmOnly,
        &character,
    )
    .map_err(|e| ServiceError::Internal(e.into()))?;
    new.gm_notes = notes;
    let object = repo::create_object(conn, &new)?;
    Ok(RolledNsc {
        id: object.id,
        name,
        role,
        age,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use crate::model::{CampaignId, Role, UserId};
    use crate::news::{store as news_store, Month};
    use rusted_punk::RandomRoller;

    struct World {
        conn: Connection,
        gm: Actor,
        player: Actor,
    }

    fn world() -> World {
        let conn = db::open_in_memory().unwrap();
        let campaign = repo::create_campaign(&conn, "Test").unwrap().id;
        let gm = repo::create_user(&conn, "gm").unwrap().id;
        let player = repo::create_user(&conn, "player").unwrap().id;
        repo::set_membership(&conn, gm, campaign, Role::Gm).unwrap();
        repo::set_membership(&conn, player, campaign, Role::Player).unwrap();
        let actor = |user: UserId| Actor::load(&conn, user, campaign).unwrap().unwrap();
        let (gm, player) = (actor(gm), actor(player));
        World { conn, gm, player }
    }

    fn road(w: &World) -> Table {
        let road = create_table(
            &w.conn,
            &w.gm,
            &NewTable {
                name: "Road".to_string(),
                description: "by day".to_string(),
            },
        )
        .unwrap();
        for (text, weight) in [("{Crew} block the road", 2), ("a lone trader", 1)] {
            let new = NewEntry {
                text: text.to_string(),
                weight: Some(weight),
            };
            add_entry(&w.conn, &w.gm, road.id, &new).unwrap();
        }
        let crew = create_table(
            &w.conn,
            &w.gm,
            &NewTable {
                name: "Crew".to_string(),
                ..NewTable::default()
            },
        )
        .unwrap();
        let new = NewEntry {
            text: "the Rust Crows".to_string(),
            weight: None,
        };
        add_entry(&w.conn, &w.gm, crew.id, &new).unwrap();
        table(&w.conn, &w.gm, road.id).unwrap()
    }

    #[test]
    fn players_cannot_see_or_roll_encounters() {
        let w = world();
        let road = road(&w);
        assert!(matches!(
            tables(&w.conn, &w.player),
            Err(ServiceError::Forbidden)
        ));
        let request = RollRequest {
            table: road.id,
            ..RollRequest::default()
        };
        assert!(matches!(
            roll(&w.conn, &w.player, &request, &mut RandomRoller),
            Err(ServiceError::Forbidden)
        ));
        assert!(matches!(
            seed(&w.conn, &w.player, None),
            Err(ServiceError::Forbidden)
        ));
    }

    #[test]
    fn names_are_unique_ignoring_case_and_entries_need_text_and_weight() {
        let w = world();
        let road = road(&w);
        let named = |name: &str| NewTable {
            name: name.to_string(),
            ..NewTable::default()
        };
        assert!(create_table(&w.conn, &w.gm, &named("road")).is_err());
        assert!(create_table(&w.conn, &w.gm, &named(" ")).is_err());
        assert!(create_table(&w.conn, &w.gm, &named("A {b}")).is_err());
        let rename = |name: &str| TableChange {
            name: Some(name.to_string()),
            description: None,
        };
        assert!(update_table(&w.conn, &w.gm, road.id, &rename("CREW")).is_err());
        let renamed = update_table(&w.conn, &w.gm, road.id, &rename("ROAD")).unwrap();
        assert_eq!(
            (renamed.name.as_str(), renamed.description.as_str()),
            ("ROAD", "by day")
        );

        let entry = road.entries[0].id;
        let zero = EntryChange {
            weight: Some(0),
            text: None,
        };
        assert!(update_entry(&w.conn, &w.gm, entry, &zero).is_err());
        let weight = EntryChange {
            weight: Some(5),
            text: None,
        };
        let changed = update_entry(&w.conn, &w.gm, entry, &weight).unwrap();
        assert_eq!(
            (changed.text.as_str(), changed.weight),
            ("{Crew} block the road", 5)
        );
        let empty = NewEntry {
            text: "  ".to_string(),
            weight: None,
        };
        assert!(add_entry(&w.conn, &w.gm, road.id, &empty).is_err());
    }

    #[test]
    fn a_roll_fills_in_named_tables() {
        let w = world();
        let road = road(&w);
        let request = RollRequest {
            table: road.id,
            ..RollRequest::default()
        };
        // 2 of 3 falls on the first entry (weight 2); then the crew table.
        let mut roller = rusted_punk::SequenceRoller::new(vec![2, 1]);
        let rolled = roll(&w.conn, &w.gm, &request, &mut roller).unwrap();
        assert_eq!((rolled.roll, rolled.total), (2, 3));
        assert_eq!(rolled.text, "the Rust Crows block the road");
        assert_eq!(rolled.nsc, None);
        assert_eq!(rolled.news, None);
    }

    #[test]
    fn a_roll_with_an_nsc_keeps_it_gm_only_with_the_encounter_in_its_notes() {
        let w = world();
        let road = road(&w);
        let request = RollRequest {
            table: road.id,
            nsc: Some(NscRequest {
                name: "{Crew} scout".to_string(),
                role: "Nomad".to_string(),
            }),
            ..RollRequest::default()
        };
        let rolled = roll(&w.conn, &w.gm, &request, &mut RandomRoller).unwrap();
        let nsc = rolled.nsc.unwrap();
        assert_eq!(nsc.name, "the Rust Crows scout");
        assert!((18..=36).contains(&nsc.age));
        let object = repo::get_object(&w.conn, nsc.id).unwrap().unwrap();
        assert_eq!(object.kind, ObjectKind::Nsc);
        assert_eq!(object.visibility, Visibility::GmOnly);
        assert_eq!(object.character().unwrap().role, "Nomad");
        assert!(object.gm_notes.contains(&rolled.text));
        assert!(object.gm_notes.contains("Lifepath:"));
    }

    #[test]
    fn an_nsc_without_a_name_table_is_a_stranger() {
        let w = world();
        let road = road(&w);
        let request = RollRequest {
            table: road.id,
            nsc: Some(NscRequest::default()),
            ..RollRequest::default()
        };
        let rolled = roll(&w.conn, &w.gm, &request, &mut RandomRoller).unwrap();
        assert_eq!(rolled.nsc.unwrap().name, "Stranger");
    }

    #[test]
    fn a_roll_at_a_place_tells_what_people_there_know() {
        let w = world();
        let road = road(&w);
        let campaign: CampaignId = w.gm.campaign;
        let place = news_store::create_place(&w.conn, campaign, None, "Saltmarsh", "").unwrap();
        let month = Month::new(2002, 3).unwrap();
        for i in 0..7 {
            news_store::create_event(&w.conn, campaign, place.id, month, &format!("event {i}"), 5)
                .unwrap();
        }
        let request = RollRequest {
            table: road.id,
            place: Some(place.id),
            ..RollRequest::default()
        };
        let rolled = roll(&w.conn, &w.gm, &request, &mut RandomRoller).unwrap();
        let news = rolled.news.unwrap();
        assert_eq!(news.month, month);
        assert_eq!(news.place.name, "Saltmarsh");
        assert_eq!(news.known.len(), NEWS_SHOWN);
    }

    #[test]
    fn a_roll_at_a_place_without_any_news_has_none() {
        let w = world();
        let road = road(&w);
        let place =
            news_store::create_place(&w.conn, w.gm.campaign, None, "Saltmarsh", "").unwrap();
        let request = RollRequest {
            table: road.id,
            place: Some(place.id),
            ..RollRequest::default()
        };
        let rolled = roll(&w.conn, &w.gm, &request, &mut RandomRoller).unwrap();
        assert_eq!(rolled.news, None);
        let unknown = RollRequest {
            place: Some(PlaceId(place.id.0 + 1)),
            month: Some(Month::new(2002, 1).unwrap()),
            ..request
        };
        assert!(matches!(
            roll(&w.conn, &w.gm, &unknown, &mut RandomRoller),
            Err(ServiceError::NotFound)
        ));
    }

    #[test]
    fn rolling_an_empty_table_is_refused() {
        let w = world();
        let empty = create_table(
            &w.conn,
            &w.gm,
            &NewTable {
                name: "Empty".to_string(),
                ..NewTable::default()
            },
        )
        .unwrap();
        let request = RollRequest {
            table: empty.id,
            ..RollRequest::default()
        };
        assert!(matches!(
            roll(&w.conn, &w.gm, &request, &mut RandomRoller),
            Err(ServiceError::BadRequest(_))
        ));
    }

    #[test]
    fn the_starter_tables_seed_once() {
        let w = world();
        let first = seed(&w.conn, &w.gm, None).unwrap();
        assert!(!first.added.is_empty());
        assert!(first.skipped.is_empty());
        let again = seed(&w.conn, &w.gm, None).unwrap();
        assert!(again.added.is_empty());
        assert_eq!(again.skipped.len(), first.added.len());
        for table in tables(&w.conn, &w.gm).unwrap() {
            let request = RollRequest {
                table: table.id,
                ..RollRequest::default()
            };
            let rolled = roll(&w.conn, &w.gm, &request, &mut RandomRoller).unwrap();
            assert!(!rolled.text.contains('{'), "{}", rolled.text);
        }
    }
}
