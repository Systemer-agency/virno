//! Document lifecycle over RPC: save / post / repost / unpost / markDeleted / versions / copy /
//! based-on / related / period lock / conflicts.

use engine::prelude::*;
use engine::testing::{FnDocument, TestApp, amount};
use pretty_assertions::assert_eq;

/// Test-only documents:
/// * `test_sale` — header counterparty + amount → Dt 361 (counterparty) Ct 702;
/// * `test_order` — not postable, the basis for `test_sale`.
fn app() -> TestApp {
    TestApp::builder()
        .configure(|app| {
            app.document(FnDocument::new(
                DocumentTypeMeta::new(
                    "test_order",
                    "Тестове замовлення",
                    "Тестові замовлення",
                    "test",
                )
                .not_postable()
                .number_prefix("ЗМ-")
                .field(
                    FieldMeta::reference("counterparty", "Контрагент", "counterparty")
                        .party(engine::meta::PartyMeta::default().settles())
                        .required(),
                )
                .field(FieldMeta::amount("amount", "Сума")),
                |_, _| Ok(MovementSet::new()),
            ));
            app.document(
                FnDocument::new(
                    DocumentTypeMeta::new(
                        "test_sale",
                        "Тестова реалізація",
                        "Тестові реалізації",
                        "test",
                    )
                    .number_prefix("ТР-")
                    .based_on(&["test_order"])
                    // The side: a test type whose base document only fills the draft.
                    .base_side_none("test type: the base only fills the draft")
                    .base_date(BaseDate::may_precede(
                        "test type: the base only fills the draft",
                    ))
                    .field(
                        FieldMeta::reference("counterparty", "Контрагент", "counterparty")
                            .party(engine::meta::PartyMeta::default().settles())
                            .required(),
                    )
                    .field(FieldMeta::amount("amount", "Сума").required())
                    .field(FieldMeta::string("note", "Примітка").default_value(json!("типова")))
                    .table(TableMeta::new(
                        "lines",
                        "Рядки",
                        vec![
                            FieldMeta::qty("qty", "Кількість").required(),
                            FieldMeta::price("price", "Ціна"),
                        ],
                    )),
                    |ctx, doc| {
                        let cp = doc.header.req_id("counterparty", "Контрагент")?;
                        let mut set = MovementSet::new();
                        set.entry(
                            GlEntry::new("361", "702", doc.header.get_amount("amount")?)
                                .dr_subs([cp])
                                .content(format!("Реалізація на {}", ctx.date())),
                        );
                        Ok(set)
                    },
                )
                .with_recalc(|_, doc| {
                    let mut total = Amount::ZERO;
                    for row in doc.rows("lines").to_vec() {
                        total += row.get_price("price")? * row.get_qty("qty")?;
                    }
                    doc.totals.put("total", total);
                    Ok(())
                }),
            );
        })
        .build()
}

fn sale(t: &TestApp, org: Id, cp: Id, date: &str, amount: &str) -> Value {
    t.doc_json(
        "test_sale",
        org,
        date,
        json!({"counterparty": cp, "amount": amount}),
        json!({"lines": []}),
    )
}

fn id_of(v: &Value) -> Id {
    Id::parse(v["id"].as_str().unwrap()).unwrap()
}

#[test]
fn save_assigns_number_version_and_keeps_draft() {
    let mut t = app();
    let org = t.org("ТОВ «Альфа»");
    let cp = t.counterparty("ТОВ «Покупець»");
    let saved = t.save_doc(sale(&t, org, cp, "2026-03-10", "1200"), false);
    assert_eq!(saved["number"], "ТР-000001");
    assert_eq!(saved["status"], "DRAFT");
    assert_eq!(saved["version"], 1);
    assert_eq!(
        saved["header"]["amount"], "1200.00",
        "numbers are canonicalized"
    );
    assert_eq!(saved["header"]["counterparty$"], "ТОВ «Покупець»");
    assert_eq!(saved["org$"], "ТОВ «Альфа»");
    assert_eq!(saved["typeLabel"], "Тестова реалізація");
    assert!(saved["seq"].as_i64().unwrap() > 0);
    // A draft has no movements.
    assert!(t.entries(id_of(&saved)).is_empty());
    // The second document gets the next number; numbering is per year.
    let second = t.save_doc(sale(&t, org, cp, "2026-03-11", "1"), false);
    assert_eq!(second["number"], "ТР-000002");
    let next_year = t.save_doc(sale(&t, org, cp, "2027-01-02", "1"), false);
    assert_eq!(next_year["number"], "ТР-000001");
    // A manually entered number is kept.
    let mut manual = sale(&t, org, cp, "2026-03-12", "1");
    manual["number"] = json!("РУЧ-7");
    assert_eq!(t.save_doc(manual, false)["number"], "РУЧ-7");
}

#[test]
fn post_repost_unpost_cycle() {
    let mut t = app();
    let org = t.org("ТОВ «Альфа»");
    let cp = t.counterparty("ТОВ «Покупець»");
    let saved = t.save_doc(sale(&t, org, cp, "2026-03-10", "1200"), false);
    let id = id_of(&saved);

    let posted = t.ok("doc.post", json!({"id": id}));
    assert_eq!(posted["status"], "POSTED");
    assert_eq!(posted["version"], 2);
    assert_eq!(
        t.entry_triples(id),
        vec![("361".into(), "702".into(), amount("1200.00"))]
    );
    assert_eq!(t.net(org, "361", "2026-03-31"), amount("1200.00"));

    // Repost after changing the amount through save (a posted document is reposted on save).
    let mut edited = posted.clone();
    edited["header"]["amount"] = json!("1500");
    let reposted = t.save_doc(edited, false);
    assert_eq!(reposted["status"], "POSTED");
    assert_eq!(reposted["version"], 3);
    assert_eq!(
        t.entry_triples(id),
        vec![("361".into(), "702".into(), amount("1500.00"))]
    );
    assert_eq!(t.net(org, "361", "2026-03-31"), amount("1500.00"));

    // Reposting via doc.post replaces movements atomically (no duplicates).
    t.ok("doc.post", json!({"id": id}));
    t.ok("doc.post", json!({"id": id}));
    assert_eq!(t.entries(id).len(), 1);
    assert_eq!(t.net(org, "361", "2026-03-31"), amount("1500.00"));

    let unposted = t.ok("doc.unpost", json!({"id": id}));
    assert_eq!(unposted["status"], "DRAFT");
    assert!(t.entries(id).is_empty());
    assert_eq!(t.net(org, "361", "2026-03-31"), Amount::ZERO);

    // Unposting a draft is a no-op.
    let again = t.ok("doc.unpost", json!({"id": id}));
    assert_eq!(again["version"], unposted["version"]);
}

#[test]
fn moving_a_posted_document_to_another_date_moves_its_entries() {
    let mut t = app();
    let org = t.org("ТОВ");
    let cp = t.counterparty("Покупець");
    let posted = t.save_doc(sale(&t, org, cp, "2026-03-10", "100"), true);
    let mut moved = posted.clone();
    moved["date"] = json!("2026-02-01");
    t.save_doc(moved, false);
    assert_eq!(t.net(org, "361", "2026-01-31"), Amount::ZERO);
    assert_eq!(t.net(org, "361", "2026-02-01"), amount("100.00"));
    let e = &t.entries(id_of(&posted))[0];
    assert_eq!(e.moment.date, engine::testing::date("2026-02-01"));
}

#[test]
fn posting_checks_required_fields_with_paths() {
    let mut t = app();
    let org = t.org("ТОВ");
    let doc = t.doc_json(
        "test_sale",
        org,
        "2026-03-10",
        json!({}),
        json!({"lines": [{"price": "5"}]}),
    );
    // A draft with missing required fields can be saved.
    let saved = t.save_doc(doc, false);
    let err = t.err("doc.post", json!({"id": saved["id"]}));
    assert_eq!(err.code, 1001);
    let fields: Vec<&str> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["field"].as_str().unwrap())
        .collect();
    assert_eq!(fields, vec!["counterparty", "amount", "lines[0].qty"]);
    let texts: Vec<&str> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["message"].as_str().unwrap())
        .collect();
    assert_eq!(texts[0], "Не заповнено поле «Контрагент»");
    assert_eq!(texts[2], "Рядки, рядок 1: не заповнено поле «Кількість»");
    // The failed post left the document a draft without movements.
    let d = t.ok("doc.get", json!({"id": saved["id"]}));
    assert_eq!(d["status"], "DRAFT");
    assert_eq!(d["version"], 1);
}

#[test]
fn malformed_values_are_rejected_even_for_drafts() {
    let mut t = app();
    let org = t.org("ТОВ");
    let doc = t.doc_json(
        "test_sale",
        org,
        "2026-03-10",
        json!({"amount": "abc", "counterparty": "zzz"}),
        json!({}),
    );
    let err = t.err("doc.save", json!({"doc": doc}));
    assert_eq!(err.code, 1001);
    assert_eq!(err.data["messages"][0]["field"], "counterparty");
    assert_eq!(
        err.data["messages"][0]["message"],
        "Поле «Контрагент»: некоректне посилання"
    );
    assert_eq!(
        err.data["messages"][1]["message"],
        "Поле «Сума»: некоректна сума"
    );
    // Reference to an item of another type.
    let other_org = t.org("Інша");
    let doc = t.doc_json(
        "test_sale",
        org,
        "2026-03-10",
        json!({"counterparty": other_org}),
        json!({}),
    );
    let err = t.err("doc.save", json!({"doc": doc}));
    assert_eq!(
        err.data["messages"][0]["message"],
        "Поле «Контрагент»: обраний елемент не знайдено"
    );
    // unknown organization
    let doc = t.doc_json("test_sale", Id::new(), "2026-03-10", json!({}), json!({}));
    let err = t.err("doc.save", json!({"doc": doc}));
    assert_eq!(err.data["messages"][0]["field"], "org");
}

#[test]
fn version_conflict_is_reported() {
    let mut t = app();
    let org = t.org("ТОВ");
    let cp = t.counterparty("Покупець");
    let v1 = t.save_doc(sale(&t, org, cp, "2026-03-10", "100"), false);
    let v2 = t.save_doc(v1.clone(), false);
    assert_eq!(v2["version"], 2);
    // Saving the stale form again.
    let err = t.err("doc.save", json!({"doc": v1}));
    assert_eq!(err.code, 1005);
    assert!(
        err.message.contains("версія 2, у вашій формі — 1"),
        "{}",
        err.message
    );
}

#[test]
fn mark_deleted_unposts_and_blocks_posting() {
    let mut t = app();
    let org = t.org("ТОВ");
    let cp = t.counterparty("Покупець");
    let id = id_of(&t.save_doc(sale(&t, org, cp, "2026-03-10", "100"), true));
    let marked = t.ok("doc.markDeleted", json!({"id": id, "mark": true}));
    assert_eq!(marked["deletionMark"], true);
    assert_eq!(marked["status"], "DRAFT");
    assert!(t.entries(id).is_empty());
    let err = t.err("doc.post", json!({"id": id}));
    assert_eq!(err.code, 1001);
    assert!(err.message.contains("позначено на вилучення"));
    let unmarked = t.ok("doc.markDeleted", json!({"id": id, "mark": false}));
    assert_eq!(unmarked["deletionMark"], false);
    assert_eq!(t.ok("doc.post", json!({"id": id}))["status"], "POSTED");
}

#[test]
fn versions_history_and_snapshots() {
    let mut t = app();
    let org = t.org("ТОВ");
    let cp = t.counterparty("Покупець");
    let v1 = t.save_doc(sale(&t, org, cp, "2026-03-10", "100"), false);
    let id = id_of(&v1);
    let mut e = v1.clone();
    e["header"]["amount"] = json!("200");
    let v2 = t.save_doc(e, false);
    t.ok("doc.post", json!({"id": id}));
    t.ok("doc.unpost", json!({"id": id}));
    t.ok("doc.markDeleted", json!({"id": id, "mark": true}));
    let _ = v2;
    let versions = t.ok("doc.version.list", json!({"id": id}));
    let actions: Vec<(i64, &str, &str)> = versions
        .as_array()
        .unwrap()
        .iter()
        .map(|v| {
            (
                v["version"].as_i64().unwrap(),
                v["action"].as_str().unwrap(),
                v["status"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        actions,
        vec![
            (1, "SAVE", "DRAFT"),
            (2, "SAVE", "DRAFT"),
            (3, "POST", "POSTED"),
            (4, "UNPOST", "DRAFT"),
            (5, "MARK_DELETED", "DRAFT"),
        ]
    );
    let snap = t.ok("doc.version.get", json!({"id": id, "version": 1}));
    assert_eq!(snap["header"]["amount"], "100.00");
    assert_eq!(snap["header"]["counterparty$"], "Покупець");
    let snap3 = t.ok("doc.version.get", json!({"id": id, "version": 3}));
    assert_eq!(snap3["status"], "POSTED");
    assert_eq!(snap3["header"]["amount"], "200.00");
    let err = t.err("doc.version.get", json!({"id": id, "version": 99}));
    assert_eq!(err.code, 1004);
}

#[test]
fn period_lock_blocks_every_change() {
    let mut t = app();
    let org = t.org("ТОВ");
    let cp = t.counterparty("Покупець");
    let in_feb = t.save_doc(sale(&t, org, cp, "2026-02-10", "100"), true);
    let in_apr = t.save_doc(sale(&t, org, cp, "2026-04-10", "100"), false);
    t.set_lock(org, Some("2026-03-31"));
    assert_eq!(
        t.ok("period.lock.get", json!({"org": org}))["lockDate"],
        "2026-03-31"
    );

    let check = |e: engine::testing::RpcError| {
        assert_eq!(e.code, 1002, "{}", e.message);
        assert_eq!(e.data["lockDate"], "2026-03-31");
        assert!(e.message.starts_with("Період закрито"));
    };
    check(t.err("doc.unpost", json!({"id": in_feb["id"]})));
    check(t.err("doc.post", json!({"id": in_feb["id"]})));
    check(t.err("doc.markDeleted", json!({"id": in_feb["id"], "mark": true})));
    check(t.err("doc.save", json!({"doc": in_feb})));
    // A new document inside the locked period.
    check(t.err(
        "doc.save",
        json!({"doc": sale(&t, org, cp, "2026-03-31", "1")}),
    ));
    // Moving an open document into the locked period.
    let mut moved = in_apr.clone();
    moved["date"] = json!("2026-03-15");
    check(t.err("doc.save", json!({"doc": moved})));
    // Moving a locked document out of the locked period.
    let mut out = in_feb.clone();
    out["date"] = json!("2026-04-15");
    check(t.err("doc.save", json!({"doc": out})));
    // Documents after the lock date are editable.
    t.ok("doc.post", json!({"id": in_apr["id"]}));
    // Nothing changed in the locked period.
    assert_eq!(t.net(org, "361", "2026-03-31"), amount("100.00"));
    // Other organizations are not affected.
    let org2 = t.org("Інша");
    t.save_doc(sale(&t, org2, cp, "2026-02-10", "5"), true);
    // removing the lock
    t.set_lock(org, None);
    assert_eq!(
        t.ok("period.lock.get", json!({"org": org}))["lockDate"],
        Value::Null
    );
    t.ok("doc.unpost", json!({"id": in_feb["id"]}));
}

#[test]
fn doc_new_based_on_and_related_tree() {
    let mut t = app();
    let org = t.org("ТОВ");
    let cp = t.counterparty("Покупець");
    let draft = t.ok("doc.new", json!({"type": "test_sale", "org": org}));
    assert_eq!(
        draft["header"]["note"], "типова",
        "metadata defaults are applied"
    );
    assert_eq!(draft["date"], "2026-03-15");
    assert_eq!(draft["version"], 0);
    assert_eq!(draft["tables"]["lines"], json!([]));
    // doc.new does not store anything
    assert_eq!(t.ok("doc.list", json!({"org": org}))["total"], 0);

    let order = t.save_doc(
        t.doc_json(
            "test_order",
            org,
            "2026-03-01",
            json!({"counterparty": cp, "amount": "10"}),
            json!({}),
        ),
        false,
    );
    assert_eq!(order["number"], "ЗМ-000001");
    let err = t.err("doc.post", json!({"id": order["id"]}));
    assert!(err.message.contains("не проводиться"));
    let based = t.ok(
        "doc.new",
        json!({"type": "test_sale", "org": org, "basedOn": order["id"]}),
    );
    assert_eq!(based["basedOn"], order["id"]);
    assert!(
        based["basedOn$"]
            .as_str()
            .unwrap()
            .starts_with("Тестове замовлення ЗМ-000001 від 01.03.2026")
    );
    let mut child = based.clone();
    child["header"]["counterparty"] = json!(cp);
    child["header"]["amount"] = json!("10");
    let child = t.save_doc(child, true);
    let grandchild_err = t.err(
        "doc.new",
        json!({"type": "test_order", "org": org, "basedOn": child["id"]}),
    );
    assert!(
        grandchild_err
            .message
            .contains("не можна ввести на підставі")
    );

    let tree = t.ok("links.get", json!({"id": child["id"]}));
    assert_eq!(tree["roots"][0]["id"], order["id"]);
    assert_eq!(tree["roots"][0]["current"], false);
    assert_eq!(tree["roots"][0]["children"][0]["id"], child["id"]);
    assert_eq!(tree["roots"][0]["children"][0]["current"], true);
    assert_eq!(tree["roots"][0]["children"][0]["status"], "POSTED");
}

#[test]
fn recalc_and_copy() {
    let mut t = app();
    let org = t.org("ТОВ");
    let cp = t.counterparty("Покупець");
    let doc = t.doc_json(
        "test_sale",
        org,
        "2026-03-10",
        json!({"counterparty": cp, "amount": "1"}),
        json!({"lines": [{"qty": "2", "price": "10.25"}, {"qty": "1.5", "price": "3"}]}),
    );
    let r = t.ok("doc.recalculate", json!({"doc": doc}));
    // 2 × 10.25 + 1.5 × 3 = 20.50 + 4.50 = 25.00
    assert_eq!(r["totals"]["total"], "25.00");
    assert_eq!(r["tables"]["lines"][0]["price"], "10.2500");
    assert_eq!(
        t.ok("doc.list", json!({}))["total"],
        0,
        "recalc does not save"
    );
    let saved = t.save_doc(r, true);
    assert_eq!(saved["totals"]["total"], "25.00");
    let copy = t.ok("doc.copy", json!({"id": saved["id"]}));
    assert_ne!(copy["id"], saved["id"]);
    assert_eq!(copy["number"], "");
    assert_eq!(copy["status"], "DRAFT");
    assert_eq!(copy["version"], 0);
    assert_eq!(copy["header"]["amount"], "1.00");
    assert_eq!(copy["totals"]["total"], "25.00");
    let copy_saved = t.save_doc(copy, false);
    assert_eq!(copy_saved["number"], "ТР-000002");
}

#[test]
fn doc_list_filters() {
    let mut t = app();
    let org = t.org("ТОВ «Альфа»");
    let org2 = t.org("ТОВ «Бета»");
    let a = t.counterparty("Сонячний Двір");
    let b = t.counterparty("Місячне Сяйво");
    t.save_doc(sale(&t, org, a, "2026-01-10", "100"), true);
    t.save_doc(sale(&t, org, b, "2026-02-10", "200"), false);
    let mut with_comment = sale(&t, org, a, "2026-03-10", "300");
    with_comment["comment"] = json!("Терміново");
    t.save_doc(with_comment, true);
    t.save_doc(sale(&t, org2, a, "2026-03-10", "400"), true);

    let all = t.ok("doc.list", json!({"org": org}));
    assert_eq!(all["total"], 3);
    // newest first
    assert_eq!(all["items"][0]["date"], "2026-03-10");
    assert_eq!(all["items"][0]["counterparty$"], "Сонячний Двір");
    assert_eq!(all["items"][0]["typeLabel"], "Тестова реалізація");
    let posted = t.ok("doc.list", json!({"org": org, "status": "POSTED"}));
    assert_eq!(posted["total"], 2);
    let range = t.ok(
        "doc.list",
        json!({"org": org, "from": "2026-02-01", "to": "2026-02-28"}),
    );
    assert_eq!(range["total"], 1);
    let by_cp = t.ok("doc.list", json!({"counterparty": a}));
    assert_eq!(by_cp["total"], 3);
    // Case-insensitive Cyrillic search by counterparty name and comment.
    assert_eq!(
        t.ok("doc.list", json!({"org": org, "search": "місячне"}))["total"],
        1
    );
    assert_eq!(
        t.ok("doc.list", json!({"org": org, "search": "ТЕРМІН"}))["total"],
        1
    );
    assert_eq!(
        t.ok("doc.list", json!({"org": org, "search": "ТР-000002"}))["total"],
        1
    );
    assert_eq!(
        t.ok("doc.list", json!({"types": ["test_order"]}))["total"],
        0
    );
    let paged = t.ok("doc.list", json!({"org": org, "limit": 2, "offset": 2}));
    assert_eq!(paged["items"].as_array().unwrap().len(), 1);
    assert_eq!(paged["total"], 3);
}

#[test]
fn repost_range_reposts_in_moment_order_and_reports_errors() {
    let mut t = app();
    let org = t.org("ТОВ");
    let cp = t.counterparty("Покупець");
    let a = id_of(&t.save_doc(sale(&t, org, cp, "2026-01-10", "100"), true));
    let b = id_of(&t.save_doc(sale(&t, org, cp, "2026-02-10", "200"), true));
    t.save_doc(sale(&t, org, cp, "2026-02-11", "300"), false);
    let before = t.trial_balance(org, "2026-01-01", "2026-03-31");
    let r = t.ok(
        "doc.repost",
        json!({"org": org, "from": "2026-01-01", "to": "2026-12-31"}),
    );
    assert_eq!(r, json!({"reposted": 2, "errors": []}));
    let after = t.trial_balance(org, "2026-01-01", "2026-03-31");
    assert_eq!(before, after);
    assert_eq!(t.entries(a).len(), 1);
    assert_eq!(t.entries(b).len(), 1);
    // Locked documents fail individually; the rest are reposted.
    t.set_lock(org, Some("2026-01-31"));
    let r = t.ok(
        "doc.repost",
        json!({"org": org, "from": "2026-01-01", "to": "2026-12-31"}),
    );
    assert_eq!(r["reposted"], 1);
    assert_eq!(r["errors"][0]["id"], json!(a));
    assert!(
        r["errors"][0]["message"]
            .as_str()
            .unwrap()
            .starts_with("Період закрито")
    );
}

/// A posted document whose type the build does not register (the type renamed in the code, the
/// module left out of the build) is not skipped silently. The repost and its check fail with a list
/// of such documents: «reposted: 1, ok» would hide that the period's books were not reposted at
/// all.
#[test]
fn repost_refuses_documents_of_an_unregistered_type() {
    let mut t = app();
    let org = t.org("ТОВ");
    let cp = t.counterparty("Покупець");
    t.save_doc(sale(&t, org, cp, "2026-01-10", "100"), true);
    let lost = t.save_doc(sale(&t, org, cp, "2026-02-10", "200"), true);
    let number = lost["number"].as_str().unwrap().to_string();
    let lost = id_of(&lost);
    // The type of the second sale is no longer registered.
    engine::testing::unguarded(|| {
        t.conn.execute(
            "UPDATE pri_core_documents SET type = 'test_sale_old' WHERE id = ?1",
            [lost],
        )
    })
    .unwrap();
    // The derived data (the document counts by type) follow the row written past the writer, just
    // as the opening after an upgrade that renames a type rebuilds them.
    engine::storage::tiers::rebuild_all(&t.app, &mut t.conn).unwrap();
    let period = json!({"org": org, "from": "2026-01-01", "to": "2026-12-31"});
    let expected = format!(
        "Перепроведення неможливе: у періоді є документи типів, яких немає в програмі (тип \
         перейменовано або модуль не входить до програми): «test_sale_old» — 1 шт. (№ {number} \
         від 10.02.2026). Поверніть тип або модуль до програми і повторіть перепроведення"
    );
    for method in ["doc.repost", "integrity.repost.start"] {
        let e = t.err(method, period.clone());
        assert_eq!(e.code, 1006, "{method}: {} {}", e.message, e.data);
        assert_eq!(e.message, expected, "{method}");
        assert_eq!(e.data["kind"], "UNREGISTERED_DOCUMENT_TYPES", "{method}");
        assert_eq!(
            e.data["documents"],
            json!([{"id": lost, "type": "test_sale_old", "number": number, "date": "2026-02-10"}]),
            "{method}"
        );
    }
    // A period without such documents is reposted as usual.
    let r = t.ok(
        "doc.repost",
        json!({"org": org, "from": "2026-01-01", "to": "2026-01-31"}),
    );
    assert_eq!(r, json!({"reposted": 1, "errors": []}));
}

#[test]
fn changes_are_collected_for_notifications() {
    let mut t = app();
    let org = t.org("ТОВ");
    let cp = t.counterparty("Покупець");
    t.changes.clear();
    let saved = t.save_doc(sale(&t, org, cp, "2026-03-10", "100"), true);
    let mut expected = Change::new("DOCUMENT", saved["id"].as_str().unwrap(), "POSTED");
    expected.by = Some((engine::Actor::system()).into());
    assert_eq!(t.changes, vec![expected]);
    t.changes.clear();
    let err = t.err("doc.post", json!({"id": Id::new()}));
    assert_eq!(err.code, 1004);
    assert!(t.changes.is_empty(), "failed calls do not notify");
}

#[test]
fn unknown_document_type_and_missing_document() {
    let mut t = app();
    let org = t.org("ТОВ");
    // An unknown type is an error of the field `type` with where the codes come from (api-gaps
    // п. 3).
    let err = t.err("doc.new", json!({"type": "nope", "org": org}));
    assert_eq!(err.code, 1001);
    assert_eq!(err.data["messages"][0]["field"], "type");
    assert!(
        err.message.starts_with("Невідомий тип документа «nope»"),
        "{}",
        err.message
    );
    assert!(
        err.message.ends_with("Перелік кодів — meta.documentTypes"),
        "{}",
        err.message
    );
    let err = t.err("doc.get", json!({"id": Id::new()}));
    assert_eq!(err.code, 1004);
    let err = t.err("doc.get", json!({"id": "not-an-id"}));
    assert_eq!(err.code, 1001);
    assert_eq!(err.data["messages"][0]["field"], "id");
}

#[test]
fn system_documents_are_protected_and_carry_step_movements() {
    let mut t = TestApp::builder()
        .configure(|app| {
            app.document(FnDocument::new(
                DocumentTypeMeta::new(
                    "test_closing",
                    "Тестове закриття",
                    "Тестові закриття",
                    "test",
                )
                .system(),
                |_, _| Ok(MovementSet::new()),
            ));
        })
        .build();
    let org = t.org("ТОВ");
    // Modules create system documents through WriteCtx.
    let doc = t.write(|ctx| {
        let mut d = Document::new("test_closing", org, engine::testing::date("2026-03-31"));
        d.seq = i64::MAX - 100;
        ctx.save_document(d, true)
    });
    assert!(doc.is_posted());
    let err = t.err("doc.new", json!({"type": "test_closing", "org": org}));
    assert!(err.message.contains("створюється автоматично"));
    let err = t.err("doc.unpost", json!({"id": doc.id}));
    assert_eq!(err.code, 1006);
    assert!(err.message.contains("службовим"));
    let err = t.err("doc.post", json!({"id": doc.id}));
    assert_eq!(err.code, 1006);
    // Step movements are replaced per source.
    let rec = engine::testing::recorder(engine::typed::AnyDocRef(doc.id), org, doc.moment());
    for amount in ["100", "250"] {
        t.write(|ctx| {
            let mut set = MovementSet::new();
            set.entry(GlEntry::new("791", "92", amount.parse().unwrap()).content("Закриття 92"));
            engine::testing::raw(ctx).replace_movements(&rec, "close_income_expense", set)
        });
    }
    t.write(|ctx| {
        let mut set = MovementSet::new();
        set.entry(GlEntry::new("714", "791", Amount::from_int(5)));
        engine::testing::raw(ctx).replace_movements(&rec, "fx_revaluation", set)
    });
    let entries = t.entries(doc.id);
    let sources: Vec<(&str, Amount)> = entries
        .iter()
        .map(|e| (e.source.as_str(), e.entry.amount))
        .collect();
    // In the order of the closing steps, not by the text of the codes: the revaluation (order 10)
    // comes before the closing of income and expenses (order 70).
    assert_eq!(
        sources,
        vec![
            ("fx_revaluation", amount("5.00")),
            ("close_income_expense", amount("250.00"))
        ]
    );
    // The closing moment is after the ordinary documents of the same day. The bank account that the
    // manual operation pays from has money (311 moves the core's `cash` register, whose balance is
    // controlled).
    t.opening(org, "2025-12-31", &[("311", "1000", "")]);
    let later = t.manual(org, "2026-03-31", &[("92", "311", "10")]);
    assert!(t.doc(later).seq < doc.seq);
    // repost skips system documents
    let r = t.ok(
        "doc.repost",
        json!({"org": org, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    assert_eq!(r["reposted"], 1);
    assert_eq!(t.entries(doc.id).len(), 2);
}

/// The UNIQUE index of the numbers is the second line of defence behind `check_number_free`: a
/// write that gets past the check (no path of the product does so today) fails with the
/// accountant's message on the field «Номер», not an internal error. The error is SQLite's own on
/// the core's schema: for an index on columns, its text names the columns, not the index, so a
/// mapping by the index name would never match.
#[test]
fn a_taken_number_past_the_check_is_the_field_error() {
    let mut t = app();
    let org = t.org("ТОВ «Альфа»");
    let cp = t.counterparty("ТОВ «Покупець»");
    let first = t.save_doc(sale(&t, org, cp, "2026-03-10", "1200"), false);
    let second = t.save_doc(sale(&t, org, cp, "2026-03-11", "100"), false);
    let raw = engine::testing::unguarded(|| {
        t.conn.execute(
            "UPDATE pri_core_documents SET number = ?1 WHERE id = ?2",
            rusqlite::params![first["number"].as_str(), second["id"].as_str()],
        )
    })
    .expect_err("the UNIQUE index refuses the taken number");
    let e = engine::Error::from(raw);
    assert_eq!(e.code(), 1001, "{e}");
    assert_eq!(e.data()["messages"][0]["field"], "number", "{e}");
}
