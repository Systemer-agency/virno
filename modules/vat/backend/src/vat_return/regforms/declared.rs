//! The VAT a return declares for its period, for the calendar of the reporting
//! ([`regforms::DeclaredNet`]): line 9 less line 17 without the negative value carried in
//! (line 16).
//!
//! «Усі показники у податковій звітності проставляються у гривнях без копійок з відповідним
//! округленням» (Порядок № 21 розд. III п. 4): the return rounds each line, and its total is the
//! sum of the rounded lines — not the rounded net of the books. The payer pays the total of the
//! return (п. 57.1 ПКУ), so the calendar takes it: with the rounded net a payment made exactly by
//! the return left a hryvnia or two «paid» or «owed» for the next month.

use engine::prelude::*;
use regforms::ReportPeriod;

use crate::vat_return::closing::snapshot;
use crate::vat_return::domain::lines;
use crate::vat_return::queries::declaration::{span_figures, span_of};

/// The net the return of `period` declares, given the net accrual `books` of account 641/ПДВ: the
/// figures kept with the closed month, else the lines of the period made anew. `None` when the
/// return differs from the books by more than the rounding of its lines can make
/// ([`lines::rounding_bound`]): the books hold an entry the return does not know (a manual entry,
/// an amending return posted in the period), and the accrual of the books stays.
pub(super) fn net_of_period(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: &ReportPeriod,
    books: Amount,
) -> Result<Option<Amount>> {
    let last = Period::of(period.last_day());
    let of_books = |net: &Amount| (*net - books).abs() <= lines::rounding_bound();
    if let Some(net) = snapshot::net_of_closed(ctx, org, last)?.filter(of_books) {
        return Ok(Some(net));
    }
    let span = span_of(ctx, org, last)?;
    let figures = span_figures(ctx, org, &span)?;
    Ok(Some(figures.liabilities() - figures.credit_without_carry()).filter(of_books))
}
