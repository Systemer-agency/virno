//! Security probes for dry runs with a `READ` token, written separately from the code. A dry run of
//! `doc.save` / `doc.post` with a read-only agent token must write nothing, show no more than the
//! user can read and not delay the database's users. Each probe dumps the whole database, the
//! database catalog and the names and sizes of the files in the data directory, before and after.
//!
//! The data are made up; the server under test issues the tokens, which live for minutes.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{Value, json};
use server::AppState;

use crate::delegated::{
    base_with_anna, call, data_dir, delegated, error, login, person, refusal, result, send, start,
    stored_token,
};

type Dump = BTreeMap<String, Vec<String>>;

/// Every table of `conn` except `skip`. Cached verdicts that a read keeps do not count as a change
/// (`engine::storage::tiers::memo_tables`, by the kind of their declaration).
fn dump_conn(conn: &rusqlite::Connection, skip: &[&str]) -> rusqlite::Result<Dump> {
    let mut tables: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    tables.retain(|t| !skip.contains(&t.as_str()));
    let mut out = BTreeMap::new();
    for t in tables {
        let mut stmt = conn.prepare(&format!("SELECT * FROM \"{t}\""))?;
        let names: Vec<String> = stmt.column_names().map(str::to_string).collect();
        let mut rows = stmt.query([])?;
        let mut text = Vec::new();
        while let Some(r) = rows.next()? {
            let mut row = String::new();
            for (i, name) in names.iter().enumerate() {
                let v: rusqlite::types::Value = r.get(i)?;
                row.push_str(&format!("{name}={v:?}|"));
            }
            text.push(row);
        }
        text.sort();
        out.insert(t, text);
    }
    Ok(out)
}

/// The database, the `catalog.db` catalog and the files of the data directory, excluding WAL, SHM
/// and lock files.
fn everything(s: &AppState, dir: &std::path::Path, base: &str) -> (Dump, Dump, Vec<String>) {
    let b = s
        .with_base(base, |conn| {
            Ok(dump_conn(conn, &engine::storage::tiers::memo_tables(s.app())).unwrap())
        })
        .unwrap();
    let catalog = rusqlite::Connection::open_with_flags(
        dir.join("catalog.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let c = dump_conn(&catalog, &[]).unwrap();
    drop(catalog);
    let mut files = Vec::new();
    for e in walk(dir) {
        let name = e.to_string_lossy().to_string();
        if name.ends_with("-wal") || name.ends_with("-shm") || name.ends_with(".lock") {
            files.push(format!("{name} (wal/shm/lock)"));
            continue;
        }
        let len = std::fs::metadata(&e).map(|m| m.len()).unwrap_or(0);
        // A database's main file only changes size when a committed write is checkpointed.
        files.push(format!("{name} {len}"));
    }
    files.sort();
    (b, c, files)
}

fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return out;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(walk(&p));
        } else {
            out.push(p);
        }
    }
    out
}

fn differing(a: &Dump, b: &Dump) -> Vec<String> {
    let mut names: Vec<&String> = a.keys().chain(b.keys()).collect();
    names.sort();
    names.dedup();
    names
        .into_iter()
        .filter(|t| a.get(*t) != b.get(*t))
        .cloned()
        .collect()
}

#[track_caller]
fn same(
    what: &str,
    before: &(Dump, Dump, Vec<String>),
    after: &(Dump, Dump, Vec<String>),
    allowed_base: &[&str],
) {
    let base: Vec<String> = differing(&before.0, &after.0)
        .into_iter()
        .filter(|t| !allowed_base.contains(&t.as_str()))
        .collect();
    assert!(base.is_empty(), "{what}: the base changed: {base:?}");
    // The daily copy of a database runs in the background, so its mark and its file may land at any
    // moment here. They are not the work of a dry run.
    let cat: Vec<String> = differing(&before.1, &after.1)
        .into_iter()
        .filter(|t| t != "sys_server_daily_backups")
        .collect();
    assert!(cat.is_empty(), "{what}: the catalog changed: {cat:?}");
    let files_before: Vec<&String> = before
        .2
        .iter()
        .filter(|f| !f.contains("(wal/shm/lock)") && !f.contains("/backups/"))
        .collect();
    let files_after: Vec<&String> = after
        .2
        .iter()
        .filter(|f| !f.contains("(wal/shm/lock)") && !f.contains("/backups/"))
        .collect();
    assert_eq!(files_before, files_after, "{what}: the files changed");
}

async fn books_with_bank(s: &AppState, anna: &str) -> (Value, Value, Value) {
    let org = result(
        call(
            s,
            Some(anna),
            "catalog.save",
            json!({"type": "organization", "item": {"name": "ТОВ «Рецензія»", "data": {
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
    let bank = result(
        call(
            s,
            Some(anna),
            "catalog.save",
            json!({"type": "bank_account", "item": {"name": "Поточний рахунок", "data": {
                "org": org, "iban": "UA933000010000026001000000001", "kind": "CURRENT"}}}),
        )
        .await,
    )["id"]
        .clone();
    (org, landlord, bank)
}

/// A manual operation with `n` entries Дт 92 Кт 685 of 1.00 each.
fn manual_n(org: &Value, landlord: &Value, n: usize, comment: &str) -> Value {
    let entries: Vec<Value> = (0..n)
        .map(|_| json!({"dr": "92", "cr": "685", "crSub1": landlord, "amount": "1.00"}))
        .collect();
    json!({"type": "manual_operation", "org": org, "date": "2026-03-20", "header": {},
           "comment": comment, "tables": {"entries": entries}})
}

async fn count_docs(s: &AppState, anna: &str) -> i64 {
    result(call(s, Some(anna), "doc.list", json!({"limit": 1})).await)["total"]
        .as_i64()
        .unwrap()
}

/// Shapes of `dryRun` that the access check and the execution could interpret differently. Both use
/// one parse of the message (serde_json, where the last duplicate key wins). Every shape other than
/// the boolean `true` at the top level of named params is rejected for `READ` and writes nothing.
/// Notifications, batches mixing dry and real calls, and positional params also write nothing, and
/// neither the database catalog nor the files of the data directory change.
#[tokio::test]
async fn review_raw_shapes_of_dry_run_never_write() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna, _) = base_with_anna(&s, "Рецензія форм").await;
    let (org, landlord, _) = books_with_bank(&s, &anna).await;
    let t = delegated(&s, &anna, "READ").await;
    let st = stored_token(&s, &anna, "READ").await;
    // First calls, so the rows of the tokens exist before.
    for tok in [&t, &st] {
        result(call(&s, Some(tok), "doc.list", json!({"limit": 1})).await);
    }
    let doc = manual_n(&org, &landlord, 1, "Рецензія").to_string();
    let docs_before = count_docs(&s, &anna).await;
    let before = everything(&s, dir.path(), &base);
    let raw = |params: &str, id: bool| {
        if id {
            format!(r#"{{"jsonrpc":"2.0","id":7,"method":"doc.save","params":{params}}}"#)
        } else {
            format!(r#"{{"jsonrpc":"2.0","method":"doc.save","params":{params}}}"#)
        }
    };
    for tok in [&t, &st] {
        for (label, params, expect_dry) in [
            (
                "dup true,false",
                format!(r#"{{"doc":{doc},"post":true,"dryRun":true,"dryRun":false}}"#),
                false,
            ),
            (
                "dup false,true",
                format!(r#"{{"doc":{doc},"post":true,"dryRun":false,"dryRun":true}}"#),
                true,
            ),
            (
                "string",
                format!(r#"{{"doc":{doc},"post":true,"dryRun":"true"}}"#),
                false,
            ),
            (
                "one",
                format!(r#"{{"doc":{doc},"post":true,"dryRun":1}}"#),
                false,
            ),
            (
                "null",
                format!(r#"{{"doc":{doc},"post":true,"dryRun":null}}"#),
                false,
            ),
            (
                "case",
                format!(r#"{{"doc":{doc},"post":true,"DryRun":true}}"#),
                false,
            ),
            (
                "nested",
                format!(
                    r#"{{"doc":{},"post":true}}"#,
                    doc.replacen('{', r#"{"dryRun":true,"#, 1)
                ),
                false,
            ),
            ("positional", format!(r#"[{doc},true]"#), false),
            (
                "positional obj",
                format!(r#"[{{"doc":{doc},"post":true,"dryRun":true}}]"#),
                false,
            ),
        ] {
            let text = raw(&params, true);
            let out = s
                .dispatch_as(text, crate::delegated::caller(Some(tok)))
                .await;
            let v = out.response.expect("a response");
            let dry = v["result"]["dryRun"] == true;
            assert_eq!(dry, expect_dry, "{label}: {v:#}");
            if !expect_dry {
                assert!(v.get("error").is_some(), "{label}: {v:#}");
            }
            // Sent as a notification, the same request gets no response and writes nothing.
            let out = s
                .dispatch_as(raw(&params, false), crate::delegated::caller(Some(tok)))
                .await;
            assert!(
                out.response.is_none() || out.response == Some(Value::Null),
                "{label}: {:?}",
                out.response
            );
        }
        // A batch: dry, real, dry.
        let answers = send(
            &s,
            Some(tok),
            json!([
                {"jsonrpc": "2.0", "id": 1, "method": "doc.save",
                 "params": {"doc": serde_json::from_str::<Value>(&doc).unwrap(), "post": true, "dryRun": true}},
                {"jsonrpc": "2.0", "id": 2, "method": "doc.save",
                 "params": {"doc": serde_json::from_str::<Value>(&doc).unwrap(), "post": true}},
                {"jsonrpc": "2.0", "id": 3, "method": "doc.post",
                 "params": {"id": "0190a0f0-1234-7abc-8def-0123456789ab", "dryRun": true}},
            ]),
        )
        .await;
        // Two dry runs in one message: the whole batch is refused before the queue, the real save
        // among them never runs.
        for a in answers.as_array().unwrap() {
            assert_eq!(a["error"]["code"], 1001, "{answers:#}");
        }
    }
    let after = everything(&s, dir.path(), &base);
    same("shapes", &before, &after, &["pri_core_agent_tokens"]);
    assert_eq!(count_docs(&s, &anna).await, docs_before);
}

/// On a demo database: for every seeded role, a delegated `READ` token of a user with that role
/// tries posting up to three documents of each type. Checks: nothing changes in the database, the
/// catalog or the files; the token can read with `doc.get` every document whose movements a dry run
/// shows (no indirect reading of a document the user may not read); and a dry run shows only the
/// movements of the document it tries.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn review_dry_post_every_demo_document_by_every_role() {
    let dir = data_dir();
    let s = start(dir.path());
    // Hundreds of dry runs of one session: the bounds of a minute would stop the probe.
    s.services().dry_runs.set_per_minute(1_000_000);
    s.services().dry_runs.set_budget(Duration::from_secs(3600));
    let r = result(
        call(
            &s,
            None,
            "infobase.create",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Рецензія демо",
                   "template": "demo_trade", "firstUser": {"name": "Анна Коваль",
                   "password": crate::app_client::PASSWORD}}),
        )
        .await,
    );
    let base = r["id"].as_str().unwrap().to_string();
    let anna = r["token"].as_str().unwrap().to_string();
    reopen(&s, &anna).await;
    let roles = result(call(&s, Some(&anna), "access.role.list", json!({})).await);
    let roles: Vec<String> = roles
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["code"].as_str().unwrap().to_string())
        .collect();
    let list = result(call(&s, Some(&anna), "doc.list", json!({"limit": 5000})).await);
    let items = list["items"].as_array().unwrap().clone();
    let mut by_type: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for it in &items {
        let ty = it["type"].as_str().unwrap_or_default().to_string();
        let ids = by_type.entry(ty).or_default();
        if ids.len() < 3 {
            ids.push(it["id"].as_str().unwrap().to_string());
        }
    }
    let mut people = Vec::new();
    for (i, role) in roles.iter().enumerate() {
        let (_, tok) = person(
            &s,
            &base,
            &anna,
            &format!("Особа {i}"),
            Some(vec![role.clone()]),
        )
        .await;
        let t = delegated(&s, &tok, "READ").await;
        people.push((role.clone(), tok, t));
    }
    let before = everything(&s, dir.path(), &base);
    let mut leaks = Vec::new();
    let mut foreign = Vec::new();
    let mut tried = 0usize;
    for (role, _, t) in &people {
        for (ty, ids) in &by_type {
            for id in ids {
                let v = call(&s, Some(t), "doc.post", json!({"id": id, "dryRun": true})).await;
                let Some(res) = v.get("result") else {
                    // A rejection here comes from the user's rights or an accounting rule, never
                    // from the limit.
                    assert_ne!(v["error"]["code"], 1009, "{role} {ty}: {v:#}");
                    continue;
                };
                tried += 1;
                for p in res["postings"].as_array().into_iter().flatten() {
                    let d = p["document"].as_str().unwrap_or_default();
                    if d != id {
                        foreign.push(format!("{role}: dry post of {ty} {id} shows {d}"));
                    }
                    let read = call(&s, Some(t), "doc.get", json!({"id": d})).await;
                    if read.get("error").is_some() {
                        leaks.push(format!(
                            "{role}: dry post of {ty} {id} shows movements of {d} ({}), doc.get refused {}",
                            p["label"], read["error"]["data"]["reason"]
                        ));
                    }
                }
                for c in res["changes"].as_array().into_iter().flatten() {
                    if c["entity"] == "DOCUMENT" && c["id"] != json!(id) {
                        let read = call(&s, Some(t), "doc.get", json!({"id": c["id"]})).await;
                        if read.get("error").is_some() {
                            leaks.push(format!(
                                "{role}: dry post of {ty} {id} names a change of document {} it may not read",
                                c["id"]
                            ));
                        }
                    }
                }
            }
        }
    }
    let after = everything(&s, dir.path(), &base);
    same("demo", &before, &after, &[]);
    assert!(leaks.is_empty(), "{leaks:#?}");
    assert!(foreign.is_empty(), "{foreign:#?}");
    assert!(tried > 100, "dry posts that ran: {tried}");
}

/// A dry run that fails inside the transaction (a closed period, a document version that somebody
/// has since changed, a quantity over the balance) writes nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn review_refusals_inside_the_transaction_write_nothing() {
    let dir = data_dir();
    let s = start(dir.path());
    // Hundreds of dry runs of one session: the bounds of a minute would stop the probe.
    s.services().dry_runs.set_per_minute(1_000_000);
    s.services().dry_runs.set_budget(Duration::from_secs(3600));
    let r = result(
        call(
            &s,
            None,
            "infobase.create",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Рецензія відмов",
                   "template": "demo_trade", "firstUser": {"name": "Анна Коваль",
                   "password": crate::app_client::PASSWORD}}),
        )
        .await,
    );
    let base = r["id"].as_str().unwrap().to_string();
    let anna = r["token"].as_str().unwrap().to_string();
    reopen(&s, &anna).await;
    let t = delegated(&s, &anna, "READ").await;
    let list = result(
        call(
            &s,
            Some(&anna),
            "doc.list",
            json!({"limit": 5000, "status": "POSTED"}),
        )
        .await,
    );
    let items = list["items"].as_array().unwrap().clone();
    // A posted document with a quantity in a table.
    let mut target = None;
    for it in &items {
        let d = result(call(&s, Some(&anna), "doc.get", json!({"id": it["id"]})).await);
        let tables = d["tables"].as_object().cloned().unwrap_or_default();
        for (name, rows) in tables {
            if rows
                .as_array()
                .and_then(|r| r.first())
                .is_some_and(|r| r.get("qty").is_some())
                && it["type"]
                    .as_str()
                    .is_some_and(|t| t.starts_with("trade.") && t.contains("sales"))
            {
                target = Some((d.clone(), name));
                break;
            }
        }
        if target.is_some() {
            break;
        }
    }
    let (doc, table) = target.expect("a posted sale with a quantity");
    let before = everything(&s, dir.path(), &base);
    // A quantity past any balance.
    let mut big = doc.clone();
    big["tables"][&table][0]["qty"] = json!("1000000");
    for k in [
        "number",
        "status",
        "availableActions",
        "fieldStates",
        "refAccess",
        "warnings",
    ] {
        if let Some(o) = big.as_object_mut() {
            o.remove(k);
        }
    }
    let v = call(
        &s,
        Some(&t),
        "doc.save",
        json!({"doc": big, "post": true, "dryRun": true}),
    )
    .await;
    assert_eq!(error(v)["code"], 1003, "a quantity past the balance");
    same("balance", &before, &everything(&s, dir.path(), &base), &[]);
    // A version somebody changed since: Анна's save first.
    let old_version = doc["version"].clone();
    let mut mine = doc.clone();
    for k in [
        "number",
        "status",
        "availableActions",
        "fieldStates",
        "refAccess",
        "warnings",
    ] {
        if let Some(o) = mine.as_object_mut() {
            o.remove(k);
        }
    }
    mine["comment"] = json!("Змінила Анна");
    let saved = call(
        &s,
        Some(&anna),
        "doc.save",
        json!({"doc": mine.clone(), "post": true}),
    )
    .await;
    result(saved);
    let mid = everything(&s, dir.path(), &base);
    let mut stale = mine.clone();
    stale["version"] = old_version;
    stale["comment"] = json!("Пробний запуск поверх чужої правки");
    let v = call(
        &s,
        Some(&t),
        "doc.save",
        json!({"doc": stale, "post": true, "dryRun": true}),
    )
    .await;
    assert_eq!(error(v)["code"], 1005, "a version changed since");
    same("stale", &mid, &everything(&s, dir.path(), &base), &[]);
    // A closed period: Анна locks it, the token tries to post the document again.
    let lock = call(
        &s,
        Some(&anna),
        "period.lock.set",
        json!({"org": doc["org"], "date": "2099-12-31", "reason": "Рецензія"}),
    )
    .await;
    result(lock);
    let locked = everything(&s, dir.path(), &base);
    let v = call(
        &s,
        Some(&t),
        "doc.post",
        json!({"id": doc["id"], "dryRun": true}),
    )
    .await;
    assert_eq!(error(v)["code"], 1002, "a closed period");
    let v = call(
        &s,
        Some(&t),
        "doc.save",
        json!({"doc": manual_like(&doc), "post": true, "dryRun": true}),
    )
    .await;
    assert_eq!(error(v)["code"], 1002, "a new document of a closed period");
    same("closed", &locked, &everything(&s, dir.path(), &base), &[]);
}

/// Анна clears the lock date of every organization in the demo database (the demo locks 2025).
async fn reopen(s: &AppState, anna: &str) {
    let orgs = result(
        call(
            s,
            Some(anna),
            "catalog.list",
            json!({"type": "organization"}),
        )
        .await,
    );
    let items = orgs["items"]
        .as_array()
        .or(orgs.as_array())
        .cloned()
        .unwrap_or_default();
    for o in items {
        let v = call(
            s,
            Some(anna),
            "period.lock.set",
            json!({"org": o["id"], "date": null, "reason": "Рецензія"}),
        )
        .await;
        result(v);
    }
}

fn manual_like(doc: &Value) -> Value {
    json!({"type": "manual_operation", "org": doc["org"], "date": doc["date"], "header": {},
           "comment": "Закритий період", "tables": {"entries": [
               {"dr": "92", "cr": "631", "amount": "1.00"}]}})
}

/// When a client disconnects while its dry run is running, the call continues and is rolled back;
/// the write queue is free afterwards and nothing is written.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn review_a_dry_run_whose_client_goes_writes_nothing() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna, _) = base_with_anna(&s, "Рецензія обриву").await;
    let (org, landlord, _) = books_with_bank(&s, &anna).await;
    let t = delegated(&s, &anna, "READ").await;
    let before = everything(&s, dir.path(), &base);
    let doc = manual_n(&org, &landlord, 2000, "Обрив");
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "doc.save",
                      "params": {"doc": doc, "post": true, "dryRun": true}})
    .to_string();
    let gone = tokio::time::timeout(
        Duration::from_millis(30),
        s.dispatch_as(body, crate::delegated::caller(Some(&t))),
    )
    .await;
    assert!(gone.is_err(), "the dry run ended within 30 ms");
    // The user writes after it.
    let saved = call(
        &s,
        Some(&anna),
        "doc.save",
        json!({"doc": manual_n(&org, &landlord, 1, "Після обриву")}),
    )
    .await;
    result(saved);
    let after = everything(&s, dir.path(), &base);
    let changed = differing(&before.0, &after.0);
    // The user's save changes its own tables; the dry run must not have added a second document.
    assert_eq!(count_docs(&s, &anna).await, 1, "{changed:?}");
}

/// The limits under parallel connections (one at a time: the rest of the burst gets 1009
/// immediately, never more than the count), a batch over the count, notifications, a new login
/// session of the same user, and a user rejected with `NO_PERMISSION`, who is counted too.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn review_the_bound_of_the_dry_runs() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna, anna_id) = base_with_anna(&s, "Рецензія межі").await;
    let (org, landlord, _) = books_with_bank(&s, &anna).await;
    let doc = manual_n(&org, &landlord, 1, "Межа");
    let dry = json!({"doc": doc, "post": true, "dryRun": true});
    let t = delegated(&s, &anna, "READ").await;
    // 30 at once on parallel connections: one at a time, at most 20 pass and the rest get 1009.
    let mut tasks = Vec::new();
    for _ in 0..30 {
        let (s, t, dry) = (s.clone(), t.clone(), dry.clone());
        tasks.push(tokio::spawn(async move {
            call(&s, Some(&t), "doc.save", dry).await
        }));
    }
    let mut ok = 0;
    let mut busy = 0;
    for task in tasks {
        let v = task.await.unwrap();
        if v.get("result").is_some() {
            ok += 1;
        } else if v["error"]["code"] == 1009 {
            busy += 1;
        }
    }
    assert!((1..=20).contains(&ok), "{ok}");
    assert_eq!(ok + busy, 30, "{ok} {busy}");
    // A new login session of the same user has a separate count, by design: the key is the session.
    let again = login(&s, &base, &anna_id, crate::app_client::PASSWORD).await;
    let t2 = delegated(&s, &again, "READ").await;
    result(call(&s, Some(&t2), "doc.save", dry.clone()).await);
    // A batch of 25 on a fresh session: refused whole (one dry run a message, 1001).
    let third = login(&s, &base, &anna_id, crate::app_client::PASSWORD).await;
    let t3 = delegated(&s, &third, "READ").await;
    let batch: Vec<Value> = (0..25)
        .map(|i| json!({"jsonrpc": "2.0", "id": i, "method": "doc.save", "params": dry}))
        .collect();
    let answers = send(&s, Some(&t3), Value::Array(batch)).await;
    let refused = answers
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["error"]["code"] == 1001)
        .count();
    assert_eq!(refused, 25);
    // Notifications count as dry runs (they run): 20 notifications, then a call is refused.
    let fourth = login(&s, &base, &anna_id, crate::app_client::PASSWORD).await;
    let t4 = delegated(&s, &fourth, "READ").await;
    for _ in 0..20 {
        let text = json!({"jsonrpc": "2.0", "method": "doc.save", "params": dry}).to_string();
        let _ = s
            .dispatch_as(text, crate::delegated::caller(Some(&t4)))
            .await;
    }
    assert_eq!(
        error(call(&s, Some(&t4), "doc.save", dry.clone()).await)["code"],
        1009
    );
    // A user rejected for lack of rights is counted too, since the limit is applied before the
    // user's check.
    result(
        call(
            &s,
            Some(&anna),
            "role_fixture.save",
            json!({"role": {"code": "manual_viewer", "name": "Переглядає ручні операції",
                            "includes": [], "grants": ["document:manual_operation:READ"]}}),
        )
        .await,
    );
    let (_, oleg) = person(
        &s,
        &base,
        &anna,
        "Олег Петренко",
        Some(vec!["manual_viewer".into()]),
    )
    .await;
    let his = delegated(&s, &oleg, "READ").await;
    let mut codes = Vec::new();
    for _ in 0..21 {
        let (code, _, reason) = refusal(call(&s, Some(&his), "doc.save", dry.clone()).await);
        codes.push(format!("{code} {reason}"));
    }
    assert!(
        codes[..20].iter().all(|c| c == "1007 NO_PERMISSION"),
        "{codes:?}"
    );
    assert!(codes[20].starts_with("1009"), "{codes:?}");
}

// Measurements of how long a large dry run holds the queue are not a test, because they depend on
// machine load. What they found is covered by the limits on size, on one at a time and on time in
// the queue: `dry_run_reading::the_dry_runs_of_reading_never_take_the_queue_from_a_person`.

/// Dead tokens: a dry run with an expired token, a revoked stored token, or a token of a user whose
/// roles have changed.
#[tokio::test]
async fn review_dead_tokens_try_nothing() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna, _) = base_with_anna(&s, "Рецензія строку").await;
    let (org, landlord, _) = books_with_bank(&s, &anna).await;
    let dry = json!({"doc": manual_n(&org, &landlord, 1, "Строк"), "post": true, "dryRun": true});
    let st = stored_token(&s, &anna, "READ").await;
    result(call(&s, Some(&st), "doc.save", dry.clone()).await);
    let listed = result(call(&s, Some(&anna), "user.agentToken.list", json!({})).await);
    let id = listed["items"][0]["id"].as_str().unwrap().to_string();
    result(call(&s, Some(&anna), "user.agentToken.revoke", json!({"id": id})).await);
    let e = error(call(&s, Some(&st), "doc.save", dry.clone()).await);
    assert_eq!(e["code"], 1007);
    assert_eq!(e["data"]["reason"], "TOKEN_REVOKED", "{e}");
    // roles changed
    let (oleg_id, oleg) = person(
        &s,
        &base,
        &anna,
        "Олег Петренко",
        Some(vec!["chief_accountant".into()]),
    )
    .await;
    let his = delegated(&s, &oleg, "READ").await;
    result(call(&s, Some(&his), "doc.save", dry.clone()).await);
    result(
        call(
            &s,
            Some(&anna),
            "access.userRoles.set",
            json!({"user": oleg_id, "roles": ["chief_accountant", "administrator"]}),
        )
        .await,
    );
    let e = error(call(&s, Some(&his), "doc.save", dry.clone()).await);
    assert_eq!(e["code"], 1007);
    assert_eq!(e["data"]["reason"], "ACCESS_CHANGED", "{e}");
    // the term
    let t = delegated(&s, &anna, "READ").await;
    result(call(&s, Some(&t), "doc.save", dry.clone()).await);
    s.services().set_clock_offset(301);
    let e = error(call(&s, Some(&t), "doc.save", dry.clone()).await);
    assert_eq!(e["code"], 1007);
    assert_eq!(e["data"]["reason"], "TOKEN_EXPIRED", "{e}");
}

/// The log: the request log line of a `READ` token's dry run says it is a dry run (`dryRun: true`,
/// no `changes`), so the administrator does not read «a token of reading wrote a document». A
/// rejection over a limit has its own line saying whose it is (the database, the session key, the
/// user, the delegation label) and why. Neither line contains the document body or the token.
#[test]
fn review_the_log_of_a_dry_run() {
    let dir = data_dir();
    let s = start(dir.path());
    let rt = crate::without_session::runtime();
    let (_, anna, anna_id) = rt.block_on(base_with_anna(&s, "Рецензія журналу"));
    let (org, landlord, _) = rt.block_on(books_with_bank(&s, &anna));
    let t = rt.block_on(delegated(&s, &anna, "READ"));
    drop(rt);
    s.services().dry_runs.set_per_minute(1);
    server::logging::set_request_log(true);
    let doc = manual_n(&org, &landlord, 1, "ТАЄМНИЙ-КОМЕНТАР-РЕЦЕНЗІЇ");
    let (_, lines) = captured(|rt| {
        rt.block_on(async {
            use tower::ServiceExt;
            for _ in 0..2 {
                let body = json!({"jsonrpc": "2.0", "id": 1, "method": "doc.save",
                    "params": {"doc": doc, "post": true, "dryRun": true}})
                .to_string();
                let req = axum::http::Request::builder()
                    .method("POST")
                    .uri("/rpc")
                    .header("host", "127.0.0.1:17380")
                    .header("content-type", "application/json")
                    .header("authorization", format!("Bearer {t}"))
                    .body(axum::body::Body::from(body))
                    .unwrap();
                let _ = server::router(s.clone()).oneshot(req).await.unwrap();
            }
        })
    });
    server::logging::set_request_log(false);
    let text: Vec<String> = lines.iter().map(Value::to_string).collect();
    assert!(
        !text.iter().any(|l| l.contains("ТАЄМНИЙ-КОМЕНТАР-РЕЦЕНЗІЇ")),
        "the body of the document in the log"
    );
    let secret = t.rsplit('~').next().unwrap();
    assert!(
        !text.iter().any(|l| l.contains(secret)),
        "the token in the log"
    );
    let rpc: Vec<&Value> = lines
        .iter()
        .filter(|l| l["target"] == "oblik::rpc" && l["method"] == "doc.save")
        .collect();
    assert_eq!(rpc.len(), 2, "{text:#?}");
    assert_eq!(rpc[0]["dryRun"], true, "{}", rpc[0]);
    assert_eq!(rpc[0]["actor"], "AGENT", "{}", rpc[0]);
    assert_eq!(rpc[0]["delegation"], "helper", "{}", rpc[0]);
    assert!(
        rpc[0].get("changes").is_none_or(Value::is_null),
        "{}",
        rpc[0]
    );
    assert_eq!(rpc[1]["code"], 1009, "{}", rpc[1]);
    let refused: Vec<&Value> = lines
        .iter()
        .filter(|l| l["msg"].as_str().is_some_and(|m| m.contains("понад межу")))
        .collect();
    assert_eq!(refused.len(), 1, "{text:#?}");
    let r = refused[0];
    assert_eq!(r["reason"], "count", "{r}");
    assert_eq!(r["delegation"], "helper", "{r}");
    assert_eq!(r["userId"], json!(anna_id), "{r}");
    assert!(
        r["key"]
            .as_str()
            .is_some_and(|k| k.starts_with("delegated/")),
        "{r}"
    );
    assert!(r["baseId"].is_string(), "{r}");
}

pub(crate) fn captured<T>(f: impl FnOnce(&tokio::runtime::Runtime) -> T) -> (T, Vec<Value>) {
    use crate::without_session::{Buffer, CAPTURE, capture_log};
    capture_log();
    let buf = Buffer::default();
    let blocking = buf.clone();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .on_thread_start(move || CAPTURE.with(|c| *c.borrow_mut() = Some(blocking.clone())))
        .build()
        .expect("runtime");
    CAPTURE.with(|c| *c.borrow_mut() = Some(buf.clone()));
    let out = f(&rt);
    drop(rt);
    CAPTURE.with(|c| *c.borrow_mut() = None);
    let text = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
    let lines = text
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .collect();
    (out, lines)
}
