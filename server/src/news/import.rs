//! Import of the GM's news spreadsheet (Gnumeric) into a campaign.
//!
//! The file is the GM's and holds secrets: the path is given at runtime, the
//! file never goes into the repository, and tests use invented fixtures.
//!
//! Expected layout:
//! - **First sheet, events.** Row 0 holds a month per column from column C on
//!   (`August '01`, `Sep 2001`, German or English names). From row 1 on each
//!   row is a place: column B its name, indented with spaces for sub-areas of
//!   the place above; column A its attributes; each month column one event
//!   (empty or `-` means nothing happened). Events get newsworthiness 5,
//!   except a cell that only says `Winter` (snowed in, nothing happens): 0,
//!   nobody elsewhere cares.
//! - **Second sheet (optional), a train line.** A1 the line's name; one row
//!   per station from row 1 on: column A the name, column B the distance in km
//!   from the first station (a number), the stay in days in the column headed
//!   `Aufenthalt`/`Stay` (else column E). Rows after the stations are ignored.
//!   Train schedules there are formulas, which this import cannot evaluate;
//!   it reports the literal dates it finds so the GM can add the trains with
//!   `news train`.
//!
//! Each sub-area gets a link to its place with delay 0 (edit later). Stations
//! are matched to places by name, tolerating small spelling differences;
//! stations without a place get a new place.

use super::gnumeric::Sheet;
use super::store;
use super::train::Station;
use super::{Day, Link, Month, PlaceId, DEFAULT_NEWSWORTHINESS};
use crate::model::CampaignId;
use crate::repo::RepoResult;
use rusqlite::Connection;

/// Default train speed for imported lines.
pub const KM_PER_DAY: u32 = 150;

/// What the spreadsheet holds, before it goes into the database.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Plan {
    pub places: Vec<PlannedPlace>,
    pub line: Option<PlannedLine>,
    /// Literal dates found next to stations: `(column header, station, day)`.
    pub dates: Vec<(String, String, Day)>,
    /// Things the GM should check, e.g. month headers that did not parse.
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlannedPlace {
    pub name: String,
    /// Index into [`Plan::places`] of the place this is a sub-area of.
    pub parent: Option<usize>,
    pub attributes: String,
    pub events: Vec<(Month, String)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlannedLine {
    pub name: String,
    pub stations: Vec<PlannedStation>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlannedStation {
    pub name: String,
    pub km: u32,
    pub stay_days: u32,
}

pub fn plan(sheets: &[Sheet]) -> Plan {
    let mut plan = Plan::default();
    if let Some(events) = sheets.first() {
        read_places(events, &mut plan);
    }
    if let Some(line) = sheets.get(1) {
        read_line(line, &mut plan);
    }
    plan
}

fn read_places(sheet: &Sheet, plan: &mut Plan) {
    let months = month_columns(sheet, &mut plan.warnings);
    // (indentation, index) of the rows above that can still be parents.
    let mut stack: Vec<(usize, usize)> = Vec::new();
    for row in 1..=sheet.max_row() {
        let raw = sheet.text(row, 1);
        let name = raw.trim();
        let events: Vec<(Month, String)> = months
            .iter()
            .filter_map(|&(col, month)| {
                let text = sheet.text(row, col).trim();
                (!is_blank(text)).then(|| (month, text.to_string()))
            })
            .collect();
        if name.is_empty() {
            if !events.is_empty() {
                plan.warnings.push(format!(
                    "row {}: {} events without a place name, skipped",
                    row + 1,
                    events.len()
                ));
            }
            continue;
        }
        let indent = raw.len() - raw.trim_start().len();
        while stack.last().is_some_and(|&(i, _)| i >= indent) {
            stack.pop();
        }
        let index = plan.places.len();
        plan.places.push(PlannedPlace {
            name: name.to_string(),
            parent: stack.last().map(|&(_, p)| p),
            attributes: sheet.text(row, 0).trim().to_string(),
            events,
        });
        stack.push((indent, index));
    }
}

/// Newsworthiness of an imported event: winter interests nobody elsewhere.
pub fn imported_newsworthiness(text: &str) -> u32 {
    if text.trim().eq_ignore_ascii_case("winter") {
        0
    } else {
        DEFAULT_NEWSWORTHINESS
    }
}

fn is_blank(text: &str) -> bool {
    text.chars().all(|c| c.is_whitespace() || "-–—".contains(c))
}

/// The month of each column from C on. Columns are consecutive months,
/// counted from the first header that parses.
fn month_columns(sheet: &Sheet, warnings: &mut Vec<String>) -> Vec<(u32, Month)> {
    let last = sheet.max_col();
    let anchor = (2..=last).find_map(|col| Some((col, parse_month(sheet.text(0, col))?)));
    let Some((anchor_col, anchor_month)) = anchor else {
        if last >= 2 {
            warnings.push("no month found in row 1 of the first sheet".to_string());
        }
        return Vec::new();
    };
    (2..=last)
        .filter_map(|col| {
            let header = sheet.text(0, col).trim();
            let month = Month(anchor_month.0 + col as i32 - anchor_col as i32);
            if header.is_empty() && !column_has_cells(sheet, col) {
                return None;
            }
            match parse_month(header) {
                Some(parsed) if parsed == month => {}
                _ => warnings.push(format!(
                    "column {}: header {header:?} read as {month}",
                    column_name(col)
                )),
            }
            Some((col, month))
        })
        .collect()
}

fn column_has_cells(sheet: &Sheet, col: u32) -> bool {
    sheet.cells.keys().any(|&(r, c)| c == col && r > 0)
}

fn column_name(col: u32) -> String {
    let mut name = String::new();
    let mut n = col + 1;
    while n > 0 {
        let rem = (n - 1) % 26;
        name.insert(0, char::from(b'A' + rem as u8));
        n = (n - 1) / 26;
    }
    name
}

/// `August '01`, `Okt 01`, `March 2002`, `Jan '03`: a German or English
/// month name (the first three letters count) and a two- or four-digit year.
pub fn parse_month(text: &str) -> Option<Month> {
    let text = text.trim().to_lowercase();
    let letters: String = text.chars().take_while(|c| c.is_alphabetic()).collect();
    let prefix: String = letters.chars().take(3).collect();
    let month = match prefix.as_str() {
        "jan" | "jän" => 1,
        "feb" => 2,
        "mär" | "mar" | "mrz" => 3,
        "apr" => 4,
        "mai" | "may" => 5,
        "jun" => 6,
        "jul" => 7,
        "aug" => 8,
        "sep" => 9,
        "okt" | "oct" => 10,
        "nov" => 11,
        "dez" | "dec" => 12,
        _ => return None,
    };
    let digits: String = text[letters.len()..]
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect();
    let year: i32 = match digits.len() {
        2 => 2000 + digits.parse::<i32>().ok()?,
        4 => digits.parse().ok()?,
        _ => return None,
    };
    Month::new(year, month)
}

fn read_line(sheet: &Sheet, plan: &mut Plan) {
    let stay_col = (0..=sheet.max_col())
        .find(|&col| {
            let header = sheet.text(0, col).trim().to_lowercase();
            header.starts_with("aufenthalt") || header.starts_with("stay")
        })
        .unwrap_or(4);
    let mut stations = Vec::new();
    let mut rows = Vec::new();
    for row in 1..=sheet.max_row() {
        let name = sheet.text(row, 0).trim();
        let km = sheet.number(row, 1);
        match km {
            Some(km) if !name.is_empty() => {
                stations.push(PlannedStation {
                    name: name.to_string(),
                    km: km.max(0.0).round() as u32,
                    stay_days: sheet.number(row, stay_col).unwrap_or(0.0).max(0.0).round() as u32,
                });
                rows.push(row);
            }
            _ if !stations.is_empty() => break,
            _ => {}
        }
    }
    if stations.is_empty() {
        return;
    }
    for (&row, station) in rows.iter().zip(&stations) {
        for col in stay_col + 1..=sheet.max_col() {
            if let Some(day) = sheet.number(row, col).and_then(serial_to_day) {
                plan.dates
                    .push((header_left_of(sheet, col), station.name.clone(), day));
            }
        }
    }
    let name = match sheet.text(0, 0).trim() {
        "" => sheet.name.trim(),
        name => name,
    };
    plan.line = Some(PlannedLine {
        name: if name.is_empty() { "Line" } else { name }.to_string(),
        stations,
    });
}

/// Gnumeric/Excel day numbers (1900 system); only plausible dates count.
fn serial_to_day(serial: f64) -> Option<Day> {
    (10_000.0..100_000.0)
        .contains(&serial)
        .then(|| Day(serial as i32 - 25_569))
}

fn header_left_of(sheet: &Sheet, col: u32) -> String {
    (0..=col)
        .rev()
        .map(|c| sheet.text(0, c).trim())
        .find(|h| !h.is_empty())
        .unwrap_or("")
        .to_string()
}

/// What [`apply`] did, for the GM to check.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Report {
    pub places: usize,
    pub sub_areas: usize,
    pub events: usize,
    /// `(station, place)` pairs whose names differ.
    pub matched_stations: Vec<(String, String)>,
    /// Stations that got a new place.
    pub new_places: Vec<String>,
}

/// Writes the plan into the campaign, in one transaction.
pub fn apply(
    conn: &Connection,
    campaign: CampaignId,
    plan: &Plan,
    km_per_day: u32,
) -> RepoResult<Report> {
    let tx = conn.unchecked_transaction()?;
    let mut report = Report::default();
    let mut ids: Vec<PlaceId> = Vec::with_capacity(plan.places.len());
    for place in &plan.places {
        let parent = place.parent.map(|i| ids[i]);
        let created = store::create_place(&tx, campaign, parent, &place.name, &place.attributes)?;
        if let Some(parent) = parent {
            store::set_link(&tx, campaign, &Link::new(parent, created.id, 0))?;
            report.sub_areas += 1;
        } else {
            report.places += 1;
        }
        for (month, text) in &place.events {
            store::create_event(
                &tx,
                campaign,
                created.id,
                *month,
                text,
                imported_newsworthiness(text),
            )?;
            report.events += 1;
        }
        ids.push(created.id);
    }
    if let Some(line) = &plan.line {
        let mut stations = Vec::new();
        for station in &line.stations {
            let place = match match_place(&station.name, &plan.places) {
                Some(i) => {
                    if plan.places[i].name != station.name {
                        report
                            .matched_stations
                            .push((station.name.clone(), plan.places[i].name.clone()));
                    }
                    ids[i]
                }
                None => {
                    report.new_places.push(station.name.clone());
                    store::create_place(&tx, campaign, None, &station.name, "")?.id
                }
            };
            stations.push(Station {
                place,
                km: station.km,
                stay_days: station.stay_days,
            });
        }
        store::create_line(&tx, campaign, &line.name, km_per_day, &stations)?;
    }
    tx.commit()?;
    Ok(report)
}

/// The place a station name means: same name (ignoring case, punctuation and
/// w/v), else a top-level place whose name contains the station's or differs
/// by at most two letters.
fn match_place(station: &str, places: &[PlannedPlace]) -> Option<usize> {
    let wanted = normalize(station);
    if wanted.is_empty() {
        return None;
    }
    let names: Vec<(usize, String)> = places
        .iter()
        .enumerate()
        .map(|(i, p)| (i, normalize(&p.name)))
        .collect();
    if let Some((i, _)) = names.iter().find(|(_, n)| *n == wanted) {
        return Some(*i);
    }
    let top = || names.iter().filter(|(i, _)| places[*i].parent.is_none());
    let close = |n: &String| wanted.chars().count() >= 6 && edit_distance(n, &wanted) <= 2;
    top()
        .find(|(_, n)| close(n))
        .or_else(|| top().find(|(_, n)| wanted.chars().count() >= 4 && n.contains(&wanted)))
        .map(|(i, _)| *i)
}

fn normalize(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .map(|c| if c == 'w' { 'v' } else { c })
        .collect()
}

fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut current = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            current.push(
                (previous[j] + cost)
                    .min(previous[j + 1] + 1)
                    .min(current[j] + 1),
            );
        }
        previous = current;
    }
    previous[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::news::gnumeric::{fixture, parse};
    use crate::news::spread::knowledge;
    use crate::{db, repo};

    // Invented places and events; never the GM's real file.
    fn sample() -> Vec<Sheet> {
        let events = vec![
            (0, 2, "60", "Juli '01"),
            (0, 3, "60", "Agust '01"),
            (0, 4, "60", "September '01"),
            (1, 0, "60", "Mining town"),
            (1, 1, "60", "Rockford"),
            (1, 2, "60", "Mine collapses"),
            (1, 3, "60", "-"),
            (1, 4, "60", "Strike"),
            (2, 1, "60", "  Outskirts"),
            (2, 3, "60", "Wolves"),
            (3, 1, "60", "     Old farm"),
            (4, 1, "60", "  Far hills"),
            (5, 0, "60", "Harbour"),
            (5, 1, "60", "Saltwick"),
            (5, 3, "60", " winter "),
            (5, 4, "60", "Ship sighted"),
            (6, 1, "60", "Raiders"),
            (7, 2, "60", "lost event"),
        ];
        let line = vec![
            (0, 0, "60", "Coast line"),
            (0, 4, "60", "Stay"),
            (0, 6, "60", "Train 1"),
            (1, 0, "60", "Rokford"),
            (1, 1, "40", "0"),
            (1, 4, "40", "3"),
            (2, 0, "60", "Middleton"),
            (2, 1, "40", "300"),
            (2, 4, "40", "1"),
            (2, 6, "40", "37135"),
            (3, 0, "60", "Saltwick"),
            (3, 1, "40", "420"),
            (3, 4, "40", "2"),
            (5, 0, "60", "a note below the stations"),
        ];
        parse(fixture(&[("Events", events), ("Trains", line)]).as_bytes()).unwrap()
    }

    #[test]
    fn month_headers_in_german_and_english() {
        let m = |s| parse_month(s).map(|m| m.to_string());
        assert_eq!(m("August '01").as_deref(), Some("2001-08"));
        assert_eq!(m("Okt 01").as_deref(), Some("2001-10"));
        assert_eq!(m("März '02").as_deref(), Some("2002-03"));
        assert_eq!(m("Dec 2002").as_deref(), Some("2002-12"));
        assert_eq!(m("Jan '03").as_deref(), Some("2003-01"));
        assert_eq!(m("Spring"), None);
        assert_eq!(m("August"), None);
    }

    #[test]
    fn plan_reads_places_sub_areas_events_and_the_line() {
        let plan = plan(&sample());
        let names: Vec<(&str, Option<usize>)> = plan
            .places
            .iter()
            .map(|p| (p.name.as_str(), p.parent))
            .collect();
        assert_eq!(
            names,
            vec![
                ("Rockford", None),
                ("Outskirts", Some(0)),
                ("Old farm", Some(1)),
                ("Far hills", Some(0)),
                ("Saltwick", None),
                ("Raiders", None),
            ]
        );
        let rockford = &plan.places[0];
        assert_eq!(rockford.attributes, "Mining town");
        let month = |s: &str| s.parse::<Month>().unwrap();
        assert_eq!(
            rockford.events,
            vec![
                (month("2001-07"), "Mine collapses".to_string()),
                (month("2001-09"), "Strike".to_string()),
            ]
        );
        // The misspelt header is counted from its neighbours, with a warning.
        assert_eq!(
            plan.places[1].events,
            vec![(month("2001-08"), "Wolves".to_string())]
        );
        assert!(plan.warnings.iter().any(|w| w.contains("Agust")));
        assert!(plan.warnings.iter().any(|w| w.contains("without a place")));

        let line = plan.line.as_ref().unwrap();
        assert_eq!(line.name, "Coast line");
        let stations: Vec<(&str, u32, u32)> = line
            .stations
            .iter()
            .map(|s| (s.name.as_str(), s.km, s.stay_days))
            .collect();
        assert_eq!(
            stations,
            vec![
                ("Rokford", 0, 3),
                ("Middleton", 300, 1),
                ("Saltwick", 420, 2)
            ]
        );
        assert_eq!(
            plan.dates,
            vec![(
                "Train 1".to_string(),
                "Middleton".to_string(),
                "2001-09-01".parse().unwrap()
            )]
        );
    }

    #[test]
    fn apply_writes_everything_and_links_sub_areas() {
        let conn = db::open_in_memory().unwrap();
        let campaign = repo::create_campaign(&conn, "Test").unwrap().id;
        let report = apply(&conn, campaign, &plan(&sample()), KM_PER_DAY).unwrap();
        assert_eq!(report.places, 3);
        assert_eq!(report.sub_areas, 3);
        assert_eq!(report.events, 5);
        assert_eq!(
            report.matched_stations,
            vec![("Rokford".to_string(), "Rockford".to_string())]
        );
        assert_eq!(report.new_places, vec!["Middleton".to_string()]);

        let world = store::load_world(&conn, campaign).unwrap();
        assert_eq!(world.places.len(), 7);
        assert_eq!(world.links.len(), 3);
        let place = |name| world.places.iter().find(|p| p.name == name).unwrap().id;
        let line = store::find_line(&conn, campaign, "coast line")
            .unwrap()
            .unwrap();
        assert_eq!(line.stations[0].place, place("Rockford"));
        assert_eq!(line.km_per_day, KM_PER_DAY);

        // Winter interests nobody elsewhere; everything else gets the default.
        let worth: Vec<(&str, u32)> = world
            .events
            .iter()
            .filter(|e| e.place == place("Saltwick"))
            .map(|e| (e.text.as_str(), e.newsworthiness))
            .collect();
        assert_eq!(worth, vec![("winter", 0), ("Ship sighted", 5)]);

        // The old farm hears of the mine through two links of delay 0.
        let known = knowledge(&world, place("Old farm"), "2001-07".parse().unwrap());
        assert_eq!(known.len(), 1);
        assert_eq!(known[0].text, "Mine collapses");
    }

    #[test]
    fn station_names_match_with_small_differences() {
        let places: Vec<PlannedPlace> = ["Westwood", "The Tower / North Gate", "Ashby"]
            .iter()
            .map(|name| PlannedPlace {
                name: name.to_string(),
                parent: None,
                attributes: String::new(),
                events: Vec::new(),
            })
            .collect();
        assert_eq!(match_place("Vestvood", &places), Some(0));
        assert_eq!(match_place("Westwod", &places), Some(0));
        assert_eq!(match_place("North-Gate", &places), Some(1));
        assert_eq!(match_place("ASHBY", &places), Some(2));
        assert_eq!(match_place("Ashton", &places), None);
        assert_eq!(match_place("", &places), None);
        assert_eq!(edit_distance("kitten", "sitting"), 3);
    }
}
