//! The limits on a `READ` token's dry runs: the size of one dry run, one message per key at a time,
//! and the count and the time in the write queue. What they must guarantee: a `READ` token never
//! holds the write queue so long that a user's small write waiting behind it is rejected.
//!
//! The data are made up; the server under test issues the tokens, which live for minutes.

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use server::AppState;

use crate::delegated::{base_with_anna, call, data_dir, delegated, result, send, start};

async fn books(s: &AppState, anna: &str) -> (Value, Value) {
    let org = result(
        call(
            s,
            Some(anna),
            "catalog.save",
            json!({"type": "organization", "item": {"name": "ТОВ «Другий погляд»", "data": {
                "edrpou": "14360570", "vatPayer": false, "taxSystem": "GENERAL"}}}),
        )
        .await,
    )["id"]
        .clone();
    let landlord = result(
        call(
            s,
            Some(anna),
            "catalog.save",
            json!({"type": "counterparty", "item": {"name": "ТОВ «Орендодавець»",
                   "data": {"kind": "LEGAL", "edrpou": "43000009"}}}),
        )
        .await,
    )["id"]
        .clone();
    (org, landlord)
}

/// A manual operation of `n` entries Дт 92 Кт 685 of 1.00 each.
fn manual_n(org: &Value, landlord: &Value, n: usize) -> Value {
    let entries: Vec<Value> = (0..n)
        .map(|_| json!({"dr": "92", "cr": "685", "crSub1": landlord, "amount": "1.00"}))
        .collect();
    json!({"type": "manual_operation", "org": org, "date": "2026-03-20", "header": {},
           "comment": "Другий погляд", "tables": {"entries": entries}})
}

/// A batch of dry runs, each under the size limit and as many as the count allows, is one message:
/// it is let through once, while the queue-time budget is still unused, and then holds the queue
/// for all of them. A user's small write behind it must not be rejected (`write_wait` 3 s).
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn second_look_a_batch_at_the_size_bound_does_not_hold_the_queue() {
    let dir = data_dir();
    let s = start(dir.path());
    s.services().pool.set_limits(server::PoolLimits {
        write_wait: Duration::from_secs(3),
        ..server::PoolLimits::default()
    });
    let (_, anna, _) = base_with_anna(&s, "Другий погляд: пакет").await;
    let (org, landlord) = books(&s, &anna).await;
    let t = delegated(&s, &anna, "READ").await;
    let doc = manual_n(&org, &landlord, 6000);
    let params = json!({"doc": doc, "post": true, "dryRun": true});
    let one = params.to_string().len();
    assert!(
        one < 512 * 1024,
        "{one} bytes: under the size of one dry run"
    );
    let batch: Vec<Value> = (0..20)
        .map(|i| json!({"jsonrpc": "2.0", "id": i, "method": "doc.save", "params": params}))
        .collect();
    let task = {
        let (s, t) = (s.clone(), t.clone());
        tokio::spawn(async move { send(&s, Some(&t), Value::Array(batch)).await })
    };
    tokio::time::sleep(Duration::from_millis(2500)).await;
    let w = call(
        &s,
        Some(&anna),
        "doc.save",
        json!({"doc": manual_n(&org, &landlord, 1)}),
    )
    .await;
    let answers = task.await.unwrap();
    // One dry run a message: the batch is refused whole before the queue, none of it ran.
    let answers = answers.as_array().cloned().unwrap_or_default();
    assert_eq!(answers.len(), 20);
    assert!(
        answers.iter().all(|a| a["error"]["code"] == 1001),
        "{answers:#?}"
    );
    assert!(
        w.get("error").is_none(),
        "the person's small write behind a batch of dry runs of a token of reading: {w:#}"
    );
}

/// When a client disconnects while its dry run is running, the key's «runs» mark lasts until the
/// run ends (another message of the key meanwhile gets 1009 immediately) and is removed then, not
/// kept forever.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn second_look_the_mark_of_a_gone_client_is_taken_off() {
    let dir = data_dir();
    let s = start(dir.path());
    let (_, anna, _) = base_with_anna(&s, "Другий погляд: обрив").await;
    let (org, landlord) = books(&s, &anna).await;
    let t = delegated(&s, &anna, "READ").await;
    let big = json!({"jsonrpc": "2.0", "id": 1, "method": "doc.save",
                     "params": {"doc": manual_n(&org, &landlord, 5000), "post": true, "dryRun": true}})
    .to_string();
    let gone = tokio::time::timeout(
        Duration::from_millis(100),
        s.dispatch_as(big, crate::delegated::caller(Some(&t))),
    )
    .await;
    assert!(gone.is_err(), "the dry run ended within 100 ms");
    let small = json!({"doc": manual_n(&org, &landlord, 1), "post": true, "dryRun": true});
    let at_once = call(&s, Some(&t), "doc.save", small.clone()).await;
    let started = Instant::now();
    let mut again = at_once.clone();
    while again.get("error").is_some() && started.elapsed() < Duration::from_secs(20) {
        tokio::time::sleep(Duration::from_millis(200)).await;
        again = call(&s, Some(&t), "doc.save", small.clone()).await;
    }
    assert_eq!(at_once["error"]["code"], 1009, "{at_once:#}");
    assert!(again.get("result").is_some(), "the mark stayed: {again:#}");
}

/// One dry run per message: the second dry run is found wherever it is (among reads at the start,
/// middle or end, with the same `id` as the first, or as a notification beside a request). A nested
/// array runs nothing, and two parallel messages of one key run into «one at a time». Nothing of a
/// rejected message runs (checked by the document count).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn third_look_one_dry_run_a_message_whatever_its_shape() {
    let dir = data_dir();
    let s = start(dir.path());
    let (_, anna, _) = base_with_anna(&s, "Третій погляд").await;
    let (org, landlord) = books(&s, &anna).await;
    let t = delegated(&s, &anna, "READ").await;
    s.services().dry_runs.set_per_minute(600);
    s.services().dry_runs.set_budget(Duration::from_secs(60));
    let dry = json!({"doc": manual_n(&org, &landlord, 1), "post": true, "dryRun": true});
    let req = |id: Value, method: &str, params: Value| json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
    let list = |id: i64| req(json!(id), "doc.list", json!({"limit": 1}));
    let save = |id: Value| req(id, "doc.save", dry.clone());
    let notify = json!({"jsonrpc": "2.0", "method": "doc.save", "params": dry});
    let refused_whole = |answers: &Value| {
        answers
            .as_array()
            .is_some_and(|a| !a.is_empty() && a.iter().all(|x| x["error"]["code"] == 1001))
    };
    for (label, batch) in [
        (
            "reads, dry at the start and the end",
            json!([save(json!(1)), list(2), list(3), save(json!(4))]),
        ),
        (
            "dry in the middle",
            json!([list(1), save(json!(2)), list(3), save(json!(4)), list(5)]),
        ),
        ("the same id", json!([save(json!(9)), save(json!(9))])),
        (
            "a notification beside a request",
            json!([save(json!(1)), notify.clone()]),
        ),
        (
            "a notification first",
            json!([notify.clone(), list(2), save(json!(3))]),
        ),
    ] {
        let answers = send(&s, Some(&t), batch).await;
        assert!(refused_whole(&answers), "{label}: {answers:#}");
        assert_eq!(
            answers[0]["error"]["data"]["messages"][0]["code"], "TOO_MANY_ITEMS",
            "{label}: {answers:#}"
        );
    }
    // Two notifications alone: no response, nothing runs.
    let out = s
        .dispatch_as(
            json!([notify.clone(), notify.clone()]).to_string(),
            crate::delegated::caller(Some(&t)),
        )
        .await;
    assert!(out.changes.is_empty(), "{:?}", out.response);
    // In a nested array each inner array is an invalid request, and nothing runs.
    let nested = send(
        &s,
        Some(&t),
        json!([[save(json!(1)), save(json!(2))], [save(json!(3))]]),
    )
    .await;
    assert!(
        nested
            .as_array()
            .is_some_and(|a| a.iter().all(|x| x.get("error").is_some())),
        "{nested:#}"
    );
    // One dry run among reads: refused whole too, a dry run alone passes.
    let one = send(&s, Some(&t), json!([list(1), save(json!(2)), list(3)])).await;
    assert!(refused_whole(&one), "{one:#}");
    assert_eq!(
        result(call(&s, Some(&t), "doc.save", dry.clone()).await)["dryRun"],
        true
    );
    // Of two concurrent messages of one key, one runs and the other gets 1009 immediately.
    let big = json!({"doc": manual_n(&org, &landlord, 4000), "post": true, "dryRun": true});
    let (a, b) = tokio::join!(
        call(&s, Some(&t), "doc.save", big.clone()),
        call(&s, Some(&t), "doc.save", big.clone())
    );
    let codes = [&a, &b].map(|v| {
        v.get("result")
            .map_or(v["error"]["code"].clone(), |_| json!("ok"))
    });
    assert!(
        codes.contains(&json!("ok")) && codes.contains(&json!(1009)),
        "{codes:?}"
    );
    // None of that was written.
    let total =
        result(call(&s, Some(&anna), "doc.list", json!({"limit": 1})).await)["total"].clone();
    assert_eq!(total, 0, "a refused message ran");
}

/// One dry run makes the route of the whole message a write (the route of a message is the
/// strongest of its calls), so the reads beside it also run in the write lease. A batch of one
/// small dry run and many reads must not hold the queue so long that a user's small write behind it
/// is rejected (`write_wait` 3 s).
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn third_look_reads_beside_one_dry_run_do_not_hold_the_queue() {
    let dir = data_dir();
    let s = start(dir.path());
    s.services().pool.set_limits(server::PoolLimits {
        write_wait: Duration::from_secs(3),
        ..server::PoolLimits::default()
    });
    let (_, anna, _) = base_with_anna(&s, "Третій погляд: читання").await;
    let (org, landlord) = books(&s, &anna).await;
    // A large document of the user's for the reads.
    let big = result(
        call(
            &s,
            Some(&anna),
            "doc.save",
            json!({"doc": manual_n(&org, &landlord, 3000)}),
        )
        .await,
    )["id"]
        .clone();
    let t = delegated(&s, &anna, "READ").await;
    let mut batch = vec![json!({"jsonrpc": "2.0", "id": 0, "method": "doc.save",
        "params": {"doc": manual_n(&org, &landlord, 1), "post": true, "dryRun": true}})];
    for i in 1..=300 {
        batch.push(json!({"jsonrpc": "2.0", "id": i, "method": "doc.get", "params": {"id": big}}));
    }
    let task = {
        let (s, t) = (s.clone(), t.clone());
        tokio::spawn(async move {
            let started = Instant::now();
            let answers = send(&s, Some(&t), Value::Array(batch)).await;
            (started.elapsed(), answers)
        })
    };
    tokio::time::sleep(Duration::from_millis(1000)).await;
    let w = call(
        &s,
        Some(&anna),
        "doc.save",
        json!({"doc": manual_n(&org, &landlord, 1)}),
    )
    .await;
    let (took, answers) = task.await.unwrap();
    let ran = answers
        .as_array()
        .map(|a| a.iter().filter(|x| x.get("result").is_some()).count())
        .unwrap_or(0);
    assert!(
        w.get("error").is_none(),
        "the person's small write behind one dry run and {ran} reads that took {took:?}: {w:#}"
    );
}

/// A dry run is its own message: a dry run as a notification beside another notification, a dry run
/// beside an invalid item, a dry run with positional params beside nothing — none of them runs a
/// dry run in a lease with anything else; a dry run alone in a one-item batch runs.
#[tokio::test]
async fn fourth_look_nothing_shares_the_lease_of_a_dry_run() {
    let dir = data_dir();
    let s = start(dir.path());
    let (_, anna, _) = base_with_anna(&s, "Четвертий погляд").await;
    let (org, landlord) = books(&s, &anna).await;
    let t = delegated(&s, &anna, "READ").await;
    s.services().dry_runs.set_per_minute(600);
    let dry = json!({"doc": manual_n(&org, &landlord, 1), "post": true, "dryRun": true});
    let notify =
        |method: &str, params: Value| json!({"jsonrpc": "2.0", "method": method, "params": params});
    // Two notifications, the dry run and a read, are refused before the plan: no response, and
    // nothing runs.
    let out = s
        .dispatch_as(
            json!([
                notify("doc.save", dry.clone()),
                notify("doc.list", json!({"limit": 1}))
            ])
            .to_string(),
            crate::delegated::caller(Some(&t)),
        )
        .await;
    assert!(out.changes.is_empty(), "{:?}", out.response);
    // After the rejected batch the key is not left «running» and its count is untouched, so a dry
    // run alone passes at once (below). A dry run beside an invalid item is rejected whole.
    let answers = send(
        &s,
        Some(&t),
        json!([{"jsonrpc": "2.0", "id": 1, "method": "doc.save", "params": dry}, {"foo": 1}]),
    )
    .await;
    assert!(
        answers
            .as_array()
            .is_some_and(|a| a.iter().all(|x| x.get("error").is_some())),
        "{answers:#}"
    );
    assert!(
        answers
            .as_array()
            .is_some_and(|a| a.iter().all(|x| x.get("result").is_none())),
        "{answers:#}"
    );
    // A dry run alone in a batch of one runs.
    let one = send(
        &s,
        Some(&t),
        json!([{"jsonrpc": "2.0", "id": 1, "method": "doc.save", "params": dry}]),
    )
    .await;
    assert_eq!(one[0]["result"]["dryRun"], true, "{one:#}");
    let total =
        result(call(&s, Some(&anna), "doc.list", json!({"limit": 1})).await)["total"].clone();
    assert_eq!(total, 0, "a dry run wrote");
}
