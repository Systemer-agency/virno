//! The calculator `template.place_balance` (`calculators/`, `DerivedTx`): the register by place
//! follows the acts (a receipt, a return, an unposting, a change of place), and the rule the core
//! derives for the calculator finds nothing.

use engine::prelude::*;
use mod_template::registers::TemplatePlaceRecord;
use pretty_assertions::assert_eq;

use super::support::{post, q, receipt, world};

/// The balance by place and item at the end of `date`: `(place, item, qty)`.
fn by_place(t: &engine::testing::TestApp, org: Id, date: &str) -> Vec<(Id, Id, Qty)> {
    let date: Date = date.parse().expect("a date");
    let mut rows: Vec<(Id, Id, Qty)> = t
        .read(|ctx| {
            ctx.balance_of::<TemplatePlaceRecord>(
                &org,
                MomentBound::end_of_day(date),
                &DimFilter::new(),
            )
        })
        .into_iter()
        .filter(|r| !r.qty.is_zero())
        .map(|r| {
            (
                r.place.map(|p| p.id()).expect("a place"),
                r.item.map(|i| i.id()).expect("an item"),
                r.qty,
            )
        })
        .collect();
    rows.sort();
    rows
}

#[test]
fn the_values_by_place_follow_the_acts() {
    let mut w = world();
    let act = receipt(&mut w);
    // The rows of the calculator: its source, the lines of the act, the place of its header.
    let own: Vec<(String, i64, i8, Qty)> =
        w.t.read(|ctx| ctx.recorder_movements(&act))
            .into_iter()
            .filter(|m| m.register == TemplatePlaceRecord::CODE)
            .map(|m| {
                (
                    m.source.to_string(),
                    m.line_no,
                    m.sign,
                    m.row.qty("qty").unwrap(),
                )
            })
            .collect();
    let source = TemplatePlaceRecord::CODE.to_string();
    assert_eq!(
        own,
        vec![(source.clone(), 1, 1, q("12000")), (source, 2, 1, q("400")),]
    );
    let mut expected = vec![(w.place, w.wheat, q("12000")), (w.place, w.bags, q("400"))];
    expected.sort();
    assert_eq!(by_place(&w.t, w.org, "2026-03-31"), expected);

    // The return of 5 000 kg and all 400 bags: 12 000 − 5 000 = 7 000 kg, no bags.
    let (wheat, bags) = (w.wheat, w.bags);
    let back = post(
        &mut w,
        "2026-03-20",
        "RETURN",
        &[(wheat, "5000", "8.50"), (bags, "400", "6.25")],
    );
    assert_eq!(
        by_place(&w.t, w.org, "2026-03-31"),
        vec![(w.place, w.wheat, q("7000"))]
    );
    // On the 19th the return is not there yet.
    assert_eq!(by_place(&w.t, w.org, "2026-03-19"), expected);

    // Unposted, the return is gone from the register by place too.
    w.t.ok("doc.unpost", json!({"id": back}));
    assert_eq!(by_place(&w.t, w.org, "2026-03-31"), expected);

    // The acceptance moved to another place: its rows move with it.
    let other = w.t.catalog(
        "template.item",
        "Склад № 3",
        json!({"org": w.org, "address": "м. Вінниця, вул. Складська, 3"}),
    );
    let mut doc = w.t.ok("doc.get", json!({"id": act}));
    doc["header"]["place"] = json!(other);
    w.t.ok("doc.save", json!({"doc": doc, "post": true}));
    let mut moved = vec![(other, w.wheat, q("12000")), (other, w.bags, q("400"))];
    moved.sort();
    assert_eq!(by_place(&w.t, w.org, "2026-03-31"), moved);

    // The incremental rows equal a full recalculation: the rule the core derives for the
    // calculator, owned by the module.
    const RULE: &str = "template.place_balance.incremental_equals_full";
    assert!(
        w.t.app
            .invariant_infos()
            .iter()
            .any(|i| i.code == RULE && i.module == "template")
    );
    let r = w.t.ok("integrity.start", json!({"org": w.org}));
    let ours: Vec<&Value> = r["findings"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(r["violations"].as_array().into_iter().flatten())
        .filter(|f| f["rule"] == RULE)
        .collect();
    assert!(ours.is_empty(), "{ours:?}");
}
