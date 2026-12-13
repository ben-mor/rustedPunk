//! Storage of a campaign's news tracker: plain functions on a `Connection`,
//! no permission checks (the service layer does those).

use super::train::{Line, Station};
use super::{
    Carrier, CarrierId, Day, Event, EventId, LineId, Link, Month, Place, PlaceId, Stop, StopId,
    StopTimes, World,
};
use crate::model::CampaignId;
use crate::repo::{RepoError, RepoResult};
use rusqlite::{params, Connection, OptionalExtension};

pub fn create_place(
    conn: &Connection,
    campaign: CampaignId,
    parent: Option<PlaceId>,
    name: &str,
    attributes: &str,
) -> RepoResult<Place> {
    conn.execute(
        "INSERT INTO news_places (campaign_id, parent_id, name, attributes, position)
         VALUES (?1, ?2, ?3, ?4,
                 (SELECT COALESCE(MAX(position), 0) + 1 FROM news_places WHERE campaign_id = ?1))",
        params![campaign.0, parent.map(|p| p.0), name, attributes],
    )?;
    Ok(Place {
        id: PlaceId(conn.last_insert_rowid()),
        parent,
        name: name.to_string(),
        attributes: attributes.to_string(),
    })
}

/// As a tree: top-level places in the GM's order (the order they were added
/// in), each followed by its sub-areas.
pub fn list_places(conn: &Connection, campaign: CampaignId) -> RepoResult<Vec<Place>> {
    let mut stmt = conn.prepare(
        "SELECT id, parent_id, name, attributes FROM news_places
         WHERE campaign_id = ?1 ORDER BY position, id",
    )?;
    let rows = stmt.query_map([campaign.0], |row| {
        Ok(Place {
            id: PlaceId(row.get(0)?),
            parent: row.get::<_, Option<i64>>(1)?.map(PlaceId),
            name: row.get(2)?,
            attributes: row.get(3)?,
        })
    })?;
    Ok(super::tree_order(rows.collect::<Result<_, _>>()?))
}

/// Renames a place, moves it under another one (or to the top) and changes
/// its attributes. Fails with a foreign-key error if `parent` is not in the
/// campaign; does not check for cycles.
pub fn update_place(conn: &Connection, campaign: CampaignId, place: &Place) -> RepoResult<()> {
    let changed = conn.execute(
        "UPDATE news_places SET parent_id = ?3, name = ?4, attributes = ?5
         WHERE campaign_id = ?1 AND id = ?2",
        params![
            campaign.0,
            place.id.0,
            place.parent.map(|p| p.0),
            place.name,
            place.attributes
        ],
    )?;
    found(changed)
}

/// Deletes a place with its events, connections, traveller stops and
/// stations. Fails with a foreign-key error while it has sub-areas.
pub fn delete_place(conn: &Connection, campaign: CampaignId, id: PlaceId) -> RepoResult<()> {
    let changed = conn.execute(
        "DELETE FROM news_places WHERE campaign_id = ?1 AND id = ?2",
        params![campaign.0, id.0],
    )?;
    found(changed)
}

/// A place of the campaign by name, ignoring case.
pub fn find_place(
    conn: &Connection,
    campaign: CampaignId,
    name: &str,
) -> RepoResult<Option<Place>> {
    Ok(list_places(conn, campaign)?
        .into_iter()
        .find(|p| p.name.trim().eq_ignore_ascii_case(name.trim())))
}

/// Fails with a foreign-key error if the place is not in the campaign.
pub fn create_event(
    conn: &Connection,
    campaign: CampaignId,
    place: PlaceId,
    month: Month,
    text: &str,
    newsworthiness: u32,
) -> RepoResult<Event> {
    conn.execute(
        "INSERT INTO news_events (campaign_id, place_id, month, text, newsworthiness)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![campaign.0, place.0, month.0, text, newsworthiness],
    )?;
    Ok(Event {
        id: EventId(conn.last_insert_rowid()),
        place,
        month,
        text: text.to_string(),
        newsworthiness,
    })
}

pub fn list_events(conn: &Connection, campaign: CampaignId) -> RepoResult<Vec<Event>> {
    let mut stmt = conn.prepare(
        "SELECT id, place_id, month, text, newsworthiness FROM news_events
         WHERE campaign_id = ?1 ORDER BY month, place_id, id",
    )?;
    let rows = stmt.query_map([campaign.0], |row| {
        Ok(Event {
            id: EventId(row.get(0)?),
            place: PlaceId(row.get(1)?),
            month: Month(row.get(2)?),
            text: row.get(3)?,
            newsworthiness: row.get(4)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn set_newsworthiness(
    conn: &Connection,
    campaign: CampaignId,
    id: EventId,
    newsworthiness: u32,
) -> RepoResult<()> {
    let changed = conn.execute(
        "UPDATE news_events SET newsworthiness = ?3 WHERE campaign_id = ?1 AND id = ?2",
        params![campaign.0, id.0, newsworthiness],
    )?;
    found(changed)
}

pub fn delete_event(conn: &Connection, campaign: CampaignId, id: EventId) -> RepoResult<()> {
    let changed = conn.execute(
        "DELETE FROM news_events WHERE campaign_id = ?1 AND id = ?2",
        params![campaign.0, id.0],
    )?;
    found(changed)
}

/// Adds the link or replaces its delay and distance. Order of `a` and `b`
/// does not matter; the stored link has `a < b`.
pub fn set_link(conn: &Connection, campaign: CampaignId, link: &Link) -> RepoResult<Link> {
    let (a, b) = if link.a <= link.b {
        (link.a, link.b)
    } else {
        (link.b, link.a)
    };
    conn.execute(
        "INSERT INTO news_links (campaign_id, place_a, place_b, delay_months, km, travel_days)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (place_a, place_b) DO UPDATE SET delay_months = excluded.delay_months,
             km = excluded.km, travel_days = excluded.travel_days",
        params![
            campaign.0,
            a.0,
            b.0,
            link.delay_months,
            link.km,
            link.travel_days
        ],
    )?;
    Ok(Link { a, b, ..*link })
}

pub fn delete_link(
    conn: &Connection,
    campaign: CampaignId,
    a: PlaceId,
    b: PlaceId,
) -> RepoResult<()> {
    let (a, b) = if a <= b { (a, b) } else { (b, a) };
    let changed = conn.execute(
        "DELETE FROM news_links WHERE campaign_id = ?1 AND place_a = ?2 AND place_b = ?3",
        params![campaign.0, a.0, b.0],
    )?;
    found(changed)
}

pub fn list_links(conn: &Connection, campaign: CampaignId) -> RepoResult<Vec<Link>> {
    let mut stmt = conn.prepare(
        "SELECT place_a, place_b, delay_months, km, travel_days FROM news_links
         WHERE campaign_id = ?1 ORDER BY place_a, place_b",
    )?;
    let rows = stmt.query_map([campaign.0], |row| {
        Ok(Link {
            a: PlaceId(row.get(0)?),
            b: PlaceId(row.get(1)?),
            delay_months: row.get(2)?,
            km: row.get(3)?,
            travel_days: row.get(4)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// The carrier with this name, created without stops if there is none.
pub fn carrier_named(conn: &Connection, campaign: CampaignId, name: &str) -> RepoResult<CarrierId> {
    conn.execute(
        "INSERT INTO news_carriers (campaign_id, name) VALUES (?1, ?2)
         ON CONFLICT (campaign_id, name) DO NOTHING",
        params![campaign.0, name],
    )?;
    let id = conn.query_row(
        "SELECT id FROM news_carriers WHERE campaign_id = ?1 AND name = ?2",
        params![campaign.0, name],
        |row| row.get(0),
    )?;
    Ok(CarrierId(id))
}

/// A new traveller without stops. Fails on a name the campaign already has.
pub fn create_carrier(conn: &Connection, campaign: CampaignId, name: &str) -> RepoResult<Carrier> {
    conn.execute(
        "INSERT INTO news_carriers (campaign_id, name) VALUES (?1, ?2)",
        params![campaign.0, name],
    )?;
    Ok(Carrier {
        id: CarrierId(conn.last_insert_rowid()),
        name: name.to_string(),
        stops: Vec::new(),
    })
}

pub fn rename_carrier(
    conn: &Connection,
    campaign: CampaignId,
    id: CarrierId,
    name: &str,
) -> RepoResult<()> {
    let changed = conn.execute(
        "UPDATE news_carriers SET name = ?3 WHERE campaign_id = ?1 AND id = ?2",
        params![campaign.0, id.0, name],
    )?;
    found(changed)
}

/// Deletes the traveller with all its stops.
pub fn delete_carrier(conn: &Connection, campaign: CampaignId, id: CarrierId) -> RepoResult<()> {
    let changed = conn.execute(
        "DELETE FROM news_carriers WHERE campaign_id = ?1 AND id = ?2",
        params![campaign.0, id.0],
    )?;
    found(changed)
}

fn found(changed: usize) -> RepoResult<()> {
    if changed == 0 {
        return Err(RepoError::NotFound);
    }
    Ok(())
}

/// Adds stops to the carrier. Its stops are kept in date order, so it does
/// not matter where they fit in.
pub fn add_stops(
    conn: &Connection,
    campaign: CampaignId,
    carrier: CarrierId,
    stops: &[StopTimes],
) -> RepoResult<Vec<Stop>> {
    let mut stmt = conn.prepare(
        "INSERT INTO news_stops (campaign_id, carrier_id, place_id, arrive_day, depart_day)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    let mut added = Vec::with_capacity(stops.len());
    for stop in stops {
        stmt.execute(params![
            campaign.0,
            carrier.0,
            stop.place.0,
            stop.arrive.0,
            stop.depart().0
        ])?;
        added.push(Stop {
            id: StopId(conn.last_insert_rowid()),
            place: stop.place,
            arrive: stop.arrive,
            depart: stop.depart(),
        });
    }
    Ok(added)
}

pub fn update_stop(
    conn: &Connection,
    campaign: CampaignId,
    id: StopId,
    times: &StopTimes,
) -> RepoResult<Stop> {
    let changed = conn.execute(
        "UPDATE news_stops SET place_id = ?3, arrive_day = ?4, depart_day = ?5
         WHERE campaign_id = ?1 AND id = ?2",
        params![
            campaign.0,
            id.0,
            times.place.0,
            times.arrive.0,
            times.depart().0
        ],
    )?;
    found(changed)?;
    Ok(Stop {
        id,
        place: times.place,
        arrive: times.arrive,
        depart: times.depart(),
    })
}

pub fn delete_stop(conn: &Connection, campaign: CampaignId, id: StopId) -> RepoResult<()> {
    let changed = conn.execute(
        "DELETE FROM news_stops WHERE campaign_id = ?1 AND id = ?2",
        params![campaign.0, id.0],
    )?;
    found(changed)
}

/// The traveller a stop belongs to.
pub fn carrier_of_stop(
    conn: &Connection,
    campaign: CampaignId,
    id: StopId,
) -> RepoResult<CarrierId> {
    conn.query_row(
        "SELECT carrier_id FROM news_stops WHERE campaign_id = ?1 AND id = ?2",
        params![campaign.0, id.0],
        |row| row.get(0).map(CarrierId),
    )
    .optional()?
    .ok_or(RepoError::NotFound)
}

/// Travellers by name, each with its stops in date order.
pub fn list_carriers(conn: &Connection, campaign: CampaignId) -> RepoResult<Vec<Carrier>> {
    let mut stmt =
        conn.prepare("SELECT id, name FROM news_carriers WHERE campaign_id = ?1 ORDER BY name")?;
    let mut carriers: Vec<Carrier> = stmt
        .query_map([campaign.0], |row| {
            Ok(Carrier {
                id: CarrierId(row.get(0)?),
                name: row.get(1)?,
                stops: Vec::new(),
            })
        })?
        .collect::<Result<_, _>>()?;
    let mut stops = conn.prepare(
        "SELECT id, place_id, arrive_day, depart_day FROM news_stops
         WHERE carrier_id = ?1 ORDER BY arrive_day, depart_day, id",
    )?;
    for carrier in &mut carriers {
        carrier.stops = stops
            .query_map([carrier.id.0], |row| {
                Ok(Stop {
                    id: StopId(row.get(0)?),
                    place: PlaceId(row.get(1)?),
                    arrive: Day(row.get(2)?),
                    depart: Day(row.get(3)?),
                })
            })?
            .collect::<Result<_, _>>()?;
    }
    Ok(carriers)
}

pub fn create_line(
    conn: &Connection,
    campaign: CampaignId,
    name: &str,
    km_per_day: u32,
    stations: &[Station],
) -> RepoResult<Line> {
    conn.execute(
        "INSERT INTO news_lines (campaign_id, name, km_per_day) VALUES (?1, ?2, ?3)",
        params![campaign.0, name, km_per_day],
    )?;
    let id = LineId(conn.last_insert_rowid());
    let mut stmt = conn.prepare(
        "INSERT INTO news_stations (campaign_id, line_id, position, place_id, km, stay_days)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )?;
    for (n, s) in stations.iter().enumerate() {
        stmt.execute(params![
            campaign.0,
            id.0,
            n as i64,
            s.place.0,
            s.km,
            s.stay_days
        ])?;
    }
    Ok(Line {
        id,
        name: name.to_string(),
        km_per_day,
        stations: stations.to_vec(),
    })
}

pub fn list_lines(conn: &Connection, campaign: CampaignId) -> RepoResult<Vec<Line>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, km_per_day FROM news_lines WHERE campaign_id = ?1 ORDER BY name",
    )?;
    let mut lines: Vec<Line> = stmt
        .query_map([campaign.0], |row| {
            Ok(Line {
                id: LineId(row.get(0)?),
                name: row.get(1)?,
                km_per_day: row.get(2)?,
                stations: Vec::new(),
            })
        })?
        .collect::<Result<_, _>>()?;
    let mut stations = conn.prepare(
        "SELECT place_id, km, stay_days FROM news_stations WHERE line_id = ?1 ORDER BY position",
    )?;
    for line in &mut lines {
        line.stations = stations
            .query_map([line.id.0], |row| {
                Ok(Station {
                    place: PlaceId(row.get(0)?),
                    km: row.get(1)?,
                    stay_days: row.get(2)?,
                })
            })?
            .collect::<Result<_, _>>()?;
    }
    Ok(lines)
}

pub fn find_line(conn: &Connection, campaign: CampaignId, name: &str) -> RepoResult<Option<Line>> {
    Ok(list_lines(conn, campaign)?
        .into_iter()
        .find(|l| l.name.eq_ignore_ascii_case(name.trim())))
}

/// Everything the news tracker holds for the campaign.
pub fn load_world(conn: &Connection, campaign: CampaignId) -> RepoResult<World> {
    Ok(World {
        places: list_places(conn, campaign)?,
        events: list_events(conn, campaign)?,
        links: list_links(conn, campaign)?,
        carriers: list_carriers(conn, campaign)?,
    })
}

/// Whether the campaign has any news places yet.
pub fn has_news(conn: &Connection, campaign: CampaignId) -> RepoResult<bool> {
    let found = conn
        .query_row(
            "SELECT 1 FROM news_places WHERE campaign_id = ?1 LIMIT 1",
            [campaign.0],
            |_| Ok(()),
        )
        .optional()?;
    Ok(found.is_some())
}

/// Deletes the campaign's whole news tracker (before a fresh import).
pub fn clear(conn: &Connection, campaign: CampaignId) -> RepoResult<()> {
    for table in [
        "news_stops",
        "news_carriers",
        "news_stations",
        "news_lines",
        "news_links",
        "news_events",
    ] {
        conn.execute(
            &format!("DELETE FROM {table} WHERE campaign_id = ?1"),
            [campaign.0],
        )?;
    }
    // Sub-areas point at their city; delete them first.
    conn.execute(
        "DELETE FROM news_places WHERE campaign_id = ?1 AND parent_id IS NOT NULL",
        [campaign.0],
    )?;
    conn.execute(
        "DELETE FROM news_places WHERE campaign_id = ?1",
        [campaign.0],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{db, repo};

    fn setup() -> (Connection, CampaignId, CampaignId) {
        let conn = db::open_in_memory().unwrap();
        let one = repo::create_campaign(&conn, "One").unwrap().id;
        let two = repo::create_campaign(&conn, "Two").unwrap().id;
        (conn, one, two)
    }

    fn month(s: &str) -> Month {
        s.parse().unwrap()
    }

    #[test]
    fn places_events_and_links_round_trip() {
        let (conn, campaign, _) = setup();
        let city = create_place(&conn, campaign, None, "City", "trade").unwrap();
        let near = create_place(&conn, campaign, Some(city.id), "Near", "").unwrap();
        let event = create_event(&conn, campaign, near.id, month("2001-08"), "Rain", 2).unwrap();
        set_link(&conn, campaign, &Link::new(near.id, city.id, 0)).unwrap();
        let far = Link {
            km: Some(40),
            travel_days: Some(2),
            ..Link::new(city.id, near.id, 2)
        };
        set_link(&conn, campaign, &far).unwrap();

        let world = load_world(&conn, campaign).unwrap();
        assert_eq!(world.places, vec![city.clone(), near.clone()]);
        assert_eq!(world.events, vec![event.clone()]);
        assert_eq!(world.links, vec![far]);

        set_newsworthiness(&conn, campaign, event.id, 0).unwrap();
        assert_eq!(list_events(&conn, campaign).unwrap()[0].newsworthiness, 0);
        assert!(matches!(
            set_newsworthiness(&conn, campaign, EventId(999), 1),
            Err(RepoError::NotFound)
        ));
        assert_eq!(
            find_place(&conn, campaign, " near ").unwrap(),
            Some(near.clone())
        );

        delete_event(&conn, campaign, event.id).unwrap();
        assert!(list_events(&conn, campaign).unwrap().is_empty());
        assert!(matches!(
            delete_event(&conn, campaign, event.id),
            Err(RepoError::NotFound)
        ));
    }

    #[test]
    fn places_are_edited_and_deleted_with_what_points_at_them() {
        let (conn, campaign, other) = setup();
        let a = create_place(&conn, campaign, None, "A", "").unwrap();
        let b = create_place(&conn, campaign, None, "B", "").unwrap();
        let sub = create_place(&conn, campaign, Some(a.id), "Sub", "").unwrap();
        let elsewhere = create_place(&conn, other, None, "Elsewhere", "").unwrap();
        create_event(&conn, campaign, b.id, month("2001-01"), "x", 5).unwrap();
        set_link(&conn, campaign, &Link::new(a.id, b.id, 1)).unwrap();
        let train = carrier_named(&conn, campaign, "T").unwrap();
        add_stops(
            &conn,
            campaign,
            train,
            &[StopTimes::new(b.id, Day(0), Day(1))],
        )
        .unwrap();

        // Sub moves under B and is renamed: it now follows B.
        let moved = Place {
            parent: Some(b.id),
            name: "Outskirts".to_string(),
            attributes: "farms".to_string(),
            ..sub.clone()
        };
        update_place(&conn, campaign, &moved).unwrap();
        assert_eq!(
            list_places(&conn, campaign).unwrap(),
            vec![a.clone(), b.clone(), moved]
        );
        let into_other = Place {
            parent: Some(elsewhere.id),
            ..sub.clone()
        };
        assert!(update_place(&conn, campaign, &into_other).is_err());
        assert!(matches!(
            update_place(&conn, other, &sub),
            Err(RepoError::NotFound)
        ));

        // B still has a sub-area.
        assert!(delete_place(&conn, campaign, b.id).is_err());
        delete_place(&conn, campaign, sub.id).unwrap();
        delete_place(&conn, campaign, b.id).unwrap();
        let world = load_world(&conn, campaign).unwrap();
        assert_eq!(world.places, vec![a]);
        assert!(world.events.is_empty() && world.links.is_empty());
        assert!(world.carriers[0].stops.is_empty());
        assert!(matches!(
            delete_place(&conn, campaign, b.id),
            Err(RepoError::NotFound)
        ));
    }

    #[test]
    fn links_are_deleted_either_way_round() {
        let (conn, campaign, other) = setup();
        let a = create_place(&conn, campaign, None, "A", "").unwrap();
        let b = create_place(&conn, campaign, None, "B", "").unwrap();
        set_link(&conn, campaign, &Link::new(b.id, a.id, 0)).unwrap();
        assert!(matches!(
            delete_link(&conn, other, a.id, b.id),
            Err(RepoError::NotFound)
        ));
        delete_link(&conn, campaign, b.id, a.id).unwrap();
        assert!(list_links(&conn, campaign).unwrap().is_empty());
        assert!(matches!(
            delete_link(&conn, campaign, a.id, b.id),
            Err(RepoError::NotFound)
        ));
    }

    #[test]
    fn nothing_points_into_another_campaign() {
        let (conn, one, two) = setup();
        let here = create_place(&conn, one, None, "Here", "").unwrap();
        let there = create_place(&conn, two, None, "There", "").unwrap();
        assert!(create_event(&conn, one, there.id, month("2001-01"), "x", 5).is_err());
        assert!(set_link(&conn, one, &Link::new(here.id, there.id, 0)).is_err());
        assert!(create_place(&conn, one, Some(there.id), "Sub", "").is_err());
        let carrier = carrier_named(&conn, one, "Train").unwrap();
        let there_stop = StopTimes::new(there.id, Day(0), Day(1));
        assert!(add_stops(&conn, one, carrier, &[there_stop]).is_err());
        let here_stop = StopTimes::new(here.id, Day(0), Day(1));
        let stop = add_stops(&conn, one, carrier, &[here_stop]).unwrap()[0];
        assert!(update_stop(&conn, one, stop.id, &there_stop).is_err());
        assert!(matches!(
            update_stop(&conn, two, stop.id, &here_stop),
            Err(RepoError::NotFound)
        ));
        assert!(matches!(
            delete_stop(&conn, two, stop.id),
            Err(RepoError::NotFound)
        ));
        assert!(matches!(
            carrier_of_stop(&conn, two, stop.id),
            Err(RepoError::NotFound)
        ));
        assert!(matches!(
            delete_carrier(&conn, two, carrier),
            Err(RepoError::NotFound)
        ));
        assert!(load_world(&conn, two).unwrap().links.is_empty());
    }

    #[test]
    fn travellers_keep_their_stops_in_date_order() {
        let (conn, campaign, _) = setup();
        let a = create_place(&conn, campaign, None, "A", "").unwrap();
        let b = create_place(&conn, campaign, None, "B", "").unwrap();
        let train = carrier_named(&conn, campaign, "Train").unwrap();
        assert_eq!(carrier_named(&conn, campaign, "Train").unwrap(), train);
        let times = |place, arrive| StopTimes::new(place, Day(arrive), Day(arrive + 2));
        let first = add_stops(&conn, campaign, train, &[times(a.id, 10), times(b.id, 30)]).unwrap();
        // Entered later, but it comes between the two.
        let middle = add_stops(&conn, campaign, train, &[times(a.id, 20)]).unwrap()[0];
        let places = |conn: &Connection| -> Vec<(PlaceId, i32)> {
            list_carriers(conn, campaign).unwrap()[0]
                .stops
                .iter()
                .map(|s| (s.place, s.arrive.0))
                .collect()
        };
        assert_eq!(places(&conn), vec![(a.id, 10), (a.id, 20), (b.id, 30)]);

        let moved = update_stop(&conn, campaign, middle.id, &times(b.id, 40)).unwrap();
        assert_eq!(moved.depart, Day(42));
        assert_eq!(places(&conn), vec![(a.id, 10), (b.id, 30), (b.id, 40)]);
        assert_eq!(carrier_of_stop(&conn, campaign, moved.id).unwrap(), train);
        delete_stop(&conn, campaign, first[0].id).unwrap();
        assert_eq!(places(&conn), vec![(b.id, 30), (b.id, 40)]);

        let passing = StopTimes {
            place: a.id,
            arrive: Day(50),
            depart: None,
        };
        let passing = add_stops(&conn, campaign, train, &[passing]).unwrap()[0];
        assert_eq!(passing.depart, Day(50));
    }

    #[test]
    fn travellers_are_created_renamed_and_deleted_with_their_stops() {
        let (conn, campaign, _) = setup();
        let a = create_place(&conn, campaign, None, "A", "").unwrap();
        let expedition = create_carrier(&conn, campaign, "Expedition").unwrap();
        assert!(create_carrier(&conn, campaign, "Expedition").is_err());
        add_stops(
            &conn,
            campaign,
            expedition.id,
            &[StopTimes::new(a.id, Day(1), Day(5))],
        )
        .unwrap();
        rename_carrier(&conn, campaign, expedition.id, "North expedition").unwrap();
        assert_eq!(
            list_carriers(&conn, campaign).unwrap()[0].name,
            "North expedition"
        );
        delete_carrier(&conn, campaign, expedition.id).unwrap();
        assert!(list_carriers(&conn, campaign).unwrap().is_empty());
        let stops: i64 = conn
            .query_row("SELECT COUNT(*) FROM news_stops", [], |row| row.get(0))
            .unwrap();
        assert_eq!(stops, 0);
    }

    #[test]
    fn lines_keep_their_stations_and_clear_removes_everything() {
        let (conn, campaign, other) = setup();
        let a = create_place(&conn, campaign, None, "A", "").unwrap();
        let sub = create_place(&conn, campaign, Some(a.id), "Sub", "").unwrap();
        let b = create_place(&conn, campaign, None, "B", "").unwrap();
        let keep = create_place(&conn, other, None, "Other", "").unwrap();
        let stations = [
            Station {
                place: a.id,
                km: 0,
                stay_days: 3,
            },
            Station {
                place: b.id,
                km: 500,
                stay_days: 1,
            },
        ];
        let line = create_line(&conn, campaign, "Line", 150, &stations).unwrap();
        assert_eq!(find_line(&conn, campaign, "line").unwrap(), Some(line));
        create_event(&conn, campaign, sub.id, month("2001-01"), "x", 5).unwrap();
        set_link(&conn, campaign, &Link::new(a.id, sub.id, 0)).unwrap();
        let train = carrier_named(&conn, campaign, "T").unwrap();
        add_stops(
            &conn,
            campaign,
            train,
            &[StopTimes::new(b.id, Day(0), Day(0))],
        )
        .unwrap();

        assert!(has_news(&conn, campaign).unwrap());
        clear(&conn, campaign).unwrap();
        assert!(!has_news(&conn, campaign).unwrap());
        assert_eq!(load_world(&conn, campaign).unwrap(), World::default());
        assert!(list_lines(&conn, campaign).unwrap().is_empty());
        assert_eq!(list_places(&conn, other).unwrap(), vec![keep]);
    }

    #[test]
    fn stops_of_an_older_database_keep_their_order() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", true).unwrap();
        db::migrate(&mut conn, &db::MIGRATIONS[..3]).unwrap();
        conn.execute_batch(
            "INSERT INTO campaigns (id, name) VALUES (1, 'C');
             INSERT INTO news_places (id, campaign_id, name) VALUES (1, 1, 'A'), (2, 1, 'B');
             INSERT INTO news_carriers (id, campaign_id, name) VALUES (1, 1, 'Train');
             INSERT INTO news_stops (campaign_id, carrier_id, position, place_id, arrive_day, depart_day)
                 VALUES (1, 1, 2, 2, 20, 22), (1, 1, 1, 1, 10, 12);",
        )
        .unwrap();
        db::migrate(&mut conn, db::MIGRATIONS).unwrap();
        let stops = &list_carriers(&conn, CampaignId(1)).unwrap()[0].stops;
        let summary: Vec<(i64, i32)> = stops.iter().map(|s| (s.place.0, s.arrive.0)).collect();
        assert_eq!(summary, vec![(1, 10), (2, 20)]);
    }

    #[test]
    fn events_from_before_newsworthiness_get_5_and_winter_0() {
        let mut conn = Connection::open_in_memory().unwrap();
        let before = db::MIGRATIONS
            .iter()
            .position(|m| m.name == "0006_news_newsworthiness")
            .unwrap();
        db::migrate(&mut conn, &db::MIGRATIONS[..before]).unwrap();
        let campaign = repo::create_campaign(&conn, "Old").unwrap().id;
        let town = create_place(&conn, campaign, None, "Town", "").unwrap().id;
        for text in ["Fair", "Winter"] {
            conn.execute(
                "INSERT INTO news_events (campaign_id, place_id, month, text)
                 VALUES (?1, ?2, 0, ?3)",
                params![campaign.0, town.0, text],
            )
            .unwrap();
        }
        db::migrate(&mut conn, db::MIGRATIONS).unwrap();
        let worth: Vec<(String, u32)> = list_events(&conn, campaign)
            .unwrap()
            .into_iter()
            .map(|e| (e.text, e.newsworthiness))
            .collect();
        assert_eq!(
            worth,
            vec![("Fair".to_string(), 5), ("Winter".to_string(), 0)]
        );
    }
}
