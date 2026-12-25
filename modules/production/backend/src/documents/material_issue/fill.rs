//! The command «Заповнити за специфікацією» of the requisition.
//!
//! One requisition may carry the materials of several products (the row «Продукт» overrides the
//! product of the header): the command replaces the rows of the product of the header only — its
//! own earlier rows and the rows without a product, which belong to the header product — and
//! keeps the rows of the other products and the rows marked «понад норму» (they are not the norm). The filled rows name the product, so «шафи × 5», then
//! «комоди × 4» fill one document, and filling the same product again does not double it (as BAS
//! «Заповнити за нормами» по кількох виробах).

use engine::prelude::*;
use engine::typed::TypedRow;

use super::{MaterialIssueHeader, MaterialIssueLine, MaterialIssueTables};
use crate::documents::common::spec_of;

/// `production.materials.fill` of a requisition: fills in the materials of its product's
/// specification for `outputQty` (rows = norm × qty / qtyBase).
pub(crate) fn fill_by_spec(ctx: &ReadCtx<'_>, doc: &mut Document) -> Result<()> {
    let f = MaterialIssueHeader::F;
    let l = MaterialIssueLine::F;
    let mut errors = Vec::new();
    let product = doc.header.read(f.product)?;
    // saturate: a blank field of a draft counts as zero, as in the form and in the recalculation
    let qty = doc.header.read(f.output_qty)?.unwrap_or(Qty::ZERO);
    if product.is_none() {
        errors.push(FieldError::new(
            f.product.name(),
            "Вкажіть продукт, щоб заповнити вимогу за специфікацією",
        ));
    }
    if !qty.is_positive() {
        errors.push(FieldError::new(
            f.output_qty.name(),
            "Вкажіть кількість продукції, на яку потрібні матеріали",
        ));
    }
    Error::check(errors)?;
    let Some(product) = product else {
        return Ok(());
    };
    let Some(spec) = spec_of(ctx, doc, product, None)? else {
        return Err(Error::field(
            f.product.name(),
            format!(
                "Для «{}» немає специфікації на {}: створіть її в довіднику «Специфікації»",
                ctx.repr(&product.to_string())?,
                kernel::format_date_ua(doc.date)
            ),
        ));
    };
    let rows = doc.rows_mut(MaterialIssueTables::F.materials.name());
    let mut kept = Vec::new();
    for row in rows.drain(..) {
        let marked = row.read(l.above_norm_reason)?.is_some();
        if marked || row.read(l.product)?.is_some_and(|p| p != product) {
            kept.push(row);
        }
    }
    rows.extend(kept);
    for (m, norm) in spec.norms_for(qty) {
        let mut row = Row::new();
        row.write(l.item, m.item);
        row.write(l.product, product);
        row.write(l.qty, norm);
        row.write(l.requested_qty, norm);
        if let Some(e) = m.expense_item {
            row.write(l.expense_item, e);
        }
        rows.push(row);
    }
    Ok(())
}
