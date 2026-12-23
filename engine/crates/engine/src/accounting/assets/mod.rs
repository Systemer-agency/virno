//! «Необоротні активи»: the base `fixed_asset` card, that is, an organization's asset referenced by
//! the chart of accounts (the «Необоротні активи» subconto of 10–13, 15), the registers of Наказ
//! 356, the vehicle and land plot cards, the capital investments of a stock write-off, a lease
//! contract and the notes to the financial statements.
//!
//! | file | what |
//! |---|---|
//! | [`card`] | the catalog `fixed_asset`: the inventory number, the account it is kept on, the cost address of its depreciation (account, expense item, division, product), the serial number and the description; the inventory number is unique within the organization |
//!
//! The card is always registered, so an application without mod-assets has it too. mod-assets
//! extends it (`AppBuilder::catalog_extension_after`, `catalog_before_save`, `catalog_validate`,
//! `catalog_field_states`) with depreciation: the depreciation account (131 / 132 / 133 by the
//! account class), the method, the useful life and the residual value in the accounting and tax
//! records, the tax group and the history of the estimates; and with its rules: the accounts it can
//! depreciate, the minimum terms of the tax groups, and an account that is fixed once the asset is
//! in use.
//!
//! Law: Інструкція № 291 (рах. 10 «Основні засоби», 11 «Інші необоротні матеріальні активи», 12
//! «Нематеріальні активи», 13 «Знос (амортизація) необоротних активів»); П(С)БО 7 п. 4, 5; Закон
//! № 996-XIV ст. 9 (інвентарний номер у первинних документах ОЗ-1, ОЗ-6).

pub mod card;

pub use card::{
    ALLOWED_ACCOUNTS_TEXT, EXPENSE_ACCOUNTS, FIXED_ASSET, FixedAsset, FixedAssetCatalog,
    FixedAssetData,
};

/// Which organizations the «ОЗ і НМА» area applies to: those that say they have fixed assets («Є
/// основні засоби і НМА»), whatever the kind of person (modules apply by law, not by the kind of
/// person: a ФОП keeps equipment too; on the single tax it is management accounting, and the tax
/// fields are optional). This is the only declaration of the area: the core section, the
/// `fixed_asset` card, the vehicle through its asset, the manifest of `mod-assets` and the contract
/// kind «Фінансова оренда — орендар» read it.
pub fn applies() -> crate::platform::meta::sections::Visibility {
    crate::platform::meta::sections::Visibility::flag(
        crate::platform::meta::sections::ProfileFlag::HasFixedAssets,
    )
}

/// Registers the base card `fixed_asset`.
pub(crate) fn register(app: &mut crate::app::CoreBuilder<'_>) {
    app.catalog(FixedAssetCatalog)
        .typed::<FixedAsset>()
        .invariants();
}
