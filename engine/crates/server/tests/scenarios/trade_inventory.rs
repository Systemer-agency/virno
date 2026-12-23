//! Trade + inventory + closing: purchases put goods into stock, a sale gets its cost of goods from
//! the real `inventory.costing` calculator (FIFO), and a backdated price correction in a closed
//! month goes through reopening, automatic cost recalculation and closing again.

use engine::prelude::*;
use pretty_assertions::assert_eq;

use crate::common::*;

/// The trading company's January 2026:
/// * 10.01 purchase 10 × 60.00 = 600.00 incl. VAT 100.00 → net 500.00, unit cost 50.00;
/// * 12.01 purchase 10 × 72.00 = 720.00 incl. VAT 120.00 → net 600.00, unit cost 60.00;
/// * 20.01 sale 15 × 120.00 = 1 800.00 incl. VAT 300.00.
fn january(w: &mut World) -> (Id, Id, Id) {
    w.open("100000");
    let p1 = w.buy("2026-01-10", "10", "60");
    let p2 = w.buy("2026-01-12", "10", "72");
    let s = w.sell("2026-01-20", "15", "120");
    (p1, p2, s)
}

#[test]
fn purchase_stock_sale_with_fifo_cost_from_inventory() {
    let mut w = World::new("2026-12-31");
    let (p1, p2, s) = january(&mut w);
    assert_eq!(
        w.entries_of(p1, "primary"),
        vec![tr("281", "631", "500.00"), tr("644", "631", "100.00")]
    );
    assert_eq!(
        w.entries_of(p2, "primary"),
        vec![tr("281", "631", "600.00"), tr("644", "631", "120.00")]
    );
    // Stock after the purchases: 20 units, 500 + 600 = 1 100.00.
    assert_eq!(w.stock("2026-01-15"), (Qty::from_int(20), a("1100.00")));

    // The sale itself posts revenue and VAT (the shipment's liability on 641, no advance);
    // `inventory.costing` writes the cost entry.
    assert_eq!(
        w.entries_of(s, "primary"),
        vec![tr("361", "702", "1800.00"), tr("702", "641", "300.00")]
    );
    // FIFO: 10 × 50.00 + 5 × 60.00 = 800.00
    assert_eq!(
        w.entries_of(s, "inventory.costing"),
        vec![tr("902", "281", "800.00")]
    );
    let cost =
        w.t.entries(s)
            .into_iter()
            .find(|e| e.source == "inventory.costing")
            .unwrap();
    assert_eq!(cost.entry.cr_qty, Some(Qty::from_int(15)));
    assert_eq!(cost.entry.dr_sub[0], Some(w.sugar.to_string()));
    assert_eq!(cost.entry.cr_sub[0], Some(w.sugar.to_string()));
    assert_eq!(cost.entry.cr_sub[1], Some(w.wh.to_string()));
    // The batches taken: 10 of the first receipt, 5 of the second.
    let batches: Vec<(Option<String>, Qty, Amount)> = w.t.read(|ctx| {
        Ok(ctx
            .recorder_movements(&s)?
            .into_iter()
            .filter(|m| m.register == "stock" && m.source == "inventory.costing")
            .map(|m| {
                (
                    m.row.dim("batch").map(str::to_string),
                    m.row.qty("qty").unwrap(),
                    m.row.amount("amount").unwrap(),
                )
            })
            .collect())
    });
    assert_eq!(
        batches,
        vec![
            (Some(p1.to_string()), Qty::from_int(10), a("500.00")),
            (Some(p2.to_string()), Qty::from_int(5), a("300.00")),
        ]
    );
    // 5 × 60.00 = 300.00 is left, the same in the register and on 281.
    assert_eq!(w.stock("2026-01-31"), (Qty::from_int(5), a("300.00")));
    assert_eq!(w.net("281", "2026-01-31"), a("300.00"));
    // The posting result shows both layers of movements.
    let mv = w.t.ok("doc.movements.get", json!({"id": s}));
    let sources: Vec<&str> = mv["gl"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["source"].as_str().unwrap())
        .collect();
    assert_eq!(sources, vec!["primary", "primary", "inventory.costing"]);

    // Reports of both modules agree.
    let gp = w.t.report(
        "trade.sales_gross_profit",
        json!({"org": w.org, "from": "2026-01-01", "to": "2026-01-31"}),
    );
    // Revenue without VAT 1 500.00, cost 800.00, profit 700.00.
    assert_eq!(gp.total("revenue"), a("1500.00"));
    assert_eq!(gp.total("cost"), a("800.00"));
    assert_eq!(gp.total("profit"), a("700.00"));
    let sb = w.t.report(
        "inventory.stock_balance",
        json!({"org": w.org, "date": "2026-01-31"}),
    );
    assert_eq!(sb.total("amount"), a("300.00"));
    let v = w.t.ok("inventory.costing.check", json!({"org": w.org}));
    assert_eq!(v["ok"], true, "{v:#}");

    // Selling more than is left is refused by the stock control (1003).
    let doc = w.t.doc_json(
        "trade.sales_invoice",
        w.org,
        "2026-01-25",
        json!({"counterparty": w.customer, "contract": w.sale, "warehouse": w.wh}),
        json!({"goods": [{"item": w.sugar, "qty": "6", "price": "120"}]}),
    );
    let err = w.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.code, 1003);
    assert!(err.message.contains("Цукор"), "{}", err.message);

    // Unposting the sale returns the goods: the derived movements go with it.
    w.t.ok("doc.unpost", json!({"id": s}));
    assert_eq!(w.stock("2026-01-31"), (Qty::from_int(20), a("1100.00")));
    assert_eq!(w.net("902", "2026-01-31"), Amount::ZERO);
}

#[test]
fn back_dated_price_correction_recalculates_cost_and_goes_through_reclosing() {
    let mut w = World::new("2026-12-31");
    let (p1, _p2, s) = january(&mut w);
    let jan = w.close("2026-01");
    // Revenue 1 800 − 300 = 1 500.00 and cost 800.00 are closed to 791: result 700.00.
    let mut income = step(&jan, "close_income_expense")["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["dr"].as_str().unwrap().to_string(),
                e["cr"].as_str().unwrap().to_string(),
                amt(&e["amount"]),
            )
        })
        .collect::<Vec<_>>();
    income.sort();
    assert_eq!(
        income,
        vec![tr("702", "791", "1500.00"), tr("791", "902", "800.00")]
    );
    assert_eq!(w.net("791", "2026-01-31"), a("-700.00"));
    // Nothing happens in February, but it is closed too.
    w.close("2026-02");

    // The supplier's invoice of 10.01 was 66.00 per unit, not 60.00. January is closed.
    let mut doc = w.doc(p1);
    doc["tables"]["goods"][0]["price"] = json!("66");
    let err = w.t.err("doc.save", json!({"doc": doc.clone()}));
    assert_eq!(err.code, 1002);
    assert_eq!(err.data["lockDate"], "2026-02-28");

    // Reopening January reopens February too.
    let r = w.t.ok(
        "closing.month.reopen",
        json!({"org": w.org, "period": "2026-01"}),
    );
    assert_eq!(r["reopened"], json!(["2026-01", "2026-02"]));
    assert_eq!(w.net("791", "2026-01-31"), Amount::ZERO);
    let status =
        w.t.ok("closing.month.list", json!({"org": w.org, "year": 2026}));
    assert_eq!(status["months"][0]["status"], "OPEN");
    assert_eq!(status["months"][1]["status"], "OPEN");

    // Saving the posted purchase reposts it; the cost of the later sale follows by itself.
    let saved = w.t.save_doc(doc, false);
    // 10 × 66.00 = 660.00 incl. VAT 110.00 → net 550.00, unit cost 55.00
    assert_eq!(saved["status"], "POSTED");
    assert_eq!(
        w.entries_of(p1, "primary"),
        vec![tr("281", "631", "550.00"), tr("644", "631", "110.00")]
    );
    // FIFO: 10 × 55.00 + 5 × 60.00 = 850.00
    assert_eq!(
        w.entries_of(s, "inventory.costing"),
        vec![tr("902", "281", "850.00")]
    );
    assert_eq!(w.stock("2026-01-31"), (Qty::from_int(5), a("300.00")));
    let v = w.t.ok("inventory.costing.check", json!({"org": w.org}));
    assert_eq!(v["ok"], true, "{v:#}");

    // Closing again gives a result of 1 500.00 − 850.00 = 650.00.
    w.close("2026-01");
    w.close("2026-02");
    assert_eq!(w.net("791", "2026-01-31"), a("-650.00"));
    assert_eq!(w.net("90", "2026-01-31"), Amount::ZERO);
    assert_eq!(w.net("70", "2026-01-31"), Amount::ZERO);
    let status =
        w.t.ok("closing.month.list", json!({"org": w.org, "year": 2026}));
    assert_eq!(status["months"][0]["status"], "CLOSED");
    assert_eq!(status["months"][1]["status"], "CLOSED");
    assert_eq!(status["months"][1]["lockDate"], "2026-02-28");
    // The closing document carries the result of every step.
    let jan_doc = w.doc(id(&status["months"][0]["docId"]));
    let steps = jan_doc["tables"]["steps"].as_array().unwrap();
    let costing = steps
        .iter()
        .find(|r| r["code"] == "inventory.costing_check")
        .expect("costing_check row");
    assert_eq!(costing["status"], "DONE");
}
