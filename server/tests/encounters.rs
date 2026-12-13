//! Random encounters (#37) through both front doors: the GM edits and rolls
//! tables, players get nothing of them. Tables and places are invented.

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use rusted_punk_server::encounters::store;
use rusted_punk_server::model::{CampaignId, ObjectKind, Role};
use rusted_punk_server::news::{store as news_store, Month};
use rusted_punk_server::{db, repo, router, AppState};
use serde_json::{json, Value};
use tower::ServiceExt;

const SECRET_ENTRY: &str = "ENCOUNTER-SECRET-ENTRY";

struct Setup {
    gm: AppState,
    player: AppState,
    campaign: CampaignId,
    table: i64,
    place: i64,
}

fn setup() -> Setup {
    let conn = db::open_in_memory().unwrap();
    let campaign = repo::create_campaign(&conn, "Test").unwrap().id;
    let gm = repo::create_user(&conn, "gm").unwrap().id;
    let player = repo::create_user(&conn, "player").unwrap().id;
    repo::set_membership(&conn, gm, campaign, Role::Gm).unwrap();
    repo::set_membership(&conn, player, campaign, Role::Player).unwrap();
    let table = store::create_table(&conn, campaign, "Road", "by day").unwrap();
    store::add_entry(&conn, campaign, table.id, SECRET_ENTRY, 3).unwrap();
    let place = news_store::create_place(&conn, campaign, None, "Saltmarsh", "")
        .unwrap()
        .id;
    let month: Month = "2001-03".parse().unwrap();
    news_store::create_event(&conn, campaign, place, month, "Well ran dry", 5).unwrap();
    let gm_state = AppState::new(conn, gm);
    Setup {
        player: gm_state.acting_as(player),
        gm: gm_state,
        campaign,
        table: table.id.0,
        place: place.0,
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

async fn json_request(
    state: &AppState,
    method: &str,
    path: &str,
    body: Value,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let (status, body) = send(state, request).await;
    (status, serde_json::from_str(&body).unwrap_or(Value::Null))
}

async fn form(state: &AppState, path: &str, body: &str, origin: &str) -> (StatusCode, String) {
    let request = Request::post(path)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(header::HOST, "127.0.0.1:8047")
        .header(header::ORIGIN, origin)
        .body(Body::from(body.to_string()))
        .unwrap();
    send(state, request).await
}

const HERE: &str = "http://127.0.0.1:8047";

#[tokio::test]
async fn players_get_nothing_of_the_encounter_tables() {
    let s = setup();
    let c = s.campaign.0;
    let t = s.table;
    for path in [
        format!("/api/campaigns/{c}/encounters/tables"),
        format!("/api/campaigns/{c}/encounters/tables/{t}"),
        format!("/campaigns/{c}/encounters"),
        format!("/campaigns/{c}/encounters/tables/{t}"),
    ] {
        let (status, body) = get(&s.player, &path).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}");
        assert!(!body.contains(SECRET_ENTRY), "{path}");
    }
    let (status, body) = json_request(
        &s.player,
        "POST",
        &format!("/api/campaigns/{c}/encounters/roll"),
        json!({ "table": t }),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(!body.to_string().contains(SECRET_ENTRY));
    let (status, body) = form(
        &s.player,
        &format!("/campaigns/{c}/encounters/roll"),
        &format!("table={t}"),
        HERE,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(!body.contains(SECRET_ENTRY));
    let (status, _) = json_request(
        &s.player,
        "POST",
        &format!("/api/campaigns/{c}/encounters/seed"),
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (_, page) = get(&s.player, &format!("/campaigns/{c}")).await;
    assert!(!page.contains("/encounters"));
}

#[tokio::test]
async fn the_gm_edits_and_rolls_tables_over_json() {
    let s = setup();
    let c = s.campaign.0;
    let api = |rest: &str| format!("/api/campaigns/{c}/encounters/{rest}");

    let (status, created) = json_request(
        &s.gm,
        "POST",
        &api("tables"),
        json!({ "name": "Crew", "description": "names" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let crew = created["id"].as_i64().unwrap();
    let (status, _) = json_request(&s.gm, "POST", &api("tables"), json!({ "name": "crew" })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, entry) = json_request(
        &s.gm,
        "POST",
        &api(&format!("tables/{crew}/entries")),
        json!({ "text": "Rust Crows" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(entry["weight"], 1);
    let (status, _) = json_request(
        &s.gm,
        "POST",
        &api(&format!("tables/{}/entries", s.table)),
        json!({ "text": "the {Crew} block the road", "weight": 2 }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, changed) = json_request(
        &s.gm,
        "PATCH",
        &api(&format!("entries/{}", entry["id"])),
        json!({ "weight": 4 }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(changed["text"], "Rust Crows");
    assert_eq!(changed["weight"], 4);

    let (status, rolled) = json_request(
        &s.gm,
        "POST",
        &api("roll"),
        json!({
            "table": s.table,
            "nsc": { "name": "{Crew} scout", "role": "Nomad" },
            "place": s.place,
            "month": "2001-04",
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rolled}");
    assert_eq!(rolled["total"], 5);
    let text = rolled["text"].as_str().unwrap();
    assert!(
        text == SECRET_ENTRY || text == "the Rust Crows block the road",
        "{text}"
    );
    assert_eq!(rolled["nsc"]["name"], "Rust Crows scout");
    assert_eq!(rolled["news"]["known"][0]["text"], "Well ran dry");
    let nsc = rolled["nsc"]["id"].as_str().unwrap();
    let (status, object) = get(&s.gm, &format!("/api/campaigns/{c}/objects/{nsc}")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(object.contains("Rust Crows scout"));
    // The NSC is the GM's: the player does not even learn that it exists.
    let (status, _) = get(&s.player, &format!("/api/campaigns/{c}/objects/{nsc}")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, list) = get(
        &s.player,
        &format!(
            "/api/campaigns/{c}/objects?kind={}",
            ObjectKind::Nsc.as_str()
        ),
    )
    .await;
    assert_eq!(list, "[]");

    let (status, _) =
        json_request(&s.gm, "DELETE", &api(&format!("tables/{crew}")), json!({})).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = get(&s.gm, &api(&format!("tables/{crew}"))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_starter_tables_load_once_over_json() {
    let s = setup();
    let c = s.campaign.0;
    let seed = format!("/api/campaigns/{c}/encounters/seed");
    let request = Request::post(&seed).body(Body::empty()).unwrap();
    let (status, body) = send(&s.gm, request).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let report: Value = serde_json::from_str(&body).unwrap();
    assert!(!report["added"].as_array().unwrap().is_empty());
    let (_, again) = json_request(&s.gm, "POST", &seed, json!({})).await;
    assert_eq!(again["added"], json!([]));

    let own = "[[tables]]\nname = \"Road\"\nentries = [{ text = \"theirs\" }]";
    let (status, report) = json_request(&s.gm, "POST", &seed, json!({ "toml": own })).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(report["skipped"], json!(["Road"]));
    let (status, _) = json_request(&s.gm, "POST", &seed, json!({ "toml": "tables = 1" })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn the_gm_edits_and_rolls_tables_with_forms() {
    let s = setup();
    let c = s.campaign.0;
    let t = s.table;

    let (status, page) = get(&s.gm, &format!("/campaigns/{c}")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains(&format!("/campaigns/{c}/encounters")));
    let (status, page) = get(&s.gm, &format!("/campaigns/{c}/encounters")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("Road"));

    let (status, _) = form(
        &s.gm,
        &format!("/campaigns/{c}/encounters/tables/{t}/entries"),
        "text=Dust+storm&weight=2",
        HERE,
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let (status, _) = form(
        &s.gm,
        &format!("/campaigns/{c}/encounters/tables/{t}/entries"),
        "text=Nothing&weight=0",
        HERE,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = form(
        &s.gm,
        &format!("/campaigns/{c}/encounters/tables/{t}/entries"),
        "text=Raiders&weight=1",
        "http://elsewhere.example",
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, page) = get(&s.gm, &format!("/campaigns/{c}/encounters/tables/{t}")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains(SECRET_ENTRY));
    assert!(page.contains("Dust storm"));
    assert!(page.contains("1–3"));
    assert!(page.contains("4–5"));
    assert!(page.contains("60.0 %"));

    let (status, page) = form(
        &s.gm,
        &format!("/campaigns/{c}/encounters/roll"),
        &format!(
            "table={t}&nsc=on&name=Mara&role=Fixer&place={}&month=2001-05",
            s.place
        ),
        HERE,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert!(page.contains(SECRET_ENTRY) || page.contains("Dust storm"));
    assert!(page.contains("Mara"));
    assert!(page.contains("Well ran dry"));

    let (status, _) = form(
        &s.gm,
        &format!("/campaigns/{c}/encounters/tables/{t}"),
        "name=Road+by+day&description=wasteland",
        HERE,
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let (status, _) = form(
        &s.gm,
        &format!("/campaigns/{c}/encounters/tables/{t}/delete"),
        "",
        HERE,
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let (status, _) = get(&s.gm, &format!("/campaigns/{c}/encounters/tables/{t}")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _) = form(&s.gm, &format!("/campaigns/{c}/encounters/seed"), "", HERE).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let (_, page) = get(&s.gm, &format!("/campaigns/{c}/encounters")).await;
    assert!(page.contains("Names"));
}
