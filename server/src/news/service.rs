//! The news tracker's part of the service layer, used by both front doors.
//! Session prep is the GM's: every function checks `PrepareSession`.

use super::spread::{self, Known, Reached, Via};
use super::train::Line;
use super::{
    store, Carrier, CarrierId, Day, Event, EventId, LineId, Link, Month, Place, PlaceId, Stop,
    StopId, StopTimes, World, DEFAULT_NEWSWORTHINESS,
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

/// `{place, month, text, newsworthiness}`; `newsworthiness` may be left
/// out (5).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct NewEvent {
    pub place: PlaceId,
    pub month: Month,
    pub text: String,
    #[serde(default = "default_newsworthiness")]
    pub newsworthiness: u32,
}

fn default_newsworthiness() -> u32 {
    DEFAULT_NEWSWORTHINESS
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
        new.newsworthiness,
    )?)
}

/// A change to an event: what is left out stays.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct EventChange {
    #[serde(default)]
    pub newsworthiness: Option<u32>,
}

pub fn update_event(
    conn: &Connection,
    actor: &Actor,
    id: EventId,
    change: &EventChange,
) -> ServiceResult<Event> {
    let world = world(conn, actor)?;
    let mut event = world
        .events
        .into_iter()
        .find(|e| e.id == id)
        .ok_or(ServiceError::NotFound)?;
    if let Some(newsworthiness) = change.newsworthiness {
        store::set_newsworthiness(conn, actor.campaign, id, newsworthiness)?;
        event.newsworthiness = newsworthiness;
    }
    Ok(event)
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
    let mut list: Vec<SpreadEntry> = spread::spread(&world, event)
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

/// Adds a connection between two places or replaces its delay and
/// distance (`{a, b, delay_months, km, travel_days}`; all but `a` and `b`
/// may be left out).
pub fn set_link(conn: &Connection, actor: &Actor, link: &Link) -> ServiceResult<Link> {
    let world = world(conn, actor)?;
    if world.place(link.a).is_none() || world.place(link.b).is_none() {
        return Err(ServiceError::NotFound);
    }
    if link.a == link.b {
        return Err(ServiceError::BadRequest(
            "a place cannot link to itself".to_string(),
        ));
    }
    Ok(store::set_link(conn, actor.campaign, link)?)
}

/// Removes the connection between two places: news no longer pass there.
pub fn delete_link(conn: &Connection, actor: &Actor, a: PlaceId, b: PlaceId) -> ServiceResult<()> {
    allowed(actor)?;
    Ok(store::delete_link(conn, actor.campaign, a, b)?)
}

// Places (#35 follow-up): the GM adds, renames, moves and deletes them.

/// `{name, parent, attributes}`: a new place; `parent` (a sub-area's place)
/// and `attributes` may be left out.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct NewPlace {
    pub name: String,
    #[serde(default)]
    pub parent: Option<PlaceId>,
    #[serde(default)]
    pub attributes: String,
}

/// A change to a place: what is left out stays. `parent: null` moves the
/// place to the top level.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct PlaceChange {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub parent: Option<Option<PlaceId>>,
    #[serde(default)]
    pub attributes: Option<String>,
}

/// Tells a field that is `null` (`Some(None)`) from one left out (`None`).
fn present<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(d).map(Some)
}

fn place_name(name: &str) -> ServiceResult<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(ServiceError::BadRequest("name is empty".to_string()));
    }
    Ok(name.to_string())
}

fn check_parent(world: &World, parent: Option<PlaceId>) -> ServiceResult<()> {
    match parent {
        Some(id) if world.place(id).is_none() => {
            Err(ServiceError::BadRequest(format!("no place {id}")))
        }
        _ => Ok(()),
    }
}

/// Adds a place. A sub-area gets a connection to its place with delay 0,
/// as the import does; the GM may change or remove it.
pub fn create_place(conn: &Connection, actor: &Actor, new: &NewPlace) -> ServiceResult<Place> {
    let world = world(conn, actor)?;
    let name = place_name(&new.name)?;
    check_parent(&world, new.parent)?;
    let tx = conn
        .unchecked_transaction()
        .map_err(crate::repo::RepoError::from)?;
    let place = store::create_place(
        &tx,
        actor.campaign,
        new.parent,
        &name,
        new.attributes.trim(),
    )?;
    if let Some(parent) = new.parent {
        store::set_link(&tx, actor.campaign, &Link::new(parent, place.id, 0))?;
    }
    tx.commit().map_err(crate::repo::RepoError::from)?;
    Ok(place)
}

/// Renames a place, moves it (under another place or to the top) or changes
/// its attributes. Its connections stay as they are.
pub fn update_place(
    conn: &Connection,
    actor: &Actor,
    id: PlaceId,
    change: &PlaceChange,
) -> ServiceResult<Place> {
    let world = world(conn, actor)?;
    let mut place = world.place(id).cloned().ok_or(ServiceError::NotFound)?;
    if let Some(name) = &change.name {
        place.name = place_name(name)?;
    }
    if let Some(attributes) = &change.attributes {
        place.attributes = attributes.trim().to_string();
    }
    if let Some(parent) = change.parent {
        check_parent(&world, parent)?;
        if parent.is_some_and(|p| world.is_within(p, id)) {
            return Err(ServiceError::BadRequest(format!(
                "{:?} cannot lie inside itself or one of its sub-areas",
                place.name
            )));
        }
        place.parent = parent;
    }
    store::update_place(conn, actor.campaign, &place)?;
    Ok(place)
}

/// What deleting a place takes with it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct PlaceUse {
    pub sub_areas: usize,
    pub events: usize,
    pub links: usize,
    pub stops: usize,
}

pub fn place_use(world: &World, id: PlaceId) -> PlaceUse {
    PlaceUse {
        sub_areas: world.places.iter().filter(|p| p.parent == Some(id)).count(),
        events: world.events.iter().filter(|e| e.place == id).count(),
        links: world
            .links
            .iter()
            .filter(|l| l.other_end(id).is_some())
            .count(),
        stops: world
            .carriers
            .iter()
            .flat_map(|c| &c.stops)
            .filter(|s| s.place == id)
            .count(),
    }
}

/// Deletes a place with its events, connections and the travellers' stops
/// there. Refused while it has sub-areas: delete or move those first.
pub fn delete_place(conn: &Connection, actor: &Actor, id: PlaceId) -> ServiceResult<()> {
    let world = world(conn, actor)?;
    let place = world.place(id).ok_or(ServiceError::NotFound)?;
    let sub_areas = place_use(&world, id).sub_areas;
    if sub_areas > 0 {
        return Err(ServiceError::BadRequest(format!(
            "{:?} has {sub_areas} sub-areas; delete or move them first",
            place.name
        )));
    }
    Ok(store::delete_place(conn, actor.campaign, id)?)
}

/// A place given on the command line: by name (ignoring case), or by its
/// number if no place has that name. A name several places share is refused.
pub fn find_place(conn: &Connection, actor: &Actor, text: &str) -> ServiceResult<Place> {
    let world = world(conn, actor)?;
    let text = text.trim();
    let named: Vec<&Place> = world
        .places
        .iter()
        .filter(|p| p.name.eq_ignore_ascii_case(text))
        .collect();
    match named.as_slice() {
        [one] => return Ok((*one).clone()),
        [] => {}
        several => {
            let ids: Vec<String> = several.iter().map(|p| p.id.to_string()).collect();
            return Err(ServiceError::BadRequest(format!(
                "several places are named {text:?} (numbers {}); give the number",
                ids.join(", ")
            )));
        }
    }
    text.parse()
        .ok()
        .and_then(|n| world.place(PlaceId(n)))
        .cloned()
        .ok_or_else(|| ServiceError::BadRequest(format!("no place {text:?}")))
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
    let line = store::find_line(conn, actor.campaign, &run.line)?
        .ok_or_else(|| ServiceError::BadRequest(format!("no line {:?}", run.line)))?;
    let place = |name: &str| -> ServiceResult<PlaceId> {
        Ok(store::find_place(conn, actor.campaign, name)?
            .ok_or_else(|| ServiceError::BadRequest(format!("no place {name:?}")))?
            .id)
    };
    let (from, to) = (place(&run.from)?, place(&run.to)?);
    run_train(conn, actor, &run.carrier, &line, from, to, run.arrive)
}

/// The same as [`add_train_run`] with the line and stations by number, for
/// the form on the news page.
pub fn add_train_run_at(
    conn: &Connection,
    actor: &Actor,
    carrier: &str,
    line: LineId,
    from: PlaceId,
    to: PlaceId,
    arrive: Day,
) -> ServiceResult<Carrier> {
    allowed(actor)?;
    let line = store::list_lines(conn, actor.campaign)?
        .into_iter()
        .find(|l| l.id == line)
        .ok_or(ServiceError::NotFound)?;
    run_train(conn, actor, carrier, &line, from, to, arrive)
}

fn run_train(
    conn: &Connection,
    actor: &Actor,
    carrier: &str,
    line: &Line,
    from: PlaceId,
    to: PlaceId,
    arrive: Day,
) -> ServiceResult<Carrier> {
    let bad = |what: String| ServiceError::BadRequest(what);
    if carrier.trim().is_empty() {
        return Err(bad("carrier name is empty".to_string()));
    }
    let station = |place: PlaceId| -> ServiceResult<usize> {
        line.station_at(place)
            .ok_or_else(|| bad(format!("place {place} is not a station of {:?}", line.name)))
    };
    let stops = line.schedule(station(from)?, station(to)?, arrive);
    let tx = conn
        .unchecked_transaction()
        .map_err(crate::repo::RepoError::from)?;
    let id = store::carrier_named(&tx, actor.campaign, carrier.trim())?;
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
    let place = find_place(conn, actor, place)?;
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
            newsworthiness: DEFAULT_NEWSWORTHINESS,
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
            newsworthiness: DEFAULT_NEWSWORTHINESS,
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
    fn the_gm_changes_how_far_news_travel() {
        let s = setup();
        let new = NewEvent {
            place: s.a,
            month: month("2001-01"),
            text: "Big news".to_string(),
            newsworthiness: 1,
        };
        let event = add_event(&s.conn, &s.gm, &new).unwrap();
        let run = TrainRun {
            carrier: "Train 1".to_string(),
            line: "line".to_string(),
            from: "a".to_string(),
            to: "C".to_string(),
            arrive: "2001-01-20".parse().unwrap(),
        };
        add_train_run(&s.conn, &s.gm, &run).unwrap();
        let reached = |conn| -> Vec<(String, u32)> {
            event_spread(conn, &s.gm, event.id)
                .unwrap()
                .into_iter()
                .map(|e| (e.name, e.reached.left))
                .collect()
        };
        // One leg of the train: B hears it, C does not.
        assert_eq!(
            reached(&s.conn),
            vec![("A".to_string(), 1), ("B".to_string(), 0)]
        );

        let more = EventChange {
            newsworthiness: Some(3),
        };
        assert!(matches!(
            update_event(&s.conn, &s.player, event.id, &more),
            Err(ServiceError::Forbidden)
        ));
        assert!(matches!(
            update_event(&s.conn, &s.gm, EventId(999), &more),
            Err(ServiceError::NotFound)
        ));
        let changed = update_event(&s.conn, &s.gm, event.id, &more).unwrap();
        assert_eq!(changed.newsworthiness, 3);
        assert_eq!(reached(&s.conn).last().unwrap(), &("C".to_string(), 1));
        let at_c = place_news(&s.conn, &s.gm, s.c, month("2001-03")).unwrap();
        assert_eq!(
            (at_c.known[0].known.left, at_c.known[0].known.newsworthiness),
            (1, 3)
        );
    }

    #[test]
    fn bad_requests_are_refused() {
        let s = setup();
        let empty = NewEvent {
            place: s.a,
            month: month("2001-01"),
            text: " ".to_string(),
            newsworthiness: DEFAULT_NEWSWORTHINESS,
        };
        assert!(matches!(
            add_event(&s.conn, &s.gm, &empty),
            Err(ServiceError::BadRequest(_))
        ));
        let nowhere = NewEvent {
            place: PlaceId(999),
            month: month("2001-01"),
            text: "x".to_string(),
            newsworthiness: DEFAULT_NEWSWORTHINESS,
        };
        assert!(matches!(
            add_event(&s.conn, &s.gm, &nowhere),
            Err(ServiceError::NotFound)
        ));
        let self_link = Link::new(s.b, s.b, 1);
        assert!(matches!(
            set_link(&s.conn, &s.gm, &self_link),
            Err(ServiceError::BadRequest(_))
        ));
        let link = Link::new(s.c, s.a, 1);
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
                newsworthiness: DEFAULT_NEWSWORTHINESS,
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

        rename_traveller(&s.conn, &s.gm, caravan.id, "Caravan North").unwrap();
        assert_eq!(travellers(&s.conn, &s.gm).unwrap()[0].name, "Caravan North");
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

    #[test]
    fn the_gm_adds_moves_and_deletes_places() {
        let s = setup();
        let new = |name: &str, parent| NewPlace {
            name: name.to_string(),
            parent,
            attributes: " farms ".to_string(),
        };
        let outskirts = create_place(&s.conn, &s.gm, &new(" Outskirts ", Some(s.a))).unwrap();
        assert_eq!(
            (outskirts.name.as_str(), outskirts.attributes.as_str()),
            ("Outskirts", "farms")
        );
        // A new sub-area hears its place's news at once.
        let w = world(&s.conn, &s.gm).unwrap();
        assert!(w.links.contains(&Link::new(s.a, outskirts.id, 0)));
        assert_eq!(w.places[1].id, outskirts.id, "sub-areas follow their place");

        let bad = |r: ServiceResult<Place>| matches!(r, Err(ServiceError::BadRequest(_)));
        assert!(bad(create_place(&s.conn, &s.gm, &new(" ", None))));
        assert!(bad(create_place(
            &s.conn,
            &s.gm,
            &new("X", Some(PlaceId(999)))
        )));

        let rename = PlaceChange {
            name: Some("Old town".to_string()),
            ..PlaceChange::default()
        };
        let renamed = update_place(&s.conn, &s.gm, s.a, &rename).unwrap();
        assert_eq!(
            (renamed.name.as_str(), renamed.attributes.as_str()),
            ("Old town", "")
        );
        // A place cannot move into itself or its own sub-area.
        let into = |parent| PlaceChange {
            parent: Some(Some(parent)),
            ..PlaceChange::default()
        };
        assert!(bad(update_place(&s.conn, &s.gm, s.a, &into(outskirts.id))));
        assert!(bad(update_place(&s.conn, &s.gm, s.a, &into(s.a))));
        let moved = update_place(&s.conn, &s.gm, outskirts.id, &into(s.b)).unwrap();
        assert_eq!(moved.parent, Some(s.b));
        let top = PlaceChange {
            parent: Some(None),
            ..PlaceChange::default()
        };
        assert_eq!(
            update_place(&s.conn, &s.gm, outskirts.id, &top)
                .unwrap()
                .parent,
            None
        );
        assert!(matches!(
            update_place(&s.conn, &s.gm, PlaceId(999), &rename),
            Err(ServiceError::NotFound)
        ));

        // B gets a sub-area again: it cannot go until that is gone.
        update_place(&s.conn, &s.gm, outskirts.id, &into(s.b)).unwrap();
        add_event(
            &s.conn,
            &s.gm,
            &NewEvent {
                place: s.b,
                month: month("2001-01"),
                text: "x".to_string(),
                newsworthiness: DEFAULT_NEWSWORTHINESS,
            },
        )
        .unwrap();
        let used = place_use(&world(&s.conn, &s.gm).unwrap(), s.b);
        assert_eq!((used.sub_areas, used.events), (1, 1));
        assert!(matches!(
            delete_place(&s.conn, &s.gm, s.b),
            Err(ServiceError::BadRequest(_))
        ));
        delete_place(&s.conn, &s.gm, outskirts.id).unwrap();
        delete_place(&s.conn, &s.gm, s.b).unwrap();
        let w = world(&s.conn, &s.gm).unwrap();
        assert!(w.place(s.b).is_none() && w.events.is_empty());
        assert!(matches!(
            delete_place(&s.conn, &s.gm, s.b),
            Err(ServiceError::NotFound)
        ));
    }

    #[test]
    fn connections_carry_a_distance_and_can_be_removed() {
        let s = setup();
        let road = Link {
            km: Some(120),
            travel_days: Some(4),
            ..Link::new(s.b, s.a, 2)
        };
        let stored = set_link(&s.conn, &s.gm, &road).unwrap();
        assert_eq!(
            (stored.a, stored.km, stored.travel_days),
            (s.a, Some(120), Some(4))
        );
        assert_eq!(world(&s.conn, &s.gm).unwrap().links, vec![stored]);
        assert!(matches!(
            set_link(&s.conn, &s.gm, &Link::new(s.a, PlaceId(999), 0)),
            Err(ServiceError::NotFound)
        ));

        // Only connected places pass news on.
        add_event(
            &s.conn,
            &s.gm,
            &NewEvent {
                place: s.a,
                month: month("2001-01"),
                text: "x".to_string(),
                newsworthiness: DEFAULT_NEWSWORTHINESS,
            },
        )
        .unwrap();
        let known_at_b = || {
            place_news(&s.conn, &s.gm, s.b, month("2001-12"))
                .unwrap()
                .known
                .len()
        };
        assert_eq!(known_at_b(), 1);
        delete_link(&s.conn, &s.gm, s.b, s.a).unwrap();
        assert_eq!(known_at_b(), 0);
        assert!(matches!(
            delete_link(&s.conn, &s.gm, s.a, s.b),
            Err(ServiceError::NotFound)
        ));
        assert!(matches!(
            delete_link(&s.conn, &s.player, s.a, s.b),
            Err(ServiceError::Forbidden)
        ));
    }

    #[test]
    fn places_are_found_by_name_or_number() {
        let s = setup();
        assert_eq!(find_place(&s.conn, &s.gm, " b ").unwrap().id, s.b);
        assert_eq!(
            find_place(&s.conn, &s.gm, &s.c.to_string()).unwrap().id,
            s.c
        );
        for parent in [s.a, s.b] {
            let near = NewPlace {
                name: "Near".to_string(),
                parent: Some(parent),
                attributes: String::new(),
            };
            create_place(&s.conn, &s.gm, &near).unwrap();
        }
        let err = find_place(&s.conn, &s.gm, "near").unwrap_err();
        assert!(matches!(err, ServiceError::BadRequest(why) if why.contains("several")));
        assert!(find_place(&s.conn, &s.gm, "999").is_err());
        let forbidden = |r: ServiceResult<Place>| matches!(r, Err(ServiceError::Forbidden));
        let p = &s.player;
        assert!(forbidden(find_place(&s.conn, p, "A")));
        assert!(forbidden(create_place(
            &s.conn,
            p,
            &NewPlace {
                name: "X".to_string(),
                parent: None,
                attributes: String::new()
            }
        )));
        assert!(forbidden(update_place(
            &s.conn,
            p,
            s.a,
            &PlaceChange::default()
        )));
        assert!(matches!(
            delete_place(&s.conn, p, s.a),
            Err(ServiceError::Forbidden)
        ));
    }

    #[test]
    fn a_place_change_tells_null_from_left_out() {
        let change: PlaceChange = serde_json::from_str(r#"{"name": "X"}"#).unwrap();
        assert_eq!(change.parent, None);
        let change: PlaceChange = serde_json::from_str(r#"{"parent": null}"#).unwrap();
        assert_eq!(change.parent, Some(None));
        let change: PlaceChange = serde_json::from_str(r#"{"parent": 3}"#).unwrap();
        assert_eq!(change.parent, Some(Some(PlaceId(3))));
    }
}
