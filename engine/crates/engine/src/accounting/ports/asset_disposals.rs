//! The port for the disposal of a fixed asset by a document of another module: the return of a
//! finance-leased object to the lessor without a buy-out (`finance.lease_return`). The object of a
//! finance lease is a fixed asset of the lessee (НП(С)БО 14 розд. II п. 2); returning it is a
//! disposal (НП(С)БО 7 п. 33): the depreciation of the month (п. 29: it stops from the month after
//! the disposal), the write-off of the accumulated depreciation and of the residual value, and the
//! tax register of the asset (the differences of ст. 138 ПКУ), the same as a liquidation in the
//! fixed assets module. For VAT the return is a supply of goods (ПКУ пп. «а» пп. 14.1.191
//! «повернення матеріальних активів згідно з договором про фінансовий лізинг»): an organization
//! that is a VAT payer charges the liabilities on a base not lower than the residual value at the
//! start of the month (п. 188.1 абз. 2, норма пряма).
//!
//! The asset cards, the depreciation and the asset registers belong to the fixed assets module,
//! which provides the port; the lease module calls `ctx.service::<dyn AssetDisposals>()` and
//! declares it required (`requires`), because without the fixed assets module a finance lease has
//! no asset to return.

use kernel::{Amount, Id, MomentBound};

use crate::document::{Document, MovementSet};
use crate::error::Result;
use crate::posting::PostingCtx;

/// What a document disposes of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetDisposalRequest {
    /// The card of the fixed asset.
    pub asset: Id,
    /// The residual value account: 976 «Списання необоротних активів».
    pub residual_account: String,
    /// What the entries call the disposal («Повернення лізингодавцю»).
    pub what: String,
    /// The counterparty and the contract the asset is supplied to: when the organization is a VAT
    /// payer, the VAT liabilities of the minimum base (п. 188.1 ПКУ) are charged for them.
    pub supply_to: Option<[Id; 2]>,
    /// The price of the supply without VAT (the caller books the VAT on it): the minimum base
    /// charges only the amount by which the residual value at the start of the month exceeds this
    /// price.
    pub price: Amount,
}

/// The amounts of a disposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DisposedAsset {
    /// The accumulated depreciation written off (with the depreciation of the month).
    pub accumulated: Amount,
    /// The residual value written off to the account of the request.
    pub residual: Amount,
    /// The VAT liabilities charged on the minimum base; zero if none.
    pub vat: Amount,
}

/// The disposal of fixed assets for the documents of other modules.
#[engine_macros::scoped]
pub trait AssetDisposals: Send + Sync {
    /// Whether `asset` of `org` is in use after the movements through `at` (put into use, neither
    /// disposed nor held for sale): only such an asset is disposed of by [`Self::dispose`].
    fn in_use(
        &self,
        ctx: &dyn crate::posting::BoundedReads,
        org: &Id,
        asset: crate::typed::Ref<crate::accounting::assets::FixedAsset>,
        at: MomentBound,
    ) -> Result<bool>;

    /// Books into `set` the disposal of the asset in `req` by the posting document `doc`: the
    /// depreciation of the month, Дт 13x Кт 10x for the accumulated depreciation, Дт
    /// `residual_account` Кт 10x for the residual value, the tax register and the usage register,
    /// plus the VAT on the minimum base when `supply_to` is given and the organization is a VAT
    /// payer. An asset that is not in use is a validation error on `field` of the document.
    fn dispose(
        &self,
        ctx: &PostingCtx<'_>,
        doc: &Document,
        set: &mut MovementSet,
        req: &AssetDisposalRequest,
        field: &str,
    ) -> Result<DisposedAsset>;
}
