//! RPC methods `inventory.costing.recalculate` and `inventory.costing.check`: parameters, errors,
//! detection and repair of damaged derived rows and checkpoints, the locked period.

use crate::common::{Fx, a, fx};
use engine::prelude::*;
use pretty_assertions::assert_eq;

fn scenario() -> (Fx, Id, Id) {
    let mut f = fx();
    let (w1, w2, sugar) = (f.wh1, f.wh2, f.sugar);
    f.receipt("2026-01-05", w1, sugar, "10", "100");
    f.receipt("2026-02-05", w1, sugar, "10", "120");
    let jan = f.sale("2026-01-20", w1, sugar, "4");
    let t = f.transfer("2026-02-10", w1, w2, sugar, "8");
    let feb = f.sale("2026-02-20", w2, sugar, "3");
    // jan: 4 × 10 = 40; transfer: 6 × 10 + 2 × 12 = 84; feb at W2: 3 × 10 = 30
    assert_eq!(
        (f.cost(jan), f.cost(t), f.cost(feb)),
        (a("40"), a("84"), a("30"))
    );
    (f, jan, feb)
}

fn corrupt_amount(f: &mut Fx, doc: Id, amount_kopecks: i64) {
    f.t.write(|ctx| {
        engine::testing::unguarded(|| {
            ctx.test_conn().execute(
                "UPDATE led_core_reg_movements SET r2 = ?2 WHERE recorder_id = ?1 AND source = 'inventory.costing'",
                rusqlite::params![doc, amount_kopecks],
            )
        })?;
        Ok(())
    });
}

#[test]
fn methods_are_discoverable() {
    let mut f = fx();
    let d = f.t.ok("rpc.discover", json!({}));
    let names: Vec<&str> = d["methods"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["name"].as_str().unwrap())
        .filter(|n| n.starts_with("inventory."))
        .collect();
    assert_eq!(
        names.len(),
        4,
        "inventory.costing.recalculate, inventory.costing.check, inventory.count.fill, inventory.writedown.fill: {names:?}"
    );
}

#[test]
fn parameter_errors() {
    let mut f = fx();
    let err =
        f.t.err("inventory.costing.recalculate", json!({"org": Id::new()}));
    assert_eq!(err.code, 1004);
    let err = f.t.err("inventory.costing.check", json!({"org": f.wh1}));
    assert_eq!(err.code, 1004, "a warehouse is not an organization");
    let err =
        f.t.err("inventory.costing.recalculate", json!({"org": "not-an-id"}));
    assert_eq!(err.code, 1001);
    assert_eq!(err.data["messages"][0]["field"], "org");
    let err = f.t.err("inventory.costing.recalculate", json!({}));
    assert_eq!(err.code, 1001);
    assert_eq!(err.message, "Не заповнено поле «Організація»");
}

#[test]
fn recalculate_on_consistent_data_changes_nothing() {
    let mut f = fx();
    let empty =
        f.t.ok("inventory.costing.recalculate", json!({"org": f.org}));
    assert_eq!(empty, json!({"keys": 0, "changedEntries": 0}));
    let (mut f, _, _) = scenario();
    let r =
        f.t.ok("inventory.costing.recalculate", json!({"org": f.org}));
    // keys: (W1, sugar), (W2, sugar)
    assert_eq!(r, json!({"keys": 2, "changedEntries": 0}));
    let r = f.t.ok(
        "inventory.costing.recalculate",
        json!({"org": f.org, "from": "2026-02-01"}),
    );
    assert_eq!(r["changedEntries"], 0);
    let v = f.verify();
    assert_eq!(v, json!({"ok": true, "diffs": []}));
}

#[test]
fn damaged_derived_rows_are_reported_and_repaired() {
    let (mut f, jan, _) = scenario();
    corrupt_amount(&mut f, jan, 9_999);
    let v = f.verify();
    assert_eq!(v["ok"], false);
    assert_eq!(v["diffs"].as_array().unwrap().len(), 1);
    let d = &v["diffs"][0];
    assert_eq!(d["kind"], "cost");
    assert_eq!(d["docId"], json!(jan));
    assert_eq!(d["date"], "2026-01-20");
    assert_eq!(d["actual"]["amount"], "99.99");
    assert_eq!(d["expected"]["amount"], "40.00");
    assert_eq!(d["document"], "Тестова реалізація ТР-000001 від 20.01.2026");
    // verification does not repair
    assert_eq!(f.verify()["ok"], false);
    let r =
        f.t.ok("inventory.costing.recalculate", json!({"org": f.org}));
    assert_eq!(r["changedEntries"], 1);
    assert!(
        f.t.changes
            .iter()
            .any(|c| c.entity == "INVENTORY_COSTING" && c.action == "RECALCULATED")
    );
    f.assert_verified();
}

#[test]
fn damaged_checkpoints_are_reported_and_rebuilt() {
    let (mut f, _, _) = scenario();
    assert_eq!(f.checkpoints(f.wh1, f.sugar), vec!["2026-02-01"]);
    // The damage of a derived table past its writer (the calculator of the module): a fixture.
    f.t.write(|ctx| {
        engine::testing::unguarded(|| {
            ctx.test_conn()
                .execute("UPDATE drv_inventory_cost_checkpoints SET state = '{}'", [])
        })?;
        Ok(())
    });
    let v = f.verify();
    let d = &v["diffs"][0];
    assert_eq!(d["kind"], "checkpoint");
    assert_eq!(d["date"], "2026-02-01");
    assert_eq!(d["actual"]["qty"], "0.000");
    // On 01.02: 10 − 4 = 6 units for 60.00.
    assert_eq!(d["expected"]["qty"], "6.000");
    assert_eq!(d["expected"]["amount"], "60.00");
    assert!(
        d["message"]
            .as_str()
            .unwrap()
            .starts_with("Контрольна точка собівартості на 01.02.2026")
    );
    f.t.ok("inventory.costing.recalculate", json!({"org": f.org}));
    f.assert_verified();
}

#[test]
fn stale_rows_without_a_request_are_removed() {
    let (mut f, jan, _) = scenario();
    let org = f.org;
    let (wh, item) = (f.wh1, f.sugar);
    f.t.write(|ctx| {
        let rec = engine::testing::recorder(
            engine::typed::AnyDocRef(jan),
            org,
            ctx.document(&jan)?.moment(),
        );
        engine::testing::raw(ctx).insert_movement(
            &rec,
            "inventory.costing",
            &RegMovement::expense("stock")
                .dim("warehouse", wh)
                .dim("item", item)
                .qty("qty", Qty::from_int(1))
                .amount("amount", Amount::from_int(5))
                .line(77),
        )?;
        Ok(())
    });
    let v = f.verify();
    let d = &v["diffs"][0];
    assert_eq!(d["lineNo"], 77);
    assert!(d["expected"].is_null());
    assert!(
        d["message"].as_str().unwrap().contains("зайве списання"),
        "{d}"
    );
    let r =
        f.t.ok("inventory.costing.recalculate", json!({"org": f.org}));
    assert_eq!(r["changedEntries"], 1);
    f.assert_verified();
}

#[test]
fn recalculation_respects_the_locked_period() {
    let (mut f, jan, feb) = scenario();
    f.t.set_lock(f.org, Some("2026-01-31"));
    let err = f.t.err(
        "inventory.costing.recalculate",
        json!({"org": f.org, "from": "2026-01-15"}),
    );
    assert_eq!(err.code, 1002);
    assert_eq!(err.data["kind"], "PERIOD_LOCKED");
    // Damage January (locked) and February (open): the default start is the first open day.
    corrupt_amount(&mut f, jan, 1);
    corrupt_amount(&mut f, feb, 1);
    let r =
        f.t.ok("inventory.costing.recalculate", json!({"org": f.org}));
    assert_eq!(r["changedEntries"], 1, "only February is rewritten");
    assert_eq!(f.cost(feb), a("30"));
    let v = f.verify();
    assert_eq!(v["diffs"].as_array().unwrap().len(), 1);
    assert_eq!(v["diffs"][0]["docId"], json!(jan));
}
