//! Loot (#38): what the characters find when they search a place.
//!
//! Every [`Item`] has a weight and belongs to a [`Category`] (clothing, food,
//! books, ...). Without a place type, a roll works like the GM's weighted
//! list: 1..sum of all item weights, the item that number lands on. A
//! [`PlaceType`] (library, park, workshop) weights the categories instead:
//! the roll first picks a category by the place type's weights, then an item
//! of it by the item weights. A category the place type does not list is
//! never found there.
//!
//! An item's text may hold a choice in braces, filled in when rolled (see
//! [`fill`]): `{1-75: hand, 76-100: push} broom`, a dice count such as
//! `{1d100} cable ties`, or a category name, `bag with {Food}`.
//!
//! This module is pure; `store` keeps the lists in SQLite, `seed` reads the
//! starter list (`data/loot.toml`) and `service` is the loot part of the
//! service layer.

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

id_type!(CategoryId, ItemId, PlaceTypeId);

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Category {
    pub id: CategoryId,
    pub name: String,
    /// In the GM's order.
    pub items: Vec<Item>,
}

impl Category {
    pub fn total_weight(&self) -> u32 {
        self.items.iter().map(|i| i.weight).sum()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Item {
    pub id: ItemId,
    pub category: CategoryId,
    pub text: String,
    /// At least 1; higher is more likely.
    pub weight: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlaceType {
    pub id: PlaceTypeId,
    pub name: String,
    pub description: String,
    /// The categories found here with their weights, in category order;
    /// categories not listed are never found here.
    pub weights: Vec<CategoryWeight>,
}

impl PlaceType {
    pub fn weight_of(&self, category: CategoryId) -> u32 {
        self.weights
            .iter()
            .find(|w| w.category == category)
            .map_or(0, |w| w.weight)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CategoryWeight {
    pub category: CategoryId,
    /// At least 1.
    pub weight: u32,
}

/// One weighted roll: the index of the thing picked, the roll and the total.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Picked {
    pub index: usize,
    /// 1..=total, as on the GM's spreadsheet.
    pub roll: u32,
    pub total: u32,
}

/// Rolls 1..=sum of weights and returns the thing that number falls on, in
/// the given order. `None` if the weights sum to 0.
pub fn pick_weighted<T>(
    things: &[T],
    weight: impl Fn(&T) -> u32,
    roller: &mut dyn DieRoller,
) -> Option<Picked> {
    let total: u32 = things.iter().map(&weight).sum();
    if total == 0 {
        return None;
    }
    let roll = roller.die(total as i32).clamp(1, total as i32) as u32;
    let mut upto = 0;
    let index = things.iter().position(|t| {
        upto += weight(t);
        roll <= upto
    })?;
    Some(Picked { index, roll, total })
}

/// One item found.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Found {
    pub item: ItemId,
    pub category: CategoryId,
    pub category_name: String,
    /// The item's text with its choices filled in.
    pub text: String,
    /// The roll on the item weights (within the category with a place type).
    pub roll: u32,
    pub total: u32,
}

/// Rolls one item: over all items by their weights without a place type,
/// else a category by the place type's weights and an item of it. `None` if
/// there is nothing to find (no items, or none in the place type's
/// categories).
pub fn find_one(
    categories: &[Category],
    place_type: Option<&PlaceType>,
    roller: &mut dyn DieRoller,
) -> Option<Found> {
    let (category, item, picked) = match place_type {
        None => {
            let all: Vec<(&Category, &Item)> = categories
                .iter()
                .flat_map(|c| c.items.iter().map(move |i| (c, i)))
                .collect();
            let picked = pick_weighted(&all, |(_, i)| i.weight, roller)?;
            let (category, item) = all[picked.index];
            (category, item, picked)
        }
        Some(place_type) => {
            let weight = |c: &Category| {
                if c.items.is_empty() {
                    0
                } else {
                    place_type.weight_of(c.id)
                }
            };
            let category = &categories[pick_weighted(categories, weight, roller)?.index];
            let picked = pick_weighted(&category.items, |i| i.weight, roller)?;
            (category, &category.items[picked.index], picked)
        }
    };
    Some(Found {
        item: item.id,
        category: category.id,
        category_name: category.name.clone(),
        text: fill(&item.text, categories, roller),
        roll: picked.roll,
        total: picked.total,
    })
}

/// How deep `{Category}` references are followed; deeper ones stay as
/// written, so an item naming its own category cannot loop.
const MAX_DEPTH: usize = 5;

/// Fills every choice in braces:
/// - `{1-75: hand, 76-100: push}`: rolls 1..the highest number and takes the
///   part whose range holds it (`;` separates as well as `,`; a roll in a
///   gap takes the next part);
/// - `{1d100}`, `{2d6}`: a dice roll;
/// - `{Food}`: a rolled item of that category (ignoring case), filled in.
///
/// Anything else in braces, and a stray brace, stays as written.
pub fn fill(text: &str, categories: &[Category], roller: &mut dyn DieRoller) -> String {
    fill_at(text, categories, roller, 0)
}

fn fill_at(
    text: &str,
    categories: &[Category],
    roller: &mut dyn DieRoller,
    depth: usize,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            break;
        };
        out.push_str(&rest[..open]);
        let inside = &after[..close];
        let filled = if let Some(parts) = variants(inside) {
            Some(roll_variant(&parts, roller).to_string())
        } else if let Some((count, sides)) = dice(inside) {
            Some(
                (0..count)
                    .map(|_| roller.die(sides))
                    .sum::<i32>()
                    .to_string(),
            )
        } else if depth < MAX_DEPTH {
            find_category(categories, inside)
                .and_then(|c| {
                    pick_weighted(&c.items, |i| i.weight, roller).map(|p| &c.items[p.index])
                })
                .map(|item| fill_at(&item.text, categories, roller, depth + 1))
        } else {
            None
        };
        match filled {
            Some(text) => out.push_str(&text),
            None => out.push_str(&rest[open..open + close + 2]),
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}

/// `1-75: hand, 76-100: push` as `[(75, "hand"), (100, "push")]`: the upper
/// end of each range with its text. `None` unless every part has a range.
fn variants(inside: &str) -> Option<Vec<(u32, &str)>> {
    let parts: Vec<(u32, &str)> = inside
        .split([',', ';'])
        .map(|part| {
            let (range, text) = part.split_once(':')?;
            let high = match range.split_once('-') {
                Some((low, high)) => {
                    low.trim().parse::<u32>().ok()?;
                    high.trim().parse::<u32>().ok()?
                }
                None => range.trim().parse::<u32>().ok()?,
            };
            Some((high, text.trim()))
        })
        .collect::<Option<_>>()?;
    (!parts.is_empty()).then_some(parts)
}

fn roll_variant<'a>(parts: &[(u32, &'a str)], roller: &mut dyn DieRoller) -> &'a str {
    let top = parts
        .iter()
        .map(|(high, _)| *high)
        .max()
        .unwrap_or(1)
        .max(1);
    let roll = roller.die(top as i32).clamp(1, top as i32) as u32;
    parts
        .iter()
        .find(|(high, _)| roll <= *high)
        .or(parts.last())
        .map_or("", |(_, text)| text)
}

/// `2d6` (or `2W6`, the German dice letter) as `(2, 6)`; at most 100 dice.
fn dice(inside: &str) -> Option<(u32, i32)> {
    let inside = inside.trim().to_lowercase();
    let (count, sides) = inside.split_once(['d', 'w'])?;
    let count: u32 = if count.is_empty() {
        1
    } else {
        count.parse().ok()?
    };
    let sides: i32 = sides.parse().ok()?;
    ((1..=100).contains(&count) && sides >= 1).then_some((count, sides))
}

/// A category by name, ignoring case and surrounding spaces.
pub fn find_category<'a>(categories: &'a [Category], name: &str) -> Option<&'a Category> {
    let name = name.trim().to_lowercase();
    categories.iter().find(|c| c.name.to_lowercase() == name)
}

/// A place type by name, ignoring case and surrounding spaces.
pub fn find_place_type<'a>(place_types: &'a [PlaceType], name: &str) -> Option<&'a PlaceType> {
    let name = name.trim().to_lowercase();
    place_types.iter().find(|p| p.name.to_lowercase() == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusted_punk::SequenceRoller;

    fn category(id: i64, name: &str, items: &[(&str, u32)]) -> Category {
        Category {
            id: CategoryId(id),
            name: name.to_string(),
            items: items
                .iter()
                .enumerate()
                .map(|(i, (text, weight))| Item {
                    id: ItemId(id * 100 + i as i64),
                    category: CategoryId(id),
                    text: text.to_string(),
                    weight: *weight,
                })
                .collect(),
        }
    }

    fn sample() -> Vec<Category> {
        vec![
            category(1, "Clothing", &[("socks", 3), ("coat", 1)]),
            category(2, "Books", &[("novel", 2)]),
            category(3, "Empty", &[]),
        ]
    }

    fn texts(found: Option<Found>) -> (String, String, u32, u32) {
        let f = found.unwrap();
        (f.category_name, f.text, f.roll, f.total)
    }

    #[test]
    fn without_a_place_type_the_roll_runs_over_all_item_weights() {
        let cats = sample();
        let roll = |n| texts(find_one(&cats, None, &mut SequenceRoller::new(vec![n])));
        assert_eq!(roll(1), ("Clothing".into(), "socks".into(), 1, 6));
        assert_eq!(roll(3), ("Clothing".into(), "socks".into(), 3, 6));
        assert_eq!(roll(4), ("Clothing".into(), "coat".into(), 4, 6));
        assert_eq!(roll(5), ("Books".into(), "novel".into(), 5, 6));
        assert_eq!(roll(6), ("Books".into(), "novel".into(), 6, 6));
    }

    #[test]
    fn a_place_type_picks_a_category_first_and_never_an_unlisted_one() {
        let cats = sample();
        let library = PlaceType {
            id: PlaceTypeId(1),
            name: "Library".into(),
            description: String::new(),
            weights: vec![
                CategoryWeight {
                    category: CategoryId(2),
                    weight: 9,
                },
                CategoryWeight {
                    category: CategoryId(3),
                    weight: 50,
                },
            ],
        };
        // Clothing is not listed and Empty has no items: always a book.
        for n in [1, 5, 9] {
            let found = find_one(&cats, Some(&library), &mut SequenceRoller::new(vec![n, 2]));
            assert_eq!(texts(found), ("Books".into(), "novel".into(), 2, 2));
        }
        let nothing = PlaceType {
            weights: vec![],
            ..library
        };
        assert_eq!(
            find_one(&cats, Some(&nothing), &mut SequenceRoller::new(vec![1])),
            None
        );
    }

    #[test]
    fn nothing_to_find_in_an_empty_list() {
        assert_eq!(find_one(&[], None, &mut SequenceRoller::new(vec![1])), None);
    }

    #[test]
    fn fill_takes_the_variant_whose_range_holds_the_roll() {
        let text = "{1-75: hand, 76-100: push} broom";
        let filled = |n| fill(text, &[], &mut SequenceRoller::new(vec![n]));
        assert_eq!(filled(1), "hand broom");
        assert_eq!(filled(75), "hand broom");
        assert_eq!(filled(76), "push broom");
        assert_eq!(filled(100), "push broom");
        // Semicolons work too; a roll in a gap takes the next part.
        let gap = "{1-10: long; 11-65: medium; 67-100: short}";
        assert_eq!(fill(gap, &[], &mut SequenceRoller::new(vec![66])), "short");
    }

    #[test]
    fn fill_rolls_dice_and_categories_and_keeps_the_rest() {
        let cats = sample();
        let mut roller = SequenceRoller::new(vec![40, 2, 4, 4]);
        assert_eq!(
            fill(
                "{1d100} cable ties, {2W6} pegs, a {clothing}",
                &cats,
                &mut roller
            ),
            "40 cable ties, 6 pegs, a coat"
        );
        let mut roller = SequenceRoller::new(vec![]);
        assert_eq!(
            fill("{n x m} mm, {Unknown}, {0d6}, {open", &cats, &mut roller),
            "{n x m} mm, {Unknown}, {0d6}, {open"
        );
    }

    #[test]
    fn fill_stops_at_a_category_naming_itself() {
        let cats = vec![category(1, "Box", &[("box in a {Box}", 1)])];
        let mut roller = SequenceRoller::new(vec![1; MAX_DEPTH]);
        assert_eq!(
            fill("{Box}", &cats, &mut roller),
            "box in a box in a box in a box in a box in a {Box}"
        );
    }
}
