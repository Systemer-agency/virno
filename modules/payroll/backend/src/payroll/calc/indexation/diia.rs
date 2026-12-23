//! An organization's Дія Сіті status for wage indexation: whether a resident indexes the wages of a
//! month, as the parameter `payroll.diia_indexation` says, and the reason that the indexation trace
//! names.

use chrono::NaiveDate;
use engine::prelude::*;
use kernel::trace::{Reason, Value};

use crate::payroll::domain::rules;
use crate::payroll::domain::rules::indexation::index_reasons as r;
use crate::payroll::model::norms as payroll_norms;

/// The Дія Сіті status of an organization in month `m` for the indexation: the value of
/// the parameter `payroll.diia_indexation` and whether the resident is in its transition period.
pub(super) struct DiiaStatus {
    mode: rules::DiiaIndexation,
    transition: bool,
    valid_from: Option<NaiveDate>,
}

impl DiiaStatus {
    pub(super) fn indexed(&self) -> bool {
        self.mode.indexed(self.transition)
    }

    /// The reason the wages of a resident are indexed.
    pub(super) fn reason(&self) -> Reason {
        let reason = Reason::new(r::INDEX_DIIA_CITY_INDEXED)
            .param("mode", Value::text(self.mode.code()))
            .param(
                "transition",
                Value::text(if self.transition { "так" } else { "ні" }),
            );
        match self.valid_from {
            Some(d) => reason.param("validFrom", d),
            None => reason,
        }
    }
}

/// `None` if the organization is not a Дія Сіті resident on the last day of month `m`.
pub(super) fn indexation_status(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    m: Period,
) -> Result<Option<DiiaStatus>> {
    let Some(regime) = crate::payroll::queries::diia::month_regime(ctx, org, m)? else {
        return Ok(None);
    };
    // The variant is a `NormChoice` matched exhaustively. Before 01.01.2022 the Дія Сіті regime did
    // not exist: the norm is not in force, so a status that early is rejected.
    let Some((mode, version)) = payroll_norms::DIIA_INDEXATION.version(ctx, m.first_day())? else {
        return Err(Error::business(payroll_norms::DIIA_BEFORE_2022));
    };
    Ok(Some(DiiaStatus {
        mode,
        transition: regime.transition.within(),
        valid_from: Some(version.valid_from),
    }))
}

/// A provisional decision: whether the organization's Дія Сіті status lets it index the wages of
/// month `m`. A resident on the last day of the month (the regime of the month,
/// [`crate::payroll::queries::diia::month_regime`]) indexes only as the parameter
/// `payroll.diia_indexation` says (Закон № 1282-XII ч. 7 ст. 2; Закон № 1667-IX п. 2 ч. 1, ч. 3
/// ст. 5). This is the only check at the start of the calculation: another variant changes the
/// value of the parameter, not the code. A non-resident indexes as always.
pub fn diia_city_indexed(ctx: &dyn engine::BoundedReads, org: &Id, m: Period) -> Result<bool> {
    Ok(indexation_status(ctx, org, m)?.is_none_or(|s| s.indexed()))
}

/// The indexation parameter of a Дія Сіті resident (`engine` params: `payroll.diia_indexation`).
pub const DIIA_INDEXATION_NORM: &str = payroll_norms::DIIA_INDEXATION.code();
