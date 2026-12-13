//! The news tracker's part of the service layer, used by both front doors.
//! Session prep is the GM's: every function checks `PrepareSession`.

use super::spread::{self, Known, Reached, Via};
use super::train::Line;
use super::{store, Carrier, CarrierId, Day, Event, EventId, Link, Month, Place, PlaceId, World};
use crate::access::{authorize, Action, Actor, Resource};
use crate::service::{ServiceError, ServiceResult};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

fn allowed(actor: &Actor) -> ServiceResult<()> {
    authorize(
        actor,
        Action::PrepareSession,
        Resource::Campaign(actor.campaign),
    )
    .map_err(|_| ServiceError::Forbidden)
}

/// Everything: places, events, links, carriers with their stops.
pub fn world(conn: &Connection, actor: &Actor) -> ServiceResult<World> {
    allowed(actor)?;
    Ok(store::load_world(conn, actor.campaign)?)
}

pub fn lines(conn: &Connection, actor: &Actor) -> ServiceResult<Vec<Line>> {
    allowed(actor)?;
    Ok(store::list_lines(conn, actor.campaign)?)
}

/// The month to show when none is asked for: the latest one with events.
pub fn default_month(world: &World) -> Option<Month> {
    world.events.iter().map(|e| e.month).max()
}

/// One known event, with names for showing it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct KnownEntry {
    #[serde(flatten)]
    pub known: Known,
    pub origin_name: String,
    /// "happened here", "from X", "with Train 1 from X".
    pub how: String,
}

/// A carrier at the place in the month, with what it brings along.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CarrierHere {
    pub carrier: CarrierId,
    pub name: String,
    pub arrive: Day,
    pub depart: Day,
    pub brings: Vec<KnownEntry>,
}

/// "What do people at place X know in month M?"
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlaceNews {
    pub place: Place,
    pub month: Month,
    pub known: Vec<KnownEntry>,
    pub carriers_here: Vec<CarrierHere>,
}

pub fn place_news(
    conn: &Connection,
    actor: &Actor,
    place: PlaceId,
    month: Month,
) -> ServiceResult<PlaceNews> {
    let world = world(conn, actor)?;
    place_news_in(&world, place, month)
}

pub fn place_news_in(world: &World, place: PlaceId, month: Month) -> ServiceResult<PlaceNews> {
    let place = world.place(place).cloned().ok_or(ServiceError::NotFound)?;
    let entries = |known: Vec<Known>| -> Vec<KnownEntry> {
        known.into_iter().map(|k| entry(world, k)).collect()
    };
    let mut carriers_here = Vec::new();
    for carrier in &world.carriers {
        for (i, stop) in carrier.stops.iter().enumerate() {
            let here = stop.place == place.id
                && stop.arrive.month() <= month
                && month <= stop.depart.month();
            if here {
                carriers_here.push(CarrierHere {
                    carrier: carrier.id,
                    name: carrier.name.clone(),
                    arrive: stop.arrive,
                    depart: stop.depart,
                    brings: entries(spread::carried(world, carrier.id, i)),
                });
            }
        }
    }
    Ok(PlaceNews {
        known: entries(spread::knowledge(world, place.id, month)),
        place,
        month,
        carriers_here,
    })
}

fn entry(world: &World, known: Known) -> KnownEntry {
    let how = match known.via {
        Via::Origin => "happened here".to_string(),
        Via::Link { from } => format!("from {}", world.place_name(from)),
        Via::Carrier { carrier, from } => format!(
            "with {} from {}",
            world.carrier(carrier).map_or("?", |c| c.name.as_str()),
            world.place_name(from)
        ),
    };
    KnownEntry {
        origin_name: world.place_name(known.origin).to_string(),
        known,
        how,
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct NewEvent {
    pub place: PlaceId,
    pub month: Month,
    pub text: String,
}

/// Adds an event. Empty text is refused with `BadRequest`.
pub fn add_event(conn: &Connection, actor: &Actor, new: &NewEvent) -> ServiceResult<Event> {
    let world = world(conn, actor)?;
    world.place(new.place).ok_or(ServiceError::NotFound)?;
    let text = new.text.trim();
    if text.is_empty() {
        return Err(ServiceError::BadRequest("text is empty".to_string()));
    }
    Ok(store::create_event(
        conn,
        actor.campaign,
        new.place,
        new.month,
        text,
    )?)
}

pub fn delete_event(conn: &Connection, actor: &Actor, id: EventId) -> ServiceResult<()> {
    allowed(actor)?;
    Ok(store::delete_event(conn, actor.campaign, id)?)
}

/// When each place learns of the event, earliest first.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SpreadEntry {
    pub place: PlaceId,
    pub name: String,
    #[serde(flatten)]
    pub reached: Reached,
}

pub fn event_spread(
    conn: &Connection,
    actor: &Actor,
    id: EventId,
) -> ServiceResult<Vec<SpreadEntry>> {
    let world = world(conn, actor)?;
    let event = world
        .events
        .iter()
        .find(|e| e.id == id)
        .ok_or(ServiceError::NotFound)?;
    let mut list: Vec<SpreadEntry> = spread::spread(&world, event.place, event.month)
        .into_iter()
        .map(|(place, reached)| SpreadEntry {
            place,
            name: world.place_name(place).to_string(),
            reached,
        })
        .collect();
    list.sort_by(|a, b| {
        a.reached
            .since
            .cmp(&b.reached.since)
            .then(a.place.cmp(&b.place))
    });
    Ok(list)
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct LinkRequest {
    pub a: PlaceId,
    pub b: PlaceId,
    #[serde(default)]
    pub delay_months: u32,
}

/// Adds a link between two places or changes its delay.
pub fn set_link(conn: &Connection, actor: &Actor, link: &LinkRequest) -> ServiceResult<Link> {
    let world = world(conn, actor)?;
    if world.place(link.a).is_none() || world.place(link.b).is_none() {
        return Err(ServiceError::NotFound);
    }
    if link.a == link.b {
        return Err(ServiceError::BadRequest(
            "a place cannot link to itself".to_string(),
        ));
    }
    Ok(store::set_link(
        conn,
        actor.campaign,
        link.a,
        link.b,
        link.delay_months,
    )?)
}

/// A train run along a line: from one station to another, arriving at the
/// first on `arrive`. Appended to the carrier's stops (created if new), so a
/// round trip is two runs.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TrainRun {
    pub carrier: String,
    pub line: String,
    /// Place names of the first and last station.
    pub from: String,
    pub to: String,
    pub arrive: Day,
}

pub fn add_train_run(conn: &Connection, actor: &Actor, run: &TrainRun) -> ServiceResult<Carrier> {
    allowed(actor)?;
    let bad = |what: String| ServiceError::BadRequest(what);
    if run.carrier.trim().is_empty() {
        return Err(bad("carrier name is empty".to_string()));
    }
    let line = store::find_line(conn, actor.campaign, &run.line)?
        .ok_or_else(|| bad(format!("no line {:?}", run.line)))?;
    let station = |name: &str| -> ServiceResult<usize> {
        let place = store::find_place(conn, actor.campaign, name)?
            .ok_or_else(|| bad(format!("no place {name:?}")))?;
        line.station_at(place.id)
            .ok_or_else(|| bad(format!("{name:?} is not a station of {:?}", line.name)))
    };
    let (from, to) = (station(&run.from)?, station(&run.to)?);
    let stops = line.schedule(from, to, run.arrive);
    let tx = conn
        .unchecked_transaction()
        .map_err(crate::repo::RepoError::from)?;
    let id = store::carrier_named(&tx, actor.campaign, run.carrier.trim())?;
    store::append_stops(&tx, actor.campaign, id, &stops)?;
    tx.commit().map_err(crate::repo::RepoError::from)?;
    store::list_carriers(conn, actor.campaign)?
        .into_iter()
        .find(|c| c.id == id)
        .ok_or(ServiceError::NotFound)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CampaignId, Role};
    use crate::news::train::Station;
    use crate::{db, repo};

    struct Setup {
        conn: Connection,
        gm: Actor,
        player: Actor,
        a: PlaceId,
        b: PlaceId,
        c: PlaceId,
    }

    fn setup() -> Setup {
        let conn = db::open_in_memory().unwrap();
        let campaign: CampaignId = repo::create_campaign(&conn, "Test").unwrap().id;
        let gm = repo::create_user(&conn, "gm").unwrap().id;
        let player = repo::create_user(&conn, "player").unwrap().id;
        repo::set_membership(&conn, gm, campaign, Role::Gm).unwrap();
        repo::set_membership(&conn, player, campaign, Role::Player).unwrap();
        let place = |name| {
            store::create_place(&conn, campaign, None, name, "")
                .unwrap()
                .id
        };
        let (a, b, c) = (place("A"), place("B"), place("C"));
        let station = |place, km| Station {
            place,
            km,
            stay_days: 2,
        };
        store::create_line(
            &conn,
            campaign,
            "Line",
            100,
            &[station(a, 0), station(b, 1000), station(c, 3000)],
        )
        .unwrap();
        let actor = |user, role| Actor {
            user,
            campaign,
            role,
        };
        Setup {
            gm: actor(gm, Role::Gm),
            player: actor(player, Role::Player),
            conn,
            a,
            b,
            c,
        }
    }

    fn month(s: &str) -> Month {
        s.parse().unwrap()
    }

    #[test]
    fn players_get_no_news_tracker() {
        let s = setup();
        assert!(matches!(
            world(&s.conn, &s.player),
            Err(ServiceError::Forbidden)
        ));
        assert!(matches!(
            place_news(&s.conn, &s.player, s.a, month("2001-01")),
            Err(ServiceError::Forbidden)
        ));
        let new = NewEvent {
            place: s.a,
            month: month("2001-01"),
            text: "x".to_string(),
        };
        assert!(matches!(
            add_event(&s.conn, &s.player, &new),
            Err(ServiceError::Forbidden)
        ));
    }

    #[test]
    fn a_train_carries_news_down_the_line() {
        let s = setup();
        let new = NewEvent {
            place: s.a,
            month: month("2001-01"),
            text: "  Big news  ".to_string(),
        };
        let event = add_event(&s.conn, &s.gm, &new).unwrap();
        assert_eq!(event.text, "Big news");
        let run = TrainRun {
            carrier: "Train 1".to_string(),
            line: "line".to_string(),
            from: "a".to_string(),
            to: "C".to_string(),
            arrive: "2001-01-20".parse().unwrap(),
        };
        let train = add_train_run(&s.conn, &s.gm, &run).unwrap();
        // A: 20.-22.1., 10 days to B: 1.-3.2., 20 days to C: 23.-25.2.
        assert_eq!(train.stops.len(), 3);
        assert_eq!(train.stops[2].arrive.to_string(), "2001-02-23");

        let at_c = place_news(&s.conn, &s.gm, s.c, month("2001-02")).unwrap();
        assert_eq!(at_c.known.len(), 1);
        assert_eq!(at_c.known[0].how, "with Train 1 from A");
        assert_eq!(at_c.carriers_here.len(), 1);
        assert_eq!(at_c.carriers_here[0].brings[0].known.text, "Big news");
        assert!(place_news(&s.conn, &s.gm, s.c, month("2001-01"))
            .unwrap()
            .known
            .is_empty());

        let spread = event_spread(&s.conn, &s.gm, event.id).unwrap();
        let names: Vec<(&str, String)> = spread
            .iter()
            .map(|e| (e.name.as_str(), e.reached.since.to_string()))
            .collect();
        assert_eq!(
            names,
            vec![
                ("A", "2001-01".to_string()),
                ("B", "2001-02".to_string()),
                ("C", "2001-02".to_string())
            ]
        );
    }

    #[test]
    fn bad_requests_are_refused() {
        let s = setup();
        let empty = NewEvent {
            place: s.a,
            month: month("2001-01"),
            text: " ".to_string(),
        };
        assert!(matches!(
            add_event(&s.conn, &s.gm, &empty),
            Err(ServiceError::BadRequest(_))
        ));
        let nowhere = NewEvent {
            place: PlaceId(999),
            month: month("2001-01"),
            text: "x".to_string(),
        };
        assert!(matches!(
            add_event(&s.conn, &s.gm, &nowhere),
            Err(ServiceError::NotFound)
        ));
        let self_link = LinkRequest {
            a: s.b,
            b: s.b,
            delay_months: 1,
        };
        assert!(matches!(
            set_link(&s.conn, &s.gm, &self_link),
            Err(ServiceError::BadRequest(_))
        ));
        let link = LinkRequest {
            a: s.c,
            b: s.a,
            delay_months: 1,
        };
        assert_eq!(set_link(&s.conn, &s.gm, &link).unwrap().a, s.a);
        let run = TrainRun {
            carrier: "T".to_string(),
            line: "Line".to_string(),
            from: "A".to_string(),
            to: "Nowhere".to_string(),
            arrive: "2001-01-01".parse().unwrap(),
        };
        assert!(matches!(
            add_train_run(&s.conn, &s.gm, &run),
            Err(ServiceError::BadRequest(_))
        ));
    }
}
