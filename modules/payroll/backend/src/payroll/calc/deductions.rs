//! Deductions from wages: the document `payroll.deduction_order` («Утримання з працівника») and
//! their calculation in the monthly payroll.
//!
//! * Bases: the net of the month (accrued − PDFO − military levy, ст. 70 Закону № 1404-VIII:
//!   deductions are taken from the wages after taxes); the alimony base is the income of the kinds
//!   of Перелік № 146 (`alimonyBase`) minus the taxes attributable to it.
//! * Alimony as a share (ст. 183 СК) or as a fixed sum (ст. 184 СК) is not less than the guaranteed
//!   minimum of 50 % of the subsistence minimum for a child of the respective age (абз. 2 ч. 2
//!   ст. 182 СК; the subsistence minimum comes from ст. 7 of the budget law) when the court
//!   decision says so.
//! * The order and the limits are in [`crate::payroll::domain::rules::limit_deductions`] (ст. 128
//!   КЗпП; ст. 70 Закону № 1404-VIII): 70 % of the net with alimony, otherwise 50 %; current
//!   alimony first, then arrears, then other writs, then deductions by the employer's order
//!   (ст. 127 КЗпП, ≤ 20 %); voluntary deductions (trade union dues, loans) without a limit. The
//!   shares are the parameters `deduction_limit_*` on the last day of the month
//!   ([`crate::payroll::model::rates::deduction_limits`]).
//! * What does not fit is carried to the next months: register `payroll.deductions` (due and
//!   withheld by order); the remaining debt of an arrears, a loan or a damage is the total minus
//!   everything withheld before.
//!
//! The calculation builder ([`kernel::trace::Calc`]; rules `payroll.deduction_base`,
//! `payroll.alimony`, `payroll.union_dues`, `payroll.deduction_limits` of
//! [`crate::payroll::explain::deductions`]) computes the base, the amount due and the amount
//! withheld of each line: the same arithmetic gives the number of the line and, while a save
//! records, its trace (the net after the taxes, the share and the guaranteed minimum of the
//! children, the limit that cut the claim and what is carried to the next month).
//!
//! Postings of the monthly payroll: Dt 661 — Ct 685 (alimony, writs, trade union dues; the
//! recipient as the counterparty), Ct 377 (loan repayment; the employee as the counterparty), Ct
//! 372 (unspent travel advance, ст. 127 КЗпП; minus on the register `accountable` of the employee),
//! Ct 375 (damage, ст. 136 КЗпП).

use kernel::Percent;
use std::collections::{BTreeMap, HashMap};

use engine::explain::{Explain, Subject};
use engine::prelude::*;
use kernel::trace::{Calc, Cell, DocRef, Reason, Source, Trace, TraceTable, Unit, Val};
use rust_decimal_macros::dec;

use crate::hr::Employee;
use crate::hr::age_on;
use crate::payroll::calc::taxes::{EmployeeTaxes, IncomeSums};
use crate::payroll::calc::{AccrualRow, Env, T_ACCRUALS, T_DEDUCTIONS, T_TAXES};
use crate::payroll::documents::deduction_order::*;
use crate::payroll::documents::deduction_order::{DeductionKind, DeductionMethod};
use crate::payroll::documents::interim::{InterimDoc, InterimTaxes};
use crate::payroll::documents::payroll_accrual::model::DeductionLineRow;
use crate::payroll::documents::salary_payment::T_PAYMENTS;
use crate::payroll::domain::rules::deductions::deduction_reasons as r;
use crate::payroll::domain::rules::taxes::non_negative_t;
use crate::payroll::domain::rules::{self, DeductionClaim, DeductionGroup};
use crate::payroll::explain::deductions as rule;
use crate::payroll::model::catalogs::accrual_kind::Kinds;
use crate::payroll::model::norms;
use crate::payroll::model::rates::Rates;
use crate::payroll::registers::payroll_accruals::history_bound;
use crate::payroll::registers::payroll_deductions::{DEDUCTIONS_REGISTER, DeductionMove};
use engine::acc;
use engine::kinds;
use engine::typed::{Account, AnyDocRef, FieldSet, Ref, RegisterRecord, TypedRow};
use kernel::Share;

mod base;
mod from_date;
mod interim;
mod part_month;
mod post;
mod traces;
use base::{paid_ahead, payment_base};
use from_date::{FromBases, PaymentInputs};
pub use interim::compute_interim;
pub use post::{post, post_interim};
pub use traces::put_traces;
use traces::{debt_due_trace, rest_due_trace, withheld_trace};

/// The group of a deduction kind; a row without a kind is a voluntary deduction, as it always was
/// (a code that does not read is the error of the reader).
pub(crate) fn group_of(kind: Option<DeductionKind>) -> DeductionGroup {
    match kind {
        Some(kind) => kind.group(),
        None => DeductionGroup::Voluntary,
    }
}

/// Credit account of a deduction kind ([`DeductionKind::account`]; without a kind — 685).
pub(crate) fn account_of(kind: Option<DeductionKind>) -> &'static str {
    match kind {
        Some(kind) => kind.account().code(),
        None => acc::OTHER_CREDITORS.code(),
    }
}

/// A posted deduction order.
#[derive(Debug, Clone, PartialEq)]
pub struct DeductionOrder {
    pub id: Id,
    pub number: String,
    pub date: chrono::NaiveDate,
    pub version: i64,
    pub employee: Id,
    pub kind: DeductionKind,
    pub method: DeductionMethod,
    pub recipient: Option<Id>,
    pub contract: Option<Id>,
    pub from: chrono::NaiveDate,
    pub to: Option<chrono::NaiveDate>,
    /// The «Частка» field: a common fraction kept exactly (ст. 183 СК).
    pub share: Option<kernel::Fraction>,
    pub percent: Option<Percent>,
    pub amount: Amount,
    pub debt_total: Amount,
    pub min_guaranteed: bool,
    pub children: Vec<chrono::NaiveDate>,
    /// The day the employee was notified of a damage order (ст. 136 КЗпП).
    pub notified_on: Option<chrono::NaiveDate>,
    /// The arrears of alimony the executor calculated: the date and the sum, by date (Закон
    /// № 1404-VIII, ст. 71 ч. 3, 4).
    pub executor_debts: Vec<ExecutorDebt>,
}

/// A calculation of the arrears by the executor: a row of [`EXECUTOR_DEBTS`].
#[derive(Debug, Clone, PartialEq)]
pub struct ExecutorDebt {
    /// The row of the table (the source of the operand of a trace).
    pub row: usize,
    pub as_of: chrono::NaiveDate,
    pub debt: Amount,
}

impl DeductionOrder {
    fn read(d: &Document) -> Result<Option<Self>> {
        // As a draft: an order without its employee or start is not applied (the posting requires
        // them).
        let h = DeductionOrderHeader::read_draft(&d.header).strict()?;
        let (Some(employee), Some(from), Some(kind), Some(method)) =
            (h.employee, h.start_date, h.kind, h.method)
        else {
            return Ok(None);
        };
        let children = d
            .table_draft(CHILDREN)
            .strict()?
            .into_iter()
            .filter_map(|r| r.birth_date)
            .collect();
        let mut executor_debts: Vec<ExecutorDebt> = d
            .table_draft(EXECUTOR_DEBTS)
            .strict()?
            .into_iter()
            .enumerate()
            .filter_map(|(row, r)| {
                Some(ExecutorDebt {
                    row,
                    as_of: r.as_of?,
                    // saturate: a blank sum of a calculation is «заборгованості немає» — the default of the field
                    debt: r.debt_amount.unwrap_or_default(),
                })
            })
            .collect();
        executor_debts.sort_by_key(|e| e.as_of);
        Ok(Some(DeductionOrder {
            id: d.id,
            number: d.number.clone(),
            date: d.date,
            version: d.version,
            employee: employee.id(),
            kind,
            method,
            recipient: h.recipient.map(|r| r.id()),
            contract: h.contract.map(|c| c.id()),
            from,
            to: h.end_date,
            share: h.share,
            percent: h.percent.map(|p| Percent::new(p.decimal())),
            // saturate: an order without a fixed amount or percent of this method deducts 0 here; its method decides the sum
            amount: h.amount.unwrap_or_default(),
            // saturate: an order without a fixed amount or percent of this method deducts 0 here; its method decides the sum
            debt_total: h.debt_total.unwrap_or_default(),
            min_guaranteed: h.min_guaranteed.is_some_and(|b| b),
            children,
            notified_on: h.notified_on,
            executor_debts,
        }))
    }

    /// An order field as the source of a trace operand.
    fn source(&self, field: &str) -> Source {
        Source::document_field(
            DocRef::new(self.id, DEDUCTION_DOC, self.number.clone(), self.date)
                .version(self.version),
            field,
        )
    }

    /// The order itself as the source of an operand, for the numerator and the denominator of the
    /// «Частка» field: the field keeps the fraction as the text «1/3», not either number.
    fn source_doc(&self) -> Source {
        Source::document(
            DocRef::new(self.id, DEDUCTION_DOC, self.number.clone(), self.date)
                .version(self.version),
        )
    }

    fn active_in(&self, p: Period) -> bool {
        self.from <= p.last_day() && self.to.is_none_or(|t| p.first_day() <= t)
    }
}

/// Posted deduction orders of the employees `employees` of an organization active in a month:
/// their orders by the index of the parties, in the order of the books.
pub fn active_orders(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    employees: &[Id],
    p: Period,
) -> Result<Vec<DeductionOrder>> {
    let docs =
        crate::queries::page::posted_of_parties(ctx, org, &[DEDUCTION_DOC], employees, None, None)?;
    let mut out = Vec::new();
    for d in &docs {
        if let Some(o) = DeductionOrder::read(d)?
            && o.active_in(p)
            && employees.contains(&o.employee)
        {
            out.push(o);
        }
    }
    Ok(out)
}

/// A deduction of the month in the payroll document (table `deductions`).
#[derive(Debug, Clone, PartialEq)]
pub struct DeductionLine {
    pub employee: Id,
    pub order: Id,
    pub kind: String,
    pub recipient: Option<Id>,
    pub contract: Option<Id>,
    pub account: Account,
    /// Base of the calculation (net or alimony base, accrued wages for trade union dues).
    pub base: Amount,
    /// Due for the month (without the carried shortfall).
    pub due: Amount,
    /// Shortfall of previous months carried to this one.
    pub carried: Amount,
    /// What the separate payments of the month withheld under the order (the monthly
    /// payroll's line only); `withheld` is the rest of the month's amount.
    pub interim_withheld: Amount,
    pub withheld: Amount,
    /// Remaining debt after this month (debt kinds) or shortfall carried further.
    pub remaining: Amount,
    pub note: String,
    /// Traces of the line's fields (`base`, `due`, `withheld`) while recording is on
    /// ([`put_traces`]); not part of the row.
    pub traces: Vec<(&'static str, Trace)>,
}

impl DeductionLine {
    /// The row of the table `deductions` (a fresh row, as the payroll always wrote it).
    pub fn to_row(&self) -> Row {
        let f = DeductionLineRow::F;
        let mut r = Row::new();
        r.write(f.employee, Ref::new(self.employee));
        r.write(f.order, engine::typed::Link::new(self.order));
        r.write_opt(f.kind, DeductionKind::parse(&self.kind));
        r.write_opt(f.recipient, self.recipient.map(Ref::new));
        r.write_opt(f.contract, self.contract.map(Ref::new));
        r.write(f.account, self.account.clone());
        r.write(f.base, self.base);
        r.write(f.due, self.due);
        if !self.carried.is_zero() {
            r.write(f.carried, self.carried);
        }
        if !self.interim_withheld.is_zero() {
            r.write(f.interim_withheld, self.interim_withheld);
        }
        r.write(f.withheld, self.withheld);
        if !self.remaining.is_zero() {
            r.write(f.remaining, self.remaining);
        }
        if !self.note.is_empty() {
            r.write(f.note, self.note.clone());
        }
        r
    }

    /// The line of a stored row; `None` for an incomplete row (no employee or no order); a damaged
    /// value gives an error naming its field.
    pub fn from_row(r: &Row) -> Result<Option<Self>> {
        let f = DeductionLineRow::F;
        let (Some(employee), Some(order)) = (r.read(f.employee)?, r.read(f.order)?) else {
            return Ok(None);
        };
        Ok(Some(DeductionLine {
            employee: employee.id(),
            order: order.id(),
            // A deduction row without a kind has an empty kind code: no kind of the posting matches
            // it (`post.rs`).
            kind: r.read_code(f.kind)?,
            recipient: r.read(f.recipient)?.map(|c| c.id()),
            contract: r.read(f.contract)?.map(|c| c.id()),
            // A row the payroll wrote has the account of its kind; a row without one reads as no
            // account.
            // saturate: a blank account is no account (`Account::NONE`)
            account: r.read(f.account)?.unwrap_or(Account::NONE),
            base: r.read_or_default(f.base)?,
            due: r.read_or_default(f.due)?,
            carried: r.read_or_default(f.carried)?,
            interim_withheld: r.read_or_default(f.interim_withheld)?,
            withheld: r.read_or_default(f.withheld)?,
            remaining: r.read_or_default(f.remaining)?,
            note: r.read_or_default(f.note)?,
            traces: Vec::new(),
        }))
    }
}

/// The movements of the deductions register of one order of `employee` visible at `bound`: a read
/// by the key of the register (the employee is its lead dimension; the form of a payment reads
/// them).
pub(crate) fn order_movements(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    employee: Ref<kinds::Employee>,
    order: Ref<DeductionOrder>,
    bound: MomentBound,
) -> Result<Vec<StoredMovement>> {
    let key = RegKey::of(employee).eq(DeductionMove::F.order.name(), order);
    ctx.key_movements(DEDUCTIONS_REGISTER, org, &key, None, Some(bound))
}

/// What was due and withheld for an order before a document, without the movements of the documents
/// `skip` (for the monthly payroll: the separate payments of its month, whose part it counts on its
/// own).
fn history(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    employee: Ref<kinds::Employee>,
    order: Ref<DeductionOrder>,
    bound: MomentBound,
    exclude: Option<AnyDocRef>,
    skip: &[Id],
) -> Result<(Amount, Amount)> {
    let months = history_by_month(ctx, org, employee, order, bound, exclude, skip)?;
    Ok(months
        .values()
        .fold((Amount::ZERO, Amount::ZERO), |(due, withheld), m| {
            (due + m.0, withheld + m.1)
        }))
}

/// [`history`] by the months of the deductions: what was due and withheld in each.
fn history_by_month(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    employee: Ref<kinds::Employee>,
    order: Ref<DeductionOrder>,
    bound: MomentBound,
    exclude: Option<AnyDocRef>,
    skip: &[Id],
) -> Result<BTreeMap<Period, (Amount, Amount)>> {
    let list = order_movements(ctx, org, employee, order, bound)?;
    let mut out: BTreeMap<Period, (Amount, Amount)> = BTreeMap::new();
    for m in list.into_iter().filter(|m| {
        exclude.is_none_or(|x| m.recorder_id != x.id()) && !skip.contains(&m.recorder_id)
    }) {
        let s = |a: Amount| if m.sign < 0 { -a } else { a };
        let r = DeductionMove::from_reg_row(&m.row)?;
        let month = out.entry(r.action_period).or_default();
        month.0 += s(r.due);
        month.1 += s(r.withheld);
    }
    Ok(out)
}

/// The balance of an order of alimony before month `p` ([`rules::AlimonyBalance`]) by its months
/// `history` and the calculations of the executor: a calculation «станом на» a day replaces the
/// balance of the months ended by that day (Закон № 1404-VIII, ст. 71 ч. 3, 4), the later months
/// go on from its sum. The second value — the calculation the balance goes on from.
fn alimony_balance<'o>(
    o: &'o DeductionOrder,
    history: &BTreeMap<Period, (Amount, Amount)>,
    p: Period,
) -> (rules::AlimonyBalance, Option<&'o ExecutorDebt>) {
    // The last calculation that covers only months ended before `p`: one as of the first day of `p`
    // too, the executor dates it by the day it is made.
    let calculated = o
        .executor_debts
        .iter()
        .rev()
        .find(|e| e.as_of <= p.first_day());
    let start = match calculated {
        Some(e) => rules::AlimonyBalance::calculated(e.debt),
        None => rules::AlimonyBalance::default(),
    };
    let balance = history
        .iter()
        .filter(|(m, _)| calculated.is_none_or(|e| e.as_of < m.last_day()))
        .fold(start, |b, (_, (due, withheld))| b.after(*due, *withheld));
    (balance, calculated)
}

/// The subsistence minimum for a child of that age on a date (ст. 182 ч. 2 СК), with its sources;
/// `None` if the child is not a minor on that date.
fn child_minimum(
    ctx: &dyn engine::BoundedReads,
    birth: chrono::NaiveDate,
    on: chrono::NaiveDate,
) -> Result<Option<ChildMinimum>> {
    let age = age_on(birth, on);
    // A child till the age of majority (ст. 6, 180 СК): the norm `payroll.alimony_child_age`.
    let majority = i64::from(norms::ALIMONY_CHILD_AGE.on(ctx, on)?);
    if !(0..majority).contains(&i64::from(age)) {
        return Ok(None);
    }
    // ч. 2 ст. 1 Закону № 966-XIV: «дітей віком до 6 років; дітей віком від 6 до 18 років»
    let split = norms::SUBSISTENCE_CHILD_AGE_SPLIT.on(ctx, on)?;
    let key = if i64::from(age) < i64::from(split) {
        norms::SUBSISTENCE_MIN_CHILD_0_6
    } else {
        norms::SUBSISTENCE_MIN_CHILD_6_18
    };
    let pm = key.on(ctx, on)?;
    // абз. 2 ч. 2 ст. 182 СК: the share of the subsistence minimum in force on the date
    let (share, share_source) = norms::sourced_on(ctx, norms::ALIMONY_MIN_SHARE_OF_PM, on)?;
    Ok(Some(ChildMinimum {
        birth,
        age,
        pm,
        pm_source: norms::source(ctx, key, on),
        share: share.value(),
        share_source,
    }))
}

/// The guaranteed minimum of alimony for one child ([`child_minimum`]).
struct ChildMinimum {
    birth: chrono::NaiveDate,
    age: i32,
    pm: Amount,
    pm_source: Source,
    share: Decimal,
    share_source: Source,
}

/// The guaranteed minimum of alimony for the children of an order (абз. 2 ч. 2 ст. 182 СК):
/// `round2(pm × share)` summed over each minor child, with the trace table `children`.
fn alimony_minimum_t(c: &mut Calc, children: &[ChildMinimum]) -> Val {
    if c.is_on() {
        c.table(|| {
            let mut t = TraceTable::new("children")
                .column("birthDate", Unit::Date)
                .column("age", Unit::Count)
                .column("subsistenceMin", Unit::Money)
                .column("minimum", Unit::Money);
            for ch in children {
                t.push_row([
                    Cell::from(ch.birth),
                    Cell::from(ch.age),
                    Cell::from(ch.pm),
                    Cell::from(ch.pm.mul_dec(ch.share)),
                ]);
            }
            t
        });
    }
    let parts: Vec<Val> = children
        .iter()
        .map(|ch| {
            let pm = c.amount("childSubsistenceMin", ch.pm, || ch.pm_source.clone());
            let share = c.rate("minShare", ch.share, || ch.share_source.clone());
            let v = c.mul(&pm, &share);
            c.money(&v)
        })
        .collect();
    match parts.as_slice() {
        [] => c.amount("zero", Amount::ZERO, Source::Constant),
        [one] => one.clone(),
        many => {
            let s = c.sum(many);
            c.as_unit(s, Unit::Money)
        }
    }
}

/// The share of an order in a share of the earnings: the field «Частка» (a common fraction), or
/// the percent of the order as the share.
#[derive(Debug, Clone, Copy)]
pub(crate) enum OrderShare {
    Fraction(kernel::Fraction),
    Percent(kernel::Percent),
}

/// The share of an order for alimony as a share; a missing share is an error (ч. 1 ст. 183 СК: the
/// court sets it, the law has no share «by default»).
pub(crate) fn share_of(o: &DeductionOrder) -> Result<OrderShare> {
    match (o.share, o.percent) {
        (Some(f), _) => Ok(OrderShare::Fraction(f)),
        (None, Some(p)) => Ok(OrderShare::Percent(kernel::Percent::new(p.value()))),
        (None, None) => Err(Error::business(format!(
            "Утримання № {} від {}: аліменти часткою — у документі не вказано ні частки, ні відсотка заробітку (ч. 1 ст. 183 СК)",
            o.number,
            kernel::format_date_ua(o.date)
        ))),
    }
}

impl OrderShare {
    /// The share for the accountant: `1/3`, `30 %`.
    pub(crate) fn text(self) -> String {
        match self {
            OrderShare::Fraction(f) => f.format_ua(),
            OrderShare::Percent(p) => p.format_ua(),
        }
    }

    /// The alimony share of `base` ([`rules::alimony_share_t`]): for a fraction, the base × its
    /// numerator ÷ its denominator with one rounding; for a percent, ÷ 100.
    pub(crate) fn alimony_t(
        self,
        cd: &mut Calc,
        o: &DeductionOrder,
        base: &Val,
        minimum: Option<&Val>,
    ) -> Result<(Val, bool)> {
        Ok(match self {
            OrderShare::Fraction(f) => {
                let num = cd.coef("shareNumerator", f.num().into(), || o.source_doc());
                let den = cd.coef("shareDenominator", f.den().into(), || o.source_doc());
                rules::alimony_share_t(
                    cd,
                    base,
                    rules::Portion::Fraction {
                        num: &num,
                        den: &den,
                    },
                    minimum,
                )
            }
            // Uses the percent of the document as the share: percent / 100.
            OrderShare::Percent(p) => {
                let pct = cd.percent("percent", p.value(), || o.source("percent"));
                let hundred = cd.constant("hundred", dec!(100), Unit::Coef);
                let v = cd.div(&pct, &hundred).ok_or_else(|| {
                    Error::internal("аліменти: відсоток не ділиться на 100".to_string())
                })?;
                let k = cd.as_unit(v, Unit::Coef);
                rules::alimony_share_t(cd, base, rules::Portion::Coef(&k), minimum)
            }
        })
    }
}

/// The address of a field in row `i` of the `taxes` table of the document.
fn tax_field(i: usize, field: &str) -> Source {
    Source::field(format!("{T_TAXES}/{i}/{field}"))
}

/// An employee's accrued wages of the month (`accrued` of the `taxes` row plus the accruals of the
/// month's separate documents): an operand or their sum.
fn accrued_t(c: &mut Calc, t: &EmployeeTaxes) -> Val {
    let i = t.row;
    let own = c.amount("accrued", t.accrued, || tax_field(i, "accrued"));
    if t.other_accrued.is_zero() {
        return own;
    }
    let other = c.amount("otherAccrued", t.other_accrued, || {
        tax_field(i, "otherAccrued")
    });
    c.add(&own, &other)
}

/// An employee's PDFO and military levy of the month (this document and the separate documents of
/// the month) as operands, the fields of the `taxes` row.
fn taxes_t(c: &mut Calc, t: &EmployeeTaxes) -> Vec<Val> {
    let i = t.row;
    vec![
        c.amount("pdfo", t.pdfo, || tax_field(i, "pdfo")),
        c.amount("otherPdfo", t.other_pdfo, || tax_field(i, "otherPdfo")),
        c.amount("militaryLevy", t.military_levy, || {
            tax_field(i, "militaryLevy")
        }),
        c.amount("otherMilitaryLevy", t.other_military_levy, || {
            tax_field(i, "otherMilitaryLevy")
        }),
    ]
}

/// An employee's net of the month (rule `payroll.deduction_base`): accrued less PDFO and the
/// military levy.
fn employee_net_t(c: &mut Calc, t: &EmployeeTaxes) -> Val {
    let accrued = accrued_t(c, t);
    let taxes = taxes_t(c, t);
    rules::net_t(c, &accrued, &taxes)
}

/// An employee's taxable income of the month, in which the alimony base takes its share of the
/// taxes: the PDFO base, not above the accrued wages, or the accrued wages without a PDFO base.
fn taxable_t(
    c: &mut Calc,
    t: &EmployeeTaxes,
    sums: &IncomeSums,
    rows: &[AccrualRow],
    emp: Id,
) -> Val {
    if !sums.pdfo_base.is_positive() {
        return accrued_t(c, t);
    }
    let i = t.row;
    let pb = c.amount("pdfoBase", sums.pdfo_base, || {
        if sums.pdfo_base == t.pdfo_base {
            tax_field(i, "pdfoBase")
        } else {
            Source::rows(
                T_ACCRUALS,
                rows.iter().filter(|r| r.employee == emp).count(),
            )
            .filter("employee", emp)
        }
    });
    let acc = accrued_t(c, t);
    if acc.decimal() < pb.decimal() {
        c.min(&pb, &acc)
    } else {
        pb
    }
}

/// A debt whose monthly part is a share or a percentage of the income (alimony arrears «у розмірі …
/// відсотків» set by the resolution of the executor, Інструкція № 512/5 розд. X п. 3): the claim is
/// that share or percentage of the base, not more than what is left of the debt.
fn debt_of_income(o: &DeductionOrder) -> bool {
    matches!(o.method, DeductionMethod::Share | DeductionMethod::Percent)
}

/// The limits in force as values with their sources (the parameters `deduction_limit_*`).
fn limit_vals(
    c: &mut Calc,
    ctx: &dyn engine::BoundedReads,
    limits: &rules::DeductionLimits,
    date: chrono::NaiveDate,
    alimony: bool,
) -> rules::LimitVals {
    let mut rate = |code: &'static str, param: engine::norms::Norm<Share>, v: Share| {
        c.rate(code, v.value(), || norms::source(ctx, param, date))
    };
    rules::LimitVals {
        general: rate(
            "generalLimit",
            norms::DEDUCTION_LIMIT_GENERAL,
            limits.general,
        ),
        writs_total: rate(
            "writsLimit",
            norms::DEDUCTION_LIMIT_WRITS_TOTAL,
            limits.writs_total,
        ),
        damage: rate("damageLimit", norms::DEDUCTION_LIMIT_DAMAGE, limits.damage),
        ceiling: if alimony {
            rate(
                "alimonyLimit",
                norms::DEDUCTION_LIMIT_ALIMONY,
                limits.alimony,
            )
        } else {
            rate(
                "writsLimit",
                norms::DEDUCTION_LIMIT_WRITS_TOTAL,
                limits.writs_total,
            )
        },
        alimony,
    }
}

/// The parameters of the deduction limits.
pub const GENERAL_LIMIT: &str = norms::DEDUCTION_LIMIT_GENERAL.code();
pub const WRITS_LIMIT: &str = norms::DEDUCTION_LIMIT_WRITS_TOTAL.code();
pub const ALIMONY_LIMIT: &str = norms::DEDUCTION_LIMIT_ALIMONY.code();
/// The limit of each writ on the compensation of a damage to health (абз. 2 ч. 2 ст. 70
/// Закону № 1404-VIII), a dated norm of the module
/// ([`crate::payroll::model::rates::deduction_limits`]).
pub const DAMAGE_LIMIT: &str = norms::DEDUCTION_LIMIT_DAMAGE.code();

/// What a deduction line computes before the limits: the base, the amount due and their traces, and
/// the claim of the month.
struct LineDue<'a> {
    order: &'a DeductionOrder,
    base: Amount,
    base_trace: Option<Trace>,
    due: Amount,
    /// The trace of the amount due (`payroll.alimony`, `payroll.union_dues`), with its own subject.
    due_trace: Option<(&'static str, Trace)>,
    /// The amount due shown inline in the trace of the withheld amount when it has no trace of its
    /// own: an order in percent of the net.
    due_percent: Option<Decimal>,
    /// A debt as a share or a percentage of the income (alimony arrears, [`debt_of_income`]): that
    /// share or percentage of the base (the claim is not more than what is left of the debt) and
    /// the trace of a share (`payroll.alimony`).
    income_due: Option<(Amount, Option<Trace>)>,
    carried: Amount,
    remaining_before: Amount,
    /// What was due under the order before (the payroll's history of earlier months): the operand
    /// of the trace of the carried shortfall ([`carried_trace`]).
    prev_due: Amount,
    prev_withheld: Amount,
    /// The balance of the current alimony before the month and the calculation of the executor it
    /// goes on from ([`alimony_balance`]); `None`: another deduction, a separate payment.
    balance: Option<(rules::AlimonyBalance, Option<&'a ExecutorDebt>)>,
    /// What the separate payments of the month withheld under the order.
    interim_withheld: Amount,
    note: String,
    /// The order of a damage waits for its execution (ч. 2 ст. 136 КЗпП): the day of the notice
    /// and the first day it may be executed.
    waits: Option<(chrono::NaiveDate, chrono::NaiveDate)>,
}

/// The month's deductions for the employees whose taxes were computed.
pub fn compute(
    env: &Env<'_>,
    doc: &Document,
    p: Period,
    rows: &[AccrualRow],
    interim: &[InterimDoc],
    taxes: &HashMap<Id, EmployeeTaxes>,
    rates: &Rates,
) -> Result<Vec<DeductionLine>> {
    let with_taxes: Vec<Id> = taxes.keys().copied().collect();
    let orders = active_orders(env.ctx, &env.org, &with_taxes, p)?;
    if orders.is_empty() {
        return Ok(Vec::new());
    }
    let ex = env.ctx.explain();
    let policy = env.policy(p)?;
    // The option of the policy and the date of its record (the source of a trace).
    let union_policy_from = if ex.is_on() {
        let record = env.ctx.policy_record(&env.org, p.last_day())?;
        // The edition that set the option (its value is read by the typed reader).
        record.set_from::<crate::model::policy::PayrollPolicy>(
            crate::model::policy::PayrollPolicy::F
                .union_dues_percent
                .name(),
        )
    } else {
        None
    };
    // ст. 128 КЗпП limits each payment of wages: the shares in force at the end of the month
    let limits = crate::payroll::model::rates::deduction_limits(env.ctx, p.last_day())?;
    let bound = history_bound(doc);
    // Collects what the separate payments of the month (a vacation, a dismissal, a vacation
    // compensation) withheld under each order: the payroll computes the month's amount from the
    // whole income of the month and withholds only the rest.
    let mut interim_parts: HashMap<Id, Vec<(DocRef, usize, Amount)>> = HashMap::new();
    for d in interim {
        for (j, l) in d.deductions.iter().enumerate() {
            interim_parts.entry(l.order).or_default().push((
                DocRef::new(d.id, d.doc_type.clone(), d.number.clone(), d.date),
                j,
                l.withheld,
            ));
        }
    }
    let interim_withheld: HashMap<Id, Amount> = interim_parts
        .iter()
        .map(|(o, parts)| (*o, parts.iter().map(|p| p.2).sum()))
        .collect();
    // The history of an order before the month's separate payments: their part is
    // `interim_withheld`.
    let interim_ids: Vec<Id> = interim.iter().map(|d| d.id).collect();
    // Reads the wages of the month paid before the payroll (an advance entered by hand).
    let ahead = paid_ahead(env.ctx, doc, p)?;
    let mut out = Vec::new();
    let mut employees: Vec<Id> = Vec::new();
    for o in &orders {
        if taxes.contains_key(&o.employee) && !employees.contains(&o.employee) {
            employees.push(o.employee);
        }
    }
    for emp in employees {
        let t = &taxes[&emp];
        let mut sums = IncomeSums::of(&env.kinds, rates, rows, &emp)?;
        let mut alimony_rows = rows
            .iter()
            .filter(|r| r.employee == emp && in_alimony_base(env, r))
            .count();
        for d in interim {
            for r in d.rows.iter().filter(|r| r.employee == emp) {
                sums.add(env.kinds.require(&r.kind)?, r, rates);
                alimony_rows += usize::from(in_alimony_base(env, r));
            }
        }
        let accrued = t.accrued + t.other_accrued;
        let withheld_taxes = t.pdfo + t.other_pdfo + t.military_levy + t.other_military_levy;
        // Computes the net of the month, the base of the limits (`payroll.deduction_base`).
        let mut cn = ex.calc();
        let net_v = employee_net_t(&mut cn, t);
        let net = net_v.amount();
        let net_trace = cn.finish(rule::DEDUCTION_BASE, &net_v);
        // Computes the base of the limits of this payment.
        let (limit_v, limit_trace) = payment_base(
            ex,
            t,
            emp,
            interim,
            match ahead.get(&emp) {
                Some(rows) => rows.as_slice(),
                // Nothing of the month was paid before the payroll.
                None => &[],
            },
            &net_v,
            &net_trace,
        );
        let limit_net = limit_v.amount();
        // Computes the alimony base after the taxes attributable to it. They are split in
        // proportion to the taxable income, so that untaxed income outside the base (the
        // non-taxable part of the material aid, Перелік № 146, п. 12) takes no share of the taxes.
        let taxable = if sums.pdfo_base.is_positive() {
            sums.pdfo_base.min_of(accrued)
        } else {
            accrued
        };
        let mut ca = ex.calc();
        let alimony_net_v = {
            let base = ca.amount("alimonyBase", sums.alimony_base, || {
                Source::rows(T_ACCRUALS, alimony_rows)
                    .filter("employee", emp)
                    .filter("alimonyBase", "true")
            });
            let parts = taxes_t(&mut ca, t);
            let taxes_v = rules::taxes_sum_t(&mut ca, &parts);
            let taxable_v = taxable_t(&mut ca, t, &sums, rows, emp);
            rules::alimony_net_t(&mut ca, &base, &taxes_v, &taxable_v)
        };
        let alimony_net = alimony_net_v.amount();
        debug_assert_eq!(
            alimony_net,
            if taxable.is_positive() && sums.alimony_base.is_positive() {
                sums.alimony_base
                    - Amount::new(
                        withheld_taxes.decimal() * sums.alimony_base.min_of(taxable).decimal()
                            / taxable.decimal(),
                    )
            } else {
                Amount::ZERO
            }
        );
        let alimony_trace = ca.finish(rule::DEDUCTION_BASE, &alimony_net_v);
        let mine: Vec<&DeductionOrder> = orders.iter().filter(|o| o.employee == emp).collect();
        // The accruals of the month: of this payroll on its date, of the separate payments on
        // theirs.
        let groups: Vec<from_date::RowsOn<'_>> = std::iter::once((rows, doc.date))
            .chain(interim.iter().map(|d| (d.rows.as_slice(), d.date)))
            .collect();
        let inputs = PaymentInputs {
            ex,
            emp,
            rows: rows.iter().filter(|r| r.employee == emp).count(),
            alimony_rows,
        };
        let mut claims = Vec::new();
        let mut lines: Vec<LineDue<'_>> = Vec::new();
        for o in mine {
            let months = history_by_month(
                env.ctx,
                &env.org,
                Ref::new(o.employee),
                Ref::new(o.id),
                bound,
                Some(AnyDocRef(doc.id)),
                &interim_ids,
            )?;
            let (prev_due, prev_withheld) = months
                .values()
                .fold((Amount::ZERO, Amount::ZERO), |(due, withheld), m| {
                    (due + m.0, withheld + m.1)
                });
            // The earnings for the time from the date «Утримувати з» when the month has earnings
            // before it (`from_date`).
            let from: Option<FromBases> =
                if from_date::of_earnings(o) && from_date::starts_before(&groups, emp, o.from) {
                    let part_rows = from_date::rows_from(env, emp, o.from, &groups)?;
                    let part = IncomeSums::of(&env.kinds, rates, &part_rows, &emp)?;
                    (part.alimony_base != sums.alimony_base || part.accrued != sums.accrued).then(
                        || {
                            inputs.bases(
                                &part,
                                o.from,
                                |c| taxes_t(c, t),
                                |c| accrued_t(c, t),
                                |c| taxable_t(c, t, &sums, rows, emp),
                            )
                        },
                    )
                } else {
                    None
                };
            let debt = o.kind.is_debt(o.method);
            let mut note = String::new();
            let mut due_trace = None;
            let mut due_percent = None;
            let (base, base_trace, due) = match (o.kind, o.method) {
                (DeductionKind::UnionDues, _) => {
                    let pct = o
                        .percent
                        // saturate: an order without its own percent takes the percent of the
                        // accounting policy
                        .unwrap_or(Percent::new(policy.union_dues_percent.value()));
                    // The base is the accrued wages (`payroll.deduction_base`), counted from the
                    // date «Утримувати з» when the month has earnings before it.
                    let (base_amount, base_trace) = match &from {
                        Some(f) => f.accrued.clone(),
                        None => {
                            let mut cb = ex.calc();
                            let base_v = accrued_t(&mut cb, t);
                            (base_v.amount(), cb.finish(rule::DEDUCTION_BASE, &base_v))
                        }
                    };
                    note = rule::union_dues_note(pct.value(), base_amount);
                    // the dues (`payroll.union_dues`)
                    let mut cd = ex.calc();
                    let base_c = cd.child("base", base_trace.clone(), base_amount);
                    let pct_v = match o.percent {
                        Some(p) => cd.percent("percent", p.value(), || o.source("percent")),
                        None => {
                            cd.note(r::UNION_DUES_BY_POLICY);
                            cd.percent("percent", pct.value(), || {
                                Source::policy(
                                    crate::model::policy::POLICY_KEY,
                                    "unionDuesPercent",
                                    union_policy_from,
                                )
                            })
                        }
                    };
                    let due_v = rules::percent_of_t(&mut cd, &base_c, &pct_v);
                    debug_assert_eq!(
                        due_v.amount(),
                        Amount::new(base_amount.decimal() * pct.value() / dec!(100))
                    );
                    due_trace = cd.finish(rule::UNION_DUES, &due_v).map(|t| ("due", t));
                    (base_amount, base_trace, due_v.amount())
                }
                (DeductionKind::AlimonyShare, _) | (_, DeductionMethod::Share) => {
                    // ч. 1 ст. 183 СК: the court sets the share (the writ, the order), as the
                    // «Частка» field or the percent of the order as a share; the law has no share
                    // «by default».
                    let share = share_of(o)?;
                    // Uses the alimony base from the date «Утримувати з» when the month has
                    // earnings before it.
                    let (alimony_net, alimony_trace) = match &from {
                        Some(f) => f.alimony.clone(),
                        None => (alimony_net, alimony_trace.clone()),
                    };
                    note = rule::alimony_share_note(&share.text(), alimony_net);
                    let mut cd = ex.calc();
                    let base_c = cd.child("base", alimony_trace.clone(), alimony_net);
                    let minimum = if o.min_guaranteed && o.kind.is_alimony() {
                        let mut children = Vec::new();
                        for c in &o.children {
                            children.extend(child_minimum(env.ctx, *c, p.last_day())?);
                        }
                        let m = alimony_minimum_t(&mut cd, &children);
                        // A month the order is in force only part of.
                        Some(part_month::part_t(&mut cd, m, o, p))
                    } else {
                        None
                    };
                    let (due_v, raised) = share.alimony_t(&mut cd, o, &base_c, minimum.as_ref())?;
                    if raised {
                        note = rule::alimony_minimum_note(&note, due_v.amount());
                    }
                    if o.kind.is_alimony() {
                        due_trace = cd.finish(rule::ALIMONY, &due_v).map(|t| ("due", t));
                    }
                    (alimony_net, alimony_trace.clone(), due_v.amount())
                }
                (_, DeductionMethod::Percent) => {
                    // saturate: an order without a fixed amount or percent of this method deducts 0 here; its method decides the sum
                    let pct = o.percent.unwrap_or_default();
                    match &from {
                        // The percentage of the earnings from the date «Утримувати з» gets its own
                        // trace.
                        Some(f) => {
                            let (due, t) = from_date::percent_due_t(
                                ex,
                                o,
                                kernel::Percent::new(pct.value()),
                                &f.net,
                            );
                            due_trace = t.map(|t| ("due", t));
                            (f.net.0, f.net.1.clone(), due)
                        }
                        None => {
                            due_percent = Some(pct);
                            (
                                net,
                                net_trace.clone(),
                                Amount::new(net.decimal() * pct.value() / dec!(100)),
                            )
                        }
                    }
                }
                (_, DeductionMethod::Total) => {
                    (net, net_trace.clone(), o.amount.max_of(o.debt_total))
                }
                (DeductionKind::AlimonyFixed, DeductionMethod::Fixed) => {
                    // A fixed sum of alimony (ст. 184 СК): the sum of the order; by the calendar
                    // days in force in a month the order covers only part of.
                    let mut cd = ex.calc();
                    let v = cd.amount("amount", o.amount, || o.source("amount"));
                    let v = cd.because(v, r::ALIMONY_FIXED_SUM);
                    let v = part_month::part_t(&mut cd, v, o, p);
                    due_trace = cd.finish(rule::ALIMONY, &v).map(|t| ("due", t));
                    (net, net_trace.clone(), v.amount())
                }
                (_, DeductionMethod::Fixed) => (net, net_trace.clone(), o.amount),
            };
            // ч. 2 ст. 136 КЗпП: an order for damage is executed no earlier than seven days after
            // the employee is notified (`payroll.damage_notice_days`). A payroll dated earlier
            // withholds nothing under it, and the debt waits for the next month.
            let waits = match (o.kind, o.notified_on) {
                (DeductionKind::Damage136, Some(n)) => damage_executable_from(env.ctx, n)?
                    .filter(|from| doc.date < *from)
                    .map(|from| (n, from)),
                _ => None,
            };
            if let Some((n, from)) = waits {
                note = format!(
                    "Розпорядження звертається до виконання не раніше {} — сім днів з дня повідомлення працівника {} (ч. 2 ст. 136 КЗпП)",
                    kernel::format_date_ua(from),
                    kernel::format_date_ua(n),
                );
            }
            let income_due = (debt && debt_of_income(o)).then(|| {
                (
                    due,
                    due_trace.as_ref().map(|(_, t): &(&str, Trace)| t.clone()),
                )
            });
            // The current alimony: the shortfalls of the months without the overpayments of the
            // others, from the last calculation of the executor.
            let balance = (o.kind.is_alimony() && !debt).then(|| alimony_balance(o, &months, p));
            let (claim, carried, remaining_before) = if debt {
                // Before the separate payments of the month (`interim_ids`).
                let remaining = (o.debt_total - prev_withheld).max_of(Amount::ZERO);
                let monthly = if waits.is_some() {
                    Amount::ZERO
                } else if let Some((part, _)) = &income_due {
                    // A share or a per cent of the month's income, not more than the debt left.
                    part.min_of(remaining)
                } else if o.amount.is_positive() && o.method != DeductionMethod::Total {
                    o.amount.min_of(remaining)
                } else {
                    remaining
                };
                (monthly, Amount::ZERO, remaining)
            } else {
                let carried = match &balance {
                    Some((b, _)) => b.arrears,
                    None => (prev_due - prev_withheld).max_of(Amount::ZERO),
                };
                (due + carried, carried, Amount::ZERO)
            };
            claims.push(DeductionClaim {
                group: o.kind.group(),
                due: claim,
            });
            lines.push(LineDue {
                order: o,
                base,
                base_trace,
                due: if debt { claim } else { due },
                due_trace: if debt { None } else { due_trace },
                due_percent: due_percent.map(Percent::value),
                income_due,
                carried,
                remaining_before,
                prev_due,
                prev_withheld,
                balance,
                interim_withheld: match interim_withheld.get(&o.id) {
                    Some(w) => *w,
                    // No separate payment of the month withheld under the order.
                    None => Amount::ZERO,
                },
                note,
                waits,
            });
        }
        // [`rules::PAYROLL_LIMIT_BASE`] chooses: (а) the rest of the month's amounts, after the
        // separate payments, within the limits of the wages this payroll pays; (б) the month's
        // amounts within the limits of the month's net, with the part of the separate payments
        // taken out after them.
        let own = rules::PAYROLL_LIMIT_BASE == rules::PayrollLimitBase::OwnPayment;
        let limited: Vec<DeductionClaim> = claims
            .iter()
            .zip(&lines)
            .map(|(c, l)| DeductionClaim {
                group: c.group,
                due: if own {
                    (c.due - l.interim_withheld).max_of(Amount::ZERO)
                } else {
                    c.due
                },
            })
            .collect();
        let res = rules::limit_deductions(limit_net, &limited, &limits);
        // Records the order of each claim (the operands of the shares of a queue).
        let orders_of: Vec<Id> = lines.iter().map(|l| l.order.id).collect();
        let alimony = rules::has_alimony(&claims);
        let n_lines = lines.len();
        for (i, line) in lines.into_iter().enumerate() {
            let o = line.order;
            // Under (а) this is the rest within the limits of the payment; under (б) it is the
            // month's amount within the limits, and what the separate payments of the month already
            // withheld is taken off.
            let took = res.withheld[i];
            let withheld = if own {
                took
            } else {
                (took - line.interim_withheld).max_of(Amount::ZERO)
            };
            // The payments of the month may have withheld more than the month's amount (the first
            // half of a month whose wages were then reversed); nothing is left then.
            let remaining = if o.kind.is_debt(o.method) {
                line.remaining_before - line.interim_withheld - withheld
            } else {
                line.due + line.carried - line.interim_withheld - withheld
            }
            .max_of(Amount::ZERO);
            let group = o.kind.group();
            let cut = took < limited[i].due && group != DeductionGroup::Voluntary;
            let mut note = line.note.clone();
            if cut {
                let carried = limited[i].due - took;
                let text = match &res.shared[i] {
                    Some(sh) => rule::shared_note(sh.pool, sh.members.len(), carried),
                    None => rule::cut_note(
                        env.ctx.app(),
                        res.limited_by[i].as_ref(),
                        res.ceiling_rate.decimal(),
                        limit_net,
                        carried,
                    ),
                };
                note = if note.is_empty() {
                    text
                } else {
                    format!("{note}; {text}")
                };
            }
            if !line.interim_withheld.is_zero() {
                let text = rule::interim_withheld_note(line.interim_withheld, withheld);
                note = if note.is_empty() {
                    text
                } else {
                    format!("{note}; {text}")
                };
            }
            // Alimony withheld above the amount due (the separate payments of a month whose
            // earnings were then reduced) is not returned (ст. 1215 ЦК) and the program sets it off
            // neither against the current alimony nor against the arrears (ст. 602 ЦК) — never
            // silently: the note names it until the executor's calculation of the arrears.
            if let Some((balance, _)) = &line.balance {
                let over = balance
                    .after(line.due, line.interim_withheld + withheld)
                    .overpaid;
                if over.is_positive() {
                    let text = rule::alimony_overpaid_note(over);
                    note = if note.is_empty() {
                        text
                    } else {
                        format!("{note}; {text}")
                    };
                }
            }
            let mut traces = Vec::new();
            if ex.is_on() {
                if let Some(t) = &line.base_trace {
                    traces.push(("base", t.clone()));
                }
                if let Some((f, t)) = &line.due_trace {
                    traces.push((*f, t.clone()));
                }
                // A debt in a share or a per cent of the income: its amount due.
                if let Some(t) = debt_due_trace(ex, &line, &net_v, &net_trace) {
                    traces.push(("due", t));
                }
                // Traces the shortfall carried to this month from earlier ones.
                if let Some(t) = carried_trace(ex, &line) {
                    traces.push(("carried", t));
                }
                if let Some(parts) = interim_parts.get(&o.id)
                    && let Some(t) = interim_withheld_trace(ex, parts)
                {
                    traces.push(("interimWithheld", t));
                }
                let w = withheld_trace(
                    env.ctx,
                    p.last_day(),
                    emp,
                    &line,
                    group,
                    (&net_v, net_trace.clone()),
                    (&limit_v, limit_trace.clone(), own),
                    &limits,
                    alimony,
                    &res.used[i],
                    n_lines,
                    claims[i].due,
                    res.shared[i].as_ref().map(|sh| {
                        sh.members
                            .iter()
                            .map(|j| (orders_of[*j], limited[*j].due))
                            .collect::<Vec<_>>()
                    }),
                );
                if let Some((v, t)) = w {
                    debug_assert_eq!(v, withheld, "the withheld amount of the trace");
                    traces.push(("withheld", t));
                }
            }
            out.push(DeductionLine {
                employee: emp,
                order: o.id,
                kind: o.kind.code().to_string(),
                recipient: o.recipient,
                contract: o.contract,
                account: o.kind.account().account(),
                base: line.base,
                due: line.due,
                carried: line.carried,
                interim_withheld: line.interim_withheld,
                withheld,
                remaining,
                note,
                traces,
            });
        }
    }
    Ok(out)
}

/// The trace of the shortfall carried from earlier months to this one (the `carried` field of a
/// payroll row, rule `payroll.deduction_limits`): what was due under the order before less what was
/// withheld, from the deductions register (ст. 71 ч. 6 Закону № 1404-VIII: the alimony not withheld
/// becomes arrears). `None` if there is no shortfall or recording is off.
fn carried_trace(ex: Explain<'_>, line: &LineDue<'_>) -> Option<Trace> {
    if !ex.is_on() || line.carried.is_zero() {
        return None;
    }
    let o = line.order;
    let registered = || Source::register(DEDUCTIONS_REGISTER).filter("order", o.id);
    let mut c = Calc::on();
    // The current alimony: the months of the shortfall only (the overpayment of the others is not
    // set off), from the sum the executor calculated.
    let (due, withheld) = match &line.balance {
        Some((b, _)) => (b.due, b.withheld),
        None => (line.prev_due, line.prev_withheld),
    };
    let due = c.amount("dueBefore", due, registered);
    let due = match &line.balance {
        Some((b, Some(e))) if b.start.is_positive() => {
            let start = c.amount("executorDebt", b.start, || {
                o.source(&format!(
                    "{}/{}/{}",
                    EXECUTOR_DEBTS.name(),
                    e.row,
                    ExecutorDebtLine::F.debt_amount.name()
                ))
            });
            c.add(&start, &due)
        }
        _ => due,
    };
    let withheld = c.amount("withheldBefore", withheld, registered);
    let v = c.sub_nonzero(&due, &withheld);
    let v = non_negative_t(&mut c, &v);
    debug_assert_eq!(
        v.amount(),
        line.carried,
        "the shortfall carried of the trace"
    );
    c.finish(rule::DEDUCTION_LIMITS, &v)
}

/// The trace of what the separate payments of the month withheld under an order (the
/// column `interimWithheld` of the payroll): the amounts withheld of their rows of `deductions`.
fn interim_withheld_trace(ex: Explain<'_>, parts: &[(DocRef, usize, Amount)]) -> Option<Trace> {
    let mut c = ex.calc();
    let vals: Vec<Val> = parts
        .iter()
        .map(|(doc, j, amount)| {
            c.amount("interimWithheld", *amount, || {
                Source::document_field(doc.clone(), format!("{T_DEDUCTIONS}/{j}/withheld"))
            })
        })
        .collect();
    let v = match vals.as_slice() {
        [] => return None,
        [one] => one.clone(),
        many => {
            let s = c.sum(many);
            c.as_unit(s, Unit::Money)
        }
    };
    c.finish(rule::DEDUCTION_LIMITS, &v)
}

/// Puts the traces of the `deductions` column of the withholdings of a separate payment (the sum of
/// the amounts withheld in the employee's `deductions` rows) at the cells of `taxes` (the rows of
/// `taxes` in the order of `employees`).
pub fn put_interim_total_traces(ex: Explain<'_>, employees: &[Id], lines: &[DeductionLine]) {
    if !ex.is_on() {
        return;
    }
    for (k, emp) in employees.iter().enumerate() {
        let mut c = ex.calc();
        let vals: Vec<Val> = lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.employee == *emp)
            .map(|(j, l)| {
                c.amount("withheld", l.withheld, || {
                    Source::field(format!("{T_DEDUCTIONS}/{j}/withheld"))
                })
            })
            .collect();
        let v = match vals.as_slice() {
            [] => continue,
            [one] => one.clone(),
            many => {
                let s = c.sum(many);
                c.as_unit(s, Unit::Money)
            }
        };
        ex.put(
            || Subject::cell(T_TAXES, k, "deductions"),
            c.finish(rule::DEDUCTION_LIMITS, &v),
        );
    }
}

/// Whether a writ as a sum is also withheld at each payment of wages: alimony as a fixed sum
/// (ст. 184 СК), a writ or a writ on a damage to health as a fixed monthly sum, and the alimony
/// arrears and the debts of the writs as a fixed monthly part or as the whole debt
/// ([`rules::PAYMENT_DEDUCTIONS`]). A payment withholds what is still due for the month after the
/// payments before it, within its own limits; the law does not say how a sum is split between the
/// payments of a month **(unverified)**. The orders of the employer, the trade union dues, the
/// loans and the voluntary deductions are withheld once a month, in the payroll.
pub fn per_payment_sum(o: &DeductionOrder) -> bool {
    let writ = matches!(
        o.kind,
        DeductionKind::AlimonyFixed
            | DeductionKind::AlimonyDebt
            | DeductionKind::Writ
            | DeductionKind::Damage
    );
    rules::PAYMENT_DEDUCTIONS.sums_each_payment() && writ && !per_payment(o)
}

/// Whether an accrual row is in the alimony base (Перелік № 146): by the flag of the row, otherwise
/// of its kind; an income that exists only for taxes is not.
fn in_alimony_base(env: &Env<'_>, r: &AccrualRow) -> bool {
    in_alimony_base_of(&env.kinds, r)
}

fn in_alimony_base_of(kinds: &Kinds, r: &AccrualRow) -> bool {
    kinds
        .get(&r.kind)
        // saturate: a row without its own flag takes the flag of its accrual kind
        .is_some_and(|k| r.alimony_base.unwrap_or(k.alimony_base) && !k.tax_only)
}

/// Whether an order is withheld at each payment of the income it is due from: a writ whose amount
/// is a share or a percentage of that income (alimony as a share, ст. 183 СК; the other writs and
/// the writs on a damage to health in a share or a percentage; alimony arrears in a share or a
/// percentage of the income, not more than what is left of the debt). The deduction is made at each
/// payment and transferred within the term of that payment (ст. 69 ч. 1 Закону № 1404-VIII). A
/// fixed sum, and arrears as a fixed monthly sum or as the whole debt, do not depend on a separate
/// payment: they are withheld at each payment as the rest of the month ([`per_payment_sum`]). The
/// debts by the orders of the employer are withheld once a month.
pub fn per_payment(o: &DeductionOrder) -> bool {
    let of_income = matches!(o.method, DeductionMethod::Share | DeductionMethod::Percent);
    match o.kind {
        DeductionKind::AlimonyShare => true,
        DeductionKind::Writ | DeductionKind::Damage => of_income,
        // The arrears of alimony as a share or a percent of the income until the debt is paid
        // (Інструкція № 512/5 розд. X п. 3: the resolution of the executor sets «розмір
        // відрахувань»). Their size depends on the income of each payment, as for alimony as a
        // share (the percent is withheld from the vacation pay too). A fixed monthly sum or the
        // whole debt is the case of [`per_payment_sum`].
        DeductionKind::AlimonyDebt => of_income,
        DeductionKind::AlimonyFixed
        | DeductionKind::Art127
        | DeductionKind::OverpaidWages
        | DeductionKind::Damage136
        | DeductionKind::UnionDues
        | DeductionKind::Loan
        | DeductionKind::Voluntary => false,
    }
}

/// The claim of a line before the limits (rule `payroll.deduction_limits`): the amount due plus the
/// shortfall carried from earlier months, or the monthly part of a debt (a fixed sum, or a share or
/// percentage of the base `net`), not more than what is left of it; nothing for a damage order that
/// waits for its execution. Gives the operands of the trace of the withheld amount, and the trace
/// of the amount due of a debt in a share or a percentage of the income ([`debt_due_trace`]).
fn claim_t(c: &mut Calc, line: &LineDue<'_>, net: &Val, net_trace: &Option<Trace>) -> Val {
    let o = line.order;
    let registered = || Source::register(DEDUCTIONS_REGISTER).filter("order", o.id);
    // The share or percentage of the base is the amount due of an order based on income.
    let of_income = |c: &mut Calc, traced: Option<&Trace>, amount: Amount| -> Val {
        match (traced, line.due_percent) {
            (Some(t), _) => c.child("due", Some(t.clone()), amount),
            (None, Some(pct)) => {
                let base = c.child("net", net_trace.clone(), net.amount());
                let pct = c.percent("percent", pct, || o.source("percent"));
                rules::percent_of_t(c, &base, &pct)
            }
            (None, None) => c.amount("due", amount, || o.source("amount")),
        }
    };
    if line.waits.is_some() {
        // ч. 2 ст. 136 КЗпП: the order is not executed until the days of the notice have passed, so
        // nothing is taken this month (the dates are in the note of the row).
        let zero = crate::payroll::domain::rules::taxes::zero_t(c);
        c.because(zero, || Reason::new(r::DEDUCTION_DAMAGE_NOTICE))
    } else if o.kind.is_debt(o.method) {
        let total = c.amount("debtTotal", o.debt_total, || o.source("debtTotal"));
        let before = c.amount("withheldBefore", line.prev_withheld, registered);
        let left = c.sub_nonzero(&total, &before);
        let left = non_negative_t(c, &left);
        let part = match &line.income_due {
            Some((amount, traced)) => Some(of_income(c, traced.as_ref(), *amount)),
            None if o.amount.is_positive() && o.method != DeductionMethod::Total => {
                Some(c.amount("amount", o.amount, || o.source("amount")))
            }
            None => None,
        };
        match part {
            Some(part) if left.decimal() < part.decimal() => {
                let m = c.min(&part, &left);
                c.because(m, || {
                    Reason::new(r::DEDUCTION_DEBT_REMAINDER)
                        .param("debtTotal", o.debt_total)
                        .param("withheldBefore", line.prev_withheld)
                })
            }
            Some(part) => part,
            None => left,
        }
    } else {
        let due = of_income(c, line.due_trace.as_ref().map(|(_, t)| t), line.due);
        if line.carried.is_zero() {
            due
        } else {
            let carried = c.amount("carried", line.carried, registered);
            c.add(&due, &carried)
        }
    }
}

/// What is left of `v` after the separate payments of the month already withheld part of the
/// month's amount, not less than zero (reason `DEDUCTION_INTERIM_WITHHELD`).
fn less_interim_t(c: &mut Calc, line: &LineDue<'_>, v: &Val) -> Val {
    let o = line.order;
    let w = c.amount("interimWithheld", line.interim_withheld, || {
        Source::register(DEDUCTIONS_REGISTER).filter("order", o.id)
    });
    let rest = c.sub(v, &w);
    let rest = non_negative_t(c, &rest);
    c.because(rest, || {
        Reason::new(r::DEDUCTION_INTERIM_WITHHELD).param("interimWithheld", line.interim_withheld)
    })
}
