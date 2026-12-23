//! The port of a month's VAT return (the declaration J0200126, наказ Мінфіну від 28.01.2016 № 21 у
//! ред. наказу від 09.08.2024 № 400): its lines and totals for another module's reports and
//! snapshot of a closed month.
//!
//! The return belongs to the VAT module, which provides the port
//! (`app.provide::<dyn VatReturn>(…)`); the closing module (the report «Декларація з ПДВ», the
//! figures of a closed month and of `closing.impact.start`) asks `ctx.port::<dyn VatReturn>()`
//! without depending on that crate or naming its methods. Without a provider the lookup returns
//! `None`: the return is not available.

use kernel::{Amount, Id, Period};

use crate::error::Result;
use crate::posting::PostingReads;

/// A line of the VAT return (`1.1`, `9`, `10.1`, `25` …).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct VatReturnLine {
    pub code: String,
    pub label: String,
    /// The volume of supplies / purchases without VAT.
    pub base: Amount,
    pub vat: Amount,
}

/// The VAT return of a month.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct VatReturnFigures {
    /// The reporting period in words: «березень 2027 року», «I квартал 2027 року» (п. 202.1,
    /// 202.3 ПКУ).
    pub period_label: String,
    pub lines: Vec<VatReturnLine>,
    /// Total liabilities (line 9).
    pub liabilities: Amount,
    /// The tax credit of the period (line 17 without the negative value carried in).
    pub credit: Amount,
    /// The negative value carried from the previous period (line 16.1).
    pub carried_in: Amount,
    /// VAT payable (line 18).
    pub payable: Amount,
    /// The negative value of the period (line 19).
    pub negative: Amount,
    /// The negative value carried to the next period (line 21).
    pub refundable: Amount,
    /// Notes for the accountant, with codes from the catalogue of the VAT module.
    pub notes: crate::notice::Notices,
}

/// The VAT return of an organization.
#[engine_macros::scoped]
pub trait VatReturn: Send + Sync {
    /// The VAT return of `org` whose reporting period ends in the month `period`: a month, or the
    /// quarter of a ФОП (п. 202.3 ПКУ). Returns an error for an organization that files none and
    /// for a month inside a quarter.
    fn declaration(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        period: Period,
    ) -> Result<VatReturnFigures>;
}
