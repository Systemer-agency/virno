//! The addresses of the payment service: what the page `/oplata/` of the website asks for, and the
//! webhook of the bank. Only Caddy reaches them (`deploy/Caddyfile`), and it names the address of
//! the visitor.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse as _, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::desk::{Desk, Refusal, Standing};
use crate::packages::{self, Place};
use crate::{HOUR, Moment, now};

/// Where the bank calls back; the key of the client follows.
pub const HOOK: &str = "/oplata/api/bank";
/// The visitor, as Caddy knows them.
const VISITOR: &str = "x-virno-visitor";
const MOST: usize = 16 * 1024;
/// Orders of one visitor and of all of them in an hour: each opens a page at the bank.
const ORDERS_OF_ONE: usize = 10;
const ORDERS_OF_ALL: usize = 100;

/// The page of a client: their state, payment and cancellation.
pub fn client_page(site: &str, key: &str) -> String {
    format!("{site}/oplata/?k={key}")
}

/// The service; without a desk (no token of the bank) it only says that the payment is off.
pub struct Service {
    pub desk: Option<Desk>,
    orders: Mutex<HashMap<String, Vec<Moment>>>,
    /// Wakes the worker: something changed.
    pub changed: tokio::sync::Notify,
}

impl Service {
    pub fn new(desk: Option<Desk>) -> Arc<Service> {
        Arc::new(Service {
            desk,
            orders: Mutex::default(),
            changed: tokio::sync::Notify::new(),
        })
    }

    /// Counts an order of `visitor`; `false`: too many.
    fn admit(&self, visitor: &str, now: Moment) -> bool {
        let mut orders = self.orders.lock().unwrap_or_else(PoisonError::into_inner);
        orders.retain(|_, times| {
            times.retain(|t| now - t < HOUR);
            !times.is_empty()
        });
        let all: usize = orders.values().map(Vec::len).sum();
        let own = orders.entry(visitor.to_string()).or_default();
        if all >= ORDERS_OF_ALL || own.len() >= ORDERS_OF_ONE {
            return false;
        }
        own.push(now);
        true
    }
}

type Shared = State<Arc<Service>>;

pub fn router(service: Arc<Service>) -> Router {
    Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/oplata/api/state", get(state))
        .route("/oplata/api/order", post(order))
        .route("/oplata/api/pay", post(pay))
        .route("/oplata/api/cancel", post(cancel))
        .route("/oplata/api/bank/{key}", post(webhook))
        .layer(DefaultBodyLimit::max(MOST))
        .with_state(service)
}

fn answer(status: StatusCode, body: &Value) -> Response {
    (
        status,
        [(header::CACHE_CONTROL, "no-store")],
        Json(body.clone()),
    )
        .into_response()
}

fn refuse(status: StatusCode, text: &str) -> Response {
    answer(status, &json!({"error": text}))
}

fn done(got: Result<Value, Refusal>) -> Response {
    match got {
        Ok(body) => answer(StatusCode::OK, &body),
        Err(Refusal::Told(text)) => refuse(StatusCode::CONFLICT, &text),
        Err(Refusal::Broken(why)) => {
            tracing::error!("оплата: {why}");
            refuse(
                StatusCode::BAD_GATEWAY,
                "Банк зараз не відповідає. Гроші не списано. Спробуйте за кілька хвилин.",
            )
        }
    }
}

/// Runs `work` with the desk where it may wait for the bank.
async fn at_desk(
    service: Arc<Service>,
    work: impl FnOnce(&Desk) -> Result<Value, Refusal> + Send + 'static,
) -> Response {
    let got = tokio::task::spawn_blocking(move || {
        let answer = service.desk.as_ref().map(work);
        service.changed.notify_one();
        answer
    })
    .await;
    match got {
        Ok(Some(got)) => done(got),
        Ok(None) => refuse(
            StatusCode::SERVICE_UNAVAILABLE,
            "Оплату на сайті ще не ввімкнено. Напишіть у підтримку.",
        ),
        Err(e) => done(Err(Refusal::Broken(e.to_string()))),
    }
}

fn unknown() -> Refusal {
    Refusal::Told("Такого посилання на оплату немає. Перевірте адресу.".into())
}

#[derive(Deserialize)]
struct Key {
    k: Option<String>,
}

fn moment(t: Option<Moment>) -> Value {
    t.and_then(|t| chrono::DateTime::from_timestamp(t, 0))
        .map_or(Value::Null, |t| json!(t.to_rfc3339()))
}

async fn state(State(service): Shared, Query(key): Query<Key>) -> Response {
    let Some(key) = key.k else {
        return answer(StatusCode::OK, &json!({"on": service.desk.is_some()}));
    };
    at_desk(service, move |desk| {
        let now = now();
        let (c, subs) = desk.look(&key, now)?.ok_or_else(unknown)?;
        let package = c.package.as_deref().and_then(packages::of);
        Ok(json!({
            "on": true,
            "title": c.title,
            "package": package.map(|p| p.name.as_str()),
            "place": c.place.text(),
            "amount": c.amount,
            "standing": Standing::of(&c, &subs, now).code(),
            "freeUntil": moment(c.free_until.filter(|t| *t > now)),
            "paidUntil": moment(c.paid_until),
            // only a database on our server can be closed
            "closes": moment(c.base.as_ref().and_then(|_| desk.closes(&c))),
        }))
    })
    .await
}

#[derive(Deserialize)]
struct Order {
    package: String,
    place: String,
    title: String,
    contact: String,
}

/// A line a person typed: no control characters, not empty, not long.
fn line<'a>(text: &'a str, what: &str) -> Result<&'a str, Refusal> {
    let text = text.trim();
    if text.is_empty() {
        return Err(Refusal::Told(format!("Заповніть поле «{what}».")));
    }
    if text.chars().count() > 200 || text.chars().any(char::is_control) {
        return Err(Refusal::Told(format!("Поле «{what}» задовге.")));
    }
    Ok(text)
}

async fn order(State(service): Shared, headers: HeaderMap, Json(o): Json<Order>) -> Response {
    let visitor = headers
        .get(VISITOR)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("-");
    if !service.admit(visitor, now()) {
        return refuse(
            StatusCode::TOO_MANY_REQUESTS,
            "Забагато спроб. Спробуйте за годину або напишіть у підтримку.",
        );
    }
    at_desk(service, move |desk| {
        let nothing = || Refusal::Told("Оберіть пакет.".into());
        let package = packages::of(&o.package).ok_or_else(nothing)?;
        let place = Place::of(&o.place).ok_or_else(nothing)?;
        let title = line(&o.title, "Компанія або назва бази")?;
        let contact = line(&o.contact, "Телефон або email")?;
        let (key, page) = desk.order(package, place, title, contact, now())?;
        Ok(json!({"key": key, "page": page}))
    })
    .await
}

#[derive(Deserialize)]
struct Owner {
    k: String,
}

async fn pay(State(service): Shared, Json(owner): Json<Owner>) -> Response {
    at_desk(service, move |desk| {
        let c = desk.store().client_of_key(&owner.k)?.ok_or_else(unknown)?;
        Ok(json!({"page": desk.pay(&c, now())?}))
    })
    .await
}

async fn cancel(State(service): Shared, Json(owner): Json<Owner>) -> Response {
    at_desk(service, move |desk| {
        let c = desk.store().client_of_key(&owner.k)?.ok_or_else(unknown)?;
        desk.cancel(&c, now())?;
        Ok(json!({}))
    })
    .await
}

/// The bank says that something changed. Its body is not read further than its signature: the state
/// is asked for (`crate`). An answer other than 200 makes the bank repeat, up to three times.
async fn webhook(
    State(service): Shared,
    Path(key): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let sign = headers
        .get("x-sign")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    at_desk(service, move |desk| {
        let c = desk.store().client_of_key(&key)?.ok_or_else(unknown)?;
        if !sign.is_some_and(|s| desk.bank().signed(&body, &s)) {
            tracing::warn!(
                client = c.number,
                "вебхук без правильного підпису відхилено"
            );
            return Err(Refusal::Told("Підпис не збігається.".into()));
        }
        desk.told_of(&c, now())?;
        Ok(json!({}))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_orders_of_an_hour_are_limited() {
        let service = Service::new(None);
        for _ in 0..ORDERS_OF_ONE {
            assert!(service.admit("192.0.2.1", 1000));
        }
        assert!(!service.admit("192.0.2.1", 1000));
        assert!(service.admit("192.0.2.2", 1000));
        assert!(service.admit("192.0.2.1", 1000 + HOUR));
        for n in 0..ORDERS_OF_ALL {
            service.admit(&format!("198.51.100.{n}"), 9000);
        }
        assert!(!service.admit("203.0.113.1", 9000));
    }

    #[test]
    fn a_line_is_neither_empty_nor_broken() {
        assert_eq!(line(" ТОВ «Приклад» ", "x"), Ok("ТОВ «Приклад»"));
        assert!(line("  ", "x").is_err());
        assert!(line("a\nb", "x").is_err());
        assert!(line(&"я".repeat(201), "x").is_err());
    }
}
