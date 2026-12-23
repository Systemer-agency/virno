//! Units and values of a trace: what a number measures, the currency of an amount and a rate,
//! and the canonical text of the number.

use std::fmt;

use chrono::Datelike;
use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use serde::{Deserialize, Serialize};

use super::{Op, TraceError};
use crate::{Amount, CurAmount, Currency, Date, FxRate, Period, Qty};

/// What a value of a trace measures. The unit decides the canonical text of the value and how a
/// client shows it; it never changes the number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Unit {
    /// Money with exactly two decimals (`"1234.50"`), as [`Amount`].
    Money,
    /// An intermediate amount that is not rounded to the kopeck (`"510.4800"`).
    MoneyExact,
    /// A share: `"0.18"` is shown as 18 %.
    Rate,
    /// Per cent: `"70"` is 70 %.
    Percent,
    /// A quantity, as [`Qty`].
    Qty,
    /// Days.
    Days,
    /// Hours.
    Hours,
    /// Months.
    Months,
    /// A number of things (children, rows).
    Count,
    /// A plain number: a coefficient, a multiplier, a constant of a norm.
    Coef,
    /// A calendar date, `"2026-03-31"`. In arithmetic it is the number of the day.
    Date,
    /// A calendar month, `"2026-03"`. In arithmetic it is the number of the month.
    Period,
    /// Text: a cell of a table or a parameter of a reason. Never an operand of a formula.
    Text,
    /// A foreign exchange rate: hryvnias per unit of the value's currency (`"41.2500"` USD is 41,25
    /// грн за 1 USD, [`FxRate`]). A value of this unit always has a currency; without one it is a
    /// plain number (`COEF`).
    FxRate,
}

impl Unit {
    /// Every unit, in the order of the JSON Schema.
    pub const ALL: [Unit; 14] = [
        Unit::Money,
        Unit::MoneyExact,
        Unit::Rate,
        Unit::Percent,
        Unit::Qty,
        Unit::Days,
        Unit::Hours,
        Unit::Months,
        Unit::Count,
        Unit::Coef,
        Unit::Date,
        Unit::Period,
        Unit::Text,
        Unit::FxRate,
    ];

    /// The code of the unit in JSON (`MONEY_EXACT`).
    pub fn code(self) -> &'static str {
        match self {
            Unit::Money => "MONEY",
            Unit::MoneyExact => "MONEY_EXACT",
            Unit::Rate => "RATE",
            Unit::Percent => "PERCENT",
            Unit::Qty => "QTY",
            Unit::Days => "DAYS",
            Unit::Hours => "HOURS",
            Unit::Months => "MONTHS",
            Unit::Count => "COUNT",
            Unit::Coef => "COEF",
            Unit::Date => "DATE",
            Unit::Period => "PERIOD",
            Unit::Text => "TEXT",
            Unit::FxRate => "FX_RATE",
        }
    }

    /// The unit with the given [`Unit::code`].
    pub fn from_code(code: &str) -> Option<Unit> {
        Unit::ALL.into_iter().find(|u| u.code() == code)
    }

    /// `MONEY` or `MONEY_EXACT`.
    pub fn is_money(self) -> bool {
        matches!(self, Unit::Money | Unit::MoneyExact)
    }

    /// Whether values of the unit are numbers a formula can use (everything but `TEXT`).
    pub fn is_numeric(self) -> bool {
        self != Unit::Text
    }

    /// Whether a value of this unit can have a currency: an amount (`MONEY`, `MONEY_EXACT`; in
    /// hryvnias without one) and a rate (`FX_RATE`, which always has one) can.
    pub fn has_currency(self) -> bool {
        match self {
            Unit::Money | Unit::MoneyExact | Unit::FxRate => true,
            Unit::Rate
            | Unit::Percent
            | Unit::Qty
            | Unit::Days
            | Unit::Hours
            | Unit::Months
            | Unit::Count
            | Unit::Coef
            | Unit::Date
            | Unit::Period
            | Unit::Text => false,
        }
    }

    /// Whether `v` can carry the unit: `MONEY` has no digits beyond the kopeck, `DATE` and
    /// `PERIOD` are numbers of a real day and month, `TEXT` is never a number.
    fn admits(self, v: Decimal) -> bool {
        match self {
            Unit::Money => {
                let mut kopecks = v;
                kopecks.rescale(Amount::SCALE);
                kopecks.scale() == Amount::SCALE && kopecks == v
            }
            Unit::Date => decode_date(v).is_some(),
            Unit::Period => decode_period(v).is_some(),
            Unit::Text => false,
            Unit::MoneyExact
            | Unit::Rate
            | Unit::Percent
            | Unit::Qty
            | Unit::Days
            | Unit::Hours
            | Unit::Months
            | Unit::Count
            | Unit::Coef
            | Unit::FxRate => true,
        }
    }

    /// The unit itself when it [admits](Self::admits) `v`, otherwise the nearest unit that does:
    /// `MONEY` → `MONEY_EXACT`, `DATE` → `DAYS`, `PERIOD` → `MONTHS`, `TEXT` → `COEF`.
    fn fit(self, v: Decimal) -> Unit {
        if self.admits(v) {
            return self;
        }
        match self {
            Unit::Money => Unit::MoneyExact,
            Unit::Date => Unit::Days,
            Unit::Period => Unit::Months,
            // Every other unit but `TEXT` admits any number.
            Unit::Text
            | Unit::MoneyExact
            | Unit::Rate
            | Unit::Percent
            | Unit::Qty
            | Unit::Days
            | Unit::Hours
            | Unit::Months
            | Unit::Count
            | Unit::Coef
            | Unit::FxRate => Unit::Coef,
        }
    }

    fn class(self) -> Class {
        match self {
            Unit::Money | Unit::MoneyExact => Class::Money,
            Unit::Coef | Unit::Count | Unit::Text => Class::Pure,
            Unit::Rate | Unit::Percent => Class::Ratio,
            Unit::Qty | Unit::Days | Unit::Hours | Unit::Months => Class::Dimension,
            Unit::Date | Unit::Period => Class::Point,
            Unit::FxRate => Class::Fx,
        }
    }
}

impl fmt::Display for Unit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

/// Kinds of units that determine the unit of a result.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Money,
    /// A plain number: multiplying or dividing by it keeps the unit of the other side.
    Pure,
    /// A rate or a per cent.
    Ratio,
    /// Days, hours, months, a quantity.
    Dimension,
    /// A date or a month: a point of the calendar.
    Point,
    /// An exchange rate: hryvnias per unit of currency.
    Fx,
}

/// The unit of `a + b` (of `a − b` if `sub`): the difference of two dates is in days and that of
/// two months in months; a date moved by days stays a date; money combined with unrounded money is
/// unrounded money.
pub(crate) fn unit_of_sum(a: Unit, b: Unit, sub: bool) -> Unit {
    match (a, b) {
        (Unit::Date, Unit::Date) => Unit::Days,
        (Unit::Period, Unit::Period) => Unit::Months,
        (Unit::Date | Unit::Period, _) => a,
        (_, Unit::Date | Unit::Period) if !sub => b,
        _ if a == b => a,
        _ if a.is_money() && b.is_money() => Unit::MoneyExact,
        _ if b.is_money() && !a.is_money() => b,
        _ => a,
    }
}

/// The unit of `a × b`: a product with money is unrounded money (including an amount in a currency
/// times its rate, which gives the amount in hryvnias); multiplying by a plain number keeps the
/// other side's unit.
pub(crate) fn unit_of_product(a: Unit, b: Unit) -> Unit {
    use Class::*;
    match (a.class(), b.class()) {
        (Point, _) | (_, Point) => Unit::Coef,
        (Money, _) | (_, Money) => Unit::MoneyExact,
        (Pure, _) => b,
        (_, Pure) => a,
        (Fx, _) | (_, Fx) => Unit::Coef,
        (Ratio, Ratio) if a == b => a,
        (Ratio, Ratio) => Unit::Coef,
        (Ratio, Dimension) => b,
        (Dimension, Ratio) => a,
        (Dimension, Dimension) => Unit::Coef,
    }
}

/// The unit of `a / b`: money divided by anything but money is unrounded money (a daily average;
/// hryvnias divided by a rate give the amount in its currency), and a value divided by one of the
/// same unit is a plain number (worked days over the norm). Hryvnias divided by an amount in a
/// currency give a rate: [`quotient`] handles that, since it knows the currencies.
pub(crate) fn unit_of_quotient(a: Unit, b: Unit) -> Unit {
    use Class::*;
    match (a.class(), b.class()) {
        (Point, _) | (_, Point) => Unit::Coef,
        (Money, Money) => Unit::Coef,
        (Money, _) => Unit::MoneyExact,
        (_, Money) => Unit::Coef,
        (_, Pure) => a,
        _ if a == b => Unit::Coef,
        (Pure, _) => Unit::Coef,
        (Fx, _) | (_, Fx) => Unit::Coef,
        (Dimension, Ratio) | (Ratio, Ratio) => a,
        (Ratio, Dimension) | (Dimension, Dimension) => Unit::Coef,
    }
}

/// The unit of `MIN`, `MAX` and `SUM`: the common unit; if there is money among the items, that
/// money unit (unrounded if both rounded and unrounded money are there); otherwise the unit of the
/// first item. `COEF` if there are no items.
pub(crate) fn unit_of_many(units: impl Iterator<Item = Unit>) -> Unit {
    units
        .reduce(|acc, u| match (acc.is_money(), u.is_money()) {
            _ if acc == u => acc,
            (true, true) => Unit::MoneyExact,
            (false, true) => u,
            _ => acc,
        })
        // saturate: no units to join: a bare number is a coefficient
        .unwrap_or(Unit::Coef)
}

/// The unit of a value rounded to `scale` decimals: money rounded to the kopeck or coarser is
/// `MONEY`.
pub(crate) fn unit_of_rounded(a: Unit, scale: u32) -> Unit {
    match a.is_money() {
        true if scale <= Amount::SCALE => Unit::Money,
        true => Unit::MoneyExact,
        false => a,
    }
}

/// The currency that the amounts and rates among `items` share. `None` if they are in hryvnias, if
/// they are in different currencies (a mistake in the rule; [`super::Calc`] stops a debug build on
/// it), or if there are no amounts at all.
fn common_currency<'a>(items: impl IntoIterator<Item = &'a Num>) -> Option<Currency> {
    let mut found: Option<Option<Currency>> = None;
    for n in items.into_iter().filter(|n| n.unit.has_currency()) {
        match found {
            None => found = Some(n.cur),
            Some(c) if c == n.cur => {}
            Some(_) => return None,
        }
    }
    found.flatten()
}

/// Whether the amounts and rates among `items` are in one currency (hryvnias count as one).
pub(crate) fn one_currency<'a>(items: impl IntoIterator<Item = &'a Num>) -> bool {
    let mut currencies = items
        .into_iter()
        .filter(|n| n.unit.has_currency())
        .map(|n| n.cur);
    match currencies.next() {
        Some(first) => currencies.all(|c| c == first),
        None => true,
    }
}

/// `a × b` with its unit and currency: an amount in a currency times that currency's rate is
/// hryvnias («100,00 USD × 41,25 = 4 125,00»); an amount or a rate times a number keeps its
/// currency.
fn product(a: &Num, b: &Num, v: Decimal) -> Num {
    let cur = match (a.unit.class(), b.unit.class()) {
        (Class::Money, Class::Fx) | (Class::Fx, Class::Money) => None,
        _ => common_currency([a, b]),
    };
    Num::new_in(unit_of_product(a.unit, b.unit), v, cur)
}

/// `a / b` with its unit and currency: hryvnias divided by a currency's rate give an amount in that
/// currency; hryvnias divided by an amount in a currency give that currency's rate (the average
/// rate of a balance); an amount or a rate divided by a number keeps its currency.
fn quotient(a: &Num, b: &Num, v: Decimal) -> Num {
    let (unit, cur) = match (a.unit.class(), b.unit.class()) {
        (Class::Money, Class::Fx) => (Unit::MoneyExact, b.cur),
        (Class::Money, Class::Money) if a.cur.is_none() && b.cur.is_some() => (Unit::FxRate, b.cur),
        (Class::Money | Class::Fx, Class::Pure | Class::Ratio | Class::Dimension) => {
            (unit_of_quotient(a.unit, b.unit), a.cur)
        }
        _ => (unit_of_quotient(a.unit, b.unit), None),
    };
    Num::new_in(unit, v, cur)
}

/// The value `v` of the operation `op` over `args`, with the unit and currency the operation gives.
/// The builder ([`super::Calc`]) and the check of a stored trace ([`super::Trace::verify`]) share
/// this rule. Units come from `unit_of_*`. A sum, minimum or maximum takes the currency common to
/// its amounts; a negation, a rounding and a share of an allocation take the currency of the amount
/// (the total); a product and a quotient follow [`product`] and [`quotient`].
pub(crate) fn derive(op: &Op, args: &[Num], v: Decimal) -> Num {
    let first = args.first();
    // saturate: no value: a bare number is a coefficient
    let unit = |n: Option<&Num>| n.map_or(Unit::Coef, |n| n.unit);
    match (op, args) {
        (Op::Add, [a, b]) => Num::new_in(
            unit_of_sum(a.unit, b.unit, false),
            v,
            common_currency([a, b]),
        ),
        (Op::Sub, [a, b]) => Num::new_in(
            unit_of_sum(a.unit, b.unit, true),
            v,
            common_currency([a, b]),
        ),
        (Op::Mul, [a, b]) => product(a, b, v),
        (Op::Div, [a, b]) => quotient(a, b, v),
        (Op::Min | Op::Max | Op::Sum, _) => Num::new_in(
            unit_of_many(args.iter().map(|n| n.unit)),
            v,
            common_currency(args),
        ),
        (Op::Neg, _) => Num::new_in(unit(first), v, first.and_then(|n| n.cur)),
        (Op::Round { scale, .. } | Op::Allocate { scale, .. }, _) => Num::new_in(
            unit_of_rounded(unit(first), *scale),
            v,
            first.and_then(|n| n.cur),
        ),
        // A binary operation with another number of arguments: the arithmetic has already refused
        // it (`ArithError::Arity`).
        (Op::Add | Op::Sub | Op::Mul | Op::Div, _) => Num::new(Unit::Coef, v),
    }
}

/// A number with its unit (and the currency of an amount or a rate), in the normal form of every
/// value in a trace: no negative zero, `MONEY` with exactly two decimals, `DATE` and `PERIOD`
/// whole, and a currency only on a unit that [has one](Unit::has_currency), never the hryvnia
/// (which means no currency). The number's text then maps one-to-one to the decimal (mantissa and
/// scale), so [`super::Trace::eval`] can repeat a calculation digit for digit after the trace has
/// gone through JSON.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Num {
    pub(crate) v: Decimal,
    pub(crate) unit: Unit,
    /// The currency of an amount or a rate; `None` means hryvnias (or a unit without a currency).
    pub(crate) cur: Option<Currency>,
}

impl Num {
    /// `v` as a value of `unit`, or of the nearest unit that admits it ([`Unit::fit`]); an
    /// amount in hryvnias.
    pub(crate) fn new(unit: Unit, v: Decimal) -> Num {
        Num::new_in(unit, v, None)
    }

    /// [`Num::new`] in the currency `cur`: kept only by a unit that [has a
    /// currency](Unit::has_currency), the hryvnia is no currency, and `FX_RATE` without a
    /// currency is a plain number (`COEF`).
    pub(crate) fn new_in(unit: Unit, mut v: Decimal, cur: Option<Currency>) -> Num {
        if v.is_zero() {
            v.set_sign_positive(true);
        }
        let mut unit = unit.fit(v);
        let cur = cur.filter(|c| c.is_foreign() && unit.has_currency());
        if unit == Unit::FxRate && cur.is_none() {
            unit = Unit::Coef;
        }
        match unit {
            Unit::Money => v.rescale(Amount::SCALE),
            Unit::Date | Unit::Period => v.rescale(0),
            Unit::MoneyExact
            | Unit::Rate
            | Unit::Percent
            | Unit::Qty
            | Unit::Days
            | Unit::Hours
            | Unit::Months
            | Unit::Count
            | Unit::Coef
            | Unit::Text
            | Unit::FxRate => {}
        }
        Num { v, unit, cur }
    }

    /// Whether the unit, currency, number and number of decimals are all the same (`510.48` is not
    /// `510.4800`).
    pub(crate) fn same(&self, other: &Num) -> bool {
        self.unit == other.unit && self.cur == other.cur && same_decimal(self.v, other.v)
    }

    /// The canonical text of a number of `unit` in `cur`, the inverse of [`fmt::Display`].
    fn parse(unit: Unit, text: &str, cur: Option<Currency>) -> Option<Num> {
        let v = match unit {
            Unit::Date => encode_date(Date::parse_from_str(text, "%Y-%m-%d").ok()?),
            Unit::Period => encode_period(text.parse().ok()?),
            Unit::Text => return None,
            Unit::Money
            | Unit::MoneyExact
            | Unit::Rate
            | Unit::Percent
            | Unit::Qty
            | Unit::Days
            | Unit::Hours
            | Unit::Months
            | Unit::Count
            | Unit::Coef
            | Unit::FxRate => Decimal::from_str_exact(text).ok()?,
        };
        let num = Num::new_in(unit, v, cur);
        (num.unit == unit && num.cur == cur && num.to_string() == text).then_some(num)
    }

    /// The number with its currency for a message: `100.00 USD`, `4125.00`.
    pub(crate) fn describe(&self) -> String {
        match self.cur {
            Some(c) => format!("{self} {c}"),
            None => self.to_string(),
        }
    }
}

/// The canonical text of the number, without the currency (the `value` of its JSON).
impl fmt::Display for Num {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.unit {
            Unit::Date => match decode_date(self.v) {
                Some(d) => write!(f, "{}", d.format("%Y-%m-%d")),
                None => fmt::Display::fmt(&self.v, f),
            },
            Unit::Period => match decode_period(self.v) {
                Some(p) => fmt::Display::fmt(&p, f),
                None => fmt::Display::fmt(&self.v, f),
            },
            Unit::Money
            | Unit::MoneyExact
            | Unit::Rate
            | Unit::Percent
            | Unit::Qty
            | Unit::Days
            | Unit::Hours
            | Unit::Months
            | Unit::Count
            | Unit::Coef
            | Unit::Text
            | Unit::FxRate => fmt::Display::fmt(&self.v, f),
        }
    }
}

/// Whether the numbers are equal and written with the same number of decimals.
pub(crate) fn same_decimal(a: Decimal, b: Decimal) -> bool {
    a == b && a.scale() == b.scale()
}

/// A date as a number: the day of the common era, so that the difference of dates is days.
pub(crate) fn encode_date(date: Date) -> Decimal {
    Decimal::from(date.num_days_from_ce())
}

/// The date of a day number; only whole numbers of the years 1..=9999 (four digits in the text).
fn decode_date(v: Decimal) -> Option<Date> {
    if !v.is_integer() {
        return None;
    }
    let date = Date::from_num_days_from_ce_opt(v.to_i32()?)?;
    (1..=9999).contains(&date.year()).then_some(date)
}

/// A month as a number: `year × 12 + month − 1`, so that the difference of months is months.
pub(crate) fn encode_period(period: Period) -> Decimal {
    Decimal::from(i64::from(period.year()) * 12 + i64::from(period.month()) - 1)
}

fn decode_period(v: Decimal) -> Option<Period> {
    if !v.is_integer() {
        return None;
    }
    let index = v.to_i64()?;
    let year = i32::try_from(index.div_euclid(12)).ok()?;
    // saturate: an index out of the calendar is no period (`None` of the API)
    Period::new(year, u32::try_from(index.rem_euclid(12)).ok()? + 1).ok()
}

/// A value with its unit: a trace's result, a node's value or a reason's parameter. In JSON it is
/// `{"unit": "MONEY", "value": "1234.50"}`, where `value` is the kernel's canonical text (a decimal
/// with a dot and all its digits, a date `YYYY-MM-DD`, a month `YYYY-MM`). An amount in a foreign
/// currency and an exchange rate add the currency code:
/// `{"unit": "MONEY", "value": "100.00", "currency": "USD"}`,
/// `{"unit": "FX_RATE", "value": "41.2500", "currency": "USD"}`; an amount without `currency` is in
/// hryvnias.
///
/// Two values are equal when their units, currencies and texts are: `510.48` is not `510.4800`, and
/// `100.00` is not `100.00 USD`.
#[derive(Debug, Clone)]
pub struct Value(Repr);

#[derive(Debug, Clone)]
enum Repr {
    Num(Num),
    Text(String),
}

impl Value {
    /// `v` as a value of `unit`. If the unit cannot carry the number, the nearest unit that can is
    /// used: `MONEY_EXACT` for `MONEY` with digits beyond the kopeck, `DAYS` for a `DATE` that is
    /// not a day, `MONTHS` for `PERIOD`, `COEF` for `TEXT`.
    pub fn of(unit: Unit, v: Decimal) -> Value {
        Value(Repr::Num(Num::new(unit, v)))
    }

    /// `v` as a value of `unit` in `currency` ([`Value::of`]): only an amount and a rate keep the
    /// currency ([`Unit::has_currency`]), and the hryvnia is stored as an amount without a
    /// currency.
    pub fn of_in(unit: Unit, v: Decimal, currency: Option<Currency>) -> Value {
        Value(Repr::Num(Num::new_in(unit, v, currency)))
    }

    /// An amount in kopecks (`MONEY`).
    pub fn money(a: Amount) -> Value {
        Value::of(Unit::Money, a.decimal())
    }

    /// An amount in a currency (`MONEY` with its currency; no currency for hryvnias).
    pub fn cur_money(a: CurAmount) -> Value {
        Value::of_in(Unit::Money, a.amount().decimal(), Some(a.currency()))
    }

    /// The rate of a currency (`FX_RATE`: hryvnias per one unit); the rate of the hryvnia is
    /// the plain number 1 (`COEF`).
    pub fn fx_rate(rate: FxRate) -> Value {
        Value::of_in(
            Unit::FxRate,
            rate.rate().decimal().normalize(),
            Some(rate.currency()),
        )
    }

    /// An amount that is not rounded to the kopeck (`MONEY_EXACT`).
    pub fn money_exact(v: Decimal) -> Value {
        Value::of(Unit::MoneyExact, v)
    }

    /// A share (`RATE`): `0.18` for 18 %.
    pub fn rate(v: Decimal) -> Value {
        Value::of(Unit::Rate, v)
    }

    /// Per cent (`PERCENT`): `70` for 70 %.
    pub fn percent(v: Decimal) -> Value {
        Value::of(Unit::Percent, v)
    }

    /// A quantity (`QTY`).
    pub fn qty(q: Qty) -> Value {
        Value::of(Unit::Qty, q.decimal())
    }

    /// A number of days (`DAYS`).
    pub fn days(n: i64) -> Value {
        Value::of(Unit::Days, Decimal::from(n))
    }

    /// A number of hours (`HOURS`).
    pub fn hours(v: Decimal) -> Value {
        Value::of(Unit::Hours, v)
    }

    /// A number of months (`MONTHS`).
    pub fn months(n: i64) -> Value {
        Value::of(Unit::Months, Decimal::from(n))
    }

    /// A number of things (`COUNT`).
    pub fn count(n: i64) -> Value {
        Value::of(Unit::Count, Decimal::from(n))
    }

    /// A plain number (`COEF`).
    pub fn coef(v: Decimal) -> Value {
        Value::of(Unit::Coef, v)
    }

    /// A date (`DATE`); a date outside the years 1..=9999 becomes its day number in `DAYS`.
    pub fn date(date: Date) -> Value {
        Value::of(Unit::Date, encode_date(date))
    }

    /// A month (`PERIOD`).
    pub fn period(period: Period) -> Value {
        Value::of(Unit::Period, encode_period(period))
    }

    /// Text (`TEXT`): a code or a name in a parameter of a reason.
    pub fn text(text: impl Into<String>) -> Value {
        Value(Repr::Text(text.into()))
    }

    /// Parses the canonical text `text` of a value of `unit`, the inverse of [`fmt::Display`].
    /// Fails on non-canonical text (`"1,5"`, `MONEY` `"1.50"` written as `"1.5"`, `"2026-3-1"`).
    pub fn parse(unit: Unit, text: &str) -> Result<Value, TraceError> {
        Value::parse_in(unit, text, None)
    }

    /// [`Value::parse`] of a value in `currency`: fails also for a currency the unit does not
    /// carry, for the hryvnia written as a currency and for `FX_RATE` without one.
    pub fn parse_in(
        unit: Unit,
        text: &str,
        currency: Option<Currency>,
    ) -> Result<Value, TraceError> {
        if unit == Unit::Text && currency.is_none() {
            return Ok(Value::text(text));
        }
        Num::parse(unit, text, currency)
            .map(|n| Value(Repr::Num(n)))
            .ok_or_else(|| TraceError::InvalidValue {
                unit: unit.code(),
                text: match currency {
                    Some(c) => format!("{text} {c}"),
                    None => text.to_string(),
                },
            })
    }

    pub(crate) fn from_num(num: Num) -> Value {
        Value(Repr::Num(num))
    }

    pub(crate) fn num(&self) -> Option<Num> {
        match &self.0 {
            Repr::Num(n) => Some(*n),
            Repr::Text(_) => None,
        }
    }

    pub fn unit(&self) -> Unit {
        match &self.0 {
            Repr::Num(n) => n.unit,
            Repr::Text(_) => Unit::Text,
        }
    }

    /// The currency of an amount or a rate; `None` for hryvnias or a unit without a currency.
    pub fn currency(&self) -> Option<Currency> {
        self.num().and_then(|n| n.cur)
    }

    /// The number (for `DATE` and `PERIOD`, the number of the day or month); `None` for `TEXT`.
    pub fn decimal(&self) -> Option<Decimal> {
        self.num().map(|n| n.v)
    }

    /// The date of a `DATE` value.
    pub fn as_date(&self) -> Option<Date> {
        self.num()
            .filter(|n| n.unit == Unit::Date)
            .and_then(|n| decode_date(n.v))
    }

    /// The month of a `PERIOD` value.
    pub fn as_period(&self) -> Option<Period> {
        self.num()
            .filter(|n| n.unit == Unit::Period)
            .and_then(|n| decode_period(n.v))
    }
}

/// The canonical text of the value (the `value` of its JSON).
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Repr::Num(n) => fmt::Display::fmt(n, f),
            Repr::Text(t) => f.write_str(t),
        }
    }
}

impl PartialEq for Value {
    fn eq(&self, other: &Value) -> bool {
        match (&self.0, &other.0) {
            (Repr::Num(a), Repr::Num(b)) => a.same(b),
            (Repr::Text(a), Repr::Text(b)) => a == b,
            _ => false,
        }
    }
}

impl Eq for Value {}

impl From<Amount> for Value {
    fn from(a: Amount) -> Value {
        Value::money(a)
    }
}

impl From<CurAmount> for Value {
    fn from(a: CurAmount) -> Value {
        Value::cur_money(a)
    }
}

impl From<FxRate> for Value {
    fn from(rate: FxRate) -> Value {
        Value::fx_rate(rate)
    }
}

impl From<Qty> for Value {
    fn from(q: Qty) -> Value {
        Value::qty(q)
    }
}

impl From<Date> for Value {
    fn from(date: Date) -> Value {
        Value::date(date)
    }
}

impl From<Period> for Value {
    fn from(period: Period) -> Value {
        Value::period(period)
    }
}
