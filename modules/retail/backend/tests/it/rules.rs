//! The document rule `retail.sales_match_ledger`: a test document writes «Роздрібні продажі»
//! without the revenue that the Z-report always posts, a defect the public API cannot produce. The
//! legal operations are accounting scenarios.

use engine::Cap;
use engine::ports::{LossBase, LossNorm, NaturalLossNorms};
use engine::prelude::*;
use engine::stock::{CostingProvider, StockKey};
use engine::testing::{FnDocument, TestApp};
use mod_retail::RetailModule;

/// The provider of the costing protocol the module requires (the test posts no issues).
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

/// The calculator `inventory.costing` of the provider the module runs after (the test values no request).
struct NoCostingCalc;

impl Calculator for NoCostingCalc {
    fn code(&self) -> &str {
        "inventory.costing"
    }

    fn watches(&self) -> &[&str] {
        &["stock"]
    }

    fn values_costing_requests(&self) -> bool {
        true
    }

    fn recalc(&self, _: &mut DerivedTx<'_, '_>, _: &Id, _: &[DimKey], _: Moment) -> Result<()> {
        Ok(())
    }
}

/// A provider of the natural loss norms, which the module requires (the test writes nothing off).
struct NoNorms;

impl NaturalLossNorms for NoNorms {
    fn load(&self, _: &dyn engine::posting::PostingReads, id: &Id) -> Result<LossNorm> {
        Err(Error::business(format!("норми {id} немає")))
    }

    fn in_effect(
        &self,
        _: &dyn engine::posting::BoundedReads,
        _: Date,
        _: LossBase,
        _: Option<Id>,
    ) -> Result<Vec<LossNorm>> {
        Ok(Vec::new())
    }

    fn regrading_group(
        &self,
        _: &dyn engine::posting::BoundedReads,
        _: &Id,
    ) -> Result<Option<String>> {
        Ok(None)
    }
}

/// A stand-in for the norms catalog (with the capability the write-off fields name).
struct NormsCatalog;

impl CatalogType for NormsCatalog {
    fn meta(&self) -> CatalogTypeMeta {
        CatalogTypeMeta::new("test_loss_norm", "Норма", "Норми").capability(Cap::NaturalLossNorms)
    }
}

/// The check of one value for a test predicate that selects nothing.
fn holds_none(
    _: &dyn engine::InteractiveReads,
    _q: &engine::ChoiceHolds<'_>,
) -> engine::Result<bool> {
    Ok(false)
}

fn no_norms(
    _: &ReadCtx<'_>,
    _: &Id,
    _: &Value,
    _: Option<Date>,
) -> Result<std::collections::HashSet<Id>> {
    Ok(Default::default())
}

/// Stand-ins for the inventory module (they come before the retail module): the costing protocol
/// and its calculator, the natural loss norms with their catalog and predicate.
fn inventory_stand_ins(m: &mut ModuleBuilder<'_>) {
    m.contribute::<dyn CostingProvider>(NoCosting);
    m.calculator(NoCostingCalc);
    m.contribute::<dyn NaturalLossNorms>(NoNorms);
    m.catalog(NormsCatalog);
    m.contribute::<engine::app::ChoicePredicates>(ChoicePredicate {
        code: engine::ports::natural_loss::LOSS_NORM_OF_ITEM,
        target: "test_loss_norm",
        label: "Норма для групи товару",
        eval: no_norms,
        holds: holds_none,
    });
}

#[test]
fn sales_without_their_revenue_are_rolled_back() {
    // The inventory module stand-ins come before the retail module.
    let mut t = TestApp::builder()
        .configure(|m| {
            inventory_stand_ins(m);
            // A sale of 1 piece for 120,00 with VAT 20,00, without Дт 301 Кт 702, Дт 702 Кт 643.
            m.document(
                FnDocument::new(
                    DocumentTypeMeta::new("test_sales", "Тест", "Тест", "test")
                        .moves(&["retail.sales"])
                        .field(FieldMeta::reference("item", "Номенклатура", "item"))
                        .field(FieldMeta::reference("warehouse", "Склад", "warehouse")),
                    |_ctx, doc| {
                        let id = |f: &str| doc.header.get_id(f).ok().flatten().unwrap();
                        let mut set = MovementSet::new();
                        set.movement(
                            RegMovement::receipt("retail.sales")
                                .dim("warehouse", id("warehouse"))
                                .dim("item", id("item"))
                                .dim("rate", "20")
                                .qty("qty", Qty::from_int(1))
                                .amount("gross", Amount::from_int(120))
                                .amount("vat", Amount::from_int(20))
                                .amount("sale", Amount::from_int(120)),
                        );
                        Ok(set)
                    },
                )
                .checked(),
            );
        })
        .module(RetailModule)
        .build();
    let org = t.org("ТОВ «Магазин»");
    t.set_policy(org, "2026-01-01", &AccountingPolicy::default());
    let wh = t.warehouse("Магазин №1");
    let item = t.goods("Чайник");
    let doc = t.doc_json(
        "test_sales",
        org,
        "2026-03-10",
        json!({"warehouse": wh, "item": item}),
        json!({}),
    );
    let err = t
        .call("doc.save", json!({"doc": doc, "post": true}))
        .unwrap_err();
    assert_eq!(err.code, 1008, "{}", err.message);
    let v = &err.data["violations"][0];
    assert_eq!(v["code"], "retail.sales_match_ledger");
    assert_eq!(v["details"]["registerGross"], "120.00");
    assert_eq!(v["details"]["registerVat"], "20.00");
    assert_eq!(v["details"]["ledgerGross"], "0.00");
}

/// The state rule of `retail.stock` reports what a document of the test (not judged by the
/// document rules) left: goods without quantity at a sale value.
#[test]
fn a_store_balance_without_quantity_is_reported() {
    // The inventory module stand-ins come before the retail module.
    let mut t = TestApp::builder()
        .configure(|m| {
            inventory_stand_ins(m);
            m.document(FnDocument::new(
                DocumentTypeMeta::new("test_store", "Тест", "Тест", "test")
                    .moves(&["retail.stock"])
                    .field(FieldMeta::reference("item", "Номенклатура", "item"))
                    .field(FieldMeta::reference("warehouse", "Склад", "warehouse")),
                |_ctx, doc| {
                    let id = |f: &str| doc.header.get_id(f).ok().flatten().unwrap();
                    let (wh, item) = (id("warehouse"), id("item"));
                    let mut set = MovementSet::new();
                    // The sale value 50,00 without quantity.
                    set.movement(
                        RegMovement::receipt("retail.stock")
                            .dim("warehouse", wh)
                            .dim("item", item)
                            .qty("qty", Qty::ZERO)
                            .amount("sale", Amount::from_int(50)),
                    );
                    set.entry(
                        GlEntry::new("282", "719", Amount::from_int(50))
                            .dr_subs([item.to_string(), wh.to_string()]),
                    );
                    Ok(set)
                },
            ));
        })
        .module(RetailModule)
        .build();
    let org = t.org("ТОВ «Магазин»");
    t.set_policy(org, "2026-01-01", &AccountingPolicy::default());
    let wh = t.warehouse("Магазин №1");
    let item = t.goods("Чайник");
    let doc = t.doc_json(
        "test_store",
        org,
        "2026-03-10",
        json!({"warehouse": wh, "item": item}),
        json!({}),
    );
    t.ok("doc.save", json!({"doc": doc, "post": true}));
    let r = t.ok("integrity.start", json!({"org": org, "to": "2026-03-31"}));
    let v = r["violations"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|v| v["code"] == "retail.zero_qty_zero_sale")
        .unwrap_or_else(|| panic!("retail.zero_qty_zero_sale is not reported: {r:#}"));
    assert_eq!(v["details"]["sale"], "50.00");
    assert_eq!(v["details"]["qty"], "0.000");
}

/// The section «Роздріб» comes with the module, in its place in the menu: `order` 60, for an
/// organization with retail trade.
#[test]
fn the_module_registers_its_section() {
    let t = TestApp::builder()
        .configure(|m| {
            inventory_stand_ins(m);
        })
        .module(RetailModule)
        .build();
    let sections = t.app.sections();
    let section = sections
        .iter()
        .find(|s| s.code == "retail")
        .expect("the section of the module");
    assert_eq!(section.label, "Роздріб");
    assert_eq!(section.order, 60);
    assert_eq!(section.icon, "point_of_sale");
    assert_eq!(section.help, "retail");
    assert_eq!(
        section.hidden_hint.as_deref(),
        Some("організація не веде роздрібну торгівлю")
    );
    assert_eq!(
        serde_json::to_value(&section.visible).expect("visibility"),
        serde_json::json!({"op": "FLAG", "name": "hasRetail"})
    );
}
