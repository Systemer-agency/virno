//! The port for the objects an organization holds under a finance lease: an entrepreneur on the
//! general system may choose to depreciate them before the ownership passes (the option of the
//! single tax module), and the contract that says so belongs to the finance module.
//!
//! mod-finance provides the port, mod-fop asks it. Without a provider there are no finance leases.

use kernel::{Date, Id};

use crate::accounting::assets::card::FixedAsset;
use crate::error::Result;
use crate::posting::PostingReads;
use crate::typed::Ref;

/// The objects of the finance leases in which the organization is the lessee.
#[engine_macros::scoped]
pub trait LeasedAssets: Send + Sync {
    /// The objects of the contracts of finance lease of `org` that started by `to`, each once.
    fn under_finance_lease(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        to: Date,
    ) -> Result<Vec<Ref<FixedAsset>>>;
}
