//! The provider of `engine::ports::VatReturn`: the lines and totals of a month's VAT return
//! ([`crate::vat_return::queries::declaration::build`], the same as `vat.declaration.get` without
//! the preview of the DPS file).

use engine::ports::{VatReturn, VatReturnFigures, VatReturnLine};
use engine::prelude::*;

use crate::vat_return::queries::declaration;

/// [`VatReturn`] over the declaration of the module.
pub struct Declarations;

impl VatReturn for Declarations {
    fn declaration(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        period: Period,
    ) -> Result<VatReturnFigures> {
        let d = declaration::build(ctx, org, period, None)?;
        Ok(VatReturnFigures {
            period_label: d.period_label,
            lines: d
                .lines
                .into_iter()
                .map(|l| VatReturnLine {
                    code: l.code,
                    label: l.label,
                    base: l.base,
                    vat: l.vat,
                })
                .collect(),
            liabilities: d.liabilities,
            credit: d.credit,
            carried_in: d.carried_in,
            payable: d.payable,
            negative: d.negative,
            refundable: d.refundable,
            notes: d.notes,
        })
    }
}
