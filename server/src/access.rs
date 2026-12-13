//! Who may do what (#47 S4): one [`authorize`] for every request, pure and
//! without database access, so the whole rule set fits in one test table.
//!
//! The rules, per object:
//! - The GM of the campaign may do everything.
//! - The owner (a player) may see the sheet and edit it, unless the object is
//!   `gm_only`. Hidden facts and GM notes stay out of their view
//!   ([`crate::view`]).
//! - Other players see the outside (name and appearance) of `group` objects,
//!   nothing of the others.
//! - Users act only inside the campaign of their [`Actor`]; anything in
//!   another campaign is denied.

use crate::model::{CampaignId, Object, Role, UserId, Visibility};
use crate::repo::{self, RepoResult};
use rusqlite::Connection;
use std::fmt;

/// A user acting in one campaign, with their role there. Every request
/// carries one; there is no way to act outside a campaign membership.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Actor {
    pub user: UserId,
    pub campaign: CampaignId,
    pub role: Role,
}

impl Actor {
    /// `None` if the user is not a member of the campaign.
    pub fn load(
        conn: &Connection,
        user: UserId,
        campaign: CampaignId,
    ) -> RepoResult<Option<Actor>> {
        let role = repo::role_in_campaign(conn, user, campaign)?;
        Ok(role.map(|role| Actor {
            user,
            campaign,
            role,
        }))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    // On a campaign.
    /// See which objects the campaign holds (each still filtered by `ViewOutside`).
    ListObjects,
    CreateObject,
    ManageMembers,
    /// The GM's session prep (news tracker #35): read and change it.
    PrepareSession,

    // On an object.
    /// Name and appearance only.
    ViewOutside,
    /// The whole object without hidden facts and GM notes.
    ViewSheet,
    /// Everything, hidden facts and GM notes included.
    ViewSecrets,
    /// Change the object's data. Whoever writes back a player's edit must keep
    /// the hidden facts the player never saw.
    Edit,
    /// Change GM notes, hidden facts, visibility or owner.
    ManageSecrets,
    Delete,
}

impl Action {
    pub const ALL: &'static [Action] = &[
        Action::ListObjects,
        Action::CreateObject,
        Action::ManageMembers,
        Action::PrepareSession,
        Action::ViewOutside,
        Action::ViewSheet,
        Action::ViewSecrets,
        Action::Edit,
        Action::ManageSecrets,
        Action::Delete,
    ];

    fn is_on_object(self) -> bool {
        !matches!(
            self,
            Action::ListObjects
                | Action::CreateObject
                | Action::ManageMembers
                | Action::PrepareSession
        )
    }
}

/// What an action is done to. An object is described by the three fields the
/// rules look at, so callers and tests need no full [`Object`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resource {
    Campaign(CampaignId),
    Object {
        campaign: CampaignId,
        owner: UserId,
        visibility: Visibility,
    },
}

impl Resource {
    pub fn object(object: &Object) -> Resource {
        Resource::Object {
            campaign: object.campaign_id,
            owner: object.owner_id,
            visibility: object.visibility,
        }
    }
}

/// The request is not allowed. Front doors should answer "not found" for
/// objects, so a refusal does not confirm that a hidden object exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Denied;

impl fmt::Display for Denied {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not allowed")
    }
}

impl std::error::Error for Denied {}

pub fn authorize(actor: &Actor, action: Action, resource: Resource) -> Result<(), Denied> {
    let allowed = match resource {
        Resource::Campaign(campaign) => {
            campaign == actor.campaign
                && !action.is_on_object()
                && campaign_rule(actor.role, action)
        }
        Resource::Object {
            campaign,
            owner,
            visibility,
        } => {
            campaign == actor.campaign
                && action.is_on_object()
                && object_rule(relation(actor, owner), visibility, action)
        }
    };
    if allowed {
        Ok(())
    } else {
        Err(Denied)
    }
}

fn campaign_rule(role: Role, action: Action) -> bool {
    match action {
        Action::ListObjects => true,
        _ => role == Role::Gm,
    }
}

/// How the actor stands to an object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Relation {
    Gm,
    Owner,
    OtherPlayer,
}

fn relation(actor: &Actor, owner: UserId) -> Relation {
    match actor.role {
        Role::Gm => Relation::Gm,
        Role::Player if actor.user == owner => Relation::Owner,
        Role::Player => Relation::OtherPlayer,
    }
}

fn object_rule(relation: Relation, visibility: Visibility, action: Action) -> bool {
    match relation {
        Relation::Gm => true,
        Relation::Owner => {
            visibility != Visibility::GmOnly
                && matches!(
                    action,
                    Action::ViewOutside | Action::ViewSheet | Action::Edit
                )
        }
        Relation::OtherPlayer => visibility == Visibility::Group && action == Action::ViewOutside,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use Action::*;
    use Visibility::*;

    const CAMPAIGN: CampaignId = CampaignId(1);
    const OTHER_CAMPAIGN: CampaignId = CampaignId(2);
    const GM: UserId = UserId(10);
    const OWNER: UserId = UserId(20);
    const OTHER: UserId = UserId(30);

    fn actor(user: UserId, role: Role) -> Actor {
        Actor {
            user,
            campaign: CAMPAIGN,
            role,
        }
    }

    fn object(owner: UserId, visibility: Visibility) -> Resource {
        Resource::Object {
            campaign: CAMPAIGN,
            owner,
            visibility,
        }
    }

    fn allowed(actor: Actor, action: Action, resource: Resource) -> bool {
        authorize(&actor, action, resource).is_ok()
    }

    const OBJECT_ACTIONS: [Action; 6] = [
        ViewOutside,
        ViewSheet,
        ViewSecrets,
        Edit,
        ManageSecrets,
        Delete,
    ];

    /// The full table for a player-owned object: who × visibility × action.
    /// Columns follow `OBJECT_ACTIONS`.
    #[test]
    fn object_rules_table() {
        let y = true;
        let n = false;
        #[rustfmt::skip]
        let table: [(&str, Actor, Visibility, [bool; 6]); 9] = [
            //                                          outside sheet secrets edit  manage delete
            ("gm",    actor(GM, Role::Gm),        GmOnly,     [y,      y,    y,      y,    y,     y]),
            ("gm",    actor(GM, Role::Gm),        OwnerAndGm, [y,      y,    y,      y,    y,     y]),
            ("gm",    actor(GM, Role::Gm),        Group,      [y,      y,    y,      y,    y,     y]),
            ("owner", actor(OWNER, Role::Player), GmOnly,     [n,      n,    n,      n,    n,     n]),
            ("owner", actor(OWNER, Role::Player), OwnerAndGm, [y,      y,    n,      y,    n,     n]),
            ("owner", actor(OWNER, Role::Player), Group,      [y,      y,    n,      y,    n,     n]),
            ("other", actor(OTHER, Role::Player), GmOnly,     [n,      n,    n,      n,    n,     n]),
            ("other", actor(OTHER, Role::Player), OwnerAndGm, [n,      n,    n,      n,    n,     n]),
            ("other", actor(OTHER, Role::Player), Group,      [y,      n,    n,      n,    n,     n]),
        ];
        for (who, actor, visibility, expected) in table {
            for (action, expected) in OBJECT_ACTIONS.into_iter().zip(expected) {
                assert_eq!(
                    allowed(actor, action, object(OWNER, visibility)),
                    expected,
                    "{who} {action:?} on a {visibility:?} object"
                );
            }
        }
    }

    #[test]
    fn gm_owned_objects_are_hidden_from_players_unless_group() {
        let player = actor(OWNER, Role::Player);
        for action in OBJECT_ACTIONS {
            let expected = action == ViewOutside;
            assert_eq!(
                allowed(player, action, object(GM, Group)),
                expected,
                "{action:?}"
            );
            assert!(
                !allowed(player, action, object(GM, OwnerAndGm)),
                "{action:?}"
            );
            assert!(!allowed(player, action, object(GM, GmOnly)), "{action:?}");
        }
    }

    /// For a GM the role decides, not who owns the object.
    #[test]
    fn a_gm_owning_an_object_is_still_a_gm() {
        let gm = actor(GM, Role::Gm);
        for action in OBJECT_ACTIONS {
            assert!(allowed(gm, action, object(GM, GmOnly)), "{action:?}");
        }
    }

    #[test]
    fn campaign_rules_table() {
        #[rustfmt::skip]
        let table = [
            // action          gm     player
            (ListObjects,   true,  true),
            (CreateObject,  true,  false),
            (ManageMembers, true,  false),
            (PrepareSession, true, false),
        ];
        for (action, gm, player) in table {
            let campaign = Resource::Campaign(CAMPAIGN);
            assert_eq!(
                allowed(actor(GM, Role::Gm), action, campaign),
                gm,
                "gm {action:?}"
            );
            assert_eq!(
                allowed(actor(OWNER, Role::Player), action, campaign),
                player,
                "player {action:?}"
            );
        }
    }

    #[test]
    fn nothing_is_allowed_in_another_campaign() {
        let elsewhere = Resource::Object {
            campaign: OTHER_CAMPAIGN,
            owner: OWNER,
            visibility: Group,
        };
        for &action in Action::ALL {
            for actor in [actor(GM, Role::Gm), actor(OWNER, Role::Player)] {
                assert_eq!(authorize(&actor, action, elsewhere), Err(Denied));
                assert_eq!(
                    authorize(&actor, action, Resource::Campaign(OTHER_CAMPAIGN)),
                    Err(Denied)
                );
            }
        }
    }

    #[test]
    fn actions_on_the_wrong_resource_are_denied() {
        let gm = actor(GM, Role::Gm);
        for &action in Action::ALL {
            let on_campaign = allowed(gm, action, Resource::Campaign(CAMPAIGN));
            let on_object = allowed(gm, action, object(OWNER, Group));
            assert_ne!(
                on_campaign, on_object,
                "{action:?} must fit exactly one resource"
            );
        }
    }

    #[test]
    fn actors_come_from_memberships() {
        let conn = db::open_in_memory().unwrap();
        let campaign = repo::create_campaign(&conn, "Desaster").unwrap().id;
        let other = repo::create_campaign(&conn, "Anderswo").unwrap().id;
        let user = repo::create_user(&conn, "anna").unwrap().id;
        repo::set_membership(&conn, user, campaign, Role::Player).unwrap();

        assert_eq!(
            Actor::load(&conn, user, campaign).unwrap(),
            Some(Actor {
                user,
                campaign,
                role: Role::Player
            })
        );
        assert_eq!(Actor::load(&conn, user, other).unwrap(), None);
    }
}
