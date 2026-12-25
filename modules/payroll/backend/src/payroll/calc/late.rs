//! The documents of past months the payroll of their month did not pay. A step of the month that
//! pays the documents of a month — the sick leaves closed in it ([`super::sick::sick_rows_t`]), the
//! maternity leaves starting in it
//! ([`crate::payroll::documents::maternity_leave::payroll_rows_t`]), the days paid by the average
//! and the business trips ([`crate::payroll::documents::average_payment::payroll_rows_t`]), the
//! bonuses of incentive orders ([`crate::hr::incentive_payroll_rows_t`]), the overtime, the night
//! work and the work on days off ([`crate::payroll::documents::extra_work::month_rows_t`]), the per
//! diem above the norm of the advance reports, the idle time of the timesheets (once the accountant
//! has decided what becomes of the salary already accrued for its days, [`super::late_idle`]) —
//! gives through [`Late::rows`] its rows of the month of the payroll and, for every earlier month
//! of the retro depth with a posted payroll, the rows of that month no posted payroll has paid: a
//! document entered after the payroll of its month (a sick leave brought after the wages were
//! calculated) is paid by the next payroll, with its month of action. Закон № 1105-XIV, п. 1 ч. 2
//! ст. 24: the benefit is paid «у найближчий після дня призначення допомоги строк, установлений для
//! виплати заробітної плати»; Порядок № 4, додаток Д1, графа 09, код 13 — «нарахування сум допомоги
//! з тимчасової непрацездатності за попередні місяці». The recalculation of those months
//! ([`super::retro::retro_rows`]) takes the salary of the days back.
//!
//! The storno of the vacation pay of a dismissal is not here: a dismissal posted after the payroll
//! of its month is reversed by the payroll of that month calculated again
//! ([`super::vacation_storno`]).
//!
//! A row is paid once ([`Late`]): the row of the month itself is left out too when a later payroll
//! has paid it (the month calculated again after that). A different sum of a document already paid
//! is changed by the repeated calculation of its month, not here.

use std::collections::{BTreeMap, BTreeSet};

use engine::prelude::*;

use crate::hr::Employee;
use crate::payroll::calc::salary::RowTraces;
use crate::payroll::calc::{AccrualRow, Env, PayrollDocs, T_ACCRUALS, doc_period};
use crate::payroll::model::catalogs::accrual_kind::AccrualKind;

/// What the payroll of a month pays for past months: the months of the retro depth before it that
/// have a posted payroll ([`PayrollDocs`], monthly and first-half), and the rows of those payrolls
/// that name their document, by employee, document, month of action and kind. Read once per fill of
/// the payroll; the depth of the policy is that of the month.
#[derive(Debug, Clone, Default)]
pub(crate) struct Late {
    paid: BTreeSet<(Id, Id, Period, Id)>,
    /// The sums of those rows by kind, by employee and month of action.
    amounts: BTreeMap<(Id, Period), BTreeMap<Id, Amount>>,
    months: Vec<Period>,
}

impl Late {
    /// For the payroll of month `p` among the posted documents `docs` (the payroll being filled
    /// is not among them).
    pub(crate) fn load(env: &Env<'_>, p: Period, docs: &PayrollDocs) -> Result<Self> {
        let mut paid = BTreeSet::new();
        let mut amounts: BTreeMap<(Id, Period), BTreeMap<Id, Amount>> = BTreeMap::new();
        for id in &docs.ids {
            let d = env.ctx.document(id)?;
            let Some(dp) = doc_period(&d)? else {
                continue;
            };
            for row in d.rows(T_ACCRUALS) {
                if let Some(r) = AccrualRow::from_row(row, dp)?
                    && let Some(src) = r.source
                {
                    paid.insert((r.employee, src, r.action, r.kind));
                    *amounts
                        .entry((r.employee, r.action))
                        .or_default()
                        .entry(r.kind)
                        .or_insert(Amount::ZERO) += r.amount;
                }
            }
        }
        let depth = env.policy(p)?.retro_months()?;
        let months = p
            .add_months(-depth)
            .through(p.prev())
            .filter(|a| docs.by_period.contains_key(a))
            .collect();
        Ok(Late {
            paid,
            amounts,
            months,
        })
    }

    /// The months of the retro depth before the payroll's with a posted payroll, in order.
    pub(crate) fn months(&self) -> &[Period] {
        &self.months
    }

    /// Whether a posted payroll has a row with the same employee, document, month of action and
    /// kind. The timesheet of a month may be entered anew: a row of its hours is paid if a posted
    /// payroll has a row of the kind by another timesheet of the month.
    pub(crate) fn has(&self, env: &Env<'_>, row: &AccrualRow) -> Result<bool> {
        let Some(source) = row.source else {
            return Ok(false);
        };
        if self
            .paid
            .contains(&(row.employee, source, row.action, row.kind))
        {
            return Ok(true);
        }
        let is_sheet = |id: &Id| -> Result<bool> {
            Ok(env
                .ctx
                .document_opt(id)?
                .is_some_and(|d| d.doc_type == crate::hr::TIMESHEET_DOC))
        };
        if !self
            .sums_of(row.employee, row.action)
            .is_some_and(|kinds| kinds.contains_key(&row.kind))
            || !is_sheet(&source)?
        {
            return Ok(false);
        }
        for (e, other, action, kind) in &self.paid {
            if *e == row.employee && *action == row.action && *kind == row.kind && is_sheet(other)?
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn sums_of(&self, employee: Id, a: Period) -> Option<&BTreeMap<Id, Amount>> {
        self.amounts.get(&(employee, a))
    }

    /// A posted payroll has a row of the employee of the kind for month `a`, whatever document it
    /// names (the timesheet of a month may be entered anew).
    pub(crate) fn has_kind(&self, emp: &Employee, a: Period, kind: &AccrualKind) -> bool {
        self.paid
            .iter()
            .any(|(e, _, action, k)| *e == emp.id && *action == a && *k == kind.id)
    }

    /// What the posted payrolls accrued to the employee of the kind for month `a` by documents.
    pub(crate) fn accrued(&self, emp: &Employee, kind: &Id, a: Period) -> Amount {
        self.sums_of(emp.id, a)
            .and_then(|kinds| kinds.get(kind).copied())
            // saturate: no row of the kind: nothing accrued
            .unwrap_or(Amount::ZERO)
    }

    /// The document a posted payroll accrued the kind for month `a` by.
    pub(crate) fn document_of(&self, emp: &Employee, kind: &Id, a: Period) -> Option<Id> {
        self.paid
            .iter()
            .find(|(e, _, action, k)| *e == emp.id && *action == a && k == kind)
            .map(|(_, source, _, _)| *source)
    }

    /// The kinds the posted payrolls accrued to the employee for month `a` by documents.
    pub(crate) fn kinds_of(&self, emp: &Employee, a: Period) -> impl Iterator<Item = Id> + '_ {
        self.amounts
            .get(&(emp.id, a))
            .into_iter()
            .flat_map(|kinds| kinds.keys().copied())
    }

    /// The rows of the month of the payroll itself no posted payroll has paid: of a document the
    /// payrolls of later months never pay.
    pub(crate) fn of_month(
        &self,
        env: &Env<'_>,
        rows: Vec<(AccrualRow, RowTraces)>,
    ) -> Result<Vec<(AccrualRow, RowTraces)>> {
        let mut out = Vec::with_capacity(rows.len());
        for (row, traces) in rows {
            if !self.has(env, &row)? {
                out.push((row, traces));
            }
        }
        Ok(out)
    }

    /// Returns the rows that `rows_of` gives for month `p` (the payroll's) and, for
    /// [`Late::months`], the rows of those months that no posted payroll paid, each with a note on
    /// why it is here. A row of a past month without a document is never paid here, because nothing
    /// shows whether its month paid it.
    pub(crate) fn rows(
        &self,
        env: &Env<'_>,
        p: Period,
        mut rows_of: impl FnMut(Period) -> Result<Vec<(AccrualRow, RowTraces)>>,
    ) -> Result<Vec<(AccrualRow, RowTraces)>> {
        let mut out = self.of_month(env, rows_of(p)?)?;
        for &a in &self.months {
            for (mut row, traces) in rows_of(a)? {
                if row.source.is_none() || self.has(env, &row)? {
                    continue;
                }
                row.note = format!(
                    "{}; за {} — документ проведено після розрахунку зарплати за цей місяць",
                    row.note,
                    a.label_ua()
                );
                out.push((row, traces));
            }
        }
        Ok(out)
    }
}
