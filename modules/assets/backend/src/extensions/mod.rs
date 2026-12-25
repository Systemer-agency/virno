//! What the module adds to objects it does not own: one file per target, with its fields and
//! behaviour together.
//!
//! * [`fixed_asset`]: the depreciation on the core card of a fixed asset (its fields in two places,
//!   the history of the estimates, the derived data, the rules of the card, its place in the
//!   section «ОЗ і НМА»).

pub mod acquisition_tax;
pub mod disposal_docs;
pub mod fixed_asset;

use engine::ModuleBuilder;

/// Registers the extensions. The two of the card are registered in the order of the places of their
/// fields (after «Рахунок обліку», then after «Підрозділ»).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.extend::<fixed_asset::DepreciationAccountOfAsset>()
        .extend::<fixed_asset::DepreciationOfAsset>()
        .extend::<disposal_docs::DisposalRegisters>()
        .extend::<acquisition_tax::AcquisitionTaxRegisters>();
    // The item «Амортизація» of the cost address on the core card is a derived part.
    m.derive_rule(
        fixed_asset::DEPRECIATION_ITEM_RULE,
        engine::meta::derived::or_gone(fixed_asset::derive_depreciation_item),
    )
    .derive_field_part(
        <engine::assets::FixedAsset as engine::typed::Kind>::CODE,
        engine::assets::FixedAssetData::F.expense.name(),
        &fixed_asset::depreciation_item_part(),
        fixed_asset::DEPRECIATION_ITEM_RULE,
        &[engine::assets::FixedAssetData::F.expense.name()],
    );
}
