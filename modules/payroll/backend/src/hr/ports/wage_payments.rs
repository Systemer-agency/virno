//! `engine::ports::WagePayments`: the months of an organization's posted «Виплата зарплати» on a
//! date. A month is the document's «За місяць» (the wages of the month, its first half, or the debt
//! of an earlier month); otherwise it is the month of the payment (vacation pay, a fee paid without
//! a month). The tax payment of the same day names this period (наказ Мінфіну № 148, розд. II п. 2,
//! приклад 4).

use engine::prelude::*;
use engine::typed::TypedRow;

use crate::payroll::PAYMENT_DOC;
use crate::payroll::SalaryPaymentHeader;

/// The provider of the port.
pub struct WagePaymentsPort;

impl engine::ports::WagePayments for WagePaymentsPort {
    fn months_paid_on(
        &self,
        ctx: &dyn engine::BoundedReads,
        org: &Id,
        date: Date,
    ) -> Result<Vec<Period>> {
        if ctx.app().document_meta(PAYMENT_DOC).is_none() {
            return Ok(Vec::new());
        }
        // The posted payments of the day: the type × the organization × one date.
        let docs = ctx.documents_of_period(org, PAYMENT_DOC, date, date)?;
        let mut out: Vec<Period> = Vec::new();
        for d in docs {
            let month = d
                .header
                .read(SalaryPaymentHeader::F.period)?
                // saturate: a blank «За місяць» means the month of the payment (vacation pay, a
                // fee)
                .unwrap_or(Period::of(d.date));
            if !out.contains(&month) {
                out.push(month);
            }
        }
        out.sort();
        Ok(out)
    }
}
