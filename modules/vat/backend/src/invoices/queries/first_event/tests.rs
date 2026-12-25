//! Tests of the first event of the tax invoices (`super`).

use super::*;
use engine::testing::{amount, date};
use proptest::prelude::*;

fn twenty() -> Option<Percent> {
    engine::testing::vat_rates_on(date("2026-03-01")).percent_of("20")
}

fn ev(seq: i64, kind: EventKind, gross: &str) -> Event {
    let g = amount(gross);
    Event {
        recorder: Id::from_u128(seq as u128),
        moment: Moment::new(date("2026-03-01"), seq),
        kind,
        gross: g,
        vat: vat_of(g, twenty()),
        rate: "20",
        percent: twenty(),
        sale_date: None,
        adjusts: None,
        adjustment_reason: None,
        credit_as_advance: false,
        refund_first: false,
        decrease_date: DecreaseDate::Own,
        invoice: None,
    }
}

fn deltas(steps: &[Step]) -> Vec<Amount> {
    steps.iter().map(Step::delta).collect()
}

#[test]
fn a_netting_is_never_a_first_event() {
    // A netting ahead of the shipment settles nothing, so the shipment is the first event of its
    // whole amount.
    let steps = walk(vec![
        ev(1, EventKind::Netting, "1200"),
        ev(2, EventKind::Shipment, "1200"),
    ]);
    assert_eq!(deltas(&steps), vec![Amount::ZERO, amount("1200")]);
    // After the shipment a netting settles it, with no step of its own, and the next money is an
    // advance.
    let steps = walk(vec![
        ev(1, EventKind::Shipment, "1200"),
        ev(2, EventKind::Netting, "1200"),
        ev(3, EventKind::Payment, "600"),
    ]);
    assert_eq!(
        deltas(&steps),
        vec![amount("1200"), Amount::ZERO, amount("600")]
    );
    assert_eq!(steps[2].basis(), EventKind::Payment);
}

#[test]
fn prepayment_then_shipment() {
    // Payment 1200 → cover 1200 (invoice 1200); shipment 1200 → cover stays 1200.
    let steps = walk(vec![
        ev(1, EventKind::Payment, "1200"),
        ev(2, EventKind::Shipment, "1200"),
    ]);
    assert_eq!(deltas(&steps), vec![amount("1200"), Amount::ZERO]);
    assert_eq!(steps[0].basis(), EventKind::Payment);
    assert_eq!(final_cover(&steps), amount("1200"));
}

/// An increase of the price of a sale entered after the payment of the difference on the same date.
fn increase(seq: i64, gross: &str) -> Event {
    Event {
        adjusts: Some(Id::from_u128(1)),
        ..ev(seq, EventKind::Shipment, gross)
    }
}

/// The kinds of `events` after the rule of a price increase on the date of its payment; the
/// payments with the numbers `invoiced` have a tax invoice.
fn ordered(mut events: Vec<Event>, invoiced: &[u128]) -> Vec<u128> {
    price_increase::reorder(&mut events, |p| {
        Ok(invoiced.iter().any(|n| Id::from_u128(*n) == p))
    })
    .unwrap();
    assert!(events.windows(2).all(|w| w[0].moment <= w[1].moment));
    events
        .iter()
        .map(|e| e.recorder.as_uuid().as_u128())
        .collect()
}

#[test]
fn a_price_increase_goes_before_the_payment_of_its_date() {
    let day = || {
        vec![
            ev(1, EventKind::Shipment, "60000"),
            ev(2, EventKind::Payment, "62400"),
            increase(3, "2400"),
        ]
    };
    assert_eq!(ordered(day(), &[]), vec![1, 3, 2]);
    // The payment has its tax invoice: the liabilities are charged, the order stays.
    assert_eq!(ordered(day(), &[2]), vec![1, 2, 3]);
    // The steps: the increase is the first event of the difference, the payment gives nothing.
    let mut events = day();
    price_increase::reorder(&mut events, |_| Ok(false)).unwrap();
    assert_eq!(
        deltas(&walk(events)),
        vec![amount("60000"), amount("2400"), Amount::ZERO]
    );
}

#[test]
fn a_price_increase_does_not_pass_another_date_rate_or_shipment() {
    // A payment of an earlier date is an advance: its tax invoice is drawn up on its date.
    let mut paid = ev(2, EventKind::Payment, "62400");
    paid.moment = Moment::new(date("2026-02-28"), 9);
    assert_eq!(ordered(vec![paid, increase(3, "2400")], &[]), vec![2, 3]);
    // An advance at another rate waits for the adjustment with the code 104.
    let mut paid = ev(2, EventKind::Payment, "62400");
    paid.rate = "7";
    assert_eq!(ordered(vec![paid, increase(3, "2400")], &[]), vec![2, 3]);
    // A shipment between them keeps its place: it may be the supply whose price is raised.
    assert_eq!(
        ordered(
            vec![
                ev(2, EventKind::Payment, "2400"),
                ev(3, EventKind::Shipment, "60000"),
                increase(4, "2400"),
            ],
            &[]
        ),
        vec![2, 3, 4]
    );
}

#[test]
fn postpayment() {
    let steps = walk(vec![
        ev(1, EventKind::Shipment, "1200"),
        ev(2, EventKind::Payment, "600"),
        ev(3, EventKind::Payment, "600"),
    ]);
    assert_eq!(
        deltas(&steps),
        vec![amount("1200"), Amount::ZERO, Amount::ZERO]
    );
    assert_eq!(steps[0].basis(), EventKind::Shipment);
}

#[test]
fn partial_prepayment_gives_two_invoices() {
    // Advance 500 → invoice 500; shipment 1200 → max(1200, 500) − 500 = 700.
    let steps = walk(vec![
        ev(1, EventKind::Payment, "500"),
        ev(2, EventKind::Shipment, "1200"),
        ev(3, EventKind::Payment, "700"),
    ]);
    assert_eq!(
        deltas(&steps),
        vec![amount("500"), amount("700"), Amount::ZERO]
    );
    // VAT of the second invoice: 700 × 20/120 = 116.666… → 116.67
    assert_eq!(
        steps[1].delta_by_rate(),
        vec![("20", amount("700"), amount("116.67"))]
    );
}

#[test]
fn overpayment_after_shipment() {
    // Shipment 1000, payment 1500 → the extra 500 is an advance: invoice 500 on payment.
    let steps = walk(vec![
        ev(1, EventKind::Shipment, "1000"),
        ev(2, EventKind::Payment, "1500"),
        ev(3, EventKind::Shipment, "500"),
    ]);
    assert_eq!(
        deltas(&steps),
        vec![amount("1000"), amount("500"), Amount::ZERO]
    );
}

#[test]
fn return_without_payment_decreases() {
    let steps = walk(vec![
        ev(1, EventKind::Shipment, "1200"),
        ev(2, EventKind::Return, "-240"),
    ]);
    assert_eq!(deltas(&steps), vec![amount("1200"), amount("-240")]);
    // 240 × 20/120 = 40.00
    assert_eq!(
        steps[1].delta_by_rate(),
        vec![("20", amount("240"), amount("40"))]
    );
}

#[test]
fn return_after_full_payment_decreases_at_once_and_the_refund_gives_nothing() {
    // Paid 1200 and shipped 1200. A return of 200 is a recalculation of the consideration (п. 192.1
    // ПКУ): an adjustment of −200 on the return, and the money is the seller's debt. Its refund
    // does nothing.
    let mut refund = ev(4, EventKind::Payment, "-200");
    refund.vat = -amount("33.33");
    let steps = walk(vec![
        ev(1, EventKind::Shipment, "1200"),
        ev(2, EventKind::Payment, "1200"),
        ev(3, EventKind::Return, "-200"),
        refund,
    ]);
    assert_eq!(
        deltas(&steps),
        vec![amount("1200"), Amount::ZERO, amount("-200"), Amount::ZERO]
    );
}

#[test]
fn return_credited_as_an_advance_gives_two_steps_of_its_document() {
    // Return 240 of paid goods, money credited as an advance → −240 (adjustment), +240 (tax invoice
    // on the advance), both of the return; the next shipment 600 → +360.
    let mut ret = ev(3, EventKind::Return, "-240");
    ret.credit_as_advance = true;
    let steps = walk(vec![
        ev(1, EventKind::Shipment, "1200"),
        ev(2, EventKind::Payment, "1200"),
        ret,
        ev(4, EventKind::Shipment, "600"),
    ]);
    assert_eq!(
        deltas(&steps),
        vec![
            amount("1200"),
            Amount::ZERO,
            amount("-240"),
            amount("240"),
            amount("360")
        ]
    );
    let offset = &steps[3];
    assert_eq!(offset.group.recorder, steps[2].group.recorder);
    assert!(offset.group.has(EventKind::Offset));
    assert_eq!(offset.basis(), EventKind::Payment);
    // 240 × 20 / 120 = 40,00 — the VAT of the returned goods
    assert_eq!(offset.delta_vat(), amount("40"));
    assert_eq!(steps[2].delta_vat(), amount("40"));
}

#[test]
fn return_not_credited_leaves_a_debt_and_the_next_shipment_is_whole() {
    let steps = walk(vec![
        ev(1, EventKind::Shipment, "1200"),
        ev(2, EventKind::Payment, "1200"),
        ev(3, EventKind::Return, "-240"),
        ev(4, EventKind::Shipment, "600"),
    ]);
    assert_eq!(
        deltas(&steps),
        vec![amount("1200"), Amount::ZERO, amount("-240"), amount("600")]
    );
}

#[test]
fn return_to_a_non_payer_waits_for_the_refund() {
    // п. 192.2 ПКУ
    let mut ret = ev(3, EventKind::Return, "-120");
    ret.refund_first = true;
    let steps = walk(vec![
        ev(1, EventKind::Shipment, "600"),
        ev(2, EventKind::Payment, "600"),
        ret,
        ev(4, EventKind::Payment, "-120"),
    ]);
    assert_eq!(
        deltas(&steps),
        vec![amount("600"), Amount::ZERO, Amount::ZERO, amount("-120")]
    );
}

fn held(seq: i64, gross: &str) -> Event {
    let mut e = ev(seq, EventKind::Return, gross);
    e.adjustment_reason = Some("PRICE");
    e.decrease_date = DecreaseDate::UntilSettled;
    e
}

#[test]
fn a_held_price_decrease_waits_for_the_payment_in_full_at_the_new_price() {
    // 12 000 shipped, −1 200 price, 5 400 + 5 400 paid → one adjustment on the
    // last payment, a step of the decrease's document
    let steps = walk(vec![
        ev(1, EventKind::Shipment, "12000"),
        held(2, "-1200"),
        ev(3, EventKind::Payment, "5400"),
        ev(4, EventKind::Payment, "5400"),
    ]);
    assert_eq!(
        deltas(&steps),
        vec![
            amount("12000"),
            Amount::ZERO,
            Amount::ZERO,
            Amount::ZERO,
            amount("-1200")
        ]
    );
    let last = steps.last().unwrap();
    assert_eq!(last.group.recorder, Id::from_u128(2));
    assert_eq!(last.group.moment, Moment::new(date("2026-03-01"), 4));
}

#[test]
fn a_held_price_decrease_of_a_paid_supply_waits_for_the_refund() {
    // 36 000 is shipped and paid, then the price changes by −1 200. The overpayment is a debt; the
    // refund settles it and gives the adjustment.
    let steps = walk(vec![
        ev(1, EventKind::Shipment, "36000"),
        ev(2, EventKind::Payment, "36000"),
        held(3, "-1200"),
        ev(4, EventKind::Payment, "-1200"),
    ]);
    assert_eq!(
        deltas(&steps),
        vec![
            amount("36000"),
            Amount::ZERO,
            Amount::ZERO,
            Amount::ZERO,
            amount("-1200")
        ]
    );
    // Paid exactly the new price before the decrease: the decrease settles itself.
    let steps = walk(vec![
        ev(1, EventKind::Shipment, "12000"),
        ev(2, EventKind::Payment, "10800"),
        held(3, "-1200"),
    ]);
    assert_eq!(
        deltas(&steps),
        vec![amount("12000"), Amount::ZERO, Amount::ZERO, amount("-1200")]
    );
}

#[test]
fn events_of_one_document_form_one_group() {
    // A document that ships and is paid at once gives one group with delta 1200.
    let mut paid = ev(1, EventKind::Payment, "1200");
    paid.recorder = Id::from_u128(1);
    let steps = walk(vec![ev(1, EventKind::Shipment, "1200"), paid]);
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0].delta(), amount("1200"));
    assert!(steps[0].group.has(EventKind::Shipment));
    assert!(steps[0].group.has(EventKind::Payment));
    assert!(!steps[0].group.has(EventKind::Return));
}

#[test]
fn mixed_rates_split_the_delta() {
    let mut seven = ev(1, EventKind::Shipment, "107");
    seven.rate = "7";
    seven.vat = amount("7");
    let steps = walk(vec![ev(1, EventKind::Shipment, "120"), seven]);
    // Weights 120 (20%) and 107 (7%), delta 227 → shares 120 and 107.
    assert_eq!(
        steps[0].delta_by_rate(),
        vec![
            ("20", amount("120"), amount("20")),
            ("7", amount("107"), amount("7"))
        ]
    );
}

#[test]
fn kind_parsing_and_labels() {
    assert_eq!(
        EventKind::of(VatEventKind::Payment),
        Some(EventKind::Payment)
    );
    assert_eq!(
        EventKind::of(VatEventKind::PriceIncrease),
        Some(EventKind::Shipment)
    );
    assert_eq!(EventKind::of(VatEventKind::MinBase), None);
    assert_eq!(EventKind::Return.label(), "Повернення");
    assert_eq!(Direction::In.code(), "IN");
}

fn arb_event() -> impl Strategy<Value = (u8, i64)> {
    (0u8..5, 1i64..100_000)
}

proptest! {
    /// The sum of deltas equals the final cover, the cover never goes below zero and always
    /// covers both cumulative shipments and payments.
    #[test]
    fn cover_invariants(raw in proptest::collection::vec(arb_event(), 0..40)) {
        let events: Vec<Event> = raw.iter().enumerate().map(|(i, (k, cents))| {
            let a = Amount::from_scaled(*cents);
            let (kind, g) = match k {
                0 => (EventKind::Shipment, a),
                1 => (EventKind::Payment, a),
                4 => (EventKind::Netting, a),
                _ => (EventKind::Return, -a),
            };
            // K = 3: a return whose money is credited as an advance.
            Event { recorder: Id::from_u128(i as u128 + 1), moment: Moment::new(date("2026-01-01"), i as i64),
                    kind, gross: g, vat: vat_of(g, twenty()), rate: "20", percent: twenty(), sale_date: None, adjusts: None, adjustment_reason: None,
                    credit_as_advance: *k == 3, refund_first: false, decrease_date: DecreaseDate::Own, invoice: None }
        }).collect();
        let steps = walk(events);
        let total: Amount = steps.iter().map(Step::delta).sum();
        prop_assert_eq!(total, final_cover(&steps));
        for s in &steps {
            prop_assert!(!s.after.is_negative());
            prop_assert!(s.after >= s.shipments);
            prop_assert!(s.after >= s.payments);
            // A netting is never a first event (п. 187.1 «а», 198.2 ПКУ).
            if s.group.events.iter().all(|e| e.kind == EventKind::Netting) {
                prop_assert!(!s.delta().is_positive());
            }
            let split: Amount = s.delta_by_rate().iter().map(|(_, g, _)| *g).sum();
            prop_assert_eq!(split, s.delta().abs());
        }
    }

    /// Splitting a gross amount into net + VAT for invoice rows keeps the VAT within one
    /// kopeck of `net × 20%`, so recalculation of generated rows never changes them.
    #[test]
    fn generated_split_survives_recalc(cents in 1i64..10_000_000) {
        let gross = Amount::from_scaled(cents);
        let rates = engine::testing::vat_rates_on(date("2026-03-01"));
        let vat = crate::model::rates::vat_in_gross(&rates, gross, "20");
        let net = gross - vat;
        let recomputed = crate::model::rates::vat_on(&rates, net, "20");
        prop_assert!((recomputed - vat).abs() <= Amount::from_scaled(1));
    }
}
