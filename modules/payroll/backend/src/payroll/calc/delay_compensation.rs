//! Compensation for the loss of a part of the wages when their payment is delayed: Закон № 2050-III
//! «Про компенсацію громадянам втрати частини доходів у зв'язку з порушенням строків їх виплати»
//! and Порядок № 159 (постанова КМУ від 21.02.2001, ред. 14.04.2021).
//!
//! * **When** (ст. 2): «у разі затримки на один і більше календарних місяців виплати доходів», the
//!   norm `payroll.delay_compensation_min_months`. The months of the delay are counted in calendar
//!   months from the month of the income (a provisional decision): the wages of February not paid
//!   in March are compensated when paid in April or later, whatever the day of April; paid in
//!   March, there is no compensation.
//! * **How much** (ст. 3, п. 4 Порядку): the income accrued but not paid for the month, after the
//!   taxes withheld (what the payment of the debt pays from 661), × (the CPI of the period of the
//!   non-payment − 100) / 100. The CPI of the period is the product of the monthly CPI
//!   (`cpi_monthly`) of the months after the month of the income up to the month before the payment
//!   («індекс споживчих цін у місяці, за який виплачується дохід, до розрахунку не включається»;
//!   додаток, приклад 1: the month of the payment is not counted either), rounded to 0,1 (додаток
//!   до Порядку № 159). A CPI of the period not above 100 % gives no compensation (додаток, приклад
//!   2).
//! * **When accrued** (ст. 4): «у тому ж місяці, у якому здійснюється виплата заборгованості», so
//!   the payroll of the month of the payment accrues the kind `delay_compensation`
//!   ([`kind_codes::DELAY_COMPENSATION`]), a wage of the additional wage fund (Інструкція № 5
//!   пп. 2.2.8) with ПДФО, ВЗ and ЄСВ.
//! * A month of the period without its CPI yet (Держстат publishes it in the next month): no
//!   compensation row, and the payroll warns ([`missing_cpi`]).
//!
//! The payments of the debt are the posted «Виплата зарплати» documents dated in the month whose
//! «За місяць» is the month of the income, rows on 661; the payments of one month of the income in
//! one month of the payment share the period of the non-payment and give one row. The indexation of
//! past months that a payroll accrued late (the CPI was entered after the months were paid) is paid
//! first by the payments of the wages of that payroll, and its part is the income of its month of
//! action ([`LATE_INDEXATION_BY_ACTION_MONTH`], with the practice of the Supreme Court): the
//! indexation of June accrued in November and paid in November is compensated by the CPI of
//! July–October. Not covered: the income not received in time through the fault of the employee
//! (ст. 5), where the accountant removes the row, and the payments without «За місяць».

use std::collections::{BTreeMap, BTreeSet};

use engine::prelude::*;
use engine::typed::{Ref, TypedRow};
use kernel::Percent;
use kernel::trace::{Calc, Cell, DocRef, Reason, Source, TraceTable, Unit, Val};

use crate::domain::text::{fmt_amount, fmt_date};
use crate::payroll::calc::salary::{RowTraces, calc_of};
use crate::payroll::calc::{ACCRUAL_DOC, AccrualRow, Env};
use crate::payroll::documents::salary_payment::{
    PAYMENT_DOC, PaymentAccount, SalaryPaymentHeader, T_PAYMENTS, pay,
};
use crate::payroll::domain::rules;
use crate::payroll::domain::rules::Hundred;
use crate::payroll::explain::salary as rule;
use crate::payroll::explain::salary::delay_reasons as r;
use crate::payroll::model::catalogs::accrual_kind::{Kinds, Method, kind_codes};
use crate::payroll::model::norms::{CPI_MONTHLY, DELAY_COMPENSATION_MIN_MONTHS};
use crate::payroll::model::rates::Rates;
use crate::payroll::registers::payroll_accruals::AccrualFact;

/// Wages of an earlier month paid with a delay in the month of the payroll.
#[derive(Debug, Clone, PartialEq)]
pub struct LatePayment {
    pub employee: Id,
    /// The month of the income.
    pub income: Period,
    /// Paid in the month of the payroll for that month, net of the taxes (661).
    pub amount: Amount,
    /// The payments.
    pub paid: Vec<DocRef>,
    /// The indexation of month `income` accrued late by the payroll of this month (the
    /// recalculation of the indexation of past months, [`LATE_INDEXATION_BY_ACTION_MONTH`]); `None`
    /// for the wages of month `income` themselves.
    pub accrued_in: Option<Period>,
}

/// The indexation of a past month accrued late (the CPI was entered after the month was paid, or an
/// order was back-dated: [`crate::payroll::calc::indexation::retro_indexation_rows_t`]) is the
/// income of the month it belongs to, delayed until it is paid. This is variant (а): Закон
/// № 2050-III ст. 2 ч. 2 («сума індексації грошових доходів громадян» is compensated), ст. 3, and
/// the practice of the Supreme Court (ВП № 280/8933/24, КАС № 560/8194/20, № 600/214/25-а). `false`
/// gives (б): the indexation is the income of the month of its payroll, paid in time. This is the
/// only place of the choice.
pub const LATE_INDEXATION_BY_ACTION_MONTH: bool = true;

/// The CPI of the period of the non-payment, or the first month without it.
#[derive(Debug, Clone, PartialEq)]
pub enum PeriodCpi {
    /// The monthly CPI of each month of the period.
    Known(Vec<(Period, Percent)>),
    /// The CPI of this month is not entered yet.
    Missing(Period),
}

/// The wages paid by employee and month of the income: the amount and the payments.
type Paid = BTreeMap<(Id, Period), (Amount, Vec<DocRef>)>;

/// The wages (661) of the posted payments `docs`: by employee and month of the income («За
/// місяць»), the amount and the documents.
fn paid_of(docs: Vec<Document>) -> Result<Paid> {
    let mut out: Paid = BTreeMap::new();
    for d in docs {
        let Some(income) = d.header.read(SalaryPaymentHeader::F.period)? else {
            continue;
        };
        for row in d.rows(T_PAYMENTS) {
            // The wages (661); the other payments (663, 685) are not the wages of the month.
            if pay::account_opt(row)?.is_some_and(|a| a != PaymentAccount::Wages.code()) {
                continue;
            }
            let Some(employee) = pay::employee(row)? else {
                continue;
            };
            let amount = pay::amount(
                row,
                crate::payroll::documents::salary_payment::PaymentLine::F.amount,
            )?;
            if !amount.is_positive() {
                continue;
            }
            let e = out
                .entry((employee, income))
                .or_insert_with(|| (Amount::ZERO, Vec::new()));
            e.0 += amount;
            if !e.1.iter().any(|x| x.id == d.id) {
                e.1.push(DocRef::new(
                    d.id,
                    d.doc_type.clone(),
                    d.number.clone(),
                    d.date,
                ));
            }
        }
    }
    Ok(out)
}

/// The indexation of past months that the payroll of month `m` accrued to `employee` (rows of the
/// indexation kind with a month of action before `m`), net of the ПДФО and the military levy at the
/// general rates of `m`, by month of action in order (only the positive ones).
fn late_indexation(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    employee: Ref<engine::kinds::Employee>,
    m: Period,
    kinds: &Kinds,
    recorded: &mut RecorderFacts,
) -> Result<Vec<(Period, Amount)>> {
    // Reads the monthly payrolls of `m` (by the index of the accounting months), once per month for
    // all employees.
    let ids = recorded.payrolls_of(ctx, org, m)?;
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    // Reads the accruals of the payrolls of the month by their keys, each payroll once for all
    // employees; only their rows are read below.
    let facts = recorded.of(ctx, employee, &ids, MomentBound::end_of_day(m.last_day()))?;
    let mut gross: BTreeMap<Period, Amount> = BTreeMap::new();
    for f in facts
        .iter()
        .filter(|f| f.action < m && ids.contains(&f.recorder))
    {
        if kinds
            .get(&f.kind)
            .is_some_and(|k| k.method == Method::Indexation)
        {
            *gross.entry(f.action).or_insert(Amount::ZERO) += f.amount;
        }
    }
    if gross.values().all(|g| !g.is_positive()) {
        return Ok(Vec::new());
    }
    let rates = Rates::of_month(ctx, org, m)?;
    Ok(gross
        .into_iter()
        .filter(|(_, g)| g.is_positive())
        .map(|(a, g)| {
            let pdfo = rules::taxes::pdfo(g, Amount::ZERO, rates.pdfo_rate.fraction());
            let levy = rules::taxes::military_levy(g, rates.military_levy_rate.fraction());
            (a, g - pdfo - levy)
        })
        .collect())
}

/// The part of `parts` (taken in order, one after another) that the payments from `before` to
/// `before + now` cover: by part, the positive ones.
fn covered<K: Copy>(parts: &[(K, Amount)], before: Amount, now: Amount) -> Vec<(K, Amount)> {
    let (lo, hi) = (before, before + now);
    let mut start = Amount::ZERO;
    let mut out = Vec::new();
    for (k, v) in parts {
        let end = start + *v;
        let share = hi.min(end) - lo.max(start);
        if share.is_positive() {
            out.push((*k, share));
        }
        start = end;
    }
    out
}

/// The accrual facts of the payrolls read by [`late_indexation`], by payroll, and the payrolls of a
/// month. Each is read once per computation of the late payments for all employees, not once per
/// employee: otherwise the body of a payroll of 200 people would be parsed again for each of them.
#[derive(Default)]
struct RecorderFacts {
    facts: std::collections::HashMap<Id, Vec<AccrualFact>>,
    payrolls: std::collections::HashMap<(Id, Period), BTreeSet<Id>>,
}

impl RecorderFacts {
    /// The posted monthly payrolls of `org` of the month `m`.
    fn payrolls_of(
        &mut self,
        ctx: &dyn engine::BoundedReads,
        org: &Id,
        m: Period,
    ) -> Result<BTreeSet<Id>> {
        if let Some(ids) = self.payrolls.get(&(*org, m)) {
            return Ok(ids.clone());
        }
        let ids: BTreeSet<Id> = ctx
            .posted_document_heads_of_period(org, &[ACCRUAL_DOC], m, m)?
            .into_iter()
            .map(|d| d.id)
            .collect();
        self.payrolls.insert((*org, m), ids.clone());
        Ok(ids)
    }

    /// The facts of `employee` written by `recorders`, visible at `bound`, in the order of the
    /// movements (the date, the position, the row).
    fn of(
        &mut self,
        ctx: &dyn engine::BoundedReads,
        employee: Ref<engine::kinds::Employee>,
        recorders: &BTreeSet<Id>,
        bound: MomentBound,
    ) -> Result<Vec<AccrualFact>> {
        let mut out = Vec::new();
        for r in recorders {
            if !self.facts.contains_key(r) {
                let facts = crate::payroll::registers::payroll_accruals::recorder_facts(ctx, r)?;
                self.facts.insert(*r, facts);
            }
            out.extend(
                self.facts[r]
                    .iter()
                    .filter(|f| f.employee == employee.id() && bound.includes(f.moment))
                    .cloned(),
            );
        }
        out.sort_by_key(|f| f.moment);
        Ok(out)
    }
}

/// The posted payments of month `p` of the wages of earlier months delayed by at least
/// `payroll.delay_compensation_min_months` calendar months (ст. 2 Закону № 2050-III), by employee
/// and month of the income. A payment of the wages of a month whose payroll accrued the indexation
/// of past months pays that indexation first ([`LATE_INDEXATION_BY_ACTION_MONTH`]): its part is the
/// income of the month of action of the indexation. Without a version of the norm on the last day
/// of `p`, there are none.
pub fn late_payments(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    p: Period,
) -> Result<Vec<LatePayment>> {
    let Some(min_months) = DELAY_COMPENSATION_MIN_MONTHS
        .version(ctx, p.last_day())?
        .map(|(n, _)| n)
    else {
        return Ok(Vec::new());
    };
    // The calendar months between the month of the income and the month of the payment, both
    // excluded.
    let delayed = |income: Period| i64::from(income.months_until(p) - 1) >= i64::from(min_months);
    // The payments dated in the month, by the index of the journal.
    let now = paid_of(ctx.documents_of_period(org, PAYMENT_DOC, p.first_day(), p.last_day())?)?;
    let kinds = if LATE_INDEXATION_BY_ACTION_MONTH && !now.is_empty() {
        Some(Kinds::load(ctx)?)
    } else {
        None
    };
    // By month of the income: the payments of it before `p` (by the index of the accounting months:
    // «За місяць» is the field `period`).
    let mut before: BTreeMap<Period, Paid> = BTreeMap::new();
    let mut recorded = RecorderFacts::default();
    let mut out: Vec<LatePayment> = Vec::new();
    for ((employee, income), (amount, paid)) in now {
        let mut rest = amount;
        if let Some(kinds) = &kinds {
            let parts =
                late_indexation(ctx, org, Ref::new(employee), income, kinds, &mut recorded)?;
            if !parts.is_empty() {
                let earlier = match before.entry(income) {
                    std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                    std::collections::btree_map::Entry::Vacant(e) => {
                        // Payments of earlier months paid the indexation first.
                        let docs = crate::queries::page::posted_of_months(
                            ctx,
                            org,
                            &[PAYMENT_DOC],
                            income,
                            income,
                        )?
                        .into_iter()
                        .filter(|d| d.date < p.first_day())
                        .collect();
                        e.insert(paid_of(docs)?)
                    }
                };
                let paid_before = match earlier.get(&(employee, income)) {
                    Some((a, _)) => *a,
                    None => Amount::ZERO,
                };
                for (action, share) in covered(&parts, paid_before, amount) {
                    rest -= share;
                    if delayed(action) {
                        out.push(LatePayment {
                            employee,
                            income: action,
                            amount: share,
                            paid: paid.clone(),
                            accrued_in: Some(income),
                        });
                    }
                }
            }
        }
        if rest.is_positive() && delayed(income) {
            out.push(LatePayment {
                employee,
                income,
                amount: rest,
                paid,
                accrued_in: None,
            });
        }
    }
    Ok(out)
}

/// The monthly CPI of the period of non-payment for the income of month `income` paid in month `p`:
/// the months after `income` up to the month before `p` (п. 4 Порядку № 159 і додаток до нього:
/// neither the month of the income nor the month of the payment is counted).
pub fn period_cpi(ctx: &dyn engine::BoundedReads, income: Period, p: Period) -> Result<PeriodCpi> {
    let mut months = Vec::new();
    for m in income.next().through(p.prev()) {
        let Some(v) = CPI_MONTHLY.month(ctx, m)? else {
            return Ok(PeriodCpi::Missing(m));
        };
        months.push((m, v));
    }
    Ok(PeriodCpi::Known(months))
}

/// The CPI of the period in percent: the product of the monthly CPI rounded to 0,1 (додаток до
/// Порядку № 159: «105,5»), with the table `cpi` of the months in the trace.
fn index_t(c: &mut Calc, months: &[(Period, Percent)]) -> Val {
    if c.is_on() {
        c.table(|| {
            let mut t = TraceTable::new("cpi")
                .column("period", Unit::Period)
                .column("index", Unit::Percent);
            for (m, v) in months {
                t.push_row([Cell::from(*m), Cell::from(v.value())]);
            }
            t
        });
    }
    let hundred = Hundred::new(c, "hundredIndex", Unit::Percent);
    let mut k = hundred.val().clone();
    for (_, v) in months {
        let x = c.percent("cpi", v.value(), || Source::table("cpi", "index"));
        let product = c.mul(&k, &x);
        let q = hundred.divide(c, &product);
        k = c.as_unit(q, Unit::Percent);
    }
    c.round(&k, 1)
}

/// How far the CPI of the period exceeds 100 %, in percent (ст. 3 Закону № 2050-III: «на індекс
/// інфляції в період невиплати доходу»; додаток до Порядку № 159, приклад 1: 140 × 5,5 / 100).
fn growth_t(c: &mut Calc, months: &[(Period, Percent)]) -> Val {
    c.note(|| Reason::new(r::DELAY_MONTHS));
    let index = index_t(c, months);
    let hundred = Hundred::new(c, "hundredIndex", Unit::Percent);
    let growth = c.sub(&index, hundred.val());
    c.as_unit(growth, Unit::Percent)
}

/// The paid net wages of the month of the income, the operand of the compensation.
fn paid_t(c: &mut Calc, l: &LatePayment) -> Val {
    let docs = l.paid.clone();
    c.amount("paid", l.amount, || {
        Source::register(crate::payroll::registers::payroll_settlements::SETTLEMENTS)
            .filter("employee", l.employee)
            .filter("period", l.income)
            .documents(docs)
    })
}

/// The compensation: `round2(paid × growth / 100)`.
fn compensation_t(c: &mut Calc, l: &LatePayment, months: &[(Period, Percent)]) -> Val {
    let paid = paid_t(c, l);
    let growth = growth_t(c, months);
    let hundred = Hundred::new(c, "hundred", Unit::Coef);
    let product = c.mul(&paid, &growth);
    let v = hundred.divide(c, &product);
    c.money(&v)
}

/// The compensation rows of month `p` for every employee of the organization (the payroll of the
/// month of the payment, ст. 4 Закону № 2050-III): `round2(paid × (index − 100) / 100)` when the
/// index is above 100 (додаток до Порядку № 159, приклад 2: not above 100 % means no compensation).
/// When `on`, the amount, the paid wages (`base`) and the growth (`percent`) carry the traces of
/// the rule `payroll.delay_compensation`.
pub fn month_rows_t(env: &Env<'_>, p: Period, on: bool) -> Result<Vec<(AccrualRow, RowTraces)>> {
    let late = late_payments(env.ctx, &env.org, p)?;
    if late.is_empty() {
        return Ok(Vec::new());
    }
    let kind = env.kinds.by_code(kind_codes::DELAY_COMPENSATION)?;
    let mut out = Vec::new();
    for l in late {
        let PeriodCpi::Known(months) = period_cpi(env.ctx, l.income, p)? else {
            continue;
        };
        let mut c = calc_of(on);
        let v = compensation_t(&mut c, &l, &months);
        let amount = v.amount();
        if !amount.is_positive() {
            continue;
        }
        let mut g = Calc::off();
        let growth = growth_t(&mut g, &months);
        let mut i = Calc::off();
        let index = index_t(&mut i, &months);
        let mut row = AccrualRow::new(Ref::new(l.employee), kind.reference(), p, amount);
        row.base = Some(l.amount);
        row.percent = Some(Percent::new(growth.decimal()));
        row.note = note(
            &l,
            Percent::new(index.decimal()),
            &months,
            Percent::new(growth.decimal()),
            amount,
        );
        // With the builder off (`on` is false), there is no trace.
        let mut traces: RowTraces = Vec::new();
        traces.extend(
            c.finish(rule::DELAY_COMPENSATION, &v)
                .map(|t| ("amount", t)),
        );
        if on {
            let mut b = Calc::on();
            let paid = paid_t(&mut b, &l);
            traces.extend(
                b.finish(rule::DELAY_COMPENSATION, &paid)
                    .map(|t| ("base", t)),
            );
            let mut g = Calc::on();
            let growth = growth_t(&mut g, &months);
            traces.extend(
                g.finish(rule::DELAY_COMPENSATION, &growth)
                    .map(|t| ("percent", t)),
            );
        }
        out.push((row, traces));
    }
    Ok(out)
}

/// The note of a compensation row: the payments, the CPI of the period and the formula.
fn note(
    l: &LatePayment,
    index: Percent,
    months: &[(Period, Percent)],
    growth: Percent,
    amount: Amount,
) -> String {
    let paid: Vec<String> = l
        .paid
        .iter()
        .map(|d| format!("{} від {}", d.number, fmt_date(d.date)))
        .collect();
    let cpi: Vec<String> = months
        .iter()
        .map(|(m, v)| format!("{} — {}", m.label_ua(), pct(*v)))
        .collect();
    let what = match l.accrued_in {
        Some(m) => format!(
            "Індексацію за {}, донараховану відомістю за {}, — дохід місяця, за який її нараховано",
            l.income.label_ua(),
            m.label_ua()
        ),
        None => format!("Зарплату за {}", l.income.label_ua()),
    };
    format!(
        "{what} виплачено із затримкою ({}): ІСЦ за період невиплати {} % ({}); {} × {} / 100 = {} (ст. 2–4 Закону № 2050-III, п. 4 Порядку № 159)",
        paid.join(", "),
        pct(index),
        cpi.join(", "),
        fmt_amount(l.amount),
        pct(growth),
        fmt_amount(amount),
    )
}

/// A per cent with one decimal and a comma: `104,1`.
fn pct(v: Percent) -> String {
    format!("{:.1}", v.value()).replace('.', ",")
}

/// The late payments of month `p` whose compensation the payroll could not compute because the CPI
/// of a month of the period of non-payment is not entered yet:
/// `(employee, month of the income, month without the CPI)`.
pub fn missing_cpi(
    ctx: &dyn PostingReads,
    org: &Id,
    p: Period,
) -> Result<Vec<(Id, Period, Period)>> {
    let mut out = Vec::new();
    for l in late_payments(ctx, org, p)? {
        if let PeriodCpi::Missing(m) = period_cpi(ctx, l.income, p)? {
            out.push((l.employee, l.income, m));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    macro_rules! a {
        ($v:literal) => {
            Amount::new(dec!($v))
        };
    }

    #[test]
    fn a_payment_pays_the_late_indexation_first_month_by_month() {
        let parts = [(6, a!(62.13)), (7, a!(65.12)), (8, a!(65.12))];
        // The whole wages of the month cover every part.
        assert_eq!(
            covered(&parts, Amount::ZERO, a!(12332.48)),
            [(6, a!(62.13)), (7, a!(65.12)), (8, a!(65.12))]
        );
        // 100,00 first: June and a part of July; then the rest
        assert_eq!(
            covered(&parts, Amount::ZERO, a!(100)),
            [(6, a!(62.13)), (7, a!(37.87))]
        );
        assert_eq!(
            covered(&parts, a!(100), a!(12232.48)),
            [(7, a!(27.25)), (8, a!(65.12))]
        );
        // All of it was paid before, so nothing is left.
        assert!(covered(&parts, a!(200), a!(50)).is_empty());
    }
}
