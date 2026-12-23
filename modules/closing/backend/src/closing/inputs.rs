//! What the closing module adds to the closing of the core (`engine::closing::hooks`):
//!
//! * the inputs of the fingerprint of a month (contributions `YearRows` to the point
//!   [`ClosingInputs`]): the opening tax losses of previous years entered for the year of the month
//!   ([`crate::queries::tax_losses`]) and the income of the previous year entered by the accountant
//!   ([`crate::queries::profit_tax_regime`]). They change the profit tax, so a change of them marks
//!   the closed months «потребує перезакриття». Each is fed only when present, so the fingerprint
//!   of a month without them is the same as if the tables did not exist.
//!
//! The VAT return in the snapshot of a closed month (the snapshot `vat`) comes from its owner, the
//! VAT module (`mod-vat`, `vat_return::closing::snapshot`).
//!
//! The control relations of the financial statements at the closing of a year and the totals of the
//! balance sheet for the step `final_checks` are hooks of the financial statements module
//! (`mod-statements`).

use engine::closing::{ClosingInput, ClosingInputs};
use engine::platform::queries;
use engine::prelude::*;

/// Feeds the rows of `table` of the organization for `year` into the fingerprint, if there are any.
fn feed_year_rows(
    ctx: &dyn PostingReads,
    org: &Id,
    section: &str,
    table: &'static str,
    year: i32,
    sink: &mut dyn FnMut(&[u8]),
) -> Result<()> {
    let tables = ctx.own_tables_of(org);
    let rows: i64 = tables
        .prepare_cached(&format!(
            "SELECT COUNT(*) FROM {table} WHERE org_id = :org AND year = :year"
        ))?
        .query_row(&[(":year", &year)], |r| r.get(0))?;
    if rows == 0 {
        return Ok(());
    }
    queries::feed_own_rows(
        ctx,
        org,
        section,
        &format!("SELECT year, amount FROM {table} WHERE org_id = :org AND year = :year"),
        &[(":year", &year)],
        sink,
    )
}

/// A table of the module with rows per year, as an input of the fingerprint of the closing: the
/// rows of `table` for the year of the month shifted by `year_offset`, under `section`.
struct YearRows {
    code: &'static str,
    section: &'static str,
    table: &'static str,
    year_offset: i32,
}

impl ClosingInput for YearRows {
    fn code(&self) -> &str {
        self.code
    }

    fn feed(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        period: Period,
        sink: &mut dyn FnMut(&[u8]),
    ) -> Result<()> {
        feed_year_rows(
            ctx,
            org,
            self.section,
            self.table,
            period.year() + self.year_offset,
            sink,
        )
    }
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<ClosingInputs>(YearRows {
        code: "closing.tax_losses",
        section: "tax_losses",
        table: "pri_closing_tax_losses",
        year_offset: 0,
    });
    // The income of the previous year decides the profit tax regime (quarter or year, mandatory
    // differences: ПКУ пп. 134.1.1, п. 137.5).
    m.contribute::<ClosingInputs>(YearRows {
        code: "closing.prior_income",
        section: "prior_income",
        table: "pri_closing_prior_incomes",
        year_offset: -1,
    });
}
