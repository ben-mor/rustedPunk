//! The server's data model: users, campaigns, memberships and the objects a
//! campaign holds. Plain data; storage is in [`crate::repo`], permissions in
//! [`crate::access`], what a user sees of an object in [`crate::view`].

use rusqlite::types::{Assign, FromSql, FromSqlError, FromSqlResult, ToSql, ValueRef};
use rusted_punk::Character;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fmt;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct UserId(pub i64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CampaignId(pub i64);

/// Random, so an id says nothing about how many (hidden) objects exist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ObjectId(pub Uuid);

impl ObjectId {
    pub fn new_random() -> ObjectId {
        ObjectId(Uuid::new_v4())
    }
}

impl fmt::Display for ObjectId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// A user's role in one campaign.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Gm,
    Player,
}

/// Who may see an object at all. Hidden facts inside a visible object are
/// handled separately ([`Object::hidden_facts`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Visibility {
    GmOnly,
    OwnerAndGm,
    Group,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObjectKind {
    /// A player character; `data` is a serialized [`Character`].
    Character,
    /// A non-player character run by the GM; `data` is a serialized [`Character`].
    Nsc,
}

/// Maps an enum to the lowercase text stored in the database and back.
/// The texts equal the serde names, so JSON and database agree.
macro_rules! text_enum {
    ($ty:ty { $($variant:ident => $text:literal),+ $(,)? }) => {
        impl $ty {
            pub const ALL: &'static [$ty] = &[$(<$ty>::$variant),+];

            pub fn as_str(self) -> &'static str {
                match self {
                    $(<$ty>::$variant => $text),+
                }
            }

            pub fn parse(text: &str) -> Option<$ty> {
                match text {
                    $($text => Some(<$ty>::$variant),)+
                    _ => None,
                }
            }
        }

        impl fmt::Display for $ty {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl ToSql for $ty {
            fn to_sql(&self, a: Assign) -> rusqlite::Result<()> {
                a.assign_transient_text(self.as_str())
            }
        }

        impl FromSql for $ty {
            fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
                let text = value.as_str()?;
                <$ty>::parse(text).ok_or_else(|| {
                    FromSqlError::Other(format!("unknown {} {text:?}", stringify!($ty)).into())
                })
            }
        }
    };
}

text_enum!(Role { Gm => "gm", Player => "player" });
text_enum!(Visibility { GmOnly => "gm_only", OwnerAndGm => "owner_and_gm", Group => "group" });
text_enum!(ObjectKind { Character => "character", Nsc => "nsc" });

macro_rules! integer_id {
    ($ty:ident) => {
        impl ToSql for $ty {
            fn to_sql(&self, a: Assign) -> rusqlite::Result<()> {
                a.assign_int(self.0)
            }
        }

        impl FromSql for $ty {
            fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
                value.as_i64().map($ty)
            }
        }
    };
}

integer_id!(UserId);
integer_id!(CampaignId);

/// Stored as text (the hyphenated form) so the database stays readable.
impl ToSql for ObjectId {
    fn to_sql(&self, a: Assign) -> rusqlite::Result<()> {
        a.assign_transient_text(self.0.to_string())
    }
}

impl FromSql for ObjectId {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let text = value.as_str()?;
        Uuid::parse_str(text)
            .map(ObjectId)
            .map_err(|e| FromSqlError::Other(Box::new(e)))
    }
}

/// Where a single fact sits inside an object's `data`: a JSON Pointer
/// (RFC 6901), e.g. `/inventory/items/0/data/reliability`. The empty pointer
/// (the whole object) is not allowed; use [`Visibility::GmOnly`] for that.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct FactPath(String);

impl FactPath {
    pub fn new(pointer: impl Into<String>) -> Result<FactPath, InvalidFactPath> {
        let pointer = pointer.into();
        if is_valid_pointer(&pointer) {
            Ok(FactPath(pointer))
        } else {
            Err(InvalidFactPath(pointer))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Non-empty, starts with `/`, and every `~` is an escape (`~0` or `~1`).
fn is_valid_pointer(pointer: &str) -> bool {
    if !pointer.starts_with('/') {
        return false;
    }
    let mut chars = pointer.chars();
    while let Some(c) = chars.next() {
        if c == '~' && !matches!(chars.next(), Some('0' | '1')) {
            return false;
        }
    }
    true
}

impl TryFrom<String> for FactPath {
    type Error = InvalidFactPath;

    fn try_from(pointer: String) -> Result<FactPath, InvalidFactPath> {
        FactPath::new(pointer)
    }
}

impl From<FactPath> for String {
    fn from(path: FactPath) -> String {
        path.0
    }
}

impl fmt::Display for FactPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidFactPath(pub String);

impl fmt::Display for InvalidFactPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "not a fact path (JSON Pointer starting with '/'): {:?}",
            self.0
        )
    }
}

impl std::error::Error for InvalidFactPath {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct User {
    pub id: UserId,
    pub name: String,
    /// UTC, `YYYY-MM-DD HH:MM:SS` (SQLite `datetime('now')`).
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Campaign {
    pub id: CampaignId,
    pub name: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Membership {
    pub user_id: UserId,
    pub campaign_id: CampaignId,
    pub role: Role,
}

/// An object as stored, secrets included. Never hand this to a player
/// directly; hand out a [`crate::view::view`] of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Object {
    pub id: ObjectId,
    pub campaign_id: CampaignId,
    pub kind: ObjectKind,
    pub owner_id: UserId,
    pub visibility: Visibility,
    pub name: String,
    /// The engine object, serialized as JSON.
    pub data: Value,
    pub gm_notes: String,
    pub hidden_facts: BTreeSet<FactPath>,
    pub created_at: String,
    pub updated_at: String,
}

impl Object {
    /// The engine character in `data` (for kinds `Character` and `Nsc`).
    pub fn character(&self) -> Result<Character, serde_json::Error> {
        Character::deserialize(&self.data)
    }

    /// Replaces `data` and `name` with the given character. Changes only this
    /// value; store it with [`crate::repo::update_object`].
    pub fn set_character(&mut self, character: &Character) -> Result<(), serde_json::Error> {
        self.data = serde_json::to_value(character)?;
        self.name = character.name.clone();
        Ok(())
    }
}

/// Everything needed to create an object; id and timestamps come from the
/// repository.
#[derive(Debug, Clone, PartialEq)]
pub struct NewObject {
    pub campaign_id: CampaignId,
    pub kind: ObjectKind,
    pub owner_id: UserId,
    pub visibility: Visibility,
    pub name: String,
    pub data: Value,
    pub gm_notes: String,
    pub hidden_facts: BTreeSet<FactPath>,
}

impl NewObject {
    /// A character or NSC without GM notes or hidden facts; the name is taken
    /// from the character.
    pub fn from_character(
        campaign_id: CampaignId,
        kind: ObjectKind,
        owner_id: UserId,
        visibility: Visibility,
        character: &Character,
    ) -> Result<NewObject, serde_json::Error> {
        Ok(NewObject {
            campaign_id,
            kind,
            owner_id,
            visibility,
            name: character.name.clone(),
            data: serde_json::to_value(character)?,
            gm_notes: String::new(),
            hidden_facts: BTreeSet::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enum_texts_round_trip_and_match_serde() {
        fn check<T>(all: &[T], as_str: fn(T) -> &'static str, parse: fn(&str) -> Option<T>)
        where
            T: Copy + PartialEq + fmt::Debug + Serialize,
        {
            for &value in all {
                let text = as_str(value);
                assert_eq!(parse(text), Some(value));
                assert_eq!(serde_json::to_value(value).unwrap(), Value::from(text));
            }
        }
        check(Role::ALL, Role::as_str, Role::parse);
        check(Visibility::ALL, Visibility::as_str, Visibility::parse);
        check(ObjectKind::ALL, ObjectKind::as_str, ObjectKind::parse);
        assert_eq!(Role::parse("GM"), None);
    }

    #[test]
    fn fact_paths_are_json_pointers() {
        for ok in [
            "/name",
            "/inventory/items/0/data/reliability",
            "/a~1b/c~0d",
            "/",
        ] {
            assert!(FactPath::new(ok).is_ok(), "{ok}");
        }
        for bad in ["", "name", "/a~2", "/a~"] {
            assert_eq!(FactPath::new(bad), Err(InvalidFactPath(bad.to_string())));
        }
    }

    #[test]
    fn fact_paths_are_validated_when_deserialized() {
        let ok: Result<Vec<FactPath>, _> = serde_json::from_str(r#"["/a", "/b"]"#);
        assert_eq!(ok.unwrap().len(), 2);
        let bad: Result<Vec<FactPath>, _> = serde_json::from_str(r#"["/a", "b"]"#);
        assert!(bad.is_err());
    }
}
