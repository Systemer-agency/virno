//! Property tests over random sequences of sales, payments, returns and refunds of one contract:
//! after `vat.taxInvoice.generate` with posting
//! * issued invoices − adjustments = the first-event cover `max(0, S, P)` of
//!   `engine::vat::cover` (a return of paid goods lowers it at once);
//! * the control report shows no differences (first event, adjustments, balance of 643);
//! * 641 holds exactly the VAT of the issued tax invoices while the decreasing adjustments wait
//!   for the buyer, and the VAT of all issued documents once the buyer registered them;
//! * a second generation creates nothing.

use crate::common;

use common::{World, amt};
use engine::prelude::*;
use proptest::prelude::*;

#[derive(Debug, Clone)]
enum Op {
    /// Sale of up to two rows `(qty, price with VAT in kopecks)` (Цукор, Кава; 20%).
    Sale(u32, i64, Option<(u32, i64)>),
    Pay(i64),
    /// Return of a share (‰) of the net shipments.
    Return(u32),
    /// Refund of a share (‰) of the net payments.
    Refund(u32),
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        4 => (1u32..5, 100i64..50_000, proptest::option::of((1u32..4, 100i64..30_000)))
            .prop_map(|(q, p, second)| Op::Sale(q, p, second)),
        4 => (100i64..200_000).prop_map(Op::Pay),
        1 => (1u32..1000).prop_map(Op::Return),
        1 => (1u32..1000).prop_map(Op::Refund),
    ]
}

fn kop(v: i64) -> String {
    Amount::from_scaled(v).to_string()
}

fn run(ops: &[Op]) -> std::result::Result<(), TestCaseError> {
    let mut w = World::on("2026-04-01");
    let (sugar, coffee) = (w.sugar, w.coffee);
    let mut shipped = Amount::ZERO;
    let mut paid = Amount::ZERO;
    // The first-event oracle: a return of paid goods lowers the cover at once; the money is the
    // seller's debt, and refunding it gives nothing (п. 192.1 ПКУ).
    let mut first = engine::vat::cover::Cover::default();
    let mut cover = Amount::ZERO;
    for (i, op) in ops.iter().enumerate() {
        let day = format!("2026-03-{:02}", i + 1);
        match op {
            Op::Sale(q, p, second) => {
                let mut rows = vec![(sugar, q.to_string(), kop(*p))];
                let mut gross = Amount::from_scaled(*p).mul_dec(Decimal::from(*q));
                if let Some((q2, p2)) = second {
                    rows.push((coffee, q2.to_string(), kop(*p2)));
                    gross += Amount::from_scaled(*p2).mul_dec(Decimal::from(*q2));
                }
                shipped += gross;
                first.ship(gross);
                let rows: Vec<(Id, &str, &str)> = rows
                    .iter()
                    .map(|(i, q, p)| (*i, q.as_str(), p.as_str()))
                    .collect();
                w.sell(&day, &rows);
            }
            Op::Pay(v) => {
                paid += Amount::from_scaled(*v);
                first.pay(Amount::from_scaled(*v));
                w.pay(&day, &kop(*v));
            }
            Op::Return(share) => {
                let gross = shipped.mul_dec(Decimal::new(i64::from(*share), 3));
                if gross.is_positive() {
                    shipped -= gross;
                    // The money freed is at most the goods returned.
                    let freed = first.give_back(gross, false);
                    assert!(!freed.is_negative() && freed <= gross, "{freed} of {gross}");
                    w.return_goods(&day, &[(sugar, "1", &gross.to_string())]);
                }
            }
            Op::Refund(share) => {
                let gross = paid.mul_dec(Decimal::new(i64::from(*share), 3));
                if gross.is_positive() {
                    paid -= gross;
                    first.pay(-gross);
                    w.refund(&day, &gross.to_string());
                }
            }
        }
        cover = first.value();
    }
    let r = w.generate_posted("2026-03");
    let mut invoices = Amount::ZERO;
    let mut invoice_vat = Amount::ZERO;
    let mut decrease_vat = Amount::ZERO;
    let mut adjustments = Vec::new();
    let mut tax_invoices = Vec::new();
    for d in r["created"].as_array().unwrap() {
        let (total, vat) = (amt(&d["totals"]["total"]), amt(&d["totals"]["vat"]));
        if d["type"] == "vat.tax_invoice" {
            tax_invoices.push(d["id"].clone());
            invoices += total;
            invoice_vat += vat;
        } else {
            prop_assert_eq!(&d["header"]["kind"], "DECREASE");
            invoices -= total;
            decrease_vat += vat;
            adjustments.push(d["id"].clone());
        }
    }
    prop_assert!(r["skipped"].as_array().unwrap().is_empty(), "{}", r);
    prop_assert_eq!(invoices, cover);
    let check_controls = |w: &mut World| -> std::result::Result<(), TestCaseError> {
        let rep = w.t.report(
            "vat.control",
            json!({"org": w.org, "from": "2026-03-01", "to": "2026-03-31"}),
        );
        for row in &rep.rows {
            prop_assert!(row.cells.get("difference").is_none(), "{:?}", row);
            prop_assert_eq!(row.amount_of("decrease"), row.amount_of("decreased"));
            prop_assert_eq!(row.amount_of("vat643"), row.amount_of("expected643"));
        }
        Ok(())
    };
    // The decreases wait for the buyer: 641 holds the VAT of the tax invoices.
    prop_assert_eq!(w.net("641", "2026-03-31"), -invoice_vat);
    check_controls(&mut w)?;
    // Rows of advances and advance refunds are generic («Попередня оплата…»): the accountant fills
    // the УКТЗЕД before the submission.
    let with_codes = |w: &mut World, id: &Value| -> Value {
        let mut doc = w.t.ok("doc.get", json!({"id": id}));
        let mut changed = false;
        for row in doc["tables"]["goods"].as_array_mut().unwrap() {
            if row["uktzed"].as_str().is_none_or(|c| c.trim().is_empty()) {
                row["uktzed"] = json!("1701");
                changed = true;
            }
        }
        if changed {
            w.t.save_doc(doc, true)
        } else {
            doc
        }
    };
    // The tax invoices are registered first: an adjustment is accepted only to a registered tax
    // invoice (Порядок ведення ЄРПН № 1246).
    for id in &tax_invoices {
        let doc = with_codes(&mut w, id);
        w.register(&doc, "2026-03-31");
    }
    // The buyer registers every decrease on 31.03.
    for id in &adjustments {
        with_codes(&mut w, id);
        let s =
            w.t.ok("vat.erpn.submit", json!({"id": id, "date": "2026-03-31"}));
        prop_assert_eq!(&s["status"], "AWAITING_BUYER");
        w.t.ok(
            "vat.erpn.registerByBuyer",
            json!({"id": id, "date": "2026-03-31"}),
        );
    }
    prop_assert_eq!(w.net("641", "2026-03-31"), decrease_vat - invoice_vat);
    check_controls(&mut w)?;
    let again = w.generate("2026-03");
    prop_assert!(again["created"].as_array().unwrap().is_empty());
    Ok(())
}

/// 48 cases by default; `PROPTEST_CASES` runs more (`with_cases` alone would ignore it).
fn cases() -> u32 {
    std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(48)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases()))]

    #[test]
    fn generated_documents_satisfy_the_controls(ops in proptest::collection::vec(op(), 1..14)) {
        run(&ops)?;
    }
}

#[test]
fn regression_return_and_refund_sequence() {
    // Pay 1000, ship 2 × 300 + 1 × 150 = 750, return half, refund a quarter, ship again.
    run(&[
        Op::Pay(100_000),
        Op::Sale(2, 30_000, Some((1, 15_000))),
        Op::Return(500),
        Op::Refund(250),
        Op::Sale(1, 99_999, None),
    ])
    .unwrap();
}

#[test]
fn regression_refund_spread_over_many_advance_invoices() {
    // Five advance invoices, then a refund of 97.9% of the payments: the decrease is spread over
    // all invoices and its VAT must still equal the VAT of the refund to the kopeck.
    run(&[
        Op::Pay(23_027),
        Op::Pay(113_259),
        Op::Pay(111_519),
        Op::Pay(52_352),
        Op::Pay(158_498),
        Op::Refund(979),
    ])
    .unwrap();
}

#[test]
fn regression_tax_invoice_with_zero_vat() {
    // Prepaid 100,00, shipped 100,02: the tax invoice of the shipment covers the 0,02 above the
    // prepayment, its VAT 0,02 / 6 rounds to 0,00 — no top-up of СЕА ПДВ is needed for it (ПКУ
    // п. 200-1.3: the registration limit is reduced by the VAT of the invoice).
    run(&[Op::Pay(10_000), Op::Sale(1, 10_002, None)]).unwrap();
}

/// The inputs two old proptest seeds shrank to (`tests/proptest-regressions/invariants.txt`):
/// a sale of 1 × 1,00 with a return of 2.5% of it, and a payment of 1,00 with a refund of 0.5%
/// of it — a return and a refund of a few kopecks.
#[test]
fn regression_a_return_of_a_few_kopecks() {
    run(&[Op::Sale(1, 100, None), Op::Return(25)]).unwrap();
}

#[test]
fn regression_a_refund_of_a_few_kopecks() {
    run(&[Op::Pay(100), Op::Refund(5)]).unwrap();
}
