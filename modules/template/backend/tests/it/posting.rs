//! Entries and movements of «Операція відповідального зберігання» with numbers computed by hand
//! (Інструкція № 291, рах. 02: one-sided entries on 023 at the prices of the act).

use engine::prelude::*;
use mod_template::queries::balances;
use pretty_assertions::assert_eq;

use super::support::{a, post, q, receipt, world};

/// `(dr, cr, amount, qty, subconto)` of an entry.
type Entry = (String, String, Amount, Option<Qty>, Vec<String>);
/// `(sign, counterparty, item, qty, amount)` of a movement.
type Move = (i8, Option<Id>, Option<Id>, Qty, Amount);

/// The entries of a document, in line order.
fn entries(t: &engine::testing::TestApp, id: Id) -> Vec<Entry> {
    t.entries(id)
        .into_iter()
        .map(|e| {
            let side = if e.entry.dr.is_empty() {
                &e.entry.cr_sub
            } else {
                &e.entry.dr_sub
            };
            let qty = e.entry.dr_qty.or(e.entry.cr_qty);
            let subs = side.iter().flatten().cloned().collect();
            (
                e.entry.dr.into(),
                e.entry.cr.into(),
                e.entry.amount,
                qty,
                subs,
            )
        })
        .collect()
}

/// A document's `template.balance` movements (the act's own, `primary`; the register by place is
/// written by the calculator, see `calculator.rs`).
fn movements(t: &engine::testing::TestApp, id: Id) -> Vec<Move> {
    t.read(|ctx| ctx.recorder_movements(&id))
        .into_iter()
        .filter(|m| m.register == mod_template::registers::TEMPLATE_BALANCE)
        .map(|m| {
            (
                m.sign,
                m.row.dim_id("counterparty").unwrap(),
                m.row.dim_id("item").unwrap(),
                m.row.qty("qty").unwrap(),
                m.row.amount("amount").unwrap(),
            )
        })
        .collect()
}

#[test]
fn a_receipt_debits_023_and_moves_the_register() {
    let mut w = world();
    let id = receipt(&mut w);
    let (wheat, bags, owner) = (w.wheat.to_string(), w.bags.to_string(), w.owner.to_string());
    // 12 000 × 8,50 = 102 000,00; 400 × 6,25 = 2 500,00; the subconto of 023: item, counterparty
    assert_eq!(
        entries(&w.t, id),
        vec![
            (
                "023".into(),
                String::new(),
                a("102000.00"),
                Some(q("12000")),
                vec![wheat, owner.clone()]
            ),
            (
                "023".into(),
                String::new(),
                a("2500.00"),
                Some(q("400")),
                vec![bags, owner]
            ),
        ]
    );
    assert_eq!(
        movements(&w.t, id),
        vec![
            (1, Some(w.owner), Some(w.wheat), q("12000"), a("102000.00")),
            (1, Some(w.owner), Some(w.bags), q("400"), a("2500.00")),
        ]
    );
    // The total of the act: 102 000,00 + 2 500,00 = 104 500,00.
    assert_eq!(
        w.t.doc(id).totals.get_amount("total").unwrap(),
        a("104500.00")
    );
}

#[test]
fn a_return_credits_023_and_the_balance_follows() {
    let mut w = world();
    receipt(&mut w);
    let (wheat, bags) = (w.wheat, w.bags);
    // 5 000 × 8,50 = 42 500,00; 400 × 6,25 = 2 500,00
    let back = post(
        &mut w,
        "2026-03-20",
        "RETURN",
        &[(wheat, "5000", "8.50"), (bags, "400", "6.25")],
    );
    let lines: Vec<(String, String, Amount)> = entries(&w.t, back)
        .into_iter()
        .map(|(dr, cr, amount, _, _)| (dr, cr, amount))
        .collect();
    assert_eq!(
        lines,
        vec![
            (String::new(), "023".into(), a("42500.00")),
            (String::new(), "023".into(), a("2500.00")),
        ]
    );
    assert!(movements(&w.t, back).iter().all(|m| m.0 == -1));
    // 023 on 31.03: 104 500,00 − 42 500,00 − 2 500,00 = 59 500,00
    assert_eq!(w.t.net(w.org, "023", "2026-03-31"), a("59500.00"));
    // The register: wheat 12 000 − 5 000 = 7 000 kg, 102 000,00 − 42 500,00 = 59 500,00; the bags
    // are all given back, so their row is gone.
    let b =
        w.t.read(|ctx| balances(ctx, &w.org, kernel::parse_date("2026-03-31").unwrap(), None));
    let rows: Vec<(Id, Qty, Amount)> = b.rows.iter().map(|r| (r.item, r.qty, r.amount)).collect();
    assert_eq!(rows, vec![(w.wheat, q("7000"), a("59500.00"))]);
    assert_eq!(b.total, a("59500.00"));
}

#[test]
fn unposting_removes_the_entries_and_the_movements() {
    let mut w = world();
    let id = receipt(&mut w);
    w.t.ok("doc.unpost", json!({"id": id}));
    assert!(w.t.entries(id).is_empty());
    assert!(movements(&w.t, id).is_empty());
    assert_eq!(w.t.net(w.org, "023", "2026-03-31"), Amount::ZERO);
}

#[test]
fn a_return_of_more_than_is_held_is_refused() {
    let mut w = world();
    receipt(&mut w);
    let wheat = w.wheat;
    // 12 000 kg were accepted, 12 001 cannot be given back (ЦКУ ст. 949 ч. 1)
    let doc = super::support::operation(&w, "2026-03-20", "RETURN", &[(wheat, "12001", "8.50")]);
    let err = w.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.code, 1003, "{}", err.message);
    assert!(
        err.message
            .starts_with("Недостатньо залишку (Цінності на відповідальному зберіганні)"),
        "{}",
        err.message
    );
    // Nothing was posted, so the balance is still that of the receipt.
    assert_eq!(w.t.net(w.org, "023", "2026-03-31"), a("104500.00"));
}
