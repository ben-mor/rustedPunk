//! Local mode (#47 S5): no login yet (#48), so the server acts for one GM
//! user on the GM's own machine. Every request still carries that user and
//! goes through [`crate::access::authorize`]; the real login only has to
//! replace where the user comes from. [`crate::config`] makes sure local mode
//! listens on loopback only.

use crate::model::{CampaignId, NewObject, Object, ObjectKind, Role, UserId, Visibility};
use crate::repo::{self, RepoError, RepoResult};
use rusqlite::Connection;
use rusted_punk::Character;

/// The user local mode acts as.
pub const LOCAL_GM: &str = "gm";
/// Created on first start, so the GM has somewhere to put things.
pub const FIRST_CAMPAIGN: &str = "Desaster";

/// Finds or creates the local GM user and makes sure they run at least one
/// campaign. Safe to call on every start.
pub fn local_gm(conn: &Connection) -> RepoResult<UserId> {
    let user = match repo::find_user_by_name(conn, LOCAL_GM)? {
        Some(user) => user,
        None => repo::create_user(conn, LOCAL_GM)?,
    };
    let runs_a_campaign = repo::campaigns_of_user(conn, user.id)?
        .iter()
        .any(|(_, role)| *role == Role::Gm);
    if !runs_a_campaign {
        let campaign = repo::create_campaign(conn, FIRST_CAMPAIGN)?;
        repo::set_membership(conn, user.id, campaign.id, Role::Gm)?;
    }
    Ok(user.id)
}

/// The first campaign (by id) the GM runs; command-line imports go there.
pub fn gm_campaign(conn: &Connection, gm: UserId) -> RepoResult<CampaignId> {
    repo::campaigns_of_user(conn, gm)?
        .into_iter()
        .filter(|(_, role)| *role == Role::Gm)
        .map(|(campaign, _)| campaign.id)
        .min()
        .ok_or(RepoError::NotFound)
}

/// Adds the character as a GM-only NSC to the first campaign the GM runs
/// (by id). For `rusted-punk-server import`, until there are forms for it.
pub fn import_nsc(conn: &Connection, gm: UserId, character: &Character) -> RepoResult<Object> {
    let campaign = gm_campaign(conn, gm)?;
    let new =
        NewObject::from_character(campaign, ObjectKind::Nsc, gm, Visibility::GmOnly, character)?;
    repo::create_object(conn, &new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    #[test]
    fn first_start_creates_gm_and_campaign_later_starts_reuse_them() {
        let conn = db::open_in_memory().unwrap();
        let first = local_gm(&conn).unwrap();
        let second = local_gm(&conn).unwrap();
        assert_eq!(first, second);

        let campaigns = repo::campaigns_of_user(&conn, first).unwrap();
        assert_eq!(campaigns.len(), 1);
        assert_eq!(campaigns[0].0.name, FIRST_CAMPAIGN);
        assert_eq!(campaigns[0].1, Role::Gm);
    }

    #[test]
    fn imported_characters_become_gm_only_nscs_of_the_first_campaign() {
        let conn = db::open_in_memory().unwrap();
        let gm = local_gm(&conn).unwrap();
        let character = Character::new(
            "Rex".to_string(),
            "Nomad".to_string(),
            27,
            rusted_punk::ConstructorAttributes {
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

        let object = import_nsc(&conn, gm, &character).unwrap();
        assert_eq!(object.kind, ObjectKind::Nsc);
        assert_eq!(object.visibility, Visibility::GmOnly);
        assert_eq!(object.owner_id, gm);
        assert_eq!(object.character().unwrap(), character);
        let campaigns = repo::campaigns_of_user(&conn, gm).unwrap();
        assert_eq!(object.campaign_id, campaigns[0].0.id);
    }

    #[test]
    fn existing_gm_campaign_is_kept() {
        let conn = db::open_in_memory().unwrap();
        let user = repo::create_user(&conn, LOCAL_GM).unwrap();
        let campaign = repo::create_campaign(&conn, "Night City").unwrap();
        repo::set_membership(&conn, user.id, campaign.id, Role::Gm).unwrap();

        assert_eq!(local_gm(&conn).unwrap(), user.id);
        let campaigns = repo::campaigns_of_user(&conn, user.id).unwrap();
        assert_eq!(campaigns.len(), 1);
        assert_eq!(campaigns[0].0.name, "Night City");
    }
}
