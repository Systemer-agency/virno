//! Changes of the depreciation estimates of an asset in use and improvements of its cost.
//!
//! The useful life, the residual value and the method are accounting estimates (П(С)БО 7 «Основні
//! засоби», п. 24, 26: the useful life and the method are reviewed when the expected benefits
//! change). A change of an estimate applies to the period of the change and the following ones, and
//! the depreciation already accrued is not recalculated (П(С)БО 6 «Виправлення помилок і зміни у
//! фінансових звітах», п. 4). An improvement that increases the expected benefits increases the
//! initial cost (П(С)БО 7 п. 14) and the depreciation continues from the new carrying amount.
//!
//! How it is kept:
//! * the card holds its current estimates; when an estimate of an asset that already has
//!   depreciation accrued is changed, the card keeps the history in the read-only table
//!   `estimateHistory`: the original estimates (row without `validFrom`) and every change with the
//!   first month it applies to: the month after the month of the decision, or, for a correction of
//!   the tax estimates alone, the first month not depreciated yet;
//! * the depreciation of a month uses the estimates in effect for that month
//!   ([`AssetCard::for_period`]) and continues from the latest **base point** of the plan, which is
//!   a change of the estimates of that side (accounting or tax) or an improvement (from the month
//!   after it). It continues from the carrying amount at the start of the base month over the rest
//!   of the useful life ([`crate::queries::plan_bases::plan_bases`],
//!   [`crate::domain::accrual::monthly_amounts`]). For the straight-line method it is (carrying
//!   amount − residual value) / remaining months; the reducing-balance methods compute a new rate
//!   on the carrying amount;
//! * a revaluation (дооцінка / уцінка, П(С)БО 7 п. 16–19) is a base point of the accounting plan
//!   from the month of the revaluation: the revalued carrying amount over the rest of the useful
//!   life (the tax plan does not change, ПКУ п. 138.3.1). The module has no document for it; the
//!   accountant enters it by a manual operation against 411 / 975 / 746.

use engine::prelude::*;
use engine::typed::{DataTables, FieldSet, TypedRow};

use crate::domain::method::Method;
use crate::domain::term::Months;
use crate::model::AssetCard;
use crate::model::catalogs::fixed_asset::{EstimateRow, HISTORY_TABLE};

/// Table of the card with the history of the estimates.
pub const HISTORY: &str = "estimateHistory";

/// Depreciation estimates of an asset: accounting and tax.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Estimates {
    pub method: Method,
    pub life: Months,
    pub residual: Amount,
    pub expected_output: Qty,
    pub tax_method: Method,
    pub tax_life: Months,
    pub tax_residual: Amount,
}

impl Estimates {
    /// The estimates of a parsed card.
    pub fn of(card: &AssetCard) -> Estimates {
        Estimates {
            method: card.method,
            life: card.life,
            residual: card.residual,
            expected_output: card.expected_output,
            tax_method: card.tax_method,
            tax_life: card.tax_life,
            tax_residual: card.tax_residual,
        }
    }

    /// Whether the accounting estimates differ.
    pub fn accounting_differs(&self, other: &Estimates) -> bool {
        (self.method, self.life, self.residual, self.expected_output)
            != (
                other.method,
                other.life,
                other.residual,
                other.expected_output,
            )
    }

    /// Whether the estimates reviewed at the end of a reporting year differ: the useful life, the
    /// residual value (НП(С)БО 7 п. 25) and the method (п. 28). The expected output is not among
    /// them.
    pub fn reviewed_at_year_end_differs(&self, other: &Estimates) -> bool {
        (self.method, self.life, self.residual) != (other.method, other.life, other.residual)
    }

    /// Whether the tax estimates differ.
    pub fn tax_differs(&self, other: &Estimates) -> bool {
        (self.tax_method, self.tax_life, self.tax_residual)
            != (other.tax_method, other.tax_life, other.tax_residual)
    }

    /// A row of the table `estimateHistory`; the original estimates have `validFrom: null`.
    /// `decided` is the date of the decision (the administrative act) that changed the accounting
    /// estimates (НП(С)БО 7 п. 23, 25, 28): blank for the original estimates and for a correction
    /// of the tax estimates.
    pub fn to_row(&self, from: Option<Period>, decided: Option<Date>) -> Row {
        let row = EstimateRow {
            valid_from: from.map(Period::first_day),
            decided_on: decided,
            method: Some(self.method),
            useful_life: Some(i64::from(self.life.get())),
            residual_value: Some(self.residual),
            expected_output: self
                .expected_output
                .is_positive()
                .then_some(self.expected_output),
            tax_method: Some(self.tax_method),
            tax_useful_life: Some(i64::from(self.tax_life.get())),
            tax_residual_value: Some(self.tax_residual),
        };
        let mut r = Row::new();
        if from.is_none() {
            r.insert(EstimateRow::F.valid_from.name().into(), Value::Null);
        }
        row.write(&mut r);
        r
    }

    /// Parses a row of `estimateHistory`: `None` for a row without a required estimate (a blank
    /// date means the original estimates). A malformed stored value is an error of its field, so
    /// the depreciation does not skip the row silently.
    pub fn from_row(row: &Row) -> Result<Option<Revision>> {
        let f = EstimateRow::F;
        let from = row.read(f.valid_from)?.map(Period::of);
        let decided = row.read(f.decided_on)?;
        let draft = EstimateRow::read_draft(row).strict()?;
        Ok(Self::revision(from, decided, draft))
    }

    fn revision(
        from: Option<Period>,
        decided: Option<Date>,
        draft: <EstimateRow as FieldSet>::Draft,
    ) -> Option<Revision> {
        let life = |v: Option<i64>| {
            // saturate: a blank or negative useful life of a draft estimate is no months; the check
            // of the row rejects it
            v.and_then(|v| u32::try_from(v).ok())
                // saturate: a blank or negative useful life of a draft estimate is no months; the
                // check of the row rejects it
                .map_or(Months::ZERO, Months::new)
        };
        let e = Estimates {
            method: draft.method?,
            life: life(draft.useful_life),
            residual: draft.residual_value?,
            // saturate: with a blank expected output, the method by output is not chosen
            expected_output: draft.expected_output.unwrap_or(Qty::ZERO),
            tax_method: draft.tax_method?,
            tax_life: life(draft.tax_useful_life),
            tax_residual: draft.tax_residual_value?,
        };
        Some(Revision {
            from,
            decided,
            estimates: e,
        })
    }
}

/// One entry of the history: the estimates in effect from `from` (from the start if `None`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Revision {
    pub from: Option<Period>,
    /// The date of the decision that changed the accounting estimates: `from` is the month after
    /// its month (НП(С)БО 7 п. 25, 28; НП(С)БО 8 п. 31). `None` for the original estimates, for a
    /// row written before the rules of the lawful tax estimates, or for a correction of the tax
    /// estimates (which starts from the first month not depreciated yet).
    pub decided: Option<Date>,
    pub estimates: Estimates,
}

/// Parses the history table of card data: a row without a required estimate is skipped, a
/// malformed stored value is the error of its field.
pub fn parse_history(data: &Row) -> Result<Vec<Revision>> {
    let mut out = Vec::new();
    for row in data.table_rows(HISTORY_TABLE) {
        out.extend(Estimates::from_row(row)?);
    }
    Ok(out)
}

/// The base points of one side's plan: the first months of the estimates that changed that side.
pub(crate) fn revision_bases(card: &AssetCard, tax: bool) -> Vec<Period> {
    let mut out = Vec::new();
    for pair in card.history.windows(2) {
        let (prev, next) = (&pair[0], &pair[1]);
        let changed = if tax {
            prev.estimates.tax_differs(&next.estimates)
        } else {
            prev.estimates.accounting_differs(&next.estimates)
        };
        if changed && let Some(p) = next.from {
            out.push(p);
        }
    }
    out
}

/// The starting point of one side's plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Base {
    /// First month of the plan.
    pub period: Period,
    /// Months of depreciation before `period`.
    pub months_before: u32,
    /// Carrying amount at the start of `period` (cost − accumulated depreciation).
    pub book_value: Amount,
    /// Accumulated depreciation at the start of `period`.
    pub accumulated: Amount,
    /// Cumulative output before `period` (production method).
    pub output: Qty,
}

/// Base points of the accounting and tax plans of a month, and the costs the plans start from
/// when there is no base point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlanBases {
    pub accounting: Option<Base>,
    pub tax: Option<Base>,
    /// Improvements of the month (accounting, tax): their cost is depreciated from the next
    /// month, so they are left out of the cost the month's plan starts from.
    pub improvements: (Amount, Amount),
    /// The opening balances of the tax side («Введення залишків необоротних активів»): the
    /// months of depreciation they cover and the accumulated tax depreciation entered. The tax
    /// plan does not catch up the difference between that and the planned amount:
    /// see [`crate::domain::accrual::tax_opening_gap`].
    pub tax_opening: Option<(u32, Amount)>,
    /// A correction of the tax estimates (the tax residual value and the tax term) of a card from a
    /// database that predates the rules for them, then saved again: from its month the tax plan
    /// gives the monthly amount by the lawful estimates, and what was accrued above or below it in
    /// the months closed before is not caught up (a provisional decision), just as with the opening
    /// balances of [`PlanBases::tax_opening`].
    pub tax_correction: Option<TaxCorrection>,
    /// The opening balances of the accounting side: see [`Opening`].
    pub opening: Option<Opening>,
    /// The start of the reporting year of the month, for an asset of the opening balances whose
    /// reporting year began after them (see [`YearStart`]).
    pub year_start: Option<YearStart>,
    /// The month is on the special conditions of Дія Сіті and the asset was put into use on them:
    /// the tax depreciation of the month is the accounting one, so that the tax carrying amount on
    /// returning to the general conditions is the accounting one (a provisional decision;
    /// [`crate::queries::special_conditions`]).
    pub tax_follows_accounting: bool,
    /// The depreciation of the month is paused: the asset entered it put to a reconstruction,
    /// modernization, completion, additional equipment or conservation (НП(С)БО 7 п. 29 абз. 4;
    /// [`crate::queries::state::paused_months`]).
    pub paused: bool,
    /// The number of paused months before the month. They are not months of use, so the rest of the
    /// useful life after the pause is the useful life less the months depreciated (НП(С)БО 7 п. 4).
    pub paused_before: u32,
}

/// The start of a correction of the tax estimates ([`PlanBases::tax_correction`]): the months of
/// depreciation before it, the accumulated tax depreciation and the output at its start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaxCorrection {
    pub months: u32,
    pub accumulated: Amount,
    pub output: Qty,
}

/// The actual position of an asset of the opening balances on 1 January of the reporting year of a
/// month. It is the base of the annual amount of the reducing-balance methods, «залишкова вартість
/// об'єкта на початок звітного року» (НП(С)БО 7 п. 26 пп. 2, 3): the initial cost less the
/// accumulated depreciation actually on the books (the historical one of the balances, the
/// corrections and the program's accruals), not the one of the plan by the original estimates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct YearStart {
    /// Months of depreciation before 1 January.
    pub months_before: u32,
    /// Accumulated depreciation at the start of 1 January.
    pub accumulated: Amount,
    /// Accumulated tax depreciation at the start of 1 January.
    pub tax_accumulated: Amount,
}

/// The accounting side of an asset's opening balances («Введення залишків необоротних активів»):
/// the starting point of its accounting plan. The plan does not bring the accumulated depreciation
/// entered to the planned one: see [`crate::domain::accrual::monthly_amounts`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Opening {
    /// Months of depreciation the balances contain.
    pub months: u32,
    /// Accumulated depreciation entered.
    pub accumulated: Amount,
    /// Cumulative output entered (production method).
    pub output: Qty,
    /// Entries on the accumulated depreciation of the asset after the balances, other than the
    /// monthly depreciation of the closing step: the accountant's corrections of past errors
    /// (НП(С)БО 6 п. 4: Dt 441 Ct 131). They change what is left to depreciate, not the
    /// depreciation of a month.
    pub corrections: Amount,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn est(life: u32, tax_life: u32) -> Estimates {
        Estimates {
            method: Method::StraightLine,
            life: Months::new(life),
            residual: Amount::ZERO,
            expected_output: Qty::ZERO,
            tax_method: Method::StraightLine,
            tax_life: Months::new(tax_life),
            tax_residual: Amount::ZERO,
        }
    }

    #[test]
    fn rows_round_trip() {
        let e = est(48, 60);
        let p: Period = "2026-05".parse().unwrap();
        let decided = kernel::parse_date("2026-04-30").ok();
        let back = Estimates::from_row(&e.to_row(Some(p), decided))
            .unwrap()
            .unwrap();
        assert_eq!(
            back,
            Revision {
                from: Some(p),
                decided,
                estimates: e
            }
        );
        let back = Estimates::from_row(&e.to_row(None, None)).unwrap().unwrap();
        assert_eq!(
            back,
            Revision {
                from: None,
                decided: None,
                estimates: e
            }
        );
    }

    #[test]
    fn sides_differ_independently() {
        let a = est(60, 60);
        assert!(a.accounting_differs(&est(48, 60)));
        assert!(!a.tax_differs(&est(48, 60)));
        assert!(a.tax_differs(&est(60, 72)));
        assert!(!a.accounting_differs(&est(60, 72)));
    }
}
