//! The calculators' narrow write: a calculator writes only its own derived rows. What its context
//! type rules out (a row of another source, a costing request, any `WriteCtx` write) is covered by
//! the `compile_fail` tests of `engine/crates/engine-seal` (`derived_*.rs`); these tests cover what
//! remains a runtime rule.

use engine::prelude::*;
use engine::testing::{FnDocument, TestApp};

const CODE: &str = "test_requests";

/// A calculator that adds a costing request to every stock receipt it sees (once). A request
/// belongs to the document itself («what to write off»); it is never a derived row.
struct RequestWriter;

impl Calculator for RequestWriter {
    fn code(&self) -> &str {
        CODE
    }

    fn watches(&self) -> &[&str] {
        &["stock"]
    }

    fn recalc(&self, tx: &mut DerivedTx<'_, '_>, _: &Id, keys: &[DimKey], _: Moment) -> Result<()> {
        for key in keys {
            let (Some(wh), Some(item), Some(batch)) = (key.dim(0), key.dim(1), key.dim(2)) else {
                continue;
            };
            let recorder = Id::parse(batch)?;
            if !tx.recorder_costing_requests(&recorder)?.is_empty() {
                continue;
            }
            let Some(doc) = tx.document_opt(&recorder)? else {
                continue;
            };
            let mut set = MovementSet::new();
            set.costing.push(CostingRequest::of_register(
                "stock",
                engine::stock::Loc::one(wh),
                Id::parse(item)?,
                Qty::from_int(1),
                "949",
                "281",
            ));
            let rec = Recorder::of(&doc);
            tx.write_movements(&rec, set)?;
        }
        Ok(())
    }
}

fn app() -> TestApp {
    TestApp::builder()
        .configure(|app| {
            app.document(
                FnDocument::new(
                    DocumentTypeMeta::new("test_receipt", "Надходження", "Надходження", "test")
                        .moves(&["stock"])
                        .field(FieldMeta::reference("item", "Номенклатура", "item"))
                        .field(FieldMeta::reference("warehouse", "Склад", "warehouse")),
                    |_ctx, doc| {
                        let id = |f: &str| doc.header.get_id(f).ok().flatten();
                        let (wh, item) = (id("warehouse").unwrap(), id("item").unwrap());
                        let mut set = MovementSet::new();
                        set.movement(
                            RegMovement::receipt("stock")
                                .dim("warehouse", wh)
                                .dim("item", item)
                                .dim("batch", doc.id)
                                .qty("qty", Qty::from_int(2))
                                .amount("amount", Amount::from_int(100)),
                        );
                        set.entry(
                            GlEntry::new("281", "631", Amount::from_int(100))
                                .dr_subs([item.to_string(), wh.to_string()])
                                .dr_qty(Qty::from_int(2)),
                        );
                        Ok(set)
                    },
                )
                .checked(),
            );
            app.calculator(RequestWriter);
        })
        .build()
}

/// Costing requests say what a document asks to write off: a calculator that put one into its
/// movement set would make a document issue goods it does not issue. It is rejected before anything
/// is written (`DerivedTx::write_movements`), and the posting is rolled back.
#[test]
fn a_calculator_does_not_write_costing_requests() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    t.set_policy(org, "2026-01-01", &AccountingPolicy::default());
    let wh = t.warehouse("Основний склад");
    let item = t.goods("Цукор");
    let doc = t.doc_json(
        "test_receipt",
        org,
        "2026-03-10",
        json!({"warehouse": wh, "item": item}),
        json!({}),
    );
    let err = t
        .call("doc.save", json!({"doc": doc, "post": true}))
        .expect_err("a calculator writing a costing request is refused");
    assert!(
        err.message.contains("запит собівартості"),
        "{}",
        err.message
    );
    let requests = t.read(|ctx| {
        Ok(ctx.test_conn().query_row(
            "SELECT COUNT(*) FROM led_core_costing_requests",
            [],
            |r| r.get::<_, i64>(0),
        )?)
    });
    assert_eq!(requests, 0);
}
