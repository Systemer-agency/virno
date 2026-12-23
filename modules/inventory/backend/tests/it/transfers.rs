//! Transfers: derived receipts on the receiving warehouse, chains, propagation of back-dated
//! changes with early cutoff, unposting and retargeting transfers, cycles.

use crate::common::{Fx, a, fx, fx_with, q};
use engine::prelude::*;
use pretty_assertions::assert_eq;

#[test]
fn transfer_moves_batches_at_cost_and_posts_281_281() {
    let mut f = fx();
    let (w1, w2, sugar) = (f.wh1, f.wh2, f.sugar);
    let r1 = f.receipt("2026-01-05", w1, sugar, "10", "100");
    let r2 = f.receipt("2026-01-06", w1, sugar, "10", "120");
    // 12 = 10 × 10.00 + 2 × 12.00 = 124.00
    let t1 = f.transfer("2026-01-10", w1, w2, sugar, "12");
    assert_eq!(f.cost(t1), a("124"));
    assert_eq!(
        f.derived(t1),
        vec![
            (w1, Some(r1), -1, q("10"), a("100")),
            (w1, Some(r2), -1, q("2"), a("24")),
            (w2, Some(r1), 1, q("10"), a("100")),
            (w2, Some(r2), 1, q("2"), a("24")),
        ]
    );
    let e =
        f.t.entries(t1)
            .into_iter()
            .find(|e| e.source == "inventory.costing")
            .unwrap()
            .entry;
    assert_eq!((e.dr.as_str(), e.cr.as_str()), ("281", "281"));
    assert_eq!(
        e.dr_sub,
        [Some(sugar.to_string()), Some(w2.to_string()), None]
    );
    assert_eq!(
        e.cr_sub,
        [Some(sugar.to_string()), Some(w1.to_string()), None]
    );
    assert_eq!((e.dr_qty, e.cr_qty), (Some(q("12")), Some(q("12"))));
    assert!(
        e.content
            .starts_with("Переміщення ПМ-000001: Основний склад → Склад №2"),
        "{}",
        e.content
    );
    assert_eq!(f.stock(w1, sugar, "2026-01-31"), (q("8"), a("96")));
    assert_eq!(f.stock(w2, sugar, "2026-01-31"), (q("12"), a("124")));
    // 281 in total is unchanged by a transfer: 100 + 120 = 220.00
    assert_eq!(f.t.net(f.org, "281", "2026-01-31"), a("220"));
    f.assert_verified();
}

#[test]
fn back_dated_receipt_propagates_through_a_transfer_chain() {
    let mut f = fx();
    let (w1, w2, w3, sugar) = (f.wh1, f.wh2, f.wh3, f.sugar);
    f.receipt("2026-01-05", w1, sugar, "10", "100");
    f.receipt("2026-01-06", w1, sugar, "10", "120");
    let t1 = f.transfer("2026-01-10", w1, w2, sugar, "12");
    // W2 FIFO: the 05.01 batch first: 5 × 10.00 = 50.00
    let t2 = f.transfer("2026-01-12", w2, w3, sugar, "5");
    // W3: 3 × 10.00 = 30.00
    let s = f.sale("2026-01-15", w3, sugar, "3");
    assert_eq!(
        (f.cost(t1), f.cost(t2), f.cost(s)),
        (a("124"), a("50"), a("30"))
    );

    // Back-dated receipt at W1 on 01.01: 10 × 8.00.
    f.receipt("2026-01-01", w1, sugar, "10", "80");
    // T1: 10 × 8 + 2 × 10 = 100.00; T2: 5 × 8 = 40.00; sale: 3 × 8 = 24.00
    assert_eq!(
        (f.cost(t1), f.cost(t2), f.cost(s)),
        (a("100"), a("40"), a("24"))
    );
    assert_eq!(f.stock(w3, sugar, "2026-01-31"), (q("2"), a("16")));
    f.assert_verified();
}

#[test]
fn unposting_a_transfer_recalculates_the_receiving_warehouse() {
    // Negative stock is forbidden: the transfer's receipt at W2 covers a later sale there, so
    // unposting the transfer is rejected and nothing changes.
    let mut f = fx();
    let (w1, w2, sugar) = (f.wh1, f.wh2, f.sugar);
    f.receipt("2026-01-05", w1, sugar, "10", "100");
    let t = f.transfer("2026-01-10", w1, w2, sugar, "6");
    let s = f.sale("2026-01-15", w2, sugar, "4");
    let err = f.t.err("doc.unpost", json!({"id": t}));
    assert_eq!(err.code, 1003);
    assert_eq!(err.data["shortages"][0]["document"]["id"], json!(s));
    assert_eq!(f.cost(s), a("40"));
    f.assert_verified();

    let mut f = fx_with(InventoryMethod::Fifo, true);
    let (w1, w2, sugar) = (f.wh1, f.wh2, f.sugar);
    f.receipt("2026-01-05", w1, sugar, "10", "100");
    let t = f.transfer("2026-01-10", w1, w2, sugar, "6");
    // A sale at W2 after the transfer, and a receipt at W2 after the sale.
    let s = f.sale("2026-01-15", w2, sugar, "4");
    assert_eq!(f.cost(s), a("40"));
    f.receipt("2026-01-20", w2, sugar, "5", "75");
    // Unposting the transfer removes its receipt at W2 (negative stock is allowed). The sale has no
    // stock any more and nothing arrived before it → 0.00 on 15.01; the receipt of 20.01 covers it
    // at 15.00: 4 × 15.00 = 60.00 more on 20.01.
    f.unpost(t);
    assert_eq!(f.cost(s), a("60"));
    // W2: 1 unit at 15.00 is left
    assert_eq!(f.stock(w2, sugar, "2026-01-31"), (q("1"), a("15")));
    assert_eq!(f.stock(w1, sugar, "2026-01-31"), (q("10"), a("100")));
    f.assert_verified();
    // Posting it again restores everything.
    f.post(t);
    assert_eq!(f.cost(s), a("40"));
    assert_eq!(f.stock(w2, sugar, "2026-01-31"), (q("7"), a("95")));
    f.assert_verified();
}

#[test]
fn retargeting_a_transfer_recalculates_old_and_new_receiver() {
    let mut f = fx_with(InventoryMethod::Fifo, true);
    let (w1, w2, w3, sugar) = (f.wh1, f.wh2, f.wh3, f.sugar);
    f.receipt("2026-01-05", w1, sugar, "10", "100");
    let t = f.transfer("2026-01-10", w1, w2, sugar, "5");
    let s2 = f.sale("2026-01-15", w2, sugar, "2");
    let s3 = f.sale("2026-01-15", w3, sugar, "2");
    assert_eq!((f.cost(s2), f.cost(s3)), (a("20"), Amount::ZERO));
    f.edit(t, |v| v["header"]["warehouseTo"] = json!(w3));
    assert_eq!((f.cost(s2), f.cost(s3)), (Amount::ZERO, a("20")));
    f.assert_verified();
}

#[test]
fn moving_a_transfer_later_than_the_receivers_sale() {
    let mut f = fx_with(InventoryMethod::Fifo, true);
    let (w1, w2, sugar) = (f.wh1, f.wh2, f.sugar);
    f.receipt("2026-01-05", w1, sugar, "10", "100");
    let t = f.transfer("2026-01-10", w1, w2, sugar, "5");
    let s = f.sale("2026-01-15", w2, sugar, "2");
    assert_eq!(f.cost(s), a("20"));
    f.redate(t, "2026-01-20");
    // W2 has nothing at the sale: 0.00 on 15.01. The transfer of 20.01 covers it at 10.00, so the
    // sale costs 20.00 more on 20.01.
    assert_eq!(f.cost(s), a("20"));
    assert_eq!(f.stock(w2, sugar, "2026-01-31"), (q("3"), a("30")));
    f.redate(t, "2026-01-12");
    assert_eq!(f.cost(s), a("20"));
    f.assert_verified();
}

#[test]
fn early_cutoff_stops_propagation_when_the_transfer_is_unchanged() {
    let mut f = fx();
    let (w1, w2, sugar) = (f.wh1, f.wh2, f.sugar);
    f.receipt("2026-01-05", w1, sugar, "10", "100");
    let t = f.transfer("2026-01-10", w1, w2, sugar, "5");
    let s = f.sale("2026-01-20", w2, sugar, "3");
    let (t_ids, s_ids) = (f.derived_ids(t), f.derived_ids(s));
    // A receipt at W1 after the transfer cannot change it (older batches go first).
    f.receipt("2026-01-12", w1, sugar, "10", "200");
    assert_eq!(f.derived_ids(t), t_ids, "the transfer was not rewritten");
    assert_eq!(f.derived_ids(s), s_ids, "the receiver was not touched");
    // A sale at W1 after the transfer recalculates W1 only.
    let s1 = f.sale("2026-01-25", w1, sugar, "6");
    // W1: 5 left of 05.01 (50.00) + 1 of 12.01 (20.00) = 70.00
    assert_eq!(f.cost(s1), a("70"));
    assert_eq!(f.derived_ids(t), t_ids);
    assert_eq!(f.derived_ids(s), s_ids);
    f.assert_verified();
}

#[test]
fn goods_travel_back_and_forth() {
    let mut f = fx();
    let (w1, w2, sugar) = (f.wh1, f.wh2, f.sugar);
    f.receipt("2026-01-05", w1, sugar, "10", "100");
    let there = f.transfer("2026-01-10", w1, w2, sugar, "4");
    let back = f.transfer("2026-01-11", w2, w1, sugar, "4");
    let s = f.sale("2026-01-12", w1, sugar, "8");
    // W1 after the round trip: 6 of the batch (60.00) + 4 returned (40.00); sale 8 = 80.00
    assert_eq!(f.cost(s), a("80"));
    // Back-dated cheaper receipt at W1 on 01.01: 4 × 5.00.
    f.receipt("2026-01-01", w1, sugar, "4", "20");
    // "there": 4 × 5 = 20.00, "back": 20.00. The returned 4 kg arrived at the enterprise on
    // 01.01 and stay older than the batch of 05.01 (НП(С)БО 9 п. 20): W1 before the sale has
    // 4 of 01.01 (20.00), then 10 of 05.01 (100.00); sale 8 = 20.00 + 4 × 10.00 = 60.00
    assert_eq!(
        (f.cost(there), f.cost(back), f.cost(s)),
        (a("20"), a("20"), a("60"))
    );
    f.assert_verified();
}

#[test]
fn transfers_both_ways_in_one_document_do_not_cycle() {
    let mut f = fx();
    let (w1, w2, sugar) = (f.wh1, f.wh2, f.sugar);
    f.receipt("2026-01-05", w1, sugar, "10", "100");
    f.receipt("2026-01-05", w2, sugar, "10", "300");
    let swap = f.t.post_doc(
        "test_swap",
        f.org,
        "2026-01-10",
        json!({}),
        json!({"goods": [
            {"from": w1, "to": w2, "item": sugar, "qty": "2"},
            {"from": w2, "to": w1, "item": sugar, "qty": "11"}
        ]}),
    );
    // FIFO by arrival at the enterprise (НП(С)БО 9 п. 20): the W1 receipt was posted before
    // the W2 one on the same day, so its goods are older wherever they are kept.
    // line 1: W1 → W2 2 × 10 = 20.00 (W2 now has 2 × 10 of the W1 receipt, then 10 × 30)
    // line 2: W2 → W1 11 = 2 × 10 + 9 × 30 = 290.00
    assert_eq!(
        (f.line_cost(swap, 1), f.line_cost(swap, 2)),
        (a("20"), a("290"))
    );
    // W1: 8 × 10 + 2 × 10 + 9 × 30 = 370.00; W2: 1 × 30 = 30.00
    assert_eq!(f.stock(w1, sugar, "2026-01-31"), (q("19"), a("370")));
    assert_eq!(f.stock(w2, sugar, "2026-01-31"), (q("1"), a("30")));
    // A back-dated receipt flows through both lines.
    f.receipt("2026-01-01", w1, sugar, "2", "4");
    // Line 1: 2 × 2.00 = 4.00 (arrived 01.01, older than W2's 05.01 batch); line 2: 2 × 2.00 + 9 ×
    // 30 = 274.00.
    assert_eq!(
        (f.line_cost(swap, 1), f.line_cost(swap, 2)),
        (a("4"), a("274"))
    );
    f.assert_verified();
}

/// A swap «from → to qty1, to → from qty2» in one document (`test_swap`).
fn swap_json(f: &Fx, on: &str, from: Id, to: Id, qty1: &str, qty2: &str) -> Value {
    f.t.doc_json(
        "test_swap",
        f.org,
        on,
        json!({}),
        json!({"goods": [
            {"from": from, "to": to, "item": f.sugar, "qty": qty1},
            {"from": to, "to": from, "item": f.sugar, "qty": qty2}
        ]}),
    )
}

/// Proptest seed `cb3bdf5c…` (incremental_proptest): under a policy that forbids negative stock,
/// line 1 of a swap issues 5 kg from a warehouse that has none, while the net balance of the
/// document is fine (−5 + 8.5). If that shortage were valued at the last cost, a back-dated receipt
/// 2 kg × 0.01 would make it 0.01 + 3 kg at 0.005 = 0.02, line 2 would bring free goods back, their
/// layer would take the −0.02 (1 kg for −0.02) and a transfer would move that batch on: «від'ємна
/// вартість — кількість 1, сума −0,02» (1008). The cost of an issue by FIFO is that of the units on
/// hand (НП(С)БО 9 п. 16, 20), and valuing a shortage belongs to a policy that allows negative
/// stock, so the line is rejected.
#[test]
fn an_issue_ahead_of_the_goods_its_own_document_brings_is_refused() {
    let mut f = fx();
    let (w2, w3, sugar) = (f.wh2, f.wh3, f.sugar);
    f.receipt("2026-01-01", w3, sugar, "4", "0");
    let doc = swap_json(&f, "2026-02-19", w2, w3, "5", "8.5");
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.code, 1003, "{}", err.message);
    for part in [
        "Склад: Склад №2; Номенклатура: Цукор",
        "рядок 1»: -5 — рядок списує 5, а на цей момент є 0",
    ] {
        assert!(err.message.contains(part), "{}", err.message);
    }
    assert_eq!(f.stock(w2, sugar, "2026-12-31"), (Qty::ZERO, Amount::ZERO));
    assert_eq!(f.stock(w3, sugar, "2026-12-31"), (q("4"), Amount::ZERO));
    // The rest of the seed: the back-dated receipt and the transfer of 1 kg (0.01 × 1 / 2 = 0.005 →
    // 0.01).
    f.receipt("2026-01-01", w2, sugar, "2", "0.01");
    let t = f.transfer("2026-02-19", w2, w3, sugar, "1");
    assert_eq!(f.cost(t), a("0.01"));
    f.assert_verified();
    // A policy that allows negative stock values the shortage at the last cost, so the same swap is
    // posted.
    let mut g = fx_with(InventoryMethod::Fifo, true);
    g.receipt("2026-01-01", g.wh3, g.sugar, "4", "0");
    let doc = swap_json(&g, "2026-02-19", g.wh2, g.wh3, "5", "8.5");
    g.t.ok("doc.save", json!({"doc": doc, "post": true}));
    g.assert_verified();
}

/// A back-dated issue that leaves a later swap line ahead of the goods its document brings is
/// rejected, and the error names that line, although every balance after every document stays ≥ 0.
#[test]
fn a_back_dated_issue_that_leaves_a_swap_line_ahead_of_its_goods_is_refused() {
    let mut f = fx();
    let (w2, w3, sugar) = (f.wh2, f.wh3, f.sugar);
    f.receipt("2026-01-01", w2, sugar, "5", "50");
    f.receipt("2026-01-01", w3, sugar, "4", "0");
    // Line 1: 5 of the 5 kg; line 2: 8.5 of the 9 kg the shop then has.
    let doc = swap_json(&f, "2026-02-19", w2, w3, "5", "8.5");
    f.t.ok("doc.save", json!({"doc": doc, "post": true}));
    // A sale of 3 kg on 10.02: after it 2 kg, after the swap 2 − 5 + 8.5 = 5.5 kg, but line 1 would
    // issue 5 kg of 2.
    let err = f.try_sale("2026-02-10", w2, sugar, "3").unwrap_err();
    assert_eq!(err.code, 1003, "{}", err.message);
    assert!(
        err.message
            .contains("Тестовий обмін ТО-000001 від 19.02.2026, рядок 1"),
        "{}",
        err.message
    );
    assert_eq!(f.stock(w2, sugar, "2026-02-10"), (q("5"), a("50")));
    f.assert_verified();
}

#[test]
fn transfer_with_insufficient_stock_is_rejected() {
    let mut f = fx();
    let (w1, w2, sugar) = (f.wh1, f.wh2, f.sugar);
    f.receipt("2026-01-05", w1, sugar, "3", "30");
    let doc = f.t.doc_json(
        "inventory.stock_transfer",
        f.org,
        "2026-01-10",
        json!({"warehouseFrom": w1, "warehouseTo": w2}),
        json!({"goods": [{"item": sugar, "qty": "5"}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.code, 1003);
    assert!(err.message.contains("Основний склад"), "{}", err.message);
    assert_eq!(f.stock(w2, sugar, "2026-01-31"), (Qty::ZERO, Amount::ZERO));
}

#[test]
fn average_method_transfers_carry_the_average() {
    let mut f = fx_with(InventoryMethod::Average, false);
    let (w1, w2, sugar) = (f.wh1, f.wh2, f.sugar);
    f.receipt("2026-01-05", w1, sugar, "10", "100");
    f.receipt("2026-01-06", w1, sugar, "10", "120");
    // Average 11.00: 5 × 11 = 55.00, no batches.
    let t = f.transfer("2026-01-10", w1, w2, sugar, "5");
    assert_eq!(f.cost(t), a("55"));
    assert_eq!(
        f.derived(t),
        vec![
            (w1, None, -1, q("5"), a("55")),
            (w2, None, 1, q("5"), a("55"))
        ]
    );
    f.receipt("2026-01-11", w2, sugar, "5", "65");
    // W2: 10 units, 120.00 → 2 × 12.00 = 24.00
    let s = f.sale("2026-01-12", w2, sugar, "2");
    assert_eq!(f.cost(s), a("24"));
    f.assert_verified();
}
