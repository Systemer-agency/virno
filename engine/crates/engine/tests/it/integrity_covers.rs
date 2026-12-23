//! Т6 mode `Covers` (`engine/src/platform/integrity/templates/covers.rs`): by key, the posted
//! consequences of a basis do not cover more than it offers. This is judged at write time,
//! differentially against the database state before the transaction, on both sides (a consequence
//! that increases the excess, or a basis reduced or unposted under its consequences), and
//! serialized by the database write lock when two clients write at once.
//!
//! The stub documents stand for a receipt (`test_receipt`: goods and quantities) and a customs
//! declaration on it (`test_decl`: the receipt in the header, goods and quantities); `test_split`
//! names its receipt in every row.

use std::sync::{Arc, Barrier};

use engine::invariants::{BasisRef, Claim, Covers, Gate, Offer, Outcome, Share};
use engine::prelude::*;
use engine::testing::{FnDocument, TestApp};
use engine::{Basis, RuleMeta};
use pretty_assertions::assert_eq;

const GOODS: Share = Share::Table {
    table: "goods",
    key: &["item"],
    value: "qty",
};

fn goods_table() -> TableMeta {
    TableMeta::new(
        "goods",
        "Товари",
        vec![
            FieldMeta::reference("item", "Номенклатура", "item"),
            FieldMeta::qty("qty", "Кількість"),
        ],
    )
}

/// A stub document of `ty` with the goods table; posts Дт 949 Кт 719 1,00.
fn stub(ty: &str, name: &str, header: Vec<FieldMeta>, table: TableMeta) -> FnDocument {
    let mut meta = DocumentTypeMeta::new(ty, name, name, "test")
        .table(table)
        .writes_entries();
    for f in header {
        meta = meta.field(f);
    }
    FnDocument::new(meta, |_ctx, _doc| {
        let mut set = MovementSet::new();
        set.entry(GlEntry::new("949", "719", Amount::from_int(1)));
        Ok(set)
    })
    .checked()
}

fn business(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::new("Тестова норма", "п. 1"))
        .gate(Gate::Commit)
        .outcome(Outcome::Business)
}

/// Declarations on a receipt cover at most its quantities, by item.
const DECLARATIONS: Covers = Covers::new(
    "test.declarations_cover_receipt",
    "Тест: митні декларації не покривають більше за надходження",
    "Тестова норма, п. 1",
    Offer::document(&["test_receipt"], GOODS),
    &[
        Claim::new("test_decl", BasisRef::Header("receipt"), GOODS),
        Claim::new(
            "test_split",
            BasisRef::Column("receipt"),
            Share::Table {
                table: "goods",
                key: &["item"],
                value: "qty",
            },
        ),
    ],
)
.fix("Зменште кількість у декларації")
.meta(business);

fn app() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            m.document(stub("test_receipt", "Надходження", vec![], goods_table()));
            m.document(stub(
                "test_decl",
                "Декларація",
                vec![
                    FieldMeta::reference("receipt", "Надходження", "test_receipt")
                        .link(engine::links::LinkKind::Executes),
                ],
                goods_table(),
            ));
            let mut split = goods_table();
            split.fields.push(
                FieldMeta::reference("receipt", "Надходження", "test_receipt")
                    .link(engine::links::LinkKind::Mentions),
            );
            m.document(stub("test_split", "Розподіл", vec![], split));
            m.rule(DECLARATIONS);
        })
        .build()
}

fn org(t: &mut TestApp) -> Id {
    let org = t.org("ТОВ «Тест»");
    t.set_policy(org, "2026-01-01", &AccountingPolicy::default());
    org
}

fn rows(goods: &[(Id, &str)]) -> Value {
    json!({"goods": goods.iter().map(|(i, q)| json!({"item": i, "qty": q})).collect::<Vec<_>>()})
}

fn save(t: &mut TestApp, ty: &str, org: Id, header: Value, tables: Value) -> Result<Id, RpcErr> {
    let doc = t.doc_json(ty, org, "2026-03-10", header, tables);
    t.call("doc.save", json!({"doc": doc, "post": true}))
        .map(|v| Id::parse(v["id"].as_str().unwrap()).unwrap())
}

type RpcErr = engine::testing::RpcError;

/// Rewrites the goods of a posted document and posts it again.
fn edit(t: &mut TestApp, id: Id, goods: &[(Id, &str)]) -> Result<Value, RpcErr> {
    let mut doc = t.ok("doc.get", json!({"id": id}));
    doc["tables"] = rows(goods);
    t.call("doc.save", json!({"doc": doc, "post": true}))
}

#[test]
fn a_second_declaration_on_the_same_receipt_is_refused_and_a_split_passes() {
    let mut t = app();
    let org = org(&mut t);
    let (a, b) = (t.goods("Болт"), t.goods("Гайка"));
    let receipt = save(
        &mut t,
        "test_receipt",
        org,
        json!({}),
        rows(&[(a, "1000"), (b, "1500")]),
    )
    .unwrap();
    let decl = |r: Id| json!({"receipt": r});
    save(
        &mut t,
        "test_decl",
        org,
        decl(receipt),
        rows(&[(a, "1000"), (b, "1500")]),
    )
    .unwrap();
    let err = save(
        &mut t,
        "test_decl",
        org,
        decl(receipt),
        rows(&[(a, "1000"), (b, "1500")]),
    )
    .unwrap_err();
    assert_eq!(err.code, 1001, "{}", err.message);
    let messages = err.data["messages"].as_array().unwrap();
    // One excess per item, each on the table of the declaration.
    assert_eq!(messages.len(), 2, "{}", err.data);
    assert!(
        messages.iter().all(|m| m["field"] == "goods"),
        "{}",
        err.data
    );
    assert!(
        err.message
            .contains("(Болт) покривають 2000, а підстава — лише 1000 (більше на 1000)"),
        "{}",
        err.message
    );
    // A partial clearance 60/40 of another receipt: within it.
    let other = save(&mut t, "test_receipt", org, json!({}), rows(&[(a, "1000")])).unwrap();
    save(&mut t, "test_decl", org, decl(other), rows(&[(a, "600")])).unwrap();
    save(&mut t, "test_decl", org, decl(other), rows(&[(a, "400")])).unwrap();
    let err = save(&mut t, "test_decl", org, decl(other), rows(&[(a, "0.001")])).unwrap_err();
    assert_eq!(err.code, 1001, "{}", err.message);
    // A draft claims nothing.
    let doc = t.doc_json(
        "test_decl",
        org,
        "2026-03-10",
        decl(other),
        rows(&[(a, "5")]),
    );
    t.ok("doc.save", json!({"doc": doc, "post": false}));
}

#[test]
fn rows_of_one_document_cover_each_their_own_basis() {
    let mut t = app();
    let org = org(&mut t);
    let a = t.goods("Болт");
    let r1 = save(&mut t, "test_receipt", org, json!({}), rows(&[(a, "10")])).unwrap();
    let r2 = save(&mut t, "test_receipt", org, json!({}), rows(&[(a, "5")])).unwrap();
    let split = |q1: &str, q2: &str| {
        json!({"goods": [
            {"receipt": r1, "item": a, "qty": q1},
            {"receipt": r2, "item": a, "qty": q2},
        ]})
    };
    // 10 of the first and 5 of the second: within each
    let id = save(&mut t, "test_split", org, json!({}), split("10", "5")).unwrap();
    // The same 15 split 8 / 7 on another document exceeds the second receipt by 7.
    let err = save(&mut t, "test_split", org, json!({}), split("0", "7")).unwrap_err();
    assert_eq!(err.code, 1001, "{}", err.message);
    assert_eq!(
        err.data["messages"].as_array().unwrap().len(),
        1,
        "{}",
        err.data
    );
    // The split itself may lower its share.
    let mut doc = t.ok("doc.get", json!({"id": id}));
    doc["tables"] = split("4", "5");
    t.ok("doc.save", json!({"doc": doc, "post": true}));
    save(&mut t, "test_split", org, json!({}), split("6", "0")).unwrap();
}

#[test]
fn the_commit_blocks_only_an_excess_the_transaction_grows() {
    let mut t = app();
    let org = org(&mut t);
    let a = t.goods("Болт");
    let receipt = save(&mut t, "test_receipt", org, json!({}), rows(&[(a, "100")])).unwrap();
    let decl = save(
        &mut t,
        "test_decl",
        org,
        json!({"receipt": receipt}),
        rows(&[(a, "100")]),
    )
    .unwrap();
    // An excess left by the data of an older program: the receipt shrank to 80 behind the rules.
    engine::testing::unguarded(|| {
        t.conn.execute(
            "UPDATE pri_core_documents SET body = json_set(body, '$.tables.goods[0].qty', '80') WHERE id = ?1",
            [receipt],
        )
    })
    .unwrap();
    // A repost that keeps the excess of 20 is recorded, not blocked.
    edit(&mut t, decl, &[(a, "100")]).unwrap();
    // One that grows it is blocked.
    let err = edit(&mut t, decl, &[(a, "101")]).unwrap_err();
    assert_eq!(err.code, 1001, "{}", err.message);
    assert!(err.message.contains("більше на 21"), "{}", err.message);
    // One that lowers it passes.
    edit(&mut t, decl, &[(a, "90")]).unwrap();
    // The full check reports the excess on the receipt and on the declaration.
    let r = t.ok("integrity.start", json!({"org": org}));
    let found: Vec<&Value> = r["findings"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(r["violations"].as_array().into_iter().flatten())
        .filter(|f| f["rule"] == DECLARATIONS.code || f["code"] == DECLARATIONS.code)
        .collect();
    assert_eq!(found.len(), 2, "{r}");
    for f in &found {
        let details = &f["details"];
        assert_eq!(details["basis"], json!(receipt), "{f}");
        assert_eq!(details["key"], json!([a]), "{f}");
        assert_eq!(details["offered"], json!("80"), "{f}");
        assert_eq!(details["claimed"], json!("90"), "{f}");
        assert_eq!(details["excess"], json!("10"), "{f}");
    }
}

#[test]
fn a_basis_cannot_be_edited_down_or_unposted_under_its_consequences() {
    let mut t = app();
    let org = org(&mut t);
    let a = t.goods("Болт");
    let receipt = save(&mut t, "test_receipt", org, json!({}), rows(&[(a, "100")])).unwrap();
    save(
        &mut t,
        "test_decl",
        org,
        json!({"receipt": receipt}),
        rows(&[(a, "80")]),
    )
    .unwrap();
    let err = edit(&mut t, receipt, &[(a, "70")]).unwrap_err();
    assert_eq!(err.code, 1001, "{}", err.message);
    assert_eq!(err.data["messages"][0]["field"], "goods", "{}", err.data);
    assert!(err.message.contains("більше на 10"), "{}", err.message);
    // Down to the consequences: within.
    edit(&mut t, receipt, &[(a, "80")]).unwrap();
    let err = t.err("doc.unpost", json!({"id": receipt}));
    assert_eq!(err.code, 1001, "{}", err.message);
    assert!(
        err.message.contains("лише 0 (більше на 80)"),
        "{}",
        err.message
    );
}

#[test]
fn a_declaration_whose_sides_have_different_keys_does_not_compile() {
    // `Covers::new` and `Claim::new` are `const fn` with assertions: a constant whose claim has
    // another arity than the offer, or a basis in a column without a table share, fails const
    // evaluation (a compile error). At run time the same assertions panic.
    let r = std::panic::catch_unwind(|| {
        let claims: &'static [Claim] = Box::leak(Box::new([Claim::new(
            "test_decl",
            BasisRef::Header("receipt"),
            Share::Header("qty"),
        )]));
        Covers::new(
            "test.bad",
            "Х",
            "Н",
            Offer::document(&["test_receipt"], GOODS),
            claims,
        )
    });
    assert!(r.is_err());
    let r = std::panic::catch_unwind(|| {
        Claim::new(
            "test_decl",
            BasisRef::Column("receipt"),
            Share::Header("qty"),
        )
    });
    assert!(r.is_err());
}

#[test]
fn a_declaration_naming_a_missing_column_does_not_build() {
    const MISSING: Covers = Covers::new(
        "test.missing",
        "Тест",
        "Тестова норма, п. 1",
        Offer::document(&["test_receipt"], GOODS),
        &[Claim::new(
            "test_decl",
            BasisRef::Header("receipt"),
            Share::Table {
                table: "goods",
                key: &["item"],
                value: "weight",
            },
        )],
    );
    let err = TestApp::builder()
        .configure(|m| {
            m.document(stub("test_receipt", "Надходження", vec![], goods_table()));
            m.document(stub(
                "test_decl",
                "Декларація",
                vec![FieldMeta::reference(
                    "receipt",
                    "Надходження",
                    "test_receipt",
                )],
                goods_table(),
            ));
            m.rule(MISSING);
        })
        .build_error();
    assert!(
        err.contains("column `goods.weight` is not a value of the document type `test_decl`"),
        "{err}"
    );
}

/// Two clients post a declaration of the whole receipt at the same time: the database write lock
/// (`BEGIN IMMEDIATE`) serializes them, and the rule reads the consequences inside the transaction
/// it judges, so exactly one passes.
#[test]
fn two_writers_cannot_overcover_one_basis() {
    let mut t = app();
    let org = org(&mut t);
    let a = t.goods("Болт");
    let receipt = save(&mut t, "test_receipt", org, json!({}), rows(&[(a, "100")])).unwrap();
    let dir = std::env::temp_dir().join(format!("covers-{}", Id::new()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("base.db");
    t.conn
        .execute("VACUUM INTO ?1", [path.to_str().unwrap()])
        .unwrap();
    let app = Arc::clone(&t.app);
    let doc = t.doc_json(
        "test_decl",
        org,
        "2026-03-10",
        json!({"receipt": receipt}),
        rows(&[(a, "100")]),
    );
    let barrier = Arc::new(Barrier::new(2));
    // The connections are opened one after the other (the first open of a database upgrades it
    // under the exclusive lock), so that the race under test is between the two writes.
    let conns: Vec<_> = (0..2).map(|_| app.open(&path).unwrap()).collect();
    let handles: Vec<_> = conns
        .into_iter()
        .map(|mut conn| {
            let (app, doc, barrier) = (Arc::clone(&app), doc.clone(), Arc::clone(&barrier));
            std::thread::spawn(move || {
                barrier.wait();
                app.call(&mut conn, "doc.save", json!({"doc": doc, "post": true}))
                    .map(|_| ())
                    .map_err(|e| RpcErr::from(e).code)
            })
        })
        .collect();
    let mut results: Vec<Result<(), i64>> =
        handles.into_iter().map(|h| h.join().unwrap()).collect();
    results.sort();
    assert_eq!(results, vec![Ok(()), Err(1001)]);
    let conn = app.open(&path).unwrap();
    let posted: i64 = conn
        .query_row(
            "SELECT count(*) FROM pri_core_documents WHERE type = 'test_decl' AND status = 'POSTED'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(posted, 1);
    drop(conn);
    std::fs::remove_dir_all(&dir).unwrap();
}
