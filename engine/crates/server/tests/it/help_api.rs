//! The «Можливості програми» help through the API (`help.*`). The open build has no book of
//! accounting rules: the Enterprise explanations module brings it, with its tests. The tests call
//! the methods as a client would (the list, a page, a section of a page, a big page in parts, an
//! unknown page and section (1004), search with and without a match, by a BAS abbreviation, by an
//! object code, input errors (1001)), with a read-only agent token over HTTP in app mode. Without a
//! login every method gives 1007 in every mode that requires one. Channel access is tested by the
//! build that mounts one.

use crate::build_app;
use axum::body::Body;
use axum::http::Request;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use server::app_mode::{ServerConfig, open_state, server_state};
use server::paths::Layout;
use server::{AppState, AuthMode, Caller, OriginPolicy, router};
use tower::ServiceExt;

const PORT: u16 = 17391;

fn start(dir: &std::path::Path) -> AppState {
    crate::app_client::with_admin(
        open_state(
            build_app(None).expect("app"),
            Layout::new(dir),
            None,
            OriginPolicy::own_origin(PORT),
            PORT,
        )
        .expect("app mode state"),
    )
    .with_auth(AuthMode::Required)
}

async fn call(state: &AppState, token: Option<&str>, method: &str, params: Value) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let caller = Caller {
        token: token.map(str::to_string),
        ..Caller::local()
    };
    state
        .dispatch_as(body.to_string(), caller)
        .await
        .response
        .expect("a response")
}

/// `POST /rpc` through the router with `Authorization: Bearer <token>`.
async fn http(state: &AppState, token: &str, method: &str, params: Value) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let resp = router(state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/rpc")
                .header("host", format!("127.0.0.1:{PORT}"))
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

#[track_caller]
fn result(v: Value) -> Value {
    assert!(v.get("error").is_none(), "unexpected error: {v:#}");
    v["result"].clone()
}

#[track_caller]
fn error(v: Value) -> Value {
    assert!(v.get("result").is_none(), "an error expected: {v:#}");
    v["error"].clone()
}

/// An app-mode database and the «Лише читання» agent token its first user issued.
async fn read_token(s: &AppState) -> String {
    let created = result(
        call(
            s,
            None,
            "infobase.create",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Довідка", "template": "empty", "firstUser": {"name": "Анна Коваль", "password": crate::app_client::PASSWORD}}),
        )
        .await,
    );
    let person = created["token"].as_str().unwrap().to_string();
    let issued = result(
        call(
            s,
            Some(&person),
            "user.agentToken.create",
            json!({"label": "довідка", "access": "READ"}),
        )
        .await,
    );
    issued["token"].as_str().unwrap().to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_help_through_the_api_with_a_read_token() {
    let dir = tempfile::Builder::new()
        .prefix("oblik-help-api-")
        .tempdir()
        .unwrap();
    let s = start(dir.path());
    let token = read_token(&s).await;
    let rpc = |method: &'static str, params: Value| {
        let s = s.clone();
        let token = token.clone();
        async move { http(&s, &token, method, params).await }
    };

    // ---- the list: «Можливості програми» in the order of its table of contents; no book
    let all = result(rpc("help.page.list", json!({})).await);
    let pages = all["pages"].as_array().unwrap();
    let ids: Vec<&str> = pages.iter().map(|p| p["id"].as_str().unwrap()).collect();
    assert_eq!(ids.first(), Some(&"about"), "{ids:?}");
    assert!(ids.contains(&"sales"), "{ids:?}");
    assert!(pages.iter().all(|p| p["part"] == "FEATURES"), "{all}");
    let sales = pages.iter().find(|p| p["id"] == "sales").unwrap();
    assert_eq!(sales["status"], "READY", "{sales}");
    let only_book = result(rpc("help.page.list", json!({"part": "BOOK"})).await);
    assert_eq!(only_book["pages"], json!([]), "{only_book}");
    let wrong = error(rpc("help.page.list", json!({"part": "BAS"})).await);
    assert_eq!(wrong["code"], 1001, "{wrong}");

    // ---- a page of «Можливості програми»: the Markdown without the front matter
    let page = result(rpc("help.page.get", json!({"id": "sales"})).await);
    assert_eq!(page["title"], sales["title"]);
    let markdown = page["markdown"].as_str().unwrap();
    assert!(!markdown.starts_with("---"), "{}", &markdown[..80]);
    assert!(markdown.contains("## "), "{}", &markdown[..80]);
    assert!(!page["headings"].as_array().unwrap().is_empty());

    // ---- one section of a page
    let whole = result(rpc("help.page.get", json!({"id": "sales"})).await);
    let heading = whole["headings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["level"] == 2)
        .expect("a section of the page")
        .clone();
    let anchor = heading["anchor"].as_str().unwrap();
    let section = result(rpc("help.page.get", json!({"id": "sales", "anchor": anchor})).await);
    assert_eq!(section["anchor"], anchor);
    let text = section["markdown"].as_str().unwrap();
    assert!(
        text.starts_with(&format!("## {}", heading["text"].as_str().unwrap())),
        "{}",
        &text[..120.min(text.len())]
    );
    assert!(section["size"].as_u64().unwrap() < whole["size"].as_u64().unwrap());
    assert_eq!(section["headings"][0]["anchor"], anchor);

    // ---- A big page comes in parts of whole lines, with its headings in the first part
    let mut part = result(rpc("help.page.get", json!({"id": "platform"})).await);
    let size = part["size"].as_u64().unwrap();
    assert!(size > 200 * 1024, "a big page of the help: {size}");
    assert!(!part["headings"].as_array().unwrap().is_empty());
    let (mut read, mut parts) = (0, 0);
    loop {
        let text = part["markdown"].as_str().unwrap();
        assert!(text.len() <= 32 * 1024 + 4096, "a part of {} B", text.len());
        read += text.len() as u64;
        parts += 1;
        let Some(next) = part["next"].as_u64() else {
            break;
        };
        part = result(rpc("help.page.get", json!({"id": "platform", "from": next})).await);
        assert_eq!(part["from"], next);
    }
    assert_eq!(read, size, "the parts make the page");
    assert!(parts > 5, "{parts} parts");
    let past = error(rpc("help.page.get", json!({"id": "sales", "from": 1_000_000})).await);
    assert_eq!(past["code"], 1001, "{past}");
    assert_eq!(past["data"]["messages"][0]["field"], "from", "{past}");

    // ---- an unknown page, an unknown section: 1004
    let unknown = error(rpc("help.page.get", json!({"id": "no-such-page"})).await);
    assert_eq!(unknown["code"], 1004, "{unknown}");
    assert!(
        unknown["message"]
            .as_str()
            .unwrap()
            .contains("help.page.list"),
        "{unknown}"
    );
    let no_section = error(
        rpc(
            "help.page.get",
            json!({"id": "sales", "anchor": "немає-такого-розділу"}),
        )
        .await,
    );
    assert_eq!(no_section["code"], 1004, "{no_section}");
    let no_id = error(rpc("help.page.get", json!({})).await);
    assert_eq!(no_id["code"], 1001, "{no_id}");
    // The id is a name of the list, never a path; the open build has no book.
    for id in [
        "book",
        "book/trade",
        "../features/03-sales",
        "/etc/passwd",
        "book/",
        "book/trade/",
        "book/../book",
        "book/reviews/README",
        "Sales",
    ] {
        let e = error(rpc("help.page.get", json!({"id": id})).await);
        assert_eq!(e["code"], 1004, "{id}: {e}");
    }
    // A second call returns the same list.
    let again = result(rpc("help.page.list", json!({})).await);
    assert_eq!(again, all);

    // ---- the search: a page, its title, excerpts with the place of the match
    let found = result(rpc("help.search", json!({"query": "податкова накладна"})).await);
    assert!(found["total"].as_u64().unwrap() > 0, "{found}");
    assert_eq!(found["words"], json!(["податкова", "накладна"]));
    let hit = &found["hits"][0];
    assert!(hit["id"].is_string() && hit["title"].is_string(), "{hit}");
    let excerpts = hit["excerpts"].as_array().unwrap();
    assert!(!excerpts.is_empty(), "{hit}");
    assert!(
        excerpts
            .iter()
            .any(|e| e["text"].as_str().unwrap().contains("**")),
        "the matched words are marked: {hit}"
    );
    // An excerpt's anchor opens its section.
    let placed = found["hits"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|h| {
            h["excerpts"]
                .as_array()
                .unwrap()
                .iter()
                .map(move |e| (h["id"].clone(), e.clone()))
        })
        .find(|(_, e)| e["anchor"].is_string())
        .expect("an excerpt under a heading");
    let read = result(
        rpc(
            "help.page.get",
            json!({"id": placed.0, "anchor": placed.1["anchor"]}),
        )
        .await,
    );
    assert_eq!(read["headings"][0]["text"], placed.1["heading"], "{read}");
    assert!(found["hits"].as_array().unwrap().len() <= 10);
    let limited = result(rpc("help.search", json!({"query": "накладна", "limit": 2})).await);
    assert_eq!(limited["hits"].as_array().unwrap().len(), 2, "{limited}");
    for limit in [0, 51] {
        let e = error(rpc("help.search", json!({"query": "накладна", "limit": limit})).await);
        assert_eq!(e["code"], 1001, "{limit}: {e}");
        assert_eq!(e["data"]["messages"][0]["field"], "limit", "{e}");
    }
    // repeated words count once
    let twice = result(
        rpc(
            "help.search",
            json!({"query": "накладна НАКЛАДНА накладна"}),
        )
        .await,
    );
    assert_eq!(twice["words"], json!(["накладна"]), "{twice}");

    // An object code counts as one query word.
    let by_code = result(rpc("help.search", json!({"query": "sales_invoice", "limit": 3})).await);
    assert_eq!(by_code["words"], json!(["sales_invoice"]), "{by_code}");
    // The assistant takes a document's code from the API description: searching the API by the
    // document's name returns its reference.
    let api = result(
        rpc(
            "api.search",
            json!({"query": "Реалізація товарів і послуг"}),
        )
        .await,
    );
    assert!(
        api["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["ref"] == "doc:trade.sales_invoice"),
        "{api}"
    );
    // The number of a point of a norm is also one word.
    let point = result(rpc("help.search", json!({"query": "198.5", "limit": 1})).await);
    assert_eq!(point["words"], json!(["198.5"]), "{point}");
    assert!(point["total"].as_u64().unwrap() > 0, "{point}");

    // The book is not part of the open build, so searching it alone finds nothing.
    let in_book = result(
        rpc(
            "help.search",
            json!({"query": "податкова накладна", "part": "BOOK"}),
        )
        .await,
    );
    assert_eq!(in_book["total"], 0, "{in_book}");

    // no match
    let none = result(rpc("help.search", json!({"query": "жзщхфйцукенг"})).await);
    assert_eq!(none["total"], 0, "{none}");
    assert_eq!(none["hits"], json!([]));

    // A BAS abbreviation matches itself or its expansion.
    let by_abbreviation = result(rpc("help.search", json!({"query": "ПН"})).await);
    assert_eq!(
        by_abbreviation["synonyms"],
        json!([{"abbreviation": "ПН", "expansion": "податкова накладна"}]),
        "{by_abbreviation}"
    );
    assert!(
        by_abbreviation["total"].as_u64().unwrap() >= found["total"].as_u64().unwrap(),
        "every page with «податкова накладна» is found by «ПН»"
    );
    let osv = result(rpc("help.search", json!({"query": "ОСВ", "part": "FEATURES"})).await);
    assert!(osv["total"].as_u64().unwrap() > 0, "{osv}");

    // Query errors (empty, no words, too long) give 1001 on the field.
    let eleven = (1..=11)
        .map(|i| format!("слово{i}"))
        .collect::<Vec<_>>()
        .join(" ");
    for query in [
        json!(""),
        json!("   "),
        json!("а !"),
        json!("ж".repeat(201)),
        json!(eleven),
    ] {
        let refused = error(rpc("help.search", json!({"query": query})).await);
        assert_eq!(refused["code"], 1001, "{query}: {refused}");
        let field = &refused["data"]["messages"][0];
        assert_eq!(field["field"], "query", "{query}: {refused}");
        assert!(
            field["message"].as_str().unwrap().contains("«Запит»"),
            "{query}: {refused}"
        );
    }

    // ---- Nobody reads the help without a login: every method answers 1007
    refused_without_a_login(&s).await;
    // The agent sees the methods as available, with no effect.
    let described = result(rpc("api.method", json!({"name": "help.search"})).await);
    assert_eq!(described["method"]["x-effect"], "NONE", "{described}");
    assert_ne!(described["available"], false, "{described}");
}

/// Every help method without a token gives 1007 «not logged in».
async fn refused_without_a_login(s: &AppState) {
    for (method, params) in [
        ("help.page.list", json!({})),
        ("help.page.get", json!({"id": "book"})),
        ("help.search", json!({"query": "ПН"})),
    ] {
        let e = error(call(s, None, method, params).await);
        assert_eq!(e["code"], 1007, "{method}: {e}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_login_the_help_is_refused_in_every_mode() {
    // Runs ledgerd serve --data-dir with no database at all and with one.
    let dir = tempfile::Builder::new()
        .prefix("oblik-help-serve-")
        .tempdir()
        .unwrap();
    let served = server_state(
        build_app(None).expect("app"),
        Layout::new(dir.path()),
        &ServerConfig {
            port: 8080,
            ..ServerConfig::default()
        },
    )
    .expect("server state");
    refused_without_a_login(&served).await;
    // ledgerd serve --db --auth required
    let app = build_app(Some(":memory:")).expect("app");
    let conn = app.open_in_memory().expect("db");
    let single = AppState::new(app, conn).with_auth(AuthMode::Required);
    refused_without_a_login(&single).await;
    // ledgerd app (`the_help_through_the_api_with_a_read_token` above, too)
    let dir = tempfile::Builder::new()
        .prefix("oblik-help-app-")
        .tempdir()
        .unwrap();
    refused_without_a_login(&start(dir.path())).await;
}
