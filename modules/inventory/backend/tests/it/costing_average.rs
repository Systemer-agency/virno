//! Moving weighted average on hand-computed numbers; policy changes between methods.

use crate::common::{a, fx, fx_with, q};
use engine::prelude::*;
use engine::testing::date;
use pretty_assertions::assert_eq;

#[test]
fn moving_average_on_hand_numbers() {
    let mut f = fx_with(InventoryMethod::Average, false);
    let (wh, sugar) = (f.wh1, f.sugar);
    f.receipt("2026-01-10", wh, sugar, "10", "100");
    f.receipt("2026-01-12", wh, sugar, "10", "130");
    // 20 units, 230.00 → 4 × 11.50 = 46.00
    let s1 = f.sale("2026-01-15", wh, sugar, "4");
    assert_eq!(f.cost(s1), a("46.00"));
    // Average issues carry no batch.
    assert_eq!(f.derived(s1), vec![(wh, None, -1, q("4"), a("46"))]);
    // 16 units, 184.00 + 4 × 14.00 = 56.00 → 20 units, 240.00 → 5 × 12.00 = 60.00
    f.receipt("2026-01-18", wh, sugar, "4", "56");
    let s2 = f.sale("2026-01-20", wh, sugar, "5");
    assert_eq!(f.cost(s2), a("60.00"));
    assert_eq!(f.stock(wh, sugar, "2026-01-31"), (q("15"), a("180")));
    f.assert_verified();

    // Back-dated receipt 14.01: 10 × 7.00 = 70.00.
    f.receipt("2026-01-14", wh, sugar, "10", "70");
    // 15.01: 30 units, 300.00 → 4 × 10.00 = 40.00; 26 units, 260.00
    assert_eq!(f.cost(s1), a("40.00"));
    // 18.01: + 4 for 56 → 30 units, 316.00 → 20.01: 316 × 5 / 30 = 52.666… → 52.67
    assert_eq!(f.cost(s2), a("52.67"));
    // 25 units, 316 − 52.67 = 263.33
    assert_eq!(f.stock(wh, sugar, "2026-01-31"), (q("25"), a("263.33")));
    assert_eq!(f.t.net(f.org, "281", "2026-01-31"), a("263.33"));
    f.assert_verified();
}

#[test]
fn issuing_everything_takes_the_whole_amount() {
    let mut f = fx_with(InventoryMethod::Average, false);
    let (wh, sugar) = (f.wh1, f.sugar);
    f.receipt("2026-01-10", wh, sugar, "3", "10");
    // 1 of 3 for 10.00: 3.33; then the remaining 2 take 6.67 exactly
    let s1 = f.sale("2026-01-11", wh, sugar, "1");
    let s2 = f.sale("2026-01-12", wh, sugar, "2");
    assert_eq!((f.cost(s1), f.cost(s2)), (a("3.33"), a("6.67")));
    assert_eq!(f.stock(wh, sugar, "2026-01-31"), (Qty::ZERO, Amount::ZERO));
}

#[test]
fn average_shortage_uses_the_current_average() {
    let mut f = fx_with(InventoryMethod::Average, true);
    let (wh, sugar) = (f.wh1, f.sugar);
    f.receipt("2026-01-10", wh, sugar, "4", "10");
    // 6 of 4 available: 10.00 + 2 × 2.50 = 15.00
    let s = f.sale("2026-01-11", wh, sugar, "6");
    assert_eq!(f.cost(s), a("15"));
    // 5 × 3.00 covers the 2 short units at 3.00, so the sale costs 2 × 0.50 = 1.00 more; 3 units
    // for 9.00 are left → 1 unit: 3.00
    f.receipt("2026-01-12", wh, sugar, "5", "15");
    assert_eq!(f.cost(s), a("16"));
    let s2 = f.sale("2026-01-13", wh, sugar, "1");
    assert_eq!(f.cost(s2), a("3"));
    f.assert_verified();
}

#[test]
fn switching_from_fifo_to_average_by_month() {
    let mut f = fx();
    let (wh, sugar) = (f.wh1, f.sugar);
    f.receipt("2026-01-10", wh, sugar, "1", "10");
    f.receipt("2026-01-11", wh, sugar, "1", "20");
    let jan = f.sale("2026-01-20", wh, sugar, "1");
    // January is FIFO: 10.00
    assert_eq!(f.cost(jan), a("10"));
    f.policy("2026-02-01", InventoryMethod::Average, false);
    f.receipt("2026-02-05", wh, sugar, "2", "50");
    // February is average: 1 unit 20.00 + 2 units 50.00 = 3 units 70.00 → 23.33
    let feb = f.sale("2026-02-10", wh, sugar, "1");
    assert_eq!(f.cost(feb), a("23.33"));
    f.assert_verified();
}

#[test]
fn a_policy_change_recalculates_the_cost_from_its_date() {
    let mut f = fx();
    let (wh, sugar) = (f.wh1, f.sugar);
    f.receipt("2026-01-10", wh, sugar, "1", "10");
    f.receipt("2026-01-11", wh, sugar, "1", "20");
    let s = f.sale("2026-01-20", wh, sugar, "1");
    // FIFO: the first layer, 10.00
    assert_eq!(f.cost(s), a("10"));
    // The method changes retroactively from January: the engine recalculates the cost.
    f.policy("2026-01-01", InventoryMethod::Average, false);
    // (10 + 20) / 2 = 15.00
    assert_eq!(f.cost(s), a("15"));
    f.assert_verified();
    // A change from a later month does not touch January.
    f.policy("2026-02-01", InventoryMethod::Fifo, false);
    assert_eq!(f.cost(s), a("15"));
    f.assert_verified();
}

#[test]
fn a_stale_cost_is_detected_by_verification_and_fixed_by_recalculation() {
    let mut f = fx();
    let (wh, sugar) = (f.wh1, f.sugar);
    f.receipt("2026-01-10", wh, sugar, "1", "10");
    f.receipt("2026-01-11", wh, sugar, "1", "20");
    let s = f.sale("2026-01-20", wh, sugar, "1");
    assert_eq!(f.cost(s), a("10"));
    // The policy record is replaced behind the engine's back (no recalculation), so the stored
    // cost is outdated.
    let org = f.org;
    f.t.write(|ctx| {
        let mut policy = AccountingPolicy::default();
        policy.inventory_method = InventoryMethod::Average;
        engine::testing::raw(ctx).set_core_info(
            engine::info::ACCOUNTING_POLICY,
            Some(&org),
            date("2026-01-01"),
            &[],
            serde_json::to_value(&policy)?,
        )
    });
    let v = f.verify();
    assert_eq!(v["ok"], false);
    let diff = &v["diffs"][0];
    assert_eq!(diff["kind"], "cost");
    assert_eq!(diff["docId"], json!(s));
    assert_eq!(diff["lineNo"], 1);
    assert_eq!(diff["actual"]["amount"], "10.00");
    // (10 + 20) / 2 = 15.00
    assert_eq!(diff["expected"]["amount"], "15.00");
    assert_eq!(diff["item$"], "Цукор");
    assert_eq!(diff["warehouse$"], "Основний склад");
    assert!(
        diff["message"]
            .as_str()
            .unwrap()
            .contains("за повним перерахунком — 1.000 од. на 15.00 грн"),
        "{diff}"
    );
    // verification changes nothing
    assert_eq!(f.cost(s), a("10"));
    let r =
        f.t.ok("inventory.costing.recalculate", json!({"org": f.org}));
    assert_eq!(r["changedEntries"], 1);
    assert_eq!(r["keys"], 1);
    assert_eq!(f.cost(s), a("15"));
    f.assert_verified();
    // A second recalculation finds nothing to change.
    let r =
        f.t.ok("inventory.costing.recalculate", json!({"org": f.org}));
    assert_eq!(r["changedEntries"], 0);
}
