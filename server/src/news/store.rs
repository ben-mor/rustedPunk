//! Storage of a campaign's news tracker: plain functions on a `Connection`,
//! no permission checks (the service layer does those).

use super::train::{Line, Station};
use super::{
    Carrier, CarrierId, Day, Event, EventId, LineId, Link, Month, Place, PlaceId, Stop, World,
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

/// In the GM's order (the order they were added in).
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
    Ok(rows.collect::<Result<_, _>>()?)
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
) -> RepoResult<Event> {
    conn.execute(
        "INSERT INTO news_events (campaign_id, place_id, month, text) VALUES (?1, ?2, ?3, ?4)",
        params![campaign.0, place.0, month.0, text],
    )?;
    Ok(Event {
        id: EventId(conn.last_insert_rowid()),
        place,
        month,
        text: text.to_string(),
    })
}

pub fn list_events(conn: &Connection, campaign: CampaignId) -> RepoResult<Vec<Event>> {
    let mut stmt = conn.prepare(
        "SELECT id, place_id, month, text FROM news_events
         WHERE campaign_id = ?1 ORDER BY month, place_id, id",
    )?;
    let rows = stmt.query_map([campaign.0], |row| {
        Ok(Event {
            id: EventId(row.get(0)?),
            place: PlaceId(row.get(1)?),
            month: Month(row.get(2)?),
            text: row.get(3)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn delete_event(conn: &Connection, campaign: CampaignId, id: EventId) -> RepoResult<()> {
    let changed = conn.execute(
        "DELETE FROM news_events WHERE campaign_id = ?1 AND id = ?2",
        params![campaign.0, id.0],
    )?;
    if changed == 0 {
        return Err(RepoError::NotFound);
    }
    Ok(())
}

/// Adds the link or changes its delay. Order of `a` and `b` does not matter.
pub fn set_link(
    conn: &Connection,
    campaign: CampaignId,
    a: PlaceId,
    b: PlaceId,
    delay_months: u32,
) -> RepoResult<Link> {
    let (a, b) = if a <= b { (a, b) } else { (b, a) };
    conn.execute(
        "INSERT INTO news_links (campaign_id, place_a, place_b, delay_months)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (place_a, place_b) DO UPDATE SET delay_months = excluded.delay_months",
        params![campaign.0, a.0, b.0, delay_months],
    )?;
    Ok(Link { a, b, delay_months })
}

pub fn list_links(conn: &Connection, campaign: CampaignId) -> RepoResult<Vec<Link>> {
    let mut stmt = conn.prepare(
        "SELECT place_a, place_b, delay_months FROM news_links
         WHERE campaign_id = ?1 ORDER BY place_a, place_b",
    )?;
    let rows = stmt.query_map([campaign.0], |row| {
        Ok(Link {
            a: PlaceId(row.get(0)?),
            b: PlaceId(row.get(1)?),
            delay_months: row.get(2)?,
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

/// Appends stops to the end of the carrier's itinerary.
pub fn append_stops(
    conn: &Connection,
    campaign: CampaignId,
    carrier: CarrierId,
    stops: &[Stop],
) -> RepoResult<()> {
    let next: i64 = conn.query_row(
        "SELECT COALESCE(MAX(position), 0) + 1 FROM news_stops WHERE carrier_id = ?1",
        [carrier.0],
        |row| row.get(0),
    )?;
    let mut stmt = conn.prepare(
        "INSERT INTO news_stops (campaign_id, carrier_id, position, place_id, arrive_day, depart_day)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )?;
    for (n, stop) in stops.iter().enumerate() {
        stmt.execute(params![
            campaign.0,
            carrier.0,
            next + n as i64,
            stop.place.0,
            stop.arrive.0,
            stop.depart.0
        ])?;
    }
    Ok(())
}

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
        "SELECT place_id, arrive_day, depart_day FROM news_stops
         WHERE carrier_id = ?1 ORDER BY position",
    )?;
    for carrier in &mut carriers {
        carrier.stops = stops
            .query_map([carrier.id.0], |row| {
                Ok(Stop {
                    place: PlaceId(row.get(0)?),
                    arrive: Day(row.get(1)?),
                    depart: Day(row.get(2)?),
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
        let event = create_event(&conn, campaign, near.id, month("2001-08"), "Rain").unwrap();
        set_link(&conn, campaign, near.id, city.id, 0).unwrap();
        set_link(&conn, campaign, city.id, near.id, 2).unwrap();

        let world = load_world(&conn, campaign).unwrap();
        assert_eq!(world.places, vec![city.clone(), near.clone()]);
        assert_eq!(world.events, vec![event.clone()]);
        assert_eq!(
            world.links,
            vec![Link {
                a: city.id,
                b: near.id,
                delay_months: 2
            }]
        );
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
    fn nothing_points_into_another_campaign() {
        let (conn, one, two) = setup();
        let here = create_place(&conn, one, None, "Here", "").unwrap();
        let there = create_place(&conn, two, None, "There", "").unwrap();
        assert!(create_event(&conn, one, there.id, month("2001-01"), "x").is_err());
        assert!(set_link(&conn, one, here.id, there.id, 0).is_err());
        assert!(create_place(&conn, one, Some(there.id), "Sub", "").is_err());
        let carrier = carrier_named(&conn, one, "Train").unwrap();
        let stop = Stop {
            place: there.id,
            arrive: Day(0),
            depart: Day(1),
        };
        assert!(append_stops(&conn, one, carrier, &[stop]).is_err());
        assert!(load_world(&conn, two).unwrap().links.is_empty());
    }

    #[test]
    fn carriers_collect_stops_in_order() {
        let (conn, campaign, _) = setup();
        let a = create_place(&conn, campaign, None, "A", "").unwrap();
        let b = create_place(&conn, campaign, None, "B", "").unwrap();
        let train = carrier_named(&conn, campaign, "Train").unwrap();
        assert_eq!(carrier_named(&conn, campaign, "Train").unwrap(), train);
        let stop = |place, arrive| Stop {
            place,
            arrive: Day(arrive),
            depart: Day(arrive + 2),
        };
        append_stops(&conn, campaign, train, &[stop(a.id, 10), stop(b.id, 20)]).unwrap();
        append_stops(&conn, campaign, train, &[stop(a.id, 30)]).unwrap();
        let carriers = list_carriers(&conn, campaign).unwrap();
        assert_eq!(carriers.len(), 1);
        assert_eq!(
            carriers[0].stops,
            vec![stop(a.id, 10), stop(b.id, 20), stop(a.id, 30)]
        );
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
        create_event(&conn, campaign, sub.id, month("2001-01"), "x").unwrap();
        set_link(&conn, campaign, a.id, sub.id, 0).unwrap();
        let train = carrier_named(&conn, campaign, "T").unwrap();
        let stop = Stop {
            place: b.id,
            arrive: Day(0),
            depart: Day(0),
        };
        append_stops(&conn, campaign, train, &[stop]).unwrap();

        assert!(has_news(&conn, campaign).unwrap());
        clear(&conn, campaign).unwrap();
        assert!(!has_news(&conn, campaign).unwrap());
        assert_eq!(load_world(&conn, campaign).unwrap(), World::default());
        assert!(list_lines(&conn, campaign).unwrap().is_empty());
        assert_eq!(list_places(&conn, other).unwrap(), vec![keep]);
    }
}
