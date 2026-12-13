//! Both front doors (JSON API and HTML pages) as the GM, the owner of a
//! character, another player and a non-member. The core promise of #47:
//! secrets never reach a player, through either door, and a hidden object
//! looks exactly like one that does not exist.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use rusted_punk::{Advantage, AdvantageKind, Attribute, Character, ConstructorAttributes, Skill};
use rusted_punk_server::model::{
    CampaignId, FactPath, NewObject, ObjectId, ObjectKind, Role, UserId, Visibility,
};
use rusted_punk_server::{db, repo, router, AppState};
use tower::ServiceExt;

const GM_NOTE: &str = "GM-NOTE-SECRET";
const HIDDEN_ADVANTAGE: &str = "HIDDEN-ADVANTAGE-SECRET";
const SHEET_SKILL: &str = "SHEET-ONLY-SKILL";
const APPEARANCE: &str = "Dusty coat, one glass eye";
const GM_ONLY_NSC: &str = "GM-ONLY-NSC-NAME";
const PRIVATE_PC: &str = "PRIVATE-PC-NAME";

/// Everything a player must never see, in any response.
const PLAYER_SECRETS: [&str; 3] = [GM_NOTE, HIDDEN_ADVANTAGE, GM_ONLY_NSC];

struct World {
    state: AppState,
    campaign: CampaignId,
    gm: UserId,
    owner: UserId,
    other: UserId,
    outsider: UserId,
    rex: ObjectId,
    gm_only_nsc: ObjectId,
    private_pc: ObjectId,
}

fn character(name: &str) -> Character {
    Character::new(
        name.to_string(),
        "Nomad".to_string(),
        27,
        ConstructorAttributes {
            att: 4,
            mov: 7,
            coo: 6,
            emp: 5,
            luck: 6,
            int: 5,
            body: 8,
            refl: 7,
            tec: 6,
        },
    )
}

fn world() -> World {
    let conn = db::open_in_memory().unwrap();
    let campaign = repo::create_campaign(&conn, "Desaster").unwrap().id;
    let user = |name: &str, role: Option<Role>| {
        let id = repo::create_user(&conn, name).unwrap().id;
        if let Some(role) = role {
            repo::set_membership(&conn, id, campaign, role).unwrap();
        }
        id
    };
    let gm = user("gm", Some(Role::Gm));
    let owner = user("owner", Some(Role::Player));
    let other = user("other", Some(Role::Player));
    let outsider = user("outsider", None);

    // Rex: the owner's character, visible to the group, with a hidden
    // advantage (the last one, index 1) and GM notes.
    let mut rex = character("Rex");
    rex.appearance = APPEARANCE.to_string();
    rex.skills.push(Skill::new(
        SHEET_SKILL.to_string(),
        Attribute::Reflexes,
        4,
        1,
    ));
    for name in ["Tough", HIDDEN_ADVANTAGE] {
        rex.advantages.push(Advantage::new(
            name.to_string(),
            AdvantageKind::Advantage,
            1,
            String::new(),
        ));
    }
    let mut new = NewObject::from_character(
        campaign,
        ObjectKind::Character,
        owner,
        Visibility::Group,
        &rex,
    )
    .unwrap();
    new.gm_notes = GM_NOTE.to_string();
    new.hidden_facts = [FactPath::new("/advantages/1").unwrap()].into();
    let rex = repo::create_object(&conn, &new).unwrap().id;

    let add = |kind, owner, visibility, name: &str| {
        let new =
            NewObject::from_character(campaign, kind, owner, visibility, &character(name)).unwrap();
        repo::create_object(&conn, &new).unwrap().id
    };
    let gm_only_nsc = add(ObjectKind::Nsc, gm, Visibility::GmOnly, GM_ONLY_NSC);
    let private_pc = add(
        ObjectKind::Character,
        owner,
        Visibility::OwnerAndGm,
        PRIVATE_PC,
    );

    World {
        state: AppState::new(conn, gm),
        campaign,
        gm,
        owner,
        other,
        outsider,
        rex,
        gm_only_nsc,
        private_pc,
    }
}

async fn get(state: &AppState, path: &str) -> (StatusCode, String) {
    let request = Request::get(path).body(Body::empty()).unwrap();
    let response = router(state.clone()).oneshot(request).await.unwrap();
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

impl World {
    fn as_user(&self, user: UserId) -> AppState {
        self.state.acting_as(user)
    }

    /// The same resource through both doors.
    fn paths(&self, rest: &str) -> [String; 2] {
        let c = self.campaign.0;
        [
            format!("/api/campaigns/{c}{rest}"),
            format!("/campaigns/{c}{rest}"),
        ]
    }

    fn object_paths(&self, id: ObjectId) -> [String; 2] {
        self.paths(&format!("/objects/{id}"))
    }

    fn list_paths(&self) -> [String; 2] {
        let c = self.campaign.0;
        [
            format!("/api/campaigns/{c}/objects"),
            format!("/campaigns/{c}"),
        ]
    }
}

fn assert_no_secrets(body: &str, path: &str) {
    for secret in PLAYER_SECRETS {
        assert!(!body.contains(secret), "{path} leaks {secret}: {body}");
    }
}

#[tokio::test]
async fn the_gm_sees_everything_through_both_doors() {
    let world = world();
    let gm = world.as_user(world.gm);

    for path in world.list_paths() {
        let (status, body) = get(&gm, &path).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        for name in ["Rex", GM_ONLY_NSC, PRIVATE_PC] {
            assert!(body.contains(name), "{path} misses {name}");
        }
    }
    for path in world.object_paths(world.rex) {
        let (status, body) = get(&gm, &path).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        // The fixtures really hold the secrets the other tests look for.
        for text in [GM_NOTE, HIDDEN_ADVANTAGE, SHEET_SKILL, APPEARANCE] {
            assert!(body.contains(text), "{path} misses {text}");
        }
    }
}

#[tokio::test]
async fn the_owner_gets_the_sheet_without_secrets() {
    let world = world();
    let owner = world.as_user(world.owner);

    for path in world.object_paths(world.rex) {
        let (status, body) = get(&owner, &path).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert!(body.contains(SHEET_SKILL), "{path}");
        assert!(body.contains("Tough"), "{path}");
        assert_no_secrets(&body, &path);
        assert!(!body.contains("gm_notes"), "{path}");
        assert!(!body.contains("hidden"), "{path}");
    }
    for path in world.list_paths() {
        let (_, body) = get(&owner, &path).await;
        assert!(body.contains("Rex") && body.contains(PRIVATE_PC), "{path}");
        assert_no_secrets(&body, &path);
    }
}

#[tokio::test]
async fn other_players_see_name_and_appearance_only() {
    let world = world();
    let other = world.as_user(world.other);

    let [api, html] = world.object_paths(world.rex);
    let (status, body) = get(&other, &api).await;
    assert_eq!(status, StatusCode::OK);
    let json: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        json,
        serde_json::json!({
            "id": world.rex,
            "kind": "character",
            "name": "Rex",
            "appearance": APPEARANCE,
        })
    );

    let (status, body) = get(&other, &html).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("Rex") && body.contains(APPEARANCE));
    assert!(!body.contains(SHEET_SKILL) && !body.contains("Tough"));
    assert_no_secrets(&body, &html);

    for path in world.list_paths() {
        let (_, body) = get(&other, &path).await;
        assert!(body.contains("Rex"), "{path}");
        assert!(!body.contains(PRIVATE_PC), "{path}");
        assert_no_secrets(&body, &path);
    }
}

/// A player asking for a hidden object gets the very same answer as for an id
/// that never existed, through both doors.
#[tokio::test]
async fn hidden_objects_look_like_missing_ones() {
    let world = world();
    let missing = ObjectId::new_random();
    let cases = [
        (world.owner, world.gm_only_nsc),
        (world.other, world.gm_only_nsc),
        (world.other, world.private_pc),
    ];
    for (user, hidden) in cases {
        let state = world.as_user(user);
        let doors = world.object_paths(hidden).into_iter();
        for (hidden_path, missing_path) in doors.zip(world.object_paths(missing)) {
            let hidden_answer = get(&state, &hidden_path).await;
            assert_eq!(hidden_answer.0, StatusCode::NOT_FOUND, "{hidden_path}");
            assert_eq!(hidden_answer, get(&state, &missing_path).await);
            assert_no_secrets(&hidden_answer.1, &hidden_path);
        }
    }
}

#[tokio::test]
async fn non_members_find_no_campaign() {
    let world = world();
    let outsider = world.as_user(world.outsider);
    for path in world
        .list_paths()
        .into_iter()
        .chain(world.object_paths(world.rex))
    {
        let (status, body) = get(&outsider, &path).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
        assert!(!body.contains("Rex"), "{path}");
    }
    let (_, body) = get(&outsider, "/api/campaigns").await;
    assert_eq!(body, "[]");
}

#[tokio::test]
async fn kind_filter_and_campaign_list_in_the_api() {
    let world = world();
    let gm = world.as_user(world.gm);

    let (status, body) = get(&gm, "/api/campaigns").await;
    assert_eq!(status, StatusCode::OK);
    let json: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        json,
        serde_json::json!([{ "id": world.campaign, "name": "Desaster", "role": "gm" }])
    );

    let c = world.campaign.0;
    let (_, body) = get(&gm, &format!("/api/campaigns/{c}/objects?kind=nsc")).await;
    let json: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        json,
        serde_json::json!([{ "id": world.gm_only_nsc, "kind": "nsc", "name": GM_ONLY_NSC }])
    );
}

#[tokio::test]
async fn home_goes_straight_to_the_only_campaign() {
    let world = world();
    let request = Request::get("/").body(Body::empty()).unwrap();
    let response = router(world.as_user(world.owner))
        .oneshot(request)
        .await
        .unwrap();
    assert!(response.status().is_redirection());
    assert_eq!(
        response.headers()["location"],
        format!("/campaigns/{}", world.campaign.0)
    );
}

#[tokio::test]
async fn html_escapes_object_data() {
    let world = world();
    let gm = world.as_user(world.gm);
    let c = world.campaign;
    let id = gm
        .with_db(|conn| {
            let new = NewObject::from_character(
                c,
                ObjectKind::Nsc,
                world.gm,
                Visibility::Group,
                &character("<script>alert(1)</script>"),
            )
            .unwrap();
            Ok(repo::create_object(conn, &new).unwrap().id)
        })
        .unwrap();

    let [_, html] = world.object_paths(id);
    let (_, body) = get(&gm, &html).await;
    assert!(!body.contains("<script>alert"), "{body}");
    assert!(body.contains("&#60;script&#62;alert(1)"), "{body}");
}
