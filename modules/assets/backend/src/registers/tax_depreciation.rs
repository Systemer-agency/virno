//! Register `assets.tax_depreciation` «Податкова амортизація»: the tax cost and the accumulated tax
//! depreciation of every asset (ПКУ п. 138.3), by the operation that moved them, and, for an asset
//! held for sale, its book residual value on the day of the reclassification.
//!
//! Until it leaves 286, an asset held for sale keeps two sums here: the tax residual value (the tax
//! cost less the tax depreciation, frozen because the closing step depreciates only the assets in
//! use) and the book residual value moved to 286 ([`TaxRecord::book`]). Its disposal writes off
//! both: in the differences of ст. 138 ПКУ, row 1.1.2 is the second and row 1.2.2 the first.

use engine::assets::FixedAsset;
use engine::prelude::*;
use engine::typed::{FieldEnum, Ref, RegisterRecord};
use kernel::BookCost;

/// Tax depreciation register: tax cost and accumulated tax depreciation.
pub const REG_TAX: &str = TaxRecord::CODE;

/// The `operation` dimension of `assets.tax_depreciation`: what moved the tax cost or the accumulated
/// tax depreciation.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaxOp {
    #[value(code = "COMMISSIONING", label = "Введення в експлуатацію")]
    Commissioning,
    #[value(code = "OPENING", label = "Введення залишків")]
    Opening,
    #[value(code = "ACCRUAL", label = "Нарахування амортизації")]
    Accrual,
    #[value(code = "DISPOSAL", label = "Вибуття")]
    Disposal,
    /// Reclassification to held for sale (НП(С)БО 27) and the disposal from 286: it moves only the
    /// book residual value of the asset on the day of the reclassification ([`TaxRecord::book`]),
    /// in at the reclassification and out at the sale or liquidation from 286. The tax cost and the
    /// accumulated tax depreciation stay unchanged until the disposal (ПКУ п. 138.2 абз. 3).
    #[value(
        code = "HELD_FOR_SALE",
        label = "Переведення до утримуваних для продажу"
    )]
    HeldForSale,
    /// Improvement (modernization) of an asset in use: increase of the tax cost
    /// (ПКУ пп. 138.3.1; П(С)БО 7 п. 14).
    #[value(code = "IMPROVEMENT", label = "Поліпшення")]
    Improvement,
    /// The compensating VAT liabilities of the purchase (п. 199.1 ПКУ) charged when the asset is
    /// in use: a part of its initial cost (НП(С)БО 7 п. 8; ПКУ пп. 138.3.1).
    #[value(
        code = "ACQUISITION_TAX",
        label = "ПЗ за ст. 199 ПКУ у первісній вартості"
    )]
    AcquisitionTax,
}

/// A record of `assets.tax_depreciation`: the tax cost and the accumulated tax depreciation of an asset
/// by the operation.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "assets.tax_depreciation",
    label = "Податкова амортизація",
    balance
)]
pub struct TaxRecord {
    #[dim(label = "Необоротний актив")]
    pub asset: Ref<FixedAsset>,
    #[dim(label = "Операція")]
    pub operation: TaxOp,
    #[resource(label = "Вартість (податковий облік)")]
    pub cost: Amount,
    #[resource(label = "Накопичена амортизація (податковий облік)")]
    pub amount: Amount,
    /// The book residual value of an asset held for sale on the day of the reclassification (row
    /// 1.1.2 at its disposal from 286); zero in every other operation.
    #[resource(label = "Залишкова вартість на день переведення до утримуваних для продажу")]
    pub book: BookCost,
}

impl TaxRecord {
    /// A change of the tax cost by `operation`.
    pub fn cost(asset: Ref<FixedAsset>, operation: TaxOp, cost: Amount) -> Self {
        TaxRecord {
            asset,
            operation,
            cost,
            amount: Amount::ZERO,
            book: BookCost::ZERO,
        }
    }

    /// A change of the accumulated tax depreciation by `operation`.
    pub fn accrual(asset: Ref<FixedAsset>, operation: TaxOp, amount: Amount) -> Self {
        TaxRecord {
            asset,
            operation,
            cost: Amount::ZERO,
            amount,
            book: BookCost::ZERO,
        }
    }

    /// The book residual value an asset held for sale carries from the reclassification to its
    /// disposal from 286 (operation [`TaxOp::HeldForSale`]).
    pub fn held(asset: Ref<FixedAsset>, book: BookCost) -> Self {
        TaxRecord {
            asset,
            operation: TaxOp::HeldForSale,
            cost: Amount::ZERO,
            amount: Amount::ZERO,
            book,
        }
    }

    /// A write-off of the tax cost and the accumulated tax depreciation of an asset (its
    /// disposal).
    pub fn written_off(asset: Ref<FixedAsset>, cost: Amount, amount: Amount) -> Self {
        TaxRecord {
            asset,
            operation: TaxOp::Disposal,
            cost,
            amount,
            book: BookCost::ZERO,
        }
    }
}

impl TaxRecord {
    /// The record of a stored movement; a malformed one is an error, not a skipped row.
    pub fn of(m: &StoredMovement) -> Result<TaxRecord> {
        TaxRecord::from_reg_row(&m.row)
    }

    /// The movements of an asset (any, when `None`) by an operation (any, when `None`).
    pub fn filter(asset: Option<Ref<FixedAsset>>, operation: Option<TaxOp>) -> DimFilter {
        let f = TaxRecord::F;
        DimFilter::new()
            .dim_opt(f.asset, asset.as_ref())
            .dim_opt(f.operation, operation.as_ref())
    }
}

/// The codes of the `operation` dimension with their labels.
pub const OPERATIONS: &[(&str, &str)] = TaxOp::OPTIONS;

/// Labels of the `operation` dimension ([`OPERATIONS`]).
pub fn operation_label(code: &str) -> &'static str {
    // saturate: an unknown code shows as itself
    TaxOp::parse(code).map_or("", TaxOp::label)
}

/// The definition of the register (generated from [`TaxRecord`]).
pub fn def() -> RegisterDef {
    TaxRecord::register_def()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operation_labels() {
        assert_eq!(
            operation_label(TaxOp::Accrual.code()),
            "Нарахування амортизації"
        );
        assert_eq!(operation_label("x"), "");
        assert_eq!(def().code, REG_TAX);
    }
}
