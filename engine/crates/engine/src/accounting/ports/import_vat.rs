//! The port for the VAT paid at customs on imports of goods: line 11 of the VAT return and ΣМитн in
//! the electronic VAT account limit (п. 187.8, 198.2, 200¹.3 ПКУ).
//!
//! The customs declarations and their register belong to the trade module, which provides the port
//! (`app.provide::<dyn ImportVat>(…)`); the VAT module calls `ctx.port::<dyn ImportVat>()` without
//! depending on that crate or naming its register. Without a provider (an application without
//! imports) the lookup returns `None` and the VAT paid at customs is only what the general ledger
//! shows (Dt 641 Ct 377).

use kernel::{Amount, Date, Id};

use crate::error::Result;
use crate::posting::PostingReads;

/// The VAT paid at customs by one declaration at one rate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportVatMove {
    /// The customs declaration.
    pub recorder: Id,
    pub date: Date,
    /// The VAT rate code (`20`, `14`, `7`, …; empty when not given).
    pub rate: String,
    /// The VAT base (customs value + duty + excise), negative for a reversal.
    pub base: Amount,
    /// The VAT, negative for a reversal.
    pub vat: Amount,
}

/// The VAT paid at customs of an organization.
#[engine_macros::scoped]
pub trait ImportVat: Send + Sync {
    /// The VAT of the customs declarations of `org` from the start of `from` (from the
    /// beginning without it) through the end of `to`, in movement order.
    fn movements(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        from: Option<Date>,
        to: Date,
    ) -> Result<Vec<ImportVatMove>>;

    /// The date of the first VAT paid at customs for `org`.
    fn first_date(&self, ctx: &dyn crate::posting::BoundedReads, org: &Id) -> Result<Option<Date>>;
}
