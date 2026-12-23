//! The edges of the builder: zero divisors, empty sums, negative values, nesting, the recording
//! off, tables that do not add up, tampered traces.

use std::cell::Cell;

use pretty_assertions::assert_eq;
use rust_decimal::Decimal;

use super::super::{
    Calc, DocRef, MAX_CHILD_DEPTH, MAX_FORMULA_DEPTH, NodeKind, Op, Reason, Rounding, Source,
    Trace, TraceError, TraceTable, UNTRACED, Unit, Val, Value, budget,
};
use super::{a, d, date, exact, period, run};
use crate::{Amount, KernelError, Qty};

fn input(c: &mut Calc, code: &'static str, v: &str, unit: Unit) -> Val {
    c.operand(code, d(v), unit, Source::Input)
}

fn money(c: &mut Calc, code: &'static str, v: &str) -> Val {
    c.amount(code, a(v), Source::Input)
}

// ---- division by zero ----

#[test]
fn a_zero_divisor_gives_nothing_and_records_nothing() {
    for mut c in [Calc::on(), Calc::off()] {
        let earnings = money(&mut c, "earnings", "240000");
        let days = c.days("days", 0, Source::Input);
        assert!(c.div(&earnings, &days).is_none());
        // The rule decides what a zero divisor means; the formula is what it then computed.
        let zero = c.constant("zero", Decimal::ZERO, Unit::Money);
        let on = c.is_on();
        let trace = c.finish("test.daily_average", &zero);
        assert_eq!(trace.is_some(), on);
        if let Some(trace) = trace {
            assert_eq!(trace.formula_text(), "zero");
            assert_eq!(trace.eval(), Ok(Decimal::ZERO));
        }
    }
}

#[test]
fn a_stored_division_by_zero_is_an_error_of_eval() {
    let json = r#"{"rule":"test.div","result":{"unit":"COEF","value":"1"},
        "formula":{"op":"ADD","value":{"unit":"COEF","value":"1"},"args":[
            {"operand":"one","value":{"unit":"COEF","value":"1"},"source":{"kind":"INPUT"}},
            {"op":"DIV","value":{"unit":"COEF","value":"0"},"args":[
                {"operand":"x","value":{"unit":"COEF","value":"5"},"source":{"kind":"INPUT"}},
                {"operand":"y","value":{"unit":"COEF","value":"0"},"source":{"kind":"INPUT"}}]}]},
        "reasons":[],"tables":[],"children":[]}"#;
    let trace = Trace::from_json(json).unwrap();
    let error = TraceError::DivisionByZero {
        path: "formula.args[1]".to_string(),
    };
    assert_eq!(trace.eval(), Err(error.clone()));
    assert_eq!(trace.verify(), Err(error.clone()));
    assert_eq!(
        error.to_string(),
        "Слід розрахунку: ділення на нуль у вузлі formula.args[1]"
    );
}

// ---- empty and one-item sums ----

#[test]
fn the_sum_of_nothing_is_zero() {
    let (sum, trace) = run("test.sum", |c| c.sum(&[]));
    assert_eq!(exact(&sum), "0");
    assert_eq!(sum.unit(), Unit::Coef);
    assert_eq!(trace.formula_text(), "sum()");

    // The rule names the unit of what it sums.
    let (sum, trace) = run("test.sum", |c| {
        let sum = c.sum(&[]);
        c.as_unit(sum, Unit::Money)
    });
    assert_eq!(exact(&sum), "0.00");
    assert_eq!(sum.amount(), Amount::ZERO);
    assert_eq!(trace.result(), Value::money(Amount::ZERO));

    let (sum, trace) = run("test.sum", |c| {
        let x = money(c, "x", "12.30");
        c.sum(&[x])
    });
    assert_eq!(exact(&sum), "12.30");
    assert_eq!(trace.formula_text(), "sum(x)");
}

#[test]
fn min_and_max_of_nothing_do_not_exist() {
    let mut c = Calc::on();
    assert!(c.min_all(&[]).is_none());
    assert!(c.max_all(&[]).is_none());
    let x = money(&mut c, "x", "5");
    let only = c.max_all(&[x]).unwrap();
    assert_eq!(only.amount(), a("5.00"));
}

#[test]
fn a_sum_is_the_left_to_right_addition_of_the_engine() {
    let parts = ["1.10", "2.20", "3.30", "-0.01"];
    let (sum, trace) = run("test.sum", |c| {
        let items: Vec<Val> = parts.iter().map(|p| money(c, "part", p)).collect();
        c.sum(&items)
    });
    let plain: Amount = parts.iter().map(|p| a(p)).sum();
    assert_eq!(sum.amount(), plain);
    assert_eq!(sum.unit(), Unit::Money);
    assert_eq!(trace.formula_text(), "sum(part, part, part, part)");
}

// ---- negative values ----

#[test]
fn negative_values_round_away_from_zero_and_keep_their_sign() {
    let (v, trace) = run("test.negative", |c| {
        let x = input(c, "x", "-1.005", Unit::MoneyExact);
        c.money(&x)
    });
    // `Amount::new` rounds half away from zero
    assert_eq!(exact(&v), "-1.01");
    assert_eq!(v.amount(), Amount::new(d("-1.005")));
    assert_eq!(trace.formula_text(), "round2(x)");

    let (v, trace) = run("test.negative", |c| {
        let debt = money(c, "debt", "-150.00");
        let paid = money(c, "paid", "40.00");
        let rest = c.sub(&debt, &paid);
        let rest = c.neg(&rest);
        let zero = c.constant("zero", Decimal::ZERO, Unit::Money);
        c.max(&rest, &zero)
    });
    assert_eq!(exact(&v), "190.00");
    assert_eq!(trace.formula_text(), "max(−(debt − paid), zero)");

    let (v, _) = run("test.negative", |c| {
        let x = money(c, "x", "-3.00");
        let y = money(c, "y", "-7.50");
        let low = c.min(&x, &y);
        let high = c.max(&x, &y);
        c.sub(&low, &high)
    });
    assert_eq!(exact(&v), "-4.50");
}

#[test]
fn there_is_no_negative_zero() {
    let (v, trace) = run("test.zero", |c| {
        let zero = money(c, "x", "0");
        c.neg(&zero)
    });
    assert_eq!(exact(&v), "0.00");
    assert!(!v.decimal().is_sign_negative());
    assert!(!trace.to_json().contains("-0"));

    let (v, _) = run("test.zero", |c| {
        let x = input(c, "x", "-0.004", Unit::MoneyExact);
        c.money(&x)
    });
    assert_eq!(exact(&v), "0.00");
    assert_eq!(Value::of(Unit::Coef, -Decimal::ZERO).to_string(), "0");
}

#[test]
fn a_negative_total_is_allocated_as_the_amount_does() {
    let weights = [d("1"), d("2")];
    let (first, trace) = run("test.allocate", |c| {
        let total = money(c, "total", "-10.00");
        let w: Vec<Val> = weights
            .iter()
            .map(|w| c.coef("weight", *w, Source::Input))
            .collect();
        let shares = c.allocate(&total, &w).unwrap();
        assert_eq!(
            shares.iter().map(Val::amount).collect::<Vec<_>>(),
            Amount::allocate(a("-10.00"), &weights).unwrap()
        );
        shares[1].clone()
    });
    assert_eq!(first.amount(), a("-6.67"));
    assert_eq!(first.unit(), Unit::Money);
    assert_eq!(trace.formula_text(), "allocate2[1](total; weight, weight)");
    assert_eq!(
        trace.formula().op(),
        Some(Op::Allocate { index: 1, scale: 2 })
    );
}

#[test]
fn an_allocation_fails_like_the_amount() {
    for mut c in [Calc::on(), Calc::off()] {
        let total = money(&mut c, "total", "1.00");
        let zero = c.coef("weight", Decimal::ZERO, Source::Input);
        assert_eq!(
            c.allocate(&total, &[zero.clone(), zero]).unwrap_err(),
            KernelError::ZeroWeights
        );
        assert_eq!(
            c.allocate(&total, &[]).unwrap_err(),
            KernelError::ZeroWeights
        );
        let nothing = money(&mut c, "total", "0");
        assert!(c.allocate(&nothing, &[]).unwrap().is_empty());
        // thousandths, as `Qty::allocate`
        let one = c.qty("qty", Qty::from_int(1), Source::Input);
        let w: Vec<Val> = (0..3)
            .map(|_| c.coef("weight", Decimal::ONE, Source::Input))
            .collect();
        let shares = c.allocate_scaled(&one, &w, Qty::SCALE).unwrap();
        assert_eq!(
            shares.iter().map(exact).collect::<Vec<_>>(),
            ["0.334", "0.333", "0.333"]
        );
        assert_eq!(shares[0].unit(), Unit::Qty);
    }
}

// ---- rounding ----

#[test]
fn every_rounding_rule_is_a_node_of_its_own() {
    let cases = [
        (Rounding::HalfUp, "2.5", "3", "round0(x)"),
        (Rounding::HalfEven, "2.5", "2", "roundEven0(x)"),
        (Rounding::Up, "2.1", "3", "roundUp0(x)"),
        (Rounding::Down, "2.9", "2", "trunc0(x)"),
        (Rounding::Ceil, "-2.9", "-2", "ceil0(x)"),
        (Rounding::Floor, "-2.1", "-3", "floor0(x)"),
    ];
    for (mode, x, expected, text) in cases {
        let (v, trace) = run("test.round", |c| {
            let x = input(c, "x", x, Unit::Days);
            c.round_with(&x, 0, mode)
        });
        assert_eq!(exact(&v), expected, "{mode:?}");
        assert_eq!(v.unit(), Unit::Days);
        assert_eq!(trace.formula_text(), text);
        assert_eq!(trace.formula().op(), Some(Op::Round { scale: 0, mode }));
        // The JSON leaves out the mode only for the engine's rounding rule.
        assert_eq!(
            trace.to_json().contains("\"mode\""),
            mode != Rounding::HalfUp
        );
    }
}

#[test]
fn rounding_gives_exactly_the_scale() {
    let (v, _) = run("test.round", |c| {
        let x = input(c, "x", "103.44", Unit::Percent);
        c.round(&x, 1)
    });
    assert_eq!(exact(&v), "103.4");
    // Fewer decimals than the scale are padded: the text of a rounded value is fixed.
    let (v, _) = run("test.round", |c| {
        let x = input(c, "x", "15000", Unit::MoneyExact);
        c.money(&x)
    });
    assert_eq!(exact(&v), "15000.00");
    assert_eq!(v.unit(), Unit::Money);
    // Money rounded finer than the kopeck is still not money in kopecks.
    let (v, _) = run("test.round", |c| {
        let x = input(c, "x", "1.23456", Unit::MoneyExact);
        c.round(&x, 4)
    });
    assert_eq!(exact(&v), "1.2346");
    assert_eq!(v.unit(), Unit::MoneyExact);
}

// ---- units ----

#[test]
fn the_unit_of_an_operation_follows_from_its_arguments() {
    let mut c = Calc::off();
    let money_ = money(&mut c, "m", "100.00");
    let rate = c.rate("r", d("0.18"), Source::Input);
    let percent = c.percent("p", d("70"), Source::Input);
    let coef = c.coef("k", d("2"), Source::Input);
    let days = c.days("d", 15, Source::Input);
    let norm = c.days("n", 22, Source::Input);
    let count = c.count("children", 3, Source::Input);

    assert_eq!(c.mul(&money_, &rate).unit(), Unit::MoneyExact);
    assert_eq!(c.mul(&rate, &money_).unit(), Unit::MoneyExact);
    assert_eq!(c.mul(&money_, &count).unit(), Unit::MoneyExact);
    assert_eq!(c.add(&money_, &money_).unit(), Unit::Money);
    assert_eq!(c.sub(&money_, &money_).unit(), Unit::Money);
    let unrounded = c.mul(&money_, &rate);
    assert_eq!(c.add(&money_, &unrounded).unit(), Unit::MoneyExact);
    assert_eq!(c.min(&money_, &unrounded).unit(), Unit::MoneyExact);
    assert_eq!(c.money(&unrounded).unit(), Unit::Money);
    assert_eq!(c.div(&money_, &days).unwrap().unit(), Unit::MoneyExact);
    assert_eq!(c.div(&money_, &money_).unwrap().unit(), Unit::Coef);
    assert_eq!(c.div(&days, &norm).unwrap().unit(), Unit::Coef);
    assert_eq!(c.mul(&days, &coef).unit(), Unit::Days);
    assert_eq!(c.mul(&coef, &rate).unit(), Unit::Rate);
    assert_eq!(c.mul(&percent, &percent).unit(), Unit::Percent);
    assert_eq!(c.div(&percent, &coef).unwrap().unit(), Unit::Percent);
    assert_eq!(c.mul(&rate, &percent).unit(), Unit::Coef);
    assert_eq!(c.sub(&days, &norm).unit(), Unit::Days);
    assert_eq!(c.neg(&days).unit(), Unit::Days);
    assert_eq!(c.sum(&[days.clone(), norm.clone()]).unit(), Unit::Days);
    // A zero amount is still an amount when it meets a plain number.
    assert_eq!(c.max(&coef, &money_).unit(), Unit::Money);
}

#[test]
fn as_unit_names_the_unit_without_a_node() {
    let (v, trace) = run("test.unit", |c| {
        let worked = c.days("worked", 11, Source::Input);
        let norm = c.days("norm", 22, Source::Input);
        let hundred = c.constant("hundred", d("100"), Unit::Coef);
        let share = c.div(&worked, &norm).unwrap();
        let percent = c.mul(&share, &hundred);
        c.as_unit(percent, Unit::Percent)
    });
    // 11 / 22 × 100, the decimals of the plain expression
    assert_eq!(v.value(), Value::percent(d("11") / d("22") * d("100")));
    assert_eq!(v.decimal(), d("50"));
    assert_eq!(trace.formula_text(), "worked / norm × hundred");
    assert_eq!(trace.formula().count(), 5);

    let mut c = Calc::on();
    // A unit that cannot carry the number gives the nearest one that can.
    let x = input(&mut c, "x", "1.005", Unit::Money);
    assert_eq!(x.unit(), Unit::MoneyExact);
    let x = c.as_unit(x, Unit::Money);
    assert_eq!(x.unit(), Unit::MoneyExact);
    let whole = input(&mut c, "y", "7.5000", Unit::Coef);
    let whole = c.as_unit(whole, Unit::Money);
    assert_eq!(
        (whole.unit(), exact(&whole).as_str()),
        (Unit::Money, "7.50")
    );
    let not_a_date = c.as_unit(whole, Unit::Date);
    assert_eq!(not_a_date.unit(), Unit::Days);
    let text = c.as_unit(not_a_date, Unit::Text);
    assert_eq!(text.unit(), Unit::Coef);
}

#[test]
fn dates_and_months_are_numbers_of_days_and_months() {
    let (days, trace) = run("test.calendar_days", |c| {
        let from = c.date("from", date(2026, 6, 1), Source::Input);
        let to = c.date("to", date(2026, 6, 14), Source::Input);
        let one = c.constant("one", Decimal::ONE, Unit::Days);
        let between = c.sub(&to, &from);
        c.add(&between, &one)
    });
    assert_eq!(days.value(), Value::days(14));
    assert_eq!(trace.formula_text(), "to − from + one");
    assert_eq!(
        trace.operands()[0].value().to_string(),
        "2026-06-14",
        "a date is written as a date"
    );

    let (end, trace) = run("test.end", |c| {
        let start = c.date("start", date(2026, 2, 27), Source::Input);
        let days = c.days("days", 3, Source::Input);
        let end = c.add(&start, &days);
        let limit = c.date("limit", date(2026, 12, 31), Source::Input);
        c.min(&end, &limit)
    });
    assert_eq!(end.date(), Some(date(2026, 3, 2)));
    assert_eq!(end.unit(), Unit::Date);
    assert_eq!(trace.result().to_string(), "2026-03-02");

    let (months, _) = run("test.months", |c| {
        let from = c.period("from", period("2025-06"), Source::Input);
        let to = c.period("to", period("2026-05"), Source::Input);
        c.sub(&to, &from)
    });
    assert_eq!(months.value(), Value::months(11));

    let (next, _) = run("test.months", |c| {
        let from = c.period("from", period("2025-12"), Source::Input);
        let two = c.operand("two", d("2"), Unit::Months, Source::Constant);
        c.add(&from, &two)
    });
    assert_eq!(next.period(), Some(period("2026-02")));

    // What is not a day of the calendar is not a date.
    let (half, _) = run("test.half", |c| {
        let from = c.date("from", date(2026, 6, 1), Source::Input);
        let half = c.operand("half", d("0.5"), Unit::Days, Source::Input);
        c.add(&from, &half)
    });
    assert_eq!(half.unit(), Unit::Days);
    assert_eq!(half.date(), None);
}

// ---- the recording off ----

#[test]
fn nothing_is_built_with_the_recording_off() {
    let calls = Cell::new(0);
    let counted = |source: Source| {
        calls.set(calls.get() + 1);
        source
    };
    let calculation = |c: &mut Calc| {
        let income = c.amount("income", a("4500.00"), || {
            counted(Source::field("taxes/0/pdfoBase"))
        });
        let rate = c.rate("rate", d("0.18"), || {
            counted(Source::norm("pdfo_rate", date(2016, 1, 1), "ПКУ п. 167.1"))
        });
        let table = c.table(|| {
            calls.set(calls.get() + 1);
            TraceTable::new("rows")
                .column("amount", Unit::Money)
                .row([a("4500.00").into()])
        });
        let total = c.column_sum(&table, "amount", a("4500.00")).unwrap();
        let tax = c.mul(&total, &rate);
        let tax = c.because(tax, || {
            calls.set(calls.get() + 1);
            Reason::new("TAXED").param("income", &income)
        });
        c.note(|| {
            calls.set(calls.get() + 1);
            Reason::new("NOTED")
        });
        c.money(&tax)
    };

    let mut off = Calc::off();
    let tax = calculation(&mut off);
    assert_eq!(
        calls.get(),
        0,
        "a closure was called with the recording off"
    );
    assert!(tax.node.is_none());
    assert_eq!(
        (
            off.reasons.capacity(),
            off.tables.capacity(),
            off.children.capacity()
        ),
        (0, 0, 0)
    );
    assert_eq!(tax.amount(), a("810.00"));
    assert!(off.finish("test.tax", &tax).is_none());

    let mut on = Calc::on();
    let traced = calculation(&mut on);
    assert_eq!(calls.get(), 5);
    assert_eq!(exact(&traced), exact(&tax));
    let trace = on.finish("test.tax", &traced).unwrap();
    assert_eq!(trace.formula_text(), "round2(sum(rows.amount) × rate)");
    assert_eq!(trace.reasons().len(), 2);
}

#[test]
fn a_value_without_a_tree_is_an_untraced_operand() {
    let mut off = Calc::off();
    let hidden = money(&mut off, "hidden", "100.00");
    let mut c = Calc::on();
    let rate = c.rate("rate", d("0.5"), Source::Input);
    let v = c.mul(&hidden, &rate);
    let trace = c.finish("test.untraced", &v).unwrap();
    assert_eq!(trace.formula_text(), "untraced × rate");
    assert_eq!(trace.operands()[0].operand().unwrap().0, UNTRACED);
    assert_eq!(trace.eval(), Ok(d("50.000")));

    // The result itself may have no tree.
    let c = Calc::on();
    let trace = c.finish("test.untraced", &hidden).unwrap();
    assert_eq!(trace.formula_text(), UNTRACED);
    assert_eq!(trace.result(), Value::money(a("100.00")));
    assert_eq!(trace.verify(), Ok(()));
}

// ---- nesting and depth ----

#[test]
fn traces_nest_and_the_parent_carries_the_result_of_the_child() {
    fn level(c: &mut Calc, depth: usize) -> Val {
        let own = c.amount("own", a("1.00"), Source::Input);
        if depth == 0 {
            return own;
        }
        let mut n = c.nested();
        let inner = level(&mut n, depth - 1);
        let trace = n.finish("test.level", &inner);
        let inner = c.child("inner", trace, inner);
        c.add(&own, &inner)
    }
    let (v, trace) = run("test.level", |c| level(c, budget::CHILD_DEPTH));
    assert_eq!(v.amount(), a("5.00"));
    assert_eq!(trace.formula_text(), "own + inner");
    let stats = trace.stats();
    assert_eq!(stats.child_depth, budget::CHILD_DEPTH);
    assert_eq!(stats.nodes, 3 * budget::CHILD_DEPTH + 1);
    assert!(stats.within_budget());
    let mut innermost = &trace;
    while let Some(child) = innermost.child("inner") {
        innermost = child;
    }
    assert_eq!(innermost.formula_text(), "own");

    let (_, deeper) = run("test.level", |c| level(c, budget::CHILD_DEPTH + 1));
    assert!(!deeper.stats().within_budget());
}

#[test]
fn nested_traces_under_one_key_are_numbered_and_equal_ones_are_one() {
    let mut c = Calc::on();
    let part = |c: &mut Calc, amount: &str| {
        let mut n = c.nested();
        let x = n.amount("x", a(amount), Source::Input);
        let trace = n.finish("test.part", &x);
        c.child("part", trace, x)
    };
    let first = part(&mut c, "1.00");
    let second = part(&mut c, "2.00");
    let again = part(&mut c, "1.00");
    let third = part(&mut c, "3.00");
    let sum = c.sum(&[first, second, again, third]);
    let trace = c.finish("test.parts", &sum).unwrap();
    assert_eq!(trace.formula_text(), "sum(part, part#2, part, part#3)");
    assert_eq!(
        trace.children().iter().map(|c| c.key()).collect::<Vec<_>>(),
        ["part", "part#2", "part#3"]
    );
    assert_eq!(trace.eval(), Ok(d("7.00")));
    assert_eq!(trace.verify(), Ok(()));
    assert_eq!(Trace::from_json(&trace.to_json()).unwrap(), trace);
}

#[test]
fn a_nested_calculation_without_a_trace_is_an_operand() {
    let mut c = Calc::on();
    let mut off = Calc::off();
    let inner = money(&mut off, "x", "7.00");
    let inner = c.child("average", off.finish("test.inner", &inner), inner);
    let trace = c.finish("test.outer", &inner).unwrap();
    assert_eq!(trace.formula().operand(), Some(("average", &Source::Input)));
    assert!(trace.children().is_empty());

    // With the recording off the nested trace is dropped.
    let mut on = Calc::on();
    let x = money(&mut on, "x", "7.00");
    let nested = on.finish("test.inner", &x);
    let mut off = Calc::off();
    let v = off.child("inner", nested, x);
    assert!(v.node.is_none());
    assert!(off.children.is_empty());
}

#[test]
fn a_nested_result_kept_as_a_number_is_a_child_too() {
    // The average was computed earlier: its trace and its number were kept, not the `Val`.
    let mut earlier = Calc::on();
    let earnings = money(&mut earlier, "earnings", "240000.00");
    let days = earlier.days("days", 365, Source::Input);
    let daily = earlier.div(&earnings, &days).unwrap();
    let kept_trace = earlier.finish("test.average", &daily);
    let kept_number = daily.decimal();

    let (pay, trace) = run("test.sick_pay", |c| {
        let stored = if c.is_on() { kept_trace.clone() } else { None };
        let average = c.child("average", stored, Value::money_exact(kept_number));
        let days = c.days("days", 5, Source::Input);
        let pay = c.mul(&average, &days);
        c.money(&pay)
    });
    assert_eq!(pay.amount(), a("3287.67"));
    assert_eq!(trace.formula_text(), "round2(average × days)");
    assert_eq!(trace.child("average").unwrap().rule(), "test.average");
    assert_eq!(trace.formula().args()[0].args()[0].unit(), Unit::MoneyExact);

    // A text is not a result.
    let mut c = Calc::off();
    let nothing = c.child("average", None, Value::text("x"));
    assert_eq!(
        (exact(&nothing).as_str(), nothing.unit()),
        ("0", Unit::Coef)
    );
}

#[test]
fn the_deepest_trace_the_builder_makes_reads_back_from_json() {
    // A chain as deep as the builder records over the operand with the deepest source.
    fn chain(c: &mut Calc, inner: Option<Val>) -> Val {
        let documents = || {
            Source::register("payroll.taxes")
                .filter("tax", "esv")
                .documents([DocRef::new(
                    super::id(1),
                    "payroll.accrual",
                    "НЗ-1",
                    date(2026, 3, 31),
                )])
        };
        let mut acc = match inner {
            Some(inner) => inner,
            None => c.amount("x", a("0.01"), documents),
        };
        for _ in 1..MAX_FORMULA_DEPTH {
            let x = c.amount("x", a("0.01"), documents);
            acc = c.add(&x, &acc);
        }
        acc
    }
    fn level(c: &mut Calc, depth: usize) -> Val {
        if depth == 0 {
            return chain(c, None);
        }
        let mut n = c.nested();
        let inner = level(&mut n, depth - 1);
        let trace = n.finish("test.level", &inner);
        let inner = c.child("inner", trace, inner);
        chain(c, Some(inner))
    }
    let (v, trace) = run("test.level", |c| level(c, MAX_CHILD_DEPTH));
    // 0,48 at the bottom and 0,47 more at each of the twelve levels
    assert_eq!(exact(&v), "6.12");
    assert_eq!(trace.stats().child_depth, MAX_CHILD_DEPTH);
    assert_eq!(trace.formula().depth(), MAX_FORMULA_DEPTH);
    let mut innermost = &trace;
    while let Some(child) = innermost.child("inner") {
        innermost = child;
    }
    assert_eq!(innermost.formula().depth(), MAX_FORMULA_DEPTH);
    assert_eq!(
        innermost.operands().last().unwrap().operand().unwrap().0,
        "x"
    );

    // One level deeper: the trace that already nests to the limit becomes an operand with the same
    // number, and the result's JSON still reads back (`run` checks this).
    let (v, trace) = run("test.level", |c| level(c, MAX_CHILD_DEPTH + 1));
    assert_eq!(exact(&v), "6.59");
    assert_eq!(trace.stats().child_depth, 0);
    assert_eq!(
        trace.operands().last().unwrap().operand(),
        Some(("inner", &Source::Input))
    );
}

#[test]
fn a_chain_of_operations_stays_within_the_depth_the_builder_records() {
    let chain = |c: &mut Calc, n: usize| {
        let mut acc = money(c, "x", "0.01");
        for _ in 0..n {
            let x = money(c, "x", "0.01");
            acc = c.add(&acc, &x);
        }
        acc
    };
    // Up to the limit the whole chain is recorded.
    let (v, trace) = run("test.chain", |c| chain(c, MAX_FORMULA_DEPTH - 1));
    assert_eq!(exact(&v), "0.48");
    assert_eq!(trace.formula().depth(), MAX_FORMULA_DEPTH);
    assert!(
        trace
            .operands()
            .iter()
            .all(|o| o.operand().unwrap().0 == "x")
    );

    // Beyond the limit the deep part becomes one operand with the same number: the numbers do not
    // change, the trace stays readable and the operand's code shows that a tree is missing.
    let (v, trace) = run("test.chain", |c| chain(c, 10_000));
    assert_eq!(exact(&v), "100.01");
    assert!(trace.formula().depth() <= MAX_FORMULA_DEPTH);
    assert!(
        trace
            .operands()
            .iter()
            .any(|o| o.operand().unwrap().0 == UNTRACED)
    );
    assert!(trace.formula().count() <= 2 * MAX_FORMULA_DEPTH);
}

// ---- reasons ----

#[test]
fn a_reason_marks_its_node_and_is_listed_once() {
    let (_, trace) = run("test.reasons", |c| {
        let income = money(c, "income", "20000.00");
        let limit = money(c, "limit", "3328.00");
        let capped = c.min(&income, &limit);
        let capped = c.because(capped, || Reason::new("CAPPED").param("income", &income));
        // A repeated reason counts once; a reason without parameters is just its code.
        c.note(|| Reason::new("CAPPED").param("income", &income));
        c.note("NOTED");
        c.note("NOTED");
        let limit = c.because(limit, "LIMIT_FROM_LAW");
        c.add(&capped, &limit)
    });
    assert_eq!(
        trace.reasons().iter().map(Reason::code).collect::<Vec<_>>(),
        ["CAPPED", "NOTED", "LIMIT_FROM_LAW"]
    );
    let capped = trace.reason("CAPPED").unwrap();
    assert_eq!(capped.get("income"), Some(&Value::money(a("20000.00"))));
    assert_eq!(capped.params().count(), 1);
    assert_eq!(trace.formula().args()[0].reason(), Some("CAPPED"));
    assert_eq!(trace.formula().args()[1].reason(), Some("LIMIT_FROM_LAW"));
    // The operand inside the minimum is the same value without the reason.
    assert_eq!(trace.formula().args()[0].args()[1].reason(), None);
}

#[test]
fn the_parameters_of_a_reason_keep_their_units() {
    let reason = Reason::new("INDEX_THRESHOLD_EXCEEDED")
        .param("month", period("2026-04"))
        .param("threshold", Value::percent(d("103")))
        .param("day", date(2026, 4, 30))
        .param("kind", Value::text("BASIC"))
        .param("qty", Qty::from_int(2))
        .param("children", Value::count(3))
        .param("hours", Value::hours(d("7.5")))
        .param("share", Value::rate(d("0.5")))
        .param("factor", Value::coef(d("1.5")))
        .param("exact", Value::money_exact(d("657.5342")));
    let texts: Vec<(&str, Unit, String)> = reason
        .params()
        .map(|(name, v)| (name, v.unit(), v.to_string()))
        .collect();
    assert_eq!(
        texts,
        [
            ("children", Unit::Count, "3".to_string()),
            ("day", Unit::Date, "2026-04-30".to_string()),
            ("exact", Unit::MoneyExact, "657.5342".to_string()),
            ("factor", Unit::Coef, "1.5".to_string()),
            ("hours", Unit::Hours, "7.5".to_string()),
            ("kind", Unit::Text, "BASIC".to_string()),
            ("month", Unit::Period, "2026-04".to_string()),
            ("qty", Unit::Qty, "2.000".to_string()),
            ("share", Unit::Rate, "0.5".to_string()),
            ("threshold", Unit::Percent, "103".to_string()),
        ]
    );
    assert_eq!(reason.get("kind").unwrap().decimal(), None);
    assert_eq!(
        reason.get("day").unwrap().as_date(),
        Some(date(2026, 4, 30))
    );
    assert_eq!(
        reason.get("month").unwrap().as_period(),
        Some(period("2026-04"))
    );
}

// ---- tables ----

fn months(rows: &[(&str, i64, &str)]) -> TraceTable {
    let mut table = TraceTable::new("months")
        .column("period", Unit::Period)
        .column("days", Unit::Days)
        .column("counted", Unit::Money);
    for (month, days, counted) in rows {
        table.push_row([period(month).into(), (*days).into(), a(counted).into()]);
    }
    table
}

#[test]
fn a_column_that_does_not_add_up_is_not_a_sum() {
    let rows = [("2026-01", 31, "20000.00"), ("2026-02", 28, "18000.00")];
    for mut c in [Calc::on(), Calc::off()] {
        let table = c.table(|| months(&rows));
        // The calculation got 40 000,00 its own way; the months add up to 38 000,00.
        let total = a("40000.00");
        let earnings = match c.column_sum(&table, "counted", total) {
            Some(sum) => {
                assert!(!c.is_on(), "the column does not add up to the total");
                sum
            }
            None => {
                c.note("AVG_MONTHS_NOT_ADDITIVE");
                c.amount("earnings", total, || Source::rows("months", 2))
            }
        };
        // The number is the total either way.
        assert_eq!(earnings.amount(), total);
        let days = c.column_sum(&table, "days", Value::days(59)).unwrap();
        assert_eq!(days.value(), Value::days(59));
        // No such column, a unit that is not the unit of the column, a text.
        if c.is_on() {
            assert!(c.column_sum(&table, "missing", Value::days(59)).is_none());
            assert!(c.column_sum(&table, "days", Value::count(59)).is_none());
            assert!(c.column_sum(&table, "period", Value::days(0)).is_none());
        }
        assert!(c.column_sum(&table, "days", Value::text("59")).is_none());
        let average = c.div(&earnings, &days).unwrap();
        if let Some(trace) = c.finish("test.average", &average) {
            assert_eq!(trace.formula_text(), "earnings / sum(months.days)");
            assert_eq!(
                trace.table("months").unwrap().totals().collect::<Vec<_>>(),
                [("days", "59")]
            );
            assert_eq!(trace.reasons()[0].code(), "AVG_MONTHS_NOT_ADDITIVE");
        }
    }
}

#[test]
fn an_empty_table_sums_to_zero() {
    let (v, trace) = run("test.empty", |c| {
        let table = c.table(|| months(&[]));
        c.column_sum(&table, "counted", Amount::ZERO).unwrap()
    });
    assert_eq!(exact(&v), "0.00");
    assert_eq!(trace.formula_text(), "sum(months.counted)");
    assert_eq!(
        trace.table("months").unwrap().column_sum("counted"),
        Some(d("0"))
    );
}

#[test]
fn cells_are_written_the_way_the_unit_of_the_column_writes_them() {
    let table = TraceTable::new("t")
        .column("period", Unit::Period)
        .column("day", Unit::Date)
        .column("amount", Unit::Money)
        .column("qty", Unit::Qty)
        .column("share", Unit::Rate)
        .column("name", Unit::Text)
        // A whole number in a money column is an amount; a missing value is an empty cell.
        .row([
            period("2026-01").into(),
            date(2026, 1, 31).into(),
            20000.into(),
            Qty::from_int(2).into(),
            d("0.5").into(),
            "Оклад".into(),
        ])
        .row([
            period("2026-02").into(),
            None::<i64>.into(),
            a("1.5").into(),
        ])
        .total("amount", d("20001.5"))
        .total("missing", 1);
    assert_eq!(
        table.rows(),
        [
            vec![
                Some("2026-01".to_string()),
                Some("2026-01-31".to_string()),
                Some("20000.00".to_string()),
                Some("2.000".to_string()),
                Some("0.5".to_string()),
                Some("Оклад".to_string()),
            ],
            vec![
                Some("2026-02".to_string()),
                None,
                Some("1.50".to_string()),
                None,
                None,
                None
            ],
        ]
    );
    assert_eq!(table.total_of("amount"), Some("20001.50"));
    assert_eq!(table.total_of("missing"), None);
    assert_eq!(table.column_sum("amount"), Some(d("20001.50")));
    assert_eq!(table.column_sum("period"), None);
    assert_eq!(table.column_sum("name"), None);
    assert_eq!(table.columns()[2].key(), "amount");
    assert_eq!(table.columns()[2].unit(), Unit::Money);

    let mut c = Calc::on();
    c.table(table);
    let x = money(&mut c, "x", "1");
    let trace = c.finish("test.cells", &x).unwrap();
    assert_eq!(trace.verify(), Ok(()));
    assert_eq!(Trace::from_json(&trace.to_json()).unwrap(), trace);
}

#[test]
fn a_cell_that_is_not_of_the_unit_of_its_column_is_reported() {
    let table = TraceTable::new("t")
        .column("days", Unit::Days)
        .row(["багато".into()]);
    // The builder checks its trace only in a debug build; the check itself is `verify`.
    let json = format!(
        r#"{{"rule":"test.cells","result":{{"unit":"COEF","value":"1"}},
            "formula":{{"operand":"x","value":{{"unit":"COEF","value":"1"}},"source":{{"kind":"INPUT"}}}},
            "reasons":[],"tables":[{}],"children":[]}}"#,
        serde_json::to_string(&table).unwrap()
    );
    let trace = Trace::from_json(&json).unwrap();
    let error = trace.verify().unwrap_err();
    assert_eq!(
        error,
        TraceError::BadCell {
            table: "t".to_string(),
            column: "days".to_string(),
            row: Some(0),
            text: "багато".to_string(),
        }
    );
    assert_eq!(
        error.to_string(),
        "Слід розрахунку: таблиця «t», стовпець «days», рядок 0: «багато» не є значенням одиниці стовпця"
    );
}

#[test]
fn a_truncated_table_keeps_the_totals_the_formula_uses() {
    let rows: Vec<(String, i64, String)> = (0..100)
        .map(|i| {
            let month = period("2020-01").add_months(i);
            (
                month.to_string(),
                i64::from(month.days()),
                "100.00".to_string(),
            )
        })
        .collect();
    let all_days: i64 = rows.iter().map(|r| r.1).sum();
    let (v, mut trace) = run("test.long", |c| {
        let table = c.table(|| {
            let rows: Vec<(&str, i64, &str)> = rows
                .iter()
                .map(|(m, days, counted)| (m.as_str(), *days, counted.as_str()))
                .collect();
            months(&rows)
        });
        let earnings = c.column_sum(&table, "counted", a("10000.00")).unwrap();
        let days = c.column_sum(&table, "days", Value::days(all_days)).unwrap();
        c.div(&earnings, &days).unwrap()
    });
    assert_eq!(trace.stats().rows, 100);
    let full = trace.to_json().len();

    assert!(trace.truncate_tables(budget::TABLE_ROWS));
    assert!(!trace.truncate_tables(budget::TABLE_ROWS));
    let table = trace.table("months").unwrap();
    assert!(table.is_truncated());
    assert_eq!(table.rows().len(), budget::TABLE_ROWS);
    assert_eq!(table.total_of("counted"), Some("10000.00"));
    // The truncated trace is still consistent and evaluates to the same number.
    assert_eq!(trace.verify(), Ok(()));
    assert_eq!(trace.eval(), Ok(v.decimal()));
    let json = trace.to_json();
    assert!(json.len() < full);
    assert!(json.contains("\"truncated\":true"));
    assert_eq!(Trace::from_json(&json).unwrap(), trace);
}

#[test]
fn tables_with_one_code_are_numbered_and_equal_ones_are_one() {
    let mut c = Calc::on();
    let first = c.table(months(&[("2026-01", 31, "1.00")]));
    let same = c.table(months(&[("2026-01", 31, "1.00")]));
    let other = c.table(months(&[("2026-02", 28, "2.00")]));
    assert_eq!(first, same);
    assert_ne!(first, other);
    let x = c.column_sum(&other, "counted", a("2.00")).unwrap();
    let trace = c.finish("test.tables", &x).unwrap();
    assert_eq!(trace.formula_text(), "sum(months#2.counted)");
    assert_eq!(
        trace.tables().iter().map(|t| t.code()).collect::<Vec<_>>(),
        ["months", "months#2"]
    );
    assert_eq!(trace.verify(), Ok(()));
}

// ---- tampered traces ----

/// The trace of example 1 with one text replaced.
fn tampered(from: &str, to: &str) -> Trace {
    let (rule, build) = super::examples::all()[0];
    let mut c = Calc::on();
    let v = build(&mut c);
    let json = c.finish(rule, &v).unwrap().to_json();
    assert!(json.contains(from), "{from} is not in {json}");
    Trace::from_json(&json.replacen(from, to, 1)).unwrap()
}

#[test]
fn verify_finds_a_value_that_does_not_follow_from_the_tree() {
    // The product: 2 836,00 × 0,18 is 510,4800, not 510,5800.
    let trace = tampered("510.4800", "510.5800");
    assert_eq!(
        trace.verify(),
        Err(TraceError::Mismatch {
            path: "formula.args[0]".to_string(),
            stated: "510.5800".to_string(),
            computed: "510.4800".to_string(),
        })
    );
    // The tree computed from its leaves still gives the right number.
    assert_eq!(trace.eval(), Ok(d("510.48")));

    // An operand: the tree is consistent again only when everything above follows from it.
    let trace = tampered("\"4500.00\"", "\"4600.00\"");
    assert_eq!(
        trace.verify(),
        Err(TraceError::Mismatch {
            path: "formula.args[0].args[0]".to_string(),
            stated: "2836.00".to_string(),
            computed: "2936.00".to_string(),
        })
    );
    assert_eq!(trace.eval(), Ok(d("528.48")));

    // The result of the trace is the value of the root.
    let trace = tampered(
        "\"result\":{\"unit\":\"MONEY\",\"value\":\"510.48\"}",
        "\"result\":{\"unit\":\"MONEY\",\"value\":\"510.49\"}",
    );
    assert_eq!(
        trace.verify(),
        Err(TraceError::Mismatch {
            path: "trace".to_string(),
            stated: "510.49".to_string(),
            computed: "510.48".to_string(),
        })
    );

    // The node of a nested trace carries its result.
    let trace = tampered(
        "{\"child\":\"psp\",\"value\":{\"unit\":\"MONEY\",\"value\":\"1664.00\"}}",
        "{\"child\":\"psp\",\"value\":{\"unit\":\"MONEY\",\"value\":\"1665.00\"}}",
    );
    assert_eq!(
        trace.verify(),
        Err(TraceError::Mismatch {
            path: "formula.args[0].args[0].args[1]".to_string(),
            stated: "1665.00".to_string(),
            computed: "1664.00".to_string(),
        })
    );

    // inside the nested trace
    let trace = tampered(
        "{\"op\":\"MIN\",\"value\":{\"unit\":\"MONEY\",\"value\":\"1664.00\"}",
        "{\"op\":\"MAX\",\"value\":{\"unit\":\"MONEY\",\"value\":\"1664.00\"}",
    );
    assert_eq!(
        trace.verify(),
        Err(TraceError::Mismatch {
            path: "children[psp].formula".to_string(),
            stated: "1664.00".to_string(),
            computed: "4500.00".to_string(),
        })
    );
}

#[test]
fn verify_finds_references_to_what_is_not_there() {
    let trace = tampered("{\"child\":\"psp\"", "{\"child\":\"benefit\"");
    let error = TraceError::UnknownChild {
        path: "formula.args[0].args[0].args[1]".to_string(),
        key: "benefit".to_string(),
    };
    assert_eq!(trace.verify(), Err(error.clone()));
    assert_eq!(trace.eval(), Err(error));

    let trace = tampered("\"reason\":\"PSP_APPLIED\"", "\"reason\":\"PSP_DENIED\"");
    assert_eq!(
        trace.verify(),
        Err(TraceError::UnknownReason {
            path: "children[psp].formula".to_string(),
            code: "PSP_DENIED".to_string(),
        })
    );

    let json = r#"{"rule":"test.sum","result":{"unit":"DAYS","value":"3"},
        "formula":{"sumOf":{"table":"months","column":"days"},"value":{"unit":"DAYS","value":"3"}},
        "reasons":[],"tables":[],"children":[]}"#;
    let error = TraceError::UnknownColumn {
        path: "formula".to_string(),
        table: "months".to_string(),
        column: "days".to_string(),
    };
    let trace = Trace::from_json(json).unwrap();
    assert_eq!(trace.verify(), Err(error.clone()));
    assert_eq!(trace.eval(), Err(error));

    // An operand that claims to come from a table the trace does not have.
    let json = r#"{"rule":"test.table","result":{"unit":"PERCENT","value":"3.4"},
        "formula":{"operand":"growth","value":{"unit":"PERCENT","value":"3.4"},
                   "source":{"kind":"TABLE","table":"cpi","column":"increment"}},
        "reasons":[],"tables":[],"children":[]}"#;
    let trace = Trace::from_json(json).unwrap();
    assert_eq!(
        trace.verify(),
        Err(TraceError::UnknownColumn {
            path: "formula".to_string(),
            table: "cpi".to_string(),
            column: "increment".to_string(),
        })
    );
    // The operand itself is a number: the tree still evaluates.
    assert_eq!(trace.eval(), Ok(d("3.4")));
}

#[test]
fn verify_finds_operations_with_the_wrong_number_of_arguments() {
    let json = r#"{"rule":"test.arity","result":{"unit":"COEF","value":"1"},
        "formula":{"op":"SUB","value":{"unit":"COEF","value":"1"},"args":[
            {"operand":"x","value":{"unit":"COEF","value":"1"},"source":{"kind":"INPUT"}}]},
        "reasons":[],"tables":[],"children":[]}"#;
    let error = Trace::from_json(json).unwrap().verify().unwrap_err();
    assert_eq!(
        error,
        TraceError::Arity {
            path: "formula".to_string(),
            op: "SUB",
            found: 1
        }
    );
    assert_eq!(
        error.to_string(),
        "Слід розрахунку: операція SUB у вузлі formula не приймає 1 аргументів"
    );
}

// ---- misuse that a debug build stops immediately ----

#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "not rounded to the kopeck")]
fn an_amount_of_an_unrounded_value_is_a_bug() {
    let mut c = Calc::off();
    let x = input(&mut c, "x", "1.005", Unit::MoneyExact);
    let _ = x.amount();
}

#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "is not the result")]
fn a_child_with_a_value_that_is_not_its_result_is_a_bug() {
    let mut c = Calc::on();
    let mut n = c.nested();
    let x = money(&mut n, "x", "1.00");
    let trace = n.finish("test.inner", &x);
    let other = money(&mut c, "y", "2.00");
    let _ = c.child("inner", trace, other);
}

// ---- threads ----

#[test]
fn traces_and_values_cross_threads() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Trace>();
    assert_send_sync::<Val>();
    assert_send_sync::<Calc>();
    assert_send_sync::<TraceError>();
    // A node is shared, not copied, by the values that use it.
    let mut c = Calc::on();
    let x = money(&mut c, "x", "1.00");
    let twice = c.add(&x, &x);
    let trace = c.finish("test.shared", &twice).unwrap();
    let args = trace.formula().args();
    assert!(std::sync::Arc::ptr_eq(&args[0], &args[1]));
    assert!(matches!(args[0].kind(), NodeKind::Operand { .. }));
}
