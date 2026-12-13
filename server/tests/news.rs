//! The news tracker (#35) through both front doors: the GM reads and adds
//! news, players get nothing of it. All places and events are invented.

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use rusted_punk_server::model::{CampaignId, Role};
use rusted_punk_server::news::train::Station;
use rusted_punk_server::news::{store, Month, PlaceId};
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
    store::set_link(&conn, campaign, town, farm, 1).unwrap();
    let month: Month = "2001-03".parse().unwrap();
    store::create_event(&conn, campaign, town, month, SECRET_EVENT).unwrap();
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
