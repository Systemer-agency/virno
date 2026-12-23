//! Renders a calculation as one line for the accountant: the formula with numbers written the
//! Ukrainian way, the result, then the texts of the reasons: «(4 500,00 − 1 664,00) × 18 % =
//! 510,48; пільгу не застосовано: …». A note on a document row (the column «Розрахунок», the field
//! `calculation`) is this line built from the trace of its value, so the note and the explanation
//! say the same.
//!
//! The rounding to the kopeck is not shown (the result is already in kopecks), and a nested trace
//! or the sum of a column appears as its value. An intermediate amount that is not rounded
//! (`MONEY_EXACT`: the daily average, an hourly rate) is shown with the digits its product needs to
//! agree with the rounded result ([`kernel::format_amount_exact_ua`]): a whole number of kopecks to
//! the kopeck, any other value cut to six decimals and marked «…». For example, «657,534246… × 14
//! дн. × 100 % / 100 = 9 205,48», not «657,53 × 14 дн. …», whose product is 9 205,42. An amount in
//! a foreign currency carries its currency code, and an exchange rate is a plain number. In a line
//! with such an amount, hryvnia amounts say «грн»: «100,00 USD × 41,25 = 4 125,00 грн» (a line with
//! hryvnias only omits it). The canonical formula by operand codes is
//! [`kernel::trace::Trace::formula_text`].

use kernel::trace::{Node, NodeKind, Op, Reason, Trace, Unit, Value};
use kernel::{Amount, Decimal};

use super::rules::CalcRule;

/// How many decimals a number other than an amount (a share of time `11 / 42`, a coefficient) shows
/// before «…», by the rule for unrounded amounts ([`kernel::format_amount_exact_ua`], «частка часу
/// 0,2619047619047619047619047619»).
const EXACT_DIGITS: u32 = 6;

/// `1234.5` → `1 234,5`: thousands separated by spaces, a decimal comma, no trailing zeros.
/// Decimals beyond [`EXACT_DIGITS`] are cut (not rounded) and marked «…»: `0,261904…`.
fn number_ua(d: Decimal) -> String {
    let n = d.normalize();
    if n.scale() > EXACT_DIGITS {
        let cut = n.round_dp_with_strategy(EXACT_DIGITS, rust_decimal::RoundingStrategy::ToZero);
        return format!("{}…", number_ua(cut));
    }
    let s = n.to_string();
    let (sign, digits) = match s.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", s.as_str()),
    };
    // saturate: a number without a fraction has none
    let (int, frac) = digits.split_once('.').unwrap_or((digits, ""));
    let mut grouped = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            grouped.push(' ');
        }
        grouped.push(c);
    }
    if frac.is_empty() {
        format!("{sign}{grouped}")
    } else {
        format!("{sign}{grouped},{frac}")
    }
}

/// A value as the accountant reads it: `510,48`, `657,534246…` (`MONEY_EXACT`), `18 %`, `15 дн.`,
/// `31.03.2026`, `03.2026`. A foreign currency amount carries its code (`100,00 USD`), and an
/// exchange rate is a plain number (`41,25`).
pub fn value_text(v: &Value) -> String {
    value_text_in(v, false)
}

/// [`value_text`]; with `uah`, a hryvnia amount says «грн» (for a line that has a foreign currency
/// amount, [`line`]).
fn value_text_in(v: &Value, uah: bool) -> String {
    let Some(d) = v.decimal() else {
        return v.to_string();
    };
    let money = |text: String| match v.currency() {
        Some(c) => format!("{text} {c}"),
        None if uah => format!("{text} грн"),
        None => text,
    };
    match v.unit() {
        Unit::Money => money(kernel::format_amount_ua(Amount::new(d))),
        Unit::MoneyExact => money(kernel::format_amount_exact_ua(d)),
        // Hryvnias per one unit of the currency: just the number, since the currency is shown next
        // to the amount.
        Unit::FxRate => number_ua(d),
        Unit::Rate => format!("{} %", number_ua(d * Decimal::from(100))),
        Unit::Percent => format!("{} %", number_ua(d)),
        Unit::Days => format!("{} дн.", number_ua(d)),
        Unit::Hours => format!("{} год.", number_ua(d)),
        Unit::Months => format!("{} міс.", number_ua(d)),
        Unit::Date => v
            .as_date()
            .map_or_else(|| number_ua(d), kernel::format_date_ua),
        Unit::Period => v.as_period().map_or_else(
            || number_ua(d),
            |p| format!("{:02}.{}", p.month(), p.year()),
        ),
        Unit::Qty | Unit::Count | Unit::Coef | Unit::Text => number_ua(d),
    }
}

/// The precedence of an operation in infix form (higher binds tighter).
fn priority(node: &Node) -> u8 {
    match node.kind() {
        NodeKind::Op { op, args } => match op {
            Op::Add | Op::Sub => 1,
            Op::Mul | Op::Div => 2,
            // saturate: a rounding without an argument binds tightest
            Op::Round { .. } => args.first().map_or(9, |a| priority(a)),
            Op::Min | Op::Max | Op::Neg | Op::Sum | Op::Allocate { .. } => 9,
        },
        NodeKind::Operand { .. } | NodeKind::SumOf { .. } | NodeKind::Child { .. } => 9,
    }
}

/// Whether any value in the formula of `trace`, or its result, is in a foreign currency.
fn has_currency(trace: &Trace) -> bool {
    let mut found = trace.result().currency().is_some();
    trace
        .formula()
        .walk(&mut |n| found |= n.value().currency().is_some());
    found
}

/// Writes the formula with numbers written the Ukrainian way; with `uah`, hryvnia amounts say «грн»
/// ([`value_text_in`]).
fn infix(node: &Node, out: &mut String, uah: bool) {
    let NodeKind::Op { op, args } = node.kind() else {
        out.push_str(&value_text_in(&node.value(), uah));
        return;
    };
    let list = |name: &str, out: &mut String| {
        out.push_str(name);
        out.push('(');
        for (i, a) in args.iter().enumerate() {
            if i > 0 {
                out.push_str("; ");
            }
            infix(a, out, uah);
        }
        out.push(')');
    };
    let binary = |sign: &str, out: &mut String| {
        let mine = priority(node);
        for (i, a) in args.iter().enumerate() {
            if i > 0 {
                out.push_str(sign);
            }
            // A left operand of the same precedence needs no brackets.
            let bracket = priority(a) < mine || (i > 0 && priority(a) == mine);
            if bracket {
                out.push('(');
            }
            infix(a, out, uah);
            if bracket {
                out.push(')');
            }
        }
    };
    match op {
        Op::Round { .. } => match args.first() {
            Some(a) => infix(a, out, uah),
            None => out.push_str(&value_text_in(&node.value(), uah)),
        },
        Op::Neg => {
            out.push('−');
            match args.first() {
                Some(a) if priority(a) < 9 => {
                    out.push('(');
                    infix(a, out, uah);
                    out.push(')');
                }
                Some(a) => infix(a, out, uah),
                None => {}
            }
        }
        Op::Add => binary(" + ", out),
        Op::Sub => binary(" − ", out),
        Op::Mul => binary(" × ", out),
        Op::Div => binary(" / ", out),
        Op::Min => list("менше з ", out),
        Op::Max => list("більше з ", out),
        Op::Sum => list("сума ", out),
        Op::Allocate { .. } => out.push_str(&value_text_in(&node.value(), uah)),
    }
}

/// The text of a reason: the template of the rule with its parameters (`{income}`), or the
/// code when the rule does not declare the reason.
pub fn reason_text(reason: &Reason, rule: Option<&CalcRule>) -> String {
    let Some(def) = rule.and_then(|r| r.reason_def(reason.code())) else {
        return reason.code().to_string();
    };
    let mut text = def.label.clone();
    for (name, value) in reason.params() {
        text = text.replace(&format!("{{{name}}}"), &value_text(value));
    }
    text
}

/// The calculation in one line: `«formula» = «result»` (only the result when the formula is a
/// single value), then the texts of the reasons, by «; ».
pub fn line(trace: &Trace, rule: Option<&CalcRule>) -> String {
    let uah = has_currency(trace);
    let result = value_text_in(&trace.result(), uah);
    let mut formula = String::new();
    infix(trace.formula(), &mut formula, uah);
    let mut out = if formula == result {
        result
    } else {
        format!("{formula} = {result}")
    };
    for r in trace.reasons() {
        out.push_str("; ");
        out.push_str(&reason_text(r, rule));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::explain::rules::Tone;
    use kernel::trace::{Calc, Source};

    fn money(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn the_pdfo_of_the_design_in_one_line() {
        // Example 1: (4 500,00 − 1 664,00) × 18 % = 510,48.
        let mut c = Calc::on();
        let income = c.amount("income", money("4500"), Source::Input);
        let mut n = c.nested();
        let benefit = n.amount("benefit", money("1664"), Source::Input);
        let psp_trace = n.finish("payroll.psp", &benefit);
        let psp = c.child("psp", psp_trace, &benefit);
        let rate = c.rate("rate", Decimal::new(18, 2), Source::Input);
        let base = c.sub(&income, &psp);
        let tax = c.mul(&base, &rate);
        let tax = c.money(&tax);
        let trace = c.finish("payroll.pdfo", &tax).unwrap();
        assert_eq!(line(&trace, None), "(4 500,00 − 1 664,00) × 18 % = 510,48");
    }

    #[test]
    fn reasons_follow_the_formula_with_their_templates() {
        let rule = CalcRule::new("payroll.pdfo", "ПДФО").reason(
            "PSP_INCOME_OVER_LIMIT",
            Tone::Info,
            "пільгу не застосовано: дохід {income} перевищує {limit}",
        );
        let mut c = Calc::on();
        let income = c.amount("income", money("20000"), Source::Input);
        let rate = c.rate("rate", Decimal::new(18, 2), Source::Input);
        c.note(
            Reason::new("PSP_INCOME_OVER_LIMIT")
                .param("income", Value::money(money("20000")))
                .param("limit", Value::money(money("4660"))),
        );
        c.note("NOT_DECLARED");
        let tax = c.mul(&income, &rate);
        let tax = c.money(&tax);
        let trace = c.finish("payroll.pdfo", &tax).unwrap();
        assert_eq!(
            line(&trace, Some(&rule)),
            "20 000,00 × 18 % = 3 600,00; пільгу не застосовано: дохід 20 000,00 перевищує 4 660,00; NOT_DECLARED"
        );
    }

    /// A foreign currency amount carries its code, the rate is a plain number, and hryvnia amounts
    /// in a line with a currency say «грн».
    #[test]
    fn a_conversion_reads_with_the_currency() {
        use kernel::{CurAmount, Currency, FxRate};
        let mut c = Calc::on();
        let amount = c.cur_amount(
            "amount",
            CurAmount::new(money("100"), Currency::USD),
            Source::Input,
        );
        let rate = FxRate::entered(Currency::USD, "41.2500".parse().unwrap()).unwrap();
        let rate = c.fx_rate("rate", rate, Source::Input);
        let uah = c.to_uah(&amount, &rate);
        let trace = c.finish("cash.amount_uah", &uah).unwrap();
        assert_eq!(line(&trace, None), "100,00 USD × 41,25 = 4 125,00 грн");
        assert_eq!(
            value_text(&Value::cur_money(CurAmount::new(
                money("1200"),
                Currency::EUR
            ))),
            "1 200,00 EUR"
        );
    }

    /// A share or a coefficient that is not a whole number of millionths is shown with six decimals
    /// and «…», as an unrounded amount, not with 28 digits.
    #[test]
    fn a_long_share_is_cut_at_six_decimals() {
        let share = Decimal::from(11) / Decimal::from(42);
        assert_eq!(value_text(&Value::coef(share)), "0,261904…");
        assert_eq!(value_text(&Value::coef(Decimal::new(5, 1))), "0,5");
        assert_eq!(value_text(&Value::days(12)), "12 дн.");
        assert_eq!(
            value_text(&Value::rate(Decimal::from(1) / Decimal::from(3))),
            "33,333333… %"
        );
    }

    /// An unrounded daily average is shown with six decimals, so that its product with the days
    /// agrees with the result; a whole number of kopecks is shown to the kopeck.
    #[test]
    fn an_unrounded_average_shows_the_digits_its_product_needs() {
        let mut c = Calc::on();
        let earnings = c.amount("earnings", money("240000"), Source::Input);
        let days = c.days("days", 365, Source::Input);
        let daily = c.div(&earnings, &days).unwrap();
        assert_eq!(
            c.finish("t.avg", &daily).unwrap().result().unit(),
            Unit::MoneyExact
        );
        let mut c = Calc::on();
        let avg = c.operand(
            "average",
            Decimal::from(240000) / Decimal::from(365),
            Unit::MoneyExact,
            Source::Input,
        );
        let d = c.days("days", 14, Source::Input);
        let pay = c.mul(&avg, &d);
        let pay = c.money(&pay);
        let trace = c.finish("t.vacation", &pay).unwrap();
        assert_eq!(line(&trace, None), "657,534246… × 14 дн. = 9 205,48");
        // 657,53 × 14 = 9 205,42: kopecks alone would not agree with the result
        let mut c = Calc::on();
        let avg = c.operand(
            "average",
            Decimal::new(65753, 2),
            Unit::MoneyExact,
            Source::Input,
        );
        let d = c.days("days", 14, Source::Input);
        let pay = c.mul(&avg, &d);
        let pay = c.money(&pay);
        let trace = c.finish("t.vacation", &pay).unwrap();
        assert_eq!(line(&trace, None), "657,53 × 14 дн. = 9 205,42");
        assert_eq!(
            value_text(&Value::money_exact(
                Decimal::from(44000) / Decimal::from(43)
            )),
            "1 023,255813…"
        );
    }

    #[test]
    fn brackets_minimums_and_single_values() {
        let mut c = Calc::on();
        let a = c.amount("a", money("10"), Source::Input);
        let b = c.amount("b", money("4"), Source::Input);
        let d = c.days("d", 2, Source::Input);
        let s = c.sub(&a, &b);
        let s2 = c.sub(&a, &s);
        let m = c.min(&s2, &b);
        let q = c.div(&m, &d).unwrap();
        let q = c.money(&q);
        let trace = c.finish("t.x", &q).unwrap();
        assert_eq!(
            line(&trace, None),
            "менше з (10,00 − (10,00 − 4,00); 4,00) / 2 дн. = 2,00"
        );
        let mut c = Calc::on();
        let d = c.days("d", 22, Source::Input);
        assert_eq!(line(&c.finish("t.d", &d).unwrap(), None), "22 дн.");
        assert_eq!(number_ua(Decimal::new(-12345678, 3)), "-12 345,678");
        assert_eq!(value_text(&Value::percent(Decimal::from(70))), "70 %");
        assert_eq!(
            value_text(&Value::period(kernel::Period::new(2026, 3).unwrap())),
            "03.2026"
        );
    }
}
