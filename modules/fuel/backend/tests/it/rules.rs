//! The document rule `fuel.register_matches_ledger`: a test document records a vehicle's
//! consumption without the fuel write-off that the waybill always posts, a defect the public API
//! cannot produce. The legal operations are accounting scenarios.

use engine::prelude::*;
use engine::stock::{CostingProvider, StockKey};
use engine::testing::{FnDocument, TestApp};
use engine::typed::{Ref, RegisterRecord};
use mod_fuel::FuelModule;
use mod_fuel::registers::VehicleFuelRecord;

/// The provider of the costing protocol the module requires (the test posts no issues).
pub(crate) struct NoCosting;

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
pub(crate) struct NoCostingCalc;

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

#[test]
fn a_consumption_without_its_write_off_is_rolled_back() {
    // The inventory module stand-in comes before the fuel module (the driver's «працює на дату» is
    // not applied without the payroll module).
    let mut t = TestApp::builder()
        .configure(|m| {
            m.contribute::<dyn CostingProvider>(NoCosting);
            m.calculator(NoCostingCalc);
            // 10 l are consumed without Дт 23 Кт 203.
            m.document(
                FnDocument::new(
                    DocumentTypeMeta::new("test_consumption", "Тест", "Тест", "test")
                        .moves(&[VehicleFuelRecord::CODE])
                        .field(FieldMeta::reference("item", "Номенклатура", "item"))
                        .field(FieldMeta::reference("vehicle", "ТЗ", "vehicle"))
                        .field(FieldMeta::reference("driver", "Водій", "employee")),
                    |_ctx, doc| {
                        let id = |f: &str| doc.header.get_id(f).ok().flatten().unwrap();
                        let mut set = MovementSet::new();
                        set.movement(
                            VehicleFuelRecord {
                                vehicle: Ref::new(id("vehicle")),
                                driver: Ref::new(id("driver")),
                                item: Ref::new(id("item")),
                                norm_qty: Qty::ZERO,
                                actual_qty: Qty::from_int(10),
                                over_norm_qty: Qty::ZERO,
                                economy_qty: Qty::ZERO,
                            }
                            .receipt(),
                        );
                        Ok(set)
                    },
                )
                .checked(),
            );
        })
        .module(FuelModule)
        .build();
    let org = t.org("ТОВ «Перевізник»");
    t.set_policy(org, "2026-01-01", &AccountingPolicy::default());
    let fuel = t.goods("Дизельне пальне");
    let vehicle = t.catalog(
        "vehicle",
        "Вантажівка",
        json!({"org": org, "regNumber": "АА 0002 ВВ", "fuelItem": fuel}),
    );
    let driver = t.employee(org, "Водій Тест", json!({}));
    let doc = t.doc_json(
        "test_consumption",
        org,
        "2026-03-10",
        json!({"vehicle": vehicle, "driver": driver, "item": fuel}),
        json!({}),
    );
    let err = t
        .call("doc.save", json!({"doc": doc, "post": true}))
        .unwrap_err();
    assert_eq!(err.code, 1008, "{}", err.message);
    let v = &err.data["violations"][0];
    assert_eq!(v["code"], "fuel.register_matches_ledger");
    assert_eq!(v["details"]["registerQty"], "10.000");
    assert_eq!(v["details"]["ledgerQty"], "0.000");
}
