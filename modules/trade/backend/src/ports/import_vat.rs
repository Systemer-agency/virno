//! The provider of the port `engine::ports::ImportVat`: the VAT paid at customs from the register
//! `trade.customs_vat` of the customs declarations ([`crate::registers::CUSTOMS_REGISTER`]), one
//! movement per declaration and VAT rate, signed (a reversal is negative). The VAT module reads it
//! for line 11 of the VAT return and for ΣМитн of the VAT account limit.

use engine::ports::{ImportVat, ImportVatMove};
use engine::prelude::*;

use engine::typed::RegisterRecord;

use crate::registers::CUSTOMS_REGISTER;
use crate::registers::customs_vat::CustomsVatMove;

/// [`ImportVat`] over the register `trade.customs_vat`.
pub struct CustomsDeclarations;

impl ImportVat for CustomsDeclarations {
    fn movements(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        from: Option<Date>,
        to: Date,
    ) -> Result<Vec<ImportVatMove>> {
        let mut q = MovementQuery::new(CUSTOMS_REGISTER, *org).through(MomentBound::end_of_day(to));
        if let Some(from) = from {
            q = q.after(MomentBound::start_of_day(from));
        }
        ctx.movements(&q)?
            .into_iter()
            .map(|m| {
                let r = CustomsVatMove::from_movement(&m)?;
                // a reversal is negative
                let signed = |v: Amount| if m.sign < 0 { -v } else { v };
                Ok(ImportVatMove {
                    recorder: m.recorder_id,
                    date: m.moment.date,
                    rate: r.rate,
                    base: signed(r.base),
                    vat: signed(r.vat),
                })
            })
            .collect()
    }

    fn first_date(&self, ctx: &dyn engine::BoundedReads, org: &Id) -> Result<Option<Date>> {
        ctx.first_movement_date(CUSTOMS_REGISTER, org)
    }
}

/// Provides the port.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<dyn ImportVat>(CustomsDeclarations);
}
