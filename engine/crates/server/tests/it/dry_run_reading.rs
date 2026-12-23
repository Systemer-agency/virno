//! Dry runs of saving and posting a document with a read-only agent token: the closed list
//! `x-dryRun: READ` (`doc.save`, `doc.post`). The parts that need a server are tested here: a dump
//! of the whole database before and after (nothing in the books, the journal, the feed, the
//! counters or the service rows changes, except the last-use time of a stored token, which is
//! named), the write queue and the limit on a token's dry runs, the user's rights, and the dry-run
//! response compared with what the user reads (through `/rpc`; likewise through a channel, tested
//! by the build that mounts one). The rule itself and the closed list are covered by engine unit
//! tests (`platform::api::access`), the route of every method under `dryRun` by
//! `rpc::tests::a_refusal_of_the_token_never_waits_for_the_write_queue`, and the accounting case by
//! an accounting scenario.
//!
//! The data are made up; the server under test issues the tokens, which live for minutes.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use server::AppState;

use crate::delegated::{
    base_with_anna, call, data_dir, delegated, error, person, refusal, result, send, start,
    stored_token,
};

/// The whole database `base`: every row of every table as text, grouped by table. `masked` lists
/// the columns whose values are left out, as `(table, column)`.
fn dump(s: &AppState, base: &str, masked: &[(&str, &str)]) -> BTreeMap<String, Vec<String>> {
    s.with_base(base, |conn| {
        let tables: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")?
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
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
                    if masked.contains(&(t.as_str(), name.as_str())) {
                        row.push_str(&format!("{name}=…|"));
                    } else {
                        row.push_str(&format!("{name}={v:?}|"));
                    }
                }
                text.push(row);
            }
            text.sort();
            out.insert(t, text);
        }
        Ok(out)
    })
    .unwrap()
}

/// The tables whose rows differ between two dumps.
fn differing(a: &BTreeMap<String, Vec<String>>, b: &BTreeMap<String, Vec<String>>) -> Vec<String> {
    let mut names: Vec<&String> = a.keys().chain(b.keys()).collect();
    names.sort();
    names.dedup();
    names
        .into_iter()
        .filter(|t| a.get(*t) != b.get(*t))
        .cloned()
        .collect()
}

/// An organization with a valid EDRPOU and a counterparty, made by Анна: `(org, landlord)`.
async fn books(s: &AppState, anna: &str) -> (Value, Value) {
    let (org, landlord, _) = books_with_bank(s, anna).await;
    (org, landlord)
}

/// [`books`] and a current account of the organization: `(org, landlord, bank)`.
async fn books_with_bank(s: &AppState, anna: &str) -> (Value, Value, Value) {
    let org = result(
        call(
            s,
            Some(anna),
            "catalog.save",
            json!({"type": "organization", "item": {"name": "ТОВ «Пробний запуск»", "data": {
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
    // 311 moves the register of the money: the entries name the bank account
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

/// A manual operation Дт 311 (`bank`) Кт 685 (`landlord`) for `amount`; it also writes to the money
/// register. Without `bank`, posting rejects it inside the transaction (1001 `BUSINESS_RULE`),
/// after the document has been written there.
fn money(org: &Value, landlord: &Value, bank: Option<&Value>, amount: &str) -> Value {
    let mut entry = json!({"dr": "311", "cr": "685", "crSub1": landlord, "amount": amount});
    if let Some(b) = bank {
        entry["drSub1"] = b.clone();
    }
    json!({"type": "manual_operation", "org": org, "date": "2026-03-25", "header": {},
           "comment": "Повернення від орендодавця", "tables": {"entries": [entry]}})
}

/// A manual operation Дт 92 Кт 685 (the counterparty `landlord`) of `amount`, without one when
/// `None`.
fn manual(org: &Value, landlord: &Value, date: &str, amount: Option<&str>) -> Value {
    let mut entry = json!({"dr": "92", "cr": "685", "crSub1": landlord});
    if let Some(a) = amount {
        entry["amount"] = json!(a);
    }
    json!({"type": "manual_operation", "org": org, "date": date, "header": {},
           "comment": "Оренда березня", "tables": {"entries": [entry]}})
}

/// Анна saves a manual operation without posting it: `(id, number)`.
async fn draft(s: &AppState, anna: &str, org: &Value, landlord: &Value) -> (String, String) {
    let saved = result(
        call(
            s,
            Some(anna),
            "doc.save",
            json!({"doc": manual(org, landlord, "2026-03-10", Some("1000.00"))}),
        )
        .await,
    );
    assert_eq!(saved["status"], "DRAFT", "{saved:#}");
    (
        saved["id"].as_str().unwrap().to_string(),
        saved["number"].as_str().unwrap_or_default().to_string(),
    )
}

/// The dry run response matches what `rpc.discover` describes (`DryRunAnswer`), key by key: an
/// unknown or missing key is an error.
async fn described(s: &AppState, answer: &Value, what: &str) {
    let doc = result(call(s, None, "rpc.discover", json!({})).await);
    let root = json!({
        "$ref": "#/components/schemas/DryRunAnswer",
        "components": {"schemas": doc["components"]["schemas"]},
    });
    let validator = jsonschema::options()
        .with_draft(jsonschema::Draft::Draft201909)
        .build(&root)
        .unwrap_or_else(|e| panic!("the schema of a dry run: {e}"));
    let errors: Vec<String> = validator
        .iter_errors(answer)
        .take(5)
        .map(|e| format!("{e} at {}", e.instance_path()))
        .collect();
    assert!(errors.is_empty(), "{what}: {}", errors.join("; "));
    // Tests the guard itself: a key in another case is not the described one.
    let mut wrong = answer.clone();
    if let Some(p) = wrong["postings"][0].as_object_mut()
        && let Some(id) = p.remove("document")
    {
        p.insert("DOCUMENT".into(), id);
    }
    assert!(!validator.is_valid(&wrong), "{what}: a wrong key passes");
}

/// The GL rows of a response as the user reads them: account, subaccounts, amount.
fn gl(rows: &Value) -> Vec<Value> {
    rows.as_array()
        .unwrap_or_else(|| panic!("GL rows: {rows:#}"))
        .iter()
        .map(|r| {
            json!({"dr": r["dr"], "drSub": r["drSub"], "cr": r["cr"], "crSub": r["crSub"],
                   "amount": r["amount"], "content": r["content"]})
        })
        .collect()
}

/// The exact error text of a rejection for a token's access level.
fn read_only(method: &str) -> String {
    format!(
        "Токен агента дає лише читання (READ), а метод «{method}» записує (x-effect LEDGER). Попросіть людину видати токен з доступом WRITE"
    )
}

/// A dry run with a `READ` token (successful ones and one that fails its check inside the
/// transaction, alone and in a rejected batch, by a delegated and by a stored token) leaves the
/// whole database as it was: the documents, the movements and entries, the number counters, the
/// change journal, the `changes.since` feed, the stored responses, the sessions and the tokens. The
/// one service write is named: the stored token gets its last-use time
/// (`pri_core_agent_tokens.last_used_at`, which every call with a stored token writes «if free»; it
/// is not a book record and is not journaled). The delegated token writes nothing at all. The same
/// call without `dryRun` is rejected. The next number of a document Анна saves follows her draft.
#[tokio::test]
async fn a_dry_run_of_a_token_of_reading_changes_nothing() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna, _) = base_with_anna(&s, "Пробний запуск").await;
    let (org, landlord, bank) = books_with_bank(&s, &anna).await;
    let (draft, number) = draft(&s, &anna, &org, &landlord).await;
    let mine = delegated(&s, &anna, "READ").await;
    let stored = stored_token(&s, &anna, "READ").await;
    // A first call of each, so the rows they have are there before.
    for t in [&mine, &stored] {
        result(call(&s, Some(t), "doc.get", json!({"id": draft})).await);
    }
    let feed = result(call(&s, Some(&anna), "changes.since", json!({})).await);
    let used = [("pri_core_agent_tokens", "last_used_at")];
    let first = dump(&s, &base, &[]);
    let new = manual(&org, &landlord, "2026-03-20", Some("1000.00"));
    let broken = manual(&org, &landlord, "2026-03-20", None);
    let cash = money(&org, &landlord, Some(&bank), "300.00");
    let no_bank = money(&org, &landlord, None, "300.00");
    for (t, delegated) in [(&mine, true), (&stored, false)] {
        let before = dump(&s, &base, &[]);
        let before_masked = dump(&s, &base, &used);
        // A document that moves a register too.
        let moved = result(
            call(
                &s,
                Some(t),
                "doc.save",
                json!({"doc": cash, "post": true, "dryRun": true}),
            )
            .await,
        );
        let registers = moved["postings"][0]["registers"].as_array().cloned();
        assert!(
            registers.is_some_and(|r| !r.is_empty()),
            "a movement of a register: {moved:#}"
        );
        // A new document saved and posted.
        let tried = result(
            call(
                &s,
                Some(t),
                "doc.save",
                json!({"doc": new, "post": true, "dryRun": true}),
            )
            .await,
        );
        assert_eq!(tried["dryRun"], true, "{tried:#}");
        assert_eq!(
            tried["postings"][0]["document"], tried["result"]["id"],
            "{tried:#}"
        );
        for (answer, what) in [(&moved, "a stock document"), (&tried, "a manual operation")] {
            assert!(answer["postings"][0].is_object(), "{answer:#}");
            described(&s, answer, what).await;
        }
        assert_eq!(tried["result"]["status"], "POSTED", "{tried:#}");
        assert_eq!(gl(&tried["postings"][0]["gl"]).len(), 1, "{tried:#}");
        assert_eq!(tried["postings"][0]["gl"][0]["amount"], "1000.00");
        // the draft posted
        let posted = result(
            call(
                &s,
                Some(t),
                "doc.post",
                json!({"id": draft, "dryRun": true}),
            )
            .await,
        );
        assert_eq!(posted["result"]["status"], "POSTED", "{posted:#}");
        // The draft changed and posted (a save of a stored document).
        let mut changed = manual(&org, &landlord, "2026-03-11", Some("1200.00"));
        changed["id"] = json!(draft);
        // The draft's version: saving a stored document names the version it changes.
        changed["version"] = json!(1);
        let resaved = result(
            call(
                &s,
                Some(t),
                "doc.save",
                json!({"doc": changed, "post": true, "dryRun": true}),
            )
            .await,
        );
        assert_eq!(resaved["postings"][0]["gl"][0]["amount"], "1200.00");
        // Dry runs that fail a check get the same rejections a user does: for the document body,
        // and for posting inside the transaction, after the document has been written there (it is
        // rolled back too).
        let e = error(
            call(
                &s,
                Some(t),
                "doc.save",
                json!({"doc": broken, "post": true, "dryRun": true}),
            )
            .await,
        );
        assert_eq!(e["code"], 1001, "{e:#}");
        let e = error(
            call(
                &s,
                Some(t),
                "doc.save",
                json!({"doc": no_bank, "post": true, "dryRun": true}),
            )
            .await,
        );
        assert_eq!(e["code"], 1001, "{e:#}");
        assert_eq!(e["data"]["messages"][0]["code"], "BUSINESS_RULE", "{e:#}");
        assert!(
            e["message"]
                .as_str()
                .unwrap()
                .contains("для рахунку 311 вкажіть банківський рахунок"),
            "{e:#}"
        );
        // A batch of both is rejected as a whole and nothing runs: one dry run per message.
        let answers = send(
            &s,
            Some(t),
            json!([
                {"jsonrpc": "2.0", "id": 1, "method": "doc.save",
                 "params": {"doc": new, "post": true, "dryRun": true}},
                {"jsonrpc": "2.0", "id": 2, "method": "doc.post",
                 "params": {"id": draft, "dryRun": true}},
            ]),
        )
        .await;
        assert_eq!(answers[0]["error"]["code"], 1001, "{answers:#}");
        assert_eq!(answers[1]["error"]["code"], 1001, "{answers:#}");
        // Without `dryRun` the call is still rejected, with the same code and text.
        for (method, params) in [
            ("doc.save", json!({"doc": new, "post": true})),
            ("doc.post", json!({"id": draft})),
            ("doc.post", json!({"id": draft, "dryRun": false})),
        ] {
            let e = error(call(&s, Some(t), method, params).await);
            assert_eq!(e["code"], 1007, "{e:#}");
            assert_eq!(e["message"], read_only(method), "{e:#}");
            assert_eq!(e["data"]["reason"], "READ_ONLY");
        }
        let after = dump(&s, &base, &[]);
        if delegated {
            // A delegated token changes no value in the database.
            assert!(
                differing(&before, &after).is_empty(),
                "the base changed: {:?}",
                differing(&before, &after)
            );
            assert_eq!(before, after);
        } else {
            // A stored token changes only its last-use time.
            let after_masked = dump(&s, &base, &used);
            assert!(
                differing(&before_masked, &after_masked).is_empty(),
                "the base changed: {:?}",
                differing(&before_masked, &after_masked)
            );
            assert_eq!(before_masked, after_masked);
            let changed = differing(&before, &after);
            assert!(
                changed.is_empty() || changed == ["pri_core_agent_tokens"],
                "{changed:?}"
            );
        }
    }
    let changed = differing(&first, &dump(&s, &base, &[]));
    assert!(
        changed.is_empty() || changed == ["pri_core_agent_tokens"],
        "{changed:?}"
    );
    // The change feed has nothing new.
    let polled = result(
        call(
            &s,
            Some(&anna),
            "changes.since",
            json!({"generation": feed["generation"], "cursor": feed["cursor"]}),
        )
        .await,
    );
    assert_eq!(polled["changes"], json!([]), "{polled:#}");
    assert_eq!(polled["cursor"], feed["cursor"], "{polled:#}");
    // The counter of the numbers: Анна's next document has the number after her draft.
    let next = result(
        call(
            &s,
            Some(&anna),
            "doc.save",
            json!({"doc": manual(&org, &landlord, "2026-03-21", Some("10.00"))}),
        )
        .await,
    );
    let n = |t: &str| -> u64 {
        t.chars()
            .filter(char::is_ascii_digit)
            .collect::<String>()
            .parse()
            .unwrap_or_else(|_| panic!("a number: {t}"))
    };
    assert_eq!(
        n(next["number"].as_str().unwrap()),
        n(&number) + 1,
        "{number} → {}",
        next["number"]
    );
    // The dump does see writes: the same document, saved and posted by Анна, changes the documents,
    // entries, movements, counters, journal and feed.
    let ready = dump(&s, &base, &[]);
    result(
        call(
            &s,
            Some(&anna),
            "doc.save",
            json!({"doc": cash, "post": true}),
        )
        .await,
    );
    let written = differing(&ready, &dump(&s, &base, &[]));
    for table in [
        "pri_core_documents",
        "pri_core_document_versions",
        "led_core_gl_entries",
        "led_core_reg_movements",
        "pri_core_numbering",
        "pri_core_audit_operations",
        "sys_core_change_feed",
    ] {
        assert!(written.iter().any(|t| t == table), "{table}: {written:?}");
    }
}

/// A token acts for its user and never has more rights. When the user's role can only read manual
/// operations, a dry run with a delegated or stored token is rejected with the user's rejection
/// (`NO_PERMISSION`), as without `dryRun`.
#[tokio::test]
async fn a_dry_run_of_reading_does_not_widen_the_person() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna, _) = base_with_anna(&s, "Права пробного запуску").await;
    let (org, landlord) = books(&s, &anna).await;
    let (draft, _) = draft(&s, &anna, &org, &landlord).await;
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
    // he reads the draft
    result(call(&s, Some(&oleg), "doc.get", json!({"id": draft})).await);
    let new = manual(&org, &landlord, "2026-03-20", Some("1000.00"));
    for t in [
        delegated(&s, &oleg, "READ").await,
        stored_token(&s, &oleg, "READ").await,
    ] {
        result(call(&s, Some(&t), "doc.get", json!({"id": draft})).await);
        for (method, params) in [
            (
                "doc.save",
                json!({"doc": new, "post": true, "dryRun": true}),
            ),
            ("doc.post", json!({"id": draft, "dryRun": true})),
            ("doc.save", json!({"doc": new, "post": true})),
        ] {
            let (code, kind, reason) = refusal(call(&s, Some(&t), method, params).await);
            assert_eq!(
                (code, kind.as_str(), reason.as_str()),
                (1007, "FORBIDDEN", "NO_PERMISSION"),
                "{method}"
            );
        }
    }
}

/// The threat «the answer gives more than reading»: the entries a dry run shows a `READ` token are
/// the ones `doc.movements.get` gives the same token once the user has posted the same document.
/// The token can already read them (`x-effect: NONE`, `READ` on the document type, which saving and
/// posting imply).
#[tokio::test]
async fn the_answer_of_a_dry_run_is_what_the_person_reads() {
    let dir = data_dir();
    let s = start(dir.path());
    let (_, anna, _) = base_with_anna(&s, "Відповідь пробного запуску").await;
    let (org, landlord, bank) = books_with_bank(&s, &anna).await;
    let t = delegated(&s, &anna, "READ").await;
    let doc = money(&org, &landlord, Some(&bank), "1000.00");
    let tried = result(
        call(
            &s,
            Some(&t),
            "doc.save",
            json!({"doc": doc, "post": true, "dryRun": true}),
        )
        .await,
    );
    let saved = result(
        call(
            &s,
            Some(&anna),
            "doc.save",
            json!({"doc": doc, "post": true}),
        )
        .await,
    );
    let read = result(
        call(
            &s,
            Some(&t),
            "doc.movements.get",
            json!({"id": saved["id"]}),
        )
        .await,
    );
    assert_eq!(gl(&tried["postings"][0]["gl"]), gl(&read["gl"]));
    assert!(
        read["registers"].as_array().is_some_and(|r| !r.is_empty()),
        "{read:#}"
    );
    assert_eq!(
        strip_ids(&tried["postings"][0]["registers"]),
        strip_ids(&read["registers"])
    );
    // The response's document matches the one the user then saved, except for its id and number.
    for field in ["type", "org", "date", "status", "header", "tables"] {
        assert_eq!(tried["result"][field], saved[field], "{field}");
    }
}

/// A dry run with a `READ` token waits in its database's write queue like any dry run (1009 after
/// `write_wait` while the queue is held, not the token's quick rejection). The dry-run limit
/// (`OBLIK_AGENT_DRY_RUNS`, here 3 a minute) counts per login session for a delegated token, so a
/// new token of the same session does not start over, and per token for a stored one. Past the
/// limit the call gets 1009 `BUSY` with `retryAfterMs` and a text saying why, immediately, before
/// the queue. A `WRITE` token of the same session shares its count (the limits apply to every dry
/// run of an agent), a user is not counted, another user has a separate count, and after a minute
/// the session may run dry runs again.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_dry_run_of_reading_waits_for_the_write_queue_and_is_bounded() {
    let dir = data_dir();
    let s = start(dir.path());
    s.services().pool.set_limits(server::PoolLimits {
        write_wait: Duration::from_millis(1500),
        ..server::PoolLimits::default()
    });
    s.services().dry_runs.set_per_minute(3);
    let (base, anna, _) = base_with_anna(&s, "Межа пробних запусків").await;
    let (org, landlord) = books(&s, &anna).await;
    let doc = manual(&org, &landlord, "2026-03-20", Some("1000.00"));
    let dry = json!({"doc": doc, "post": true, "dryRun": true});
    let mine = delegated(&s, &anna, "READ").await;
    // The dry run waits for the write queue (count: 1).
    let held = s
        .services()
        .pool
        .lease(&base, server::Route::Write)
        .await
        .expect("the write queue");
    let started = Instant::now();
    let e = error(call(&s, Some(&mine), "doc.save", dry.clone()).await);
    assert!(
        started.elapsed() >= Duration::from_millis(1400),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(
        (e["code"].as_i64(), e["data"]["kind"].as_str()),
        (Some(1009), Some("BUSY")),
        "{e:#}"
    );
    drop(held);
    // 2 and 3
    for _ in 0..2 {
        result(call(&s, Some(&mine), "doc.save", dry.clone()).await);
    }
    // The 4th is rejected immediately, even while the queue is held.
    let held = s
        .services()
        .pool
        .lease(&base, server::Route::Write)
        .await
        .expect("the write queue");
    let started = Instant::now();
    let e = error(call(&s, Some(&mine), "doc.save", dry.clone()).await);
    assert!(
        started.elapsed() < Duration::from_millis(1000),
        "{:?}",
        started.elapsed()
    );
    drop(held);
    assert_eq!(e["code"], 1009, "{e:#}");
    assert_eq!(e["data"]["kind"], "BUSY", "{e:#}");
    let wait = e["data"]["retryAfterMs"].as_u64().unwrap();
    assert!((1000..=60_000).contains(&wait), "{wait}");
    let text = e["message"].as_str().unwrap();
    assert!(
        text.starts_with("Забагато пробних запусків запису чи проведення документа з токеном агента лише для читання: не більше 3 за хвилину"),
        "{text}"
    );
    // A batch with a read and a dry run is rejected as a whole before it is counted, and nothing
    // runs.
    let answers = send(
        &s,
        Some(&mine),
        json!([
            {"jsonrpc": "2.0", "id": 1, "method": "doc.list", "params": {}},
            {"jsonrpc": "2.0", "id": 2, "method": "doc.post", "params": {"id": "0190a0f0-1234-7abc-8def-0123456789ab", "dryRun": true}},
        ]),
    )
    .await;
    assert_eq!(answers[0]["error"]["code"], 1001, "{answers:#}");
    assert_eq!(answers[1]["error"]["code"], 1001, "{answers:#}");
    // A read alone is not counted.
    result(call(&s, Some(&mine), "doc.list", json!({})).await);
    // A new token of the same session shares its count.
    let fresh = crate::delegated::delegated_for(&s, &anna, "READ", 200).await;
    assert_ne!(fresh, mine);
    assert_eq!(
        error(call(&s, Some(&fresh), "doc.save", dry.clone()).await)["code"],
        1009
    );
    // A stored token has its own count; a WRITE token of the same session shares the session's
    // count; the user is not counted.
    let stored = stored_token(&s, &anna, "READ").await;
    result(call(&s, Some(&stored), "doc.save", dry.clone()).await);
    let write = delegated(&s, &anna, "WRITE").await;
    assert_eq!(
        error(call(&s, Some(&write), "doc.save", dry.clone()).await)["code"],
        1009
    );
    for _ in 0..4 {
        result(call(&s, Some(&anna), "doc.save", dry.clone()).await);
    }
    // Another user has a separate count.
    let (_, oleg) = person(
        &s,
        &base,
        &anna,
        "Олег Петренко",
        Some(vec!["administrator".into()]),
    )
    .await;
    let his = delegated(&s, &oleg, "READ").await;
    result(call(&s, Some(&his), "doc.save", dry.clone()).await);
    // a minute later
    s.services().set_clock_offset(61);
    let later = delegated(&s, &anna, "READ").await;
    result(call(&s, Some(&later), "doc.save", dry.clone()).await);
}

/// `value` without the identifiers of the document and its rows (`recorder`, `id`, `source`): what
/// differs between a dry run and the document saved afterwards.
fn strip_ids(value: &Value) -> Value {
    match value {
        Value::Object(m) => Value::Object(
            m.iter()
                .filter(|(k, _)| !matches!(k.as_str(), "recorder" | "id" | "source" | "document"))
                .map(|(k, v)| (k.clone(), strip_ids(v)))
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(strip_ids).collect()),
        other => other.clone(),
    }
}

// ---- Limits on size, on running one at a time and on time in the write queue

/// A manual operation of `n` entries Дт 92 Кт 685 of 1.00 each.
fn manual_rows(org: &Value, landlord: &Value, n: usize) -> Value {
    let entries: Vec<Value> = (0..n)
        .map(|_| json!({"dr": "92", "cr": "685", "crSub1": landlord, "amount": "1.00"}))
        .collect();
    json!({"type": "manual_operation", "org": org, "date": "2026-03-20", "header": {},
           "comment": "Великий документ", "tables": {"entries": entries}})
}

/// A `READ` token sends large dry runs, three at once, while the user writes a small document with
/// a short `write_wait` (3 s). A document over the size limit (50 000 rows, 4 MB) is rejected
/// immediately, before the queue. Of three concurrent runs of a document under the limit (5 000
/// rows), one runs and two get 1009 immediately, and the user's write succeeds.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn the_dry_runs_of_reading_never_take_the_queue_from_a_person() {
    let dir = data_dir();
    let s = start(dir.path());
    s.services().pool.set_limits(server::PoolLimits {
        write_wait: Duration::from_secs(3),
        ..server::PoolLimits::default()
    });
    let (_, anna, _) = base_with_anna(&s, "Черга й великі документи").await;
    let (org, landlord) = books(&s, &anna).await;
    let t = delegated(&s, &anna, "READ").await;
    for rows in [50_000, 5_000] {
        let doc = manual_rows(&org, &landlord, rows);
        let mut tasks = Vec::new();
        for _ in 0..3 {
            let (s, t, doc) = (s.clone(), t.clone(), doc.clone());
            tasks.push(tokio::spawn(async move {
                call(
                    &s,
                    Some(&t),
                    "doc.save",
                    json!({"doc": doc, "post": true, "dryRun": true}),
                )
                .await
            }));
        }
        // The user writes while they run.
        let small = manual(&org, &landlord, "2026-03-21", Some("10.00"));
        result(call(&s, Some(&anna), "doc.save", json!({"doc": small})).await);
        let mut codes = Vec::new();
        for task in tasks {
            let v = task.await.unwrap();
            codes.push(v["error"]["code"].as_i64().unwrap_or(0));
        }
        codes.sort_unstable();
        if rows == 50_000 {
            assert_eq!(codes, [1001, 1001, 1001], "past the size: {codes:?}");
        } else {
            // One ran (or used up the minute's budget); the rest were rejected by the one-at-a-time
            // limit.
            assert_eq!(codes.iter().filter(|c| **c == 1009).count(), 2, "{codes:?}");
        }
    }
}

/// Each limit on its own: the rejection, its code, text and `retryAfterMs`. Size: 1001 on `dryRun`
/// (`TOO_LONG`), before the document is read. One at a time: while one dry run of the session waits
/// for the write queue, the next gets 1009 immediately, with `retryAfterMs` 1 000. Time in the
/// queue: once the session's dry run has held the queue longer than the minute's budget, the
/// session gets 1009 until the window passes. Time spent waiting for the queue is not counted
/// (covered by a `dry_runs` unit test).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_bound_of_the_dry_runs_of_reading_refuses_on_its_own() {
    let dir = data_dir();
    let s = start(dir.path());
    s.services().pool.set_limits(server::PoolLimits {
        write_wait: Duration::from_millis(1500),
        ..server::PoolLimits::default()
    });
    let (base, anna, _) = base_with_anna(&s, "Кожна межа").await;
    let (org, landlord) = books(&s, &anna).await;
    let t = delegated(&s, &anna, "READ").await;
    let dry = |doc: Value| json!({"doc": doc, "post": true, "dryRun": true});
    // the size
    s.services().dry_runs.set_max_kb(4);
    let big = manual_rows(&org, &landlord, 100);
    let e = error(call(&s, Some(&t), "doc.save", dry(big.clone())).await);
    assert_eq!(e["code"], 1001, "{e:#}");
    let m = &e["data"]["messages"][0];
    assert_eq!(m["field"], "dryRun", "{e:#}");
    assert_eq!(m["code"], "TOO_LONG", "{e:#}");
    assert!(
        m["message"]
            .as_str()
            .unwrap()
            .starts_with("Пробний запуск з токеном агента лише для читання — для документа до 4 КБ, а цей виклик — "),
        "{e:#}"
    );
    s.services()
        .dry_runs
        .set_max_kb(server::dry_runs::DRY_RUN_KB);
    // One at a time: the first dry run waits for the queue held by the test.
    let held = s
        .services()
        .pool
        .lease(&base, server::Route::Write)
        .await
        .expect("the write queue");
    let first = {
        let (s, t, d) = (
            s.clone(),
            t.clone(),
            dry(manual(&org, &landlord, "2026-03-20", Some("1.00"))),
        );
        tokio::spawn(async move { call(&s, Some(&t), "doc.save", d).await })
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    let e = error(
        call(
            &s,
            Some(&t),
            "doc.save",
            dry(manual(&org, &landlord, "2026-03-20", Some("2.00"))),
        )
        .await,
    );
    assert_eq!(e["code"], 1009, "{e:#}");
    assert_eq!(e["data"]["kind"], "BUSY", "{e:#}");
    assert_eq!(e["data"]["retryAfterMs"], 1000, "{e:#}");
    assert!(
        e["message"]
            .as_str()
            .unwrap()
            .contains("ще виконується: одночасно — лише один"),
        "{e:#}"
    );
    drop(held);
    // The queue freed in time: the first ran, holding the queue for its run.
    assert_eq!(result(first.await.unwrap())["dryRun"], true);
    // The time in the queue: a budget of 1 ms, the first dry run held more.
    s.services().dry_runs.set_budget(Duration::from_millis(1));
    let e = error(
        call(
            &s,
            Some(&t),
            "doc.save",
            dry(manual(&org, &landlord, "2026-03-20", Some("4.00"))),
        )
        .await,
    );
    assert_eq!(e["code"], 1009, "{e:#}");
    let wait = e["data"]["retryAfterMs"].as_u64().unwrap();
    assert!((1000..=60_000).contains(&wait), "{wait}");
    assert!(
        e["message"]
            .as_str()
            .unwrap()
            .starts_with("Пробні запуски з токеном агента лише для читання за останню хвилину вже тримали чергу запису бази"),
        "{e:#}"
    );
    // A minute later the window passed.
    s.services().set_clock_offset(61);
    let later = delegated(&s, &anna, "READ").await;
    result(
        call(
            &s,
            Some(&later),
            "doc.save",
            dry(manual(&org, &landlord, "2026-03-20", Some("5.00"))),
        )
        .await,
    );
}

/// The assistant's check as it is (one small document a few times a minute, with the default
/// limits) passes without a rejection.
#[tokio::test]
async fn the_check_of_the_assistant_passes_the_bounds() {
    let dir = data_dir();
    let s = start(dir.path());
    let (_, anna, _) = base_with_anna(&s, "Перевірка помічника").await;
    let (org, landlord, bank) = books_with_bank(&s, &anna).await;
    let t = delegated(&s, &anna, "READ").await;
    let doc = money(&org, &landlord, Some(&bank), "1500.00");
    for _ in 0..6 {
        let tried = result(
            call(
                &s,
                Some(&t),
                "doc.save",
                json!({"doc": doc, "post": true, "dryRun": true}),
            )
            .await,
        );
        assert_eq!(tried["dryRun"], true);
    }
}

/// The limits apply to every agent token, not to a user. With a size limit of 1 KB, a budget of 1
/// ms and a count of 1, a user without a token retries the same document repeatedly, even
/// concurrently, and is never rejected by them. A `WRITE` token is not limited by size (a limit on
/// `READ` tokens) but is limited by count: its second dry run gets 1009 `BUSY`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_bounds_do_not_touch_a_person_and_count_a_token_of_writing() {
    let dir = data_dir();
    let s = start(dir.path());
    let (_, anna, _) = base_with_anna(&s, "Межі не для людини").await;
    let (org, landlord) = books(&s, &anna).await;
    s.services().dry_runs.set_max_kb(1);
    s.services().dry_runs.set_budget(Duration::from_millis(1));
    s.services().dry_runs.set_per_minute(1);
    let write = delegated(&s, &anna, "WRITE").await;
    let doc = manual_rows(&org, &landlord, 30);
    let dry = json!({"doc": doc, "post": true, "dryRun": true});
    assert!(dry.to_string().len() > 1024);
    let mut tasks = Vec::new();
    for _ in 0..4 {
        let (s, who, dry) = (s.clone(), anna.clone(), dry.clone());
        tasks.push(tokio::spawn(async move {
            call(&s, Some(&who), "doc.save", dry).await
        }));
    }
    for task in tasks {
        let v = task.await.unwrap();
        assert_eq!(result(v)["dryRun"], true);
    }
    assert_eq!(
        result(call(&s, Some(&write), "doc.save", dry.clone()).await)["dryRun"],
        true
    );
    let e = error(call(&s, Some(&write), "doc.save", dry).await);
    assert_eq!(
        (e["code"].as_i64(), e["data"]["kind"].as_str()),
        (Some(1009), Some("BUSY")),
        "{e:#}"
    );
}

/// A `READ` token's dry run is a message of its own. A batch with two dry runs, or one dry run and
/// a read, is rejected as a whole before the plan and the queue (1001 on `dryRun` with the number
/// of calls): nothing runs, and the database and the count are untouched. The dry run alone passes.
#[tokio::test]
async fn a_batch_with_two_dry_runs_is_refused_and_runs_nothing() {
    let dir = data_dir();
    let s = start(dir.path());
    let (base, anna, _) = base_with_anna(&s, "Два пробні в пакеті").await;
    let (org, landlord) = books(&s, &anna).await;
    let (draft, _) = draft(&s, &anna, &org, &landlord).await;
    let t = delegated(&s, &anna, "READ").await;
    s.services().dry_runs.set_per_minute(1);
    let new = manual(&org, &landlord, "2026-03-20", Some("1000.00"));
    let before = dump(&s, &base, &[]);
    let answers = send(
        &s,
        Some(&t),
        json!([
            {"jsonrpc": "2.0", "id": 1, "method": "doc.list", "params": {}},
            {"jsonrpc": "2.0", "id": 2, "method": "doc.save",
             "params": {"doc": new, "post": true, "dryRun": true}},
            {"jsonrpc": "2.0", "id": 3, "method": "doc.post",
             "params": {"id": draft, "dryRun": true}},
        ]),
    )
    .await;
    let answers = answers.as_array().cloned().unwrap();
    assert_eq!(answers.len(), 3);
    for a in &answers {
        assert_eq!(a["error"]["code"], 1001, "{answers:#?}");
        let m = &a["error"]["data"]["messages"][0];
        assert_eq!(m["field"], "dryRun", "{a}");
        assert_eq!(m["code"], "TOO_MANY_ITEMS", "{a}");
        assert!(
            m["message"].as_str().unwrap().starts_with(
                "Пробний запуск з токеном агента лише для читання надсилають окремим запитом, без інших викликів поруч, а в цьому пакеті їх 3"
            ),
            "{a}"
        );
    }
    assert_eq!(dump(&s, &base, &[]), before, "the refused batch wrote");
    // One dry run together with a read is rejected as a whole too, and nothing runs.
    let answers = send(
        &s,
        Some(&t),
        json!([
            {"jsonrpc": "2.0", "id": 1, "method": "doc.list", "params": {}},
            {"jsonrpc": "2.0", "id": 2, "method": "doc.post",
             "params": {"id": draft, "dryRun": true}},
        ]),
    )
    .await;
    assert_eq!(answers[0]["error"]["code"], 1001, "{answers:#}");
    assert_eq!(answers[1]["error"]["code"], 1001, "{answers:#}");
    assert_eq!(dump(&s, &base, &[]), before, "the refused batch wrote");
    // Nothing was counted, so the dry run alone passes with a count of 1.
    let alone = result(
        call(
            &s,
            Some(&t),
            "doc.post",
            json!({"id": draft, "dryRun": true}),
        )
        .await,
    );
    assert_eq!(alone["dryRun"], true);
}
