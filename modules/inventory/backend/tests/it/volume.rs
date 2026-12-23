//! Volume: one item with 10 000 later issues and a back-dated receipt (the target:
//! «1 товар і 10 тис. пізніших рухів < 3 с»). Also covers the checkpoints taken every
//! `CHECKPOINT_EVERY` events inside a busy month.

use std::time::Instant;

use crate::common::{a, fx, q};
use engine::prelude::*;
use engine::typed::AnyDocRef;
use mod_inventory::calculators::costing::CHECKPOINT_EVERY;
use mod_inventory::domain::costing::StockKey;
use mod_inventory::queries::costing_state::state_before;

#[test]
fn back_dated_receipt_before_ten_thousand_issues() {
    let mut f = fx();
    let (wh, sugar) = (f.wh1, f.sugar);
    // 20 000 units for 200 000.00 (10.00 each)
    f.receipt("2026-01-02", wh, sugar, "20000", "200000");
    // 100 documents × 100 lines × 1 unit in January–April
    let lines: Vec<Value> = (0..100)
        .map(|_| json!({"item": sugar, "qty": "1"}))
        .collect();
    let mut sales = Vec::new();
    for i in 0..100u64 {
        let on = chrono::NaiveDate::from_ymd_opt(2026, 1, 3).unwrap() + chrono::Days::new(i);
        sales.push(f.t.post_doc(
            "test_sale",
            f.org,
            &on.to_string(),
            json!({"warehouse": wh}),
            json!({"goods": lines}),
        ));
    }
    // 1 unit at 10.00
    assert_eq!(f.line_cost(sales[99], 100), a("10"));
    // January alone has 29 documents × 100 lines; a checkpoint is taken before the first document
    // after at least CHECKPOINT_EVERY events, i.e. every ⌈256 / 100⌉ = 3 documents, so 29 / 3 → 9
    // checkpoints fall inside the month.
    let january = f
        .checkpoints(wh, sugar)
        .iter()
        .filter(|d| d.starts_with("2026-01"))
        .count();
    assert_eq!(CHECKPOINT_EVERY, 256);
    assert_eq!(january, 9, "checkpoints in January");

    // After 10 000 units at 5.00 on 01.01, every issue costs 5.00.
    let started = Instant::now();
    f.receipt("2026-01-01", wh, sugar, "10000", "50000");
    let elapsed = started.elapsed();
    eprintln!("back-dated receipt before 10 000 issues: {elapsed:?}");
    assert_eq!(f.line_cost(sales[0], 1), a("5"));
    assert_eq!(f.line_cost(sales[99], 100), a("5"));
    // 30 000 − 10 000 = 20 000 units: all of the 02.01 receipt (200 000.00)
    assert_eq!(f.stock(wh, sugar, "2026-12-31"), (q("20000"), a("200000")));
    // The state restored from a checkpoint inside January equals the replay from scratch.
    let at = f.t.doc(sales[20]).moment();
    let key = StockKey::new(engine::typed::Ref::new(wh), engine::typed::Ref::new(sugar));
    let (from_checkpoint, from_scratch) = f.t.read(|ctx| {
        let a = state_before(ctx, &f.org, &key, at, None)?;
        // Excluding a document dated before every checkpoint forces a replay from scratch.
        let b = state_before(ctx, &f.org, &key, at, Some(&AnyDocRef(sales[0])))?;
        Ok((a, b))
    });
    // 20 × 100 issued before sales[20]; sales[0] (100 units) is excluded from the second
    assert_eq!(from_checkpoint.qty(), q("28000"));
    assert_eq!(from_scratch.qty(), q("28100"));
    assert!(
        elapsed.as_secs() < 60,
        "recalculation took {elapsed:?} (debug build; the release target is < 3 s)"
    );
    f.assert_verified();
}
