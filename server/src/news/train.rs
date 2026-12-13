//! Train lines: carrier schedules computed from stations, distances and stays.

use super::{Day, LineId, PlaceId, Stop};
use serde::Serialize;

/// A railway with its stations in order.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Line {
    pub id: LineId,
    pub name: String,
    /// How far a train gets per travel day; a leg takes whole days, rounded up.
    pub km_per_day: u32,
    pub stations: Vec<Station>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Station {
    pub place: PlaceId,
    /// Distance from the first station of the line.
    pub km: u32,
    /// How long a train stays.
    pub stay_days: u32,
}

impl Line {
    /// Index of the station at `place`.
    pub fn station_at(&self, place: PlaceId) -> Option<usize> {
        self.stations.iter().position(|s| s.place == place)
    }

    /// Whole travel days between two stations.
    pub fn travel_days(&self, from: usize, to: usize) -> u32 {
        let km = self.stations[from].km.abs_diff(self.stations[to].km);
        km.div_ceil(self.km_per_day.max(1))
    }

    /// The stops of a train that arrives at station `from` on `arrive` and
    /// runs to station `to` (either direction), stopping at every station in
    /// between. It stays its `stay_days` at each, also at the last one.
    pub fn schedule(&self, from: usize, to: usize, arrive: Day) -> Vec<Stop> {
        let order: Vec<usize> = if from <= to {
            (from..=to).collect()
        } else {
            (to..=from).rev().collect()
        };
        let mut stops = Vec::with_capacity(order.len());
        let mut at = arrive;
        for (n, &i) in order.iter().enumerate() {
            if n > 0 {
                at = at.plus(self.travel_days(order[n - 1], i));
            }
            let depart = at.plus(self.stations[i].stay_days);
            stops.push(Stop {
                place: self.stations[i].place,
                arrive: at,
                depart,
            });
            at = depart;
        }
        stops
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line() -> Line {
        let station = |place, km, stay_days| Station {
            place: PlaceId(place),
            km,
            stay_days,
        };
        Line {
            id: LineId(1),
            name: "Line".to_string(),
            km_per_day: 100,
            stations: vec![station(1, 0, 10), station(2, 250, 2), station(3, 300, 5)],
        }
    }

    fn day(s: &str) -> Day {
        s.parse().unwrap()
    }

    #[test]
    fn travel_days_round_up() {
        let line = line();
        assert_eq!(line.travel_days(0, 1), 3);
        assert_eq!(line.travel_days(1, 2), 1);
        assert_eq!(line.travel_days(2, 0), 3);
    }

    #[test]
    fn schedule_runs_both_ways() {
        let line = line();
        let out = line.schedule(0, 2, day("2001-01-01"));
        let summary: Vec<_> = out
            .iter()
            .map(|s| (s.place.0, s.arrive.to_string(), s.depart.to_string()))
            .collect();
        assert_eq!(
            summary,
            vec![
                (1, "2001-01-01".into(), "2001-01-11".into()),
                (2, "2001-01-14".into(), "2001-01-16".into()),
                (3, "2001-01-17".into(), "2001-01-22".into()),
            ]
        );
        let back = line.schedule(2, 1, day("2001-02-01"));
        assert_eq!(back.len(), 2);
        assert_eq!(back[1].place, PlaceId(2));
        assert_eq!(back[1].arrive, day("2001-02-07"));
        assert_eq!(line.schedule(1, 1, day("2001-02-01")).len(), 1);
        assert_eq!(line.station_at(PlaceId(3)), Some(2));
    }
}
