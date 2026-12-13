//! The news tracker (#35) through both front doors: the GM reads and adds
//! news, players get nothing of it. All places and events are invented.

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use rusted_punk_server::model::{CampaignId, Role};
use rusted_punk_server::news::train::Station;
use rusted_punk_server::news::{store, Link, Month, PlaceId};
use rusted_punk_server::{db, repo, router, AppState};
use serde_json::{json, Value};
use tower::ServiceExt;

const SECRET_EVENT: &str = "NEWS-SECRET-EVENT";

struct Setup {
    gm: AppState,
    player: AppState,
    campaign: CampaignId,
    town: PlaceId,
    farm: PlaceId,
}

fn setup() -> Setup {
    let conn = db::open_in_memory().unwrap();
    let campaign = repo::create_campaign(&conn, "Test").unwrap().id;
    let gm = repo::create_user(&conn, "gm").unwrap().id;
    let player = repo::create_user(&conn, "player").unwrap().id;
    repo::set_membership(&conn, gm, campaign, Role::Gm).unwrap();
    repo::set_membership(&conn, player, campaign, Role::Player).unwrap();
    let town = store::create_place(&conn, campaign, None, "Town", "Market")
        .unwrap()
        .id;
    let farm = store::create_place(&conn, campaign, Some(town), "Farm", "")
        .unwrap()
        .id;
    let port = store::create_place(&conn, campaign, None, "Port", "")
        .unwrap()
        .id;
    store::set_link(&conn, campaign, &Link::new(town, farm, 1)).unwrap();
    let month: Month = "2001-03".parse().unwrap();
    store::create_event(&conn, campaign, town, month, SECRET_EVENT, 5).unwrap();
    let station = |place, km| Station {
        place,
        km,
        stay_days: 2,
    };
    store::create_line(
        &conn,
        campaign,
        "Coast",
        100,
        &[station(town, 0), station(port, 1000)],
    )
    .unwrap();
    let gm_state = AppState::new(conn, gm);
    Setup {
        player: gm_state.acting_as(player),
        gm: gm_state,
        campaign,
        town,
        farm,
    }
}

async fn send(state: &AppState, request: Request<Body>) -> (StatusCode, String) {
    let response = router(state.clone()).oneshot(request).await.unwrap();
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

async fn get(state: &AppState, path: &str) -> (StatusCode, String) {
    send(state, Request::get(path).body(Body::empty()).unwrap()).await
}

async fn post_json(state: &AppState, path: &str, body: Value) -> (StatusCode, String) {
    let request = Request::post(path)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    send(state, request).await
}

#[tokio::test]
async fn the_gm_sees_who_knows_what() {
    let s = setup();
    let c = s.campaign.0;
    let (status, body) = get(&s.gm, &format!("/api/campaigns/{c}/news")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains(SECRET_EVENT));

    // The farm hears of it one month later.
    let farm = |month: &str| format!("/api/campaigns/{c}/news/places/{}?month={month}", s.farm);
    let (_, march) = get(&s.gm, &farm("2001-03")).await;
    let march: Value = serde_json::from_str(&march).unwrap();
    assert_eq!(march["known"], json!([]));
    let (_, april) = get(&s.gm, &farm("2001-04")).await;
    let april: Value = serde_json::from_str(&april).unwrap();
    assert_eq!(april["known"][0]["text"], SECRET_EVENT);
    assert_eq!(april["known"][0]["since"], "2001-04");
    assert_eq!(april["known"][0]["how"], "from Town");

    let (status, page) = get(
        &s.gm,
        &format!("/campaigns/{c}/news/places/{}?month=2001-04", s.farm),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains(SECRET_EVENT));
    let (status, overview) = get(&s.gm, &format!("/campaigns/{c}/news")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(overview.contains("Farm"));

    let (status, _) = get(&s.gm, &format!("/campaigns/{c}/news?month=April")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn agents_add_events_links_and_trains_through_the_api() {
    let s = setup();
    let c = s.campaign.0;
    let (status, body) = post_json(
        &s.gm,
        &format!("/api/campaigns/{c}/news/events"),
        json!({"place": s.farm.0, "month": "2001-05", "text": "Harvest fails"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let event: Value = serde_json::from_str(&body).unwrap();

    let (status, body) = get(
        &s.gm,
        &format!("/api/campaigns/{c}/news/events/{}/spread", event["id"]),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let spread: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(spread[1]["name"], "Town");
    assert_eq!(spread[1]["since"], "2001-06");

    let request = Request::put(format!("/api/campaigns/{c}/news/links"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({"a": s.town.0, "b": s.farm.0, "delay_months": 0}).to_string(),
        ))
        .unwrap();
    let (status, _) = send(&s.gm, request).await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = post_json(
        &s.gm,
        &format!("/api/campaigns/{c}/news/trains"),
        json!({"carrier": "Train 1", "line": "Coast", "from": "Town", "to": "Port",
               "arrive": "2001-03-20"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (_, body) = get(&s.gm, &format!("/api/campaigns/{c}/news")).await;
    let world: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(world["carriers"][0]["stops"][1]["arrive"], "2001-04-01");

    let (status, body) = post_json(
        &s.gm,
        &format!("/api/campaigns/{c}/news/events"),
        json!({"place": s.farm.0, "month": "2001-05", "text": " "}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.contains("empty"));

    let request = Request::delete(format!("/api/campaigns/{c}/news/events/{}", event["id"]))
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&s.gm, request).await.0, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn players_get_nothing_of_the_news_tracker() {
    let s = setup();
    let c = s.campaign.0;
    for path in [
        format!("/api/campaigns/{c}/news"),
        format!("/api/campaigns/{c}/news/lines"),
        format!("/api/campaigns/{c}/news/places/{}?month=2001-06", s.town),
        format!("/campaigns/{c}/news"),
        format!("/campaigns/{c}/news/places/{}?month=2001-06", s.town),
    ] {
        let (status, body) = get(&s.player, &path).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}");
        assert!(!body.contains(SECRET_EVENT), "{path}");
    }
    let (status, _) = post_json(
        &s.player,
        &format!("/api/campaigns/{c}/news/events"),
        json!({"place": s.town.0, "month": "2001-05", "text": "x"}),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (_, campaign_page) = get(&s.player, &format!("/campaigns/{c}")).await;
    assert!(!campaign_page.contains("News tracker"));
}

#[tokio::test]
async fn the_event_form_adds_and_refuses_other_sites() {
    let s = setup();
    let c = s.campaign.0;
    let form = |origin: Option<&str>| {
        let mut request = Request::post(format!("/campaigns/{c}/news/places/{}/events", s.town))
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header(header::HOST, "127.0.0.1:8047");
        if let Some(origin) = origin {
            request = request.header(header::ORIGIN, origin);
        }
        request
            .body(Body::from("month=2001-07&text=Fair+at+the+market"))
            .unwrap()
    };
    let (status, _) = send(&s.gm, form(Some("https://evil.example"))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(&s.gm, form(Some("http://127.0.0.1:8047"))).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let (_, body) = get(&s.gm, &format!("/api/campaigns/{c}/news")).await;
    assert_eq!(body.matches("Fair at the market").count(), 1);
}

async fn send_json(
    state: &AppState,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, String) {
    let request = Request::builder().method(method).uri(path);
    let request = match body {
        Some(body) => request
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string())),
        None => request.body(Body::empty()),
    };
    send(state, request.unwrap()).await
}

fn json_of(body: &str) -> Value {
    serde_json::from_str(body).unwrap_or_else(|_| panic!("not JSON: {body}"))
}

#[tokio::test]
async fn agents_enter_where_travellers_will_be_when() {
    let s = setup();
    let c = s.campaign.0;
    let news = format!("/api/campaigns/{c}/news");
    let (status, body) = send_json(
        &s.gm,
        "POST",
        &format!("{news}/travellers"),
        Some(json!({"name": "Expedition"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let expedition = json_of(&body)["id"].clone();

    // Town knows the secret from 2001-03; the expedition leaves Town in March
    // and reaches the farm in May.
    let stops = format!("{news}/travellers/{expedition}/stops");
    let (status, body) = send_json(
        &s.gm,
        "POST",
        &stops,
        Some(json!({"place": s.farm.0, "arrive": "2001-05-02"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let at_farm = json_of(&body);
    assert_eq!(at_farm["depart"], "2001-05-02");
    let (status, _) = send_json(
        &s.gm,
        "POST",
        &stops,
        Some(json!({"place": s.town.0, "arrive": "2001-03-25", "depart": "2001-03-28"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, body) = send_json(
        &s.gm,
        "POST",
        &stops,
        Some(json!({"place": s.town.0, "arrive": "2001-03-27", "depart": "2001-04-02"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.contains("somewhere else"), "{body}");

    let (_, body) = get(&s.gm, &format!("{news}/travellers/{expedition}")).await;
    let traveller = json_of(&body);
    assert_eq!(traveller["stops"][0]["place"], s.town.0);
    assert_eq!(traveller["stops"][1]["id"], at_farm["id"]);

    // Move the farm stop to June and rename the expedition.
    let stop = format!("{news}/stops/{}", at_farm["id"]);
    let (status, body) = send_json(
        &s.gm,
        "PUT",
        &stop,
        Some(json!({"place": s.farm.0, "arrive": "2001-06-01", "depart": "2001-06-04"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, _) = send_json(
        &s.gm,
        "PATCH",
        &format!("{news}/travellers/{expedition}"),
        Some(json!({"name": "Caravan North"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, body) = get(&s.gm, &format!("{news}/places/{}?month=2001-06", s.farm)).await;
    let farm = json_of(&body);
    assert_eq!(farm["carriers_here"][0]["name"], "Caravan North");
    assert_eq!(farm["carriers_here"][0]["brings"][0]["text"], SECRET_EVENT);

    let (status, _) = send_json(&s.gm, "DELETE", &stop, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = send_json(&s.gm, "DELETE", &stop, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send_json(
        &s.gm,
        "DELETE",
        &format!("{news}/travellers/{expedition}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, body) = get(&s.gm, &format!("{news}/travellers")).await;
    assert_eq!(json_of(&body), json!([]));
}

#[tokio::test]
async fn the_traveller_forms_add_edit_and_delete_stops() {
    let s = setup();
    let c = s.campaign.0;
    let form = |path: String, body: &str, origin: &str| {
        Request::post(path)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header(header::HOST, "127.0.0.1:8047")
            .header(header::ORIGIN, origin)
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let here = "http://127.0.0.1:8047";
    let created = format!("/campaigns/{c}/news/travellers");
    let (status, _) = send(
        &s.gm,
        form(created.clone(), "name=Train+2", "https://evil.example"),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let response = router(s.gm.clone())
        .oneshot(form(created, "name=Train+2", here))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    let page = response.headers()[header::LOCATION]
        .to_str()
        .unwrap()
        .to_string();

    let add = format!("{page}/stops");
    let body = format!("place={}&arrive=2001-03-20&depart=2001-03-30", s.town);
    assert_eq!(
        send(&s.gm, form(add.clone(), &body, here)).await.0,
        StatusCode::SEE_OTHER
    );
    let body = format!("place={}&arrive=2001-04-10&depart=", s.farm);
    assert_eq!(
        send(&s.gm, form(add.clone(), &body, here)).await.0,
        StatusCode::SEE_OTHER
    );
    let (status, body) = send(&s.gm, form(add, "place=&arrive=2001-05-01", here)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.contains("choose a place"));

    let (status, html) = get(&s.gm, &page).await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains("Train 2"));
    assert!(html.contains("2001-04-10"));
    assert!(html.contains("· Farm"));

    let (_, body) = get(&s.gm, &format!("/api/campaigns/{c}/news/travellers")).await;
    let stops = json_of(&body)[0]["stops"].clone();
    let farm_stop = &stops[1]["id"];
    let edit = format!("/campaigns/{c}/news/stops/{farm_stop}");
    let body = format!("place={}&arrive=2001-04-12&depart=2001-04-15", s.farm);
    assert_eq!(
        send(&s.gm, form(edit.clone(), &body, here)).await.0,
        StatusCode::SEE_OTHER
    );
    let (_, html) = get(&s.gm, &page).await;
    assert!(html.contains("2001-04-15") && !html.contains("2001-04-10"));

    let (status, _) = send(&s.gm, form(format!("{edit}/delete"), "", here)).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let (_, body) = get(&s.gm, &format!("/api/campaigns/{c}/news/travellers")).await;
    assert_eq!(json_of(&body)[0]["stops"].as_array().unwrap().len(), 1);

    let (status, _) = send(&s.gm, form(format!("{page}/delete"), "", here)).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let (_, overview) = get(&s.gm, &format!("/campaigns/{c}/news")).await;
    assert!(!overview.contains("Train 2"));
}

#[tokio::test]
async fn players_get_no_travellers() {
    let s = setup();
    let c = s.campaign.0;
    let news = format!("/api/campaigns/{c}/news");
    let (_, body) = send_json(
        &s.gm,
        "POST",
        &format!("{news}/travellers"),
        Some(json!({"name": "Secret convoy"})),
    )
    .await;
    let id = json_of(&body)["id"].clone();
    let (_, body) = send_json(
        &s.gm,
        "POST",
        &format!("{news}/travellers/{id}/stops"),
        Some(json!({"place": s.town.0, "arrive": "2001-03-01"})),
    )
    .await;
    let stop = json_of(&body)["id"].clone();

    for path in [
        format!("{news}/travellers"),
        format!("{news}/travellers/{id}"),
        format!("/campaigns/{c}/news/travellers/{id}"),
    ] {
        let (status, body) = get(&s.player, &path).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}");
        assert!(!body.contains("Secret convoy"), "{path}");
    }
    let stop_body = json!({"place": s.town.0, "arrive": "2001-09-01"});
    for (method, path, body) in [
        (
            "POST",
            format!("{news}/travellers"),
            Some(json!({"name": "X"})),
        ),
        (
            "PATCH",
            format!("{news}/travellers/{id}"),
            Some(json!({"name": "X"})),
        ),
        ("DELETE", format!("{news}/travellers/{id}"), None),
        (
            "POST",
            format!("{news}/travellers/{id}/stops"),
            Some(stop_body.clone()),
        ),
        ("PUT", format!("{news}/stops/{stop}"), Some(stop_body)),
        ("DELETE", format!("{news}/stops/{stop}"), None),
    ] {
        let (status, _) = send_json(&s.player, method, &path, body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {path}");
    }
    let (_, body) = get(&s.gm, &format!("{news}/travellers")).await;
    assert_eq!(json_of(&body)[0]["stops"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn agents_edit_places_and_connections_through_the_api() {
    let s = setup();
    let c = s.campaign.0;
    let news = format!("/api/campaigns/{c}/news");
    let (status, body) = send_json(
        &s.gm,
        "POST",
        &format!("{news}/places"),
        Some(json!({"name": "Mill", "parent": s.town.0, "attributes": "grain"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let mill = json_of(&body)["id"].clone();
    let (status, body) = send_json(
        &s.gm,
        "POST",
        &format!("{news}/places"),
        Some(json!({"name": "Quarry"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let quarry = json_of(&body)["id"].clone();

    // Rename the mill and move it to the top; the attributes stay.
    let (status, body) = send_json(
        &s.gm,
        "PATCH",
        &format!("{news}/places/{mill}"),
        Some(json!({"name": "Old mill", "parent": null})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let place = json_of(&body);
    assert_eq!(place["parent"], Value::Null);
    assert_eq!(place["attributes"], "grain");
    let (status, _) = send_json(
        &s.gm,
        "PATCH",
        &format!("{news}/places/{}", s.town),
        Some(json!({"parent": s.farm.0})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // A road from the quarry to the town, with its distance.
    let (status, body) = send_json(
        &s.gm,
        "PUT",
        &format!("{news}/links"),
        Some(json!({"a": quarry, "b": s.town.0, "delay_months": 1, "km": 80, "travel_days": 3})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, body) = get(&s.gm, &news).await;
    let world = json_of(&body);
    let road = world["links"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["km"] == 80)
        .cloned()
        .expect("the road");
    assert_eq!(road["travel_days"], 3);
    // The quarry hears of the town's secret a month later.
    let (_, body) = get(&s.gm, &format!("{news}/places/{quarry}?month=2001-04")).await;
    assert_eq!(json_of(&body)["known"][0]["text"], SECRET_EVENT);

    let (status, _) = send_json(
        &s.gm,
        "DELETE",
        &format!("{news}/links/{}/{quarry}", s.town),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, body) = get(&s.gm, &format!("{news}/places/{quarry}?month=2001-12")).await;
    assert_eq!(json_of(&body)["known"], json!([]));

    // The town still has the farm as a sub-area.
    let (status, body) =
        send_json(&s.gm, "DELETE", &format!("{news}/places/{}", s.town), None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.contains("sub-areas"), "{body}");
    let (status, _) = send_json(&s.gm, "DELETE", &format!("{news}/places/{mill}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = get(&s.gm, &format!("{news}/places/{mill}?month=2001-01")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_place_forms_edit_places_and_connections() {
    let s = setup();
    let c = s.campaign.0;
    let here = "http://127.0.0.1:8047";
    let form = |path: String, body: String, origin: &str| {
        Request::post(path)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header(header::HOST, "127.0.0.1:8047")
            .header(header::ORIGIN, origin)
            .body(Body::from(body))
            .unwrap()
    };
    let places = format!("/campaigns/{c}/news/places");
    let body = "name=Quarry&parent=&attributes=stone".to_string();
    let (status, _) = send(
        &s.gm,
        form(places.clone(), body.clone(), "https://evil.example"),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let response = router(s.gm.clone())
        .oneshot(form(places.clone(), body, here))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    let quarry_page = response.headers()[header::LOCATION]
        .to_str()
        .unwrap()
        .to_string();
    let quarry: i64 = quarry_page.rsplit('/').next().unwrap().parse().unwrap();

    // Connect it to the town, then change the distance.
    let connections = format!("{quarry_page}/connections");
    let connect = |body: String| form(connections.clone(), body, here);
    let (status, _) = send(
        &s.gm,
        connect(format!(
            "other={}&delay_months=1&km=80&travel_days=",
            s.town
        )),
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let (status, body) = send(
        &s.gm,
        connect(format!("other={}&delay_months=1&km=far", s.town)),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.contains("whole number"));
    let (status, _) = send(
        &s.gm,
        connect(format!(
            "other={}&delay_months=2&km=85&travel_days=3",
            s.town
        )),
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let (status, html) = get(&s.gm, &quarry_page).await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains("value=\"85\"") && html.contains("stone"));
    let (_, overview) = get(&s.gm, &format!("/campaigns/{c}/news")).await;
    assert!(overview.contains("Quarry") && overview.contains("Add a place"));

    // Rename it, make it a sub-area of the town, then remove the road.
    let body = format!("name=Stone+pit&parent={}&attributes=stone", s.town);
    let (status, _) = send(&s.gm, form(quarry_page.clone(), body, here)).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let (_, body) = get(&s.gm, &format!("/api/campaigns/{c}/news")).await;
    let world = json_of(&body);
    let pit = world["places"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == quarry)
        .cloned()
        .unwrap();
    assert_eq!(
        (pit["name"].clone(), pit["parent"].clone()),
        (json!("Stone pit"), json!(s.town.0))
    );
    let delete_road = format!("{connections}/{}/delete", s.town);
    let (status, _) = send(&s.gm, form(delete_road, String::new(), here)).await;
    assert_eq!(status, StatusCode::SEE_OTHER);

    // The town has sub-areas and cannot be deleted; the stone pit can.
    let (status, page) = get(&s.gm, &format!("{places}/{}", s.town)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("delete or move its sub-areas first"));
    let delete_town = format!("{places}/{}/delete", s.town);
    let (status, _) = send(&s.gm, form(delete_town, String::new(), here)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(
        &s.gm,
        form(format!("{quarry_page}/delete"), String::new(), here),
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let (_, overview) = get(&s.gm, &format!("/campaigns/{c}/news")).await;
    assert!(!overview.contains("Stone pit"));
}

#[tokio::test]
async fn players_cannot_touch_places_or_connections() {
    let s = setup();
    let c = s.campaign.0;
    let news = format!("/api/campaigns/{c}/news");
    let town = s.town.0;
    let farm = s.farm.0;
    for (method, path, body) in [
        ("POST", format!("{news}/places"), Some(json!({"name": "X"}))),
        (
            "PATCH",
            format!("{news}/places/{town}"),
            Some(json!({"name": "X"})),
        ),
        ("DELETE", format!("{news}/places/{farm}"), None),
        (
            "PUT",
            format!("{news}/links"),
            Some(json!({"a": town, "b": farm, "km": 1})),
        ),
        ("DELETE", format!("{news}/links/{town}/{farm}"), None),
    ] {
        let (status, _) = send_json(&s.player, method, &path, body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {path}");
    }
    let here = "http://127.0.0.1:8047";
    for (path, body) in [
        (format!("/campaigns/{c}/news/places"), "name=X".to_string()),
        (
            format!("/campaigns/{c}/news/places/{town}"),
            "name=X".to_string(),
        ),
        (
            format!("/campaigns/{c}/news/places/{farm}/delete"),
            String::new(),
        ),
        (
            format!("/campaigns/{c}/news/places/{town}/connections"),
            format!("other={farm}&delay_months=3"),
        ),
        (
            format!("/campaigns/{c}/news/places/{town}/connections/{farm}/delete"),
            String::new(),
        ),
    ] {
        let request = Request::post(&path)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header(header::HOST, "127.0.0.1:8047")
            .header(header::ORIGIN, here)
            .body(Body::from(body))
            .unwrap();
        let (status, _) = send(&s.player, request).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}");
    }
    let (_, body) = get(&s.gm, &news).await;
    let world = json_of(&body);
    assert_eq!(world["places"].as_array().unwrap().len(), 3);
    assert_eq!(world["places"][0]["name"], "Town");
    assert_eq!(world["links"][0]["delay_months"], 1);
}

#[tokio::test]
async fn the_gm_sets_how_far_news_travel() {
    let s = setup();
    let c = s.campaign.0;
    let news = format!("/api/campaigns/{c}/news");
    let (status, body) = post_json(
        &s.gm,
        &format!("{news}/events"),
        json!({"place": s.town.0, "month": "2001-04", "text": "Snowed in", "newsworthiness": 0}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let event = json_of(&body);
    assert_eq!(event["newsworthiness"], 0);
    let id = event["id"].as_i64().unwrap();
    // Town and farm are city and quarter: no hop, so the farm hears it.
    let (_, body) = get(&s.gm, &format!("{news}/events/{id}/spread")).await;
    let spread = json_of(&body);
    assert_eq!(spread.as_array().unwrap().len(), 2);
    assert_eq!(spread[1]["left"], 0);

    let (status, body) = send_json(
        &s.gm,
        "PATCH",
        &format!("{news}/events/{id}"),
        Some(json!({"newsworthiness": 4})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json_of(&body)["newsworthiness"], 4);
    let (status, _) = send_json(
        &s.player,
        "PATCH",
        &format!("{news}/events/{id}"),
        Some(json!({"newsworthiness": 9})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // The form on the place page, and the newsworthiness in the views.
    let form = |path: String, body: &str| {
        Request::post(path)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header(header::HOST, "127.0.0.1:8047")
            .header(header::ORIGIN, "http://127.0.0.1:8047")
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let path = format!("/campaigns/{c}/news/events/{id}");
    let (status, _) = send(&s.player, form(path.clone(), "newsworthiness=1")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(&s.gm, form(path.clone(), "newsworthiness=-1")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(&s.gm, form(path, "newsworthiness=2&month=2001-06")).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let (_, page) = get(
        &s.gm,
        &format!("/campaigns/{c}/news/places/{}?month=2001-06", s.farm),
    )
    .await;
    assert!(page.contains("Snowed in"));
    assert!(page.contains("2 of 2"), "{page}");
    let (_, page) = get(
        &s.gm,
        &format!("/campaigns/{c}/news/places/{}?month=2001-06", s.town),
    )
    .await;
    assert!(page.contains(&format!("action=\"/campaigns/{c}/news/events/{id}\"")));
}

#[tokio::test]
async fn the_news_page_shows_the_line_and_adds_a_train_run() {
    let s = setup();
    let c = s.campaign.0;
    let (_, body) = get(&s.gm, &format!("/api/campaigns/{c}/news/lines")).await;
    let line = json_of(&body)[0].clone();
    let port = line["stations"][1]["place"].clone();
    let (status, html) = get(&s.gm, &format!("/campaigns/{c}/news")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains("<h2>Coast</h2>"));
    assert!(html.contains("Add a train run"));
    assert!(html.contains("<td>1000</td>"));

    let form = |body: String| {
        let request = Request::post(format!("/campaigns/{c}/news/lines/{}/runs", line["id"]))
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header(header::HOST, "127.0.0.1:8047")
            .header(header::ORIGIN, "http://127.0.0.1:8047")
            .body(Body::from(body))
            .unwrap();
        request
    };
    let run = format!(
        "carrier=Train+3&from={}&to={port}&arrive=2001-03-01",
        s.town
    );
    assert_eq!(
        send(&s.player, form(run.clone())).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(send(&s.gm, form(run)).await.0, StatusCode::SEE_OTHER);
    let (_, body) = get(&s.gm, &format!("/api/campaigns/{c}/news/travellers")).await;
    let train = json_of(&body)[0].clone();
    assert_eq!(train["name"], "Train 3");
    let stops = train["stops"].as_array().unwrap();
    assert_eq!(stops.len(), 2);
    // Two days at the town, then 1000 km at 100 km a day.
    assert_eq!(stops[1]["arrive"], "2001-03-13");

    let off_line = format!(
        "carrier=Train+3&from={}&to={port}&arrive=2001-06-01",
        s.farm
    );
    let (status, body) = send(&s.gm, form(off_line)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.contains("not a station"));
    let missing = "carrier=Train+3&from=&to=&arrive=2001-06-01".to_string();
    assert_eq!(send(&s.gm, form(missing)).await.0, StatusCode::BAD_REQUEST);
}
