//! Properties of the builder on random input: the tree evaluates to the builder's value, turning
//! recording off gives the same numbers, the numbers match the plain `Decimal` expressions the
//! engine uses today, and the JSON loses nothing.

use chrono::Datelike;
use proptest::prelude::*;
use rust_decimal::Decimal;

use super::super::{Calc, Reason, Rounding, Source, Trace, TraceTable, Unit, Val, Value};
use super::{date, period};
use crate::{Amount, Qty, Rate};

/// A random calculation.
#[derive(Debug, Clone)]
pub(crate) enum Expr {
    Leaf(i64, u32, Unit),
    /// A date, as days after 01.01.2026.
    Day(i32),
    /// A month, as months after January 2026.
    Month(i32),
    Add(Box<Expr>, Box<Expr>),
    Sub(Box<Expr>, Box<Expr>),
    SubNonzero(Box<Expr>, Box<Expr>),
    Mul(Box<Expr>, Box<Expr>),
    Div(Box<Expr>, Box<Expr>),
    Min(Box<Expr>, Box<Expr>),
    Max(Box<Expr>, Box<Expr>),
    Neg(Box<Expr>),
    Round(Box<Expr>, u32, Rounding),
    Money(Box<Expr>),
    Sum(Vec<Expr>),
    MinAll(Vec<Expr>),
    MaxAll(Vec<Expr>),
    /// Share number `index` of the total split by the weights, in kopecks (`false`) or thousandths.
    Allocate(Box<Expr>, Vec<Expr>, usize, bool),
    AsUnit(Box<Expr>, Unit),
    Because(Box<Expr>),
    /// A nested trace.
    Child(Box<Expr>),
    /// The sum of a table column, given the kopecks of its rows.
    ColumnSum(Vec<i64>),
}

fn leaf() -> impl Strategy<Value = Expr> {
    let unit = proptest::sample::select(Unit::ALL.to_vec());
    prop_oneof![
        8 => (-100_000i64..=100_000, 0u32..=4, unit.clone()).prop_map(|(m, s, u)| Expr::Leaf(m, s, u)),
        1 => (0u32..=4, unit).prop_map(|(s, u)| Expr::Leaf(0, s, u)),
        1 => (-400i32..=400).prop_map(Expr::Day),
        1 => (-30i32..=30).prop_map(Expr::Month),
        1 => proptest::collection::vec(-1_000_000i64..=1_000_000, 0..5).prop_map(Expr::ColumnSum),
    ]
}

pub(crate) fn expr() -> impl Strategy<Value = Expr> {
    let rounding = proptest::sample::select(Rounding::ALL.to_vec());
    let unit = proptest::sample::select(Unit::ALL.to_vec());
    leaf().prop_recursive(8, 256, 2, move |inner| {
        let two = (inner.clone(), inner.clone()).prop_map(|(a, b)| (Box::new(a), Box::new(b)));
        let one = inner.clone().prop_map(Box::new);
        let many = proptest::collection::vec(inner.clone(), 0..4);
        let some = proptest::collection::vec(inner.clone(), 1..4);
        prop_oneof![
            two.clone().prop_map(|(a, b)| Expr::Add(a, b)),
            two.clone().prop_map(|(a, b)| Expr::Sub(a, b)),
            two.clone().prop_map(|(a, b)| Expr::SubNonzero(a, b)),
            two.clone().prop_map(|(a, b)| Expr::Mul(a, b)),
            two.clone().prop_map(|(a, b)| Expr::Div(a, b)),
            two.clone().prop_map(|(a, b)| Expr::Min(a, b)),
            two.prop_map(|(a, b)| Expr::Max(a, b)),
            one.clone().prop_map(Expr::Neg),
            (one.clone(), 0u32..=6, rounding.clone()).prop_map(|(a, s, m)| Expr::Round(a, s, m)),
            one.clone().prop_map(Expr::Money),
            many.prop_map(Expr::Sum),
            some.clone().prop_map(Expr::MinAll),
            some.clone().prop_map(Expr::MaxAll),
            (one.clone(), some, 0usize..4, any::<bool>())
                .prop_map(|(t, w, i, q)| Expr::Allocate(t, w, i, q)),
            (one.clone(), unit.clone()).prop_map(|(a, u)| Expr::AsUnit(a, u)),
            one.clone().prop_map(Expr::Because),
            one.prop_map(Expr::Child),
        ]
    })
}

fn day(offset: i32) -> crate::Date {
    date(2026, 1, 1) + chrono::Duration::days(i64::from(offset))
}

fn month(offset: i32) -> crate::Period {
    period("2026-01").add_months(offset)
}

/// Why a plain expression has no value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stop {
    /// A zero divisor, weights that add up to zero or the minimum of an empty list: the rule
    /// decides what to do.
    NoValue,
    /// The plain expression panics.
    Overflow,
}

/// The calculation's value in the engine's plain `Decimal` arithmetic, without the builder.
fn plain(e: &Expr) -> Result<Decimal, Stop> {
    use Stop::{NoValue, Overflow};
    let all = |items: &[Expr]| {
        items
            .iter()
            .map(plain)
            .collect::<Result<Vec<Decimal>, Stop>>()
    };
    Ok(match e {
        Expr::Leaf(m, s, _) => Decimal::new(*m, *s),
        Expr::Day(n) => Decimal::from(day(*n).num_days_from_ce()),
        Expr::Month(n) => {
            let p = month(*n);
            Decimal::from(p.year() * 12 + p.month() as i32 - 1)
        }
        Expr::Add(a, b) => plain(a)?.checked_add(plain(b)?).ok_or(Overflow)?,
        Expr::Sub(a, b) => plain(a)?.checked_sub(plain(b)?).ok_or(Overflow)?,
        Expr::SubNonzero(a, b) => {
            let (a, b) = (plain(a)?, plain(b)?);
            if b.is_zero() {
                a
            } else {
                a.checked_sub(b).ok_or(Overflow)?
            }
        }
        Expr::Mul(a, b) => plain(a)?.checked_mul(plain(b)?).ok_or(Overflow)?,
        Expr::Div(a, b) => {
            let (a, b) = (plain(a)?, plain(b)?);
            if b.is_zero() {
                return Err(NoValue);
            }
            a.checked_div(b).ok_or(Overflow)?
        }
        Expr::Min(a, b) => plain(a)?.min(plain(b)?),
        Expr::Max(a, b) => plain(a)?.max(plain(b)?),
        Expr::Neg(a) => -plain(a)?,
        Expr::Round(a, s, mode) => plain(a)?.round_dp_with_strategy(*s, mode.strategy()),
        Expr::Money(a) => Amount::new(plain(a)?).decimal(),
        Expr::Sum(items) => all(items)?
            .into_iter()
            .try_fold(Decimal::ZERO, |sum, v| sum.checked_add(v))
            .ok_or(Overflow)?,
        Expr::MinAll(items) => all(items)?
            .into_iter()
            .reduce(Decimal::min)
            .ok_or(NoValue)?,
        Expr::MaxAll(items) => all(items)?
            .into_iter()
            .reduce(Decimal::max)
            .ok_or(NoValue)?,
        Expr::Allocate(total, weights, index, thousandths) => {
            let (total, weights) = (plain(total)?, all(weights)?);
            let index = *index % weights.len().max(1);
            let stop = |e: crate::KernelError| match e {
                crate::KernelError::ZeroWeights => NoValue,
                _ => Overflow,
            };
            let shares: Vec<Decimal> = if *thousandths {
                let shares = Qty::allocate(Qty::new(total), &weights).map_err(stop)?;
                shares.iter().map(|s| s.decimal()).collect()
            } else {
                let shares = Amount::allocate(Amount::new(total), &weights).map_err(stop)?;
                shares.iter().map(|s| s.decimal()).collect()
            };
            *shares.get(index).ok_or(NoValue)?
        }
        Expr::AsUnit(a, _) | Expr::Because(a) | Expr::Child(a) => plain(a)?,
        Expr::ColumnSum(rows) => rows
            .iter()
            .map(|k| Amount::from_scaled(*k))
            .sum::<Amount>()
            .decimal(),
    })
}

/// The same calculation through the builder.
fn build(c: &mut Calc, e: &Expr) -> Option<Val> {
    let all = |c: &mut Calc, items: &[Expr]| {
        items
            .iter()
            .map(|item| build(c, item))
            .collect::<Option<Vec<Val>>>()
    };
    Some(match e {
        Expr::Leaf(m, s, unit) => c.operand("leaf", Decimal::new(*m, *s), *unit, Source::Input),
        Expr::Day(n) => c.date("day", day(*n), Source::Input),
        Expr::Month(n) => c.period("month", month(*n), Source::Input),
        Expr::Add(a, b) => {
            let (a, b) = (build(c, a)?, build(c, b)?);
            c.add(&a, &b)
        }
        Expr::Sub(a, b) => {
            let (a, b) = (build(c, a)?, build(c, b)?);
            c.sub(&a, &b)
        }
        Expr::SubNonzero(a, b) => {
            let (a, b) = (build(c, a)?, build(c, b)?);
            c.sub_nonzero(&a, &b)
        }
        Expr::Mul(a, b) => {
            let (a, b) = (build(c, a)?, build(c, b)?);
            c.mul(&a, &b)
        }
        Expr::Div(a, b) => {
            let (a, b) = (build(c, a)?, build(c, b)?);
            c.div(&a, &b)?
        }
        Expr::Min(a, b) => {
            let (a, b) = (build(c, a)?, build(c, b)?);
            c.min(&a, &b)
        }
        Expr::Max(a, b) => {
            let (a, b) = (build(c, a)?, build(c, b)?);
            c.max(&a, &b)
        }
        Expr::Neg(a) => {
            let a = build(c, a)?;
            c.neg(&a)
        }
        Expr::Round(a, s, mode) => {
            let a = build(c, a)?;
            c.round_with(&a, *s, *mode)
        }
        Expr::Money(a) => {
            let a = build(c, a)?;
            c.money(&a)
        }
        Expr::Sum(items) => {
            let items = all(c, items)?;
            c.sum(&items)
        }
        Expr::MinAll(items) => {
            let items = all(c, items)?;
            c.min_all(&items)?
        }
        Expr::MaxAll(items) => {
            let items = all(c, items)?;
            c.max_all(&items)?
        }
        Expr::Allocate(total, weights, index, thousandths) => {
            let total = build(c, total)?;
            let weights = all(c, weights)?;
            let scale = if *thousandths {
                Qty::SCALE
            } else {
                Amount::SCALE
            };
            c.allocate_scaled(&total, &weights, scale)
                .ok()?
                .get(*index % weights.len().max(1))?
                .clone()
        }
        Expr::AsUnit(a, unit) => {
            let a = build(c, a)?;
            c.as_unit(a, *unit)
        }
        Expr::Because(a) => {
            let a = build(c, a)?;
            let reason = Reason::new("WHY").param("value", &a);
            c.because(a, reason)
        }
        Expr::Child(a) => {
            let mut nested = c.nested();
            let a = build(&mut nested, a)?;
            let trace = nested.finish("test.nested", &a);
            c.child("nested", trace, a)
        }
        Expr::ColumnSum(rows) => {
            let total: Amount = rows.iter().map(|k| Amount::from_scaled(*k)).sum();
            let table = c.table(|| {
                let mut table = TraceTable::new("rows").column("amount", Unit::Money);
                for k in rows {
                    table.push_row([Amount::from_scaled(*k).into()]);
                }
                table
            });
            c.column_sum(&table, "amount", total)?
        }
    })
}

/// The trace of a random calculation, or `None` if it has no value.
#[cfg(feature = "schema")]
pub(crate) fn random_trace(e: &Expr) -> Option<Trace> {
    plain(e).ok()?;
    let mut c = Calc::on();
    let v = build(&mut c, e)?;
    c.finish("test.random", &v)
}

/// The random calculations are not trivial: every operation, node kind and unit occurs among a
/// thousand of them, and most have a value.
#[test]
fn the_random_calculations_cover_the_builder() {
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;

    let mut runner = TestRunner::deterministic();
    let strategy = expr();
    let (mut with_value, mut largest, mut deepest) = (0, 0, 0);
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..1000 {
        let e = strategy.new_tree(&mut runner).unwrap().current();
        let Ok(expected) = plain(&e) else { continue };
        with_value += 1;
        let mut c = Calc::on();
        let v = build(&mut c, &e).unwrap();
        assert_eq!(v.decimal(), expected);
        let trace = c.finish("test.random", &v).unwrap();
        let mut visit = |trace: &Trace| {
            trace.formula().walk(&mut |node| {
                seen.insert(node.unit().code());
                seen.insert(match node.kind() {
                    super::super::NodeKind::Op { op, .. } => op.code(),
                    super::super::NodeKind::Operand { .. } => "operand",
                    super::super::NodeKind::SumOf { .. } => "sumOf",
                    super::super::NodeKind::Child { .. } => "child",
                });
                if node.reason().is_some() {
                    seen.insert("reason");
                }
            });
        };
        visit(&trace);
        for child in trace.children() {
            visit(child.trace());
        }
        largest = largest.max(trace.stats().nodes);
        deepest = deepest.max(trace.formula().depth());
    }
    let mut expected: Vec<&str> = super::super::Op::CODES.to_vec();
    expected.extend(["operand", "sumOf", "child", "reason"]);
    // Every numeric unit: a node never has the unit `TEXT`; `FX_RATE` always has a currency, and
    // the random trees are in hryvnias (`currency.rs` covers amounts in a currency).
    expected.extend(
        Unit::ALL
            .iter()
            .filter(|u| u.is_numeric() && **u != Unit::FxRate)
            .map(|u| u.code()),
    );
    let missing: Vec<&str> = expected
        .into_iter()
        .filter(|code| !seen.contains(code))
        .collect();
    assert!(missing.is_empty(), "never generated: {missing:?}");
    assert!(with_value >= 800, "only {with_value} of 1000 have a value");
    assert!(
        largest >= 40 && deepest >= 7,
        "nodes {largest}, depth {deepest}"
    );
}

fn decimal() -> impl Strategy<Value = Decimal> {
    (any::<i64>(), 0u32..=12).prop_map(|(m, s)| Decimal::new(m, s))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    /// The core property of the builder: for a random tree, the number equals that of the plain
    /// expression, the tree evaluates to it digit for digit, recording off gives the same number
    /// and unit, and the JSON reads back equal with the same bytes. Where the plain expression has
    /// no value (a zero divisor, weights that add up to zero), the builder has none either, with
    /// recording on or off.
    #[test]
    fn a_random_tree_evaluates_to_the_value_the_builder_gave(e in expr()) {
        let expected = match plain(&e) {
            Ok(expected) => expected,
            Err(Stop::NoValue) => {
                prop_assert!(build(&mut Calc::on(), &e).is_none());
                prop_assert!(build(&mut Calc::off(), &e).is_none());
                return Ok(());
            }
            // The plain expression panics, and so does the builder.
            Err(Stop::Overflow) => return Ok(()),
        };

        let mut on = Calc::on();
        let v = build(&mut on, &e).expect("the plain expression has a value");
        prop_assert_eq!(v.decimal(), expected, "the builder and the plain expression differ");
        let trace = on.finish("test.random", &v).expect("the recording is on");
        prop_assert_eq!(trace.eval().map(|x| x.to_string()), Ok(v.decimal().to_string()));
        prop_assert_eq!(trace.verify(), Ok(()));
        prop_assert_eq!(trace.result(), v.value());
        prop_assert!(trace.formula().depth() <= super::super::MAX_FORMULA_DEPTH);

        let mut off = Calc::off();
        let w = build(&mut off, &e).expect("the plain expression has a value");
        prop_assert_eq!(w.decimal().to_string(), v.decimal().to_string(), "on and off differ");
        prop_assert_eq!(w.unit(), v.unit());
        prop_assert!(w.node.is_none());
        prop_assert!(off.reasons.is_empty() && off.tables.is_empty() && off.children.is_empty());
        prop_assert!(off.finish("test.random", &w).is_none());

        let json = trace.to_json();
        let back = Trace::from_json(&json);
        prop_assert_eq!(back.as_ref(), Ok(&trace));
        let back = back.unwrap();
        prop_assert_eq!(back.to_json(), json);
        prop_assert_eq!(back.eval().map(|x| x.to_string()), Ok(v.decimal().to_string()));
        prop_assert_eq!(back.verify(), Ok(()));
        prop_assert_eq!(back.formula_text(), trace.formula_text());
        prop_assert_eq!(back.stats(), trace.stats());
    }

    /// Where the plain expression has no value the builder has none either and does not panic
    /// (overflows aside: there the plain expression panics too).
    #[test]
    fn a_calculation_without_a_value_gives_none(a in -1000i64..1000, zero_scale in 0u32..4) {
        for mut c in [Calc::on(), Calc::off()] {
            let x = c.operand("x", Decimal::from(a), Unit::Coef, Source::Input);
            let zero = c.operand("zero", Decimal::new(0, zero_scale), Unit::Coef, Source::Input);
            prop_assert!(c.div(&x, &zero).is_none());
            prop_assert!(c.allocate(&x, std::slice::from_ref(&zero)).is_err());
            prop_assert!(c.min_all(&[]).is_none());
            prop_assert_eq!(c.sub_nonzero(&x, &zero).decimal(), x.decimal());
        }
    }

    /// `allocate` matches `Amount::allocate` and `Qty::allocate`: the same shares and the same
    /// errors.
    #[test]
    fn allocation_is_the_allocation_of_the_kernel(
        total in -10_000_000i64..10_000_000,
        weights in proptest::collection::vec(-1_000i64..1_000_000, 0..12),
    ) {
        let w: Vec<Decimal> = weights.iter().map(|x| Decimal::from(*x)).collect();
        for mut c in [Calc::on(), Calc::off()] {
            let vals: Vec<Val> = w.iter().map(|x| c.coef("weight", *x, Source::Input)).collect();

            let amount = Amount::from_scaled(total);
            let t = c.amount("total", amount, Source::Input);
            let shares = c.allocate(&t, &vals).map(|s| s.iter().map(Val::amount).collect::<Vec<_>>());
            prop_assert_eq!(&shares, &Amount::allocate(amount, &w));
            if let Ok(shares) = &shares {
                prop_assert_eq!(shares.iter().sum::<Amount>(), if w.is_empty() { Amount::ZERO } else { amount });
            }

            let qty = Qty::from_scaled(total);
            let t = c.qty("total", qty, Source::Input);
            let shares = c
                .allocate_scaled(&t, &vals, Qty::SCALE)
                .map(|s| s.iter().map(|v| Qty::new(v.decimal())).collect::<Vec<_>>());
            prop_assert_eq!(shares, Qty::allocate(qty, &w));

            // Each share of an allocation evaluates on its own.
            if let Ok(shares) = c.allocate(&t, &vals) {
                for share in &shares {
                    let trace = Calc::on().finish("test.share", share);
                    if c.is_on() {
                        let trace = trace.unwrap();
                        prop_assert_eq!(trace.eval(), Ok(share.decimal()));
                        prop_assert_eq!(trace.verify(), Ok(()));
                    }
                }
            }
        }
    }

    /// Rounding is the rounding of the fixed-scale values of the kernel, to the digit.
    #[test]
    fn rounding_is_the_rounding_of_the_kernel(x in decimal()) {
        let mut c = Calc::off();
        let v = c.operand("x", x, Unit::Coef, Source::Input);
        prop_assert_eq!(c.money(&v).decimal().to_string(), Amount::new(x).decimal().to_string());
        prop_assert_eq!(c.money(&v).amount(), Amount::new(x));
        prop_assert_eq!(c.round(&v, Qty::SCALE).decimal().to_string(), Qty::new(x).decimal().to_string());
        prop_assert_eq!(c.round(&v, Rate::SCALE).decimal().to_string(), Rate::new(x).decimal().to_string());
        for mode in Rounding::ALL {
            for scale in [0, 1, 2, 5] {
                let rounded = c.round_with(&v, scale, mode).decimal();
                prop_assert_eq!(rounded, x.round_dp_with_strategy(scale, mode.strategy()));
                prop_assert_eq!(rounded.scale(), scale);
            }
        }
    }

    /// The payroll rules written with the builder give the same numbers as their plain expressions
    /// (`mod-payroll`, `payroll/domain/rules/`), with the operations in the same order.
    #[test]
    fn payroll_formulas_give_the_numbers_of_their_plain_expressions(
        salary in 0i64..100_000_000,
        psp in 0i64..500_000,
        rate in 0i64..=10_000,
        worked in 0u32..=31,
        norm in 1u32..=31,
        percent in 0i64..=100,
        work_rate in 1i64..=200,
    ) {
        let (income, benefit) = (Amount::from_scaled(salary), Amount::from_scaled(psp));
        let rate = Decimal::new(rate, 4);
        let work_rate = Decimal::new(work_rate, 2);
        let percent = Decimal::from(percent);
        for mut c in [Calc::on(), Calc::off()] {
            // pdfo: (income − psp).mul_dec(rate)
            let i = c.amount("income", income, Source::Input);
            let p = c.amount("psp", benefit, Source::Input);
            let r = c.rate("rate", rate, Source::Input);
            let base = c.sub_nonzero(&i, &p);
            let tax = c.mul(&base, &r);
            let tax = c.money(&tax);
            prop_assert_eq!(tax.amount(), (income - benefit).mul_dec(rate));

            // salary_for_days: salary × rate × worked / norm
            let k = c.coef("workRate", work_rate, Source::Input);
            let d = c.days("days", i64::from(worked), Source::Input);
            let n = c.days("normDays", i64::from(norm), Source::Input);
            let by_rate = c.mul(&i, &k);
            let by_days = c.mul(&by_rate, &d);
            let pay = c.div(&by_days, &n).unwrap();
            let pay = c.money(&pay);
            prop_assert_eq!(
                pay.amount(),
                Amount::new(income.decimal() * work_rate * Decimal::from(worked) / Decimal::from(norm))
            );

            // average_pay_exact of an unrounded daily average: daily × days × percent / 100
            let earnings = c.amount("earnings", income, Source::Input);
            let daily = c.div(&earnings, &n).unwrap();
            let pc = c.percent("percent", percent, Source::Input);
            let hundred = c.constant("hundred", Decimal::ONE_HUNDRED, Unit::Coef);
            let by_days = c.mul(&daily, &d);
            let by_percent = c.mul(&by_days, &pc);
            let sick = c.div(&by_percent, &hundred).unwrap();
            let sick = c.money(&sick);
            let plain_daily = income.decimal() / Decimal::from(norm);
            prop_assert_eq!(
                sick.amount(),
                Amount::new(plain_daily * Decimal::from(worked) * percent / Decimal::ONE_HUNDRED)
            );

            // esv_base: the minimum wage for a full month, not above the maximum base
            let min_wage = c.amount("minWage", Amount::from_int(8647), Source::Input);
            let mult = c.coef("maxBaseMult", Decimal::from(20), Source::Input);
            let max_base = c.mul(&min_wage, &mult);
            let max_base = c.money(&max_base);
            let floor = c.max(&i, &min_wage);
            let esv_base = c.min(&floor, &max_base);
            prop_assert_eq!(
                esv_base.amount(),
                income.max_of(Amount::from_int(8647)).min_of(Amount::from_int(8647).mul_dec(Decimal::from(20)))
            );

            if c.is_on() {
                for (rule, v) in [("payroll.pdfo", &tax), ("payroll.salary_by_days", &pay),
                                  ("payroll.sick_pay", &sick), ("payroll.esv", &esv_base)] {
                    let trace = Calc::on().finish(rule, v).unwrap();
                    prop_assert_eq!(trace.eval().map(|x| x.to_string()), Ok(v.decimal().to_string()));
                }
            }
        }
    }

    /// The text of a value is one-to-one with the value.
    #[test]
    fn the_text_of_a_value_reads_back_as_the_value(x in decimal(), unit in proptest::sample::select(Unit::ALL.to_vec())) {
        let value = Value::of(unit, x);
        let text = value.to_string();
        prop_assert_eq!(Value::parse(value.unit(), &text), Ok(value.clone()));
        prop_assert_eq!(value.decimal(), Some(x), "the unit never changes the number");
        let json = serde_json::to_string(&value).unwrap();
        prop_assert_eq!(serde_json::from_str::<Value>(&json).unwrap(), value);
    }

    /// Dates and months go through a trace as dates and months.
    #[test]
    fn dates_and_months_read_back(offset in -200_000i32..200_000, months in -2_000i32..2_000) {
        let day = date(2026, 1, 1) + chrono::Duration::days(i64::from(offset));
        let value = Value::date(day);
        prop_assert_eq!(value.as_date(), Some(day));
        prop_assert_eq!(Value::parse(Unit::Date, &day.format("%Y-%m-%d").to_string()), Ok(value));
        let month = period("2026-01").add_months(months);
        let value = Value::period(month);
        prop_assert_eq!(value.as_period(), Some(month));
        prop_assert_eq!(Value::parse(Unit::Period, &month.to_string()), Ok(value));

        let mut c = Calc::off();
        let from = c.date("from", date(2026, 1, 1), Source::Input);
        let to = c.date("to", day, Source::Input);
        prop_assert_eq!(c.sub(&to, &from).value(), Value::days(i64::from(offset)));
    }
}
