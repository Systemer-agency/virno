//! Т5 `RateTimesBase`: an amount of a register is its base times a rate, declared as data: the
//! register and its two resources (the base and the amount), where the rate comes from ([`RateOf`]:
//! the movement itself, by its rate code; a norm of the legislation with an effective date on the
//! date of the operation or of its period; the owner's function, such as a currency rate of the NBU
//! or the rate of a community), how the amount is computed from the base ([`Formula`]: on top of
//! the base, or included in a gross base) and the rounding allowed ([`Tolerance`]).
//!
//! A document rule: every movement of the register that a recorder writes (of the declared source)
//! whose amount differs from `round(base × rate)` by more than the tolerance is a finding with the
//! key `{line, rate}` and the figures
//! `{register, <dims>…, rate, <base>, <amount>, expected, difference[, rows]}` (the dimensions the
//! declaration names; `rows` are the rows of the document when the tolerance is per row).
//!
//! The declaration: `engine.vat_amount_equals_base_times_rate` (the VAT of an event of `vat_events`
//! = its amount with VAT × rate / (100 + rate), ПКУ п. 193.1, 188.1). The state mode of the
//! template (the sums of a key over every document) is [`RateTimesBase::per_key`]
//! ([`super::rate_by_key`]).

use chrono::{Datelike, NaiveDate};
use kernel::{Amount, Decimal, Exact};
use serde_json::{Map, Value, json};

use super::super::meta::RuleMeta;
use super::super::{CheckCtx, Finding, Invariant, InvariantKind, RecorderData};
use crate::error::Result;
use crate::platform::ledger::registers::{ResValue, StoredMovement};

/// A rate: its code as the texts show it (`20`, `pdfo`, `USD`) and its value as a fraction (`0.20`;
/// for a currency rate, hryvnias per unit).
#[derive(Debug, Clone, PartialEq)]
pub struct Rate {
    pub code: String,
    pub value: Exact,
}

/// The date a parameter rate is taken on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateDate {
    /// The date of the movement (the operation).
    Operation,
    /// The first day of the month of the movement.
    PeriodStart,
    /// The last day of the month of the movement.
    PeriodEnd,
}

impl RateDate {
    fn of(self, date: NaiveDate) -> NaiveDate {
        // saturate: day 1 of a month always exists; the default is never taken
        let first = NaiveDate::from_ymd_opt(date.year(), date.month(), 1).unwrap_or(date);
        match self {
            RateDate::Operation => date,
            RateDate::PeriodStart => first,
            RateDate::PeriodEnd => first
                .checked_add_months(chrono::Months::new(1))
                .and_then(|d| d.pred_opt())
                // saturate: the first day of the next month always has a day before it; the default is never taken
                .unwrap_or(date),
        }
    }
}

/// The value of a resource of a movement as a decimal and in the JSON of its kind (an amount,
/// a quantity, an integer); a resource the movement has not is 0.
fn resource_value(m: &StoredMovement, resource: &str) -> (Decimal, Value) {
    match m
        .row
        .values
        .iter()
        .find(|(n, _)| n == resource)
        .map(|(_, v)| *v)
    {
        Some(ResValue::Amount(a)) => (a.decimal(), json!(a)),
        Some(ResValue::Qty(q)) => (q.decimal(), json!(q)),
        Some(ResValue::Int(i)) => (Decimal::from(i), json!(i)),
        None => (Decimal::ZERO, json!(Amount::ZERO)),
    }
}

/// The owner's rate for a movement (`None` if the movement has no rate and is not judged).
pub type RateFn = fn(&CheckCtx<'_>, &RecorderData, &StoredMovement) -> Result<Option<Rate>>;

/// Where the rate comes from.
#[derive(Clone, Copy)]
pub enum RateOf {
    /// The movement itself carries the rate (an attribute, a dimension, a resource in basis
    /// points).
    Movement(fn(&StoredMovement) -> Option<Rate>),
    /// A norm of the legislation in percent (`18` → 0.18) on the date.
    NormPercent { code: &'static str, at: RateDate },
    /// A norm of the legislation as a fraction (`0.18`) on the date.
    NormFraction { code: &'static str, at: RateDate },
    /// The owner's function (the NBU rate of a currency, the rate of a community).
    Custom(RateFn),
}

/// How the amount is derived from the base.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Formula {
    /// `amount = round(base × rate, 2)` (a tax on top of its base, a currency at the rate).
    OfBase,
    /// `amount = round(base × rate / (1 + rate), 2)`: the base includes the amount (VAT in a
    /// gross amount).
    InGross,
}

impl Formula {
    /// The expected amount.
    pub fn expected(self, base: Decimal, rate: Decimal) -> Amount {
        match self {
            Formula::OfBase => Amount::new(base * rate),
            Formula::InGross => kernel::GrossAmount::from_amount(Amount::new(base))
                .split_vat(
                    kernel::Percent::from_fraction(rate),
                    kernel::Rounding::Kopeck,
                )
                .vat(),
        }
    }
}

/// The rounding a difference may have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tolerance {
    Exact,
    /// Up to this many kopecks.
    Kopecks(i64),
    /// Half a kopeck per row of the document (each row is rounded on its own), rounded up to a
    /// kopeck, at least one kopeck.
    HalfKopeckPerRow,
    /// Half a kopeck per document of a key ([`RateTimesBase::per_key`]: each document rounds its
    /// own part of the sum), rounded up to a kopeck, at least one kopeck; a document rule counts
    /// one document.
    HalfKopeckPerRecorder,
}

impl Tolerance {
    /// The allowed difference for a document of `rows` rows (for
    /// [`Tolerance::HalfKopeckPerRecorder`], for a key written by `rows` documents).
    pub fn allowed(self, rows: usize) -> Amount {
        match self {
            Tolerance::Exact => Amount::ZERO,
            Tolerance::Kopecks(k) => Amount::new(Decimal::new(k, 2)),
            Tolerance::HalfKopeckPerRow | Tolerance::HalfKopeckPerRecorder => {
                let half_kopecks = Decimal::from(rows.max(1)) * Decimal::new(5, 3);
                Amount::new(
                    half_kopecks
                        .round_dp_with_strategy(2, rust_decimal::RoundingStrategy::AwayFromZero),
                )
                .max_of(Amount::new(Decimal::new(1, 2)))
            }
        }
    }
}

/// What the finding's message is about.
#[derive(Debug, Clone)]
pub struct RateBreach<'a> {
    pub movement: &'a StoredMovement,
    pub rate: Rate,
    /// The base: an amount, a quantity or an integer resource.
    pub base: Exact,
    pub amount: Amount,
    pub expected: Amount,
    /// `amount − expected`.
    pub difference: Amount,
    /// The number of rows of the document ([`Tolerance::HalfKopeckPerRow`]).
    pub rows: Option<usize>,
}

/// The declaration of a rate rule (a constant). See the module documentation.
#[derive(Clone, Copy)]
pub struct RateTimesBase {
    pub code: &'static str,
    pub label: &'static str,
    pub norm: &'static str,
    pub register: &'static str,
    /// Only the movements of this part of a posting (`primary`: the document's own posting).
    pub part: Option<&'static str>,
    pub base: &'static str,
    pub amount: &'static str,
    pub rate: RateOf,
    pub formula: Formula,
    pub tolerance: Tolerance,
    /// The dimensions shown in the figures of a finding.
    pub dims: &'static [&'static str],
    /// Picks out the movements that carry no separate amount; they are not judged.
    pub skip: Option<fn(&StoredMovement) -> Result<bool>>,
    pub message: fn(&RateBreach<'_>) -> String,
    pub cause: &'static str,
    pub fix: &'static str,
    pub finish: Option<fn(Finding, &RateBreach<'_>) -> Finding>,
    /// The metadata; the template fills the kind and the register.
    pub meta: fn(RuleMeta) -> RuleMeta,
}

fn no_meta(m: RuleMeta) -> RuleMeta {
    m
}

fn default_message(b: &RateBreach<'_>) -> String {
    format!(
        "Сума {} за ставкою {} від бази {} — {} (різниця {})",
        b.amount, b.rate.code, b.base, b.expected, b.difference
    )
}

impl RateTimesBase {
    /// `amount = round(base × rate)` of the movements of `register`.
    pub const fn on(
        code: &'static str,
        label: &'static str,
        norm: &'static str,
        register: &'static str,
        base: &'static str,
        amount: &'static str,
        rate: RateOf,
    ) -> Self {
        RateTimesBase {
            code,
            label,
            norm,
            register,
            part: None,
            base,
            amount,
            rate,
            formula: Formula::OfBase,
            tolerance: Tolerance::Exact,
            dims: &[],
            skip: None,
            message: default_message,
            cause: "",
            fix: "",
            finish: None,
            meta: no_meta,
        }
    }

    pub const fn source(self, source: &'static str) -> Self {
        RateTimesBase {
            part: Some(source),
            ..self
        }
    }

    pub const fn formula(self, formula: Formula) -> Self {
        RateTimesBase { formula, ..self }
    }

    pub const fn tolerance(self, tolerance: Tolerance) -> Self {
        RateTimesBase { tolerance, ..self }
    }

    pub const fn dims(self, dims: &'static [&'static str]) -> Self {
        RateTimesBase { dims, ..self }
    }

    pub const fn skip(self, skip: fn(&StoredMovement) -> Result<bool>) -> Self {
        RateTimesBase {
            skip: Some(skip),
            ..self
        }
    }

    pub const fn message(self, message: fn(&RateBreach<'_>) -> String) -> Self {
        RateTimesBase { message, ..self }
    }

    pub const fn cause(self, cause: &'static str) -> Self {
        RateTimesBase { cause, ..self }
    }

    pub const fn fix(self, fix: &'static str) -> Self {
        RateTimesBase { fix, ..self }
    }

    pub const fn finish(self, finish: fn(Finding, &RateBreach<'_>) -> Finding) -> Self {
        RateTimesBase {
            finish: Some(finish),
            ..self
        }
    }

    pub const fn meta(self, meta: fn(RuleMeta) -> RuleMeta) -> Self {
        RateTimesBase { meta, ..self }
    }

    fn rate_of(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        m: &StoredMovement,
    ) -> Result<Option<Rate>> {
        let param = |code: &str, at: RateDate, percent: bool| -> Result<Option<Rate>> {
            let value = ctx
                .read
                .norm_version(code, at.of(m.moment.date))?
                .map(|p| super::norm_number::<Decimal>(&p))
                .transpose()?;
            Ok(value.map(|v| Rate {
                code: code.to_string(),
                value: Exact::new(if percent { v / Decimal::ONE_HUNDRED } else { v }),
            }))
        };
        match self.rate {
            RateOf::Movement(f) => Ok(f(m)),
            RateOf::NormPercent { code, at } => param(code, at, true),
            RateOf::NormFraction { code, at } => param(code, at, false),
            RateOf::Custom(f) => f(ctx, doc, m),
        }
    }
}

impl Invariant for RateTimesBase {
    fn code(&self) -> &str {
        self.code
    }

    fn label(&self) -> &str {
        self.label
    }

    fn norm(&self) -> &str {
        self.norm
    }

    fn declared_names(&self) -> super::super::DeclaredNames {
        let names = super::super::DeclaredNames::new().register(
            self.register,
            &[self.base, self.amount],
            self.dims,
        );
        match self.rate {
            RateOf::NormPercent { code, .. } | RateOf::NormFraction { code, .. } => {
                names.norms(&[code])
            }
            RateOf::Movement(_) | RateOf::Custom(_) => names,
        }
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        (self.meta)(RuleMeta::of(self).registers(&[self.register]))
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        // The row count of the document, read once and only when there is a difference to judge.
        let mut rows: Option<usize> = None;
        for m in doc
            .movements
            .iter()
            .filter(|m| m.register == self.register && self.part.is_none_or(|s| m.source == s))
        {
            let Some(rate) = self.rate_of(ctx, doc, m)? else {
                continue;
            };
            let (base, base_json) = resource_value(m, self.base);
            let amount = m.row.amount(self.amount)?;
            if let Some(skip) = self.skip
                && skip(m)?
            {
                continue;
            }
            let expected = self.formula.expected(base, rate.value.decimal());
            let difference = amount - expected;
            if difference.is_zero() {
                continue;
            }
            let per_row = self.tolerance == Tolerance::HalfKopeckPerRow;
            let n = if per_row {
                let n = match rows {
                    Some(r) => r,
                    None => {
                        let r = ctx
                            .read
                            .document_opt(&doc.id)?
                            // saturate: a recorder that is not a stored document has no table rows: the tolerance is that of zero rows
                            .map_or(0, |d| d.tables.values().map(Vec::len).sum());
                        rows = Some(r);
                        r
                    }
                };
                Some(n)
            } else {
                None
            };
            // saturate: without the per-row tolerance the count of rows is not used by `allowed`
            if difference.abs() <= self.tolerance.allowed(n.unwrap_or(0)) {
                continue;
            }
            let breach = RateBreach {
                movement: m,
                rate,
                base: Exact::new(base),
                amount,
                expected,
                difference,
                rows: n,
            };
            let mut details = Map::new();
            details.insert("register".into(), json!(self.register));
            for d in self.dims {
                details.insert(d.to_string(), json!(m.row.dim(d)));
            }
            details.insert("rate".into(), json!(breach.rate.code));
            details.insert(self.base.into(), base_json);
            details.insert(self.amount.into(), json!(amount));
            details.insert("expected".into(), json!(expected));
            details.insert("difference".into(), json!(difference));
            if let Some(n) = n {
                details.insert("rows".into(), json!(n));
            }
            let mut f = Finding::new((self.message)(&breach))
                .document(doc.id)
                .key(json!({"line": m.line_no, "rate": breach.rate.code}))
                .magnitude(difference.abs().decimal())
                .details(Value::Object(details));
            if !self.cause.is_empty() {
                f = f.cause(self.cause);
            }
            if !self.fix.is_empty() {
                f = f.fix(self.fix);
            }
            out.push(match self.finish {
                Some(finish) => finish(f, &breach),
                None => f,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn the_formulas_and_the_tolerances() {
        assert_eq!(
            Formula::InGross.expected(Decimal::new(12000, 2), Decimal::new(20, 2)),
            a("20.00")
        );
        assert_eq!(
            Formula::OfBase.expected(Decimal::new(1000, 0), Decimal::new(18, 2)),
            a("180.00")
        );
        assert_eq!(Tolerance::Exact.allowed(10), Amount::ZERO);
        assert_eq!(Tolerance::Kopecks(2).allowed(0), a("0.02"));
        // 1 row → 0,005 → 0,01; 3 rows → 0,015 → 0,02; 0 rows → at least 0,01
        assert_eq!(Tolerance::HalfKopeckPerRow.allowed(1), a("0.01"));
        assert_eq!(Tolerance::HalfKopeckPerRow.allowed(3), a("0.02"));
        assert_eq!(Tolerance::HalfKopeckPerRow.allowed(0), a("0.01"));
    }

    #[test]
    fn a_parameter_rate_is_taken_on_the_date_of_its_kind() {
        let d = NaiveDate::from_ymd_opt(2026, 2, 17).unwrap();
        assert_eq!(RateDate::Operation.of(d), d);
        assert_eq!(
            RateDate::PeriodStart.of(d),
            NaiveDate::from_ymd_opt(2026, 2, 1).unwrap()
        );
        assert_eq!(
            RateDate::PeriodEnd.of(d),
            NaiveDate::from_ymd_opt(2026, 2, 28).unwrap()
        );
    }
}
