//! The port of the taxes that become a part of the initial cost of a non-current asset after its
//! receipt: the compensating VAT liabilities of a purchase used partly in untaxed supplies
//! (п. 199.1 ПКУ) are «суми непрямих податків у зв'язку з придбанням (створенням) основних
//! засобів (якщо вони не відшкодовуються підприємству)» (НП(С)БО 7 п. 8), whether the asset is
//! already in use or not.
//!
//! The liabilities are computed by mod-vat, the cost and the depreciation of an asset belong to
//! mod-assets, which provides the port; without it (an application without fixed assets) the
//! liabilities are expenses of the month.

use kernel::{Amount, Id, MomentBound};

use crate::accounting::assets::FixedAsset;
use crate::document::{Document, MovementSet};
use crate::error::Result;
use crate::gl::GlEntry;
use crate::posting::{BoundedReads, PostingReads};
use crate::typed::{Account, Ref};

/// An asset of a document of purchase and the VAT of its rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcquiredAsset {
    pub asset: Ref<FixedAsset>,
    /// The code of the VAT rate of the rows.
    pub rate: String,
    pub vat: Amount,
}

/// How a tax joins the cost of an asset.
#[derive(Debug, Clone)]
pub struct CapitalizedTax {
    /// The debit: the account of the asset in use, or of its capital investments (15x) before the
    /// commissioning; the asset is the first subconto.
    pub account: Account,
    /// The rest of the operation: the tax cost of the asset, the depreciation of an asset written
    /// off at the commissioning (НП(С)БО 7 п. 27 абз. 2).
    pub movements: MovementSet,
}

/// A tax that is not recoverable, to be added to the cost of an asset.
#[derive(Debug, Clone, Copy)]
pub struct TaxPart<'a> {
    /// Negative — taken back.
    pub amount: Amount,
    pub at: MomentBound,
    /// The calculator that writes the parts: its rows in the ledger are its own previous result,
    /// so they are not read. By them the same run would give one answer over the books and another
    /// over the books without them (a full recalculation).
    pub writer: &'a str,
    /// The entries of the parts before this one, made by the same run.
    pub before: &'a [GlEntry],
}

/// The initial cost of the non-current assets for the taxes of their purchase.
#[engine_macros::scoped]
pub trait AssetTaxCost: Send + Sync {
    /// The register of the assets in use, its first dimension the asset. An asset put into use or
    /// disposed of by a document entered later, with an earlier date, changes the account its tax
    /// joins, so the calculator of the taxes watches it.
    fn in_use_register(&self) -> &'static str;

    /// The assets the document of purchase `doc` brings; empty — not a document of assets.
    fn acquired(&self, ctx: &dyn BoundedReads, doc: &Document) -> Result<Vec<AcquiredAsset>>;

    /// `part` of a tax added to the cost of `asset` of `org`. `None` — the asset is off the books or
    /// fully depreciated: there is no cost to add it to.
    fn capitalize(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        asset: Ref<FixedAsset>,
        part: TaxPart<'_>,
    ) -> Result<Option<CapitalizedTax>>;
}
