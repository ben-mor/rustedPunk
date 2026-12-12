//! What a user gets to see of an object (#47 S4). Every object leaves the
//! server through [`view`], which asks [`authorize`] and picks one of three
//! shapes:
//!
//! - [`GmView`]: everything, GM notes and hidden facts included.
//! - [`SheetView`]: the object without GM notes and hidden facts, for the
//!   owner. Hidden facts are removed **without a trace**: no marker, no
//!   placeholder, no gap in arrays, and no `updated_at` (it would move when
//!   the GM changes a secret). A sheet with secrets has exactly the shape of
//!   one that never had any.
//! - [`OutsideView`]: name and appearance, for the other players.

use crate::access::{authorize, Action, Actor, Resource};
use crate::model::{CampaignId, FactPath, Object, ObjectId, ObjectKind, UserId, Visibility};
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::{BTreeSet, HashSet};

/// Serialized without a tag: the fields tell the shapes apart, and the JSON a
/// player gets carries no hint that a fuller view exists.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum ObjectView {
    Gm(GmView),
    Sheet(SheetView),
    Outside(OutsideView),
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GmView {
    pub id: ObjectId,
    pub campaign_id: CampaignId,
    pub kind: ObjectKind,
    pub owner_id: UserId,
    pub visibility: Visibility,
    pub name: String,
    pub data: Value,
    pub gm_notes: String,
    pub hidden_facts: BTreeSet<FactPath>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SheetView {
    pub id: ObjectId,
    pub campaign_id: CampaignId,
    pub kind: ObjectKind,
    pub owner_id: UserId,
    pub visibility: Visibility,
    pub name: String,
    pub data: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OutsideView {
    pub id: ObjectId,
    pub kind: ObjectKind,
    pub name: String,
    /// The `appearance` text of the data; empty if there is none or it is hidden.
    pub appearance: String,
}

impl ObjectView {
    pub fn id(&self) -> ObjectId {
        match self {
            ObjectView::Gm(v) => v.id,
            ObjectView::Sheet(v) => v.id,
            ObjectView::Outside(v) => v.id,
        }
    }

    pub fn kind(&self) -> ObjectKind {
        match self {
            ObjectView::Gm(v) => v.kind,
            ObjectView::Sheet(v) => v.kind,
            ObjectView::Outside(v) => v.kind,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            ObjectView::Gm(v) => &v.name,
            ObjectView::Sheet(v) => &v.name,
            ObjectView::Outside(v) => &v.name,
        }
    }
}

/// The most the actor may see of the object; `None` if nothing at all.
pub fn view(actor: &Actor, object: &Object) -> Option<ObjectView> {
    let resource = Resource::object(object);
    let may = |action| authorize(actor, action, resource).is_ok();
    if may(Action::ViewSecrets) {
        Some(ObjectView::Gm(gm_view(object)))
    } else if may(Action::ViewSheet) {
        Some(ObjectView::Sheet(sheet_view(object)))
    } else if may(Action::ViewOutside) {
        Some(ObjectView::Outside(outside_view(object)))
    } else {
        None
    }
}

/// The views of those objects the actor may see at all, in the given order.
pub fn visible(actor: &Actor, objects: &[Object]) -> Vec<ObjectView> {
    objects
        .iter()
        .filter_map(|object| view(actor, object))
        .collect()
}

pub fn gm_view(object: &Object) -> GmView {
    GmView {
        id: object.id,
        campaign_id: object.campaign_id,
        kind: object.kind,
        owner_id: object.owner_id,
        visibility: object.visibility,
        name: object.name.clone(),
        data: object.data.clone(),
        gm_notes: object.gm_notes.clone(),
        hidden_facts: object.hidden_facts.clone(),
        created_at: object.created_at.clone(),
        updated_at: object.updated_at.clone(),
    }
}

pub fn sheet_view(object: &Object) -> SheetView {
    SheetView {
        id: object.id,
        campaign_id: object.campaign_id,
        kind: object.kind,
        owner_id: object.owner_id,
        visibility: object.visibility,
        name: visible_name(object),
        data: without_hidden_facts(&object.data, &object.hidden_facts),
    }
}

pub fn outside_view(object: &Object) -> OutsideView {
    let data = without_hidden_facts(&object.data, &object.hidden_facts);
    let appearance = data
        .get("appearance")
        .and_then(Value::as_str)
        .unwrap_or_default();
    OutsideView {
        id: object.id,
        kind: object.kind,
        name: visible_name(object),
        appearance: appearance.to_string(),
    }
}

/// The `name` column repeats the name inside `data`; when that one is hidden,
/// the column must not give it away.
fn visible_name(object: &Object) -> String {
    if object
        .hidden_facts
        .iter()
        .any(|path| path.as_str() == "/name")
    {
        String::new()
    } else {
        object.name.clone()
    }
}

/// A copy of `data` without the values the paths point to. Object members are
/// left out; array elements are left out and the rest close up, so indices
/// carry no hint. Paths that point nowhere change nothing.
pub fn without_hidden_facts(data: &Value, hidden: &BTreeSet<FactPath>) -> Value {
    if hidden.is_empty() {
        return data.clone();
    }
    let hidden: HashSet<&str> = hidden.iter().map(FactPath::as_str).collect();
    copy_without(data, &mut String::new(), &hidden)
}

/// Walks the value, tracking the JSON Pointer of each child in `path`.
fn copy_without(value: &Value, path: &mut String, hidden: &HashSet<&str>) -> Value {
    let mut child = |token: &str, value: &Value| {
        let parent_len = path.len();
        path.push('/');
        path.push_str(token);
        let kept = if hidden.contains(path.as_str()) {
            None
        } else {
            Some(copy_without(value, path, hidden))
        };
        path.truncate(parent_len);
        kept
    };
    match value {
        Value::Object(members) => {
            let kept: Map<String, Value> = members
                .iter()
                .filter_map(|(key, value)| {
                    child(&escape_token(key), value).map(|kept| (key.clone(), kept))
                })
                .collect();
            Value::Object(kept)
        }
        Value::Array(elements) => {
            let kept = elements
                .iter()
                .enumerate()
                .filter_map(|(index, value)| child(&index.to_string(), value))
                .collect();
            Value::Array(kept)
        }
        scalar => scalar.clone(),
    }
}

/// RFC 6901: `~` becomes `~0`, `/` becomes `~1`.
pub(crate) fn escape_token(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CampaignId, Role};
    use rusted_punk::{Advantage, AdvantageKind, Character, ConstructorAttributes, Weapon};
    use serde_json::json;

    const CAMPAIGN: CampaignId = CampaignId(1);
    const GM: UserId = UserId(10);
    const OWNER: UserId = UserId(20);
    const OTHER: UserId = UserId(30);

    const NOTE_SECRET: &str = "GEHEIM-NOTIZ";
    const FACT_SECRET: &str = "GEHEIM-VORTEIL";

    fn actor(user: UserId, role: Role) -> Actor {
        Actor {
            user,
            campaign: CAMPAIGN,
            role,
        }
    }

    fn paths(pointers: &[&str]) -> BTreeSet<FactPath> {
        pointers
            .iter()
            .map(|p| FactPath::new(*p).unwrap())
            .collect()
    }

    fn object(data: Value, hidden: &[&str]) -> Object {
        Object {
            id: ObjectId::new_random(),
            campaign_id: CAMPAIGN,
            kind: ObjectKind::Character,
            owner_id: OWNER,
            visibility: Visibility::Group,
            name: data["name"].as_str().unwrap_or_default().to_string(),
            data,
            gm_notes: String::new(),
            hidden_facts: paths(hidden),
            created_at: "2026-12-12 20:00:00".to_string(),
            updated_at: "2026-12-12 20:00:00".to_string(),
        }
    }

    fn character() -> Character {
        let mut character = Character::new(
            "Rex".to_string(),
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
        character.appearance = "Staubiger Mantel".to_string();
        character
            .inventory
            .push(Box::new(Weapon::catalog().remove(0)));
        character
    }

    fn advantage(name: &str) -> Advantage {
        Advantage::new(name.to_string(), AdvantageKind::Advantage, 1, String::new())
    }

    fn character_object(character: &Character, hidden: &[&str], gm_notes: &str) -> Object {
        let mut object = object(serde_json::to_value(character).unwrap(), hidden);
        object.gm_notes = gm_notes.to_string();
        object
    }

    fn json_text(view: &impl Serialize) -> String {
        serde_json::to_string(view).unwrap()
    }

    #[test]
    fn hidden_members_and_elements_are_left_out() {
        let data = json!({
            "name": "Rex",
            "gun": { "reliability": "UR", "ammo": 6 },
            "list": ["a", "b", "c", "d"],
            "a/b": 1,
            "x~y": 2,
            "": 3,
        });
        let hidden = paths(&[
            "/gun/reliability",
            "/list/0",
            "/list/2",
            "/a~1b",
            "/x~0y",
            "/",
        ]);

        assert_eq!(
            without_hidden_facts(&data, &hidden),
            json!({ "name": "Rex", "gun": { "ammo": 6 }, "list": ["b", "d"] })
        );
    }

    #[test]
    fn paths_that_point_nowhere_change_nothing() {
        let data = json!({ "name": "Rex", "list": [1, 2] });
        let hidden = paths(&["/missing", "/list/7", "/name/deeper", "/list/x"]);
        assert_eq!(without_hidden_facts(&data, &hidden), data);
    }

    #[test]
    fn hiding_a_parent_hides_its_children() {
        let data = json!({ "gun": { "reliability": "UR" }, "name": "Rex" });
        let hidden = paths(&["/gun", "/gun/reliability"]);
        assert_eq!(
            without_hidden_facts(&data, &hidden),
            json!({ "name": "Rex" })
        );
    }

    /// The core promise: the owner's sheet of a character with a hidden
    /// advantage, a hidden weapon fact and GM notes is byte for byte the sheet
    /// of the same character without them.
    #[test]
    fn a_sheet_with_secrets_looks_like_one_without() {
        let mut with_secrets = character();
        with_secrets.advantages.push(advantage(FACT_SECRET));
        with_secrets.advantages.push(advantage("Zäh"));
        let mut secret = character_object(
            &with_secrets,
            &["/advantages/0", "/inventory/items/0/data/reliability"],
            NOTE_SECRET,
        );
        assert!(secret
            .data
            .pointer("/inventory/items/0/data/reliability")
            .is_some());

        let mut plain_character = secret.character().unwrap();
        plain_character.advantages.remove(0);
        let mut plain = secret.clone();
        plain.set_character(&plain_character).unwrap();
        plain.gm_notes = String::new();
        plain.hidden_facts = BTreeSet::new();
        let items = plain.data.pointer_mut("/inventory/items/0/data").unwrap();
        items.as_object_mut().unwrap().remove("reliability");
        // The GM touched a secret later; the owner must not notice that either.
        secret.updated_at = "2026-12-13 01:00:00".to_string();

        let owner = actor(OWNER, Role::Player);
        let secret_view = view(&owner, &secret).unwrap();
        let plain_view = view(&owner, &plain).unwrap();
        assert!(matches!(secret_view, ObjectView::Sheet(_)));
        assert_eq!(json_text(&secret_view), json_text(&plain_view));
    }

    #[test]
    fn secrets_reach_the_gm_and_nobody_else() {
        let mut character = character();
        character.advantages.push(advantage(FACT_SECRET));
        for visibility in Visibility::ALL {
            let mut object = character_object(&character, &["/advantages/0"], NOTE_SECRET);
            object.visibility = *visibility;

            let gm = json_text(&view(&actor(GM, Role::Gm), &object));
            assert!(gm.contains(NOTE_SECRET) && gm.contains(FACT_SECRET));
            for player in [actor(OWNER, Role::Player), actor(OTHER, Role::Player)] {
                let text = json_text(&view(&player, &object));
                assert!(!text.contains(NOTE_SECRET), "{visibility:?}: {text}");
                assert!(!text.contains(FACT_SECRET), "{visibility:?}: {text}");
                assert!(!text.contains("hidden_facts") && !text.contains("gm_notes"));
            }
        }
    }

    #[test]
    fn each_actor_gets_the_right_shape() {
        let object = character_object(&character(), &[], "");
        let mut views = Vec::new();
        for visibility in Visibility::ALL {
            let object = Object {
                visibility: *visibility,
                ..object.clone()
            };
            let shape = |actor: Actor| match view(&actor, &object) {
                Some(ObjectView::Gm(_)) => "gm",
                Some(ObjectView::Sheet(_)) => "sheet",
                Some(ObjectView::Outside(_)) => "outside",
                None => "-",
            };
            views.push((
                *visibility,
                shape(actor(GM, Role::Gm)),
                shape(actor(OWNER, Role::Player)),
                shape(actor(OTHER, Role::Player)),
            ));
        }
        assert_eq!(
            views,
            [
                (Visibility::GmOnly, "gm", "-", "-"),
                (Visibility::OwnerAndGm, "gm", "sheet", "-"),
                (Visibility::Group, "gm", "sheet", "outside"),
            ]
        );
    }

    #[test]
    fn other_players_see_name_and_appearance_only() {
        let object = character_object(&character(), &[], NOTE_SECRET);
        let outside = view(&actor(OTHER, Role::Player), &object).unwrap();

        let json = serde_json::to_value(&outside).unwrap();
        let keys: Vec<&str> = json
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(keys, ["appearance", "id", "kind", "name"]);
        assert_eq!(json["name"], "Rex");
        assert_eq!(json["appearance"], "Staubiger Mantel");
    }

    #[test]
    fn hidden_name_and_appearance_stay_hidden_outside() {
        let object = character_object(&character(), &["/name", "/appearance"], "");

        let outside = outside_view(&object);
        assert_eq!(
            (outside.name.as_str(), outside.appearance.as_str()),
            ("", "")
        );
        let sheet = sheet_view(&object);
        assert_eq!(sheet.name, "");
        assert!(!json_text(&sheet).contains("Rex"));
    }

    #[test]
    fn data_without_appearance_has_an_empty_one() {
        let outside = outside_view(&object(json!({ "name": "Kiste" }), &[]));
        assert_eq!(outside.appearance, "");
    }

    #[test]
    fn lists_keep_only_what_the_actor_may_see() {
        let base = character_object(&character(), &[], "");
        let objects: Vec<Object> = Visibility::ALL
            .iter()
            .map(|visibility| Object {
                id: ObjectId::new_random(),
                visibility: *visibility,
                ..base.clone()
            })
            .collect();

        assert_eq!(visible(&actor(GM, Role::Gm), &objects).len(), 3);
        assert_eq!(visible(&actor(OWNER, Role::Player), &objects).len(), 2);
        assert_eq!(visible(&actor(OTHER, Role::Player), &objects).len(), 1);
    }
}
