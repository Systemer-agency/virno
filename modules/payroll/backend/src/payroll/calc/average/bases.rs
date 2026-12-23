//! The base periods of the averages and the action months they read. The months are computed from
//! the base of an average before its accruals, so filling a payroll reads an employee's accruals by
//! these months, not the whole history (Порядок № 100, Порядок № 1266).

use chrono::NaiveDate;
use engine::prelude::*;
use kernel::Period;

use super::{AverageInputs, Base, Order, base_months_1266};
use crate::payroll::model::catalogs::accrual_kind::BonusPeriod;

/// The action months that counting a base reads: from a year of bonuses back from its first month
/// (the longest bonus period, [`AverageInputs::counted`]) through its last month. This is a
/// superset of the months of every filter on the accruals of an average.
fn months_read(base: &Base) -> Vec<Period> {
    let first = Period::of(base.first.min(base.from)).add_months(1 - BonusPeriod::Year.months());
    first
        .through(Period::of(base.last.max(base.from)))
        .collect()
}

impl AverageInputs<'_> {
    /// The base period of [`Self::order_100_other`] on `at`: the number of months from the norm
    /// with its source, the base, and whether it is an earlier one (п. 2 абз. 4). This is what the
    /// average reads besides the accruals, so the months of the accruals it reads are known before
    /// them ([`Self::months_read_100_other`]).
    pub(super) fn base_100_other(
        &self,
        ctx: &dyn engine::BoundedReads,
        at: NaiveDate,
    ) -> Result<(u32, kernel::trace::Source, i32, Base, bool)> {
        // п. 2 абз. 4 and п. 8 абз. 4 Порядку № 100: «за останні два календарні місяці» comes from
        // the norm.
        let (months_n, months_src) = crate::payroll::model::norms::sourced_on(
            ctx,
            crate::payroll::model::norms::AVG_BASE_MONTHS,
            at,
        )?;
        let months_back = i32::try_from(months_n).map_err(|_| {
            Error::business(format!(
                "Норма «{}» на {}: забагато місяців ({months_n})",
                crate::payroll::model::norms::AVG_BASE_MONTHS.code(),
                kernel::format_date_ua(at)
            ))
        })?;
        let months_len = usize::try_from(months_back).map_err(|_| {
            Error::business(format!(
                "Норма «{}»: від'ємна кількість місяців ({months_n})",
                crate::payroll::model::norms::AVG_BASE_MONTHS.code()
            ))
        })?;
        let mut base = self.base(at, months_back, Order::O100Other);
        let mut earlier = false;
        // п. 2 абз. 4: if nothing was worked in the last two months, the base is «за попередні два
        // місяці роботи», however long ago (the norm sets no limit). The search goes back to the
        // start of the employment, before which no month is a month of work.
        if self.worked_in(&base) == 0
            && let Some(start) = self.timeline.employment_start(at)
        {
            let earliest = Period::of(start);
            let mut back = 0;
            loop {
                back += 1;
                if Period::of(at).add_months(-back - months_back) < earliest {
                    break;
                }
                let previous = self.base(
                    Period::of(at).add_months(-back).first_day(),
                    months_back,
                    Order::O100Other,
                );
                if previous.months.len() == months_len
                    && previous.months.iter().all(|m| {
                        self.worked_days(m.first_day().max(previous.from), m.last_day()) > 0
                    })
                {
                    base = previous;
                    earlier = true;
                    break;
                }
            }
        }
        Ok((months_n, months_src, months_back, base, earlier))
    }

    /// The action months of the accruals that [`Self::order_100_other`] on `at` can read: the
    /// months of its base and the year of bonuses back from its first month (Порядок № 100, п. 3
    /// абз. 3; [`Self::counted`]). They are computed without the accruals, so filling a payroll
    /// reads an employee's accruals by these keys, not the whole history.
    pub fn months_read_100_other(
        &self,
        ctx: &dyn engine::BoundedReads,
        at: NaiveDate,
    ) -> Result<Vec<Period>> {
        let (.., base, _) = self.base_100_other(ctx, at)?;
        Ok(months_read(&base))
    }

    /// The action months of the accruals that [`Self::order_1266`] on `at` can read: the months of
    /// its base (see [`Self::months_read_100_other`]).
    pub fn months_read_1266(
        &self,
        ctx: &dyn engine::BoundedReads,
        at: NaiveDate,
    ) -> Result<Vec<Period>> {
        let base = self.base(at, base_months_1266(ctx, at)?, Order::O1266);
        Ok(months_read(&base))
    }
}
