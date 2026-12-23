//! Assets + closing: receipt, commissioning and monthly depreciation written by the real
//! closing orchestrator, including reopening and re-closing (no double depreciation).

use engine::prelude::*;
use pretty_assertions::assert_eq;

use crate::common::*;

/// Tax depreciation accumulated on an asset (register `assets.tax_depreciation`).
fn tax_accumulated(w: &World, asset: Id, on: &str) -> Amount {
    let org = w.org;
    w.t.read(|ctx| {
        Ok(ctx
            .balance_total(
                "assets.tax_depreciation",
                &org,
                MomentBound::end_of_day(engine::testing::date(on)),
                &DimFilter::new().eq("asset", asset),
            )?
            .amount("amount")
            .unwrap())
    })
}

#[test]
fn receipt_commissioning_and_depreciation_through_closing() {
    let mut w = World::new("2026-04-30");
    w.open("100000");
    let org = w.org;
    let vendor = w.t.catalog(
        "counterparty",
        "ТОВ «Техніка»",
        json!({"kind": "LEGAL", "edrpou": "43000001", "ipn": "430000010001", "vatPayer": true}),
    );
    let contract =
        w.t.contract(org, engine::typed::Ref::new(vendor), "PURCHASE");
    // A computer: account 104, expenses 92, straight line over 36 months; tax group 4 over
    // 60 months.
    let laptop = w.t.catalog(
        "fixed_asset",
        "Ноутбук бухгалтера",
        json!({"org": org, "inventoryNumber": "0001", "account": "104", "expense": {"account": "92"},
               "method": "STRAIGHT_LINE", "usefulLife": 36, "taxGroup": "4",
               "taxUsefulLife": 60}),
    );
    let receipt = w.t.post_doc(
        "assets.receipt",
        org,
        "2026-01-15",
        json!({"counterparty": vendor, "contract": contract}),
        json!({"assets": [{"asset": laptop, "amount": "36000", "vatRate": "20"}]}),
    );
    // Net 36 000.00, VAT 20% = 7 200.00.
    assert_eq!(
        w.entries_of(receipt, "primary"),
        vec![tr("152", "631", "36000.00"), tr("644", "631", "7200.00")]
    );
    let commissioning = w.t.post_doc(
        "assets.commissioning",
        org,
        "2026-01-20",
        json!({}),
        json!({"assets": [{"asset": laptop}]}),
    );
    assert_eq!(
        w.entries_of(commissioning, "primary"),
        vec![tr("104", "152", "36000.00")]
    );
    w.pay_supplier("2026-01-25", vendor, contract, "43200");
    assert_eq!(w.net("631", "2026-01-31"), Amount::ZERO);

    // January: depreciation starts in the month after commissioning.
    let jan = w.close("2026-01");
    assert_eq!(step(&jan, "assets.depreciation")["movements"], 0);
    assert_eq!(w.net("131", "2026-01-31"), Amount::ZERO);
    // February and March: 36 000 / 36 = 1 000.00 a month; tax 36 000 / 60 = 600.00
    let feb = w.close("2026-02");
    assert_eq!(step(&feb, "assets.depreciation")["status"], "DONE");
    let feb_doc = id(&feb["docId"]);
    assert_eq!(
        w.entries_of(feb_doc, "assets.depreciation"),
        vec![tr("92", "131", "1000.00")]
    );
    w.close("2026-03");
    assert_eq!(w.net("131", "2026-03-31"), a("-2000.00"));
    assert_eq!(tax_accumulated(&w, laptop, "2026-03-31"), a("1200.00"));
    // The expense is closed to 791 every month.
    assert_eq!(w.net("92", "2026-03-31"), Amount::ZERO);
    assert_eq!(w.net("791", "2026-03-31"), a("2000.00"));

    // Re-closing the last month does not depreciate twice.
    w.close("2026-03");
    assert_eq!(w.net("131", "2026-03-31"), a("-2000.00"));
    assert_eq!(tax_accumulated(&w, laptop, "2026-03-31"), a("1200.00"));

    // Reopening February removes the depreciation of February and March …
    let r = w.t.ok(
        "closing.month.reopen",
        json!({"org": org, "period": "2026-02"}),
    );
    assert_eq!(r["reopened"], json!(["2026-02", "2026-03"]));
    assert_eq!(w.net("131", "2026-03-31"), Amount::ZERO);
    assert_eq!(tax_accumulated(&w, laptop, "2026-03-31"), Amount::ZERO);
    // … and closing them again restores it exactly.
    w.close("2026-02");
    w.close("2026-03");
    assert_eq!(w.net("131", "2026-03-31"), a("-2000.00"));
    assert_eq!(tax_accumulated(&w, laptop, "2026-03-31"), a("1200.00"));
    // Book value 36 000 − 2 000 = 34 000.00.
    let card = w.t.ok(
        "assets.card.get",
        json!({"asset": laptop, "date": "2026-03-31"}),
    );
    assert_eq!(amt(&card["accumulated"]), a("2000.00"), "{card:#}");
    assert_eq!(amt(&card["bookValue"]), a("34000.00"), "{card:#}");
}
