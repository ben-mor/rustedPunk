//! Loading and saving a [`Character`] as TOML, as a string or as a file.
//!
//! The only place in the library that touches the file system. Everything
//! else stays pure; the string functions are the core, the file functions
//! are thin wrappers around them.

use crate::character::Character;
use std::fmt;
use std::fs;
use std::io;
use std::path::Path;

/// Why a character could not be loaded or saved.
#[derive(Debug)]
pub enum PersistenceError {
    /// Reading or writing the file failed.
    Io(io::Error),
    /// The text is not a valid character.
    Parse(toml::de::Error),
    /// The character could not be turned into TOML.
    Serialize(toml::ser::Error),
}

impl fmt::Display for PersistenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PersistenceError::Io(err) => write!(f, "file error: {}", err),
            PersistenceError::Parse(err) => write!(f, "not a valid character: {}", err),
            PersistenceError::Serialize(err) => write!(f, "cannot write character: {}", err),
        }
    }
}

impl std::error::Error for PersistenceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            PersistenceError::Io(err) => Some(err),
            PersistenceError::Parse(err) => Some(err),
            PersistenceError::Serialize(err) => Some(err),
        }
    }
}

impl From<io::Error> for PersistenceError {
    fn from(err: io::Error) -> Self {
        PersistenceError::Io(err)
    }
}

impl From<toml::de::Error> for PersistenceError {
    fn from(err: toml::de::Error) -> Self {
        PersistenceError::Parse(err)
    }
}

impl From<toml::ser::Error> for PersistenceError {
    fn from(err: toml::ser::Error) -> Self {
        PersistenceError::Serialize(err)
    }
}

impl Character {
    /// The character as a TOML document.
    pub fn to_toml(&self) -> Result<String, PersistenceError> {
        Ok(toml::to_string(self)?)
    }

    /// Reads a character from a TOML document written by [`Character::to_toml`].
    pub fn from_toml(text: &str) -> Result<Character, PersistenceError> {
        Ok(toml::from_str(text)?)
    }

    /// Writes the character to `path` as TOML, replacing an existing file.
    pub fn save_to_file(&self, path: impl AsRef<Path>) -> Result<(), PersistenceError> {
        let text = self.to_toml()?;
        fs::write(path, text)?;
        Ok(())
    }

    /// Reads a character from a TOML file written by [`Character::save_to_file`].
    pub fn load_from_file(path: impl AsRef<Path>) -> Result<Character, PersistenceError> {
        let text = fs::read_to_string(path)?;
        Character::from_toml(&text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::advantages::{Advantage, AdvantageKind, ModifierTarget};
    use crate::armor::{Armor, ArmorStats, HitZone};
    use crate::character::{Attribute, AttributeValue, ConstructorAttributes, Skill};
    use crate::inventory::{InventoryItem, Item};
    use crate::weapons::Weapon;

    /// A character in the middle of play, with every item type in the
    /// inventory and armor worn, so the save file covers every field kind.
    fn character_in_play() -> Character {
        let mut character = Character::new(
            "Rex Ödland".to_string(),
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
        character.current_damage = 5;
        character.current_bruise = 2;
        character.pending_roll_malus = 1;
        character.healing_progress = 3;
        character.current_luck = 2;
        character.damage_notes = "Streifschuss links".to_string();
        character.appearance = "Staubiger Mantel, Narbe über dem Auge".to_string();
        character
            .attributes
            .insert(Attribute::Body, AttributeValue::new(8, 9));
        character
            .skills
            .push(Skill::new("Gewehr".to_string(), Attribute::Reflexes, 5, 2));
        character.advantages.push(
            Advantage::new(
                "Zäh".to_string(),
                AdvantageKind::Advantage,
                2,
                "Hält mehr aus".to_string(),
            )
            .with_modifier(ModifierTarget::Attribute(Attribute::Body), 1),
        );
        let jacket = Armor::new(
            Item::new(
                None,
                "Lederjacke".to_string(),
                1,
                2000,
                50,
                "abgewetzt".to_string(),
            ),
            ArmorStats {
                protection_max: 4,
                zones: vec![HitZone::Chest, HitZone::LeftArm, HitZone::RightArm],
                is_hard: false,
                encumberance: 0,
            },
        );
        let jacket_uuid = jacket.get_item().uuid;
        character.inventory.push(Box::new(jacket));
        character
            .inventory
            .push(Box::new(Weapon::catalog().remove(0)));
        character.inventory.push(Box::new(Item::new(
            None,
            "Wasserflasche".to_string(),
            2,
            1000,
            0,
            String::new(),
        )));
        character.wear_armor(jacket_uuid, None);
        character
    }

    #[test]
    fn toml_string_round_trip() {
        let character = character_in_play();
        let text = character.to_toml().unwrap();
        let loaded = Character::from_toml(&text).unwrap();
        assert_eq!(character, loaded);
    }

    #[test]
    fn file_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rex.toml");
        let character = character_in_play();

        character.save_to_file(&path).unwrap();
        let loaded = Character::load_from_file(&path).unwrap();

        assert_eq!(character, loaded);
    }

    #[test]
    fn saving_twice_replaces_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rex.toml");
        let mut character = character_in_play();
        character.save_to_file(&path).unwrap();

        character.current_damage = 9;
        character.save_to_file(&path).unwrap();

        assert_eq!(Character::load_from_file(&path).unwrap().current_damage, 9);
    }

    #[test]
    fn saves_without_appearance_still_load() {
        let character = character_in_play();
        let text = character.to_toml().unwrap();
        let old: String = text
            .lines()
            .filter(|line| !line.starts_with("appearance ="))
            .map(|line| format!("{line}\n"))
            .collect();
        assert_ne!(old, text);

        let loaded = Character::from_toml(&old).unwrap();

        assert_eq!(loaded.appearance, "");
        assert_eq!(loaded.name, character.name);
    }

    #[test]
    fn missing_file_is_an_io_error() {
        let dir = tempfile::tempdir().unwrap();
        let result = Character::load_from_file(dir.path().join("missing.toml"));
        assert!(matches!(result, Err(PersistenceError::Io(_))));
    }

    #[test]
    fn broken_text_is_a_parse_error() {
        let result = Character::from_toml("name = \"Rex\"\nage = \"old\"\n");
        match result {
            Err(err @ PersistenceError::Parse(_)) => {
                assert!(err.to_string().starts_with("not a valid character"))
            }
            other => panic!("expected a parse error, got {:?}", other),
        }
    }
}
