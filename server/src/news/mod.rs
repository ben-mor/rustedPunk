//! News tracker (#35): which place knows which news when.
//!
//! The GM enters events (what happened, where, in which month). News spread
//! over [`Link`]s between places (with a delay in months) and with
//! [`Carrier`]s, travelling traders such as trains, which pick up what a place
//! knows when they leave and bring it to every later stop. How far they get
//! depends on the event's newsworthiness, which drops by one per hop. [`spread`]
//! computes when each place learns of an event; [`spread::knowledge`]
//! answers "what do people at place X know in month M".
//!
//! This module and its pure submodules (`spread`, `train`, `gnumeric`) need
//! no database; `store` keeps a campaign's news in SQLite, `import` reads
//! the GM's spreadsheet and `service` is the news part of the service layer.

pub mod gnumeric;
pub mod import;
pub mod service;
pub mod spread;
pub mod store;
pub mod train;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::str::FromStr;

/// A calendar month, counted as `year * 12 + (month - 1)`; news are tracked
/// per month. Written `YYYY-MM`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Month(pub i32);

impl Month {
    /// `month` is 1–12.
    pub fn new(year: i32, month: u32) -> Option<Month> {
        (1..=12)
            .contains(&month)
            .then(|| Month(year * 12 + month as i32 - 1))
    }

    pub fn year(self) -> i32 {
        self.0.div_euclid(12)
    }

    /// 1–12.
    pub fn month(self) -> u32 {
        self.0.rem_euclid(12) as u32 + 1
    }

    pub fn plus(self, months: u32) -> Month {
        Month(self.0 + months as i32)
    }
}

impl fmt::Display for Month {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}", self.year(), self.month())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseDateError(String);

impl fmt::Display for ParseDateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "not a valid date: {:?}", self.0)
    }
}

impl std::error::Error for ParseDateError {}

impl FromStr for Month {
    type Err = ParseDateError;

    /// `YYYY-MM`.
    fn from_str(s: &str) -> Result<Month, ParseDateError> {
        let err = || ParseDateError(s.to_string());
        let (year, month) = s.split_once('-').ok_or_else(err)?;
        let year = year.parse().map_err(|_| err())?;
        let month = month.parse().map_err(|_| err())?;
        Month::new(year, month).ok_or_else(err)
    }
}

/// A calendar day, counted from 1970-01-01; carriers travel by days. Written
/// `YYYY-MM-DD`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Day(pub i32);

impl Day {
    /// `None` for impossible dates such as 2002-02-30.
    pub fn new(year: i32, month: u32, day: u32) -> Option<Day> {
        let candidate = Day(days_from_civil(year, month, day));
        (candidate.ymd() == (year, month, day)).then_some(candidate)
    }

    pub fn ymd(self) -> (i32, u32, u32) {
        civil_from_days(self.0)
    }

    pub fn month(self) -> Month {
        let (year, month, _) = self.ymd();
        Month(year * 12 + month as i32 - 1)
    }

    pub fn plus(self, days: u32) -> Day {
        Day(self.0 + days as i32)
    }
}

impl fmt::Display for Day {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (year, month, day) = self.ymd();
        write!(f, "{year:04}-{month:02}-{day:02}")
    }
}

impl FromStr for Day {
    type Err = ParseDateError;

    /// `YYYY-MM-DD`.
    fn from_str(s: &str) -> Result<Day, ParseDateError> {
        let err = || ParseDateError(s.to_string());
        let mut parts = s.splitn(3, '-');
        let mut next = || -> Result<i64, ParseDateError> {
            parts.next().ok_or_else(err)?.parse().map_err(|_| err())
        };
        let (year, month, day) = (next()?, next()?, next()?);
        let year = i32::try_from(year).map_err(|_| err())?;
        let month = u32::try_from(month).map_err(|_| err())?;
        let day = u32::try_from(day).map_err(|_| err())?;
        Day::new(year, month, day).ok_or_else(err)
    }
}

// Howard Hinnant's algorithms for the proleptic Gregorian calendar.
fn days_from_civil(year: i32, month: u32, day: u32) -> i32 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = month as i32;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day as i32 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days: i32) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i32::from(month <= 2);
    (year, month, day)
}

macro_rules! string_serde {
    ($ty:ty) => {
        impl Serialize for $ty {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.collect_str(self)
            }
        }

        impl<'de> Deserialize<'de> for $ty {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<$ty, D::Error> {
                let text = String::deserialize(d)?;
                text.parse().map_err(serde::de::Error::custom)
            }
        }
    };
}

string_serde!(Month);
string_serde!(Day);

macro_rules! id_type {
    ($($name:ident),+) => {$(
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub i64);

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }
    )+};
}

id_type!(PlaceId, EventId, CarrierId, StopId, LineId);

/// A city, a sub-area of one, or a group with news of its own.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Place {
    pub id: PlaceId,
    /// The city a sub-area belongs to.
    pub parent: Option<PlaceId>,
    pub name: String,
    /// What the place is like (trade, industry, ...), a hint for new events.
    pub attributes: String,
}

/// How many hops news of a new or imported event travel: most news travel
/// about five stations along a train line; beyond that nobody cares.
pub const DEFAULT_NEWSWORTHINESS: u32 = 5;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Event {
    pub id: EventId,
    pub place: PlaceId,
    pub month: Month,
    pub text: String,
    /// How far the news travel, set by the GM: one less per hop, and at 0
    /// they stop (see [`spread`]).
    pub newsworthiness: u32,
}

/// A connection between two places, entered by the GM: only connected
/// places pass news to each other. News known at one end is known at the
/// other `delay_months` later. Works both ways.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub a: PlaceId,
    pub b: PlaceId,
    #[serde(default)]
    pub delay_months: u32,
    /// How far the way is, if the GM knows.
    #[serde(default)]
    pub km: Option<u32>,
    /// How many days travellers usually take, if the GM knows.
    #[serde(default)]
    pub travel_days: Option<u32>,
}

impl Link {
    /// A connection without a known distance.
    pub fn new(a: PlaceId, b: PlaceId, delay_months: u32) -> Link {
        Link {
            a,
            b,
            delay_months,
            km: None,
            travel_days: None,
        }
    }

    /// The other end, if `place` is one end.
    pub fn other_end(&self, place: PlaceId) -> Option<PlaceId> {
        if self.a == place {
            Some(self.b)
        } else if self.b == place {
            Some(self.a)
        } else {
            None
        }
    }
}

/// A traveller: a travelling trader such as a train or an expedition. It
/// takes along what a place knows in the month it leaves and brings that to
/// every later stop. The GM enters its stops by hand (#60): where it will be
/// when.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Carrier {
    pub id: CarrierId,
    pub name: String,
    /// In date order, which is the travel order.
    pub stops: Vec<Stop>,
}

/// One stay of a traveller at a place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Stop {
    pub id: StopId,
    pub place: PlaceId,
    pub arrive: Day,
    pub depart: Day,
}

/// Where a traveller will be when: a stop before it is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StopTimes {
    pub place: PlaceId,
    pub arrive: Day,
    /// The day it leaves; a stop without one is passing through (leaves the
    /// day it arrives).
    #[serde(default)]
    pub depart: Option<Day>,
}

impl StopTimes {
    pub fn new(place: PlaceId, arrive: Day, depart: Day) -> StopTimes {
        StopTimes {
            place,
            arrive,
            depart: Some(depart),
        }
    }

    pub fn depart(&self) -> Day {
        self.depart.unwrap_or(self.arrive)
    }

    /// Whether a traveller at both stops would be in two places at once.
    /// Stops may touch: leaving one place and arriving at the next the same
    /// day is fine.
    pub fn overlaps(&self, other: &Stop) -> bool {
        self.arrive < other.depart && other.arrive < self.depart()
    }
}

/// Everything the news tracker knows about one campaign.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct World {
    /// In the GM's order; sub-areas follow their city.
    pub places: Vec<Place>,
    pub events: Vec<Event>,
    pub links: Vec<Link>,
    pub carriers: Vec<Carrier>,
}

impl World {
    pub fn place(&self, id: PlaceId) -> Option<&Place> {
        self.places.iter().find(|p| p.id == id)
    }

    pub fn place_name(&self, id: PlaceId) -> &str {
        self.place(id).map_or("?", |p| p.name.as_str())
    }

    pub fn carrier(&self, id: CarrierId) -> Option<&Carrier> {
        self.carriers.iter().find(|c| c.id == id)
    }

    /// Whether `place` is `ancestor` or lies inside it (a sub-area, or a
    /// sub-area of one, ...).
    pub fn is_within(&self, place: PlaceId, ancestor: PlaceId) -> bool {
        let mut current = Some(place);
        for _ in 0..=self.places.len() {
            match current {
                Some(id) if id == ancestor => return true,
                Some(id) => current = self.place(id).and_then(|p| p.parent),
                None => return false,
            }
        }
        false // a cycle; the service never makes one
    }
}

/// Places as a tree: top-level places in the given order, each followed by
/// its sub-areas (in the given order, recursively). Places whose parent is
/// missing count as top-level.
pub fn tree_order(places: Vec<Place>) -> Vec<Place> {
    let known: std::collections::HashSet<PlaceId> = places.iter().map(|p| p.id).collect();
    let is_root = |p: &Place| p.parent.is_none_or(|parent| !known.contains(&parent));
    let mut ordered = Vec::with_capacity(places.len());
    let mut stack: Vec<&Place> = places.iter().filter(|p| is_root(p)).rev().collect();
    while let Some(place) = stack.pop() {
        ordered.push(place.clone());
        stack.extend(places.iter().filter(|p| p.parent == Some(place.id)).rev());
    }
    ordered
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months_count_across_years() {
        let dec = Month::new(2001, 12).unwrap();
        assert_eq!(dec.plus(1), Month::new(2002, 1).unwrap());
        assert_eq!(dec.to_string(), "2001-12");
        assert_eq!("2002-01".parse::<Month>().unwrap(), dec.plus(1));
        assert!("2002-13".parse::<Month>().is_err());
        assert!("2002".parse::<Month>().is_err());
        assert_eq!(Month::new(2001, 0), None);
    }

    #[test]
    fn days_follow_the_calendar() {
        assert_eq!(Day::new(1970, 1, 1), Some(Day(0)));
        let leap = Day::new(2000, 2, 29).unwrap();
        assert_eq!(leap.plus(1).to_string(), "2000-03-01");
        assert_eq!(Day::new(2001, 2, 29), None);
        let day: Day = "2002-03-31".parse().unwrap();
        assert_eq!(day.month(), Month::new(2002, 3).unwrap());
        assert_eq!(day.plus(1).month(), Month::new(2002, 4).unwrap());
        assert!("2002-02-30".parse::<Day>().is_err());
        for n in [-800_000, -1, 0, 11_000, 40_000, 800_000] {
            let (y, m, d) = Day(n).ymd();
            assert_eq!(Day::new(y, m, d), Some(Day(n)));
        }
    }

    fn place(id: i64, parent: Option<i64>) -> Place {
        Place {
            id: PlaceId(id),
            parent: parent.map(PlaceId),
            name: format!("P{id}"),
            attributes: String::new(),
        }
    }

    #[test]
    fn sub_areas_follow_their_place_in_tree_order() {
        // 4 was added later as a sub-area of 1, 5 is a sub-area of 4.
        let places = vec![
            place(1, None),
            place(2, Some(1)),
            place(3, None),
            place(4, Some(1)),
            place(5, Some(4)),
        ];
        let ids: Vec<i64> = tree_order(places.clone()).iter().map(|p| p.id.0).collect();
        assert_eq!(ids, vec![1, 2, 4, 5, 3]);

        let world = World {
            places,
            ..World::default()
        };
        assert!(world.is_within(PlaceId(5), PlaceId(1)));
        assert!(world.is_within(PlaceId(4), PlaceId(4)));
        assert!(!world.is_within(PlaceId(1), PlaceId(4)));
        assert!(!world.is_within(PlaceId(3), PlaceId(1)));
    }

    #[test]
    fn dates_serialize_as_text() {
        let month = Month::new(2002, 4).unwrap();
        assert_eq!(serde_json::to_string(&month).unwrap(), "\"2002-04\"");
        let back: Month = serde_json::from_str("\"2002-04\"").unwrap();
        assert_eq!(back, month);
        let day = Day::new(2002, 4, 9).unwrap();
        assert_eq!(serde_json::to_string(&day).unwrap(), "\"2002-04-09\"");
    }
}
