//! Behaviour of the `inventory.costing` calculator that accounting scenarios cannot express:
//!
//! * a batch cost adjustment `attrs.adjustsRecorder = B` (the production step correcting an output
//!   to actual cost) is applied right after B's receipts, before anything B itself issues and
//!   regardless of the adjusting document's id;
//! * a request with `attrs.batch` issues that batch first;
//! * a revaluation request (`attrs.revalue`) agrees with the full recalculation.

use crate::common::{a, builder_with, id_of, q};
use engine::prelude::*;
use engine::testing::{FnDocument, TestApp, date};
use pretty_assertions::assert_eq;

/// A production output: a receipt of the product (batch = this document) and, in the same document,
/// an issue of part of it to another warehouse (a transfer). This is B of the spec.
fn test_output() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::new("test_output", "Тестовий випуск", "Тестові випуски", "test")
            .field(FieldMeta::reference("warehouse", "Склад", "warehouse").required())
            .field(FieldMeta::reference("to", "Куди", "warehouse").required())
            .field(FieldMeta::reference("item", "Номенклатура", "item").required())
            .field(FieldMeta::qty("qty", "Кількість").required())
            .field(FieldMeta::amount("amount", "Планова собівартість").required())
            .field(FieldMeta::qty("moveQty", "Передати").required()),
        |_ctx, doc| {
            let wh = doc.header.req_id("warehouse", "")?;
            let to = doc.header.req_id("to", "")?;
            let item = doc.header.req_id("item", "")?;
            let mut set = MovementSet::new();
            set.movement(
                RegMovement::receipt("stock")
                    .dim("warehouse", wh)
                    .dim("item", item)
                    .dim("batch", doc.id)
                    .qty("qty", doc.header.get_qty("qty")?)
                    .amount("amount", doc.header.get_amount("amount")?),
            );
            set.entry(
                GlEntry::new("26", "23", doc.header.get_amount("amount")?)
                    .dr_subs([item, wh])
                    .dr_qty(doc.header.get_qty("qty")?),
            );
            set.cost(
                CostingRequest::new(
                    engine::typed::Ref::new(wh),
                    engine::typed::Ref::new(item),
                    doc.header.get_qty("moveQty")?,
                    "26",
                )
                .cr_account("26")
                .dr_subs([item, to])
                .attrs(json!({"transferTo": to})),
            );
            Ok(set)
        },
    )
}

/// An adjustment of another document's batch cost at that document's moment (what the production
/// closing steps write): an amount-only `stock` receipt with `attrs.adjustsRecorder`.
fn test_adjust() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::new(
            "test_adjust",
            "Тестове коригування",
            "Тестові коригування",
            "test",
        )
        .field(FieldMeta::reference("warehouse", "Склад", "warehouse").required())
        .field(FieldMeta::reference("item", "Номенклатура", "item").required())
        .field(
            FieldMeta::document_ref("target", "Документ", "test_output")
                .link(engine::links::LinkKind::Corrects)
                .required(),
        )
        .field(FieldMeta::amount("delta", "Коригування").required()),
        |ctx, doc| {
            let wh = doc.header.req_id("warehouse", "")?;
            let item = doc.header.req_id("item", "")?;
            let target = ctx.document(&doc.header.req_id("target", "")?)?;
            let delta = doc.header.get_amount("delta")?;
            let mut set = MovementSet::new();
            set.movement(
                RegMovement::receipt("stock")
                    .dim("warehouse", wh)
                    .dim("item", item)
                    .dim("batch", target.id)
                    .qty("qty", Qty::ZERO)
                    .amount("amount", delta)
                    .attrs(json!({"adjustsRecorder": target.id}))
                    .at(target.moment()),
            );
            set.entry(
                GlEntry::new("26", "23", delta)
                    .dr_subs([item, wh])
                    .at(target.moment()),
            );
            Ok(set)
        },
    )
}

struct Fx {
    t: TestApp,
    org: Id,
    wh: Id,
    wh2: Id,
    table: Id,
}

fn fx() -> Fx {
    let mut t = builder_with(
        |b| b,
        |app| {
            app.document(test_output());
            app.document(test_adjust());
        },
    )
    .build();
    let org = t.org("ТОВ «Меблі»");
    let wh = t.warehouse("Склад продукції");
    let wh2 = t.warehouse("Склад збуту");
    let unit = t.by_code("unit", "pcs");
    let table = t.catalog(
        "item",
        "Стіл",
        json!({"kind": "PRODUCT", "unit": unit, "vatRate": "20"}),
    );
    Fx {
        t,
        org,
        wh,
        wh2,
        table,
    }
}

fn line_cost(t: &TestApp, doc: Id) -> Amount {
    t.entries(doc)
        .into_iter()
        .filter(|e| e.source == "inventory.costing")
        .map(|e| e.entry.amount)
        .sum()
}

#[test]
fn a_batch_adjustment_applies_right_after_the_receipts_of_its_document() {
    let mut f = fx();
    let (org, wh, wh2, table) = (f.org, f.wh, f.wh2, f.table);
    // An older layer: 10 × 10,00 = 100,00.
    f.t.post_doc(
        "opening_balance",
        org,
        "2026-01-31",
        json!({}),
        json!({"stock": [{"warehouse": wh, "item": table, "qty": "10", "amount": "100", "account": "26"}],
               "accounts": [{"account": "401", "cr": "100"}]}),
    );
    // B: an output of 10 at the planned 200,00 (20,00 each), and 15 of the product moved to the
    // sales warehouse in the same document: FIFO takes the old 10 (100,00) and 5 of B (100,00).
    let b = f.t.post_doc(
        "test_output",
        org,
        "2026-02-10",
        json!({"warehouse": wh, "to": wh2, "item": table, "qty": "10", "amount": "200", "moveQty": "15"}),
        json!({}),
    );
    assert_eq!(line_cost(&f.t, b), a("200"));
    // The actual cost of B is 250,00 (25,00): the adjustment +50,00 at the moment of B.
    let adj = f.t.post_doc(
        "test_adjust",
        org,
        "2026-02-28",
        json!({"warehouse": wh, "item": table, "target": b, "delta": "50"}),
        json!({}),
    );
    // The move of B now takes 5 of B at 25,00: 100,00 + 125,00 = 225,00.
    assert_eq!(line_cost(&f.t, b), a("225"));
    let left = f.t.read(|ctx| {
        ctx.balance_total(
            "stock",
            &org,
            MomentBound::end_of_day(date("2026-02-28")),
            &DimFilter::new().eq("warehouse", wh).eq("item", table),
        )
    });
    // 5 of B left at 25,00
    assert_eq!(
        (left.qty("qty").unwrap(), left.amount("amount").unwrap()),
        (q("5"), a("125"))
    );
    let verify = f.t.ok("inventory.costing.check", json!({"org": org}));
    assert_eq!(verify["ok"], true, "{verify}");
    // Unposting the adjustment brings the planned cost back.
    f.t.ok("doc.unpost", json!({"id": adj}));
    assert_eq!(line_cost(&f.t, b), a("200"));
    let _ = id_of;
}

#[test]
fn the_request_kind_follows_the_attributes() {
    use mod_inventory::domain::costing::{RequestKind, request_kind};
    let base = || {
        CostingRequest::new(
            engine::typed::Ref::new(Id::new()),
            engine::typed::Ref::new(Id::new()),
            Qty::from_int(1),
            "902",
        )
    };
    assert_eq!(request_kind(&base()).unwrap(), RequestKind::Issue);
    let b = Id::new();
    assert_eq!(
        request_kind(&base().attrs(json!({"batch": b}))).unwrap(),
        RequestKind::Batch(b.to_string())
    );
    assert_eq!(
        request_kind(&base().attrs(json!({"batch": ""}))).unwrap(),
        RequestKind::Issue
    );
    match request_kind(&base().attrs(json!({"revalue": {"nrv": "150", "gainSub": "x"}}))).unwrap() {
        RequestKind::Revalue(spec) => {
            assert_eq!(spec.nrv, "150".parse().unwrap());
            assert_eq!(spec.gain_account, "719");
            assert_eq!(spec.gain_sub.as_deref(), Some("x"));
        }
        other => panic!("{other:?}"),
    }
    // A revaluation without the NRV is an ordinary issue.
    assert_eq!(
        request_kind(&base().attrs(json!({"revalue": {}}))).unwrap(),
        RequestKind::Issue
    );
    // A customer return is valued at the cost of its sale. An unparsable sale means a damaged
    // database: an error, not an issue (an issue would take the returned goods off the stock).
    let sale = Id::new();
    assert_eq!(
        request_kind(&base().attrs(json!({"returnOf": sale, "crSub": [null]}))).unwrap(),
        RequestKind::ReturnOf(sale)
    );
    let err = request_kind(&base().attrs(json!({"returnOf": "x"}))).unwrap_err();
    assert!(err.to_string().contains("продаж"), "{err}");
}

#[test]
fn revaluation_of_a_transferred_batch_and_the_full_recalculation_agree() {
    let mut f = crate::common::fx();
    let (org, wh1, wh2, sugar) = (f.org, f.wh1, f.wh2, f.sugar);
    f.receipt("2026-01-10", wh1, sugar, "10", "1000");
    f.receipt("2026-01-12", wh1, sugar, "10", "1200");
    f.transfer("2026-01-15", wh1, wh2, sugar, "15");
    let doc = f.t.doc_json(
        "inventory.writedown",
        org,
        "2026-01-31",
        json!({"warehouse": wh2}),
        json!({"goods": [{"item": sugar, "qty": "15", "nrvPrice": "90"}]}),
    );
    let wd = id_of(&f.t.save_doc(doc, true));
    // The receiver keeps the batches: 10 × 100 (−100) + 5 × 120 (−150) = −250,00.
    assert_eq!(line_cost(&f.t, wd), a("250"));
    // A back-dated cheaper first receipt: 10 × 95 → write-down 50 + 150 = 200,00.
    let first =
        f.t.read(|ctx| {
            ctx.first_document(&DocFilter {
                org: Some(org),
                types: Some(vec!["test_receipt".into()]),
                ascending: true,
                ..Default::default()
            })
        })
        .expect("the first receipt")
        .id;
    f.edit(first, |d| d["tables"]["goods"][0]["amount"] = json!("950"));
    assert_eq!(line_cost(&f.t, wd), a("200"));
    f.assert_verified();
    // The receiver's stock: 950 − 50 + 600 − 150 = 1 350,00 for 15.
    assert_eq!(f.stock(wh2, sugar, "2026-01-31"), (q("15"), a("1350")));
}
