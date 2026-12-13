//! Loot (#38) through both front doors: the GM edits the list and rolls,
//! players get nothing of it. Items and place types are invented.

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use rusted_punk_server::loot::store;
use rusted_punk_server::model::{CampaignId, Role};
use rusted_punk_server::{db, repo, router, AppState};
use serde_json::{json, Value};
use tower::ServiceExt;

const SECRET_ITEM: &str = "LOOT-SECRET-ITEM";

struct Setup {
    gm: AppState,
    player: AppState,
    campaign: CampaignId,
    category: i64,
    item: i64,
}

fn setup() -> Setup {
    let conn = db::open_in_memory().unwrap();
    let campaign = repo::create_campaign(&conn, "Test").unwrap().id;
    let gm = repo::create_user(&conn, "gm").unwrap().id;
    let player = repo::create_user(&conn, "player").unwrap().id;
    repo::set_membership(&conn, gm, campaign, Role::Gm).unwrap();
    repo::set_membership(&conn, player, campaign, Role::Player).unwrap();
    let category = store::create_category(&conn, campaign, "Trinkets").unwrap();
    let item = store::add_item(&conn, campaign, category.id, SECRET_ITEM, 3).unwrap();
    let gm_state = AppState::new(conn, gm);
    Setup {
        player: gm_state.acting_as(player),
        gm: gm_state,
        campaign,
        category: category.id.0,
        item: item.id.0,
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
async fn players_get_nothing_of_the_loot_list() {
    let s = setup();
    let c = s.campaign.0;
    let k = s.category;
    for path in [
        format!("/api/campaigns/{c}/loot/categories"),
        format!("/api/campaigns/{c}/loot/place-types"),
        format!("/campaigns/{c}/loot"),
        format!("/campaigns/{c}/loot/categories/{k}"),
    ] {
        let (status, body) = get(&s.player, &path).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}");
        assert!(!body.contains(SECRET_ITEM), "{path}");
    }
    let (status, body) = json_request(
        &s.player,
        "POST",
        &format!("/api/campaigns/{c}/loot/roll"),
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(!body.to_string().contains(SECRET_ITEM));
    let (status, body) = form(
        &s.player,
        &format!("/campaigns/{c}/loot/roll"),
        "count=3",
        HERE,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(!body.contains(SECRET_ITEM));
    let (status, _) = json_request(
        &s.player,
        "PATCH",
        &format!("/api/campaigns/{c}/loot/items/{}", s.item),
        json!({ "weight": 9 }),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (_, page) = get(&s.player, &format!("/campaigns/{c}")).await;
    assert!(!page.contains("/loot"));
}

#[tokio::test]
async fn the_gm_edits_the_list_and_rolls_over_json() {
    let s = setup();
    let c = s.campaign.0;
    let api = |rest: &str| format!("/api/campaigns/{c}/loot/{rest}");

    let (status, books) = json_request(
        &s.gm,
        "POST",
        &api("categories"),
        json!({ "name": "Books" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let books = books["id"].as_i64().unwrap();
    let (status, _) = json_request(
        &s.gm,
        "POST",
        &api("categories"),
        json!({ "name": "books" }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, item) = json_request(
        &s.gm,
        "POST",
        &api(&format!("categories/{books}/items")),
        json!({ "text": "{1-50: torn, 51-100: mouldy} atlas" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(item["weight"], 1);

    let (status, library) = json_request(
        &s.gm,
        "POST",
        &api("place-types"),
        json!({
            "name": "Reading room",
            "weights": [{ "category": books, "weight": 7 }],
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{library}");
    let library = library["id"].as_i64().unwrap();

    let (status, rolled) = json_request(
        &s.gm,
        "POST",
        &api("roll"),
        json!({ "place_type": library, "count": 4 }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rolled}");
    assert_eq!(rolled["place_type_name"], "Reading room");
    let items = rolled["items"].as_array().unwrap();
    assert_eq!(items.len(), 4);
    for found in items {
        let text = found["text"].as_str().unwrap();
        assert!(text == "torn atlas" || text == "mouldy atlas", "{text}");
        assert_eq!(found["category_name"], "Books");
    }

    // Anywhere: both categories; the default count is 5.
    let (status, rolled) = json_request(&s.gm, "POST", &api("roll"), json!({})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(rolled["items"].as_array().unwrap().len(), 5);

    let (status, moved) = json_request(
        &s.gm,
        "PATCH",
        &api(&format!("items/{}", s.item)),
        json!({ "category": books, "weight": 2 }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(moved["category"], books);

    let (status, _) = json_request(
        &s.gm,
        "PATCH",
        &api(&format!("place-types/{library}")),
        json!({ "weights": [] }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = json_request(
        &s.gm,
        "POST",
        &api("roll"),
        json!({ "place_type": library }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, report) = json_request(&s.gm, "POST", &api("seed"), json!({})).await;
    assert_eq!(status, StatusCode::OK);
    assert!(report["added"].as_array().unwrap().len() >= 8);
    assert_eq!(report["skipped"], json!(["Books"]));
    let (_, types) = get(&s.gm, &api("place-types")).await;
    assert!(types.contains("Library"));

    let (status, _) = json_request(
        &s.gm,
        "DELETE",
        &api(&format!("categories/{books}")),
        json!(null),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn the_gm_uses_the_html_pages_and_other_sites_are_refused() {
    let s = setup();
    let c = s.campaign.0;
    let (status, page) = get(&s.gm, &format!("/campaigns/{c}")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains(&format!("/campaigns/{c}/loot")));

    let (status, _) = form(
        &s.gm,
        &format!("/campaigns/{c}/loot/place-types"),
        "name=Attic&description=boxes",
        "http://evil.example",
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = form(
        &s.gm,
        &format!("/campaigns/{c}/loot/place-types"),
        &format!("name=Attic&description=boxes&weight_{}=4", s.category),
        HERE,
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let (status, page) = get(&s.gm, &format!("/campaigns/{c}/loot")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        page.contains("Attic") && page.contains("Trinkets 100 %"),
        "{page}"
    );

    let (status, page) = form(
        &s.gm,
        &format!("/campaigns/{c}/loot/roll"),
        "place_type=&count=2",
        HERE,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(page.matches(SECRET_ITEM).count(), 2);

    let (status, _) = form(
        &s.gm,
        &format!("/campaigns/{c}/loot/items/{}", s.item),
        "text=brass+key&weight=0",
        HERE,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = form(
        &s.gm,
        &format!("/campaigns/{c}/loot/items/{}", s.item),
        &format!("text=brass+key&weight=2&category={}", s.category),
        HERE,
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let (_, page) = get(
        &s.gm,
        &format!("/campaigns/{c}/loot/categories/{}", s.category),
    )
    .await;
    assert!(page.contains("brass key"));

    let (status, _) = form(&s.gm, &format!("/campaigns/{c}/loot/seed"), "", HERE).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let (_, page) = get(&s.gm, &format!("/campaigns/{c}/loot")).await;
    assert!(page.contains("Workshop"));
}
