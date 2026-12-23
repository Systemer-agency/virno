//! The payer's tax payments to the budget (payment: Дт 641 / 642 / 651 Кт 311 by the subconto
//! `tax`), read by the tax calendar and by the marks of row 22 of the declaration.

use engine::prelude::*;

use crate::model::taxes::FopTax;

/// Paid amounts of a tax: debit of its account by the subconto `tax` (payments).
pub fn tax_paid(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    tax: FopTax,
    from: Date,
    to: Date,
) -> Result<Amount> {
    // A tax not seeded (a database before the module) has no payments.
    let Some(tax) = tax.find(ctx)? else {
        return Ok(Amount::ZERO);
    };
    let account = engine::core_catalogs::tax_account(&tax)?;
    // The entries of the tax account filtered by the tax, its first subconto.
    let chart = ctx.chart()?;
    let id = tax.id.to_string();
    let entries = ctx.key_entries(org, &SubcontoKey::new(&account, &id), Some(from), Some(to))?;
    Ok(entries
        .iter()
        .filter(|e| {
            chart.is_under(&e.entry.dr, &account)
                && e.entry.dr_sub[0].as_deref() == Some(id.as_str())
        })
        .fold(Amount::ZERO, |a, e| a + e.entry.amount))
}
