//! How news spread: the earliest month each place learns of an event.
//!
//! An event is known where it happened from its month on. From a place that
//! knows it by month `t`:
//! - every [`Link`](super::Link) passes it on `delay_months` later;
//! - every carrier stop there that departs in month `t` or later takes it
//!   along, and each later stop of that carrier knows it from the month the
//!   carrier arrives.
//!
//! Both rules only ever move news forward in time, so a shortest-path search
//! over (month, place) finds the earliest month for every place.

use super::{CarrierId, Event, EventId, Month, PlaceId, World};
use serde::Serialize;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

/// How news reached a place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "how", rename_all = "snake_case")]
pub enum Via {
    /// It happened there.
    Origin,
    Link {
        from: PlaceId,
    },
    Carrier {
        carrier: CarrierId,
        from: PlaceId,
    },
}

/// From which month a place knows an event, and from where it came.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Reached {
    pub since: Month,
    pub via: Via,
}

/// The earliest month each place learns of news that started at `origin` in
/// `month`. Places it never reaches are missing.
pub fn spread(world: &World, origin: PlaceId, month: Month) -> HashMap<PlaceId, Reached> {
    let mut reached: HashMap<PlaceId, Reached> = HashMap::new();
    let mut queue = BinaryHeap::new();
    reached.insert(
        origin,
        Reached {
            since: month,
            via: Via::Origin,
        },
    );
    queue.push(Reverse((month, origin)));

    while let Some(Reverse((since, place))) = queue.pop() {
        if reached.get(&place).is_some_and(|r| r.since < since) {
            continue; // a stale queue entry
        }
        for (next, at, via) in onward(world, place, since) {
            let better = reached.get(&next).is_none_or(|r| at < r.since);
            if better {
                reached.insert(next, Reached { since: at, via });
                queue.push(Reverse((at, next)));
            }
        }
    }
    reached
}

/// Where news known at `place` by `since` goes next, and when it arrives.
fn onward(world: &World, place: PlaceId, since: Month) -> Vec<(PlaceId, Month, Via)> {
    let mut out = Vec::new();
    for link in &world.links {
        let other = if link.a == place {
            link.b
        } else if link.b == place {
            link.a
        } else {
            continue;
        };
        out.push((
            other,
            since.plus(link.delay_months),
            Via::Link { from: place },
        ));
    }
    for carrier in &world.carriers {
        for (i, stop) in carrier.stops.iter().enumerate() {
            if stop.place != place || stop.depart.month() < since {
                continue;
            }
            for later in &carrier.stops[i + 1..] {
                out.push((
                    later.place,
                    later.arrive.month().max(since),
                    Via::Carrier {
                        carrier: carrier.id,
                        from: place,
                    },
                ));
            }
        }
    }
    out
}

/// One event as known at a place.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Known {
    pub event: EventId,
    /// Where it happened.
    pub origin: PlaceId,
    /// When it happened.
    pub month: Month,
    pub text: String,
    /// Since when this place knows it.
    pub since: Month,
    pub via: Via,
}

/// What people at `place` know in `month`: every event that has reached the
/// place by then, newest news first.
pub fn knowledge(world: &World, place: PlaceId, month: Month) -> Vec<Known> {
    let mut known: Vec<Known> = world
        .events
        .iter()
        .filter(|event| event.month <= month)
        .filter_map(|event| {
            let reached = spread(world, event.place, event.month).remove(&place)?;
            (reached.since <= month).then(|| known(event, reached))
        })
        .collect();
    sort_newest_first(&mut known);
    known
}

/// How many events each place knows in `month` (places that know nothing
/// are missing). One spread per event, so cheap enough for an overview.
pub fn known_counts(world: &World, month: Month) -> HashMap<PlaceId, usize> {
    let mut counts = HashMap::new();
    for event in world.events.iter().filter(|e| e.month <= month) {
        for (place, reached) in spread(world, event.place, event.month) {
            if reached.since <= month {
                *counts.entry(place).or_insert(0) += 1;
            }
        }
    }
    counts
}

/// What a carrier brings along when it arrives at its stop number `stop`
/// (0-based): everything it took on at earlier stops.
pub fn carried(world: &World, carrier: CarrierId, stop: usize) -> Vec<Known> {
    let Some(carrier) = world.carrier(carrier) else {
        return Vec::new();
    };
    let earlier = &carrier.stops[..stop.min(carrier.stops.len())];
    let mut known: Vec<Known> = world
        .events
        .iter()
        .filter_map(|event| {
            let reached = spread(world, event.place, event.month);
            earlier.iter().find_map(|s| {
                let r = reached.get(&s.place)?;
                (r.since <= s.depart.month()).then(|| {
                    known(
                        event,
                        Reached {
                            since: r.since.max(s.arrive.month()),
                            via: Via::Carrier {
                                carrier: carrier.id,
                                from: s.place,
                            },
                        },
                    )
                })
            })
        })
        .collect();
    sort_newest_first(&mut known);
    known
}

fn known(event: &Event, reached: Reached) -> Known {
    Known {
        event: event.id,
        origin: event.place,
        month: event.month,
        text: event.text.clone(),
        since: reached.since,
        via: reached.via,
    }
}

fn sort_newest_first(known: &mut [Known]) {
    known.sort_by(|a, b| {
        b.month
            .cmp(&a.month)
            .then(a.origin.cmp(&b.origin))
            .then(a.event.cmp(&b.event))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::news::{Carrier, Day, Link, Place, Stop, StopId};

    const A: PlaceId = PlaceId(1);
    const B: PlaceId = PlaceId(2);
    const C: PlaceId = PlaceId(3);
    const D: PlaceId = PlaceId(4);
    const TRAIN: CarrierId = CarrierId(1);

    fn month(m: u32) -> Month {
        Month::new(2001, m).unwrap()
    }

    fn day(m: u32, d: u32) -> Day {
        Day::new(2001, m, d).unwrap()
    }

    fn world() -> World {
        let place = |id, name: &str| Place {
            id,
            parent: None,
            name: name.to_string(),
            attributes: String::new(),
        };
        World {
            places: vec![place(A, "A"), place(B, "B"), place(C, "C"), place(D, "D")],
            events: Vec::new(),
            links: Vec::new(),
            carriers: Vec::new(),
        }
    }

    fn event(world: &mut World, place: PlaceId, m: u32, text: &str) {
        let id = EventId(world.events.len() as i64 + 1);
        world.events.push(Event {
            id,
            place,
            month: month(m),
            text: text.to_string(),
        });
    }

    fn link(a: PlaceId, b: PlaceId, delay_months: u32) -> Link {
        Link { a, b, delay_months }
    }

    fn since(world: &World, origin: PlaceId, m: u32) -> Vec<(PlaceId, Month)> {
        let mut list: Vec<_> = spread(world, origin, month(m))
            .into_iter()
            .map(|(place, r)| (place, r.since))
            .collect();
        list.sort();
        list
    }

    #[test]
    fn without_links_news_stay_where_they_happened() {
        assert_eq!(since(&world(), A, 3), vec![(A, month(3))]);
    }

    #[test]
    fn links_add_their_delay_both_ways_and_the_fastest_path_wins() {
        let mut w = world();
        w.links = vec![link(A, B, 2), link(B, C, 0), link(A, C, 5)];
        assert_eq!(
            since(&w, A, 3),
            vec![(A, month(3)), (B, month(5)), (C, month(5))]
        );
        assert_eq!(
            since(&w, C, 1),
            vec![(A, month(3)), (B, month(1)), (C, month(1))]
        );
        let reached = spread(&w, A, month(3));
        assert_eq!(reached[&C].via, Via::Link { from: B });
    }

    #[test]
    fn a_carrier_takes_news_along_to_later_stops_only() {
        let mut w = world();
        w.carriers = vec![Carrier {
            id: TRAIN,
            name: "Train".to_string(),
            stops: vec![
                Stop {
                    id: StopId(0),
                    place: A,
                    arrive: day(1, 5),
                    depart: day(1, 20),
                },
                Stop {
                    id: StopId(0),
                    place: B,
                    arrive: day(2, 10),
                    depart: day(2, 15),
                },
                Stop {
                    id: StopId(0),
                    place: C,
                    arrive: day(4, 1),
                    depart: day(4, 3),
                },
            ],
        }];
        // Known at A in January: the train leaves A in January and brings it.
        assert_eq!(
            since(&w, A, 1),
            vec![(A, month(1)), (B, month(2)), (C, month(4))]
        );
        // News from B in March missed the train there; it is gone.
        assert_eq!(since(&w, B, 3), vec![(B, month(3))]);
        // The train does not carry news backwards.
        assert_eq!(since(&w, C, 1), vec![(C, month(1))]);
        // Happening at A after the train left: stays at A.
        assert_eq!(since(&w, A, 2), vec![(A, month(2))]);
        let reached = spread(&w, A, month(1));
        assert_eq!(
            reached[&C].via,
            Via::Carrier {
                carrier: TRAIN,
                from: A
            }
        );
    }

    #[test]
    fn links_and_carriers_combine() {
        let mut w = world();
        w.links = vec![link(D, A, 1)];
        w.carriers = vec![Carrier {
            id: TRAIN,
            name: "Train".to_string(),
            stops: vec![
                Stop {
                    id: StopId(0),
                    place: A,
                    arrive: day(3, 1),
                    depart: day(3, 5),
                },
                Stop {
                    id: StopId(0),
                    place: C,
                    arrive: day(6, 1),
                    depart: day(6, 5),
                },
            ],
        }];
        // D (Jan) -> A one month later (Feb) -> train leaves A in March -> C in June.
        assert_eq!(
            since(&w, D, 1),
            vec![(A, month(2)), (C, month(6)), (D, month(1))]
        );
    }

    #[test]
    fn knowledge_lists_what_has_arrived_by_the_month() {
        let mut w = world();
        w.links = vec![link(A, B, 2)];
        event(&mut w, A, 1, "old news from A");
        event(&mut w, A, 4, "fresh news from A");
        event(&mut w, B, 3, "local news at B");
        event(&mut w, C, 1, "unconnected C");

        let texts = |m| -> Vec<String> {
            knowledge(&w, B, month(m))
                .into_iter()
                .map(|k| k.text)
                .collect()
        };
        assert!(texts(2).is_empty());
        assert_eq!(texts(3), vec!["local news at B", "old news from A"]);
        assert_eq!(
            texts(6),
            vec!["fresh news from A", "local news at B", "old news from A"]
        );
        let counts = known_counts(&w, month(3));
        assert_eq!((counts[&A], counts[&B], counts[&C]), (1, 2, 1));
        assert_eq!(counts.get(&D), None);
        let first = &knowledge(&w, B, month(3))[1];
        assert_eq!(first.origin, A);
        assert_eq!(first.month, month(1));
        assert_eq!(first.since, month(3));
        assert_eq!(first.via, Via::Link { from: A });
    }

    #[test]
    fn carried_lists_what_the_carrier_took_on_at_earlier_stops() {
        let mut w = world();
        w.carriers = vec![Carrier {
            id: TRAIN,
            name: "Train".to_string(),
            stops: vec![
                Stop {
                    id: StopId(0),
                    place: A,
                    arrive: day(1, 1),
                    depart: day(1, 10),
                },
                Stop {
                    id: StopId(0),
                    place: B,
                    arrive: day(2, 1),
                    depart: day(2, 3),
                },
                Stop {
                    id: StopId(0),
                    place: C,
                    arrive: day(3, 1),
                    depart: day(3, 3),
                },
            ],
        }];
        event(&mut w, A, 1, "from A");
        event(&mut w, B, 2, "from B");
        event(&mut w, B, 5, "too late at B");
        let texts = |stop| -> Vec<String> {
            carried(&w, TRAIN, stop)
                .into_iter()
                .map(|k| k.text)
                .collect()
        };
        assert!(texts(0).is_empty());
        assert_eq!(texts(1), vec!["from A"]);
        assert_eq!(texts(2), vec!["from B", "from A"]);
        assert!(carried(&w, CarrierId(99), 1).is_empty());
    }
}
