//! A damaged stored value of the stock is an error, not a silent other meaning (the strict
//! reads of stored values; mutations of the review).

use crate::common::fx;
use engine::prelude::*;

fn raw(f: &mut crate::common::Fx, sql: &str) -> usize {
    engine::testing::unguarded(|| f.t.conn.execute(sql, [])).unwrap()
}

/// A customer return whose stored `returnOf` cannot be read is a costing error, not an issue that
/// takes the returned goods off the stock.
#[test]
fn r01_return_of_unreadable_is_an_error_not_an_issue() {
    let mut f = fx();
    let (w1, sugar, org) = (f.wh1, f.sugar, f.org);
    f.receipt("2026-01-05", w1, sugar, "10", "100");
    let sale = f.sale("2026-01-06", w1, sugar, "4");
    f.t.post_doc(
        "test_customer_return",
        org,
        "2026-01-07",
        json!({"warehouse": w1, "sale": sale}),
        json!({"goods": [{"item": sugar, "qty": "1"}]}),
    );
    // 10 − 4 + 1 = 7 on hand
    assert_eq!(f.stock(w1, sugar, "2026-01-31").0, "7".parse().unwrap());
    // The column refers to documents, so this damage comes from a tool that writes the file without
    // foreign keys.
    raw(&mut f, "PRAGMA foreign_keys = OFF");
    let n = raw(
        &mut f,
        "UPDATE led_core_costing_requests SET return_of = 'x' WHERE return_of IS NOT NULL",
    );
    raw(&mut f, "PRAGMA foreign_keys = ON");
    assert_eq!(n, 1);
    match f
        .t
        .call("inventory.costing.recalculate", json!({"org": org}))
    {
        Ok(v) => panic!(
            "SILENT: {v} — stock now {:?}",
            f.stock(w1, sugar, "2026-01-31")
        ),
        Err(e) => assert!(e.message.contains("«x»"), "{}", e.message),
    }
}

/// A warehouse dimension of a stock movement that is not an id is an error of the report, not
/// a row «без складу».
#[test]
fn r02_stock_dimension_unreadable_is_an_error() {
    let mut f = fx();
    let (w1, sugar, org) = (f.wh1, f.sugar, f.org);
    f.receipt("2026-01-05", w1, sugar, "10", "100");
    let n = raw(
        &mut f,
        "UPDATE led_core_reg_movements SET d1 = 'x' WHERE register LIKE '%stock'",
    );
    assert!(n > 0);
    match f.t.call(
        "report.run",
        json!({"code": "inventory.stock_balance", "params": {"org": org, "date": "2026-01-31"}}),
    ) {
        Ok(v) => panic!("SILENT: {v:#}"),
        Err(e) => assert!(e.message.contains("«x»"), "{}", e.message),
    }
}

/// A lot write-down that cannot be read is a costing error, not a lot without a write-down (its
/// later issue would be valued without it).
#[test]
fn r03_a_lot_whose_attributes_do_not_read_is_an_error() {
    let mut f = fx();
    let (w1, w2, sugar, org) = (f.wh1, f.wh2, f.sugar, f.org);
    f.receipt("2026-01-05", w1, sugar, "10", "100");
    let _ = f.transfer("2026-01-06", w1, w2, sugar, "4");
    // The lot the transfer brought to the second warehouse: a receipt written by the costing.
    let n = raw(
        &mut f,
        "UPDATE led_core_reg_movements SET attrs = '{\"writedown\": \"багато\"}' WHERE register = 'stock' AND sign > 0 AND source = 'inventory.costing'",
    );
    assert_eq!(n, 1);
    let err =
        f.t.call("inventory.costing.recalculate", json!({"org": org}))
            .expect_err("the write-down of a lot that does not read");
    assert_eq!(err.code, -32603, "{err:?}");
}
