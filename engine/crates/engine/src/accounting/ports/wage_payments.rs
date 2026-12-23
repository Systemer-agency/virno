//! The port of wage payments: which months of income the organization paid on a date, that is, the
//! period of the PDFO, the military levy and the ESV paid with them. The payroll provides it
//! (`app.provide::<dyn WagePayments>(…)`); the tax payment of the money module
//! (`cash.bank_payment`, «Сплата податків і зборів») names the period in the purpose of the payment
//! without knowing the documents of the payroll. Without a provider
//! `ctx.port::<dyn WagePayments>()` is `None`, and the purpose names the previous month.
//!
//! Наказ Мінфіну від 22.03.2023 № 148, розд. II п. 2 and приклад 4: the additional information in
//! the purpose names the period the income was accrued for («єдиний внесок, нарахований на суму
//! заробітної плати за першу половину лютого 2022 року»), not the month of the payment.

use kernel::{Date, Id, Period};

use crate::error::Result;

/// The wage payments of the payroll.
#[engine_macros::scoped]
pub trait WagePayments: Send + Sync {
    /// The months of the income (wages, fees) that the posted payments of `org` dated `date` were
    /// for, in order and without repeats; empty if no wages were paid on the date.
    fn months_paid_on(
        &self,
        ctx: &dyn crate::posting::BoundedReads,
        org: &Id,
        date: Date,
    ) -> Result<Vec<Period>>;
}
