//! Documents of past months that the payroll of their month did not pay. Several steps of a month's
//! payroll pay the documents of a month: the sick leaves closed in it
//! ([`super::sick::sick_rows_t`]), the maternity leaves starting in it
//! ([`crate::payroll::documents::maternity_leave::payroll_rows_t`]), the days paid by the average
//! and the business trips ([`crate::payroll::documents::average_payment::payroll_rows_t`]), the
//! bonuses of incentive orders ([`crate::hr::incentive_payroll_rows_t`]), the overtime, the night
//! work and the work on days off ([`crate::payroll::documents::extra_work::month_rows_t`]), the per
//! diem above the norm of the advance reports, the idle time of the timesheets and the storno of
//! the vacation pay of dismissals. Each of them gives through [`Late::rows`] its rows for the month
//! of the payroll and, for every earlier month of the retro depth with a posted payroll, the rows
//! of that month that no posted payroll has paid. So a document entered after the payroll of its
//! month (a sick leave brought in after the wages were calculated) is paid by the next payroll,
//! with its month of action. Закон № 1105-XIV, п. 1 ч. 2 ст. 24: the benefit is paid «у найближчий
//! після дня призначення допомоги строк, установлений для виплати заробітної плати»; Порядок № 4,
//! додаток Д1, графа 09, код 13 — «нарахування сум допомоги з тимчасової непрацездатності за
//! попередні місяці». The recalculation of those months ([`super::retro::retro_rows`]) takes back
//! the salary for those days.
//!
//! A row is paid once ([`Late`]): a row of the month itself is left out too when a later payroll
//! has paid it (the month is calculated again after that). A different amount for a document
//! already paid is changed by calculating its month again, not here.

use std::collections::BTreeSet;

use engine::prelude::*;

use crate::payroll::calc::salary::RowTraces;
use crate::payroll::calc::{AccrualRow, Env, PayrollDocs, T_ACCRUALS, doc_period};

/// What the payroll of a month pays for past months: the months of the retro depth before it that
/// have a posted payroll ([`PayrollDocs`], monthly and first-half), and the rows of those payrolls
/// that name their document, by employee, document, month of action and kind. Read once per fill of
/// the payroll; the depth of the policy is that of the month.
#[derive(Debug, Clone, Default)]
pub(crate) struct Late {
    paid: BTreeSet<(Id, Id, Period, Id)>,
    months: Vec<Period>,
}

impl Late {
    /// For the payroll of month `p` among the posted documents `docs` (the payroll being filled
    /// is not among them).
    pub(crate) fn load(env: &Env<'_>, p: Period, docs: &PayrollDocs) -> Result<Self> {
        let mut paid = BTreeSet::new();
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
                }
            }
        }
        let depth = env.policy(p)?.retro_months()?;
        let months = p
            .add_months(-depth)
            .through(p.prev())
            .filter(|a| docs.by_period.contains_key(a))
            .collect();
        Ok(Late { paid, months })
    }

    /// The months of the retro depth before the payroll's with a posted payroll, in order.
    pub(crate) fn months(&self) -> &[Period] {
        &self.months
    }

    /// Whether a posted payroll has a row with the same employee, document, month of action and
    /// kind.
    fn has(&self, row: &AccrualRow) -> bool {
        row.source
            .is_some_and(|s| self.paid.contains(&(row.employee, s, row.action, row.kind)))
    }

    /// Returns the rows that `rows_of` gives for month `p` (the payroll's) and, for
    /// [`Late::months`], the rows of those months that no posted payroll paid, each with a note on
    /// why it is here. A row of a past month without a document is never paid here, because nothing
    /// shows whether its month paid it.
    pub(crate) fn rows(
        &self,
        p: Period,
        mut rows_of: impl FnMut(Period) -> Result<Vec<(AccrualRow, RowTraces)>>,
    ) -> Result<Vec<(AccrualRow, RowTraces)>> {
        let mut out: Vec<_> = rows_of(p)?
            .into_iter()
            .filter(|(row, _)| !self.has(row))
            .collect();
        for &a in &self.months {
            for (mut row, traces) in rows_of(a)? {
                if row.source.is_none() || self.has(&row) {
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
