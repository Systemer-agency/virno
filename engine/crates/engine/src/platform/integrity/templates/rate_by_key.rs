//! Т5 `RateTimesBase` per key (`RateTimesBase::per_key`): a state rule,
//! `Σ amount = round(Σ base × rate)`, over the base and amount sums of a register under a key of
//! its dimensions across **every** document through the end of the area. Several documents write
//! the taxes of a month of an employee (the separate accruals of the month and the monthly payroll,
//! which records the rest of the base and «the tax of the month less what the others withheld»; a
//! later document corrects an earlier month of action), so the equality holds for the sum of the
//! key, not for one movement. Each document rounds its own part: the tolerance is half a kopeck per
//! document of the key ([`Tolerance::HalfKopeckPerRecorder`]).
//!
//! The declaration: the register, the base and the amount, the key (`employee`, `tax`,
//! `actionPeriod`), the dimension of the period of the rate (its month: the rate of a parameter is
//! taken on its first day, and only the keys of the months in the area are judged), the values of
//! the dimensions a rule judges (`tax` = `pdfo`), where the rate comes from ([`KeyRateOf`]: a
//! parameter, or the owner's function of the key, such as the rate of a person with a disability or
//! the regime of Дія Сіті), the formula and the tolerance. A finding has the key `{<dims>…}`, the
//! excess as its magnitude, the date of the last day of the month and the figures
//! `{register, <dims>…, rate, base, amount, expected, difference, documents}`; the owner may
//! reshape it ([`RateTimesBaseByKey::finish`]).
//!
//! The declarations: `payroll.pdfo_rate`, `payroll.military_levy_rate`, `payroll.esv_rate`.

use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDate;
use kernel::{Amount, Decimal, Id, MomentBound, Period};
use serde_json::{Map, Value, json};

use super::super::meta::RuleMeta;
use super::super::{Area, CheckCtx, Finding, Invariant, InvariantKind};
use super::rate_times_base::{Formula, Rate, RateTimesBase, Tolerance};
use crate::error::Result;
use crate::platform::ledger::registers::{DimFilter, MovementQuery, ResValue};

/// A key of the sums: the values of the key dimensions (in the order of the declaration; an
/// absent value is empty) and the month of the period dimension.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct RateKey {
    pub dims: Vec<(&'static str, String)>,
    pub period: Option<Period>,
}

impl RateKey {
    /// The value of a key dimension; `None` if it is not in the key or is empty.
    pub fn dim(&self, name: &str) -> Option<&str> {
        self.dims
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v.as_str())
            .filter(|v| !v.is_empty())
    }

    /// The value of a reference dimension as an id (`None` if blank). Text that is not an id means
    /// a damaged database and is an error naming the dimension ([`crate::stored_id`]).
    pub fn id(&self, name: &str) -> Result<Option<Id>> {
        crate::stored_id(self.dim(name), &format!("вимір «{name}» регістра"))
    }
}

/// The sums of a key: (base, amount, the documents that wrote it).
type KeySums = BTreeMap<RateKey, (Amount, Amount, BTreeSet<Id>)>;

/// The owner's rate for a key (`None` if the key is not judged).
pub type KeyRateFn = fn(&CheckCtx<'_>, &Id, &RateKey) -> Result<Option<Rate>>;

/// Where the rate of a key comes from.
#[derive(Clone, Copy)]
pub enum KeyRateOf {
    /// A norm of the legislation in percent, taken on the first day of the key's month.
    NormPercent(&'static str),
    /// A norm of the legislation as a fraction, taken on the first day of the key's month.
    NormFraction(&'static str),
    /// The owner's function of the key.
    Custom(KeyRateFn),
}

/// What the finding's message is about.
#[derive(Debug, Clone)]
pub struct KeyRateBreach<'a> {
    pub org: Id,
    pub key: &'a RateKey,
    /// The key dimension values by name, in their order (the display name for a reference, the code
    /// itself for a code).
    pub names: Vec<String>,
    pub rate: Rate,
    pub base: Amount,
    pub amount: Amount,
    pub expected: Amount,
    /// `amount − expected`.
    pub difference: Amount,
    /// The documents that wrote the key.
    pub documents: usize,
}

/// The declaration of a rate rule per key (a constant, `RateTimesBase::per_key(…)…`). See the
/// module documentation.
#[derive(Clone, Copy)]
pub struct RateTimesBaseByKey {
    pub code: &'static str,
    pub label: &'static str,
    pub norm: &'static str,
    pub register: &'static str,
    pub base: &'static str,
    pub amount: &'static str,
    pub rate: KeyRateOf,
    /// The dimensions of the key.
    pub key: &'static [&'static str],
    /// The dimension that holds the key's month (a period `YYYY-MM` or a date).
    pub period_dim: Option<&'static str>,
    /// Only the movements with these values of dimensions.
    pub when: &'static [(&'static str, &'static str)],
    pub formula: Formula,
    pub tolerance: Tolerance,
    pub message: fn(&KeyRateBreach<'_>) -> String,
    pub cause: &'static str,
    pub finish: Option<fn(Finding, &KeyRateBreach<'_>) -> Finding>,
    /// The metadata; the template fills the kind and the register.
    pub meta: fn(RuleMeta) -> RuleMeta,
}

fn no_meta(m: RuleMeta) -> RuleMeta {
    m
}

fn default_message(b: &KeyRateBreach<'_>) -> String {
    format!(
        "{}: сума {} за ставкою {} від бази {} — {} (різниця {})",
        b.names.join(", "),
        b.amount,
        b.rate.code,
        b.base,
        b.expected,
        b.difference
    )
}

impl RateTimesBase {
    /// `Σ amount = round(Σ base × rate)` for the movements of `register` per key, over every
    /// document (a state rule).
    pub const fn per_key(
        code: &'static str,
        label: &'static str,
        norm: &'static str,
        register: &'static str,
        base: &'static str,
        amount: &'static str,
        rate: KeyRateOf,
    ) -> RateTimesBaseByKey {
        RateTimesBaseByKey {
            code,
            label,
            norm,
            register,
            base,
            amount,
            rate,
            key: &[],
            period_dim: None,
            when: &[],
            formula: Formula::OfBase,
            tolerance: Tolerance::HalfKopeckPerRecorder,
            message: default_message,
            cause: "",
            finish: None,
            meta: no_meta,
        }
    }
}

impl RateTimesBaseByKey {
    pub const fn key(self, key: &'static [&'static str]) -> Self {
        RateTimesBaseByKey { key, ..self }
    }

    pub const fn period_dim(self, dim: &'static str) -> Self {
        RateTimesBaseByKey {
            period_dim: Some(dim),
            ..self
        }
    }

    pub const fn when(self, when: &'static [(&'static str, &'static str)]) -> Self {
        RateTimesBaseByKey { when, ..self }
    }

    pub const fn formula(self, formula: Formula) -> Self {
        RateTimesBaseByKey { formula, ..self }
    }

    pub const fn tolerance(self, tolerance: Tolerance) -> Self {
        RateTimesBaseByKey { tolerance, ..self }
    }

    pub const fn message(self, message: fn(&KeyRateBreach<'_>) -> String) -> Self {
        RateTimesBaseByKey { message, ..self }
    }

    pub const fn cause(self, cause: &'static str) -> Self {
        RateTimesBaseByKey { cause, ..self }
    }

    pub const fn finish(self, finish: fn(Finding, &KeyRateBreach<'_>) -> Finding) -> Self {
        RateTimesBaseByKey {
            finish: Some(finish),
            ..self
        }
    }

    pub const fn meta(self, meta: fn(RuleMeta) -> RuleMeta) -> Self {
        RateTimesBaseByKey { meta, ..self }
    }

    fn rate_of(&self, ctx: &CheckCtx<'_>, org: &Id, key: &RateKey) -> Result<Option<Rate>> {
        let param = |code: &str, percent: bool| -> Result<Option<Rate>> {
            let Some(p) = key.period else {
                return Ok(None);
            };
            let value = ctx
                .read
                .norm_version(code, p.first_day())?
                .map(|v| super::norm_number::<Decimal>(&v))
                .transpose()?;
            Ok(value.map(|v| Rate {
                code: code.to_string(),
                value: kernel::Exact::new(if percent { v / Decimal::ONE_HUNDRED } else { v }),
            }))
        };
        match self.rate {
            KeyRateOf::NormPercent(code) => param(code, true),
            KeyRateOf::NormFraction(code) => param(code, false),
            KeyRateOf::Custom(f) => f(ctx, org, key),
        }
    }

    /// The sums of the keys: (base, amount, the documents).
    fn sums(&self, ctx: &CheckCtx<'_>, org: &Id, area: &Area) -> Result<KeySums> {
        // saturate: an open area is checked to the last representable day
        let bound = area.to.map_or(
            MomentBound::end_of_day(far_future()),
            MomentBound::end_of_day,
        );
        let mut filter = DimFilter::new();
        for (d, v) in self.when {
            filter = filter.eq(d, v);
        }
        let mut out = KeySums::new();
        for m in ctx.read.movements(
            &MovementQuery::new(self.register, *org)
                .filter(filter)
                .through(bound),
        )? {
            let period = match self.period_dim {
                Some(d) => match m.row.dim(d).and_then(period_of) {
                    Some(p) => Some(p),
                    None => continue,
                },
                None => None,
            };
            if let Some(p) = period
                && !in_area(area, p)
            {
                continue;
            }
            let key = RateKey {
                dims: self
                    .key
                    .iter()
                    // saturate: an empty key dimension is the empty part of the key
                    .map(|d| (*d, m.row.dim(d).unwrap_or_default().to_string()))
                    .collect(),
                period,
            };
            let signed = |v: Amount| if m.sign < 0 { -v } else { v };
            let base = signed(amount_of(&m.row.values, self.base));
            let amount = signed(m.row.amount(self.amount)?);
            let s = out.entry(key).or_default();
            s.0 += base;
            s.1 += amount;
            s.2.insert(m.recorder_id);
        }
        Ok(out)
    }
}

/// A resource as an amount (for a quantity or an integer, its value).
fn amount_of(values: &[(String, ResValue)], resource: &str) -> Amount {
    match values.iter().find(|(n, _)| n == resource).map(|(_, v)| *v) {
        Some(ResValue::Amount(a)) => a,
        Some(ResValue::Qty(q)) => Amount::new(q.decimal()),
        Some(ResValue::Int(i)) => Amount::new(Decimal::from(i)),
        None => Amount::ZERO,
    }
}

/// The month of a period dimension: `YYYY-MM` or a date.
fn period_of(v: &str) -> Option<Period> {
    v.parse::<Period>()
        // saturate: a period dimension is a month `YYYY-MM` or a date; another value is no period, and the caller skips that movement
        .ok()
        // saturate: a period dimension is a month `YYYY-MM` or a date; another value is no period, and the caller skips that movement
        .or_else(|| v.parse::<NaiveDate>().ok().map(Period::of))
}

/// Whether the month overlaps the area.
fn in_area(area: &Area, p: Period) -> bool {
    area.from.is_none_or(|f| p.last_day() >= f) && area.to.is_none_or(|t| p.first_day() <= t)
}

fn far_future() -> NaiveDate {
    // saturate: 31 December of kernel::MAX_YEAR is a valid date; the default is never taken
    NaiveDate::from_ymd_opt(kernel::MAX_YEAR, 12, 31).unwrap_or(NaiveDate::MAX)
}

impl Invariant for RateTimesBaseByKey {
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
        let mut dims: Vec<&'static str> = self.key.to_vec();
        dims.extend(self.period_dim);
        dims.extend(self.when.iter().map(|(d, _)| *d));
        let names = super::super::DeclaredNames::new().register(
            self.register,
            &[self.base, self.amount],
            &dims,
        );
        match self.rate {
            KeyRateOf::NormPercent(code) | KeyRateOf::NormFraction(code) => names.norms(&[code]),
            KeyRateOf::Custom(_) => names,
        }
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        (self.meta)(RuleMeta::of(self).registers(&[self.register]))
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        for (key, (base, amount, recorders)) in self.sums(ctx, org, area)? {
            if base.is_zero() && amount.is_zero() {
                continue;
            }
            let Some(rate) = self.rate_of(ctx, org, &key)? else {
                continue;
            };
            let expected = self.formula.expected(base.decimal(), rate.value.decimal());
            let difference = amount - expected;
            if difference.abs() <= self.tolerance.allowed(recorders.len()) {
                continue;
            }
            let names: Vec<String> = key
                .dims
                .iter()
                .map(|(_, v)| {
                    if v.is_empty() {
                        String::new()
                    } else {
                        ctx.name(v)
                    }
                })
                .collect();
            let breach = KeyRateBreach {
                org: *org,
                key: &key,
                names,
                rate,
                base,
                amount,
                expected,
                difference,
                documents: recorders.len(),
            };
            let mut k = Map::new();
            let mut details = Map::new();
            details.insert("register".into(), json!(self.register));
            for (d, v) in &key.dims {
                k.insert(d.to_string(), json!(v));
                details.insert(d.to_string(), json!(v));
            }
            details.insert("rate".into(), json!(breach.rate.value));
            details.insert("base".into(), json!(base));
            details.insert("amount".into(), json!(amount));
            details.insert("expected".into(), json!(expected));
            details.insert("difference".into(), json!(difference));
            details.insert("documents".into(), json!(breach.documents));
            let mut f = Finding::new((self.message)(&breach))
                .key(Value::Object(k))
                .magnitude(difference.abs().decimal())
                .details(Value::Object(details));
            if let Some(p) = key.period {
                f = f.at(p.last_day());
            }
            if !self.cause.is_empty() {
                f = f.cause(self.cause);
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

    #[test]
    fn the_month_of_a_key_is_a_period_or_a_date() {
        let march: Period = "2026-03".parse().unwrap();
        assert_eq!(period_of("2026-03"), Some(march));
        assert_eq!(period_of("2026-03-17"), Some(march));
        assert_eq!(period_of(""), None);
        let area = Area {
            org: None,
            from: NaiveDate::from_ymd_opt(2026, 3, 15),
            to: NaiveDate::from_ymd_opt(2026, 4, 10),
        };
        assert!(in_area(&area, march));
        assert!(in_area(&area, "2026-04".parse().unwrap()));
        assert!(!in_area(&area, "2026-05".parse().unwrap()));
        assert!(!in_area(&area, "2026-02".parse().unwrap()));
    }

    #[test]
    fn half_a_kopeck_per_document() {
        // 1 document → 0,005 → 0,01; 3 → 0,015 → 0,02
        let a = |s: &str| s.parse::<Amount>().unwrap();
        assert_eq!(Tolerance::HalfKopeckPerRecorder.allowed(1), a("0.01"));
        assert_eq!(Tolerance::HalfKopeckPerRecorder.allowed(3), a("0.02"));
    }
}
