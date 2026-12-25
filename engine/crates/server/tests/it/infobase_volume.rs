//! Demo databases with volume in app mode: `infobase.create {volume, through}` creates the setup
//! (or copies a prebuilt image), `infobase.demo.extend` fills in the months step by step, the
//! catalog keeps the point where seeding stopped, and a database made from an image equals one
//! seeded live.
//!
//! The FOP and IT templates seed fastest; the cutoffs stay within the first months, because the
//! later months of the other templates need volume routines that are not finished.

use crate::build_app;
use serde_json::{Value, json};
use server::OriginPolicy;
use server::app_mode::open_state;
use server::paths::Layout;

use super::app_client::{Client, restart};

const PORT: u16 = 17380;

fn data_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("oblik-volume-")
        .tempdir()
        .expect("temporary data directory")
}

/// The client logs in to every database it creates (the server has no current database).
fn start(dir: &std::path::Path) -> Client {
    Client::new(crate::app_client::with_admin(
        open_state(
            build_app(None).expect("app"),
            Layout::new(dir),
            None,
            OriginPolicy::own_origin(PORT),
            PORT,
        )
        .expect("app mode state"),
    ))
}

async fn rpc(state: &Client, method: &str, params: Value) -> Value {
    super::app_client::rpc(state, method, params).await
}

async fn ok(state: &Client, method: &str, params: Value) -> Value {
    let v = rpc(state, method, params).await;
    assert!(
        v.get("error").is_none(),
        "{method}: unexpected error: {v:#}"
    );
    v["result"].clone()
}

async fn field_error(state: &Client, method: &str, params: Value) -> (String, String) {
    let v = rpc(state, method, params).await;
    let e = &v["error"];
    assert_eq!(e["code"], 1001, "{v:#}");
    (
        e["data"]["messages"][0]["field"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        e["data"]["messages"][0]["message"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
    )
}

async fn documents(state: &Client) -> i64 {
    let n = ok(state, "doc.list", json!({"limit": 1})).await;
    n["total"].as_i64().unwrap_or(0)
}

/// Calls `infobase.demo.extend` until the database is complete and returns the progress from each
/// response.
async fn fill(state: &Client, id: &str) -> Vec<Value> {
    let mut steps = Vec::new();
    for _ in 0..40 {
        let s = ok(state, "infobase.demo.extend", json!({"id": id})).await["seeding"].clone();
        let done = s["complete"] == json!(true);
        steps.push(s);
        if done {
            return steps;
        }
    }
    panic!("the seeding did not complete: {steps:#?}");
}

#[tokio::test]
async fn a_volume_base_is_created_then_filled_step_by_step() {
    let dir = data_dir();
    let state = start(dir.path());
    let created = ok(
        &state,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Обсяг", "template": "demo_fop3", "volume": "SMOKE", "through": "2025-03"}),
    )
    .await;
    let id = created["id"].as_str().unwrap().to_string();
    let s = &created["seeding"];
    // Only the setup exists: nothing from January yet.
    assert_eq!(s["volume"], "SMOKE", "{s:#}");
    assert_eq!(s["from"], "2025-01");
    assert_eq!(s["through"], "2025-03");
    assert_eq!(s["cursor"], "2024-12-31");
    assert_eq!(s["complete"], false);
    assert_eq!(
        (s["months"].as_u64(), s["monthsDone"].as_u64()),
        (Some(3), Some(0))
    );
    assert_eq!(s["image"], false);
    assert_eq!(s["requested"], "2025-03");
    let list = ok(&state, "infobase.list", json!({})).await;
    assert_eq!(list["bases"][0]["seeding"]["complete"], false, "{list:#}");
    assert_eq!(list["bases"][0]["templateYear"], Value::Null);

    let steps = fill(&state, &id).await;
    let last = steps.last().unwrap();
    assert_eq!(last["cursor"], "2025-03-31", "{last:#}");
    assert_eq!(last["monthsDone"], 3);
    // Progress only moves forward.
    let done: Vec<u64> = steps
        .iter()
        .map(|s| s["monthsDone"].as_u64().unwrap())
        .collect();
    assert!(done.windows(2).all(|w| w[0] <= w[1]), "{done:?}");
    let list = ok(&state, "infobase.list", json!({})).await;
    assert_eq!(list["bases"][0]["seeding"]["complete"], true);
    let org =
        ok(&state, "catalog.list", json!({"type": "organization"})).await["items"][0]["id"].clone();
    let months = ok(
        &state,
        "closing.month.list",
        json!({"org": org, "year": 2025}),
    )
    .await;
    let closed = months["months"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["status"] == "CLOSED")
        .count();
    assert_eq!(closed, 3, "{months:#}");
    assert!(documents(&state).await > 0);
    // Another step on a complete database changes nothing.
    let again = ok(&state, "infobase.demo.extend", json!({"id": id})).await["seeding"].clone();
    assert_eq!(again["cursor"], "2025-03-31");
    assert_eq!(again["complete"], true);

    // A restart keeps the database and the point where its seeding stopped.
    let state = restart(state, || start(dir.path()));
    let list = ok(&state, "infobase.list", json!({})).await;
    assert_eq!(list["bases"][0]["seeding"]["cursor"], "2025-03-31");
}

/// A task of the seeding that runs means «not complete», whatever the saved session says. The first
/// step of closing the months again after an upgrade takes longer than `infobase.demo.extend`
/// waits on a slow machine: nothing is committed yet, the calendar is at its end, and the client
/// stopped asking while most of the months still waited.
#[tokio::test]
async fn a_base_is_not_complete_while_a_task_of_its_seeding_runs() {
    let dir = data_dir();
    let state = start(dir.path());
    let created = ok(
        &state,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Задача", "template": "demo_fop3", "volume": "SMOKE", "through": "2025-01"}),
    )
    .await;
    let id = created["id"].as_str().unwrap().to_string();
    fill(&state, &id).await;
    let app = build_app(None).expect("app");
    let through = Some("2025-01");
    state
        .with_base(&id, |conn| {
            let actor = engine::Actor::system();
            let complete = |conn: &rusqlite::Connection| {
                server::templates::seeding_of(&app, conn, through, app.today(), false)
                    .map(|s| s.expect("a base with volume").complete)
            };
            assert!(complete(conn)?, "seeded to the end");
            // started, no step committed yet
            let job = server::templates::start_extend(&app, conn, actor, through)?;
            assert!(!complete(conn)?, "the task runs");
            engine::platform::steps::run_to_end(&app, conn, actor, &job)?;
            assert!(complete(conn)?, "the task ended");
            Ok(())
        })
        .expect("the base");
}

/// A story database up to a given month: `infobase.create {template, through}` without a volume
/// seeds the months of the limit's year up to that month, whatever the current month is.
#[tokio::test]
async fn a_story_base_is_seeded_up_to_the_month_of_the_limit() {
    let dir = data_dir();
    let state = start(dir.path());
    let create = |p: Value| {
        let mut base =
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Березень"});
        for (k, v) in p.as_object().unwrap() {
            base[k] = v.clone();
        }
        base
    };
    for (params, want) in [
        (
            json!({"template": "empty", "through": "2025-03"}),
            "лише для демо-шаблону",
        ),
        (
            json!({"template": "demo_fop3", "year": 2026, "through": "2025-03"}),
            "не належить до 2026 року",
        ),
        (
            json!({"template": "demo_fop3", "through": "2030-12"}),
            "ще не завершився",
        ),
        (
            json!({"template": "demo_fop3", "through": "березень"}),
            "РРРР-ММ",
        ),
    ] {
        let (f, m) = field_error(&state, "infobase.create", create(params.clone())).await;
        assert_eq!(f, "through", "{params}: {m}");
        assert!(m.contains(want), "{params}: {m}");
    }
    // Nothing of a rejected database is left.
    let list = ok(&state, "infobase.list", json!({})).await;
    assert_eq!(list["bases"], json!([]), "{list:#}");

    let created = ok(
        &state,
        "infobase.create",
        create(json!({"template": "demo_fop3", "through": "2025-03"})),
    )
    .await;
    assert!(created.get("seeding").is_none(), "{created:#}");
    let list = ok(&state, "infobase.list", json!({})).await;
    assert_eq!(list["bases"][0]["templateYear"], 2025, "{list:#}");
    let org =
        ok(&state, "catalog.list", json!({"type": "organization"})).await["items"][0]["id"].clone();
    let months = ok(
        &state,
        "closing.month.list",
        json!({"org": org, "year": 2025}),
    )
    .await;
    let status: Vec<&str> = months["months"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["status"].as_str().unwrap())
        .collect();
    assert_eq!(
        &status[..4],
        ["CLOSED", "CLOSED", "CLOSED", "OPEN"],
        "{months:#}"
    );
    assert!(status[3..].iter().all(|s| *s == "OPEN"), "{status:?}");
    let prefs = ok(&state, "ui.prefs.get", json!({})).await;
    assert_eq!(prefs["values"]["workingPeriod"], "2025-03", "{prefs:#}");
}

#[tokio::test]
async fn wrong_volume_parameters_are_field_errors() {
    let dir = data_dir();
    let state = start(dir.path());
    let create = |p: Value| {
        let mut base = json!({"name": "Х", "template": "demo_fop3"});
        for (k, v) in p.as_object().unwrap() {
            base[k] = v.clone();
        }
        base
    };
    let (f, _) = field_error(
        &state,
        "infobase.create",
        create(json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "volume": "huge"})),
    )
    .await;
    assert_eq!(f, "volume");
    let (f, m) = field_error(
        &state,
        "infobase.create",
        create(json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "volume": "SMOKE", "year": 2025})),
    )
    .await;
    assert_eq!(f, "year", "{m}");
    // Without a volume the limit is the last month of the story: a day is refused.
    let (f, _) = field_error(
        &state,
        "infobase.create",
        create(
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "through": "2025-03-15"}),
        ),
    )
    .await;
    assert_eq!(f, "through");
    let (f, _) = field_error(
        &state,
        "infobase.create",
        create(json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "volume": "SMOKE", "through": "2025-13"})),
    )
    .await;
    assert_eq!(f, "through");
    let (f, _) = field_error(
        &state,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Х", "template": "empty", "volume": "FULL"}),
    )
    .await;
    assert_eq!(f, "volume");
    // Nothing of a rejected database is left.
    assert!(
        ok(&state, "infobase.list", json!({})).await["bases"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    // A database without volume has nothing to fill.
    let id = ok(
        &state,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Порожня", "template": "empty"}),
    )
    .await["id"]
        .clone();
    let v = rpc(&state, "infobase.demo.extend", json!({"id": id})).await;
    assert_eq!(v["error"]["code"], 1006, "{v:#}");
}

#[tokio::test]
async fn a_base_from_an_image_equals_one_seeded_live() {
    let dir = data_dir();
    let images = dir.path().join("images");
    // Builds an image of ten days of January and asks for a database up to the 20th. It uses a
    // template the other tests do not, because the image directory is one per process.
    let built = server::demo_image::build(
        &crate::build_app(None).expect("the open build"),
        "demo_it_diia",
        engine::demo::Volume::Smoke,
        Some("2026-01-10"),
        &images,
        |_| {},
    )
    .expect("the image is built");
    assert_eq!(built.manifest.through, "2026-01-10");
    assert_eq!(built.manifest.template, "demo_it_diia");
    assert!(built.manifest.counts.documents > 0);
    assert!(built.path.ends_with("demo_it_diia.smoke.oblikdemo"));
    assert!(
        std::fs::read_dir(&images).unwrap().count() == 1,
        "the scratch database is removed"
    );
    server::demo_image::use_images_dir(images.clone());

    let data = dir.path().join("data");
    let state = start(&data);
    let created = ok(
        &state,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "З образу", "template": "demo_it_diia", "volume": "SMOKE", "through": "2026-01-20"}),
    )
    .await;
    let s = &created["seeding"];
    assert_eq!(s["image"], true, "{s:#}");
    assert_eq!(s["cursor"], "2026-01-10");
    assert_eq!(s["monthsDone"], 0);
    assert_eq!(s["complete"], false);
    let id = created["id"].as_str().unwrap().to_string();
    assert_eq!(
        documents(&state).await,
        built.manifest.counts.documents,
        "the copied base has the documents of the image"
    );
    fill(&state, &id).await;
    let from_image = documents(&state).await;

    // An image later than the cutoff is not used.
    let later = ok(
        &state,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Січень", "template": "demo_it_diia", "volume": "SMOKE", "through": "2026-01-05"}),
    )
    .await;
    assert_eq!(later["seeding"]["image"], false, "{later:#}");

    // Without the images, the same database is seeded live.
    server::demo_image::use_images_dir(dir.path().join("no-images"));
    let live = ok(
        &state,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Наживо", "template": "demo_it_diia", "volume": "SMOKE", "through": "2026-01-20"}),
    )
    .await;
    // With no image, the template list says so.
    let templates = ok(&state, "infobase.template.list", json!({})).await;
    let it = templates
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["code"] == "demo_it_diia")
        .unwrap();
    assert_eq!(it["volume"]["image"], false, "{it:#}");
    assert_eq!(live["seeding"]["image"], false);
    let live_id = live["id"].as_str().unwrap().to_string();
    fill(&state, &live_id).await;
    assert_eq!(documents(&state).await, from_image);
}

#[tokio::test]
async fn a_reset_to_a_volume_base_is_filled_like_a_new_one() {
    let dir = data_dir();
    let state = start(dir.path());
    let id = ok(
        &state,
        "infobase.create",
        json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Скидання", "template": "empty"}),
    )
    .await["id"]
        .clone();
    let reset = ok(
        &state,
        "infobase.reset",
        json!({"id": id, "confirm": "скидання", "mode": "template", "template": "demo_fop3",
               "volume": "SMOKE", "through": "2025-02"}),
    )
    .await;
    assert!(reset["backup"].as_str().is_some(), "{reset:#}");
    assert_eq!(reset["seeding"]["cursor"], "2024-12-31", "{reset:#}");
    assert_eq!(reset["seeding"]["months"], 2);
    let steps = fill(&state, id.as_str().unwrap()).await;
    assert_eq!(steps.last().unwrap()["cursor"], "2025-02-28");
    // A reset back to the story forgets the seeding.
    ok(
        &state,
        "infobase.reset",
        json!({"id": id, "confirm": "Скидання", "mode": "empty"}),
    )
    .await;
    let list = ok(&state, "infobase.list", json!({})).await;
    assert_eq!(list["bases"][0]["seeding"], Value::Null, "{list:#}");
}
