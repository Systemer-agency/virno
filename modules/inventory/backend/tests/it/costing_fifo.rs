//! FIFO costing on hand-computed numbers: issues, back-dated receipts, unposting, reposting
//! with another date or quantity, rounding, negative stock, checkpoints.

use crate::common::{Fx, a, fx, fx_with, q};
use engine::prelude::*;
use pretty_assertions::assert_eq;

#[test]
fn fifo_issue_takes_oldest_batches_and_posts_902_281() {
    let mut f = fx();
    let (wh, sugar) = (f.wh1, f.sugar);
    // R1: 10 × 10.00 = 100.00; R2: 10 × 15.00 = 150.00
    let r1 = f.receipt("2026-01-10", wh, sugar, "10", "100");
    let r2 = f.receipt("2026-01-12", wh, sugar, "10", "150");
    // S1: 12 = 10 from R1 (100.00) + 2 from R2 (2 × 15 = 30.00) = 130.00
    let s1 = f.sale("2026-01-15", wh, sugar, "12");
    assert_eq!(f.cost(s1), a("130.00"));
    assert_eq!(
        f.derived(s1),
        vec![
            (wh, Some(r1), -1, q("10"), a("100")),
            (wh, Some(r2), -1, q("2"), a("30"))
        ]
    );
    let entries: Vec<_> =
        f.t.entries(s1)
            .into_iter()
            .filter(|e| e.source == "inventory.costing")
            .collect();
    assert_eq!(entries.len(), 1);
    let e = &entries[0].entry;
    assert_eq!((e.dr.as_str(), e.cr.as_str()), ("902", "281"));
    assert_eq!(e.dr_sub[0], Some(sugar.to_string()));
    assert_eq!(
        e.cr_sub,
        [Some(sugar.to_string()), Some(wh.to_string()), None],
        "Ct 281 by item and warehouse"
    );
    assert_eq!(e.cr_qty, Some(q("12")));
    assert_eq!(e.dr_qty, None, "902 is not quantitative");
    assert_eq!(e.content, "Собівартість реалізації");
    // S2: 5 from R2 at 15.00 = 75.00
    let s2 = f.sale("2026-01-20", wh, sugar, "5");
    assert_eq!(f.cost(s2), a("75.00"));
    // stock: 3 units of R2, 150 − 30 − 75 = 45.00
    assert_eq!(f.stock(wh, sugar, "2026-01-31"), (q("3"), a("45")));
    // The GL agrees: 281 = 100 + 150 − 130 − 75 = 45.00.
    assert_eq!(f.t.net(f.org, "281", "2026-01-31"), a("45.00"));
    f.assert_verified();
}

#[test]
fn back_dated_receipt_recosts_later_issues() {
    let mut f = fx();
    let (wh, sugar) = (f.wh1, f.sugar);
    f.receipt("2026-01-10", wh, sugar, "10", "100");
    f.receipt("2026-01-12", wh, sugar, "10", "150");
    let s1 = f.sale("2026-01-15", wh, sugar, "12");
    let s2 = f.sale("2026-01-20", wh, sugar, "5");
    // Back-dated R0 on 05.01: 10 × 8.00 = 80.00.
    let r0 = f.receipt("2026-01-05", wh, sugar, "10", "80");
    // S1: 10 from R0 (80.00) + 2 from R1 (2 × 10 = 20.00) = 100.00
    assert_eq!(f.cost(s1), a("100.00"));
    // S2: 5 from R1 = 50.00
    assert_eq!(f.cost(s2), a("50.00"));
    // stock: R1 3 units (30.00) + R2 10 units (150.00) = 13 units, 180.00
    assert_eq!(f.stock(wh, sugar, "2026-01-31"), (q("13"), a("180")));
    assert_eq!(f.t.net(f.org, "281", "2026-01-31"), a("180.00"));
    f.assert_verified();

    // Unposting R0 restores the previous numbers.
    f.unpost(r0);
    assert_eq!(f.cost(s1), a("130.00"));
    assert_eq!(f.cost(s2), a("75.00"));
    f.assert_verified();

    // Posting it again on 11.01 (between R1 and R2): S1: R1 10 (100.00) + R0 2 (16.00) = 116.00;
    // S2: R0 5 × 8 = 40.00.
    f.post(r0);
    f.redate(r0, "2026-01-11");
    assert_eq!(f.cost(s1), a("116.00"));
    assert_eq!(f.cost(s2), a("40.00"));
    f.assert_verified();

    // Moved after S2 (25.01), it no longer affects S1 and S2.
    f.redate(r0, "2026-01-25");
    assert_eq!(f.cost(s1), a("130.00"));
    assert_eq!(f.cost(s2), a("75.00"));
    // stock: R2 3 (45.00) + R0 10 (80.00) = 13 units, 125.00
    assert_eq!(f.stock(wh, sugar, "2026-01-31"), (q("13"), a("125")));
    f.assert_verified();
}

#[test]
fn changing_quantities_of_a_posted_issue_and_receipt() {
    let mut f = fx();
    let (wh, sugar) = (f.wh1, f.sugar);
    let r1 = f.receipt("2026-01-10", wh, sugar, "10", "100");
    f.receipt("2026-01-12", wh, sugar, "10", "150");
    let s1 = f.sale("2026-01-15", wh, sugar, "4");
    let s2 = f.sale("2026-01-16", wh, sugar, "8");
    // S1: 4 × 10 = 40.00; S2: 6 × 10 + 2 × 15 = 90.00
    assert_eq!((f.cost(s1), f.cost(s2)), (a("40"), a("90")));
    // S1 becomes 7: S1 = 70.00; S2: 3 × 10 + 5 × 15 = 105.00
    f.edit(s1, |v| v["tables"]["goods"][0]["qty"] = json!("7"));
    assert_eq!((f.cost(s1), f.cost(s2)), (a("70"), a("105")));
    // R1 becomes 10 units for 120.00 (12.00 each): S1 7 × 12 = 84.00; S2 3 × 12 + 5 × 15 = 111.00
    f.edit(r1, |v| v["tables"]["goods"][0]["amount"] = json!("120"));
    assert_eq!((f.cost(s1), f.cost(s2)), (a("84"), a("111")));
    f.assert_verified();
}

#[test]
fn several_lines_of_one_document_consume_in_line_order() {
    let mut f = fx();
    let (wh, sugar, salt) = (f.wh1, f.sugar, f.salt);
    f.receipt("2026-02-01", wh, sugar, "5", "50");
    f.receipt("2026-02-02", wh, sugar, "5", "60");
    f.receipt("2026-02-02", wh, salt, "10", "30");
    let s = f.t.post_doc(
        "test_sale",
        f.org,
        "2026-02-05",
        json!({"warehouse": wh}),
        json!({"goods": [
            {"item": sugar, "qty": "4"},
            {"item": salt, "qty": "3"},
            {"item": sugar, "qty": "3"}
        ]}),
    );
    // Line 1: sugar 4 × 10 = 40.00; line 2: salt 3 × 3 = 9.00; line 3: sugar 1 × 10 (rest of the
    // first batch) + 2 × 12 = 34.00.
    assert_eq!(f.line_cost(s, 1), a("40"));
    assert_eq!(f.line_cost(s, 2), a("9"));
    assert_eq!(f.line_cost(s, 3), a("34"));
    assert_eq!(f.cost(s), a("83"));
    f.assert_verified();
}

#[test]
fn rounding_of_partial_layers_leaves_no_residue() {
    let mut f = fx();
    let (wh, sugar) = (f.wh1, f.sugar);
    // 3 units for 10.00
    f.receipt("2026-01-10", wh, sugar, "3", "10");
    let s1 = f.sale("2026-01-11", wh, sugar, "1");
    let s2 = f.sale("2026-01-12", wh, sugar, "1");
    let s3 = f.sale("2026-01-13", wh, sugar, "1");
    // 10/3 = 3.333… → 3.33; 6.67/2 = 3.335 → 3.34; the last one takes 3.33
    assert_eq!(
        (f.cost(s1), f.cost(s2), f.cost(s3)),
        (a("3.33"), a("3.34"), a("3.33"))
    );
    assert_eq!(f.stock(wh, sugar, "2026-01-31"), (Qty::ZERO, Amount::ZERO));
    f.assert_verified();
}

#[test]
fn fractional_quantities() {
    let mut f = fx();
    let (wh, sugar) = (f.wh1, f.sugar);
    // 2.5 kg for 12.50 (5.00/kg), 1.25 kg for 7.50 (6.00/kg)
    f.receipt("2026-01-10", wh, sugar, "2.5", "12.50");
    f.receipt("2026-01-11", wh, sugar, "1.25", "7.50");
    // 3 kg: 2.5 × 5 = 12.50 + 0.5 × 6 = 3.00 → 15.50
    let s = f.sale("2026-01-12", wh, sugar, "3");
    assert_eq!(f.cost(s), a("15.50"));
    // 0.75 kg left for 4.50
    assert_eq!(f.stock(wh, sugar, "2026-01-31"), (q("0.75"), a("4.50")));
}

#[test]
fn negative_stock_is_rejected_unless_the_policy_allows_it() {
    let mut f = fx();
    let (wh, sugar) = (f.wh1, f.sugar);
    f.receipt("2026-01-10", wh, sugar, "10", "100");
    let err = f.try_sale("2026-01-15", wh, sugar, "12").unwrap_err();
    assert_eq!(err.code, 1003);
    assert_eq!(err.data["kind"], "INSUFFICIENT_STOCK");
    assert_eq!(err.data["register"], "stock");
    assert_eq!(err.data["shortages"][0]["balance"], "-2.000");
    assert!(
        err.message.contains("Недостатньо залишку"),
        "{}",
        err.message
    );
    // Nothing was written: the whole call is rolled back.
    assert_eq!(f.stock(wh, sugar, "2026-01-31"), (q("10"), a("100")));
    f.assert_verified();

    let mut f = fx_with(InventoryMethod::Fifo, true);
    let (wh, sugar) = (f.wh1, f.sugar);
    f.receipt("2026-01-10", wh, sugar, "10", "100");
    // The policy lifts the control on every warehouse, a wholesale one too: 1 from the batch
    // (10.00) + 1 short at the last receipt cost 10.00 = 20.00.
    let wholesale = f.t.warehouse("Оптовий склад");
    f.receipt("2026-01-10", wholesale, sugar, "1", "10");
    let w = f.sale("2026-01-15", wholesale, sugar, "2");
    assert_eq!(f.cost(w), a("20.00"));
    assert_eq!(f.stock(wholesale, sugar, "2026-01-31"), (q("-1"), a("-10")));
    // 12: 10 from the batch (100.00) + 2 short at the last receipt cost 10.00 = 120.00
    let s = f.sale("2026-01-15", wh, sugar, "12");
    assert_eq!(f.cost(s), a("120.00"));
    assert_eq!(f.stock(wh, sugar, "2026-01-31"), (q("-2"), a("-20")));
    // The next receipt covers the shortage first, at its own price (5 × 11.00), so the sale costs 2
    // × (11.00 − 10.00) = 2.00 more; 3 units for 33.00 are left.
    f.receipt("2026-01-20", wh, sugar, "5", "55");
    assert_eq!(f.cost(s), a("122.00"));
    assert_eq!(f.stock(wh, sugar, "2026-01-31"), (q("3"), a("33")));
    // 3 units: the whole remaining layer = 33.00
    let s2 = f.sale("2026-01-25", wh, sugar, "3");
    assert_eq!(f.cost(s2), a("33.00"));
    f.assert_verified();
}

#[test]
fn back_dated_issue_that_leaves_a_later_issue_short_is_rejected_unless_the_policy_allows() {
    // A back-dated issue that is covered at its own date but takes goods a later issue has already
    // used is rejected, and the error names the later document. Where the policy allows negative
    // stock, it is accepted, costing stays consistent and the closing reports the balance.
    let mut f = fx();
    let (wh, sugar) = (f.wh1, f.sugar);
    f.receipt("2026-01-10", wh, sugar, "10", "100");
    let late = f.sale("2026-01-20", wh, sugar, "10");
    assert_eq!(f.cost(late), a("100"));
    // 10 − 4 = 6 on 15.01, but 10 − 4 − 10 = −4 after the sale of 20.01
    let err = f.try_sale("2026-01-15", wh, sugar, "4").unwrap_err();
    assert_eq!(err.code, 1003);
    assert_eq!(err.data["shortages"][0]["balance"], "-4.000");
    assert_eq!(err.data["shortages"][0]["document"]["id"], json!(late));
    f.policy("2026-01-01", InventoryMethod::Fifo, true);
    let early = f.sale("2026-01-15", wh, sugar, "4");
    // early: 4 × 10 = 40.00; late: 6 from the batch (60.00) + 4 short at 10.00 = 100.00
    assert_eq!(f.cost(early), a("40"));
    assert_eq!(f.cost(late), a("100"));
    assert_eq!(f.stock(wh, sugar, "2026-01-31"), (q("-4"), a("-40")));
    f.assert_verified();
}

#[test]
fn issue_without_any_receipt_costs_nothing_until_a_receipt_covers_it() {
    let mut f = fx_with(InventoryMethod::Fifo, true);
    let s = f.sale("2026-01-15", f.wh1, f.sugar, "2");
    assert_eq!(f.cost(s), Amount::ZERO);
    // The entry still carries the quantity.
    let e =
        f.t.entries(s)
            .into_iter()
            .find(|e| e.source == "inventory.costing")
            .unwrap();
    assert_eq!(e.entry.cr_qty, Some(q("2")));
    // A receipt of exactly 2 × 7.00 covers the shortage at its price, so the sale costs 14.00 more
    // from 20.01 and no value is left without quantity.
    f.receipt("2026-01-20", f.wh1, f.sugar, "2", "14");
    assert_eq!(
        f.stock(f.wh1, f.sugar, "2026-01-31"),
        (Qty::ZERO, Amount::ZERO)
    );
    assert_eq!(f.cost(s), a("14"));
    f.receipt("2026-01-21", f.wh1, f.sugar, "1", "3");
    // 1 unit for 3.00
    let s2 = f.sale("2026-01-22", f.wh1, f.sugar, "1");
    assert_eq!(f.cost(s2), a("3"));
    f.assert_verified();
}

#[test]
fn checkpoints_are_kept_per_month_and_restore_the_state() {
    let mut f = fx();
    let (wh, sugar) = (f.wh1, f.sugar);
    f.receipt("2026-01-10", wh, sugar, "10", "100");
    f.receipt("2026-01-20", wh, sugar, "10", "120");
    let feb = f.sale("2026-02-10", wh, sugar, "5");
    let mar = f.sale("2026-03-10", wh, sugar, "10");
    let apr = f.sale("2026-04-10", wh, sugar, "3");
    // feb: 5 × 10 = 50; mar: 5 × 10 + 5 × 12 = 110; apr: 3 × 12 = 36
    assert_eq!(
        (f.cost(feb), f.cost(mar), f.cost(apr)),
        (a("50"), a("110"), a("36"))
    );
    assert_eq!(
        f.checkpoints(wh, sugar),
        vec!["2026-02-01", "2026-03-01", "2026-04-01"]
    );
    // A receipt in March only replays from the March checkpoint; April is recalculated: 20 × 9.00 =
    // 180 on 05.03 does not change March (older batches first) nor April.
    let feb_ids = f.derived_ids(feb);
    f.receipt("2026-03-05", wh, sugar, "20", "180");
    assert_eq!(f.derived_ids(feb), feb_ids, "February is not touched");
    assert_eq!((f.cost(mar), f.cost(apr)), (a("110"), a("36")));
    // A back-dated January receipt (01.01, 10 × 5.00) recalculates the cost of everything after it:
    // feb 5 × 5 = 25; mar 5 × 5 + 5 × 10 = 75; apr 3 × 10 = 30.
    f.receipt("2026-01-01", wh, sugar, "10", "50");
    assert_eq!(
        (f.cost(feb), f.cost(mar), f.cost(apr)),
        (a("25"), a("75"), a("30"))
    );
    f.assert_verified();
    // The stored checkpoints hold the state at the start of each month. On 01.04 (before the April
    // sale) the 01.01 batch is used up (5 in Feb + 5 in Mar), leaving 5 of 10.01 (50.00), 10 of
    // 20.01 (120.00) and 20 of 05.03 (180.00): 35 units, 350.00.
    let state = f.t.read(|ctx| {
        mod_inventory::queries::costing_state::state_before(
            ctx,
            &f.org,
            &mod_inventory::domain::costing::StockKey::new(
                engine::typed::Ref::new(wh),
                engine::typed::Ref::new(sugar),
            ),
            Moment::start_of(engine::testing::date("2026-04-01")),
            None,
        )
    });
    assert_eq!((state.qty(), state.amount()), (q("35"), a("350")));
    assert_eq!(state.layers.len(), 3);
}

#[test]
fn deleting_a_receipt_with_mark_recalculates() {
    let mut f = fx();
    let (wh, sugar) = (f.wh1, f.sugar);
    let r0 = f.receipt("2026-01-05", wh, sugar, "10", "80");
    f.receipt("2026-01-10", wh, sugar, "10", "100");
    let s = f.sale("2026-01-15", wh, sugar, "5");
    assert_eq!(f.cost(s), a("40"));
    // Marking R0 for deletion unposts it: 5 × 10 = 50.
    f.t.ok("doc.markDeleted", json!({"id": r0, "mark": true}));
    assert_eq!(f.cost(s), a("50"));
    f.assert_verified();
}

#[test]
fn direct_movements_of_other_sources_are_inputs() {
    let mut f = fx();
    let (wh, sugar) = (f.wh1, f.sugar);
    let r = f.receipt("2026-01-05", wh, sugar, "10", "100");
    // A module issues 4 units itself for 48.00 (more than the layer cost 40.00).
    f.t.post_doc(
        "test_direct_issue",
        f.org,
        "2026-01-06",
        json!({"warehouse": wh}),
        json!({"goods": [{"item": sugar, "qty": "4", "amount": "48"}]}),
    );
    // 6 units are left, worth 100 − 48 = 52.00; the next issue of all 6 takes 52.00.
    let s = f.sale("2026-01-10", wh, sugar, "6");
    assert_eq!(f.cost(s), a("52"));
    assert_eq!(f.stock(wh, sugar, "2026-01-31"), (Qty::ZERO, Amount::ZERO));
    let _ = r;
    f.assert_verified();
}

#[test]
fn receipts_without_batch_still_form_fifo_layers() {
    let mut f = fx();
    let (wh, sugar) = (f.wh1, f.sugar);
    for (on, qty, amount) in [("2026-01-05", "2", "20"), ("2026-01-06", "2", "30")] {
        f.t.post_doc(
            "test_receipt",
            f.org,
            on,
            json!({"warehouse": wh, "noBatch": true}),
            json!({"goods": [{"item": sugar, "qty": qty, "amount": amount}]}),
        );
    }
    // 3: 2 × 10 + 1 × 15 = 35.00 (one merged movement without batch)
    let s = f.sale("2026-01-10", wh, sugar, "3");
    assert_eq!(f.cost(s), a("35"));
    assert_eq!(f.derived(s), vec![(wh, None, -1, q("3"), a("35"))]);
}

#[test]
fn locked_period_blocks_back_dated_documents() {
    let mut f = fx();
    let (wh, sugar) = (f.wh1, f.sugar);
    f.receipt("2026-01-10", wh, sugar, "10", "100");
    f.t.set_lock(f.org, Some("2026-01-31"));
    let err = f.try_sale("2026-01-20", wh, sugar, "1").unwrap_err();
    assert_eq!(err.code, 1002);
    let s = f.sale("2026-02-02", wh, sugar, "1");
    assert_eq!(f.cost(s), a("10"));
}

/// A movement from another source with a fixed amount (not a costing request) may not take units
/// beyond the stock, or units whose cost is still provisional: the calculator cannot adjust its
/// amount to the price of the receipt that covers them, so the difference would stay in the stock
/// without units (`engine.stock_zero_qty_zero_amount`). No document of the program makes such a
/// movement, but a module may, as the fixture's direct issue does.
#[test]
fn a_direct_issue_of_a_fixed_amount_beyond_the_stock_is_refused() {
    let mut f = fx_with(InventoryMethod::Fifo, true);
    let (wh, sugar) = (f.wh1, f.sugar);
    f.receipt("2026-01-05", wh, sugar, "10", "100");
    let direct = |f: &mut Fx, qty: &str| {
        let doc = f.t.doc_json(
            "test_direct_issue",
            f.org,
            "2026-01-06",
            json!({"warehouse": wh}),
            json!({"goods": [{"item": sugar, "qty": qty, "amount": "60"}]}),
        );
        f.t.call("doc.save", json!({"doc": doc, "post": true}))
    };
    // 15 units with 10 on hand: rejected, nothing written.
    let err = direct(&mut f, "15").unwrap_err();
    assert!(err.message.contains("понад залишок"), "{}", err.message);
    assert_eq!(f.stock(wh, sugar, "2026-01-31"), (q("10"), a("100")));
    // Within the stock it follows its fixed amount: 100,00 − 60,00 = 40,00 for 5 units.
    direct(&mut f, "5").unwrap();
    assert_eq!(f.stock(wh, sugar, "2026-01-31"), (q("5"), a("40")));
    f.assert_verified();
}
