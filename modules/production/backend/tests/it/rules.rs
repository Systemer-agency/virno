//! The document rules of the module: a test document writes the production registers without the
//! entries that the module's documents always write, a defect the public API cannot produce. The
//! legal operations are accounting scenarios.

use engine::prelude::*;
use engine::stock::{CostingProvider, StockKey};
use engine::testing::{FnDocument, TestApp};
use mod_production::ProductionModule;

/// The provider of the costing protocol the module requires (the tests post no issues).
struct NoCosting;

impl CostingProvider for NoCosting {
    fn preview_issues(
        &self,
        _: &dyn engine::BoundedReads,
        _: &Id,
        _: Moment,
        lines: &[(StockKey, Qty)],
        _: Option<&engine::typed::AnyDocRef>,
    ) -> Result<Vec<Amount>> {
        Ok(vec![Amount::ZERO; lines.len()])
    }
}

/// A document of the test that writes one movement of `register` built from its header.
fn writer(
    code: &'static str,
    register: &'static str,
    build: fn(&Document) -> RegMovement,
) -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::new(code, "Тест", "Тест", "test")
            .moves(&[register])
            .field(FieldMeta::reference("item", "Номенклатура", "item"))
            .field(FieldMeta::reference("warehouse", "Склад", "warehouse"))
            .field(FieldMeta::reference("division", "Підрозділ", "division")),
        move |_ctx, doc| {
            let mut set = MovementSet::new();
            set.movement(build(doc));
            Ok(set)
        },
    )
    .checked()
}

fn id(doc: &Document, f: &str) -> Id {
    doc.header.get_id(f).ok().flatten().unwrap()
}

fn app() -> TestApp {
    TestApp::builder()
        .module(ProductionModule)
        .configure(|m| {
            m.contribute::<dyn CostingProvider>(NoCosting);
            // 5 loaves go to the warehouse at the planned cost of 100,00, without Дт 26 Кт 23.
            m.document(writer("test_output", "production.output", |doc| {
                RegMovement::receipt("production.output")
                    .dim("division", id(doc, "division"))
                    .dim("item", id(doc, "item"))
                    .dim("warehouse", id(doc, "warehouse"))
                    .dim("kind", "PRODUCT")
                    .qty("qty", Qty::from_int(5))
                    .amount("plannedAmount", Amount::from_int(100))
            }));
            // 3 kg of flour are issued to production without Дт 23 Кт 201.
            m.document(writer("test_issue", "production.issues", |doc| {
                RegMovement::receipt("production.issues")
                    .dim("division", id(doc, "division"))
                    .dim("item", id(doc, "item"))
                    .qty("qty", Qty::from_int(3))
            }));
        })
        .build()
}

fn rolled_back(ty: &str) -> engine::testing::RpcError {
    let mut t = app();
    let org = t.org("ТОВ «Пекарня»");
    t.set_policy(org, "2026-01-01", &AccountingPolicy::default());
    let wh = t.warehouse("Склад продукції");
    let item = t.goods("Хліб");
    let division = t.catalog("division", "Основний цех", json!({"org": org}));
    let doc = t.doc_json(
        ty,
        org,
        "2026-03-10",
        json!({"warehouse": wh, "item": item, "division": division}),
        json!({}),
    );
    t.call("doc.save", json!({"doc": doc, "post": true}))
        .unwrap_err()
}

fn codes(err: &engine::testing::RpcError) -> Vec<String> {
    err.data["violations"]
        .as_array()
        .map(|v| {
            v.iter()
                .map(|x| x["code"].as_str().unwrap().to_string())
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn an_output_without_its_entry_is_rolled_back() {
    let err = rolled_back("test_output");
    assert_eq!(err.code, 1008, "{}", err.message);
    assert_eq!(codes(&err), vec!["production.output_matches_ledger"]);
    let d = &err.data["violations"][0]["details"];
    assert_eq!(d["registerQty"], "5.000");
    assert_eq!(d["registerAmount"], "100.00");
    assert_eq!(d["ledgerAmount"], "0.00");
}

#[test]
fn an_issue_of_materials_without_its_register_is_rolled_back() {
    let err = rolled_back("test_issue");
    assert_eq!(err.code, 1008, "{}", err.message);
    assert_eq!(codes(&err), vec!["production.issues_match_ledger"]);
    let d = &err.data["violations"][0]["details"];
    assert_eq!(d["registerQty"], "3.000");
    assert_eq!(d["ledgerQty"], "0.000");
}

/// The production month-end rules (a closing gate; `integrity.start` of one month checks it as step
/// 39 does): a test document that the document rules do not check leaves 23 different from the WIP
/// of `production.calc`, 91 with a balance and 23 with a credit balance.
#[test]
fn the_month_end_rules_of_production_report_an_unbalanced_month() {
    let mut t = TestApp::builder()
        .module(ProductionModule)
        .configure(|m| {
            m.contribute::<dyn CostingProvider>(NoCosting);
            m.document(FnDocument::new(
                DocumentTypeMeta::new("test_month", "Тест", "Тест", "test")
                    .moves(&["production.calc"])
                    .field(FieldMeta::reference("item", "Номенклатура", "item"))
                    .field(FieldMeta::reference("division", "Підрозділ", "division"))
                    .field(FieldMeta::reference("article", "Стаття", "expense_item")),
                |ctx, doc| {
                    let chart = ctx.chart()?;
                    let (item, division, article) =
                        (id(doc, "item"), id(doc, "division"), id(doc, "article"));
                    let mut set = MovementSet::new();
                    // The levels valued the WIP at 100,00 …
                    set.movement(
                        RegMovement::receipt("production.calc")
                            .dim("division", division)
                            .dim("product", item)
                            .dim("article", article)
                            .amount("wip", Amount::from_int(100)),
                    );
                    let on23 = [
                        ("expense_item", article),
                        ("division", division),
                        ("item", item),
                    ];
                    // … but 23 holds 80,00
                    set.entry(
                        GlEntry::new("23", "719", Amount::from_int(80)).dr_by_kind(&chart, on23),
                    );
                    // 91 keeps 50,00 after the allocation
                    set.entry(
                        GlEntry::new("91", "719", Amount::from_int(50)).dr_by_kind(
                            &chart,
                            [("expense_item", article), ("division", division)],
                        ),
                    );
                    // 23 without a division and a product credited by 30,00
                    set.entry(
                        GlEntry::new("719", "23", Amount::from_int(30))
                            .cr_by_kind(&chart, [("expense_item", article)]),
                    );
                    Ok(set)
                },
            ));
        })
        .build();
    let org = t.org("ТОВ «Пекарня»");
    t.set_policy(org, "2026-01-01", &AccountingPolicy::default());
    let item = t.goods("Хліб");
    let division = t.catalog("division", "Основний цех", json!({"org": org}));
    let article = t.catalog("expense_item", "Сировина", json!({}));
    let doc = t.doc_json(
        "test_month",
        org,
        "2026-03-10",
        json!({"item": item, "division": division, "article": article}),
        json!({}),
    );
    t.ok("doc.save", json!({"doc": doc, "post": true}));
    let r = t.ok(
        "integrity.start",
        json!({"org": org, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    let all: Vec<Value> = ["violations", "findings"]
        .iter()
        .flat_map(|k| r[*k].as_array().cloned().unwrap_or_default())
        .collect();
    let of = |code: &str| -> Vec<Value> {
        all.iter()
            .filter(|v| v["code"] == code || v["rule"] == code)
            .cloned()
            .collect()
    };
    let wip = of("production.wip_matches_ledger");
    // The test division has 23 = 80,00 and WIP 100,00.
    assert!(
        wip.iter()
            .any(|v| v["details"]["ledger"] == "80.00" && v["details"]["wip"] == "100.00"),
        "{r:#}"
    );
    let overhead = of("production.overhead_fully_allocated");
    assert_eq!(overhead.len(), 1, "{r:#}");
    assert_eq!(overhead[0]["details"]["balance"], "50.00");
    let credit = of("production.wip_not_credit");
    assert_eq!(credit.len(), 1, "{r:#}");
    assert_eq!(credit[0]["details"]["ledger"], "-30.00");
}
