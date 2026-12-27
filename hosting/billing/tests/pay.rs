//! The payment service against a bank of the test, which answers as the documentation of monobank
//! says (`testdata` has its examples in mind; nothing here calls the real bank).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::let_underscore_must_use,
    reason = "test code: a failed step stops the test with its message"
)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use edition_billing::access::List;
use edition_billing::bank::Bank;
use edition_billing::cli::round;
use edition_billing::desk::{Desk, Refusal, Standing};
use edition_billing::packages::{self, Place};
use edition_billing::store::{Client, State as Sub, Store};
use edition_billing::web::{Service, router};
use edition_billing::{DAY, HOUR, Moment, now};
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair as _};
use serde_json::{Value, json};
use server::config::Secret;

const TOKEN: &str = "test-token";
const SITE: &str = "https://virno.example";
const GRACE: Moment = 5 * DAY;

#[derive(Default)]
struct Book {
    subs: BTreeMap<String, Account>,
    /// The bank answers nothing but 500.
    down: bool,
    key: String,
    calls: Vec<String>,
}

#[derive(Default)]
struct Account {
    order: Value,
    cancelled: bool,
    charges: Vec<(&'static str, Moment)>,
}

type Books = Arc<Mutex<Book>>;

struct MonoBank {
    books: Books,
    url: String,
    keys: EcdsaKeyPair,
}

type Answer = (StatusCode, Json<Value>);

fn refused(status: StatusCode, code: &str) -> Answer {
    (status, Json(json!({"errCode": code, "errText": "no"})))
}

/// The token and the state of the bank, before every method.
fn enter(books: &Books, headers: &HeaderMap, call: &str) -> Result<(), Answer> {
    let mut b = books.lock().unwrap();
    b.calls.push(call.to_string());
    if headers.get("x-token").is_none_or(|t| t != TOKEN) {
        return Err(refused(StatusCode::FORBIDDEN, "FORBIDDEN"));
    }
    if b.down {
        return Err(refused(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL_ERROR"));
    }
    Ok(())
}

type Query_ = Query<BTreeMap<String, String>>;

async fn method(
    State(books): State<Books>,
    Path(name): Path<String>,
    Query(query): Query_,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<Value>, Answer> {
    enter(&books, &headers, &name)?;
    let body: Value = serde_json::from_slice(&body).unwrap_or_default();
    let mut b = books.lock().unwrap();
    if name == "create" {
        let id = format!("s2_{}", b.calls.iter().filter(|c| *c == "create").count());
        let page = format!("https://pay.example/{id}");
        b.subs.insert(
            id.clone(),
            Account {
                order: body,
                ..Account::default()
            },
        );
        return Ok(Json(json!({"subscriptionId": id, "pageUrl": page})));
    }
    let id = body["subscriptionId"]
        .as_str()
        .map(str::to_string)
        .or_else(|| query.get("subscriptionId").cloned())
        .unwrap();
    let Some(a) = b.subs.get_mut(&id) else {
        return Err(refused(StatusCode::NOT_FOUND, "NOT_FOUND"));
    };
    let count = |what| a.charges.iter().filter(|(s, _)| *s == what).count();
    let time = |t: Moment| chrono::DateTime::from_timestamp(t, 0).unwrap().to_rfc3339();
    Ok(Json(match name.as_str() {
        "status" => json!({
            "subscriptionId": id,
            "status": if a.cancelled { "cancelled" } else { "active" },
            "startDate": time(0), "amount": a.order["amount"], "ccy": 980, "interval": "1m",
            "summary": {"totalPaid": count("success"), "totalFailed": count("failed")},
        }),
        "payments" => {
            let from = chrono::DateTime::parse_from_rfc3339(&query["dateFrom"]).unwrap();
            let rows: Vec<Value> = a
                .charges
                .iter()
                .filter(|(_, at)| *at >= from.timestamp())
                .map(
                    |(s, at)| json!({"amount": 1, "status": s, "chargedAt": time(*at), "ccy": 980}),
                )
                .collect();
            json!({"payments": rows, "pagination": {"totalItems": rows.len()}})
        }
        "remove" => {
            assert_eq!(count("success"), 0, "remove is only for what nobody paid");
            b.subs.remove(&id);
            Value::Null
        }
        "edit" => {
            assert_eq!(body["action"], "cancel");
            a.cancelled = true;
            Value::Null
        }
        other => panic!("{other}"),
    }))
}

async fn pubkey(State(books): State<Books>, headers: HeaderMap) -> Result<Json<Value>, Answer> {
    enter(&books, &headers, "pubkey")?;
    Ok(Json(json!({"key": books.lock().unwrap().key})))
}

/// Serves `app` until the end of the process.
fn serve(app: Router) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let listener = tokio::net::TcpListener::from_std(listener).unwrap();
            axum::serve(listener, app).await.unwrap();
        });
    });
    url
}

fn new_keys() -> EcdsaKeyPair {
    let random = SystemRandom::new();
    let alg = &ECDSA_P256_SHA256_ASN1_SIGNING;
    let made = EcdsaKeyPair::generate_pkcs8(alg, &random).unwrap();
    EcdsaKeyPair::from_pkcs8(alg, made.as_ref(), &random).unwrap()
}

/// The key as the bank gives it.
fn published(keys: &EcdsaKeyPair) -> String {
    let mut der = hex::decode("3059301306072a8648ce3d020106082a8648ce3d030107034200").unwrap();
    der.extend_from_slice(keys.public_key().as_ref());
    let pem = format!(
        "-----BEGIN PUBLIC KEY-----\n{}\n-----END PUBLIC KEY-----\n",
        STANDARD.encode(der)
    );
    STANDARD.encode(pem)
}

impl MonoBank {
    fn open() -> MonoBank {
        let keys = new_keys();
        let books: Books = Arc::default();
        books.lock().unwrap().key = published(&keys);
        let url = serve(
            Router::new()
                .route(
                    "/api/merchant/subscription/{name}",
                    post(method).get(method),
                )
                .route("/api/merchant/pubkey", get(pubkey))
                .with_state(books.clone()),
        );
        MonoBank { books, url, keys }
    }

    fn sign(&self, body: &[u8]) -> String {
        let sign = self.keys.sign(&SystemRandom::new(), body).unwrap();
        STANDARD.encode(sign.as_ref())
    }

    fn charge(&self, id: &str, what: &'static str, at: Moment) {
        let mut b = self.books.lock().unwrap();
        b.subs.get_mut(id).unwrap().charges.push((what, at));
    }

    fn down(&self, down: bool) {
        self.books.lock().unwrap().down = down;
    }

    fn created(&self) -> usize {
        let b = self.books.lock().unwrap();
        b.calls.iter().filter(|c| *c == "create").count()
    }

    fn is_cancelled(&self, id: &str) -> bool {
        self.books.lock().unwrap().subs[id].cancelled
    }
}

struct Office {
    bank: MonoBank,
    desk: Desk,
    dir: tempfile::TempDir,
}

impl Office {
    fn open() -> Office {
        let bank = MonoBank::open();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("pay.db")).unwrap();
        let api = Bank::new(Secret::new(TOKEN).unwrap()).at(&bank.url);
        let desk = Desk::new(store, api, SITE, GRACE);
        Office { bank, desk, dir }
    }

    /// A client of the operator with the database `zrazok`, free until `free`.
    fn client(&self, free: Moment, created: Moment) -> Client {
        let c = Client {
            number: 0,
            key: "k1".into(),
            base: Some("zrazok".into()),
            title: "ТОВ «Зразок»".into(),
            contact: String::new(),
            package: Some("team".into()),
            place: Place::Ours,
            amount: 99_000,
            free_until: Some(free),
            paid_until: None,
            ordered: false,
            created,
        };
        let number = self.desk.store().add(&c).unwrap();
        self.read(number)
    }

    fn read(&self, number: i64) -> Client {
        self.desk.store().client(number).unwrap().unwrap()
    }

    fn standing(&self, number: i64, at: Moment) -> Standing {
        let subs = self.desk.store().subscriptions(number).unwrap();
        Standing::of(&self.read(number), &subs, at)
    }

    fn closed_after_a_round(&self, at: Moment) -> bool {
        let file = self.dir.path().join("access.json");
        round(Some(&self.desk), &file, at).unwrap();
        List::read(&file).unwrap().closed.contains("zrazok")
    }
}

fn told(e: Refusal) -> String {
    match e {
        Refusal::Told(text) => text,
        Refusal::Broken(e) => panic!("{e}"),
    }
}

#[test]
fn a_client_pays_every_month_and_the_database_stays_open() {
    let o = Office::open();
    let t = now();
    let c = o.client(t + 30 * DAY, t);
    assert_eq!(o.standing(c.number, t), Standing::Free);
    assert_eq!(o.desk.pay(&c, t).unwrap(), "https://pay.example/s2_1");
    {
        let b = o.bank.books.lock().unwrap();
        let order = &b.subs["s2_1"].order;
        assert_eq!(order["amount"], 99_000);
        assert_eq!(
            (&order["interval"], &order["ccy"]),
            (&json!("1m"), &json!(980))
        );
        assert_eq!(order["redirectUrl"], format!("{SITE}/oplata/?k=k1"));
        for hook in ["chargeUrl", "statusUrl"] {
            assert_eq!(
                order["webHookUrls"][hook],
                format!("{SITE}/oplata/api/bank/k1")
            );
        }
    }
    o.bank.charge("s2_1", "success", t + 60);
    assert!(!o.closed_after_a_round(t + 120));
    assert_eq!(o.standing(c.number, t + 120), Standing::Active);
    let paid = o.read(c.number).paid_until.unwrap();
    assert!((28 * DAY..=31 * DAY).contains(&(paid - t - 60)));
    // the next month, charged by the bank itself; no webhook came
    o.bank.charge("s2_1", "success", paid);
    assert!(!o.closed_after_a_round(paid + 2 * HOUR));
    assert!(o.read(c.number).paid_until.unwrap() > paid + 27 * DAY);
    assert!(!o.closed_after_a_round(paid + GRACE + DAY));
}

#[test]
fn two_presses_open_one_page_and_a_paid_client_opens_none() {
    let o = Office::open();
    let t = now();
    let c = o.client(t, t);
    let first = o.desk.pay(&c, t).unwrap();
    assert_eq!(o.desk.pay(&c, t + 60).unwrap(), first);
    assert_eq!(o.bank.created(), 1);
    // the page is about to end: it is withdrawn before another one opens
    assert_ne!(o.desk.pay(&c, t + 58 * 60).unwrap(), first);
    assert!(!o.bank.books.lock().unwrap().subs.contains_key("s2_1"));
    o.bank.charge("s2_2", "success", t + 59 * 60);
    let e = o.desk.pay(&c, t + HOUR).unwrap_err();
    assert!(told(e).contains("вже оформлено"));
    assert_eq!(o.bank.created(), 2);
}

#[test]
fn an_unpaid_database_closes_after_the_days_of_grace_and_opens_with_the_payment() {
    let o = Office::open();
    let t = now();
    let c = o.client(t, t);
    assert!(!o.closed_after_a_round(t + GRACE - 60));
    assert!(o.closed_after_a_round(t + GRACE + 60));
    let late = t + GRACE + HOUR;
    o.desk.pay(&c, late).unwrap();
    o.bank.charge("s2_1", "success", late + 60);
    assert!(!o.closed_after_a_round(late + 120));
}

#[test]
fn a_failed_charge_closes_the_database_only_when_the_bank_confirms_it() {
    let o = Office::open();
    let t = now();
    let c = o.client(t, t);
    o.desk.pay(&c, t).unwrap();
    o.bank.charge("s2_1", "success", t + 60);
    assert!(!o.closed_after_a_round(t + 120));
    let paid = o.read(c.number).paid_until.unwrap();
    o.bank.charge("s2_1", "failed", paid);
    assert!(!o.closed_after_a_round(paid + 2 * HOUR));
    assert_eq!(o.standing(c.number, paid + 2 * HOUR), Standing::Overdue);
    // the bank is silent at the end of the grace: a payment may have come, so nothing closes
    o.bank.down(true);
    let end = paid + GRACE;
    assert!(!o.closed_after_a_round(end + HOUR));
    o.bank.down(false);
    assert!(o.closed_after_a_round(end + 2 * HOUR));
    // a new card: the old subscription is stopped first, so it never charges beside the new one
    o.desk.pay(&c, end + 2 * HOUR).unwrap();
    assert!(o.bank.is_cancelled("s2_1"));
    o.bank.charge("s2_2", "success", end + 3 * HOUR);
    assert!(!o.closed_after_a_round(end + 3 * HOUR + 60));
}

#[test]
fn a_cancelled_subscription_keeps_what_was_paid() {
    let o = Office::open();
    let t = now();
    let c = o.client(t, t);
    o.desk.pay(&c, t).unwrap();
    o.bank.charge("s2_1", "success", t + 60);
    o.closed_after_a_round(t + 120);
    o.desk.cancel(&c, t + DAY).unwrap();
    assert!(o.bank.is_cancelled("s2_1"));
    assert_eq!(o.standing(c.number, t + DAY), Standing::Cancelled);
    let paid = o.read(c.number).paid_until.unwrap();
    assert!(told(o.desk.pay(&c, t + 2 * DAY).unwrap_err()).contains("Уже оплачено до"));
    assert!(!o.closed_after_a_round(paid + GRACE - 60));
    assert!(o.closed_after_a_round(paid + GRACE + 60));
}

#[test]
fn an_unpaid_page_is_dropped_and_a_late_payment_still_counts() {
    let o = Office::open();
    let t = now();
    let c = o.client(t, t);
    o.desk.pay(&c, t).unwrap();
    o.closed_after_a_round(t + 2 * HOUR);
    let state = |o: &Office| o.desk.store().subscriptions(c.number).unwrap()[0].state;
    assert_eq!(state(&o), Sub::Dropped);
    o.bank.charge("s2_1", "success", t + HOUR - 1);
    o.desk.told_of(&c, t + 3 * HOUR).unwrap();
    assert_eq!(state(&o), Sub::Active);
}

#[test]
fn an_order_of_the_website_closes_nothing_and_is_forgotten_unpaid() {
    let o = Office::open();
    let t = now();
    let team = packages::of("team").unwrap();
    o.desk
        .order(team, Place::Own, "ФОП Зразок", "zrazok@example.com", t)
        .unwrap();
    assert_eq!(o.desk.store().clients().unwrap()[0].amount, 79_000);
    assert!(o.desk.closed(t + 400 * DAY).unwrap().closed.is_empty());
    o.desk.round(t + 2 * HOUR).unwrap();
    assert_eq!(o.desk.store().clients().unwrap().len(), 1);
    o.desk.round(t + 31 * DAY).unwrap();
    assert!(o.desk.store().clients().unwrap().is_empty());
    // a silent bank leaves no order behind
    o.bank.down(true);
    assert!(o.desk.order(team, Place::Ours, "a", "b", t).is_err());
    assert!(o.desk.store().clients().unwrap().is_empty());
}

#[test]
fn nothing_is_closed_without_the_token() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("access.json");
    std::fs::write(&file, r#"{"closed":["zrazok"]}"#).unwrap();
    round(None, &file, now()).unwrap();
    assert_eq!(List::read(&file).unwrap(), List::default());
}

/// One call of the service: its status and answer.
fn call(url: &str, headers: &[(&str, &str)], body: Option<&str>) -> (u16, Value) {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .build()
        .into();
    let mut answer = match body {
        Some(body) => {
            let mut r = agent.post(url).header("Content-Type", "application/json");
            for (name, value) in headers {
                r = r.header(*name, *value);
            }
            r.send(body)
        }
        None => agent.get(url).call(),
    }
    .unwrap();
    let text = answer.body_mut().read_to_string().unwrap();
    (
        answer.status().as_u16(),
        serde_json::from_str(&text).unwrap_or_default(),
    )
}

#[test]
fn a_visitor_orders_pays_and_cancels_over_http() {
    let Office { bank, desk, dir } = Office::open();
    let url = serve(router(Service::new(Some(desk))));
    let at = |path: &str| format!("{url}/oplata/api/{path}");
    assert_eq!(call(&at("state"), &[], None), (200, json!({"on": true})));
    let order = json!({"package": "one", "place": "ours", "title": "ТОВ «Зразок»", "contact": "+380000000000"});
    let (status, made) = call(&at("order"), &[], Some(&order.to_string()));
    assert_eq!(
        (status, &made["page"]),
        (200, &json!("https://pay.example/s2_1"))
    );
    let key = made["key"].as_str().unwrap();
    assert_eq!(key.len(), 32);
    let state = || call(&at(&format!("state?k={key}")), &[], None).1;
    assert_eq!(
        (&state()["standing"], &state()["amount"]),
        (&json!("waiting"), &json!(49_000))
    );

    bank.charge("s2_1", "success", now());
    let body = r#"{"subscriptionId":"s2_1"}"#;
    let hook = at(&format!("bank/{key}"));
    // without a signature, with one of another body, with one of another key
    assert_eq!(call(&hook, &[], Some(body)).0, 409);
    assert_eq!(
        call(&hook, &[("X-Sign", &bank.sign(b"{}"))], Some(body)).0,
        409
    );
    let other = new_keys()
        .sign(&SystemRandom::new(), body.as_bytes())
        .unwrap();
    assert_eq!(
        call(
            &hook,
            &[("X-Sign", &STANDARD.encode(other.as_ref()))],
            Some(body)
        )
        .0,
        409
    );
    assert_eq!(
        state()["standing"],
        "waiting",
        "a false webhook changes nothing"
    );
    assert_eq!(
        call(
            &hook,
            &[("X-Sign", &bank.sign(body.as_bytes()))],
            Some(body)
        )
        .0,
        200
    );
    let paid = state();
    assert_eq!(paid["standing"], "active");
    assert!(paid["paidUntil"].is_string());
    assert!(paid["closes"].is_null(), "no database is linked");
    let keys = bank
        .books
        .lock()
        .unwrap()
        .calls
        .iter()
        .filter(|c| *c == "pubkey")
        .count();
    assert_eq!(keys, 1, "the key is kept");

    let owner = json!({"k": key}).to_string();
    assert_eq!(call(&at("pay"), &[], Some(&owner)).0, 409);
    assert_eq!(call(&at("cancel"), &[], Some(&owner)).0, 200);
    assert!(bank.is_cancelled("s2_1"));
    assert_eq!(state()["standing"], "cancelled");
    drop(dir);
}

#[test]
fn a_wrong_order_a_wrong_key_and_a_payment_that_is_off_are_told() {
    let Office { bank, desk, dir } = Office::open();
    let url = serve(router(Service::new(Some(desk))));
    for (package, place, title) in [("x", "ours", "a"), ("one", "x", "a"), ("one", "ours", " ")] {
        let body = json!({"package": package, "place": place, "title": title, "contact": "b"});
        let (status, e) = call(
            &format!("{url}/oplata/api/order"),
            &[],
            Some(&body.to_string()),
        );
        assert_eq!(status, 409, "{e}");
        assert!(e["error"].is_string());
    }
    assert_eq!(bank.created(), 0);
    assert_eq!(
        call(&format!("{url}/oplata/api/state?k=nema"), &[], None).0,
        409
    );
    assert_eq!(
        call(
            &format!("{url}/oplata/api/pay"),
            &[],
            Some(r#"{"k":"nema"}"#)
        )
        .0,
        409
    );
    let off = serve(router(Service::new(None)));
    assert_eq!(
        call(&format!("{off}/oplata/api/state"), &[], None).1,
        json!({"on": false})
    );
    assert_eq!(
        call(&format!("{off}/oplata/api/pay"), &[], Some(r#"{"k":"a"}"#)).0,
        503
    );
    drop(dir);
}
