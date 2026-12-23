//! Search keys of document references to catalog items. A field can be declared a key
//! (`#[field(key)]`, `FieldMeta::key`): a header key gets a database index of form A, and a row key
//! the reference index `(item, organization, type, field)` (form B). «The documents of the type
//! that name the item in the field» is read by the key (`documents_naming`).

use engine::meta::{DocumentTypeMeta, FieldMeta, TableMeta};
use engine::prelude::*;
use engine::testing::{FnDocument, TestApp};
use serde_json::json;

fn trip() -> FnDocument {
    trip_with(None)
}

/// [`trip`] with one more field declared a key (`rate` of the header, `rows.weight` of a row).
fn trip_with(extra_key: Option<&str>) -> FnDocument {
    let key = |f: FieldMeta, path: &str| if extra_key == Some(path) { f.key() } else { f };
    FnDocument::new(
        DocumentTypeMeta::new("t_trip", "Подорожній лист", "Подорожні листи", "test")
            .number_prefix("ПЛ-")
            .fields(vec![
                FieldMeta::reference("store", "Склад", "warehouse").key(),
                key(FieldMeta::decimal("rate", "Ставка"), "rate"),
                FieldMeta::date("leaves", "Виїзд").key(),
            ])
            .table(TableMeta::new(
                "rows",
                "Рядки",
                vec![
                    FieldMeta::reference("store", "Склад", "warehouse").key(),
                    FieldMeta::string("note", "Примітка"),
                    key(FieldMeta::decimal("weight", "Вага"), "rows.weight"),
                    FieldMeta::date("until", "До").key(),
                ],
            )),
        |_, _| Ok(MovementSet::new()),
    )
}

fn app() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            m.document(trip());
        })
        .build()
}

fn ids(docs: Vec<Document>) -> Vec<Id> {
    docs.into_iter().map(|d| d.id).collect()
}

/// The documents that name an item in a header field or in a row, in any status, of their own
/// organization, by date; a field that is not declared is rejected, not answered with an empty
/// result.
#[test]
fn the_documents_naming_an_item_are_read_by_the_index() {
    let mut t = app();
    let org = t.org("ТОВ «Рейс»");
    let other = t.org("ТОВ «Інша»");
    let (a, b) = (t.warehouse("Склад А"), t.warehouse("Склад Б"));
    let save = |t: &mut TestApp, org: Id, date: &str, head: Id, row: Id, post: bool| -> Id {
        let doc = t.doc_json(
            "t_trip",
            org,
            date,
            json!({"store": head}),
            json!({"rows": [{"store": row}]}),
        );
        Id::parse(t.save_doc(doc, post)["id"].as_str().unwrap()).unwrap()
    };
    let d2 = save(&mut t, org, "2026-03-02", a, b, true);
    let d1 = save(&mut t, org, "2026-03-01", b, a, false);
    let d3 = save(&mut t, org, "2026-03-03", a, a, true);
    save(&mut t, other, "2026-03-01", a, a, true);
    let naming = |t: &TestApp, item: Id, field: &str| {
        ids(t.read(|ctx| {
            ctx.documents_naming(&org, engine::typed::AnyItemRef(item), "t_trip", field)
        }))
    };
    assert_eq!(naming(&t, a, "store"), vec![d2, d3]);
    assert_eq!(naming(&t, a, "rows.store"), vec![d1, d3]);
    assert_eq!(naming(&t, b, "store"), vec![d1]);
    assert_eq!(naming(&t, b, "rows.store"), vec![d2]);
    // A later body moves the rows: the index is written with it.
    let mut doc = t.read(|ctx| ctx.document(&d3));
    doc.header.insert("store".into(), json!(b));
    let mut v = serde_json::to_value(&doc).unwrap();
    v["id"] = json!(d3);
    t.save_doc(v, true);
    assert_eq!(naming(&t, a, "store"), vec![d2]);
    assert_eq!(naming(&t, b, "store"), vec![d1, d3]);
    // `TestApp::read` panics on the error of the read
    let refused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        t.read(|ctx| ctx.documents_naming(&org, engine::typed::AnyItemRef(a), "t_trip", "comment"))
    }));
    assert!(refused.is_err());
}

/// A key of a kind a stored value does not compare by (a decimal), of the header or of a row,
/// stops the build.
#[test]
fn a_key_of_a_wrong_kind_stops_the_build() {
    for (field, want) in [
        ("rate", "key `rate` of `t_trip`"),
        ("rows.weight", "key `rows.weight` of `t_trip`"),
    ] {
        let err = TestApp::builder()
            .configure(move |m| {
                m.document(trip_with(Some(field)));
            })
            .try_build()
            .err()
            .unwrap_or_else(|| panic!("{field}: the build must fail"))
            .to_string();
        assert!(err.contains(want), "{err}");
    }
}

/// A key range (`gte`, `lte`) reads the documents through the key's index: for a header key its
/// form A index, for a date row key the index of the row keys (form B), which is written with the
/// body and moved by a later one. A row key read without the organization or the types, and a range
/// over a row reference, are rejected.
#[test]
fn a_range_of_a_key_reads_the_documents_by_its_index() {
    let mut t = app();
    let org = t.org("ТОВ «Рейс»");
    let other = t.org("ТОВ «Інша»");
    let a = t.warehouse("Склад А");
    let save = |t: &mut TestApp, org: Id, leaves: &str, until: &[&str]| -> Id {
        let rows: Vec<serde_json::Value> = until
            .iter()
            .map(|u| json!({"store": a, "until": u}))
            .collect();
        let doc = t.doc_json(
            "t_trip",
            org,
            "2026-03-01",
            json!({"store": a, "leaves": leaves}),
            json!({"rows": rows}),
        );
        Id::parse(t.save_doc(doc, false)["id"].as_str().unwrap()).unwrap()
    };
    let d1 = save(&mut t, org, "2026-03-02", &["2026-03-05", "2026-03-04"]);
    let d2 = save(&mut t, org, "2026-03-10", &["2026-03-12"]);
    let d3 = save(&mut t, org, "2026-02-20", &["2026-02-25"]);
    save(&mut t, other, "2026-03-10", &["2026-03-12"]);
    let list = |t: &mut TestApp, w: serde_json::Value| -> Vec<String> {
        let mut v: Vec<String> = t.ok(
            "doc.list",
            json!({"org": org, "types": ["t_trip"], "where": w, "limit": 50}),
        )["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d["id"].as_str().unwrap().to_string())
            .collect();
        v.sort();
        v
    };
    let sorted = |ids: &[Id]| {
        let mut v: Vec<String> = ids.iter().map(Id::to_string).collect();
        v.sort();
        v
    };
    assert_eq!(
        list(&mut t, json!({"leaves": {"gte": "2026-03-02"}})),
        sorted(&[d1, d2])
    );
    assert_eq!(
        list(&mut t, json!({"leaves": {"lte": "2026-03-02"}})),
        sorted(&[d1, d3])
    );
    assert_eq!(
        list(
            &mut t,
            json!({"leaves": {"gte": "2026-03-01"}, "rows.until": {"lte": "2026-03-05"}})
        ),
        sorted(&[d1])
    );
    assert_eq!(
        list(&mut t, json!({"rows.until": {"gte": "2026-03-05"}})),
        sorted(&[d1, d2])
    );
    assert_eq!(
        list(&mut t, json!({"rows.until": {"eq": "2026-03-04"}})),
        sorted(&[d1])
    );
    assert_eq!(
        list(&mut t, json!({"rows.until": {"in": []}})),
        Vec::<String>::new()
    );
    // A later body moves the keys of its rows.
    let mut doc = t.read(|ctx| ctx.document(&d2));
    doc.tables.insert(
        "rows".into(),
        vec![
            [("until".to_string(), json!("2026-03-01"))]
                .into_iter()
                .collect(),
        ],
    );
    let mut v = serde_json::to_value(&doc).unwrap();
    v["id"] = json!(d2);
    t.save_doc(v, false);
    assert_eq!(
        list(&mut t, json!({"rows.until": {"gte": "2026-03-05"}})),
        sorted(&[d1])
    );
    for refused in [
        json!({"org": org, "where": {"rows.until": {"gte": "2026-03-01"}}}),
        json!({"types": ["t_trip"], "where": {"rows.until": {"gte": "2026-03-01"}}}),
        json!({"org": org, "types": ["t_trip"], "where": {"rows.store": {"gte": "x"}}}),
        json!({"org": org, "types": ["t_trip"], "where": {"rows.note": {"eq": "x"}}}),
        json!({"org": org, "types": ["t_trip"], "where": {"rows.until": {"blank": true}}}),
        json!({"org": org, "types": ["t_trip"], "where": {"leaves": {"gte": null}}}),
    ] {
        assert_eq!(t.err("doc.list", refused.clone()).code, 1001, "{refused}");
    }
}
