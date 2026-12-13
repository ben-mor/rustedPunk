//! The service layer (#47 S5): what a user may ask the server for, shared by
//! both front doors (JSON API in [`crate::api`], HTML pages in
//! [`crate::web`]). Every function takes the acting user, checks the
//! membership and [`authorize`], and returns only [`view`]s, so no front door
//! can hand out an object's secrets by accident.

use crate::access::{authorize, Action, Actor, Resource};
use crate::model::{Campaign, CampaignId, ObjectId, ObjectKind, Role, UserId};
use crate::repo::{self, RepoError};
use crate::view::{self, ObjectView};
use rusqlite::Connection;
use serde::Serialize;
use std::fmt;

#[derive(Debug)]
pub enum ServiceError {
    /// Missing, or not for this user: the two look the same, so a refusal
    /// never confirms that a hidden object exists.
    NotFound,
    /// The user may see the campaign but not do this there.
    Forbidden,
    /// The request does not make sense, e.g. an empty text.
    BadRequest(String),
    Internal(RepoError),
}

impl fmt::Display for ServiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ServiceError::NotFound => f.write_str("not found"),
            ServiceError::Forbidden => f.write_str("not allowed"),
            ServiceError::BadRequest(why) => write!(f, "bad request: {why}"),
            ServiceError::Internal(e) => write!(f, "internal error: {e}"),
        }
    }
}

impl std::error::Error for ServiceError {}

impl From<RepoError> for ServiceError {
    fn from(e: RepoError) -> ServiceError {
        match e {
            RepoError::NotFound => ServiceError::NotFound,
            other => ServiceError::Internal(other),
        }
    }
}

pub type ServiceResult<T> = Result<T, ServiceError>;

/// A campaign as its member sees it in a list.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CampaignEntry {
    pub id: CampaignId,
    pub name: String,
    /// The user's role there.
    pub role: Role,
}

/// One line of an object list. The name is the one of the user's view, so a
/// hidden name stays hidden.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ObjectSummary {
    pub id: ObjectId,
    pub kind: ObjectKind,
    pub name: String,
}

pub fn my_campaigns(conn: &Connection, user: UserId) -> ServiceResult<Vec<CampaignEntry>> {
    let campaigns = repo::campaigns_of_user(conn, user)?;
    Ok(campaigns
        .into_iter()
        .map(|(campaign, role)| CampaignEntry {
            id: campaign.id,
            name: campaign.name,
            role,
        })
        .collect())
}

/// The user acting in the campaign. Not a member counts as not found.
pub fn actor(conn: &Connection, user: UserId, campaign: CampaignId) -> ServiceResult<Actor> {
    Actor::load(conn, user, campaign)?.ok_or(ServiceError::NotFound)
}

pub fn campaign(conn: &Connection, actor: &Actor) -> ServiceResult<Campaign> {
    repo::get_campaign(conn, actor.campaign)?.ok_or(ServiceError::NotFound)
}

/// The objects of the actor's campaign the actor may see at all, optionally
/// of one kind, by kind and name.
pub fn list_objects(
    conn: &Connection,
    actor: &Actor,
    kind: Option<ObjectKind>,
) -> ServiceResult<Vec<ObjectSummary>> {
    authorize(
        actor,
        Action::ListObjects,
        Resource::Campaign(actor.campaign),
    )
    .map_err(|_| ServiceError::Forbidden)?;
    let objects = repo::list_objects(conn, actor.campaign, kind)?;
    Ok(view::visible(actor, &objects)
        .iter()
        .map(|view| ObjectSummary {
            id: view.id(),
            kind: view.kind(),
            name: view.name().to_string(),
        })
        .collect())
}

/// The most the actor may see of one object of their campaign.
pub fn get_object(conn: &Connection, actor: &Actor, id: ObjectId) -> ServiceResult<ObjectView> {
    let object = repo::get_object(conn, id)?.ok_or(ServiceError::NotFound)?;
    view::view(actor, &object).ok_or(ServiceError::NotFound)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use crate::model::{NewObject, Visibility};
    use serde_json::json;
    use std::collections::BTreeSet;

    struct World {
        conn: Connection,
        campaign: CampaignId,
        gm: UserId,
        player: UserId,
        outsider: UserId,
    }

    fn world() -> World {
        let conn = db::open_in_memory().unwrap();
        let campaign = repo::create_campaign(&conn, "Desaster").unwrap().id;
        let gm = repo::create_user(&conn, "gm").unwrap().id;
        let player = repo::create_user(&conn, "player").unwrap().id;
        let outsider = repo::create_user(&conn, "outsider").unwrap().id;
        repo::set_membership(&conn, gm, campaign, Role::Gm).unwrap();
        repo::set_membership(&conn, player, campaign, Role::Player).unwrap();
        World {
            conn,
            campaign,
            gm,
            player,
            outsider,
        }
    }

    fn add(world: &World, kind: ObjectKind, name: &str, visibility: Visibility) -> ObjectId {
        let new = NewObject {
            campaign_id: world.campaign,
            kind,
            owner_id: world.gm,
            visibility,
            name: name.to_string(),
            data: json!({ "name": name }),
            gm_notes: String::new(),
            hidden_facts: BTreeSet::new(),
        };
        repo::create_object(&world.conn, &new).unwrap().id
    }

    fn names(list: &[ObjectSummary]) -> Vec<&str> {
        list.iter().map(|o| o.name.as_str()).collect()
    }

    #[test]
    fn non_members_find_nothing() {
        let world = world();
        assert!(matches!(
            actor(&world.conn, world.outsider, world.campaign),
            Err(ServiceError::NotFound)
        ));
        assert!(matches!(
            actor(&world.conn, world.gm, CampaignId(999)),
            Err(ServiceError::NotFound)
        ));
    }

    #[test]
    fn lists_hold_only_what_the_actor_may_see() {
        let world = world();
        add(&world, ObjectKind::Nsc, "Geheim", Visibility::GmOnly);
        add(&world, ObjectKind::Nsc, "Offen", Visibility::Group);
        add(&world, ObjectKind::Character, "Rex", Visibility::Group);

        let gm = actor(&world.conn, world.gm, world.campaign).unwrap();
        let player = actor(&world.conn, world.player, world.campaign).unwrap();

        assert_eq!(
            names(&list_objects(&world.conn, &gm, None).unwrap()),
            ["Rex", "Geheim", "Offen"]
        );
        assert_eq!(
            names(&list_objects(&world.conn, &player, None).unwrap()),
            ["Rex", "Offen"]
        );
        assert_eq!(
            names(&list_objects(&world.conn, &player, Some(ObjectKind::Nsc)).unwrap()),
            ["Offen"]
        );
    }

    #[test]
    fn a_hidden_object_is_as_missing_as_one_that_never_existed() {
        let world = world();
        let hidden = add(&world, ObjectKind::Nsc, "Geheim", Visibility::GmOnly);
        let player = actor(&world.conn, world.player, world.campaign).unwrap();

        assert!(matches!(
            get_object(&world.conn, &player, hidden),
            Err(ServiceError::NotFound)
        ));
        assert!(matches!(
            get_object(&world.conn, &player, ObjectId::new_random()),
            Err(ServiceError::NotFound)
        ));
    }

    #[test]
    fn objects_of_another_campaign_are_not_found_even_for_its_gm() {
        let world = world();
        let other = repo::create_campaign(&world.conn, "Night City").unwrap().id;
        repo::set_membership(&world.conn, world.gm, other, Role::Gm).unwrap();
        let id = add(&world, ObjectKind::Nsc, "Rex", Visibility::Group);
        let gm_elsewhere = actor(&world.conn, world.gm, other).unwrap();

        assert!(matches!(
            get_object(&world.conn, &gm_elsewhere, id),
            Err(ServiceError::NotFound)
        ));
    }

    #[test]
    fn my_campaigns_lists_role_per_campaign() {
        let world = world();
        let entries = my_campaigns(&world.conn, world.player).unwrap();
        assert_eq!(
            entries,
            [CampaignEntry {
                id: world.campaign,
                name: "Desaster".to_string(),
                role: Role::Player
            }]
        );
        assert!(my_campaigns(&world.conn, world.outsider)
            .unwrap()
            .is_empty());
    }
}
