//! Data integrity guards of the engine: numeric and date limits, trusted document order,
//! default dates of new drafts, unbounded internal document lists, atomic `system.reset`.

use engine::testing::TestFields;
use std::sync::atomic::{AtomicBool, Ordering};

use engine::prelude::*;
use engine::testing::{FnDocument, TestApp, amount, date};
use pretty_assertions::assert_eq;

/// `test_limits`: header amount/qty/price/rate; rows with `qty × price = amount` (computed by
/// recalc). Posting writes twice the header amount, to the GL (`target: "gl"`) or to the cash
/// register (`target: "cash"`), which lets a computed value exceed the limits. `test_note`: no
/// fields, no movements.
fn app() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            m.document(
                FnDocument::new(
                    DocumentTypeMeta::new("test_limits", "Межі", "Межі", "test")
                        .field(FieldMeta::amount("amount", "Сума"))
                        .field(FieldMeta::qty("qty", "Кількість"))
                        .field(FieldMeta::price("price", "Ціна"))
                        .field(FieldMeta::rate("rate", "Курс"))
                        .field(FieldMeta::string("target", "Куди"))
                        .table(TableMeta::new(
                            "rows",
                            "Рядки",
                            vec![
                                FieldMeta::qty("qty", "Кількість"),
                                FieldMeta::price("price", "Ціна"),
                                FieldMeta::amount("amount", "Сума").read_only(),
                            ],
                        )),
                    |_, doc| {
                        let a = doc.header.get_amount("amount")?;
                        let doubled = a + a;
                        let mut set = MovementSet::new();
                        if doc.header.get_str("target").unwrap() == "cash" {
                            set.movement(
                                RegMovement::receipt("cash")
                                    .dim("kind", "BANK")
                                    .dim("account", "acc")
                                    .dim("currency", "UAH")
                                    .amount("amount", doubled)
                                    .amount("curAmount", doubled),
                            );
                        } else {
                            set.entry(GlEntry::new("92", "631", doubled));
                        }
                        Ok(set)
                    },
                )
                .with_recalc(|_, doc| {
                    if let Some(rows) = doc.tables.get_mut("rows") {
                        for r in rows.iter_mut() {
                            let amount = r.get_price("price")? * r.get_qty("qty")?;
                            r.put("amount", amount);
                        }
                    }
                    Ok(())
                }),
            );
            m.document(FnDocument::new(
                DocumentTypeMeta::new("test_note", "Нотатка", "Нотатки", "test"),
                |_, _| Ok(MovementSet::new()),
            ));
        })
        .build()
}

fn limits_doc(org: Id, header: Value, rows: Value) -> Value {
    json!({"type": "test_limits", "org": org, "date": "2026-03-10", "header": header,
        "tables": {"rows": rows}})
}

fn doc_count(t: &mut TestApp, org: Id) -> i64 {
    t.ok("doc.list", json!({"org": org}))["total"]
        .as_i64()
        .unwrap()
}

#[test]
fn values_beyond_the_limits_are_validation_errors_and_nothing_is_written() {
    let mut t = app();
    let org = t.org("ТОВ");
    let cases = [
        ("amount", "10000000000000.01", "±10 000 000 000 000"),
        ("qty", "1000000000.001", "±1 000 000 000"),
        ("price", "79228162514264337593543950", "±1 000 000 000 000"),
        ("rate", "1000000.0001", "±1 000 000"),
    ];
    for (field, value, limit) in cases {
        for post in [false, true] {
            let doc = limits_doc(org, json!({field: value}), json!([]));
            let err = t.err("doc.save", json!({"doc": doc, "post": post}));
            assert_eq!(err.code, 1001, "{field}: {}", err.message);
            assert_eq!(err.data["messages"][0]["field"], field);
            assert!(
                err.message
                    .contains(&format!("значення перевищує допустиму межу {limit}")),
                "{field}: {}",
                err.message
            );
        }
        let doc = limits_doc(org, json!({field: value}), json!([]));
        assert_eq!(t.err("doc.recalculate", json!({"doc": doc})).code, 1001);
    }
    // JSON numbers are bounded as well
    let doc = limits_doc(org, json!({"qty": 1e17}), json!([]));
    assert_eq!(t.err("doc.save", json!({"doc": doc})).code, 1001);
    assert_eq!(doc_count(&mut t, org), 0);
    // The limits themselves are accepted.
    let doc = limits_doc(
        org,
        json!({"amount": "10000000000000", "qty": "1000000000", "price": "1000000000000",
            "rate": "1000000"}),
        json!([]),
    );
    let saved = t.save_doc(doc, false);
    assert_eq!(saved["header"]["amount"], "10000000000000.00");
    assert_eq!(saved["header"]["qty"], "1000000000.000");
}

#[test]
fn computed_values_beyond_the_limits_are_rejected() {
    let mut t = app();
    let org = t.org("ТОВ");
    // 1 000 000 × 79 228 162 514.2643 would overflow an unchecked multiplication; both factors are
    // valid, and the product 79 228 162 514 264 300.00 exceeds the amount limit.
    let rows = json!([{"qty": "1", "price": "2"}, {"qty": "1000000", "price": "79228162514.2643"}]);
    let err = t.err(
        "doc.recalculate",
        json!({"doc": limits_doc(org, json!({}), rows.clone())}),
    );
    assert_eq!(err.code, 1001, "{}", err.message);
    assert_eq!(err.data["messages"][0]["field"], "rows[1].amount");
    assert!(
        err.message.starts_with("Рядки, рядок 2: поле «Сума»"),
        "{}",
        err.message
    );
    let err = t.err(
        "doc.save",
        json!({"doc": limits_doc(org, json!({}), rows), "post": true}),
    );
    assert_eq!(err.code, 1001);
    assert_eq!(doc_count(&mut t, org), 0);
    // A valid product: 1 000 000 × 10 000 000.0000 = 10 000 000 000 000.00 (the limit).
    let rows = json!([{"qty": "1000000", "price": "10000000"}]);
    let v = t.ok(
        "doc.recalculate",
        json!({"doc": limits_doc(org, json!({}), rows)}),
    );
    assert_eq!(v["tables"]["rows"][0]["amount"], "10000000000000.00");
}

#[test]
fn stored_values_beyond_the_limits_are_rejected_instead_of_saturated() {
    let mut t = app();
    let org = t.org("ТОВ");
    for target in ["gl", "cash"] {
        // The document doubles the maximal amount: 20 000 000 000 000.00.
        let doc = limits_doc(
            org,
            json!({"amount": "10000000000000", "target": target}),
            json!([]),
        );
        let err = t.err("doc.save", json!({"doc": doc, "post": true}));
        assert_eq!(err.code, 1001, "{target}: {}", err.message);
        assert!(
            err.message.contains("20000000000000.00") && err.message.contains("допустиму межу"),
            "{target}: {}",
            err.message
        );
    }
    assert_eq!(doc_count(&mut t, org), 0);
    let rows: i64 = t.read(|ctx| {
        Ok(ctx.test_conn().query_row(
            "SELECT (SELECT COUNT(*) FROM led_core_gl_entries) + (SELECT COUNT(*) FROM led_core_reg_movements)",
            [],
            |r| r.get(0),
        )?)
    });
    assert_eq!(rows, 0);
    // Half of it is stored exactly: 2 × 5 000 000 000 000.00.
    let doc = limits_doc(
        org,
        json!({"amount": "5000000000000", "target": "cash"}),
        json!([]),
    );
    let id = t.save_doc(doc, true)["id"].clone();
    let moves = t.ok("doc.movements.get", json!({"id": id}));
    assert_eq!(
        moves["registers"][0]["rows"][0]["amount"],
        "10000000000000.00"
    );
}

#[test]
fn rates_and_report_dates_are_bounded() {
    let mut t = app();
    let org = t.org("ТОВ");
    let err = t.err(
        "rates.set",
        json!({"currency": "USD", "date": "2026-03-01", "rate": "1000000.0001"}),
    );
    // A field error of the param with a Ukrainian message, not an internal error.
    assert_eq!(err.code, 1001);
    assert_eq!(err.data["messages"][0]["field"], "rate");
    assert!(
        err.message.contains("перевищує допустиму межу"),
        "{}",
        err.message
    );
    t.ok(
        "rates.set",
        json!({"currency": "USD", "date": "2026-03-01", "rate": "1000000"}),
    );
    for bad in ["-262143-01-05", "1899-12-31", "2201-01-01", "+12345-01-01"] {
        let err = t.err(
            "report.run",
            json!({"code": "trial_balance", "params": {"org": org, "from": bad, "to": "2026-03-31"}}),
        );
        assert_eq!(err.code, 1001, "{bad}: {}", err.message);
        assert_eq!(err.data["messages"][0]["field"], "params.from");
        assert!(err.message.contains("від 1900 до 2200"), "{}", err.message);
    }
    // dates inside documents too
    let doc = json!({"type": "test_note", "org": org, "date": "-262143-01-05"});
    assert_eq!(t.err("doc.save", json!({"doc": doc})).code, 1001);
    t.ok(
        "report.run",
        json!({"code": "trial_balance", "params": {"org": org, "from": "1900-01-01", "to": "2200-12-31"}}),
    );
}

#[test]
fn new_drafts_are_dated_inside_the_open_period() {
    // Today is 15.03.2026 in the harness.
    let mut t = app();
    let org = t.org("ТОВ");
    let d = t.ok("doc.new", json!({"type": "test_note", "org": org}));
    assert_eq!(d["date"], "2026-03-15");
    // the client's working period
    let d = t.ok(
        "doc.new",
        json!({"type": "test_note", "org": org, "date": "2026-05-10"}),
    );
    assert_eq!(d["date"], "2026-05-10");
    let first = t.save_doc(d, false);
    // Today inside the closed period: the first open day, so the first save succeeds.
    t.set_lock(org, Some("2026-03-31"));
    let d = t.ok("doc.new", json!({"type": "test_note", "org": org}));
    assert_eq!(d["date"], "2026-04-01");
    t.save_doc(d, false);
    let copy = t.ok("doc.copy", json!({"id": first["id"]}));
    assert_eq!(copy["date"], "2026-04-01");
    let err = t.err(
        "doc.new",
        json!({"type": "test_note", "org": org, "date": "2026-13-01"}),
    );
    assert_eq!(err.code, 1001);
    assert_eq!(err.data["messages"][0]["field"], "date");
}

fn seq_of(v: &Value) -> i64 {
    v["seq"].as_i64().unwrap()
}

#[test]
fn the_client_cannot_set_the_document_order_except_by_a_valid_time_seq() {
    let mut t = app();
    let org = t.org("ТОВ");
    let note =
        |seq: i64| json!({"type": "test_note", "org": org, "date": "2026-03-10", "seq": seq});
    let a = t.save_doc(note(999_999), false);
    let a_seq = seq_of(&a);
    assert!(a_seq > 0 && a_seq != 999_999, "{a_seq}");
    // A duplicate or negative seq of the client is ignored on creation.
    let b = t.save_doc(note(a_seq), false);
    assert!(seq_of(&b) > a_seq);
    let c = t.save_doc(note(-5), false);
    assert!(seq_of(&c) > seq_of(&b));
    // and on update
    let mut edited = a.clone();
    edited["seq"] = json!(-1);
    edited["comment"] = json!("змінено");
    assert_eq!(seq_of(&t.save_doc(edited, false)), a_seq);

    // An explicit timeSeq moves a document: `a` goes after `c` on the same date.
    let a = t.ok("doc.get", json!({"id": a["id"]}));
    let target = seq_of(&c) + 1000;
    let moved = t.ok("doc.save", json!({"doc": a, "timeSeq": target}));
    assert_eq!(seq_of(&moved), target);
    let list = t.ok("doc.list", json!({"org": org, "ascending": true}));
    let order: Vec<&Value> = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| &i["id"])
        .collect();
    assert_eq!(order, vec![&b["id"], &c["id"], &moved["id"]]);
    // Occupied, non-positive and reserved positions are refused.
    let b = t.ok("doc.get", json!({"id": b["id"]}));
    for (bad, text) in [
        (target, "вже займає документ «Нотатка"),
        (0, "від 1 до"),
        (-3, "від 1 до"),
        (i64::MAX - 10, "від 1 до"),
    ] {
        let err = t.err("doc.save", json!({"doc": b.clone(), "timeSeq": bad}));
        assert_eq!(err.code, 1001);
        assert_eq!(err.data["messages"][0]["field"], "timeSeq");
        assert!(err.message.contains(text), "{bad}: {}", err.message);
    }
    // Its own position does not count as "occupied".
    t.ok("doc.save", json!({"doc": moved, "timeSeq": target}));
}

#[test]
fn internal_document_lists_are_never_truncated() {
    let mut t = app();
    let org = t.org("ТОВ");
    // More than the largest page of doc.list (10 000).
    const N: i64 = 10_001;
    // One document through the API, the rest copied from it in SQL (fast).
    let template =
        t.write(|ctx| ctx.save_document(Document::new("test_note", org, date("2026-01-01")), true));
    t.write(|ctx| {
        engine::testing::unguarded(|| {
            ctx.test_conn().execute(
                "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
             INSERT INTO pri_core_documents(id, type, org_id, number, date, seq, status, deletion_mark,
               version, body, based_on_id, comment, created_at, updated_at, created_by,
               updated_by, year)
             SELECT '01a18a00-0000-7000-8000-' || printf('%012x', i), d.type, d.org_id,
               printf('Н-%06d', i), date('2026-01-01', '+' || (i % 300) || ' days'),
               d.seq + i, d.status, 0, d.version, d.body, NULL, '', d.created_at, d.updated_at,
               d.created_by, d.updated_by, d.year
             FROM n, pri_core_documents d WHERE d.id = ?2",
                rusqlite::params![N - 1, template.id],
            )
        })?;
        // The rows are written past the writer, so the derived data (the document counts by type)
        // are rebuilt, as after any write to the books past the writer.
        engine::storage::tiers::rebuild_in(ctx)?;
        Ok(())
    });
    let all = t.read(|ctx| {
        ctx.all_documents(&DocFilter {
            org: Some(org),
            limit: Some(5),
            offset: Some(3),
            ..Default::default()
        })
    });
    assert_eq!(all.len() as i64, N);
    let r = t.ok(
        "doc.repost",
        json!({"org": org, "from": "2026-01-01", "to": "2026-12-31"}),
    );
    assert_eq!(r["reposted"], N);
    assert_eq!(r["errors"], json!([]));
    // The UI listing stays paged, and its count of a filtered list stops at the bound; the internal
    // list above is not cut off. A period counts as a condition; without one the total is exact,
    // from the fold of the documents by type (`drv_core_doc_counts`).
    let whole = t.ok("doc.list", json!({"org": org}));
    assert_eq!(whole["total"], json!(N), "the exact total of the fold");
    assert_eq!(whole.get("totalExact"), None, "an exact total has no mark");
    let page = t.ok(
        "doc.list",
        json!({"org": org, "from": "2026-01-01", "to": "2026-12-31"}),
    );
    assert_eq!(
        page["total"],
        json!(engine::usecase::TOTAL_BOUND),
        "the count of the list is bounded"
    );
    assert_eq!(page["totalExact"], false);
    assert_eq!(page["items"].as_array().unwrap().len(), 100);
    let page = t.ok("doc.list", json!({"org": org, "limit": 50_000}));
    assert_eq!(page["items"].as_array().unwrap().len(), 10_000);
}

static FAIL_SEEDER: AtomicBool = AtomicBool::new(false);

fn reset_app() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            m.seed(engine::app::Seed::run("test.flaky", |_| {
                if FAIL_SEEDER.load(Ordering::SeqCst) {
                    Err(Error::business("тестовий збій сідера"))
                } else {
                    Ok(())
                }
            }));
        })
        .configure_core(|m| {
            m.rpc(
                "test.seed",
                "Тестові демо-дані",
                engine::usecase::Access::Public,
                |ctx, _| {
                    // Writes something before failing, to prove it is rolled back too.
                    ctx.test_conn()
                        .execute_batch("CREATE TABLE demo_marker(x INTEGER)")?;
                    Err(Error::business("тестовий збій демо-даних"))
                },
            );
        })
        .build()
}

fn org_count(t: &mut TestApp) -> i64 {
    t.ok("catalog.list", json!({"type": "organization"}))["total"]
        .as_i64()
        .unwrap()
}

#[test]
fn a_failed_reset_keeps_the_previous_database() {
    let mut t = reset_app();
    let org = t.org("ТОВ «Було»");
    t.manual(org, "2026-03-01", &[("92", "631", "10")]);
    // The demo data fails after re-initialization: everything is rolled back.
    let err = t.err("system.reset", json!({"seedDemo": true}));
    assert_eq!(err.code, 1006);
    assert_eq!(org_count(&mut t), 1);
    assert_eq!(t.net(org, "92", "2026-03-31"), amount("10.00"));
    let marker: i64 = t.read(|ctx| {
        Ok(ctx.test_conn().query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE name = 'demo_marker'",
            [],
            |r| r.get(0),
        )?)
    });
    assert_eq!(marker, 0);
    // A seeder that fails during re-initialization behaves the same way.
    FAIL_SEEDER.store(true, Ordering::SeqCst);
    let err = t.err("system.reset", json!({}));
    FAIL_SEEDER.store(false, Ordering::SeqCst);
    assert_eq!(err.code, -32603);
    assert!(
        err.message.contains("тестовий збій сідера"),
        "{}",
        err.message
    );
    assert_eq!(org_count(&mut t), 1);
    // Foreign keys are on again after the attempts.
    let fk: i64 = t.read(|ctx| {
        Ok(ctx
            .test_conn()
            .query_row("PRAGMA foreign_keys", [], |r| r.get(0))?)
    });
    assert_eq!(fk, 1);
    // A successful reset empties the books.
    t.ok("system.reset", json!({}));
    assert_eq!(org_count(&mut t), 0);
    let fk: i64 = t.read(|ctx| {
        Ok(ctx
            .test_conn()
            .query_row("PRAGMA foreign_keys", [], |r| r.get(0))?)
    });
    assert_eq!(fk, 1);
    assert!(
        t.changes
            .iter()
            .any(|c| c.entity == "SYSTEM" && c.action == "RESET")
    );
}

/// A number is unique within an organization, type and year even past the save check: the UNIQUE
/// index `pri_core_documents__ix_number_unique` (in the core's base schema; the key is the number,
/// organization, type and `year` column) rejects a duplicate written directly. A document still
/// saves with its own number and can take another free one.
#[test]
fn duplicate_numbers_are_refused_by_the_index() {
    let mut t = app();
    let org = t.org("ТОВ");
    let doc = limits_doc(org, json!({"amount": "10"}), json!([]));
    let first = t.ok("doc.save", json!({"doc": doc}));
    let doc = limits_doc(org, json!({"amount": "10"}), json!([]));
    let second = t.ok("doc.save", json!({"doc": doc}));
    let number = first["number"].as_str().unwrap();
    let err = engine::testing::unguarded(|| {
        t.conn.execute(
            "UPDATE pri_core_documents SET number = ?1 WHERE id = ?2",
            rusqlite::params![number, second["id"].as_str().unwrap()],
        )
    })
    .unwrap_err();
    // The index of the key columns (number, organization, type, year): SQLite names its columns.
    assert!(
        err.to_string()
            .contains("UNIQUE constraint failed: pri_core_documents.number, pri_core_documents.org_id, pri_core_documents.type, pri_core_documents.year"),
        "{err}"
    );

    // Saving again with its own number, another field and another day of the same year.
    let mut stored = t.ok("doc.get", json!({"id": second["id"]}));
    let own = stored["number"].clone();
    assert_ne!(own, number);
    stored["comment"] = json!("Уточнено");
    stored["date"] = json!("2026-03-12");
    let saved = t.ok("doc.save", json!({"doc": stored, "post": true}));
    assert_eq!(saved["number"], own);

    // another free number
    let mut stored = t.ok("doc.get", json!({"id": second["id"]}));
    stored["number"] = json!("НОВИЙ-1");
    assert_eq!(
        t.ok("doc.save", json!({"doc": stored}))["number"],
        "НОВИЙ-1"
    );
    // The number of another document of the year is refused with the accountant's message.
    let mut stored = t.ok("doc.get", json!({"id": second["id"]}));
    stored["number"] = json!(number);
    let err = t.call("doc.save", json!({"doc": stored})).unwrap_err();
    assert_eq!(err.code, 1001, "{}", err.message);
    assert!(
        err.message.contains("уже має інший документ"),
        "{}",
        err.message
    );
}
