//! Storage of users, campaigns, memberships and objects: plain functions on a
//! `rusqlite::Connection`.
//!
//! This layer checks no permissions and returns objects with all their
//! secrets. Callers go through [`crate::access::authorize`] and
//! [`crate::view::view`] before anything reaches a user.

use crate::model::{
    Campaign, CampaignId, FactPath, Membership, NewObject, Object, ObjectId, ObjectKind, Role,
    User, UserId,
};
use rusqlite::{params, Connection, OptionalExtension, Row};
use std::collections::BTreeSet;
use std::fmt;

#[derive(Debug)]
pub enum RepoError {
    Sqlite(rusqlite::Error),
    Json(serde_json::Error),
    /// The row to change or delete does not exist.
    NotFound,
}

impl fmt::Display for RepoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RepoError::Sqlite(e) => write!(f, "database error: {e}"),
            RepoError::Json(e) => write!(f, "cannot convert object data: {e}"),
            RepoError::NotFound => f.write_str("not found"),
        }
    }
}

impl std::error::Error for RepoError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            RepoError::Sqlite(e) => Some(e),
            RepoError::Json(e) => Some(e),
            RepoError::NotFound => None,
        }
    }
}

impl From<rusqlite::Error> for RepoError {
    fn from(e: rusqlite::Error) -> Self {
        RepoError::Sqlite(e)
    }
}

impl From<serde_json::Error> for RepoError {
    fn from(e: serde_json::Error) -> Self {
        RepoError::Json(e)
    }
}

pub type RepoResult<T> = Result<T, RepoError>;

fn found(changed_rows: usize) -> RepoResult<()> {
    if changed_rows == 0 {
        Err(RepoError::NotFound)
    } else {
        Ok(())
    }
}

// ---------------------------------------------------------------- users

/// Fails with a constraint error if the name is empty or already taken.
pub fn create_user(conn: &Connection, name: &str) -> RepoResult<User> {
    let user = conn.query_row(
        "INSERT INTO users (name) VALUES (?1) RETURNING id, name, created_at",
        [name],
        user_from_row,
    )?;
    Ok(user)
}

pub fn get_user(conn: &Connection, id: UserId) -> RepoResult<Option<User>> {
    let user = conn
        .query_row(
            "SELECT id, name, created_at FROM users WHERE id = ?1",
            [id],
            user_from_row,
        )
        .optional()?;
    Ok(user)
}

pub fn find_user_by_name(conn: &Connection, name: &str) -> RepoResult<Option<User>> {
    let user = conn
        .query_row(
            "SELECT id, name, created_at FROM users WHERE name = ?1",
            [name],
            user_from_row,
        )
        .optional()?;
    Ok(user)
}

fn user_from_row(row: &Row) -> rusqlite::Result<User> {
    Ok(User {
        id: row.get(0)?,
        name: row.get(1)?,
        created_at: row.get(2)?,
    })
}

// ---------------------------------------------------------------- campaigns

pub fn create_campaign(conn: &Connection, name: &str) -> RepoResult<Campaign> {
    let campaign = conn.query_row(
        "INSERT INTO campaigns (name) VALUES (?1) RETURNING id, name, created_at",
        [name],
        campaign_from_row,
    )?;
    Ok(campaign)
}

pub fn get_campaign(conn: &Connection, id: CampaignId) -> RepoResult<Option<Campaign>> {
    let campaign = conn
        .query_row(
            "SELECT id, name, created_at FROM campaigns WHERE id = ?1",
            [id],
            campaign_from_row,
        )
        .optional()?;
    Ok(campaign)
}

/// The campaigns the user belongs to, with the user's role in each, by name.
pub fn campaigns_of_user(conn: &Connection, user: UserId) -> RepoResult<Vec<(Campaign, Role)>> {
    let mut stmt = conn.prepare(
        "SELECT c.id, c.name, c.created_at, m.role
         FROM campaigns c JOIN memberships m ON m.campaign_id = c.id
         WHERE m.user_id = ?1
         ORDER BY c.name, c.id",
    )?;
    let rows = stmt.query_map([user], |row| Ok((campaign_from_row(row)?, row.get(3)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn campaign_from_row(row: &Row) -> rusqlite::Result<Campaign> {
    Ok(Campaign {
        id: row.get(0)?,
        name: row.get(1)?,
        created_at: row.get(2)?,
    })
}

// ---------------------------------------------------------------- memberships

/// Adds the user to the campaign, or changes their role if already a member.
pub fn set_membership(
    conn: &Connection,
    user: UserId,
    campaign: CampaignId,
    role: Role,
) -> RepoResult<Membership> {
    conn.execute(
        "INSERT INTO memberships (user_id, campaign_id, role) VALUES (?1, ?2, ?3)
         ON CONFLICT (user_id, campaign_id) DO UPDATE SET role = excluded.role",
        params![user, campaign, role],
    )?;
    Ok(Membership {
        user_id: user,
        campaign_id: campaign,
        role,
    })
}

/// Fails with a constraint error while the user still owns objects in the
/// campaign: hand them to someone else first.
pub fn remove_membership(conn: &Connection, user: UserId, campaign: CampaignId) -> RepoResult<()> {
    let changed = conn.execute(
        "DELETE FROM memberships WHERE user_id = ?1 AND campaign_id = ?2",
        params![user, campaign],
    )?;
    found(changed)
}

/// `None` if the user is not a member of the campaign.
pub fn role_in_campaign(
    conn: &Connection,
    user: UserId,
    campaign: CampaignId,
) -> RepoResult<Option<Role>> {
    let role = conn
        .query_row(
            "SELECT role FROM memberships WHERE user_id = ?1 AND campaign_id = ?2",
            params![user, campaign],
            |row| row.get(0),
        )
        .optional()?;
    Ok(role)
}

/// The members of a campaign with their roles, GMs first, then by name.
pub fn members_of_campaign(
    conn: &Connection,
    campaign: CampaignId,
) -> RepoResult<Vec<(User, Role)>> {
    let mut stmt = conn.prepare(
        "SELECT u.id, u.name, u.created_at, m.role
         FROM users u JOIN memberships m ON m.user_id = u.id
         WHERE m.campaign_id = ?1
         ORDER BY m.role = 'player', u.name, u.id",
    )?;
    let rows = stmt.query_map([campaign], |row| Ok((user_from_row(row)?, row.get(3)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

// ---------------------------------------------------------------- objects

const OBJECT_COLUMNS: &str = "id, campaign_id, kind, owner_id, visibility, name, data, \
                              gm_notes, hidden_facts, created_at, updated_at";

/// Stores a new object under a fresh random id. Fails with a constraint error
/// if the owner is not a member of the campaign.
pub fn create_object(conn: &Connection, new: &NewObject) -> RepoResult<Object> {
    let sql = format!(
        "INSERT INTO objects (id, campaign_id, kind, owner_id, visibility, name, data, \
                              gm_notes, hidden_facts)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         RETURNING {OBJECT_COLUMNS}"
    );
    let object = conn.query_row(
        &sql,
        params![
            ObjectId::new_random(),
            new.campaign_id,
            new.kind,
            new.owner_id,
            new.visibility,
            new.name,
            serde_json::to_string(&new.data)?,
            new.gm_notes,
            hidden_facts_to_json(&new.hidden_facts)?,
        ],
        object_from_row,
    )?;
    Ok(object)
}

pub fn get_object(conn: &Connection, id: ObjectId) -> RepoResult<Option<Object>> {
    let sql = format!("SELECT {OBJECT_COLUMNS} FROM objects WHERE id = ?1");
    let object = conn.query_row(&sql, [id], object_from_row).optional()?;
    Ok(object)
}

/// All objects of a campaign (optionally of one kind), by kind and name.
/// Includes GM-only objects: filter with `authorize()` before showing them.
pub fn list_objects(
    conn: &Connection,
    campaign: CampaignId,
    kind: Option<ObjectKind>,
) -> RepoResult<Vec<Object>> {
    let sql = format!(
        "SELECT {OBJECT_COLUMNS} FROM objects
         WHERE campaign_id = ?1 AND (?2 IS NULL OR kind = ?2)
         ORDER BY kind, name, id"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params![campaign, kind], object_from_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Writes the changeable fields of `object` (owner, visibility, name, data,
/// GM notes, hidden facts) and returns the stored result with its new
/// `updated_at`. Id, campaign, kind and `created_at` never change.
pub fn update_object(conn: &Connection, object: &Object) -> RepoResult<Object> {
    let sql = format!(
        "UPDATE objects
         SET owner_id = ?2, visibility = ?3, name = ?4, data = ?5, gm_notes = ?6,
             hidden_facts = ?7, updated_at = datetime('now')
         WHERE id = ?1
         RETURNING {OBJECT_COLUMNS}"
    );
    let updated = conn
        .query_row(
            &sql,
            params![
                object.id,
                object.owner_id,
                object.visibility,
                object.name,
                serde_json::to_string(&object.data)?,
                object.gm_notes,
                hidden_facts_to_json(&object.hidden_facts)?,
            ],
            object_from_row,
        )
        .optional()?;
    updated.ok_or(RepoError::NotFound)
}

pub fn delete_object(conn: &Connection, id: ObjectId) -> RepoResult<()> {
    let changed = conn.execute("DELETE FROM objects WHERE id = ?1", [id])?;
    found(changed)
}

fn hidden_facts_to_json(facts: &BTreeSet<FactPath>) -> serde_json::Result<String> {
    serde_json::to_string(facts)
}

/// Parses a JSON text column; a broken value is a conversion error of that column.
fn json_column<T: serde::de::DeserializeOwned>(row: &Row, index: usize) -> rusqlite::Result<T> {
    let text: String = row.get(index)?;
    serde_json::from_str(&text).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(index, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn object_from_row(row: &Row) -> rusqlite::Result<Object> {
    Ok(Object {
        id: row.get(0)?,
        campaign_id: row.get(1)?,
        kind: row.get(2)?,
        owner_id: row.get(3)?,
        visibility: row.get(4)?,
        name: row.get(5)?,
        data: json_column(row, 6)?,
        gm_notes: row.get(7)?,
        hidden_facts: json_column(row, 8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use crate::model::Visibility;
    use rusted_punk::{Character, ConstructorAttributes, Item, Weapon};
    use serde_json::json;

    struct Table {
        conn: Connection,
        campaign: CampaignId,
        gm: UserId,
        player: UserId,
    }

    /// A campaign with one GM and one player.
    fn table() -> Table {
        let conn = db::open_in_memory().unwrap();
        let campaign = create_campaign(&conn, "Desaster").unwrap().id;
        let gm = create_user(&conn, "gm").unwrap().id;
        let player = create_user(&conn, "anna").unwrap().id;
        set_membership(&conn, gm, campaign, Role::Gm).unwrap();
        set_membership(&conn, player, campaign, Role::Player).unwrap();
        Table {
            conn,
            campaign,
            gm,
            player,
        }
    }

    fn character(name: &str) -> Character {
        let mut character = Character::new(
            name.to_string(),
            "Nomad".to_string(),
            27,
            ConstructorAttributes {
                att: 4,
                mov: 7,
                coo: 6,
                emp: 5,
                luck: 6,
                int: 5,
                body: 8,
                refl: 7,
                tec: 6,
            },
        );
        character.current_damage = 3;
        character
            .inventory
            .push(Box::new(Weapon::catalog().remove(0)));
        character.inventory.push(Box::new(Item::new(
            None,
            "Wasserflasche".to_string(),
            1,
            1000,
            0,
            String::new(),
        )));
        character
    }

    fn note(t: &Table, owner: UserId, name: &str, visibility: Visibility) -> NewObject {
        NewObject {
            campaign_id: t.campaign,
            kind: ObjectKind::Nsc,
            owner_id: owner,
            visibility,
            name: name.to_string(),
            data: json!({ "name": name }),
            gm_notes: String::new(),
            hidden_facts: BTreeSet::new(),
        }
    }

    fn is_constraint_error(err: &RepoError) -> bool {
        matches!(
            err,
            RepoError::Sqlite(rusqlite::Error::SqliteFailure(e, _))
                if e.code == rusqlite::ErrorCode::ConstraintViolation
        )
    }

    #[test]
    fn users_are_created_and_found() {
        let conn = db::open_in_memory().unwrap();
        let rex = create_user(&conn, "rex").unwrap();
        assert_eq!(get_user(&conn, rex.id).unwrap(), Some(rex.clone()));
        assert_eq!(find_user_by_name(&conn, "rex").unwrap(), Some(rex));
        assert_eq!(find_user_by_name(&conn, "nobody").unwrap(), None);
        assert_eq!(get_user(&conn, UserId(999)).unwrap(), None);
    }

    #[test]
    fn user_names_are_unique_and_not_empty() {
        let conn = db::open_in_memory().unwrap();
        create_user(&conn, "rex").unwrap();
        assert!(is_constraint_error(&create_user(&conn, "rex").unwrap_err()));
        assert!(is_constraint_error(&create_user(&conn, "").unwrap_err()));
    }

    #[test]
    fn roles_are_per_campaign() {
        let t = table();
        let other = create_campaign(&t.conn, "Night City").unwrap();
        // The GM of one campaign plays in another.
        set_membership(&t.conn, t.gm, other.id, Role::Player).unwrap();
        assert_eq!(
            role_in_campaign(&t.conn, t.gm, t.campaign).unwrap(),
            Some(Role::Gm)
        );
        assert_eq!(
            role_in_campaign(&t.conn, t.gm, other.id).unwrap(),
            Some(Role::Player)
        );
        assert_eq!(role_in_campaign(&t.conn, t.player, other.id).unwrap(), None);

        let campaigns = campaigns_of_user(&t.conn, t.gm).unwrap();
        let summary: Vec<_> = campaigns
            .iter()
            .map(|(c, role)| (c.name.as_str(), *role))
            .collect();
        assert_eq!(
            summary,
            [("Desaster", Role::Gm), ("Night City", Role::Player)]
        );
    }

    #[test]
    fn set_membership_changes_the_role() {
        let t = table();
        set_membership(&t.conn, t.player, t.campaign, Role::Gm).unwrap();
        assert_eq!(
            role_in_campaign(&t.conn, t.player, t.campaign).unwrap(),
            Some(Role::Gm)
        );
        assert_eq!(members_of_campaign(&t.conn, t.campaign).unwrap().len(), 2);
    }

    #[test]
    fn members_are_listed_gm_first() {
        let t = table();
        let bea = create_user(&t.conn, "bea").unwrap();
        set_membership(&t.conn, bea.id, t.campaign, Role::Player).unwrap();
        let members = members_of_campaign(&t.conn, t.campaign).unwrap();
        let summary: Vec<_> = members
            .iter()
            .map(|(u, role)| (u.name.as_str(), *role))
            .collect();
        assert_eq!(
            summary,
            [
                ("gm", Role::Gm),
                ("anna", Role::Player),
                ("bea", Role::Player)
            ]
        );
    }

    #[test]
    fn removing_a_membership() {
        let t = table();
        remove_membership(&t.conn, t.player, t.campaign).unwrap();
        assert_eq!(
            role_in_campaign(&t.conn, t.player, t.campaign).unwrap(),
            None
        );
        assert!(matches!(
            remove_membership(&t.conn, t.player, t.campaign),
            Err(RepoError::NotFound)
        ));
    }

    #[test]
    fn character_object_round_trip() {
        let t = table();
        let rex = character("Rex");
        let new = NewObject::from_character(
            t.campaign,
            ObjectKind::Character,
            t.player,
            Visibility::OwnerAndGm,
            &rex,
        )
        .unwrap();
        let stored = create_object(&t.conn, &new).unwrap();
        assert_eq!(stored.name, "Rex");
        assert_eq!(stored.owner_id, t.player);

        let loaded = get_object(&t.conn, stored.id).unwrap().unwrap();
        assert_eq!(loaded, stored);
        assert_eq!(loaded.character().unwrap(), rex);
    }

    #[test]
    fn secrets_are_stored_with_the_object() {
        let t = table();
        let mut new = note(&t, t.gm, "Händler", Visibility::Group);
        new.gm_notes = "Arbeitet für die Gilde".to_string();
        new.hidden_facts = [
            FactPath::new("/loyalty").unwrap(),
            FactPath::new("/inventory/items/0/data/reliability").unwrap(),
        ]
        .into();
        let stored = create_object(&t.conn, &new).unwrap();
        let loaded = get_object(&t.conn, stored.id).unwrap().unwrap();
        assert_eq!(loaded.gm_notes, new.gm_notes);
        assert_eq!(loaded.hidden_facts, new.hidden_facts);
    }

    #[test]
    fn owner_must_be_a_member_of_the_campaign() {
        let t = table();
        let stranger = create_user(&t.conn, "stranger").unwrap();
        let err =
            create_object(&t.conn, &note(&t, stranger.id, "X", Visibility::Group)).unwrap_err();
        assert!(is_constraint_error(&err));
    }

    #[test]
    fn owners_cannot_leave_while_they_own_objects() {
        let t = table();
        let object = create_object(&t.conn, &note(&t, t.player, "X", Visibility::Group)).unwrap();
        let err = remove_membership(&t.conn, t.player, t.campaign).unwrap_err();
        assert!(is_constraint_error(&err));

        let mut handed_over = object;
        handed_over.owner_id = t.gm;
        update_object(&t.conn, &handed_over).unwrap();
        remove_membership(&t.conn, t.player, t.campaign).unwrap();
    }

    #[test]
    fn listing_filters_by_campaign_and_kind() {
        let t = table();
        let other = create_campaign(&t.conn, "Night City").unwrap();
        set_membership(&t.conn, t.gm, other.id, Role::Gm).unwrap();

        let rex = NewObject::from_character(
            t.campaign,
            ObjectKind::Character,
            t.player,
            Visibility::OwnerAndGm,
            &character("Rex"),
        )
        .unwrap();
        create_object(&t.conn, &rex).unwrap();
        create_object(&t.conn, &note(&t, t.gm, "Zora", Visibility::GmOnly)).unwrap();
        create_object(&t.conn, &note(&t, t.gm, "Abel", Visibility::Group)).unwrap();
        let mut elsewhere = note(&t, t.gm, "Elsewhere", Visibility::Group);
        elsewhere.campaign_id = other.id;
        create_object(&t.conn, &elsewhere).unwrap();

        let names = |kind| -> Vec<String> {
            list_objects(&t.conn, t.campaign, kind)
                .unwrap()
                .into_iter()
                .map(|o| o.name)
                .collect()
        };
        // The repository does not filter by visibility: GM-only objects are listed.
        assert_eq!(names(None), ["Rex", "Abel", "Zora"]);
        assert_eq!(names(Some(ObjectKind::Nsc)), ["Abel", "Zora"]);
        assert_eq!(names(Some(ObjectKind::Character)), ["Rex"]);
    }

    #[test]
    fn update_changes_the_changeable_fields() {
        let t = table();
        let mut object = create_object(
            &t.conn,
            &NewObject::from_character(
                t.campaign,
                ObjectKind::Nsc,
                t.gm,
                Visibility::GmOnly,
                &character("Rex"),
            )
            .unwrap(),
        )
        .unwrap();

        let mut rex = object.character().unwrap();
        rex.name = "Rex der Zweite".to_string();
        rex.current_damage = 7;
        object.set_character(&rex).unwrap();
        object.visibility = Visibility::Group;
        object.gm_notes = "Lügt".to_string();
        object
            .hidden_facts
            .insert(FactPath::new("/current_damage").unwrap());
        object.owner_id = t.player;

        let updated = update_object(&t.conn, &object).unwrap();
        assert_eq!(
            get_object(&t.conn, object.id).unwrap(),
            Some(updated.clone())
        );
        assert_eq!(updated.name, "Rex der Zweite");
        assert_eq!(updated.character().unwrap(), rex);
        assert_eq!(updated.visibility, Visibility::Group);
        assert_eq!(updated.gm_notes, "Lügt");
        assert_eq!(updated.hidden_facts.len(), 1);
        assert_eq!(updated.owner_id, t.player);
        assert_eq!(updated.created_at, object.created_at);
    }

    #[test]
    fn update_and_delete_of_a_missing_object_are_not_found() {
        let t = table();
        let object = create_object(&t.conn, &note(&t, t.gm, "X", Visibility::Group)).unwrap();
        delete_object(&t.conn, object.id).unwrap();
        assert_eq!(get_object(&t.conn, object.id).unwrap(), None);
        assert!(matches!(
            delete_object(&t.conn, object.id),
            Err(RepoError::NotFound)
        ));
        assert!(matches!(
            update_object(&t.conn, &object),
            Err(RepoError::NotFound)
        ));
    }

    #[test]
    fn object_ids_are_random_uuids() {
        let t = table();
        let a = create_object(&t.conn, &note(&t, t.gm, "A", Visibility::Group)).unwrap();
        let b = create_object(&t.conn, &note(&t, t.gm, "B", Visibility::Group)).unwrap();
        assert_ne!(a.id, b.id);
        assert_eq!(a.id.0.get_version_num(), 4);
        let stored: String = t
            .conn
            .query_row("SELECT id FROM objects WHERE name = 'A'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(stored, a.id.to_string());
    }

    #[test]
    fn database_refuses_invalid_enum_values_and_json() {
        let t = table();
        let bad_role = t.conn.execute(
            "INSERT INTO memberships (user_id, campaign_id, role) VALUES (?1, ?2, 'admin')",
            params![create_user(&t.conn, "x").unwrap().id, t.campaign],
        );
        assert!(bad_role.is_err());

        let object = create_object(&t.conn, &note(&t, t.gm, "X", Visibility::Group)).unwrap();
        for (column, value) in [
            ("visibility", "'everyone'"),
            ("data", "'{not json'"),
            ("hidden_facts", "'{}'"),
        ] {
            let sql = format!("UPDATE objects SET {column} = {value} WHERE id = ?1");
            assert!(t.conn.execute(&sql, [object.id]).is_err(), "{column}");
        }
    }

    #[test]
    fn unknown_kind_in_the_database_is_an_error_not_a_panic() {
        let t = table();
        let object = create_object(&t.conn, &note(&t, t.gm, "X", Visibility::Group)).unwrap();
        t.conn
            .execute(
                "UPDATE objects SET kind = 'spaceship' WHERE id = ?1",
                [object.id],
            )
            .unwrap();
        assert!(get_object(&t.conn, object.id).is_err());
    }
}
