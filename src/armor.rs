use crate::inventory::InventoryItem;
use crate::inventory::Item;
use crate::weapons::DamageType;
use serde::{Deserialize, Serialize};
use serde_with::{serde_as, DisplayFromStr};
use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

#[serde_as]
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct Armor {
    pub protection_max: i32,
    pub is_hard: bool,
    pub encumberance: i32,
    pub item: Item,
    #[serde_as(as = "BTreeMap<DisplayFromStr, _>")]
    pub protection_current: BTreeMap<HitZone, i32>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DamageResult {
    pub remaining_damage: i32,
    pub absorbed_damage: i32,
}

#[derive(Debug, Serialize, Deserialize, Eq, PartialEq, Hash, Copy, Clone, PartialOrd, Ord)]
pub enum HitZone {
    Head,
    LeftHand,
    RightHand,
    LeftArm,
    RightArm,
    Shoulders,
    Chest,
    Stomach,
    Vitals,
    Thighs,
    LeftLeg,
    RightLeg,
    LeftFoot,
    RightFoot,
}

impl FromStr for HitZone {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match &*s.to_lowercase() {
            "head" => Ok(HitZone::Head),
            "lefthand" => Ok(HitZone::LeftHand),
            "righthand" => Ok(HitZone::RightHand),
            "leftarm" => Ok(HitZone::LeftArm),
            "rightarm" => Ok(HitZone::RightArm),
            "shoulders" => Ok(HitZone::Shoulders),
            "chest" => Ok(HitZone::Chest),
            "stomach" => Ok(HitZone::Stomach),
            "vitals" => Ok(HitZone::Vitals),
            "thighs" => Ok(HitZone::Thighs),
            "leftleg" => Ok(HitZone::LeftLeg),
            "rightleg" => Ok(HitZone::RightLeg),
            "leftfoot" => Ok(HitZone::LeftFoot),
            "rightfoot" => Ok(HitZone::RightFoot),
            _ => Err(format!("Invalid hit zone: {}", s)),
        }
    }
}

impl fmt::Display for HitZone {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{:?}", self)
    }
}

impl InventoryItem for Armor {
    fn get_item(&self) -> &Item {
        &self.item
    }

    fn get_item_mut(&mut self) -> &mut Item {
        &mut self.item
    }
    fn is_armor(&self) -> bool {
        true
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
    fn equals(&self, other: &dyn InventoryItem) -> bool {
        if let Some(other_armor) = other.as_any().downcast_ref::<Armor>() {
            self == other_armor
        } else {
            false
        }
    }
}

impl fmt::Display for Armor {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} SP: {}", self.item, self.protection_max)?;
        for (zone, current) in &self.protection_current {
            write!(f, " {}:{}", zone, current)?;
        }
        Ok(())
    }
}

/// The protective stats of a new armor piece. Only used by [`Armor::new`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArmorStats {
    /// Stopping power (SP) of every covered zone when new.
    pub protection_max: i32,
    /// Zones the armor covers.
    pub zones: Vec<HitZone>,
    /// Hard armor absorbs without causing Prellschaden.
    pub is_hard: bool,
    /// Reflexes malus while worn.
    pub encumberance: i32,
}

impl Armor {
    /// Creates an armor piece. Every covered zone starts at full protection.
    pub fn new(item: Item, stats: ArmorStats) -> Self {
        let protection_current = stats
            .zones
            .iter()
            .map(|&zone| (zone, stats.protection_max))
            .collect();
        Armor {
            item,
            protection_max: stats.protection_max,
            protection_current,
            is_hard: stats.is_hard,
            encumberance: stats.encumberance,
        }
    }

    /// Applies damage to the armor at a specific hit zone.
    ///
    /// Different damage types interact with armor in different ways:
    ///
    /// * `ArmorPiercing` - Halves effective protection, halves remaining damage that penetrates
    /// * `Blunt` - Uses full protection value, no damage modifications
    /// * `HollowPoint` - Mushrooms against HARD armor: incoming damage halved.
    ///   Soft armor faces the full damage. (Damage that reaches flesh doubles —
    ///   handled in `Character::hit`.)
    /// * `Slashing` - Hard armor protects fully. Soft armor protects half. Damage isn't halved like armor piercing.
    ///
    /// When armor protection is insufficient to stop the attack, the armor's durability
    /// is reduced by 1 for that hit zone.
    ///
    /// If the hit zone is not protected by this armor, all damage passes through unmodified.
    ///
    /// # Arguments
    ///
    /// * `damage` - The amount of incoming damage
    /// * `zone` - The hit zone being attacked
    /// * `damage_type` - The type of damage being applied
    ///
    /// # Returns
    ///
    /// A `DamageResult` containing the remaining damage and the amount absorbed by the armor
    pub fn hit(&mut self, damage: i32, zone: HitZone, damage_type: DamageType) -> DamageResult {
        if self.protection_current.contains_key(&zone) {
            let mut remaining_damage = damage;
            let absorbed_damage = match damage_type {
                DamageType::ArmorPiercing => self.hit_armor_piercing(zone, &mut remaining_damage),
                DamageType::Blunt => self.hit_blunt(zone, &mut remaining_damage),
                DamageType::HollowPoint => self.hit_hollow_point(zone, &mut remaining_damage),
                DamageType::Slashing => self.hit_slashing(zone, &mut remaining_damage),
                // fire licks around armor no better than a blunt impact:
                // full protection value, no modifications
                DamageType::Fire => self.hit_blunt(zone, &mut remaining_damage),
            };
            DamageResult {
                remaining_damage,
                absorbed_damage,
            }
        } else {
            DamageResult {
                remaining_damage: damage,
                absorbed_damage: 0,
            }
        }
    }

    /// A penetrating hit wears the zone down by 1. Protection never drops
    /// below 0: worn-through armor stops nothing, but adds nothing either.
    fn wear_down(&mut self, zone: HitZone) {
        if let Some(protection) = self.protection_current.get_mut(&zone) {
            *protection = (*protection - 1).max(0);
        }
    }

    /// Armor-piercing weapons halve the effective protection of the armor.
    /// Any remaining damage is halved at the end.
    /// This function also reduces the armor's durability by 1, IF the armor has been penetrated.
    fn hit_armor_piercing(&mut self, zone: HitZone, remaining_damage: &mut i32) -> i32 {
        let protection = self.protection_current[&zone] / 2;
        let absorbed_damage;

        if protection >= *remaining_damage {
            absorbed_damage = *remaining_damage;
            *remaining_damage = 0;
        } else {
            absorbed_damage = protection;
            self.wear_down(zone);
            *remaining_damage -= absorbed_damage;
            *remaining_damage = (*remaining_damage + 1) / 2;
        }
        absorbed_damage
    }

    /// Blunt weapons use the full protection value of the armor.
    /// No additional damage modifications are applied.
    /// This function also reduces the armor's durability by 1, IF the armor has been penetrated.
    fn hit_blunt(&mut self, zone: HitZone, remaining_damage: &mut i32) -> i32 {
        let absorbed_damage;

        if self.protection_current[&zone] >= *remaining_damage {
            absorbed_damage = *remaining_damage;
            *remaining_damage = 0;
        } else {
            absorbed_damage = self.protection_current[&zone];
            self.wear_down(zone);
            *remaining_damage -= absorbed_damage;
        }
        absorbed_damage
    }

    /// Hollow-point weapons halve the incoming damage before armor calculation.
    /// The armor uses its full protection value against the reduced damage.
    /// This function also reduces the armor's durability by 1, IF the armor has been penetrated.
    fn hit_hollow_point(&mut self, zone: HitZone, remaining_damage: &mut i32) -> i32 {
        let protection = self.protection_current[&zone];
        // The projectile mushrooms out against a hard surface and loses
        // penetrating power. Soft armor faces the full damage.
        if self.is_hard {
            *remaining_damage = (*remaining_damage + 1) / 2;
        }
        let absorbed_damage;

        if protection >= *remaining_damage {
            absorbed_damage = *remaining_damage;
            *remaining_damage = 0;
        } else {
            absorbed_damage = self.protection_current[&zone];
            self.wear_down(zone);
            *remaining_damage -= absorbed_damage;
        }
        absorbed_damage
    }

    /// Slashing weapons use full protection against hard armor.
    /// Against soft armor, the effective protection is halved.
    /// Other then armor piercing damage, the remaining damage is not halved.
    /// This function also reduces the armor's durability by 1, IF the armor has been penetrated.
    fn hit_slashing(&mut self, zone: HitZone, remaining_damage: &mut i32) -> i32 {
        let mut protection = self.protection_current[&zone];
        if !self.is_hard {
            protection = (protection + 1) / 2;
        }
        let absorbed_damage;

        if protection >= *remaining_damage {
            absorbed_damage = *remaining_damage;
            *remaining_damage = 0;
        } else {
            absorbed_damage = protection;
            self.wear_down(zone);
            *remaining_damage -= absorbed_damage;
        }
        absorbed_damage
    }

    pub fn print(&self) {
        println!(
            "Armor: {} hard: {}, max: {}",
            self.item.name, self.is_hard, self.protection_max
        );
        for (zone, protection) in &self.protection_current {
            println!("    {}: {}", zone, protection);
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn flak_vest() -> Armor {
        Armor::new(
            Item::new(
                None,
                "Flak Vest".to_string(),
                1,
                1000,
                100,
                "Hard armor with 20 SP".to_string(),
            ),
            ArmorStats {
                protection_max: 20,
                zones: vec![
                    HitZone::Chest,
                    HitZone::LeftArm,
                    HitZone::RightArm,
                    HitZone::Vitals,
                    HitZone::Stomach,
                ],
                is_hard: true,
                encumberance: 1,
            },
        )
    }

    pub fn kev_shirt() -> Armor {
        Armor::new(
            Item::new(
                None,
                "Kevlar Shirt".to_string(),
                1,
                1000,
                100,
                "Soft armor with 10 SP".to_string(),
            ),
            ArmorStats {
                protection_max: 10,
                zones: vec![HitZone::Chest, HitZone::Vitals, HitZone::Stomach],
                is_hard: false,
                encumberance: 0,
            },
        )
    }

    pub fn kevlar_tights() -> Armor {
        Armor::new(
            Item::new(
                None,
                "Kevlar Tights".to_string(),
                1,
                400,
                150,
                "Soft leg armor".to_string(),
            ),
            ArmorStats {
                protection_max: 10,
                zones: vec![
                    HitZone::LeftLeg,
                    HitZone::RightLeg,
                    HitZone::LeftFoot,
                    HitZone::RightFoot,
                    HitZone::Thighs,
                ],
                is_hard: false,
                encumberance: 0,
            },
        )
    }

    pub fn braces() -> Armor {
        Armor::new(
            Item::new(
                None,
                "Braces".to_string(),
                1,
                200,
                100,
                "Arm braces".to_string(),
            ),
            ArmorStats {
                protection_max: 10,
                zones: vec![HitZone::LeftArm, HitZone::RightArm],
                is_hard: false,
                encumberance: 0,
            },
        )
    }

    pub fn long_leather_cloak() -> Armor {
        Armor::new(
            Item::new(
                None,
                "Long Leather Cloak".to_string(),
                1,
                1500,
                300,
                "Long protective cloak".to_string(),
            ),
            ArmorStats {
                protection_max: 4,
                zones: vec![
                    HitZone::LeftArm,
                    HitZone::RightArm,
                    HitZone::Chest,
                    HitZone::Shoulders,
                    HitZone::Vitals,
                    HitZone::Thighs,
                    HitZone::Stomach,
                    HitZone::LeftLeg,
                    HitZone::RightLeg,
                ],
                is_hard: false,
                encumberance: 0,
            },
        )
    }

    pub fn leather_boots() -> Armor {
        Armor::new(
            Item::new(
                None,
                "Leather Boots".to_string(),
                1,
                800,
                100,
                "Hard leather boots".to_string(),
            ),
            ArmorStats {
                protection_max: 4,
                zones: vec![HitZone::LeftFoot, HitZone::RightFoot],
                is_hard: true,
                encumberance: 0,
            },
        )
    }

    pub fn helmet() -> Armor {
        Armor::new(
            Item::new(
                None,
                "Helmet".to_string(),
                1,
                1000,
                250,
                "Hard head protection".to_string(),
            ),
            ArmorStats {
                protection_max: 15,
                zones: vec![HitZone::Head],
                is_hard: true,
                encumberance: 0,
            },
        )
    }

    #[test]
    fn test_armor_hits() {
        test_armor_hit(&mut flak_vest(), 10, DamageType::ArmorPiercing, 0, 10, 20);
        test_armor_hit(&mut kev_shirt(), 10, DamageType::ArmorPiercing, 3, 5, 9);
        test_armor_hit(&mut flak_vest(), 10, DamageType::Blunt, 0, 10, 20);
        test_armor_hit(&mut kev_shirt(), 10, DamageType::Blunt, 0, 10, 10);
        test_armor_hit(&mut flak_vest(), 10, DamageType::HollowPoint, 0, 5, 20);
        test_armor_hit(&mut kev_shirt(), 10, DamageType::HollowPoint, 0, 10, 10);
        test_armor_hit(&mut flak_vest(), 10, DamageType::Slashing, 0, 10, 20);
        test_armor_hit(&mut kev_shirt(), 10, DamageType::Slashing, 5, 5, 9);

        test_armor_hit(&mut flak_vest(), 7, DamageType::ArmorPiercing, 0, 7, 20);
        test_armor_hit(&mut kev_shirt(), 7, DamageType::ArmorPiercing, 1, 5, 9);
        test_armor_hit(&mut flak_vest(), 7, DamageType::Blunt, 0, 7, 20);
        test_armor_hit(&mut kev_shirt(), 7, DamageType::Blunt, 0, 7, 10);
        test_armor_hit(&mut flak_vest(), 7, DamageType::HollowPoint, 0, 4, 20);
        test_armor_hit(&mut kev_shirt(), 7, DamageType::HollowPoint, 0, 7, 10);
        test_armor_hit(&mut flak_vest(), 7, DamageType::Slashing, 0, 7, 20);
        test_armor_hit(&mut kev_shirt(), 7, DamageType::Slashing, 2, 5, 9);

        test_armor_hit(&mut flak_vest(), 29, DamageType::ArmorPiercing, 10, 10, 19);
        test_armor_hit(&mut kev_shirt(), 29, DamageType::ArmorPiercing, 12, 5, 9);
        test_armor_hit(&mut flak_vest(), 29, DamageType::Blunt, 9, 20, 19);
        test_armor_hit(&mut kev_shirt(), 29, DamageType::Blunt, 19, 10, 9);
        test_armor_hit(&mut flak_vest(), 29, DamageType::HollowPoint, 0, 15, 20);
        test_armor_hit(&mut flak_vest(), 49, DamageType::HollowPoint, 5, 20, 19);
        test_armor_hit(&mut kev_shirt(), 29, DamageType::HollowPoint, 19, 10, 9);
        test_armor_hit(&mut flak_vest(), 29, DamageType::Slashing, 9, 20, 19);
        test_armor_hit(&mut kev_shirt(), 29, DamageType::Slashing, 24, 5, 9);

        test_armor_hit(&mut flak_vest(), 12, DamageType::ArmorPiercing, 1, 10, 19);
        test_armor_hit(&mut kev_shirt(), 12, DamageType::ArmorPiercing, 4, 5, 9);
        test_armor_hit(&mut flak_vest(), 12, DamageType::Blunt, 0, 12, 20);
        test_armor_hit(&mut kev_shirt(), 12, DamageType::Blunt, 2, 10, 9);
        test_armor_hit(&mut flak_vest(), 12, DamageType::HollowPoint, 0, 6, 20);
        test_armor_hit(&mut kev_shirt(), 12, DamageType::HollowPoint, 2, 10, 9);
        test_armor_hit(&mut flak_vest(), 12, DamageType::Slashing, 0, 12, 20);
        test_armor_hit(&mut kev_shirt(), 12, DamageType::Slashing, 7, 5, 9);

        test_armor_hit(&mut flak_vest(), 13, DamageType::ArmorPiercing, 2, 10, 19);
        test_armor_hit(&mut kev_shirt(), 13, DamageType::ArmorPiercing, 4, 5, 9);
        test_armor_hit(&mut flak_vest(), 13, DamageType::Blunt, 0, 13, 20);
        test_armor_hit(&mut kev_shirt(), 13, DamageType::Blunt, 3, 10, 9);
        test_armor_hit(&mut flak_vest(), 13, DamageType::HollowPoint, 0, 7, 20);
        test_armor_hit(&mut kev_shirt(), 13, DamageType::HollowPoint, 3, 10, 9);
        test_armor_hit(&mut flak_vest(), 13, DamageType::Slashing, 0, 13, 20);
        test_armor_hit(&mut kev_shirt(), 13, DamageType::Slashing, 8, 5, 9);

        test_armor_hit(&mut flak_vest(), 0, DamageType::ArmorPiercing, 0, 0, 20);
        test_armor_hit(&mut kev_shirt(), 0, DamageType::ArmorPiercing, 0, 0, 10);
        test_armor_hit(&mut flak_vest(), 0, DamageType::Blunt, 0, 0, 20);
        test_armor_hit(&mut kev_shirt(), 0, DamageType::Blunt, 0, 0, 10);
        test_armor_hit(&mut flak_vest(), 0, DamageType::HollowPoint, 0, 0, 20);
        test_armor_hit(&mut kev_shirt(), 0, DamageType::HollowPoint, 0, 0, 10);
        test_armor_hit(&mut flak_vest(), 0, DamageType::Slashing, 0, 0, 20);
        test_armor_hit(&mut kev_shirt(), 0, DamageType::Slashing, 0, 0, 10);
    }

    #[test]
    fn test_hit_zone_serialization() {
        let zone = HitZone::RightArm;
        let serialized = toml::to_string(&zone).unwrap();
        let deserialized: HitZone = toml::from_str(&serialized).unwrap();
        assert_eq!(zone, deserialized);
    }

    #[test]
    fn test_damage_result_serialization() {
        let result = DamageResult {
            remaining_damage: 10,
            absorbed_damage: 5,
        };
        let serialized = toml::to_string(&result).unwrap();
        let deserialized: DamageResult = toml::from_str(&serialized).unwrap();
        assert_eq!(result, deserialized);
    }

    #[test]
    fn test_armor_serialization() {
        let armor = flak_vest();
        let serialized = toml::to_string(&armor).unwrap();
        let deserialized: Armor = toml::from_str(&serialized).unwrap();
        assert_eq!(armor, deserialized);
    }

    #[test]
    fn test_armor_hit_nowhere() {
        let mut armor = kev_shirt();
        let damage_result = armor.hit(1000, HitZone::Head, DamageType::ArmorPiercing);
        assert_eq!(damage_result.remaining_damage, 1000);
        assert_eq!(damage_result.absorbed_damage, 0);
        assert_eq!(armor.protection_current.get(&HitZone::Chest), Some(&10));
    }

    #[test]
    fn test_worn_through_armor_stops_nothing_and_adds_nothing() {
        let mut armor = braces(); // soft, 10 SP on both arms
        for _ in 0..10 {
            armor.hit(20, HitZone::LeftArm, DamageType::Blunt);
        }
        assert_eq!(armor.protection_current.get(&HitZone::LeftArm), Some(&0));
        for damage_type in [
            DamageType::Blunt,
            DamageType::ArmorPiercing,
            DamageType::HollowPoint,
            DamageType::Slashing,
            DamageType::Fire,
        ] {
            let result = armor.hit(20, HitZone::LeftArm, damage_type);
            let expected_remaining = if damage_type == DamageType::ArmorPiercing {
                10 // AP halves what gets through
            } else {
                20
            };
            assert_eq!(
                result,
                DamageResult {
                    remaining_damage: expected_remaining,
                    absorbed_damage: 0,
                },
                "{:?}",
                damage_type
            );
            assert_eq!(armor.protection_current.get(&HitZone::LeftArm), Some(&0));
        }
        // the other arm is untouched
        assert_eq!(armor.protection_current.get(&HitZone::RightArm), Some(&10));
    }

    fn test_armor_hit(
        armor: &mut Armor,
        damage: i32,
        damage_type: DamageType,
        expected_remaining_damage: i32,
        expected_absorbed_damage: i32,
        expected_remaining_protection: i32,
    ) {
        let context = format!("{} {:?} against {}", damage, damage_type, armor.item.name);
        let result = armor.hit(damage, HitZone::Chest, damage_type);
        assert_eq!(
            result.remaining_damage, expected_remaining_damage,
            "{}: expected {} remaining damage, but was {}",
            context, expected_remaining_damage, result.remaining_damage
        );
        assert_eq!(
            result.absorbed_damage, expected_absorbed_damage,
            "{}: expected {} absorbed damage, but was {}",
            context, expected_absorbed_damage, result.absorbed_damage
        );
        assert_eq!(
            armor.protection_current.get(&HitZone::Chest),
            Some(&expected_remaining_protection),
            "{}: expected {} remaining protection, but was {:?}",
            context,
            expected_remaining_protection,
            armor.protection_current.get(&HitZone::Chest)
        );
    }
}
