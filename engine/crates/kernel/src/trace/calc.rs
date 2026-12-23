//! The builder: arithmetic over `Decimal` that records the tree of its own operations.

use std::borrow::Cow;
use std::sync::Arc;

use rust_decimal::Decimal;

use super::arith::{self, ArithError};
use super::value::{Num, derive, encode_date, encode_period, one_currency};
use super::{
    Child, MAX_CHILD_DEPTH, MAX_FORMULA_DEPTH, Node, NodeKind, Op, Reason, Rounding, Source,
    TableRef, Trace, TraceTable, UNTRACED, Unit, Value,
};
use crate::{Amount, CurAmount, Currency, Date, FxRate, KernelError, Period, Qty};

/// A number in a calculation and, while recording is on, the node that produced it.
///
/// Only a [`Calc`] makes a `Val`, from an operand or from an operation over other values, so its
/// number cannot be set apart from its tree.
#[derive(Debug, Clone)]
pub struct Val {
    pub(super) num: Num,
    pub(super) node: Option<Arc<Node>>,
}

impl Val {
    /// The number. For a `DATE` and a `PERIOD` it is the number of the day and of the month.
    pub fn decimal(&self) -> Decimal {
        self.num.v
    }

    /// The number as an amount. Meant for a value that already has two decimals (after
    /// [`Calc::money`], [`Calc::amount`] or operations that keep the kopeck). Any other value is
    /// rounded here without a `ROUND` node, which the check of the trace against the document then
    /// reports (a debug build panics immediately).
    pub fn amount(&self) -> Amount {
        let amount = Amount::new(self.num.v);
        debug_assert!(
            amount.decimal() == self.num.v,
            "Val::amount() of {} that is not rounded to the kopeck: call Calc::money first",
            self.num.v
        );
        amount
    }

    pub fn unit(&self) -> Unit {
        self.num.unit
    }

    /// The currency of an amount or a rate; `None` for hryvnias or a unit without a currency.
    pub fn currency(&self) -> Option<Currency> {
        self.num.cur
    }

    /// The amount with its currency ([`Val::amount`] in the currency of the value, the hryvnia
    /// when it has none): the amount in dollars of [`Calc::cur_amount`], the hryvnias of
    /// [`Calc::to_uah`].
    pub fn cur_amount(&self) -> CurAmount {
        // saturate: a value without a currency is in hryvnias (the meaning of `cur: None`)
        CurAmount::new(self.amount(), self.num.cur.unwrap_or(Currency::UAH))
    }

    /// The number with its unit, for a parameter of a [`Reason`].
    pub fn value(&self) -> Value {
        Value::from_num(self.num)
    }

    /// The date of a `DATE` value.
    pub fn date(&self) -> Option<Date> {
        self.value().as_date()
    }

    /// The month of a `PERIOD` value.
    pub fn period(&self) -> Option<Period> {
        self.value().as_period()
    }

    pub fn is_zero(&self) -> bool {
        self.num.v.is_zero()
    }

    pub fn is_positive(&self) -> bool {
        self.num.v > Decimal::ZERO
    }

    pub fn is_negative(&self) -> bool {
        self.num.v < Decimal::ZERO
    }
}

impl From<&Val> for Value {
    fn from(v: &Val) -> Value {
        v.value()
    }
}

impl From<Val> for Value {
    fn from(v: Val) -> Value {
        v.value()
    }
}

/// A [`Source`] or a closure that builds one. The closure is called only while the recording
/// is on, so a source that formats a path or copies a legal reference costs nothing otherwise:
/// `c.amount("income", income, || Source::field(format!("taxes/{i}/pdfoBase")))`.
pub trait IntoSource {
    fn into_source(self) -> Source;
}

impl IntoSource for Source {
    fn into_source(self) -> Source {
        self
    }
}

impl<F: FnOnce() -> Source> IntoSource for F {
    fn into_source(self) -> Source {
        self()
    }
}

/// A [`Reason`], the code of a reason without parameters, or a closure that builds a reason, called
/// only while the recording is on.
pub trait IntoReason {
    fn into_reason(self) -> Reason;
}

impl IntoReason for Reason {
    fn into_reason(self) -> Reason {
        self
    }
}

impl IntoReason for &'static str {
    fn into_reason(self) -> Reason {
        Reason::new(self)
    }
}

impl<F: FnOnce() -> Reason> IntoReason for F {
    fn into_reason(self) -> Reason {
        self()
    }
}

/// A [`TraceTable`] or a closure that builds one, called only while the recording is on.
pub trait IntoTable {
    fn into_table(self) -> TraceTable;
}

impl IntoTable for TraceTable {
    fn into_table(self) -> TraceTable {
        self
    }
}

impl<F: FnOnce() -> TraceTable> IntoTable for F {
    fn into_table(self) -> TraceTable {
        self()
    }
}

/// The node an operation takes as an argument: the value's node, or a leaf with the same number if
/// the value has none (it was computed with the recording off) or its tree is already
/// [`MAX_FORMULA_DEPTH`] levels deep.
fn node_of(v: &Val) -> Arc<Node> {
    match &v.node {
        Some(node) if node.depth < MAX_FORMULA_DEPTH => Arc::clone(node),
        _ => untraced(v.num),
    }
}

fn untraced(num: Num) -> Arc<Node> {
    Arc::new(Node::new_operand(
        Cow::Borrowed(UNTRACED),
        num,
        Source::Input,
    ))
}

/// `key`, or `key#2`, `key#3`… when the key is taken.
fn free_key(key: &str, taken: impl Fn(&str) -> bool) -> Option<String> {
    if !taken(key) {
        return None;
    }
    (2..)
        .map(|n| format!("{key}#{n}"))
        .find(|candidate| !taken(candidate))
}

/// The part of a key before the `#N` that [`free_key`] adds.
fn base_key(key: &str) -> &str {
    // saturate: a key without «#» is its own base
    key.split_once('#').map_or(key, |(base, _)| base)
}

/// The result of an operation the plain `Decimal` expression would have panicked on.
#[expect(
    clippy::panic,
    reason = "the overflow of `Decimal` panics exactly as the expression `a * b` the builder \
              replaces (documented on `Calc`); the values the engine accepts stay far from it"
)]
fn checked(result: Result<Decimal, ArithError>, op: &str) -> Decimal {
    match result {
        Ok(v) => v,
        Err(e) => panic!("kernel::trace: {op} of decimals failed: {e:?}"),
    }
}

/// Arithmetic that records itself. Every operation computes its number here, with the engine's
/// plain `Decimal` arithmetic, and, while the recording is on, makes the node of the tree with that
/// number; the operations happen in the order of the calls.
///
/// [`Calc::off`] computes the same numbers and the same units and records nothing: no node, reason
/// or table is allocated, and the closures given as sources, reasons and tables are never called.
/// So a rule has one implementation, `rule_t(&mut Calc, …)`, which its plain signature calls with
/// the recording off.
///
/// The operations that cannot fail (`add`, `sub`, `mul`, `round`…) panic on an overflow of
/// `Decimal` exactly as the expression `a * b` does; the values the engine accepts stay far from it
/// (`kernel::Amount::MAX_UNITS`).
#[derive(Debug)]
pub struct Calc {
    on: bool,
    pub(super) reasons: Vec<Reason>,
    pub(super) tables: Vec<TraceTable>,
    pub(super) children: Vec<Child>,
}

impl Calc {
    /// A calculation that records its trace.
    pub fn on() -> Self {
        Calc {
            on: true,
            reasons: Vec::new(),
            tables: Vec::new(),
            children: Vec::new(),
        }
    }

    /// A calculation that only computes.
    pub fn off() -> Self {
        Calc {
            on: false,
            ..Calc::on()
        }
    }

    pub fn is_on(&self) -> bool {
        self.on
    }

    /// A new calculation with the same recording setting, for a nested trace ([`Calc::child`]).
    pub fn nested(&self) -> Calc {
        if self.on { Calc::on() } else { Calc::off() }
    }

    fn val(&self, num: Num, node: impl FnOnce() -> Node) -> Val {
        Val {
            num,
            node: self.on.then(|| Arc::new(node())),
        }
    }

    // ---- operands ----

    /// A value that enters the formula from outside. `code` is its role in the rule (`income`,
    /// `rate`; declared by the rule, camelCase), and `source` is where it was read (a [`Source`] or
    /// a closure that builds one). If the unit cannot carry the number, the nearest one that can is
    /// used ([`Value::of`]).
    pub fn operand(
        &mut self,
        code: &'static str,
        value: Decimal,
        unit: Unit,
        source: impl IntoSource,
    ) -> Val {
        let num = Num::new(unit, value);
        self.val(num, || {
            Node::new_operand(Cow::Borrowed(code), num, source.into_source())
        })
    }

    /// An amount in kopecks (`MONEY`).
    pub fn amount(&mut self, code: &'static str, a: Amount, source: impl IntoSource) -> Val {
        self.operand(code, a.decimal(), Unit::Money, source)
    }

    /// An amount in a currency (`MONEY` with its currency; for hryvnias the same as
    /// [`Calc::amount`]): `100,00 USD`. Arithmetic keeps the currency: an amount times a number
    /// stays in the same currency, and times the rate of its currency it becomes hryvnias
    /// ([`Calc::to_uah`]). Adding amounts of different currencies is a mistake in the rule (a debug
    /// build stops on it).
    pub fn cur_amount(&mut self, code: &'static str, a: CurAmount, source: impl IntoSource) -> Val {
        let num = Num::new_in(Unit::Money, a.amount().decimal(), Some(a.currency()));
        self.val(num, || {
            Node::new_operand(Cow::Borrowed(code), num, source.into_source())
        })
    }

    /// The rate of a currency (`FX_RATE` with its currency: hryvnias per one unit, «41,25»);
    /// the rate of the hryvnia is the plain number 1 (`COEF`).
    pub fn fx_rate(&mut self, code: &'static str, rate: FxRate, source: impl IntoSource) -> Val {
        let num = Num::new_in(
            Unit::FxRate,
            rate.rate().decimal().normalize(),
            Some(rate.currency()),
        );
        self.val(num, || {
            Node::new_operand(Cow::Borrowed(code), num, source.into_source())
        })
    }

    /// A share (`RATE`): `0.18` for 18 %.
    pub fn rate(&mut self, code: &'static str, rate: Decimal, source: impl IntoSource) -> Val {
        self.operand(code, rate, Unit::Rate, source)
    }

    /// Per cent (`PERCENT`): `70` for 70 %.
    pub fn percent(
        &mut self,
        code: &'static str,
        percent: Decimal,
        source: impl IntoSource,
    ) -> Val {
        self.operand(code, percent, Unit::Percent, source)
    }

    /// A plain number (`COEF`): a multiplier, the share of a full-time job.
    pub fn coef(&mut self, code: &'static str, coef: Decimal, source: impl IntoSource) -> Val {
        self.operand(code, coef, Unit::Coef, source)
    }

    /// A quantity (`QTY`).
    pub fn qty(&mut self, code: &'static str, q: Qty, source: impl IntoSource) -> Val {
        self.operand(code, q.decimal(), Unit::Qty, source)
    }

    /// A number of days (`DAYS`).
    pub fn days(&mut self, code: &'static str, n: i64, source: impl IntoSource) -> Val {
        self.operand(code, Decimal::from(n), Unit::Days, source)
    }

    /// A number of things (`COUNT`): children, rows.
    pub fn count(&mut self, code: &'static str, n: i64, source: impl IntoSource) -> Val {
        self.operand(code, Decimal::from(n), Unit::Count, source)
    }

    /// A date (`DATE`). In arithmetic it is the number of its day: the difference of two dates
    /// is `DAYS`, a date plus days is a date.
    pub fn date(&mut self, code: &'static str, date: Date, source: impl IntoSource) -> Val {
        self.operand(code, encode_date(date), Unit::Date, source)
    }

    /// A month (`PERIOD`). In arithmetic it is the number of the month: the difference of two
    /// months is `MONTHS`.
    pub fn period(&mut self, code: &'static str, period: Period, source: impl IntoSource) -> Val {
        self.operand(code, encode_period(period), Unit::Period, source)
    }

    /// A number written in the text of a norm (`100`, `2/3`, 12 months): an operand with the
    /// source [`Source::Constant`].
    pub fn constant(&mut self, code: &'static str, value: Decimal, unit: Unit) -> Val {
        self.operand(code, value, unit, Source::Constant)
    }

    // ---- operations ----

    fn binary(&mut self, op: Op, a: &Val, b: &Val, value: Decimal) -> Val {
        let num = derive(&op, &[a.num, b.num], value);
        self.val(num, || Node::new_op(op, num, vec![node_of(a), node_of(b)]))
    }

    fn unary(&mut self, op: Op, a: &Val, value: Decimal) -> Val {
        let num = derive(&op, &[a.num], value);
        self.val(num, || Node::new_op(op, num, vec![node_of(a)]))
    }

    fn many(&mut self, op: Op, items: &[Val], value: Decimal) -> Val {
        let nums: Vec<Num> = items.iter().map(|v| v.num).collect();
        debug_assert!(
            one_currency(&nums),
            "kernel::trace: {} of amounts in different currencies: {:?}",
            op.code(),
            nums.iter().map(Num::describe).collect::<Vec<_>>()
        );
        let num = derive(&op, &nums, value);
        self.val(num, || {
            Node::new_op(op, num, items.iter().map(node_of).collect())
        })
    }

    /// Stops a debug build on a sum or a comparison of amounts in different currencies (`USD`
    /// with `EUR`, dollars with hryvnias): they have to be converted at a rate first.
    fn same_currency(op: &str, a: &Val, b: &Val) {
        debug_assert!(
            one_currency([&a.num, &b.num]),
            "kernel::trace: {op} of amounts in different currencies: {} and {}",
            a.num.describe(),
            b.num.describe()
        );
    }

    /// `a + b`.
    pub fn add(&mut self, a: &Val, b: &Val) -> Val {
        Self::same_currency("ADD", a, b);
        let v = checked(arith::add(a.num.v, b.num.v), "ADD");
        self.binary(Op::Add, a, b, v)
    }

    /// `a − b`.
    pub fn sub(&mut self, a: &Val, b: &Val) -> Val {
        Self::same_currency("SUB", a, b);
        let v = checked(arith::sub(a.num.v, b.num.v), "SUB");
        self.binary(Op::Sub, a, b, v)
    }

    /// `a − b`, or `a` itself (with no node) when `b` is zero: a deduction that does not apply is
    /// not shown in the formula.
    pub fn sub_nonzero(&mut self, a: &Val, b: &Val) -> Val {
        if b.is_zero() {
            a.clone()
        } else {
            self.sub(a, b)
        }
    }

    /// `a × b`. Not rounded: a product with money is `MONEY_EXACT` until [`Calc::money`]. An amount
    /// in a currency times the rate of that currency is hryvnias; times the rate of another
    /// currency (or hryvnias times a rate) it is a mistake in the rule, and a debug build stops on
    /// it.
    pub fn mul(&mut self, a: &Val, b: &Val) -> Val {
        debug_assert!(
            match (a.unit(), b.unit()) {
                (Unit::FxRate, u) if u.is_money() => a.num.cur == b.num.cur,
                (u, Unit::FxRate) if u.is_money() => a.num.cur == b.num.cur,
                _ => true,
            },
            "kernel::trace: MUL of an amount by the rate of another currency: {} × {}",
            a.num.describe(),
            b.num.describe()
        );
        let v = checked(arith::mul(a.num.v, b.num.v), "MUL");
        self.binary(Op::Mul, a, b, v)
    }

    /// `a / b`, not rounded; `None` for a zero divisor (nothing is recorded). Hryvnias divided by
    /// the rate of a currency are an amount in that currency; hryvnias divided by an amount in a
    /// currency are the rate of that currency.
    pub fn div(&mut self, a: &Val, b: &Val) -> Option<Val> {
        let v = arith::div(a.num.v, b.num.v).ok()?;
        Some(self.binary(Op::Div, a, b, v))
    }

    /// The smaller of two values (`a` when they are equal).
    pub fn min(&mut self, a: &Val, b: &Val) -> Val {
        Self::same_currency("MIN", a, b);
        let v = if b.num.v < a.num.v { b.num.v } else { a.num.v };
        self.binary(Op::Min, a, b, v)
    }

    /// The larger of two values (`a` when they are equal).
    pub fn max(&mut self, a: &Val, b: &Val) -> Val {
        Self::same_currency("MAX", a, b);
        let v = if b.num.v > a.num.v { b.num.v } else { a.num.v };
        self.binary(Op::Max, a, b, v)
    }

    /// The smallest of several values as one `MIN` node (the first of equal ones); `None` for
    /// no values.
    pub fn min_all(&mut self, items: &[Val]) -> Option<Val> {
        let v = arith::min(items.iter().map(Val::decimal)).ok()?;
        Some(self.many(Op::Min, items, v))
    }

    /// The largest of several values as one `MAX` node (the first of equal ones); `None` for no
    /// values.
    pub fn max_all(&mut self, items: &[Val]) -> Option<Val> {
        let v = arith::max(items.iter().map(Val::decimal)).ok()?;
        Some(self.many(Op::Max, items, v))
    }

    /// The sum of the values, left to right, as one `SUM` node. The sum of no values is zero of the
    /// unit `COEF`: give it the unit of the items with [`Calc::as_unit`].
    pub fn sum(&mut self, items: &[Val]) -> Val {
        let v = checked(arith::sum(items.iter().map(Val::decimal)), "SUM");
        self.many(Op::Sum, items, v)
    }

    /// `−a`.
    pub fn neg(&mut self, a: &Val) -> Val {
        self.unary(Op::Neg, a, -a.num.v)
    }

    /// `a` rounded to `scale` decimals by the rule of the engine ([`crate::ROUNDING`], half away
    /// from zero); the result has exactly `scale` decimals.
    pub fn round(&mut self, a: &Val, scale: u32) -> Val {
        self.round_with(a, scale, Rounding::HalfUp)
    }

    /// `a` rounded to `scale` decimals (at most 28) by `mode`: whole days upwards, truncation.
    pub fn round_with(&mut self, a: &Val, scale: u32, mode: Rounding) -> Val {
        let scale = scale.min(Decimal::MAX_SCALE);
        let v = arith::round(a.num.v, scale, mode);
        self.unary(Op::Round { scale, mode }, a, v)
    }

    /// `a` rounded to the kopeck, as `Amount::new` rounds; the result is `MONEY`.
    pub fn money(&mut self, a: &Val) -> Val {
        self.round(a, Amount::SCALE)
    }

    /// Converts an amount in a currency to hryvnias at the rate of that currency: `amount × rate`
    /// rounded to the kopeck ([`FxRate::convert`] as a formula), «100,00 USD × 41,25 = 4 125,00»
    /// (П(С)БО 21 п. 5: the amount in the currency times the rate on the date of the operation; the
    /// rounding is [`crate::values::Rounding::Kopeck`]). An amount in hryvnias at the rate 1 is the
    /// same number.
    pub fn to_uah(&mut self, amount: &Val, rate: &Val) -> Val {
        let uah = self.mul(amount, rate);
        self.money(&uah)
    }

    /// `total` distributed proportionally to `weights` as `Amount::allocate` does: the shares are
    /// cut to the kopeck, and the kopecks left over go to the shares with the largest cut-off
    /// remainders, so the shares add up to the total. The errors are the same:
    /// [`KernelError::ZeroWeights`] if the weights add up to zero (an empty list of weights is
    /// allowed only for a zero total).
    pub fn allocate(&mut self, total: &Val, weights: &[Val]) -> Result<Vec<Val>, KernelError> {
        self.allocate_scaled(total, weights, Amount::SCALE)
    }

    /// [`Calc::allocate`] with shares of `scale` decimals (with 3, the algorithm of
    /// `Qty::allocate`). `total` is rounded to the scale first.
    pub fn allocate_scaled(
        &mut self,
        total: &Val,
        weights: &[Val],
        scale: u32,
    ) -> Result<Vec<Val>, KernelError> {
        let scale = scale.min(Decimal::MAX_SCALE);
        let decimals: Vec<Decimal> = weights.iter().map(Val::decimal).collect();
        let shares = arith::allocate(total.num.v, &decimals, scale).map_err(|e| match e {
            ArithError::ZeroWeights => KernelError::ZeroWeights,
            ArithError::DivisionByZero | ArithError::Overflow | ArithError::Arity => {
                KernelError::Overflow { kind: "Сума" }
            }
        })?;
        let op = Op::Allocate { index: 0, scale };
        let template = derive(&op, &[total.num], Decimal::ZERO);
        let args: Vec<Arc<Node>> = if self.on {
            std::iter::once(total).chain(weights).map(node_of).collect()
        } else {
            Vec::new()
        };
        Ok(shares
            .into_iter()
            .enumerate()
            .map(|(index, share)| {
                let num = Num::new_in(template.unit, share, template.cur);
                self.val(num, || {
                    Node::new_op(Op::Allocate { index, scale }, num, args.clone())
                })
            })
            .collect())
    }

    // ---- units, branches, tables, nested traces ----

    /// The same number as a value of `unit`, without a new node. The unit of an operation is
    /// derived from the units of its arguments ([`Calc::mul`] of money is `MONEY_EXACT`, a quotient
    /// of days is `COEF`), and this names it when the rule knows better: a product that is a whole
    /// number of kopecks is `MONEY`, a quotient is `PERCENT`. A unit that cannot carry the number
    /// gives the nearest one that can ([`Value::of`]).
    ///
    /// The currency of an amount stays with a unit that [has one](Unit::has_currency).
    pub fn as_unit(&mut self, v: Val, unit: Unit) -> Val {
        let num = Num::new_in(unit, v.num.v, v.num.cur);
        let node = v.node.map(|mut node| {
            Arc::make_mut(&mut node).num = num;
            node
        });
        Val { num, node }
    }

    fn push_reason(&mut self, reason: Reason) {
        if !self.reasons.contains(&reason) {
            self.reasons.push(reason);
        }
    }

    /// Marks the node of `v` with the reason this branch was taken and adds the reason to the
    /// trace. The branch that was not taken is not in the tree: the values it was compared with go
    /// to the parameters of the reason.
    pub fn because(&mut self, v: Val, reason: impl IntoReason) -> Val {
        if !self.on {
            return v;
        }
        let reason = reason.into_reason();
        let mut node = v.node.unwrap_or_else(|| untraced(v.num));
        Arc::make_mut(&mut node).reason = Some(reason.code.clone());
        self.push_reason(reason);
        Val {
            num: v.num,
            node: Some(node),
        }
    }

    /// Adds a reason that has no node: a branch that left nothing in the formula (the benefit
    /// was not applied).
    pub fn note(&mut self, reason: impl IntoReason) {
        if self.on {
            let reason = reason.into_reason();
            self.push_reason(reason);
        }
    }

    /// Adds a table to the trace. A second table with a code that is taken gets the code
    /// `code#2`; the same table added again is the one already there.
    pub fn table(&mut self, table: impl IntoTable) -> TableRef {
        if !self.on {
            return TableRef { slot: None };
        }
        let mut table = table.into_table();
        let base = table.code.clone();
        let same = self.tables.iter().position(|t| {
            base_key(&t.code) == base
                && t.columns == table.columns
                && t.rows == table.rows
                && t.totals == table.totals
                && t.truncated == table.truncated
        });
        if let Some(slot) = same {
            return TableRef { slot: Some(slot) };
        }
        if let Some(code) = free_key(&base, |k| self.tables.iter().any(|t| t.code == k)) {
            table.code = Cow::Owned(code);
        }
        self.tables.push(table);
        TableRef {
            slot: Some(self.tables.len() - 1),
        }
    }

    /// The sum of a column of a table as a `sumOf` node. In both modes the number is `expected`,
    /// the total that the calculation computed in its own way; the recording only checks that the
    /// cells of the column add up to it and writes it as the total of the column.
    ///
    /// `None` when the recording is on and the column is missing or does not add up to `expected`
    /// (and for an `expected` that is not a number): the caller then records the total as an
    /// operand (`Source::rows`) with a reason, so the number is the same either way.
    pub fn column_sum(
        &mut self,
        table: &TableRef,
        column: &'static str,
        expected: impl Into<Value>,
    ) -> Option<Val> {
        let num = expected.into().num()?;
        if !self.on {
            return Some(Val { num, node: None });
        }
        let t = self.tables.get_mut(table.slot?)?;
        let index = t.index(column)?;
        // A column of a table has no currency: an amount in a currency is an operand.
        if t.columns[index].unit != num.unit || num.cur.is_some() || t.column_sum(column)? != num.v
        {
            return None;
        }
        t.set_total(index, num.to_string());
        let kind = NodeKind::SumOf {
            table: t.code.clone(),
            column: Cow::Borrowed(column),
        };
        Some(Val {
            num,
            node: Some(Arc::new(Node::leaf(kind, num))),
        })
    }

    /// The result of a nested calculation as a node of this one: `trace` is its finished trace and
    /// `value` its result, either the [`Val`] the nested calculation gave or, when only the number
    /// was kept, the number with its unit (`Value::money_exact(average.daily)`).
    ///
    /// ```
    /// # use kernel::trace::{Calc, Source, Val};
    /// # use kernel::Amount;
    /// # let (benefit, income): (Amount, Amount) = ("1664".parse().unwrap(), "4500".parse().unwrap());
    /// # let mut c = Calc::on();
    /// let mut nested = c.nested();
    /// let b = nested.amount("benefit", benefit, Source::Input);
    /// let i = nested.amount("income", income, Source::Input);
    /// let psp = nested.min(&b, &i);
    /// let psp = c.child("psp", nested.finish("payroll.psp", &psp), psp);
    /// # assert_eq!(psp.amount(), benefit);
    /// ```
    ///
    /// The number of the node is `value` in both modes; a debug build checks that it is the result
    /// of the trace. A second nested trace under a key that is taken gets the key `key#2`; the same
    /// trace added again is the one already there.
    ///
    /// With the recording on, the value becomes an operand `key` with the source [`Source::Input`]
    /// when there is no trace (the nested calculation was not recorded) or when the trace already
    /// nests [`MAX_CHILD_DEPTH`] levels of traces.
    pub fn child(
        &mut self,
        key: &'static str,
        trace: Option<Trace>,
        value: impl Into<Value>,
    ) -> Val {
        // A text is not a result.
        let num = value
            .into()
            .num()
            .unwrap_or_else(|| Num::new(Unit::Coef, Decimal::ZERO));
        if !self.on {
            return Val { num, node: None };
        }
        let Some(trace) = trace.filter(|t| t.child_depth() < MAX_CHILD_DEPTH) else {
            let node = Node::new_operand(Cow::Borrowed(key), num, Source::Input);
            return Val {
                num,
                node: Some(Arc::new(node)),
            };
        };
        debug_assert!(
            trace.result.v == num.v && trace.result.cur == num.cur,
            "Calc::child({key}): the value {} is not the result {} of the nested trace",
            num.describe(),
            trace.result.describe()
        );
        let same = self
            .children
            .iter()
            .find(|c| base_key(&c.key) == key && c.trace == trace);
        let key = match same {
            Some(child) => child.key.clone(),
            None => {
                let key = free_key(key, |k| self.children.iter().any(|c| c.key == k))
                    // saturate: a key without a suffix stays borrowed
                    .map_or(Cow::Borrowed(key), Cow::Owned);
                self.children.push(Child {
                    key: key.clone(),
                    trace,
                });
                key
            }
        };
        Val {
            num,
            node: Some(Arc::new(Node::leaf(NodeKind::Child { key }, num))),
        }
    }

    /// Ends the calculation: the trace of the rule `rule` (`<module>.<rule>`, snake_case) with
    /// the result `result`; `None` when the recording is off. A debug build checks here that
    /// the trace is consistent ([`Trace::verify`]).
    pub fn finish(self, rule: &'static str, result: &Val) -> Option<Trace> {
        if !self.on {
            return None;
        }
        let trace = Trace {
            rule: Cow::Borrowed(rule),
            result: result.num,
            formula: result.node.clone().unwrap_or_else(|| untraced(result.num)),
            reasons: self.reasons,
            tables: self.tables,
            children: self.children,
        };
        debug_assert!(
            trace.verify().is_ok(),
            "the trace of {rule} is not consistent: {:?}",
            trace.verify()
        );
        Some(trace)
    }
}
