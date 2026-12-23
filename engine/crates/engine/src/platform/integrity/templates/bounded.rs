//! Т4 `Bounded`: one aggregate within a multiple of another, `A ≤ k × B` or `A ≥ k × B` under the
//! same key, at a moment or for a document, declared as data. The aggregates ([`Aggregate`]) are a
//! balance or a turnover of a group of accounts on a side (by subconto kinds), a balance of a
//! resource of a register (by its dimensions) or a value the owner computes ([`Aggregate::Custom`]:
//! a catalog attribute, a table of a document, a count of employees). The multiplier ([`Factor`])
//! is 1, a constant, a norm of the legislation with an effective date (or a product of several: the
//! minimum wage × 167) or the owner's function. The moments are the owner's ([`Moments`]: the end
//! of a closed month, 31 December, the end of the area, [`area_end`]) or the document itself
//! ([`Bounded::per_document`]). The multiplier is taken on the date of the moment, or on the month
//! of a part of the key ([`Bound::at_key`]: the maximum ESV base of the month of action); a bound
//! may be the multiplier alone ([`Aggregate::Unit`]).
//!
//! A key of the subject (`A`) without the analytics (an entry without the subconto) is compared, as
//! [`Unkeyed`] says, with its own pool or with the whole bound (a reserve kept for a group is
//! compared with the whole receivable). For `A ≤ k × B` a negative `B` gives no room (the bound is
//! clamped at zero) and a key the subject does not have is not judged; for `A ≥ k × B` every key of
//! either side is judged (a minimum not accrued at all is a finding).
//!
//! A finding has the text of the declaration ([`Bounded::message`]), the key
//! `{bound, <kind>…, date}` for the differential check, the excess as its magnitude, the figures
//! (`subject`, `base`, `factor`, `limit`, `excess`), the cause, the fix and the link. The owner may
//! reshape it ([`Bounded::finish`]: a rule written before the template keeps the form of its key
//! and figures). A rule whose reads follow a setting of the program (a window of a search) declares
//! it ([`Bounded::settings`]): every finding names the settings and their values in
//! `details.settings` (sources of a trace `SETTING`), and the message and the finish see them
//! ([`BoundBreach::settings`]).
//!
//! The declarations: `engine.contra_not_exceeding_base` (13 ≤ 10–12 per fixed asset, 38 ≤ 36 + 37
//! per counterparty); the bound of [`super::BalanceSign::at_most`] is the same comparison with k =
//! 1 for a sign rule.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, NaiveDate};
use kernel::trace::Source;
use kernel::{Decimal, Exact, Id, MomentBound};
use serde_json::{Map, Value, json};

use super::super::meta::RuleMeta;
use super::super::{Area, CheckCtx, Finding, Invariant, InvariantKind, RecorderData};
use super::balance_sign::{Moments, SignMoment};
use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::platform::closing::Link;
use crate::platform::ledger::gl::AccountQuery;
use crate::platform::ledger::registers::{DimFilter, ResValue};

/// The values of the key of an aggregate (its subconto kinds or dimensions, in order). Rows without
/// the full key form one pool with every value empty.
pub type Key = Vec<String>;

/// Where a bound is judged.
#[derive(Debug, Clone, Copy)]
pub enum Scope<'a> {
    /// The balances of an organization at a moment of a state rule.
    Moment {
        org: &'a Id,
        moment: &'a SignMoment,
        area: &'a Area,
    },
    /// One recorder (a document rule): the balances at the end of its day.
    Document { doc: &'a RecorderData },
}

impl Scope<'_> {
    pub fn org(&self) -> Id {
        match self {
            Scope::Moment { org, .. } => **org,
            Scope::Document { doc } => doc.org,
        }
    }

    /// The day the bound is about.
    pub fn date(&self) -> NaiveDate {
        match self {
            Scope::Moment { moment, .. } => moment.date,
            Scope::Document { doc } => doc.date,
        }
    }

    /// The balances are taken at the end of [`Scope::date`].
    pub fn at(&self) -> MomentBound {
        MomentBound::end_of_day(self.date())
    }
}

/// The owner's aggregate: key → value.
pub type AggregateFn = fn(&CheckCtx<'_>, &Scope<'_>) -> Result<BTreeMap<Key, Decimal>>;

/// The settings of the program the reads of a rule follow, with their values
/// ([`Bounded::settings`]).
pub type SettingsFn = fn(&CheckCtx<'_>, &Scope<'_>) -> Result<Vec<Source>>;

/// The side of the balance or the turnover of an account aggregate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BookSide {
    /// Дт − Кт (a balance), the debit turnover.
    Debit,
    /// Кт − Дт (a balance), the credit turnover.
    Credit,
}

/// From when a turnover is summed up to the moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Since {
    MonthStart,
    QuarterStart,
    YearStart,
}

impl Since {
    fn first_day(self, date: NaiveDate) -> NaiveDate {
        let month = match self {
            Since::MonthStart => date.month(),
            Since::QuarterStart => (date.month() - 1) / 3 * 3 + 1,
            Since::YearStart => 1,
        };
        // saturate: day 1 of a month 1..=12 always exists; the default is never taken
        NaiveDate::from_ymd_opt(date.year(), month, 1).unwrap_or(date)
    }
}

/// One side of a bound.
#[derive(Clone, Copy)]
pub enum Aggregate {
    /// The balance of a group of accounts (with sub-accounts) on a side, by the values of the
    /// subconto kinds `by` (summed over the leaf accounts; found by kind, never by position).
    Balance {
        accounts: &'static [&'static str],
        side: BookSide,
        by: &'static [&'static str],
    },
    /// The turnover of a group of accounts on a side from [`Since`] to the moment.
    Turnover {
        accounts: &'static [&'static str],
        side: BookSide,
        since: Since,
        by: &'static [&'static str],
    },
    /// The balance of a resource (amount, quantity or integer) of a register by the dimensions
    /// `by`.
    Register {
        register: &'static str,
        resource: &'static str,
        by: &'static [&'static str],
    },
    /// Computed by the owner.
    Custom(AggregateFn),
    /// Computed by the owner, with named key parts
    /// (`Aggregate::Custom(f).by(&["employee", "month"])`), so that a multiplier on the date of a
    /// key part ([`Bound::at_key`]) finds the part by its name.
    CustomBy {
        f: AggregateFn,
        by: &'static [&'static str],
    },
    /// 1 for every key of the subject: the bound is the multiplier alone (the maximum ESV base
    /// of a month = its minimum wage × the multiple, [`Factor::Product`] on the date of the key).
    Unit,
}

impl Aggregate {
    /// The debit balance (Дт − Кт) of the accounts.
    pub const fn debit(accounts: &'static [&'static str]) -> Self {
        Aggregate::Balance {
            accounts,
            side: BookSide::Debit,
            by: &[],
        }
    }

    /// The credit balance (Кт − Дт) of the accounts.
    pub const fn credit(accounts: &'static [&'static str]) -> Self {
        Aggregate::Balance {
            accounts,
            side: BookSide::Credit,
            by: &[],
        }
    }

    /// The turnover of the accounts on `side` since `since`.
    pub const fn turnover(accounts: &'static [&'static str], side: BookSide, since: Since) -> Self {
        Aggregate::Turnover {
            accounts,
            side,
            since,
            by: &[],
        }
    }

    /// The balance of a resource of a register.
    pub const fn register(register: &'static str, resource: &'static str) -> Self {
        Aggregate::Register {
            register,
            resource,
            by: &[],
        }
    }

    /// The key of the aggregate: subconto kinds of an account aggregate, dimensions of a
    /// register, the names of the key parts of the owner's aggregate ([`Aggregate::CustomBy`]).
    pub const fn by(self, key: &'static [&'static str]) -> Self {
        match self {
            Aggregate::Balance { accounts, side, .. } => Aggregate::Balance {
                accounts,
                side,
                by: key,
            },
            Aggregate::Turnover {
                accounts,
                side,
                since,
                ..
            } => Aggregate::Turnover {
                accounts,
                side,
                since,
                by: key,
            },
            Aggregate::Register {
                register, resource, ..
            } => Aggregate::Register {
                register,
                resource,
                by: key,
            },
            Aggregate::Custom(f) | Aggregate::CustomBy { f, .. } => {
                Aggregate::CustomBy { f, by: key }
            }
            Aggregate::Unit => Aggregate::Unit,
        }
    }

    /// The key kinds or dimensions.
    pub fn key(&self) -> &'static [&'static str] {
        match self {
            Aggregate::Balance { by, .. }
            | Aggregate::Turnover { by, .. }
            | Aggregate::Register { by, .. }
            | Aggregate::CustomBy { by, .. } => by,
            Aggregate::Custom(_) | Aggregate::Unit => &[],
        }
    }

    /// The account groups of an account aggregate.
    pub fn accounts(&self) -> &'static [&'static str] {
        match self {
            Aggregate::Balance { accounts, .. } | Aggregate::Turnover { accounts, .. } => accounts,
            Aggregate::Register { .. }
            | Aggregate::Custom(_)
            | Aggregate::CustomBy { .. }
            | Aggregate::Unit => &[],
        }
    }

    fn register_code(&self) -> Option<&'static str> {
        match self {
            Aggregate::Register { register, .. } => Some(register),
            Aggregate::Balance { .. }
            | Aggregate::Turnover { .. }
            | Aggregate::Custom(_)
            | Aggregate::CustomBy { .. }
            | Aggregate::Unit => None,
        }
    }

    /// The values of the aggregate by key.
    pub fn values(&self, ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<BTreeMap<Key, Decimal>> {
        let org = scope.org();
        let mut out: BTreeMap<Key, Decimal> = BTreeMap::new();
        match *self {
            Aggregate::Balance { accounts, side, by } => {
                for group in accounts {
                    if ctx.chart.get(group).is_none() {
                        continue;
                    }
                    let q = AccountQuery::new(group).by_subconto(3);
                    for row in ctx.account_balance(&org, &q, scope.at())? {
                        let net = match side {
                            BookSide::Debit => row.net(),
                            BookSide::Credit => -row.net(),
                        };
                        *out.entry(subconto_key(ctx, &row.account, &row.sub, by))
                            .or_default() += net.decimal();
                    }
                }
            }
            Aggregate::Turnover {
                accounts,
                side,
                since,
                by,
            } => {
                let to = scope.date();
                for group in accounts {
                    if ctx.chart.get(group).is_none() {
                        continue;
                    }
                    let q = AccountQuery::new(group).by_subconto(3);
                    for row in ctx
                        .read
                        .account_turnovers(&org, &q, since.first_day(to), to)?
                    {
                        let v = match side {
                            BookSide::Debit => row.dr,
                            BookSide::Credit => row.cr,
                        };
                        *out.entry(subconto_key(ctx, &row.account, &row.sub, by))
                            .or_default() += v.decimal();
                    }
                }
            }
            Aggregate::Register {
                register,
                resource,
                by,
            } => {
                for row in ctx
                    .read
                    .balance(register, &org, scope.at(), &DimFilter::new(), by)?
                {
                    let mut key: Key = by
                        .iter()
                        // saturate: a row without a key dimension is the pool key (every value empty), as the next line makes it
                        .map(|d| row.dim(d).unwrap_or_default().to_string())
                        .collect();
                    if key.iter().any(String::is_empty) {
                        key = vec![String::new(); by.len()];
                    }
                    // A balance row carries every resource of the register, so a missing one means
                    // the declaration names a resource the register does not have.
                    let Some((_, v)) = row.values.iter().find(|(n, _)| n == resource) else {
                        return Err(crate::error::Error::internal(format!(
                            "правило рахує ресурс «{resource}», якого немає в регістрі «{register}»"
                        )));
                    };
                    let value = match v {
                        ResValue::Amount(a) => a.decimal(),
                        ResValue::Qty(q) => q.decimal(),
                        ResValue::Int(i) => Decimal::from(*i),
                    };
                    *out.entry(key).or_default() += value;
                }
            }
            Aggregate::Custom(f) | Aggregate::CustomBy { f, .. } => return f(ctx, scope),
            // `judge` gives 1 to every key of the subject
            Aggregate::Unit => {}
        }
        Ok(out)
    }

    /// The label of the `i`-th key part (the subconto kind, the register dimension).
    fn key_label(&self, ctx: &CheckCtx<'_>, i: usize) -> String {
        let Some(part) = self.key().get(i) else {
            return String::new();
        };
        match self {
            Aggregate::Register { register, .. } => ctx
                .read
                .app()
                .register_def(register)
                // saturate: the label is only text of the finding; an unknown register already failed `values` (`balance` reads its definition with `?`)
                .ok()
                .and_then(|d| {
                    d.dims
                        .iter()
                        .find(|x| x.name == *part)
                        .map(|x| x.label.clone())
                })
                .unwrap_or_else(|| part.to_string()),
            Aggregate::Balance { .. }
            | Aggregate::Turnover { .. }
            | Aggregate::Custom(_)
            | Aggregate::CustomBy { .. }
            | Aggregate::Unit => ctx
                .read
                .app()
                .subconto_kind(part)
                .map_or_else(|| part.to_string(), |k| k.label.clone()),
        }
    }
}

/// The key of a leaf row by subconto kinds; a row without the full key gets the pool key (every
/// value empty).
fn subconto_key(
    ctx: &CheckCtx<'_>,
    account: &str,
    sub: &[Option<String>; 3],
    kinds: &[&str],
) -> Key {
    let leaf = ctx.chart.get(account);
    let key: Key = kinds
        .iter()
        .map(|k| {
            leaf.and_then(|a| a.subconto_index(k))
                .and_then(|i| sub[i].clone())
                // saturate: a leaf without the subconto kind or with an empty value is the pool key (every value empty)
                .unwrap_or_default()
        })
        .collect();
    if key.iter().any(String::is_empty) {
        vec![String::new(); kinds.len()]
    } else {
        key
    }
}

/// The first day of the month of a key part: a period `YYYY-MM` or a date.
fn month_start(v: &str) -> Option<NaiveDate> {
    let p = v
        .parse::<kernel::Period>()
        // saturate: a key part is a month `YYYY-MM` or a date; another value is not a month (`None`, the caller takes the date of the bound)
        .ok()
        // saturate: a key part is a month `YYYY-MM` or a date; another value is not a month (`None`, the caller takes the date of the bound)
        .or_else(|| v.parse::<NaiveDate>().ok().map(kernel::Period::of))?;
    Some(p.first_day())
}

/// The multiplier `k`.
#[derive(Clone, Copy)]
pub enum Factor {
    One,
    Fixed(Decimal),
    /// A norm of the legislation in force on the date of the bound (`params` with an effective
    /// date). If it is not defined, the bound is not judged (template Т11 `NormPresent` reports
    /// it).
    Norm(&'static str),
    /// The product of parameters on the date (the minimum wage on 1 January × 167 is the
    /// owner's [`Factor::Custom`]: the dates differ).
    Product(&'static [&'static str]),
    /// The owner's multiplier on the date; `None` means the bound is not judged.
    Custom(fn(&ReadCtx<'_>, NaiveDate) -> Result<Option<Decimal>>),
}

impl Factor {
    /// The multiplier on `date`, or `None` if it is not defined.
    pub fn on(&self, ctx: &ReadCtx<'_>, date: NaiveDate) -> Result<Option<Decimal>> {
        let param = |code: &str| -> Result<Option<Decimal>> {
            ctx.norm_version(code, date)?
                .map(|p| super::norm_number::<Decimal>(&p))
                .transpose()
        };
        match self {
            Factor::One => Ok(Some(Decimal::ONE)),
            Factor::Fixed(k) => Ok(Some(*k)),
            Factor::Norm(code) => param(code),
            Factor::Product(codes) => {
                let mut k = Decimal::ONE;
                for code in *codes {
                    let Some(v) = param(code)? else {
                        return Ok(None);
                    };
                    k *= v;
                }
                Ok(Some(k))
            }
            Factor::Custom(f) => f(ctx, date),
        }
    }
}

/// `A ≤ k × B` or `A ≥ k × B`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relation {
    AtMost,
    AtLeast,
}

/// What a key of the subject without the analytics is compared with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unkeyed {
    /// Compared with the pool of the bound without the analytics (the same key).
    Pool,
    /// Compared with the whole bound, the sum over every key (for `A ≤`, of the positive values): a
    /// reserve kept for a group of debtors against the whole receivable.
    AgainstTotal,
}

/// One comparison of a rule.
#[derive(Clone, Copy)]
pub struct Bound {
    /// How the texts name the subject («13», «утримання»).
    pub name: &'static str,
    /// How the texts name the bound («10, 11, 12»).
    pub limit_name: &'static str,
    pub subject: Aggregate,
    pub limit: Aggregate,
    pub relation: Relation,
    pub factor: Factor,
    pub unkeyed: Unkeyed,
    /// If set, the multiplier is taken on the first day of the month of this part of the subject's
    /// key (a period `YYYY-MM` or a date: the month of action of a tax), not on the date of the
    /// moment ([`Bound::at_key`]).
    pub factor_at: Option<&'static str>,
}

impl Bound {
    /// `subject ≤ limit` (k = 1).
    pub const fn at_most(subject: Aggregate, limit: Aggregate) -> Self {
        Bound {
            name: "",
            limit_name: "",
            subject,
            limit,
            relation: Relation::AtMost,
            factor: Factor::One,
            unkeyed: Unkeyed::Pool,
            factor_at: None,
        }
    }

    /// `subject ≥ limit` (k = 1).
    pub const fn at_least(subject: Aggregate, limit: Aggregate) -> Self {
        Bound {
            relation: Relation::AtLeast,
            ..Bound::at_most(subject, limit)
        }
    }

    /// The multiplier.
    pub const fn times(self, factor: Factor) -> Self {
        Bound { factor, ..self }
    }

    /// Takes the multiplier on the first day of the month given by the subject's key part `part`
    /// instead of the date of the moment: a state rule judges every month of the area at one
    /// moment, but each month has its own bound. A key without a date in the part (the pool) takes
    /// the date of the moment.
    pub const fn at_key(self, part: &'static str) -> Self {
        Bound {
            factor_at: Some(part),
            ..self
        }
    }

    /// See [`Unkeyed`].
    pub const fn unkeyed(self, unkeyed: Unkeyed) -> Self {
        Bound { unkeyed, ..self }
    }

    /// Sets how the texts name the subject and the bound.
    pub const fn named(self, name: &'static str, limit_name: &'static str) -> Self {
        Bound {
            name,
            limit_name,
            ..self
        }
    }
}

/// A part of the key of a breach.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyPart {
    /// The subconto kind or the register dimension.
    pub kind: String,
    /// Its name («Основний засіб»).
    pub label: String,
    /// The value (an id, a code); empty for the pool without the analytics.
    pub value: String,
    /// The display name of the value (empty for the pool).
    pub name: String,
}

/// What the finding's message is about.
#[derive(Clone)]
pub struct BoundBreach<'a> {
    pub bound: &'a Bound,
    /// The position of the bound in the declaration.
    pub index: usize,
    pub scope: Scope<'a>,
    pub key: Vec<KeyPart>,
    /// `A` (an amount, a quantity or a number of days, whatever the bound measures).
    pub subject: Exact,
    /// `B` (for `A ≤` without the analytics against the total: the total of the positive values).
    pub base: Exact,
    /// `k`.
    pub factor: Exact,
    /// `k × B` (for `A ≤`: not below zero).
    pub limit: Exact,
    /// How far `A` is beyond the limit (> 0).
    pub excess: Exact,
    /// The settings of the program the reads of the rule followed ([`Bounded::settings`]).
    pub settings: &'a [Source],
}

impl BoundBreach<'_> {
    /// Whether the key is the pool without the analytics.
    pub fn unkeyed(&self) -> bool {
        self.key.iter().all(|k| k.value.is_empty())
    }
}

/// The moments of a state rule: a single one, the end of the area (`area.to`, or the whole database
/// when the area is open). The findings then carry the date of the area.
pub fn area_end(_ctx: &CheckCtx<'_>, _org: &Id, area: &Area) -> Result<Vec<SignMoment>> {
    Ok(vec![SignMoment {
        date: area.to.unwrap_or_else(far_future),
        document: None,
        label: String::new(),
    }])
}

/// The date that stands for the whole database ([`area_end`] without `area.to`).
fn far_future() -> NaiveDate {
    // saturate: 31 December of kernel::MAX_YEAR is a valid date; the default is never taken
    NaiveDate::from_ymd_opt(kernel::MAX_YEAR, 12, 31).unwrap_or(NaiveDate::MAX)
}

/// The declaration of a bound rule (a constant: `pub const RULE: Bounded = Bounded::state(…)…`).
/// See the module documentation.
#[derive(Clone, Copy)]
pub struct Bounded {
    pub code: &'static str,
    pub label: &'static str,
    pub norm: &'static str,
    pub bounds: &'static [Bound],
    /// The moments of a state rule; `None` for a document rule, which judges every recorder the
    /// index gives (declare its registers or accounts in [`Bounded::meta`]).
    pub moments: Option<Moments>,
    pub message: fn(&BoundBreach<'_>) -> String,
    pub cause: &'static str,
    pub fix: &'static str,
    /// What a finding links to; `None` for the document of the moment (or of the document rule).
    pub link: Option<fn(&BoundBreach<'_>) -> Link>,
    /// Reshapes the finding the template made, so that a rule written before the template keeps its
    /// key and figures.
    pub finish: Option<fn(Finding, &BoundBreach<'_>) -> Finding>,
    /// The settings of the program that the aggregates read, with their values (`Source::Setting`).
    /// They are read once per scope and named in every finding (`details.settings`).
    pub settings: Option<SettingsFn>,
    /// The metadata (norms, level, gate, outcome, cases); the template fills the kind and what
    /// the aggregates read.
    pub meta: fn(RuleMeta) -> RuleMeta,
}

fn no_meta(m: RuleMeta) -> RuleMeta {
    m
}

fn default_message(b: &BoundBreach<'_>) -> String {
    let rel = match b.bound.relation {
        Relation::AtMost => "більше за межу",
        Relation::AtLeast => "менше за мінімум",
    };
    format!(
        "{} {} {rel} {} ({})",
        b.bound.name,
        b.subject.decimal().normalize(),
        b.limit.decimal().normalize(),
        b.bound.limit_name
    )
}

impl Bounded {
    /// A state rule judged at the `moments` of the owner.
    pub const fn state(
        code: &'static str,
        label: &'static str,
        norm: &'static str,
        moments: Moments,
    ) -> Self {
        Bounded {
            code,
            label,
            norm,
            bounds: &[],
            moments: Some(moments),
            message: default_message,
            cause: "",
            fix: "",
            link: None,
            finish: None,
            settings: None,
            meta: no_meta,
        }
    }

    /// A document rule: the bounds are judged for each recorder.
    pub const fn per_document(code: &'static str, label: &'static str, norm: &'static str) -> Self {
        Bounded {
            moments: None,
            ..Bounded::state(code, label, norm, area_end)
        }
    }

    /// The comparisons of the rule.
    pub const fn bounds(self, bounds: &'static [Bound]) -> Self {
        Bounded { bounds, ..self }
    }

    pub const fn message(self, message: fn(&BoundBreach<'_>) -> String) -> Self {
        Bounded { message, ..self }
    }

    pub const fn cause(self, cause: &'static str) -> Self {
        Bounded { cause, ..self }
    }

    pub const fn fix(self, fix: &'static str) -> Self {
        Bounded { fix, ..self }
    }

    pub const fn link(self, link: fn(&BoundBreach<'_>) -> Link) -> Self {
        Bounded {
            link: Some(link),
            ..self
        }
    }

    pub const fn finish(self, finish: fn(Finding, &BoundBreach<'_>) -> Finding) -> Self {
        Bounded {
            finish: Some(finish),
            ..self
        }
    }

    /// The settings of the program the reads of the rule follow (see the module documentation).
    pub const fn settings(self, settings: SettingsFn) -> Self {
        Bounded {
            settings: Some(settings),
            ..self
        }
    }

    pub const fn meta(self, meta: fn(RuleMeta) -> RuleMeta) -> Self {
        Bounded { meta, ..self }
    }

    /// The findings of every bound in a scope.
    fn judge(&self, ctx: &CheckCtx<'_>, scope: Scope<'_>, out: &mut Vec<Finding>) -> Result<()> {
        let date = scope.date();
        let settings = match self.settings {
            Some(read) => read(ctx, &scope)?,
            None => Vec::new(),
        };
        for (index, bound) in self.bounds.iter().enumerate() {
            let at = bound
                .factor_at
                .and_then(|part| bound.subject.key().iter().position(|k| *k == part));
            let mut factors: BTreeMap<NaiveDate, Option<Decimal>> = BTreeMap::new();
            let mut factor_on = |d: NaiveDate| -> Result<Option<Decimal>> {
                if let Some(f) = factors.get(&d) {
                    return Ok(*f);
                }
                let f = bound.factor.on(&ctx.read, d)?;
                factors.insert(d, f);
                Ok(f)
            };
            if bound.factor_at.is_none() && factor_on(date)?.is_none() {
                continue;
            }
            let unit = matches!(bound.limit, Aggregate::Unit);
            let subject = bound.subject.values(ctx, &scope)?;
            let limit = bound.limit.values(ctx, &scope)?;
            let at_most = bound.relation == Relation::AtMost;
            let total: Decimal = limit
                .values()
                .map(|v| if at_most { (*v).max(Decimal::ZERO) } else { *v })
                .sum();
            let keys: BTreeSet<&Key> = if at_most {
                subject.keys().collect()
            } else {
                subject.keys().chain(limit.keys()).collect()
            };
            for key in keys {
                let day = at
                    .and_then(|i| key.get(i))
                    .and_then(|v| month_start(v))
                    // saturate: a key without a month part is judged on the date of the bound
                    .unwrap_or(date);
                let Some(factor) = factor_on(day)? else {
                    continue;
                };
                // saturate: a key the subject has no value for has the value 0 (it is a key of the limit only)
                let a = subject.get(key).copied().unwrap_or_default();
                let pool = key.iter().all(String::is_empty);
                let b = if unit {
                    Decimal::ONE
                } else if pool && bound.unkeyed == Unkeyed::AgainstTotal {
                    total
                } else {
                    // saturate: a key the limit has no value for is limited by 0
                    let b = limit.get(key).copied().unwrap_or_default();
                    if at_most { b.max(Decimal::ZERO) } else { b }
                };
                let k_b = b * factor;
                let excess = match bound.relation {
                    Relation::AtMost => a - k_b,
                    Relation::AtLeast => k_b - a,
                };
                if excess <= Decimal::ZERO {
                    continue;
                }
                let parts: Vec<KeyPart> = key
                    .iter()
                    .enumerate()
                    .map(|(i, v)| KeyPart {
                        kind: bound
                            .subject
                            .key()
                            .get(i)
                            .map(|s| s.to_string())
                            // saturate: the key and its declaration have the same length; a part beyond it has no kind
                            .unwrap_or_default(),
                        label: bound.subject.key_label(ctx, i),
                        value: v.clone(),
                        name: if v.is_empty() {
                            String::new()
                        } else {
                            ctx.name(v)
                        },
                    })
                    .collect();
                let breach = BoundBreach {
                    bound,
                    index,
                    scope,
                    key: parts,
                    subject: Exact::new(a),
                    base: Exact::new(b),
                    factor: Exact::new(factor),
                    limit: Exact::new(k_b),
                    excess: Exact::new(excess),
                    settings: &settings,
                };
                out.push(self.finding(&breach));
            }
        }
        Ok(())
    }

    fn finding(&self, b: &BoundBreach<'_>) -> Finding {
        let mut key = Map::new();
        key.insert("bound".into(), json!(b.index));
        for part in &b.key {
            key.insert(part.kind.clone(), json!(part.value));
        }
        key.insert("date".into(), json!(b.scope.date()));
        let mut f = Finding::new((self.message)(b))
            .key(Value::Object(key.clone()))
            .magnitude(b.excess.decimal())
            .details(json!({
                "key": Value::Object(key),
                "subject": b.subject,
                "base": b.base,
                "factor": b.factor,
                "limit": b.limit,
                "excess": b.excess,
            }));
        if !self.cause.is_empty() {
            f = f.cause(self.cause);
        }
        if !self.fix.is_empty() {
            f = f.fix(self.fix);
        }
        match b.scope {
            Scope::Moment { moment, .. } => {
                if moment.date != far_future() {
                    f = f.at(moment.date);
                }
                if let Some(d) = moment.document {
                    f = f.document(d).link(Link::Document { id: d });
                }
            }
            Scope::Document { doc } => f = f.document(doc.id),
        }
        if let Some(link) = self.link {
            f = f.link(link(b));
        }
        let mut f = match self.finish {
            Some(finish) => finish(f, b),
            None => f,
        };
        // Added after the finish, so that a rule that writes its own figures names the settings
        // too.
        if !b.settings.is_empty()
            && let Some(d) = f.details.as_object_mut()
        {
            d.insert("settings".into(), json!(b.settings));
        }
        f
    }
}

impl Invariant for Bounded {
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
        let mut names = super::super::DeclaredNames::new();
        for b in self.bounds {
            for a in [&b.subject, &b.limit] {
                names = match *a {
                    Aggregate::Balance { accounts, by, .. }
                    | Aggregate::Turnover { accounts, by, .. } => {
                        names.accounts(accounts).subconto(by)
                    }
                    Aggregate::Register {
                        register,
                        resource,
                        by,
                    } => names.register(register, &[resource], by),
                    // The owner's aggregate names the parts of its own key.
                    Aggregate::Custom(_) | Aggregate::CustomBy { .. } | Aggregate::Unit => names,
                };
            }
            names = match b.factor {
                Factor::Norm(code) => names.norms(&[code]),
                Factor::Product(codes) => names.norms(codes),
                Factor::One | Factor::Fixed(_) | Factor::Custom(_) => names,
            };
        }
        names
    }

    fn kind(&self) -> InvariantKind {
        if self.moments.is_some() {
            InvariantKind::State
        } else {
            InvariantKind::Document
        }
    }

    /// A document rule declares what its aggregates read, so the index of the commit check runs it
    /// only for the recorders that write them; a state rule is not indexed and declares only what
    /// its owner says.
    fn meta(&self) -> RuleMeta {
        let mut accounts: Vec<&str> = Vec::new();
        let mut registers: Vec<&str> = Vec::new();
        if self.moments.is_none() {
            for b in self.bounds {
                for a in [&b.subject, &b.limit] {
                    for acc in a.accounts() {
                        if !accounts.contains(acc) {
                            accounts.push(acc);
                        }
                    }
                    if let Some(r) = a.register_code()
                        && !registers.contains(&r)
                    {
                        registers.push(r);
                    }
                }
            }
        }
        let m = RuleMeta::of(self);
        let m = if accounts.is_empty() {
            m
        } else {
            m.accounts(&accounts)
        };
        let m = if registers.is_empty() {
            m
        } else {
            m.registers(&registers)
        };
        (self.meta)(m)
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let Some(moments) = self.moments else {
            return Ok(());
        };
        for moment in moments(ctx, org, area)? {
            self.judge(
                ctx,
                Scope::Moment {
                    org,
                    moment: &moment,
                    area,
                },
                out,
            )?;
        }
        Ok(())
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        if self.moments.is_some() {
            return Ok(());
        }
        self.judge(ctx, Scope::Document { doc }, out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn a_turnover_starts_at_the_month_the_quarter_or_the_year() {
        let d = day(2026, 8, 17);
        assert_eq!(Since::MonthStart.first_day(d), day(2026, 8, 1));
        assert_eq!(Since::QuarterStart.first_day(d), day(2026, 7, 1));
        assert_eq!(Since::YearStart.first_day(d), day(2026, 1, 1));
        assert_eq!(
            Since::QuarterStart.first_day(day(2026, 3, 31)),
            day(2026, 1, 1)
        );
    }

    #[test]
    fn the_key_and_the_side_are_set_by_the_builders() {
        let a = Aggregate::credit(&["13"]).by(&["fixed_asset"]);
        assert_eq!(a.key(), &["fixed_asset"]);
        assert_eq!(a.accounts(), &["13"]);
        let b = Bound::at_most(a, Aggregate::debit(&["10"]).by(&["fixed_asset"]))
            .times(Factor::Fixed(Decimal::new(5, 1)))
            .unkeyed(Unkeyed::AgainstTotal)
            .named("13", "10");
        assert_eq!(b.relation, Relation::AtMost);
        assert_eq!(b.unkeyed, Unkeyed::AgainstTotal);
        assert!(matches!(b.factor, Factor::Fixed(k) if k == Decimal::new(5, 1)));
        let r = Aggregate::register("payroll", "amount").by(&["employee"]);
        assert_eq!(r.register_code(), Some("payroll"));
    }
}
