//! The program serves the help pages a module brings (`ModuleBuilder::help_page`) like the pages of
//! `engine/docs/help/`: in `GET /help/index.json`, by `GET /help/<id>.md` and through the help of
//! the API (`help.page.get`, `help.search` read the catalogue of [`server::help::library`]). This
//! is a separate test binary because the help takes the pages of the application once per process
//! (`server::help::install`), and the other tests run the open build, which has none (the unit
//! tests of `server::help` check «without the module — no page» on the same functions).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed step stops the test with its message; the rules guard \
              the production code"
)]

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::Value;
use tower::ServiceExt;

/// An over-ledger module with its own help page.
struct WithHelp;

impl engine::Module for WithHelp {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("help_probe", "Модуль з довідкою")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        m.help_page(
            "help-probe",
            "План витрат (приклад)",
            "## Призначення\n\nПлан витрат за об'єктами витрат.\n\n\
             ## Як перевірити результат\n\n- план і факт\n\n## Обмеження і спрощення\n\n- приклад\n",
        );
    }
}

async fn get(state: &server::AppState, uri: &str) -> (StatusCode, String) {
    let req = Request::builder().uri(uri).body(Body::empty()).unwrap();
    let resp = server::router(state.clone()).oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8(bytes.to_vec()).unwrap())
}

#[tokio::test]
async fn help_page_of_a_module_is_listed_served_and_found() {
    let mut b = engine::AppBuilder::new().platform(engine::EngineModule);
    b.add_module(&WithHelp);
    let app = b.build().expect("the application builds");
    server::help::install(&app);
    let dir = tempfile::tempdir().unwrap();
    let conn = server::open_db(&app, &dir.path().join("help.db")).unwrap();
    let state = server::AppState::new(app, conn);

    let (status, body) = get(&state, "/help/index.json").await;
    assert_eq!(status, StatusCode::OK);
    let index: Value = serde_json::from_str(&body).unwrap();
    let pages = index.as_array().unwrap();
    let probe = pages
        .iter()
        .find(|p| p["id"] == "help-probe")
        .expect("the page of the module is in the index");
    assert_eq!(probe["title"], "План витрат (приклад)");
    assert_eq!(probe["modules"], serde_json::json!(["help_probe"]));
    assert_eq!(probe["status"], "ready");
    // The pages from the files stay.
    assert!(pages.iter().any(|p| p["id"] == "admin"));

    let (status, body) = get(&state, "/help/help-probe.md").await;
    assert_eq!(status, StatusCode::OK);
    let (fm, text) = server::help::parse_page(&body).expect("the front matter of a page");
    assert_eq!(fm.id, "help-probe");
    assert!(text.contains("## Як перевірити результат"), "{text}");

    // The help of the API reads the same page, and its search finds it.
    let page = server::help::library::page("help-probe").expect("the page in the catalogue");
    assert!(
        page.markdown()
            .unwrap()
            .starts_with("## Призначення\n\nПлан витрат")
    );
    let found = server::help::search::search("план витрат об'єктами", None, 10)
        .unwrap_or_else(|_| panic!("the search answers"));
    let ids: Vec<&str> = found.hits.iter().map(|h| h.page.id.as_str()).collect();
    assert!(ids.contains(&"help-probe"), "{ids:?}");
}
