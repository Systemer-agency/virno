//! Server-side sorting of `doc.list` and `catalog.list` (`orderBy`, `ascending`, pages in the same
//! order), direct filters (`dataIn`, `where`), the date of `doc.copy`, «Ввести на підставі» with
//! `DocumentType::based_on_check` (`doc.basedOnOption.list`, `doc.new` → 1006) and the optional
//! inputs of `doc.recalculate`.

use engine::document::BasedOnCheck;
use engine::prelude::*;
use engine::testing::TestFields;
use engine::testing::{FnDocument, TestApp};
use pretty_assertions::assert_eq;

/// Target type whose check depends on the source: `src.header.mode` = `blocked` → unavailable
/// with an alternative, `post` → needs a posted source; otherwise a context label.
struct Checked;

impl DocumentType for Checked {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::new(
            "ux_checked",
            "Перевірний документ",
            "Перевірні документи",
            "test",
        )
        .number_prefix("ПД-")
        .based_on(&["ux_src"])
        // The side: a test type whose base document only fills the draft.
        .base_side_none("test type: the base only fills the draft")
        .base_date(BaseDate::may_precede(
            "test type: the base only fills the draft",
        ))
        .field(
            FieldMeta::reference("counterparty", "Контрагент", "counterparty")
                .party(engine::meta::PartyMeta::default().settles()),
        )
    }

    fn based_on_check(
        &self,
        _ctx: &dyn engine::InteractiveReads,
        src: &Document,
    ) -> Result<BasedOnCheck> {
        Ok(match src.header.opt_str("mode").unwrap().as_deref() {
            Some("blocked") => BasedOnCheck::unavailable(
                "Цей документ складає контрагент: створіть «Простий документ» на підставі",
            )
            .with_alternative("ux_plain"),
            Some("post") if !src.is_posted() => BasedOnCheck::available()
                .needs_post()
                .reason("Документ-підставу ще не проведено: проведіть його"),
            _ => BasedOnCheck::available().label("Перевірний документ (особливий)"),
        })
    }

    fn new_draft(
        &self,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
        src: Option<&Document>,
    ) -> Result<()> {
        if let Some(cp) = src.and_then(|s| s.header.get("counterparty")) {
            doc.header.insert("counterparty".into(), cp.clone());
        }
        Ok(())
    }
}

fn app() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            m.document(
                FnDocument::new(
                    DocumentTypeMeta::new("ux_src", "Джерело", "Джерела", "test")
                        .number_prefix("ДЖ-")
                        .field(
                            FieldMeta::reference("counterparty", "Контрагент", "counterparty")
                                .key()
                                .party(engine::meta::PartyMeta::default().settles()),
                        )
                        .field(FieldMeta::amount("amount", "Сума"))
                        .field(FieldMeta::enumeration(
                            "mode",
                            "Режим",
                            &[
                                ("plain", "Звичайний"),
                                ("blocked", "Заборонений"),
                                ("post", "Після проведення"),
                            ],
                        )),
                    |_, doc| {
                        let mut set = MovementSet::new();
                        if let Some(a) = doc.header.opt_str("amount").unwrap() {
                            set.entry(GlEntry::new("361", "702", a.parse().unwrap()));
                        }
                        Ok(set)
                    },
                )
                .with_recalc(|_, doc| {
                    if let Some(a) = doc.header.get("amount").cloned() {
                        doc.totals.insert("total".into(), a);
                    } else {
                        doc.totals.remove("total");
                    }
                    Ok(())
                }),
            );
            m.document(FnDocument::new(
                DocumentTypeMeta::new("ux_plain", "Простий документ", "Прості документи", "test")
                    .based_on(&["ux_src"])
                    // The side: a test type whose base document only fills the draft.
                    .base_side_none("test type: the base only fills the draft")
                    .base_date(BaseDate::may_precede(
                        "test type: the base only fills the draft",
                    ))
                    .not_postable(),
                |_, _| Ok(MovementSet::new()),
            ));
            m.document(Checked);
            m.catalog(
                CatalogTypeMeta::new("ux_item", "Тестовий елемент", "Тестові елементи")
                    .hierarchical()
                    // `catalog.list {orderBy}` sorts only by a search key, so the fields the
                    // sorting test sorts by are keys (a key holds one stored value: an integer, not
                    // an amount).
                    .field(FieldMeta::int("price", "Ціна, грн").key())
                    .field(FieldMeta::reference("maker", "Виробник", "counterparty").key())
                    .field(
                        FieldMeta::enumeration(
                            "grade",
                            "Сорт",
                            &[("b", "Вищий"), ("a", "Перший"), ("c", "Другий")],
                        )
                        // `catalog.list {dataIn}` filters by a key of search only
                        .key(),
                    )
                    .field(FieldMeta::string("note", "Примітка").key()),
            );
        })
        .today(engine::testing::date("2026-10-30"))
        .build()
}

fn src(t: &mut TestApp, org: Id, date: &str, header: Value, post: bool) -> Id {
    let doc = t.doc_json("ux_src", org, date, header, json!({}));
    let v = t.save_doc(doc, post);
    Id::parse(v["id"].as_str().unwrap()).unwrap()
}

fn numbers(v: &Value) -> Vec<String> {
    v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["number"].as_str().unwrap().to_string())
        .collect()
}

fn names(v: &Value) -> Vec<String> {
    v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["name"].as_str().unwrap().to_string())
        .collect()
}

fn messages(err: &engine::testing::RpcError) -> Vec<(String, String)> {
    err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            (
                m["field"].as_str().unwrap().to_string(),
                m["message"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

/// Five documents: dates, amounts (one without), counterparties (one without), comments.
fn journal(t: &mut TestApp) -> (Id, Vec<Id>) {
    let org = t.org("ТОВ «Тест»");
    let beta = t.counterparty("Бета");
    let alfa = t.counterparty("Альфа");
    let iva = t.counterparty("Іванов");
    let rows = [
        ("2026-03-02", Some("300.00"), Some(beta), "весна", true),
        ("2026-03-01", Some("1200.50"), Some(alfa), "", false),
        ("2026-03-03", None, None, "Аванс", true),
        ("2026-03-01", Some("15.00"), Some(iva), "березень", false),
        ("2026-03-04", Some("1200.50"), Some(beta), "", true),
    ];
    let mut ids = Vec::new();
    for (date, amount, cp, comment, post) in rows {
        let mut header = json!({"mode": "plain"});
        if let Some(a) = amount {
            header["amount"] = json!(a);
        }
        if let Some(c) = cp {
            header["counterparty"] = json!(c);
        }
        let mut doc = t.doc_json("ux_src", org, date, header, json!({}));
        doc["comment"] = json!(comment);
        let v = t.save_doc(doc, post);
        ids.push(Id::parse(v["id"].as_str().unwrap()).unwrap());
    }
    (org, ids)
}

#[test]
fn doc_list_sorts_by_every_key_in_both_directions() {
    let mut t = app();
    let (org, _) = journal(&mut t);
    let list = |t: &mut TestApp, key: &str, asc: Option<bool>| {
        let mut p = json!({"org": org, "orderBy": key});
        if let Some(a) = asc {
            p["ascending"] = json!(a);
        }
        numbers(&t.ok("doc.list", p))
    };
    // Numbers by creation: ДЖ-000001 … ДЖ-000005 (dates 02.03, 01.03, 03.03, 01.03, 04.03).
    let n = |i: &[u32]| -> Vec<String> { i.iter().map(|i| format!("ДЖ-{i:06}")).collect() };
    // By date, newest first by default; ties break by the moment (seq) in the same direction.
    assert_eq!(list(&mut t, "DATE", None), n(&[5, 3, 1, 4, 2]));
    assert_eq!(list(&mut t, "DATE", Some(true)), n(&[2, 4, 1, 3, 5]));
    // The other keys default to ascending.
    assert_eq!(list(&mut t, "NUMBER", None), n(&[1, 2, 3, 4, 5]));
    assert_eq!(list(&mut t, "NUMBER", Some(false)), n(&[5, 4, 3, 2, 1]));
    // total: numerically (15 < 300 < 1200.50), the document without a sum last in both directions
    assert_eq!(list(&mut t, "TOTAL", Some(true)), n(&[4, 1, 2, 5, 3]));
    assert_eq!(list(&mut t, "TOTAL", Some(false)), n(&[5, 2, 1, 4, 3]));
    // counterparty: by name in the Ukrainian order (Альфа, Бета, Іванов), without one last
    assert_eq!(
        list(&mut t, "COUNTERPARTY", Some(true)),
        n(&[2, 1, 5, 4, 3])
    );
    assert_eq!(
        list(&mut t, "COUNTERPARTY", Some(false)),
        n(&[4, 5, 1, 2, 3])
    );
    // status: draft < posted
    assert_eq!(list(&mut t, "STATUS", Some(true)), n(&[2, 4, 1, 3, 5]));
    assert_eq!(list(&mut t, "STATUS", Some(false)), n(&[5, 3, 1, 4, 2]));
    // comment: case-insensitive, Ukrainian order («березень» before «весна»), empty last
    assert_eq!(list(&mut t, "COMMENT", Some(true)), n(&[3, 4, 1, 2, 5]));
    assert_eq!(list(&mut t, "COMMENT", Some(false)), n(&[1, 4, 3, 5, 2]));
    // type: one type here, so the moment decides
    assert_eq!(list(&mut t, "TYPE", Some(true)), n(&[2, 4, 1, 3, 5]));
    // An unknown key is a field error.
    let err = t.err("doc.list", json!({"orderBy": "amount"}));
    assert_eq!(err.code, 1001);
    assert_eq!(messages(&err)[0].0, "orderBy");
}

#[test]
fn doc_list_pages_continue_the_sorted_order() {
    let mut t = app();
    let (org, _) = journal(&mut t);
    for key in [
        "DATE",
        "NUMBER",
        "TOTAL",
        "COUNTERPARTY",
        "STATUS",
        "COMMENT",
        "TYPE",
    ] {
        for asc in [true, false] {
            let full = numbers(&t.ok(
                "doc.list",
                json!({"org": org, "orderBy": key, "ascending": asc}),
            ));
            let mut paged = Vec::new();
            for offset in [0, 2, 4] {
                let page = t.ok(
                    "doc.list",
                    json!({"org": org, "orderBy": key, "ascending": asc, "limit": 2, "offset": offset}),
                );
                assert_eq!(page["total"], 5);
                paged.extend(numbers(&page));
            }
            assert_eq!(paged, full, "{key} {asc}");
        }
    }
}

#[test]
fn doc_list_type_order_follows_the_labels() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    let s = src(&mut t, org, "2026-03-01", json!({"mode": "plain"}), false);
    for target in ["ux_checked", "ux_plain"] {
        let d = t.ok(
            "doc.new",
            json!({"type": target, "org": org, "basedOn": s, "date": "2026-03-01"}),
        );
        t.save_doc(d, false);
    }
    let types: Vec<String> = t.ok("doc.list", json!({"org": org, "orderBy": "TYPE"}))["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["typeLabel"].as_str().unwrap().to_string())
        .collect();
    // «Джерело» < «Перевірний документ» < «Простий документ»
    assert_eq!(
        types,
        vec!["Джерело", "Перевірний документ", "Простий документ"]
    );
}

#[test]
fn doc_list_where_filters_and_checks_field_names() {
    let mut t = app();
    let (org, ids) = journal(&mut t);
    let beta = t.doc(ids[0]).header["counterparty"].clone();
    let alfa = t.doc(ids[1]).header["counterparty"].clone();
    let v = t.ok(
        "doc.list",
        json!({"org": org, "where": {"counterparty": {"in": [beta, alfa]}}, "orderBy": "NUMBER"}),
    );
    assert_eq!(numbers(&v), vec!["ДЖ-000001", "ДЖ-000002", "ДЖ-000005"]);
    // An empty list matches nothing.
    let v = t.ok(
        "doc.list",
        json!({"org": org, "where": {"counterparty": {"in": []}}}),
    );
    assert_eq!(v["total"], 0);
    // Names come from the keys of the metadata only.
    for bad in ["nope", "counterparty') OR 1=1 --"] {
        let err = t.err("doc.list", json!({"where": {bad: {"in": ["x"]}}}));
        assert_eq!(err.code, 1001, "{bad}");
        assert_eq!(messages(&err)[0].0, "where");
    }
    // Without the new inputs the output has no choice fields.
    let v = t.ok("doc.list", json!({"org": org}));
    assert!(
        v.get("applied").is_none() && v.get("relaxed").is_none(),
        "{v}"
    );
}

fn items(t: &mut TestApp) -> Vec<Id> {
    let alfa = t.counterparty("Альфа");
    let gamma = t.counterparty("Ґанок");
    let group = t.ok(
        "catalog.save",
        json!({"type": "ux_item", "item": {"name": "Група", "isGroup": true}}),
    );
    let mut ids = vec![Id::parse(group["id"].as_str().unwrap()).unwrap()];
    for (code, name, price, maker, grade, note) in [
        ("3", "Яблуко", Some(10), Some(gamma), "a", "сік"),
        ("1", "Ірис", Some(9), None, "b", ""),
        ("2", "Груша", Some(100), Some(alfa), "c", "Аромат"),
        ("4", "Їжак", None, Some(alfa), "b", "ґудзик"),
        ("5", "Єнот", Some(1), None, "a", "Є"),
    ] {
        let mut data = json!({"grade": grade, "note": note});
        if let Some(p) = price {
            data["price"] = json!(p);
        }
        if let Some(m) = maker {
            data["maker"] = json!(m);
        }
        let v = t.ok(
            "catalog.save",
            json!({"type": "ux_item", "item": {"code": code, "name": name, "data": data}}),
        );
        ids.push(Id::parse(v["id"].as_str().unwrap()).unwrap());
    }
    ids
}

#[test]
fn catalog_list_sorts_on_the_server_with_groups_first() {
    let mut t = app();
    items(&mut t);
    let list = |t: &mut TestApp, key: Option<&str>, asc: Option<bool>| {
        let mut p = json!({"type": "ux_item"});
        if let Some(k) = key {
            p["orderBy"] = json!(k);
        }
        if let Some(a) = asc {
            p["ascending"] = json!(a);
        }
        names(&t.ok("catalog.list", p))
    };
    let s = |v: &[&str]| -> Vec<String> { v.iter().map(|s| s.to_string()).collect() };
    // By name (the default), in Ukrainian alphabetical order: Г < Є < І < Ї < Я.
    assert_eq!(
        list(&mut t, None, None),
        s(&["Група", "Груша", "Єнот", "Ірис", "Їжак", "Яблуко"])
    );
    assert_eq!(
        list(&mut t, Some("name"), Some(false)),
        s(&["Група", "Яблуко", "Їжак", "Ірис", "Єнот", "Груша"])
    );
    assert_eq!(
        list(&mut t, Some("code"), None),
        s(&["Група", "Ірис", "Груша", "Яблуко", "Їжак", "Єнот"])
    );
    // An integer data field numerically (1 < 9 < 10 < 100, not as text), empty last in both
    // directions.
    assert_eq!(
        list(&mut t, Some("price"), Some(true)),
        s(&["Група", "Єнот", "Ірис", "Яблуко", "Груша", "Їжак"])
    );
    assert_eq!(
        list(&mut t, Some("price"), Some(false)),
        s(&["Група", "Груша", "Яблуко", "Ірис", "Єнот", "Їжак"])
    );
    // A reference by the name of the referenced item (Альфа < Ґанок), ties by name.
    assert_eq!(
        list(&mut t, Some("maker"), Some(true)),
        s(&["Група", "Груша", "Їжак", "Яблуко", "Єнот", "Ірис"])
    );
    // An enum by its label: «Вищий» (b) < «Другий» (c) < «Перший» (a).
    assert_eq!(
        list(&mut t, Some("grade"), Some(true)),
        s(&["Група", "Ірис", "Їжак", "Груша", "Єнот", "Яблуко"])
    );
    // text: case-insensitive Ukrainian order, empty last
    assert_eq!(
        list(&mut t, Some("note"), Some(true)),
        s(&["Група", "Груша", "Їжак", "Єнот", "Яблуко", "Ірис"])
    );
    // pages continue the order
    let full = list(&mut t, Some("price"), Some(false));
    let mut paged = Vec::new();
    for offset in [0, 4] {
        let v = t.ok(
            "catalog.list",
            json!({"type": "ux_item", "orderBy": "price", "ascending": false, "limit": 4, "offset": offset}),
        );
        assert_eq!(v["total"], 6);
        paged.extend(names(&v));
    }
    assert_eq!(paged, full);
    // A field the type does not have, or a malformed name: 1001 on `orderBy`.
    for bad in ["weight", "price DESC; --"] {
        let err = t.err("catalog.list", json!({"type": "ux_item", "orderBy": bad}));
        assert_eq!(err.code, 1001, "{bad}");
        assert_eq!(messages(&err)[0].0, "orderBy");
    }
}

#[test]
fn catalog_list_data_in_filters_by_metadata_fields() {
    let mut t = app();
    items(&mut t);
    let v = t.ok(
        "catalog.list",
        json!({"type": "ux_item", "dataIn": {"grade": ["a", "c"]}}),
    );
    assert_eq!(names(&v), vec!["Груша", "Єнот", "Яблуко"]);
    // A single value counts as a one-item list; groups have no data and do not match.
    let v = t.ok(
        "catalog.list",
        json!({"type": "ux_item", "dataIn": {"grade": "b"}}),
    );
    assert_eq!(names(&v), vec!["Ірис", "Їжак"]);
    let v = t.ok(
        "catalog.list",
        json!({"type": "ux_item", "dataIn": {"grade": []}}),
    );
    assert_eq!(v["total"], 0);
    let err = t.err(
        "catalog.list",
        json!({"type": "ux_item", "dataIn": {"color": ["red"]}}),
    );
    assert_eq!(err.code, 1001);
    assert_eq!(
        messages(&err),
        vec![(
            "dataIn".to_string(),
            "Довідник «Тестовий елемент» не має реквізиту «color»".to_string()
        )]
    );
    // The old list is unchanged without the new inputs.
    let v = t.ok("catalog.list", json!({"type": "ux_item"}));
    assert_eq!(v["total"], 6);
    assert!(
        v.get("applied").is_none() && v.get("relaxed").is_none(),
        "{v}"
    );
}

#[test]
fn ukrainian_sort_key_follows_the_alphabet() {
    let mut words = vec![
        "яр", "ірис", "Ґава", "гора", "Єва", "ель", "їжа", "иній", "йод", "ь", "Abc", "123",
    ];
    words.sort_by_key(|w| engine::catalog::uk_sort_key(w));
    assert_eq!(
        words,
        vec![
            "123", "Abc", "гора", "Ґава", "ель", "Єва", "иній", "ірис", "їжа", "йод", "ь", "яр"
        ]
    );
}

#[test]
fn doc_copy_takes_the_working_date() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    let s = src(
        &mut t,
        org,
        "2025-03-10",
        json!({"mode": "plain", "amount": "5.00"}),
        true,
    );
    let copy = t.ok("doc.copy", json!({"id": s, "date": "2026-10-01"}));
    assert_eq!(copy["date"], "2026-10-01");
    assert_eq!(copy["header"]["amount"], "5.00");
    assert_eq!(copy["status"], "DRAFT");
    assert_eq!(copy["number"], "");
    // Without `date` the copy is dated like `doc.new`: today, or the first open day.
    let copy = t.ok("doc.copy", json!({"id": s}));
    assert_eq!(copy["date"], "2026-10-30");
    t.set_lock(org, Some("2026-10-31"));
    let copy = t.ok("doc.copy", json!({"id": s}));
    assert_eq!(copy["date"], "2026-11-01");
    let err = t.err("doc.copy", json!({"id": s, "date": "2026-13-01"}));
    assert_eq!(err.code, 1001);
    assert_eq!(messages(&err)[0].0, "date");
}

#[test]
fn based_on_options_report_availability_reasons_and_alternatives() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    let plain = src(&mut t, org, "2026-03-01", json!({"mode": "plain"}), false);
    let blocked = src(&mut t, org, "2026-03-01", json!({"mode": "blocked"}), true);
    let unposted = src(&mut t, org, "2026-03-01", json!({"mode": "post"}), false);
    let posted = src(
        &mut t,
        org,
        "2026-03-01",
        json!({"mode": "post", "amount": "1.00"}),
        true,
    );

    // Registered order: ux_plain, then ux_checked (with its context label).
    assert_eq!(
        t.ok("doc.basedOnOption.list", json!({"id": plain})),
        json!([
            {"type": "ux_plain", "label": "Простий документ", "available": true, "needsPost": false},
            {"type": "ux_checked", "label": "Перевірний документ (особливий)", "available": true, "needsPost": false},
        ])
    );
    // Unavailable items go after the available ones, with the reason and the alternative.
    assert_eq!(
        t.ok("doc.basedOnOption.list", json!({"id": blocked})),
        json!([
            {"type": "ux_plain", "label": "Простий документ", "available": true, "needsPost": false},
            {"type": "ux_checked", "label": "Перевірний документ", "available": false,
             "reason": "Цей документ складає контрагент: створіть «Простий документ» на підставі",
             "needsPost": false, "alternative": "ux_plain", "alternativeLabel": "Простий документ"},
        ])
    );
    // A type that needs a posted source: available, `needsPost` with the reason.
    assert_eq!(
        t.ok("doc.basedOnOption.list", json!({"id": unposted}))[1],
        json!({"type": "ux_checked", "label": "Перевірний документ", "available": true,
               "reason": "Документ-підставу ще не проведено: проведіть його", "needsPost": true})
    );
    assert_eq!(
        t.ok("doc.basedOnOption.list", json!({"id": posted}))[1]["needsPost"],
        false
    );
    // A source that no type can be entered on.
    let draft = t.ok(
        "doc.new",
        json!({"type": "ux_plain", "org": org, "basedOn": plain}),
    );
    let saved = t.save_doc(draft, false);
    assert_eq!(
        t.ok("doc.basedOnOption.list", json!({"id": saved["id"]})),
        json!([])
    );
    // errors: a malformed id (1001), a missing document (not found)
    assert_eq!(
        t.err("doc.basedOnOption.list", json!({"id": "x"})).code,
        1001
    );
    assert_eq!(t.err("doc.basedOnOption.list", json!({})).code, 1001);
    let missing = t.err("doc.basedOnOption.list", json!({"id": Id::new()}));
    assert_ne!(missing.code, 1001);
}

#[test]
fn doc_new_on_an_unavailable_source_fails_with_the_reason() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    let blocked = src(&mut t, org, "2026-03-01", json!({"mode": "blocked"}), true);
    let err = t.err(
        "doc.new",
        json!({"type": "ux_checked", "org": org, "basedOn": blocked}),
    );
    assert_eq!(err.code, 1006, "{err:?}");
    assert_eq!(
        err.message,
        "Цей документ складає контрагент: створіть «Простий документ» на підставі"
    );
    // the alternative works
    let d = t.ok(
        "doc.new",
        json!({"type": "ux_plain", "org": org, "basedOn": blocked}),
    );
    assert_eq!(d["basedOn"], json!(blocked));

    let unposted = src(&mut t, org, "2026-03-01", json!({"mode": "post"}), false);
    let err = t.err(
        "doc.new",
        json!({"type": "ux_checked", "org": org, "basedOn": unposted}),
    );
    assert_eq!(err.code, 1006);
    assert_eq!(
        err.message,
        "Документ-підставу ще не проведено: проведіть його"
    );
    t.ok("doc.post", json!({"id": unposted}));
    let d = t.ok(
        "doc.new",
        json!({"type": "ux_checked", "org": org, "basedOn": unposted, "date": "2026-03-05"}),
    );
    assert_eq!(d["basedOn"], json!(unposted));
    assert_eq!(d["date"], "2026-03-05");
    assert!(d.get("choiceNotices").is_none(), "{d}");
}

#[test]
fn doc_recalc_accepts_changed_paths() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    let doc = t.doc_json(
        "ux_src",
        org,
        "2026-03-01",
        json!({"amount": "7"}),
        json!({}),
    );
    let v = t.ok(
        "doc.recalculate",
        json!({"doc": doc, "changed": ["amount"]}),
    );
    assert_eq!(v["totals"]["total"], "7.00");
    assert!(v.get("choiceNotices").is_none(), "{v}");
    let err = t.err("doc.recalculate", json!({"doc": doc, "changed": "amount"}));
    assert_eq!(err.code, 1001);
    assert_eq!(messages(&err)[0].0, "changed");
    // `choiceNotices` sent back with a document is ignored on saving
    let mut v = v;
    v["choiceNotices"] = json!([{"field": "amount", "message": "x"}]);
    let saved = t.save_doc(v, false);
    assert!(saved.get("choiceNotices").is_none());
}

#[test]
fn discover_lists_the_new_inputs() {
    use engine::platform::api::openrpc::livr_schema;
    let mut t = app();
    let d = t.ok("rpc.discover", json!({}));
    let methods = d["methods"].as_array().unwrap();
    let by_name = |name: &str| methods.iter().find(|m| m["name"] == name).unwrap().clone();
    let options = by_name("doc.basedOnOption.list");
    assert_eq!(options["x-kind"], "QUERY");
    assert_eq!(livr_schema(&options), json!({"id": ["required", "uuid"]}));
    let list = livr_schema(&by_name("doc.list"));
    for key in ["choice", "choiceAll", "where", "orderBy"] {
        assert!(list.get(key).is_some(), "doc.list {key}");
    }
    let cat = livr_schema(&by_name("catalog.list"));
    for key in ["choice", "choiceAll", "dataIn", "orderBy", "ascending"] {
        assert!(cat.get(key).is_some(), "catalog.list {key}");
    }
    assert_eq!(livr_schema(&by_name("doc.copy"))["date"], "date");
    assert_eq!(
        livr_schema(&by_name("doc.recalculate"))["changed"],
        json!({"list_of": "string"})
    );
}

/// A purchase-like document with the shared contract helpers of the engine: the contract is
/// bound to the counterparty and to the contract kinds of a purchase, filled automatically.
fn choice_app() -> TestApp {
    use engine::core_catalogs::{PURCHASE_CONTRACTS, contract_ref, counterparty_ref};
    TestApp::builder()
        .configure(|m| {
            m.document(FnDocument::new(
                DocumentTypeMeta::new("ux_buy", "Закупівля", "Закупівлі", "test")
                    .based_on(&["ux_buy"])
                    // The side: a test type whose base document only fills the draft.
                    .base_side_none("test type: the base only fills the draft")
                    .base_date(BaseDate::may_precede(
                        "test type: the base only fills the draft",
                    ))
                    .field(counterparty_ref("counterparty", "Постачальник", "contract").required())
                    .field(
                        contract_ref("contract", "Договір", "counterparty", PURCHASE_CONTRACTS)
                            .required(),
                    )
                    .field(FieldMeta::amount("amount", "Сума")),
                |_, _| Ok(MovementSet::new()),
            ));
        })
        .today(engine::testing::date("2026-03-31"))
        .build()
}

fn ids(v: &Value) -> Vec<String> {
    v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn choice_filters_lists_links_fields_and_checks_posting() {
    let mut t = choice_app();
    let org = t.org("ТОВ «Тест»");
    let office = t.counterparty("ТОВ «Офіс-Центр»");
    let sweet = t.counterparty("ТОВ «Солодкий світ»");
    let office_buy = t.contract(org, engine::typed::Ref::new(office), "PURCHASE");
    let _office_sell = t.contract(org, engine::typed::Ref::new(office), "SALE");
    let sweet_buy = t.contract(org, engine::typed::Ref::new(sweet), "PURCHASE");
    let choice = |cp: Value| {
        json!({"form": "document:ux_buy", "field": "contract", "org": org,
               "date": "2026-03-10", "values": {"counterparty": cp}})
    };

    // The picker: only the purchase contract of the chosen supplier, with chips.
    let v = t.ok(
        "catalog.list",
        json!({"type": "contract", "org": org, "choice": choice(json!(office))}),
    );
    assert_eq!(ids(&v), vec![office_buy.to_string()]);
    let params: Vec<&str> = v["applied"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["param"].as_str().unwrap())
        .collect();
    assert!(
        params.contains(&"counterparty") && params.contains(&"kind"),
        "{v}"
    );
    // With no supplier yet, every purchase contract of the organization is offered.
    let v = t.ok(
        "catalog.list",
        json!({"type": "contract", "org": org, "choice": choice(Value::Null)}),
    );
    assert_eq!(v["total"], 2, "{v}");

    // doc.recalculate {changed}: the only contract of the supplier is filled in
    let doc = t.doc_json(
        "ux_buy",
        org,
        "2026-03-10",
        json!({"counterparty": office}),
        json!({}),
    );
    let v = t.ok(
        "doc.recalculate",
        json!({"doc": doc, "changed": ["counterparty"]}),
    );
    assert_eq!(v["header"]["contract"], json!(office_buy));
    // Another supplier: the contract is cleared (with a notice) and the new one filled.
    let mut doc = v.clone();
    doc["header"]["counterparty"] = json!(sweet);
    let v = t.ok(
        "doc.recalculate",
        json!({"doc": doc, "changed": ["counterparty"]}),
    );
    assert_eq!(v["header"]["contract"], json!(sweet_buy));
    let notices = v["choiceNotices"].as_array().cloned().unwrap_or_default();
    assert!(
        notices.iter().any(|n| n["field"] == "contract"),
        "{notices:?}"
    );
    // Without `changed`, nothing is touched.
    let mut doc = v.clone();
    doc["header"]["counterparty"] = json!(office);
    let v = t.ok("doc.recalculate", json!({"doc": doc}));
    assert_eq!(v["header"]["contract"], json!(sweet_buy));

    // A draft with a contract of another counterparty is saved with a warning …
    let saved = t.save_doc(v, false);
    let warnings = saved["warnings"].as_array().cloned().unwrap_or_default();
    assert!(warnings.iter().any(|w| w["field"] == "contract"), "{saved}");
    // … and posting it is one error on the contract
    let err = t.err("doc.post", json!({"id": saved["id"]}));
    assert_eq!(err.code, 1001, "{err:?}");
    let fields: Vec<String> = messages(&err).into_iter().map(|(f, _)| f).collect();
    assert_eq!(fields, vec!["contract"]);
    assert!(
        messages(&err)[0].1.contains("іншим контрагентом"),
        "{err:?}"
    );

    // doc.new on a source: the links run on the copied counterparty
    let good = t.doc_json(
        "ux_buy",
        org,
        "2026-03-11",
        json!({"counterparty": office, "contract": office_buy}),
        json!({}),
    );
    let good = t.save_doc(good, true);
    let d = t.ok(
        "doc.new",
        json!({"type": "ux_buy", "org": org, "basedOn": good["id"]}),
    );
    assert_eq!(d["basedOn"], good["id"]);
}

/// `catalog.save` with an invalid card field still reports the choice conditions of the other
/// fields, so the accountant sees all the card's errors together, one per field.
#[test]
fn catalog_save_reports_choice_errors_with_the_card_errors() {
    use engine::core_catalogs::{PURCHASE_CONTRACTS, contract_ref, counterparty_ref};
    let mut t = TestApp::builder()
        .configure(|m| {
            m.catalog(
                CatalogTypeMeta::new("ux_card", "Тестова картка", "Тестові картки")
                    .field(FieldMeta::string("note", "Примітка").required())
                    .field(counterparty_ref("supplier", "Постачальник", "contract"))
                    .field(contract_ref(
                        "contract",
                        "Договір",
                        "supplier",
                        PURCHASE_CONTRACTS,
                    )),
            );
        })
        .today(engine::testing::date("2026-03-31"))
        .build();
    let org = t.org("ТОВ «Тест»");
    let office = t.counterparty("ТОВ «Офіс-Центр»");
    let sweet = t.counterparty("ТОВ «Солодкий світ»");
    let sweet_buy = t.contract(org, engine::typed::Ref::new(sweet), "PURCHASE");
    let card = |note: &str| {
        json!({"type": "ux_card", "item": {"name": "Картка", "data": {
            "note": note, "supplier": office, "contract": sweet_buy}}})
    };

    // The required note is empty and the contract belongs to another counterparty: both.
    let err = t.err("catalog.save", card(""));
    assert_eq!(err.code, 1001, "{err:?}");
    let fields: Vec<String> = messages(&err).into_iter().map(|(f, _)| f).collect();
    assert_eq!(fields, vec!["data.note", "data.contract"], "{err:?}");
    // The note filled in: the contract alone.
    let err = t.err("catalog.save", card("є"));
    let fields: Vec<String> = messages(&err).into_iter().map(|(f, _)| f).collect();
    assert_eq!(fields, vec!["data.contract"], "{err:?}");
}
