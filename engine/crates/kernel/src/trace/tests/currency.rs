//! Amounts in a currency and exchange rates («100,00 USD × 41,25 = 4 125,00»): the value's unit
//! knows the currency, the arithmetic carries it, the JSON adds `currency` and leaves a hryvnia
//! trace unchanged, and the check of a stored trace verifies it.

use pretty_assertions::assert_eq;
use proptest::prelude::*;
use serde_json::json;

use super::super::{Calc, Source, Trace, TraceError, Unit, Value};
use super::{a, d, json_of, run};
use crate::{Amount, CurAmount, Currency, Decimal, FxRate, Rate};

fn usd(s: &str) -> CurAmount {
    CurAmount::new(a(s), Currency::USD)
}

fn rate(s: &str) -> FxRate {
    FxRate::entered(Currency::USD, s.parse::<Rate>().unwrap()).unwrap()
}

/// 100 USD at 41,25 in hryvnias: the formula of `FxRate::convert` gives the same number.
#[test]
fn an_amount_in_a_currency_times_its_rate_is_hryvnias() {
    let (v, trace) = run("test.amount_uah", |c| {
        let amount = c.cur_amount("amount", usd("100.00"), || Source::field("amount"));
        let r = c.fx_rate("rate", rate("41.2500"), || Source::field("rate"));
        c.to_uah(&amount, &r)
    });
    assert_eq!(v.cur_amount(), CurAmount::uah(a("4125.00")));
    assert_eq!(v.amount(), rate("41.2500").convert(usd("100.00")).unwrap());
    assert_eq!(v.currency(), None);
    assert_eq!(v.unit(), Unit::Money);
    assert_eq!(trace.formula_text(), "round2(amount × rate)");
    assert_eq!(
        json_of(&trace)["formula"],
        json!({"op": "ROUND", "scale": 2, "value": {"unit": "MONEY", "value": "4125.00"}, "args": [
            {"op": "MUL", "value": {"unit": "MONEY_EXACT", "value": "4125.0000"}, "args": [
                {"operand": "amount", "value": {"unit": "MONEY", "value": "100.00", "currency": "USD"},
                 "source": {"kind": "FIELD", "path": "amount"}},
                {"operand": "rate", "value": {"unit": "FX_RATE", "value": "41.25", "currency": "USD"},
                 "source": {"kind": "FIELD", "path": "rate"}}]}]})
    );
    let operands = trace.operands();
    assert_eq!(operands[0].value().currency(), Some(Currency::USD));
    assert_eq!(operands[1].value(), Value::fx_rate(rate("41.2500")));
}

/// An amount times a number, a sum and a rounding stay in the currency; the VAT inside 1 200 USD
/// is 200,00 USD (`kernel::vat_from_gross` of the amount in its currency).
#[test]
fn arithmetic_keeps_the_currency() {
    let (v, trace) = run("test.vat_cur", |c| {
        let gross = c.cur_amount("gross", usd("1200.00"), Source::Input);
        let fee = c.cur_amount("fee", usd("0.00"), Source::Input);
        let total = c.add(&gross, &fee);
        let six = c.constant("six", d("6"), Unit::Coef);
        let vat = c.div(&total, &six).unwrap();
        c.money(&vat)
    });
    assert_eq!(v.cur_amount(), usd("200.00"));
    assert_eq!(
        json_of(&trace)["result"],
        json!({"unit": "MONEY", "value": "200.00", "currency": "USD"})
    );
}

/// Hryvnias over the rate are the amount in the currency; hryvnias over an amount in a currency
/// are the rate of that currency (an average rate).
#[test]
fn a_quotient_gives_the_amount_or_the_rate_of_the_currency() {
    let (v, _) = run("test.back", |c| {
        let uah = c.amount("uah", a("4125.00"), Source::Input);
        let r = c.fx_rate("rate", rate("41.25"), Source::Input);
        let cur = c.div(&uah, &r).unwrap();
        c.money(&cur)
    });
    assert_eq!(v.cur_amount(), usd("100.00"));

    let (v, _) = run("test.average_rate", |c| {
        let uah = c.amount("uah", a("4125.00"), Source::Input);
        let cur = c.cur_amount("cur", usd("100.00"), Source::Input);
        c.div(&uah, &cur).unwrap()
    });
    assert_eq!(v.unit(), Unit::FxRate);
    assert_eq!(v.currency(), Some(Currency::USD));
    assert_eq!(v.decimal(), d("41.25"));
}

/// The hryvnia does not count as a currency: a `CurAmount` in hryvnias gives the same node and JSON
/// as an `Amount`, and the hryvnia rate is the number 1.
#[test]
fn hryvnias_are_written_as_before() {
    let (_, with_cur) = run("test.uah", |c| {
        c.cur_amount("amount", CurAmount::uah(a("10.00")), Source::Input)
    });
    let (_, plain) = run("test.uah", |c| {
        c.amount("amount", a("10.00"), Source::Input)
    });
    assert_eq!(with_cur.to_json(), plain.to_json());
    assert!(!with_cur.to_json().contains("currency"));
    assert_eq!(Value::fx_rate(FxRate::uah()), Value::coef(d("1")));
}

/// A stored trace whose currency does not follow from its arguments is reported, just like a
/// tampered number. A currency on a unit that cannot carry one, `UAH` written as a currency, a
/// lower-case code and a rate without a currency are not read.
#[test]
fn the_currency_of_a_stored_trace_is_checked() {
    let mut c = Calc::on();
    let amount = c.cur_amount("amount", usd("100.00"), Source::Input);
    let r = c.fx_rate("rate", rate("41.25"), Source::Input);
    let uah = c.to_uah(&amount, &r);
    let trace = c.finish("test.amount_uah", &uah).unwrap();
    let json = trace.to_json();

    // Claim that the hryvnia product is in dollars.
    let tampered = json.replacen(
        r#""unit":"MONEY_EXACT","value":"4125.0000""#,
        r#""unit":"MONEY_EXACT","value":"4125.0000","currency":"USD""#,
        1,
    );
    assert_ne!(tampered, json);
    let back = Trace::from_json(&tampered).unwrap();
    assert!(
        matches!(back.verify(), Err(TraceError::Mismatch { ref stated, .. }) if stated == "4125.0000 USD"),
        "{:?}",
        back.verify()
    );

    for (from, to) in [
        (r#""currency":"USD""#, r#""currency":"UAH""#),
        (r#""currency":"USD""#, r#""currency":"usd""#),
        (
            r#""unit":"FX_RATE","value":"41.25","currency":"USD""#,
            r#""unit":"FX_RATE","value":"41.25""#,
        ),
        (
            r#""unit":"FX_RATE","value":"41.25","currency":"USD""#,
            r#""unit":"COEF","value":"41.25","currency":"USD""#,
        ),
    ] {
        let broken = json.replacen(from, to, 1);
        assert_ne!(broken, json, "{from}");
        assert!(Trace::from_json(&broken).is_err(), "{to}: {broken}");
    }
    assert!(Value::parse_in(Unit::Days, "1", Some(Currency::USD)).is_err());
    assert_eq!(
        Value::parse_in(Unit::Money, "100.00", Some(Currency::USD)),
        Ok(Value::cur_money(usd("100.00")))
    );
}

/// Amounts of different currencies are not added: a debug build stops on the mistake.
#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "different currencies")]
fn amounts_of_different_currencies_are_not_added() {
    let mut c = Calc::off();
    let x = c.cur_amount("x", usd("1.00"), Source::Input);
    let y = c.cur_amount("y", CurAmount::new(a("1.00"), Currency::EUR), Source::Input);
    let _ = c.add(&x, &y);
}

/// Dollars at the rate of the euro are not hryvnias: a debug build stops on the mistake.
#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "rate of another currency")]
fn an_amount_is_not_converted_at_the_rate_of_another_currency() {
    let mut c = Calc::off();
    let x = c.cur_amount("x", usd("1.00"), Source::Input);
    let eur = FxRate::entered(Currency::EUR, "44.10".parse::<Rate>().unwrap()).unwrap();
    let r = c.fx_rate("rate", eur, Source::Input);
    let _ = c.mul(&x, &r);
}

proptest! {
    /// For any amount in a currency at any rate, the formula gives the same hryvnias as
    /// `FxRate::convert`, and dividing them back by the rate gives the amount of
    /// `FxRate::to_currency`.
    #[test]
    fn the_formula_is_the_conversion_of_the_kernel(
        cents in -10_000_000_000i64..10_000_000_000,
        rate_units in 1i64..10_000_000,
        rate_scale in 0u32..=6,
    ) {
        let cur = CurAmount::new(Amount::new(Decimal::new(cents, 2)), Currency::USD);
        let r = FxRate::entered(Currency::USD, Rate::new(Decimal::new(rate_units, rate_scale))).unwrap();
        let (uah, _) = run("test.convert", |c| {
            let amount = c.cur_amount("amount", cur, Source::Input);
            let rate = c.fx_rate("rate", r, Source::Input);
            c.to_uah(&amount, &rate)
        });
        prop_assert_eq!(uah.amount(), r.convert(cur).unwrap());
        let (back, _) = run("test.back", |c| {
            let uah = c.amount("uah", uah.amount(), Source::Input);
            let rate = c.fx_rate("rate", r, Source::Input);
            let cur = c.div(&uah, &rate).unwrap();
            c.money(&cur)
        });
        prop_assert_eq!(back.cur_amount(), r.to_currency(uah.amount()));
    }
}
