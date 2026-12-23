//! The provider of [`engine::ports::ProfitTaxReturn`]: the lines of the profit tax return of a
//! period ([`crate::reports::profit_tax_declaration::profit_tax_declaration`]) that the
//! financial statements compare with the income statement (control X11 of their package).

use engine::ports::{ProfitTaxReturn, ProfitTaxReturnLines};
use engine::prelude::*;

use crate::reports::profit_tax_declaration::declaration_for;

struct Return;

impl ProfitTaxReturn for Return {
    fn lines(
        &self,
        ctx: &ReadCtx<'_>,
        org: &Id,
        period: kernel::TaxPeriod,
    ) -> Result<ProfitTaxReturnLines> {
        let decl = declaration_for(ctx, org, period)?;
        let line = |code: &str| {
            decl.lines
                .iter()
                .find(|l| l.code == code)
                .map(|l| l.amount)
                // saturate: a line that the return does not fill is zero
                .unwrap_or_default()
        };
        Ok(ProfitTaxReturnLines {
            special: decl.values.special,
            combined: decl.values.combined,
            from: decl.computation.part.from,
            to: decl.computation.part.to,
            line_01: line("01"),
            line_02: line("02"),
        })
    }
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<dyn ProfitTaxReturn>(Return);
}
