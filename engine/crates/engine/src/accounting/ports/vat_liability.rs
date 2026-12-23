//! The port for the debit balance of 643 «Податкові зобов'язання» that a module explains on its
//! contracts.
//!
//! The VAT check of the books (`vat.pending_liabilities_match_643` of the VAT module) expects the
//! debit balance of 643 on a contract to be the VAT of the advances not yet closed by a shipment
//! (and of the documents waiting for their registration). A supply whose first event is not the
//! recognition of its revenue lawfully keeps the VAT on Dt 643 for longer. Goods handed over to a
//! commission agent are a supply (пп. «е» пп. 14.1.191, п. 187.1 ПКУ), so the tax invoice of the
//! transfer gives Dt 643 Ct 641, while the revenue (Dt 70x Ct 643) comes only with the agent's
//! report (НП(С)БО 15 п. 8). The module that makes such supplies provides the port
//! (`app.provide::<dyn VatLiabilityExplainer>(…)`); the VAT module adds what it explains to the
//! expected balance, without depending on that crate. Without a provider nothing is explained.

use chrono::NaiveDate;
use kernel::{Amount, Id};

use crate::error::Result;
use crate::posting::PostingReads;

/// The VAT a module explains on the debit of 643 of one contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Explained643 {
    pub counterparty: Id,
    pub contract: Id,
    /// The VAT of the liabilities charged on the first event of supplies whose revenue is not
    /// recognized yet (Dt 643).
    pub vat: Amount,
}

/// The debit balance of 643 a module explains.
#[engine_macros::scoped]
pub trait VatLiabilityExplainer: Send + Sync {
    /// What the module explains on the contracts of `org` at the end of `on`, leaving out contracts
    /// with nothing to explain: the balance of 643 of the kind
    /// [`Kind643::Consignment`](crate::accounting::vat::Kind643).
    fn explained_643(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        on: NaiveDate,
    ) -> Result<Vec<Explained643>>;

    /// The kind of the analytics «Вид залишку ПДВ» on 643 that a contract of the module takes when
    /// nothing else names it (a manual operation, a row of the opening balances): for a contract
    /// with a commission agent it is «товари в комісіонера». `None` if the contract is not the
    /// module's.
    fn default_643_kind(
        &self,
        ctx: &dyn engine::BoundedReads,
        contract: &Id,
    ) -> Result<Option<crate::accounting::vat::Kind643>>;
}
