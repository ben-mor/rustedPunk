//! The news tracker's part of the service layer, used by both front doors.
//! Session prep is the GM's: every function checks `PrepareSession`.

use super::spread::{self, Known, Reached, Via};
use super::train::Line;
use super::{
    store, Carrier, CarrierId, Day, Event, EventId, Link, Month, Place, PlaceId, Stop, StopId,
    StopTimes, World,
};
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
    let existing = carrier_in(&tx, actor, id)?;
    for stop in &stops {
        check_stop(&existing, stop, None)?;
    }
    store::add_stops(&tx, actor.campaign, id, &stops)?;
    tx.commit().map_err(crate::repo::RepoError::from)?;
    carrier_in(conn, actor, id)
}

// Travellers (#60): the GM enters where each one will be when.

/// All travellers with their stops.
pub fn travellers(conn: &Connection, actor: &Actor) -> ServiceResult<Vec<Carrier>> {
    allowed(actor)?;
    Ok(store::list_carriers(conn, actor.campaign)?)
}

pub fn traveller(conn: &Connection, actor: &Actor, id: CarrierId) -> ServiceResult<Carrier> {
    allowed(actor)?;
    carrier_in(conn, actor, id)
}

fn carrier_in(conn: &Connection, actor: &Actor, id: CarrierId) -> ServiceResult<Carrier> {
    store::list_carriers(conn, actor.campaign)?
        .into_iter()
        .find(|c| c.id == id)
        .ok_or(ServiceError::NotFound)
}

/// `{name}`: creating or renaming a traveller.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TravellerName {
    pub name: String,
}

/// A trimmed name no other traveller of the campaign has (`except` may keep
/// its own).
fn free_name(
    conn: &Connection,
    actor: &Actor,
    name: &str,
    except: Option<CarrierId>,
) -> ServiceResult<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(ServiceError::BadRequest("name is empty".to_string()));
    }
    let taken = store::list_carriers(conn, actor.campaign)?
        .iter()
        .any(|c| c.name == name && Some(c.id) != except);
    if taken {
        return Err(ServiceError::BadRequest(format!(
            "there is already a traveller named {name:?}"
        )));
    }
    Ok(name.to_string())
}

pub fn create_traveller(conn: &Connection, actor: &Actor, name: &str) -> ServiceResult<Carrier> {
    allowed(actor)?;
    let name = free_name(conn, actor, name, None)?;
    Ok(store::create_carrier(conn, actor.campaign, &name)?)
}

pub fn rename_traveller(
    conn: &Connection,
    actor: &Actor,
    id: CarrierId,
    name: &str,
) -> ServiceResult<Carrier> {
    allowed(actor)?;
    let name = free_name(conn, actor, name, Some(id))?;
    store::rename_carrier(conn, actor.campaign, id, &name)?;
    carrier_in(conn, actor, id)
}

/// Deletes the traveller and all its stops.
pub fn delete_traveller(conn: &Connection, actor: &Actor, id: CarrierId) -> ServiceResult<()> {
    allowed(actor)?;
    Ok(store::delete_carrier(conn, actor.campaign, id)?)
}

/// Refuses a stop that ends before it starts, or that would put the
/// traveller in two places at once (`except`: the stop being edited).
fn check_stop(carrier: &Carrier, stop: &StopTimes, except: Option<StopId>) -> ServiceResult<()> {
    if stop.depart() < stop.arrive {
        return Err(ServiceError::BadRequest(format!(
            "departure {} is before arrival {}",
            stop.depart(),
            stop.arrive
        )));
    }
    let clash = carrier
        .stops
        .iter()
        .filter(|s| Some(s.id) != except)
        .find(|s| stop.overlaps(s));
    match clash {
        Some(s) => Err(ServiceError::BadRequest(format!(
            "{} is somewhere else from {} to {} (stop {})",
            carrier.name, s.arrive, s.depart, s.id
        ))),
        None => Ok(()),
    }
}

fn check_place(conn: &Connection, actor: &Actor, place: PlaceId) -> ServiceResult<()> {
    let known = store::list_places(conn, actor.campaign)?
        .iter()
        .any(|p| p.id == place);
    if !known {
        return Err(ServiceError::BadRequest(format!("no place {place}")));
    }
    Ok(())
}

pub fn add_stop(
    conn: &Connection,
    actor: &Actor,
    traveller: CarrierId,
    times: &StopTimes,
) -> ServiceResult<Stop> {
    allowed(actor)?;
    let carrier = carrier_in(conn, actor, traveller)?;
    check_place(conn, actor, times.place)?;
    check_stop(&carrier, times, None)?;
    let added = store::add_stops(conn, actor.campaign, traveller, std::slice::from_ref(times))?;
    added.into_iter().next().ok_or(ServiceError::NotFound)
}

/// Moves a stop to another place or other days.
pub fn update_stop(
    conn: &Connection,
    actor: &Actor,
    id: StopId,
    times: &StopTimes,
) -> ServiceResult<Stop> {
    allowed(actor)?;
    let carrier = carrier_in(
        conn,
        actor,
        store::carrier_of_stop(conn, actor.campaign, id)?,
    )?;
    check_place(conn, actor, times.place)?;
    check_stop(&carrier, times, Some(id))?;
    Ok(store::update_stop(conn, actor.campaign, id, times)?)
}

pub fn delete_stop(conn: &Connection, actor: &Actor, id: StopId) -> ServiceResult<()> {
    allowed(actor)?;
    Ok(store::delete_stop(conn, actor.campaign, id)?)
}

/// The traveller a stop belongs to.
pub fn traveller_of_stop(conn: &Connection, actor: &Actor, id: StopId) -> ServiceResult<CarrierId> {
    allowed(actor)?;
    Ok(store::carrier_of_stop(conn, actor.campaign, id)?)
}

/// A stop given by names, for the command line: the traveller is created if
/// it is new; the place must exist.
pub fn add_stop_by_name(
    conn: &Connection,
    actor: &Actor,
    traveller: &str,
    place: &str,
    arrive: Day,
    depart: Option<Day>,
) -> ServiceResult<(Carrier, Stop)> {
    allowed(actor)?;
    let place = store::find_place(conn, actor.campaign, place)?
        .ok_or_else(|| ServiceError::BadRequest(format!("no place {place:?}")))?;
    let times = StopTimes {
        place: place.id,
        arrive,
        depart,
    };
    // A new traveller is only kept if its first stop is fine.
    let tx = conn
        .unchecked_transaction()
        .map_err(crate::repo::RepoError::from)?;
    let existing = store::list_carriers(&tx, actor.campaign)?
        .into_iter()
        .find(|c| c.name.eq_ignore_ascii_case(traveller.trim()));
    let id = match existing {
        Some(carrier) => carrier.id,
        None => create_traveller(&tx, actor, traveller)?.id,
    };
    let stop = add_stop(&tx, actor, id, &times)?;
    tx.commit().map_err(crate::repo::RepoError::from)?;
    Ok((carrier_in(conn, actor, id)?, stop))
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

    fn day(s: &str) -> Day {
        s.parse().unwrap()
    }

    fn times(place: PlaceId, arrive: &str, depart: &str) -> StopTimes {
        StopTimes::new(place, day(arrive), day(depart))
    }

    #[test]
    fn the_gm_enters_where_a_traveller_will_be_when() {
        let s = setup();
        add_event(
            &s.conn,
            &s.gm,
            &NewEvent {
                place: s.b,
                month: month("2001-03"),
                text: "Landslide".to_string(),
            },
        )
        .unwrap();
        let caravan = create_traveller(&s.conn, &s.gm, " Caravan ").unwrap();
        assert_eq!(caravan.name, "Caravan");
        // Entered out of order: the stops still come in date order.
        let at_c = add_stop(
            &s.conn,
            &s.gm,
            caravan.id,
            &times(s.c, "2001-05-02", "2001-05-09"),
        )
        .unwrap();
        add_stop(
            &s.conn,
            &s.gm,
            caravan.id,
            &times(s.b, "2001-03-10", "2001-03-20"),
        )
        .unwrap();
        let caravan = traveller(&s.conn, &s.gm, caravan.id).unwrap();
        assert_eq!(caravan.stops[0].place, s.b);
        assert_eq!(caravan.stops[1].id, at_c.id);

        let news_at_c = |m| place_news(&s.conn, &s.gm, s.c, month(m)).unwrap();
        assert_eq!(news_at_c("2001-05").known[0].how, "with Caravan from B");
        assert_eq!(news_at_c("2001-05").carriers_here[0].name, "Caravan");

        // The landslide holds the caravan up: it reaches C a month later.
        update_stop(
            &s.conn,
            &s.gm,
            at_c.id,
            &times(s.c, "2001-06-01", "2001-06-03"),
        )
        .unwrap();
        assert!(news_at_c("2001-05").known.is_empty());
        assert_eq!(news_at_c("2001-06").known.len(), 1);

        delete_stop(&s.conn, &s.gm, at_c.id).unwrap();
        assert!(news_at_c("2001-12").known.is_empty());
        assert!(matches!(
            delete_stop(&s.conn, &s.gm, at_c.id),
            Err(ServiceError::NotFound)
        ));

        rename_traveller(&s.conn, &s.gm, caravan.id, "Nordexpedition").unwrap();
        assert_eq!(
            travellers(&s.conn, &s.gm).unwrap()[0].name,
            "Nordexpedition"
        );
        delete_traveller(&s.conn, &s.gm, caravan.id).unwrap();
        assert!(travellers(&s.conn, &s.gm).unwrap().is_empty());
    }

    #[test]
    fn a_traveller_cannot_be_in_two_places_at_once() {
        let s = setup();
        let t = create_traveller(&s.conn, &s.gm, "T").unwrap().id;
        let first = add_stop(&s.conn, &s.gm, t, &times(s.a, "2001-01-10", "2001-01-20")).unwrap();
        let bad = |result: ServiceResult<Stop>| matches!(result, Err(ServiceError::BadRequest(_)));
        assert!(bad(add_stop(
            &s.conn,
            &s.gm,
            t,
            &times(s.b, "2001-01-15", "2001-01-25")
        )));
        assert!(bad(add_stop(
            &s.conn,
            &s.gm,
            t,
            &times(s.b, "2001-01-01", "2001-01-31")
        )));
        assert!(bad(add_stop(
            &s.conn,
            &s.gm,
            t,
            &times(s.b, "2001-02-05", "2001-02-01")
        )));
        assert!(bad(add_stop(
            &s.conn,
            &s.gm,
            t,
            &times(PlaceId(999), "2001-03-01", "2001-03-02")
        )));
        // Leaving and arriving the same day is fine; so is passing through.
        let next = add_stop(&s.conn, &s.gm, t, &times(s.b, "2001-01-20", "2001-01-22")).unwrap();
        let passing = StopTimes {
            place: s.c,
            arrive: day("2001-01-25"),
            depart: None,
        };
        assert_eq!(
            add_stop(&s.conn, &s.gm, t, &passing).unwrap().depart,
            day("2001-01-25")
        );
        // A stop may be moved within its own days, not onto another stop.
        update_stop(
            &s.conn,
            &s.gm,
            first.id,
            &times(s.a, "2001-01-12", "2001-01-19"),
        )
        .unwrap();
        assert!(bad(update_stop(
            &s.conn,
            &s.gm,
            next.id,
            &times(s.b, "2001-01-15", "2001-01-22")
        )));

        // A train run over the same days is refused as a whole.
        let run = TrainRun {
            carrier: "T".to_string(),
            line: "Line".to_string(),
            from: "A".to_string(),
            to: "C".to_string(),
            arrive: day("2001-01-01"),
        };
        assert!(matches!(
            add_train_run(&s.conn, &s.gm, &run),
            Err(ServiceError::BadRequest(_))
        ));
        assert_eq!(traveller(&s.conn, &s.gm, t).unwrap().stops.len(), 3);
    }

    #[test]
    fn names_on_the_command_line_and_who_may_do_it() {
        let s = setup();
        let (carrier, stop) = add_stop_by_name(
            &s.conn,
            &s.gm,
            "Expedition",
            "b",
            day("2001-04-01"),
            Some(day("2001-04-03")),
        )
        .unwrap();
        assert_eq!((carrier.name.as_str(), stop.place), ("Expedition", s.b));
        let (again, _) =
            add_stop_by_name(&s.conn, &s.gm, "expedition", "C", day("2001-05-01"), None).unwrap();
        assert_eq!((again.id, again.stops.len()), (carrier.id, 2));
        assert_eq!(
            traveller_of_stop(&s.conn, &s.gm, stop.id).unwrap(),
            carrier.id
        );
        // A new traveller whose first stop fails is not kept.
        assert!(
            add_stop_by_name(&s.conn, &s.gm, "Ghost", "Nowhere", day("2001-01-01"), None).is_err()
        );
        assert!(add_stop_by_name(
            &s.conn,
            &s.gm,
            "Ghost",
            "A",
            day("2001-01-05"),
            Some(day("2001-01-01"))
        )
        .is_err());
        assert_eq!(travellers(&s.conn, &s.gm).unwrap().len(), 1);
        assert!(matches!(
            create_traveller(&s.conn, &s.gm, "Expedition"),
            Err(ServiceError::BadRequest(_))
        ));
        assert!(matches!(
            create_traveller(&s.conn, &s.gm, "  "),
            Err(ServiceError::BadRequest(_))
        ));

        let forbidden = |r: ServiceResult<()>| matches!(r, Err(ServiceError::Forbidden));
        let p = &s.player;
        assert!(forbidden(travellers(&s.conn, p).map(|_| ())));
        assert!(forbidden(create_traveller(&s.conn, p, "X").map(|_| ())));
        assert!(forbidden(
            add_stop(
                &s.conn,
                p,
                carrier.id,
                &times(s.a, "2001-08-01", "2001-08-02")
            )
            .map(|_| ())
        ));
        assert!(forbidden(
            update_stop(&s.conn, p, stop.id, &times(s.a, "2001-08-01", "2001-08-02")).map(|_| ())
        ));
        assert!(forbidden(delete_stop(&s.conn, p, stop.id)));
        assert!(forbidden(delete_traveller(&s.conn, p, carrier.id)));
        assert_eq!(travellers(&s.conn, &s.gm).unwrap()[0].stops.len(), 2);
    }
}
