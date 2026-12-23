//! Д6 of the VAT return (J0215826): the rows of the applications with a complaint for the months of
//! the return (columns 2–9) and the number of sheets of the copies (`HEXPL`;
//! `crate::vat_return::complaint`), used by [`super::j0200126`].

use engine::core_catalogs::CounterpartyData;
use engine::prelude::*;
use engine::tax_profile::VatReturnPeriod;
use engine::typed::{FieldSet, TypedRow};
use regforms::FormData;
use regforms::forms::{Int, J0215826, J0215826Code};

use crate::vat_return::complaint::{ComplaintHeader, ComplaintKind, ROWS_TABLE};
use crate::vat_return::queries::declaration;

/// Builds Д6 of `org` for the months of `span`.
pub(super) fn annex_d6(
    ctx: &ReadCtx<'_>,
    org: &Id,
    span: &VatReturnPeriod,
    code: J0215826Code,
) -> Result<FormData> {
    let mut f = J0215826::new();
    let mut n = 0u32;
    let mut sheets = 0i64;
    for doc in super::period::over(&declaration::months_of(span), |p| {
        crate::vat_return::complaint::posted_in(ctx, org, p)
    })? {
        sheets += ComplaintHeader::read_draft(&doc.header)
            .strict()?
            .sheets
            // saturate: a complaint without the number of sheets adds none
            .unwrap_or(0)
            .max(0);
        for r in doc.table_draft(ROWS_TABLE).strict()? {
            n += 1;
            // saturate: a row without a kind is about a tax invoice, the default of the field
            let label = r.kind.unwrap_or(ComplaintKind::TaxInvoice).label();
            f.T1RXXXXG2S.set(n, label);
            let name = match r.counterparty {
                Some(id) => counterparty_name(ctx, id.id())?,
                None => String::new(),
            };
            if !name.trim().is_empty() {
                f.T1RXXXXG3S.set(n, name.trim());
            }
            // saturate: a row without ІПН has none
            let ipn = r.ipn.unwrap_or_default();
            if !ipn.trim().is_empty() {
                f.T1RXXXXG4.set(n, Int::code(ipn.trim()));
            }
            if let Some(date) = r.doc_date {
                f.T1RXXXXG5D.set(n, date);
            }
            // saturate: a row without the number of the document has none
            let number = r.doc_number.unwrap_or_default();
            if !number.trim().is_empty() {
                f.T1RXXXXG6S.set(n, number.trim());
            }
            // saturate: a blank amount in a row is zero, as the form shows it
            f.T1RXXXXG7.set(n, r.base.unwrap_or(Amount::ZERO));
            // saturate: a blank VAT of a row is zero, as the form shows it
            f.T1RXXXXG8.set(n, r.vat.unwrap_or(Amount::ZERO));
            f.T1RXXXXG9S
                // saturate: a row without a description has none
                .set(n, r.description.unwrap_or_default().trim());
        }
    }
    if sheets > 0 {
        f.HEXPL = Some(Int::from(sheets));
    }
    Ok(f.into_data(code))
}

/// The name of a counterparty for column 3: the full name of its card, else its short name;
/// blank for a card that is not found.
fn counterparty_name(ctx: &ReadCtx<'_>, id: Id) -> Result<String> {
    let Some(c) = ctx.catalog_item_opt(&id)? else {
        return Ok(String::new());
    };
    let full = c.data.read(CounterpartyData::F.full_name)?;
    // saturate: a card without the full name: the short name right below
    let full = full.unwrap_or_default();
    Ok(if full.trim().is_empty() { c.name } else { full })
}
