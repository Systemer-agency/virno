//! The port for the tax amounts of non-current assets for profit tax: the tax differences on
//! depreciation (пп. 138.1, 138.2 ПКУ) and on write-down, revaluation and impairment (п. 138.1
//! абз. 3, п. 138.2 абз. 4, 5 ПКУ), and the carrying amounts against the tax bases of the assets on
//! a date (the temporary differences of П(С)БО 17 «Податок на прибуток» for deferred tax).
//!
//! The cards, the depreciation and the tax depreciation belong to the fixed assets module, which
//! provides the port (`app.provide::<dyn AssetTaxes>(…)`); the profit tax closing calls
//! `ctx.port::<dyn AssetTaxes>()` without depending on that crate or naming its methods. Without a
//! provider (an application without fixed assets) the lookup returns `None`: there are no asset
//! differences.

use kernel::{Amount, Date, Id};

use crate::error::Result;
use crate::posting::PostingReads;

/// The carrying amount and the tax base of one asset on the balance sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AssetTaxBase {
    /// The cost less the accumulated depreciation (and the assets held for sale, 286).
    pub carrying_amount: Amount,
    /// The tax cost less the accumulated tax depreciation.
    pub tax_base: Amount,
}

/// The tax differences of depreciation of a period (пп. 138.1, 138.2 ПКУ).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DepreciationDifferences {
    /// The accounting depreciation (increases the result, п. 138.1).
    pub accounting_depreciation: Amount,
    /// The tax depreciation (decreases the result, п. 138.2).
    pub tax_depreciation: Amount,
    /// The accounting residual value of the assets sold or liquidated (increases the result).
    pub disposed_book_value: Amount,
    /// The tax residual value of the assets sold or liquidated (decreases the result).
    pub disposed_tax_book_value: Amount,
}

/// The tax differences of a period for the write-down and impairment of fixed and intangible assets
/// and for their reversal (п. 138.1 абз. 3, п. 138.2 абз. 4, 5 ПКУ). Only fixed assets under ПКУ
/// пп. 14.1.138 and intangible assets count, and the owner of the cards decides which those are (by
/// the tax group of the card), not the account of the entry.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RevaluationDifferences {
    /// The write-down (уцінка, Дт 975) and the impairment losses (Дт 972) included in the
    /// expenses (increase the result, п. 138.1 абз. 3, РІ 1.1.1.1).
    pub impairment: Amount,
    /// The revaluation within the write-down previously included in expenses (Кт 746; reduces the
    /// result, п. 138.2 абз. 4, РІ 1.2.1.1).
    pub revaluation_gain: Amount,
    /// The impairment reversal within the losses previously included in expenses (Кт 742; reduces
    /// the result, п. 138.2 абз. 5, РІ 1.2.1.2).
    pub impairment_reversal: Amount,
    /// Entries of the figures above that have no card in the subconto, on an account whose asset
    /// may or may not be a fixed asset (100, 102–109, 113–117, 131, 132). They are treated as fixed
    /// assets and the accountant is warned; this is the sum of their amounts.
    pub assumed_without_card: Amount,
    /// The accounts of [`Self::assumed_without_card`], in order, each once.
    pub assumed_accounts: Vec<String>,
    /// The write-down and impairment (Дт 975 / 972) of assets that are neither fixed assets under
    /// ПКУ пп. 14.1.138 nor intangible assets (land, library funds, low-value assets, assets not
    /// above 20 000 грн): they stay in the result, with no difference.
    pub outside_impairment: Amount,
    /// The revaluation and the reversal of the impairment (Кт 746 / 742) of such assets.
    pub outside_gain: Amount,
    /// The reversals of the period above a limit, by object and pair: either above the accounting
    /// limit, which is a mistake (НП(С)БО 7 п. 19, 20; НП(С)БО 28 п. 4, 18), or within it but above
    /// the pair's tax limit of п. 138.2 абз. 4, 5 ПКУ. Both stay in the result.
    pub excesses: Vec<ReversalExcess>,
    /// The write-down and revaluation (Дт 975, Кт 746) of investment property (100) in the period.
    /// НП(С)БО 7 does not revalue investment property (НП(С)БО 32 п. 18, 22: 710 / 940 at fair
    /// value), so this is an unusual entry; it is counted as a fixed asset (unverified).
    pub investment_property_revaluation: Amount,
}

/// A period's reversals on one object (Кт 746: revaluation, Кт 742: impairment reversal) above the
/// accounting limit or above the tax limit of п. 138.2 абз. 4, 5 ПКУ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReversalExcess {
    /// The name of the card, or `None` for the entries without a card on `account`.
    pub card: Option<String>,
    /// The asset account of the entries (the account of the card, or of its depreciation).
    pub account: String,
    /// The reversal of the impairment (742), not the revaluation (746).
    pub impairment: bool,
    /// The reversals of the period on the object.
    pub reversal: Amount,
    /// The accounting limit before these reversals: the write-downs and impairment losses not yet
    /// covered by revaluations and reversals (НП(С)БО 7 п. 20). For a reversal of impairment the
    /// limit is also capped by the losses not yet reversed (НП(С)БО 28 п. 4, 18).
    pub limit: Amount,
    /// The part above the accounting limit: an accounting mistake that stays in the result.
    pub excess: Amount,
    /// The part within the accounting limit but above the tax limit of its pair: a revaluation
    /// within the impairment losses (a provisional decision). It is correct in accounting, but the
    /// result is not reduced by it.
    pub cross: Amount,
}

/// The tax amounts of one tax group of ПКУ пп. 138.3.3 (fixed assets and other non-current assets)
/// or п. 138.3.4 (intangible assets) for a period. They fill the rows of appendix АМ of the profit
/// tax return (J0110630: the balance value of the group at the beginning and at the end of the
/// reporting period, графи 3, 4; the tax depreciation, графа 5).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TaxGroupFigures {
    /// Code of the group as on the card (field `taxGroup`): `2`, `3.1`, `3.2`, `3.3`, `4`,
    /// `4.1`, `5` … `16`; intangible assets `NMA1` … `NMA6`.
    pub group: String,
    /// The tax residual value (tax cost − accumulated tax depreciation) of the group's assets on
    /// the balance sheet at the beginning of `from`.
    pub tax_value_begin: Amount,
    /// The same at the end of `to`.
    pub tax_value_end: Amount,
    /// The depreciation differences of the group's assets for `from..=to`.
    pub differences: DepreciationDifferences,
}

/// The tax amounts of an organization's non-current assets.
#[engine_macros::scoped]
pub trait AssetTaxes: Send + Sync {
    /// The carrying amount and the tax base of every asset of `org` on the balance sheet at the
    /// end of `date`.
    fn tax_bases(&self, ctx: &dyn PostingReads, org: &Id, date: Date) -> Result<Vec<AssetTaxBase>>;

    /// The tax differences of depreciation of `org` for the dates `from..=to`.
    fn depreciation_differences(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        from: Date,
        to: Date,
    ) -> Result<DepreciationDifferences>;

    /// The differences of the write-down, the revaluation and the impairment of `org` for the
    /// dates `from..=to` (п. 138.1 абз. 3, п. 138.2 абз. 4, 5 ПКУ).
    fn revaluation_differences(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        from: Date,
        to: Date,
    ) -> Result<RevaluationDifferences>;

    /// The amounts of `org` by tax group for `from..=to` (the appendix АМ), in group order; groups
    /// with no assets and no movements are left out. The differences of all groups add up to
    /// [`AssetTaxes::depreciation_differences`].
    fn by_tax_group(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        from: Date,
        to: Date,
    ) -> Result<Vec<TaxGroupFigures>>;
}
