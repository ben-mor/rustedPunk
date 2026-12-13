//! How news spread: the earliest month each place learns of an event.
//!
//! An event is known where it happened from its month on. From a place that
//! knows it by month `t`:
//! - every [`Link`](super::Link) passes it on `delay_months` later;
//! - every carrier stop there that departs in month `t` or later takes it
//!   along, and each later stop of that carrier knows it from the month the
//!   carrier arrives.
//!
//! The event's newsworthiness drops by one per hop: each connection between
//! two places and each leg of a traveller from one stop to the next. At 0 the
//! news stop travelling. A connection between a place and its own sub-area
//! is no hop: news pass it even at 0, so a city's quarters know what the
//! city knows.
//!
//! Both rules only ever move news forward in time. A place may learn of an
//! event early with little newsworthiness left and later with more (by a
//! shorter way), and only the latter may get further; so the search keeps,
//! per place, every arrival that no other one beats in both month and
//! newsworthiness left (a shortest-path search over month, place and what
//! is left).

use super::{CarrierId, Event, EventId, Link, Month, PlaceId, World};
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

/// From which month a place knows an event, from where it came, and how
/// much of its newsworthiness is left there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Reached {
    pub since: Month,
    pub via: Via,
    /// How many more hops the news can travel from here.
    pub left: u32,
}

/// The earliest month each place learns of the event. Places it never
/// reaches are missing.
pub fn spread(world: &World, event: &Event) -> HashMap<PlaceId, Reached> {
    arrivals(world, event)
        .into_iter()
        .map(|(place, front)| (place, front[0]))
        .collect()
}

/// Every arrival of the event at each place that no other one beats: in
/// month order, each later one with more newsworthiness left.
fn arrivals(world: &World, event: &Event) -> HashMap<PlaceId, Vec<Reached>> {
    let mut fronts: HashMap<PlaceId, Vec<Reached>> = HashMap::new();
    let mut queue = BinaryHeap::new();
    let start = Reached {
        since: event.month,
        via: Via::Origin,
        left: event.newsworthiness,
    };
    fronts.insert(event.place, vec![start]);
    // Earliest first; of the same month, the one with most left.
    queue.push(Reverse((start.since, Reverse(start.left), event.place)));

    while let Some(Reverse((since, Reverse(left), place))) = queue.pop() {
        let current = fronts[&place]
            .iter()
            .any(|r| r.since == since && r.left == left);
        if !current {
            continue; // beaten by an arrival found later
        }
        for (next, at, via, hops) in onward(world, place, since, left) {
            let reached = Reached {
                since: at,
                via,
                left: left - hops,
            };
            if improve(fronts.entry(next).or_default(), reached) {
                queue.push(Reverse((at, Reverse(reached.left), next)));
            }
        }
    }
    fronts
}

/// Adds `new` to a place's arrivals unless one as early with as much left is
/// there; drops those `new` beats. Keeps the list in month order.
fn improve(front: &mut Vec<Reached>, new: Reached) -> bool {
    if front
        .iter()
        .any(|r| r.since <= new.since && r.left >= new.left)
    {
        return false;
    }
    front.retain(|r| !(new.since <= r.since && new.left >= r.left));
    front.push(new);
    front.sort_by_key(|r| r.since);
    true
}

/// Hops a connection costs: none between a place and its own sub-area.
fn link_hops(world: &World, link: &Link) -> u32 {
    let inside = |child: PlaceId, parent: PlaceId| {
        world.place(child).is_some_and(|p| p.parent == Some(parent))
    };
    if inside(link.a, link.b) || inside(link.b, link.a) {
        0
    } else {
        1
    }
}

/// Where news known at `place` by `since`, with `left` hops to go, goes
/// next: the place, when it arrives, how, and the hops it takes.
fn onward(
    world: &World,
    place: PlaceId,
    since: Month,
    left: u32,
) -> Vec<(PlaceId, Month, Via, u32)> {
    let mut out = Vec::new();
    for link in &world.links {
        let Some(other) = link.other_end(place) else {
            continue;
        };
        let hops = link_hops(world, link);
        if hops <= left {
            out.push((
                other,
                since.plus(link.delay_months),
                Via::Link { from: place },
                hops,
            ));
        }
    }
    for carrier in &world.carriers {
        for (i, stop) in carrier.stops.iter().enumerate() {
            if stop.place != place || stop.depart.month() < since {
                continue;
            }
            let via = Via::Carrier {
                carrier: carrier.id,
                from: place,
            };
            for (legs, later) in (1..=left).zip(&carrier.stops[i + 1..]) {
                out.push((later.place, later.arrive.month().max(since), via, legs));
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
    /// The event's newsworthiness where it happened.
    pub newsworthiness: u32,
    /// Since when this place knows it.
    pub since: Month,
    pub via: Via,
    /// How much of the newsworthiness is left here: how many more hops the
    /// news can travel.
    pub left: u32,
}

/// What people at `place` know in `month`: every event that has reached the
/// place by then, newest news first. `since` and `via` tell how it first
/// arrived, `left` the most newsworthiness that has arrived by `month`.
pub fn knowledge(world: &World, place: PlaceId, month: Month) -> Vec<Known> {
    let mut known: Vec<Known> = world
        .events
        .iter()
        .filter(|event| event.month <= month)
        .filter_map(|event| {
            let front = arrivals(world, event).remove(&place)?;
            let best = front.iter().rev().find(|r| r.since <= month)?;
            Some(known(
                event,
                Reached {
                    left: best.left,
                    ..front[0]
                },
            ))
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
        for (place, reached) in spread(world, event) {
            if reached.since <= month {
                *counts.entry(place).or_insert(0) += 1;
            }
        }
    }
    counts
}

/// What a carrier brings along when it arrives at its stop number `stop`
/// (0-based): everything it took on at earlier stops with enough
/// newsworthiness left for the legs since. `left` is what is left on
/// arrival, at best.
pub fn carried(world: &World, carrier: CarrierId, stop: usize) -> Vec<Known> {
    let Some(carrier) = world.carrier(carrier) else {
        return Vec::new();
    };
    let stop = stop.min(carrier.stops.len());
    let mut known: Vec<Known> = world
        .events
        .iter()
        .filter_map(|event| {
            let fronts = arrivals(world, event);
            let mut best: Option<Reached> = None;
            for (i, s) in carrier.stops[..stop].iter().enumerate() {
                let legs = (stop - i) as u32;
                let Some(front) = fronts.get(&s.place) else {
                    continue;
                };
                let taken = front
                    .iter()
                    .rev()
                    .find(|r| r.since <= s.depart.month() && r.left >= legs);
                if let Some(r) = taken {
                    if best.is_none_or(|b| r.left - legs > b.left) {
                        best = Some(Reached {
                            since: r.since.max(s.arrive.month()),
                            via: Via::Carrier {
                                carrier: carrier.id,
                                from: s.place,
                            },
                            left: r.left - legs,
                        });
                    }
                }
            }
            best.map(|reached| known(event, reached))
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
        newsworthiness: event.newsworthiness,
        since: reached.since,
        via: reached.via,
        left: reached.left,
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
    use crate::news::{Carrier, Day, Link, Place, Stop, StopId, DEFAULT_NEWSWORTHINESS};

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
        world.events.push(news(place, m, DEFAULT_NEWSWORTHINESS));
        let event = world.events.last_mut().unwrap();
        event.id = id;
        event.text = text.to_string();
    }

    fn news(place: PlaceId, m: u32, newsworthiness: u32) -> Event {
        Event {
            id: EventId(1),
            place,
            month: month(m),
            text: "news".to_string(),
            newsworthiness,
        }
    }

    fn link(a: PlaceId, b: PlaceId, delay_months: u32) -> Link {
        Link::new(a, b, delay_months)
    }

    fn since(world: &World, origin: PlaceId, m: u32) -> Vec<(PlaceId, Month)> {
        let mut list: Vec<_> = spread(world, &news(origin, m, DEFAULT_NEWSWORTHINESS))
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
        let reached = spread(&w, &news(A, 3, DEFAULT_NEWSWORTHINESS));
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
        let reached = spread(&w, &news(A, 1, DEFAULT_NEWSWORTHINESS));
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

    fn left(world: &World, event: &Event) -> Vec<(PlaceId, Month, u32)> {
        let mut list: Vec<_> = spread(world, event)
            .into_iter()
            .map(|(place, r)| (place, r.since, r.left))
            .collect();
        list.sort();
        list
    }

    fn stop(place: PlaceId, arrive: Day, depart: Day) -> Stop {
        Stop {
            id: StopId(0),
            place,
            arrive,
            depart,
        }
    }

    #[test]
    fn newsworthiness_drops_by_one_per_connection() {
        let mut w = world();
        w.links = vec![link(A, B, 0), link(B, C, 1), link(C, D, 0)];
        assert_eq!(
            left(&w, &news(A, 1, 2)),
            vec![(A, month(1), 2), (B, month(1), 1), (C, month(2), 0)]
        );
        // Worth 0, such as weather: stays where it happened.
        assert_eq!(left(&w, &news(B, 1, 0)), vec![(B, month(1), 0)]);
    }

    #[test]
    fn the_way_to_a_sub_area_is_no_hop() {
        let mut w = world();
        w.places[1].parent = Some(A); // B is a quarter of A
        w.places[2].parent = Some(A); // so is C
        w.links = vec![link(A, B, 0), link(A, C, 0), link(A, D, 0)];
        // Known in one quarter, the whole city knows it, even at 0.
        assert_eq!(
            left(&w, &news(B, 1, 0)),
            vec![(A, month(1), 0), (B, month(1), 0), (C, month(1), 0)]
        );
        assert_eq!(left(&w, &news(B, 1, 1))[3], (D, month(1), 0));
    }

    #[test]
    fn each_leg_of_a_traveller_is_a_hop() {
        let mut w = world();
        w.carriers = vec![Carrier {
            id: TRAIN,
            name: "Train".to_string(),
            stops: vec![
                stop(A, day(1, 1), day(1, 5)),
                stop(B, day(2, 1), day(2, 5)),
                stop(C, day(3, 1), day(3, 5)),
                stop(D, day(4, 1), day(4, 5)),
            ],
        }];
        assert_eq!(
            left(&w, &news(A, 1, 2)),
            vec![(A, month(1), 2), (B, month(2), 1), (C, month(3), 0)]
        );
        event(&mut w, A, 1, "from A");
        w.events[0].newsworthiness = 2;
        let brought =
            |stop| -> Vec<u32> { carried(&w, TRAIN, stop).iter().map(|k| k.left).collect() };
        assert_eq!(brought(1), vec![1]);
        assert_eq!(brought(2), vec![0]);
        assert!(brought(3).is_empty());
    }

    #[test]
    fn a_later_arrival_with_more_left_still_counts() {
        // A to B: fast over C (two hops), or slow but direct (one hop).
        let mut w = world();
        w.links = vec![link(A, C, 0), link(C, B, 0), link(A, B, 2), link(B, D, 0)];
        let event = news(A, 1, 2);
        // B learns of it in January with nothing left; the direct way brings
        // it in March with one hop to spare, enough for D.
        assert_eq!(
            left(&w, &event),
            vec![
                (A, month(1), 2),
                (B, month(1), 0),
                (C, month(1), 1),
                (D, month(3), 0)
            ]
        );
        w.events.push(event);
        let at_b = |m| knowledge(&w, B, month(m))[0].clone();
        assert_eq!((at_b(1).since, at_b(1).left), (month(1), 0));
        assert_eq!((at_b(3).since, at_b(3).left), (month(1), 1));
        assert_eq!(at_b(3).newsworthiness, 2);
    }
}
