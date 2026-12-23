//! The core's base `fixed_asset` card (Необоротні активи): what identifies an asset, where it is
//! kept and where its depreciation is charged. mod-assets adds the depreciation fields and rules.

use crate::accounting::catalogs::data_error;
use crate::analytics::CostAddress;
use crate::catalog::{CatalogItem, CatalogType};
use crate::error::{FieldError, Result};
use crate::kinds::{Division, ExpenseItem};
use crate::meta::{CatalogTypeMeta, ChoiceParam, FieldMeta, RelatedMeta};
use crate::posting::PostingReads;
use crate::typed::{Account, CardDraft, CatalogFields, CatalogInvariants, TypedRow};
use serde_json::json;

/// Code of the catalog of non-current assets (also the subconto kind of 10–13, 15 and 286).
pub const FIXED_ASSET: &str = "fixed_asset";

/// Accounts allowed for assets, as shown in hints and errors (Інструкція № 291: 102–109 —
/// основні засоби, 111–117 — інші необоротні матеріальні активи, 121–125, 127 — нематеріальні
/// активи).
pub const ALLOWED_ACCOUNTS_TEXT: &str = "102–109 (основні засоби), 111–117 (інші необоротні матеріальні активи, 112 — МНМА), 121–125, 127 (нематеріальні активи)";

/// Accounts allowed for depreciation expenses: 23 «Виробництво», 91 «Загальновиробничі
/// витрати», 92 «Адміністративні витрати», 93 «Витрати на збут», 949 «Інші витрати операційної
/// діяльності» (Інструкція № 291).
pub const EXPENSE_ACCOUNTS: &[&str] = &[
    crate::acc::PRODUCTION.code(),
    crate::acc::OVERHEADS.code(),
    crate::acc::ADMINISTRATIVE_EXPENSES.code(),
    crate::acc::SELLING_EXPENSES.code(),
    crate::acc::OTHER_OPERATING_EXPENSE_ITEMS.code(),
];

crate::catalog_kind!(
    /// «Необоротний актив» (`fixed_asset`).
    pub FixedAsset = FIXED_ASSET
);
crate::typed_catalog!(FixedAsset => FixedAssetData);

/// The data of the base `fixed_asset` card (mod-assets adds its fields through an extension).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct FixedAssetData {
    #[field(label = "Інвентарний номер", summary)]
    pub inventory_number: String,
    #[field(key,
        label = "Рахунок обліку",
        // Shows the column in the list, so the asset class is visible at a glance.
        summary,
        default_value(json!("104")),
        hint = ALLOWED_ACCOUNTS_TEXT,
        meta = asset_account_choices
    )]
    pub account: Account,
    /// The depreciation «Адреса витрат»: the account (23, 91, 92, 93, 949; 92 by default), the
    /// expense item («Амортизація» when blank), the division (23, 91), the product (23) and the
    /// types of the organization. mod-assets keeps a dated history of the address: a change applies
    /// from the first month not yet depreciated.
    #[field(
        label = "Рахунок витрат на амортизацію",
        default_value(crate::meta::address_default("92")),
        meta = expense_address
    )]
    pub expense: CostAddress,
    #[field(label = "Заводський номер")]
    pub serial_number: Option<String>,
    /// The goods code for the tax invoice on a sale of the asset (п. 201.1 «і» ПКУ; Порядок № 1307
    /// п. 16, графа 4); for an intangible asset, the ДКПП service code.
    #[field(
        label = "Код УКТ ЗЕД",
        hint = "Для податкової накладної на продаж: 4–10 цифр; для нематеріального активу — код ДКПП, групи цифр через крапку",
        semantic(crate::meta::FieldSemantic::Code),
        pattern(r"^(\d{4,10}|\d+([.-]\d+){0,5})$")
    )]
    pub uktzed: Option<String>,
    #[field(label = "Опис", ctor = text)]
    pub description: Option<String>,
}

/// A sub-account (leaf) of 10, 11 or 12.
fn asset_account_choices(f: FieldMeta) -> FieldMeta {
    f.choice(ChoiceParam::values(crate::meta::ACCOUNT_PARAM, &["10", "11", "12"]).message(&format!(
        "Рахунок {{value}} не призначений для обліку необоротних активів. Допустимі рахунки: {ALLOWED_ACCOUNTS_TEXT}"
    )))
    .choice(
        ChoiceParam::value(crate::meta::LEAF_PARAM, json!(true))
            .message("Рахунок {value} має субрахунки — оберіть субрахунок"),
    )
}

/// The depreciation «Адреса витрат»: the account (a leaf of [`EXPENSE_ACCOUNTS`]), the expense
/// item, the division (23, 91), the product (23: not a group, not a service). Which parts a card
/// shows and requires follows the analytics of its account in the chart (Інструкція № 291).
pub fn expense_address(f: FieldMeta) -> FieldMeta {
    f.address_account(|a| {
        a.hint("23, 91, 92, 93 або 949")
            .choice(
                ChoiceParam::values(crate::meta::ACCOUNT_PARAM, EXPENSE_ACCOUNTS).message(
                    &format!(
                        "Рахунок витрат на амортизацію має бути одним із: {}",
                        EXPENSE_ACCOUNTS.join(", ")
                    ),
                ),
            )
            .choice(
                ChoiceParam::value(crate::meta::LEAF_PARAM, json!(true))
                    .message("Рахунок {value} має субрахунки — оберіть субрахунок"),
            )
    })
    .address_part::<ExpenseItem>("Стаття витрат", |p| {
        p.hint("Якщо не заповнено — «Амортизація»").choice(
            ChoiceParam::is_group(false).message("«{value}» — група статей витрат, оберіть статтю"),
        )
    })
    .address_part::<Division>("Підрозділ", |p| {
        p.hint("Підрозділ, у якому використовується актив: аналітика рахунків 23 і 91")
    })
    .address_part::<crate::kinds::Item>("Продукція", |p| {
        p.hint("Лише для рахунку 23: продукція, на собівартість якої віднесено амортизацію")
            .choice(
                ChoiceParam::is_group(false)
                    .message("«{value}» — група номенклатури; оберіть продукцію"),
            )
            .choice(
                ChoiceParam::values(
                    crate::core_catalogs::ItemData::F.kind.name(),
                    &[crate::core_catalogs::ItemKind::Service.code()],
                )
                .negate()
                .message("«{value}» — послуга; оберіть продукцію"),
            )
    })
}

/// The base card `fixed_asset`.
pub struct FixedAssetCatalog;

impl CatalogType for FixedAssetCatalog {
    fn meta(&self) -> CatalogTypeMeta {
        let f = FixedAssetData::F;
        CatalogTypeMeta::of(FIXED_ASSET, "Необоротний актив", "Необоротні активи")
            // The area «ОЗ і НМА» (whoever has fixed assets, a ФОП too)
            .applies(super::applies())
            .search_by(&[
                "code",
                "name",
                f.inventory_number.name(),
                f.serial_number.name(),
            ])
            // The vehicle registered for this asset (transport tax, fuel).
            .related(RelatedMeta::catalog("vehicle", "asset", ""))
            .org_scoped()
            .data_of::<FixedAssetData>()
            // Semantic groups of the fields (`FieldMeta::facet`, the module guide, «Групи
            // реквізитів і позначки полів») for the core fields; the assets module adds its fields
            // (`CatalogExtension`) to these groups or to its own.
            .facet("Облік", &[f.account.name(), f.expense.name()])
    }
}

/// The invariants of the base fixed asset card, checked on its structure read as a draft (the
/// platform runs them with the generic card checks, leaving out the values those reject): the
/// inventory number is unique within the organization (Закон № 996-XIV ст. 9: it identifies the
/// asset in the primary documents).
impl CatalogInvariants for FixedAsset {
    type Reading = CardDraft<FixedAsset>;

    fn check(
        card: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        // A malformed number refuses as the strict reading did (`read(…)?`).
        card.strict_problems()?;
        let item = &card.item;
        let f = FixedAssetData::F;
        let number = |i: &CatalogItem| -> Result<String> {
            // saturate: a card without an inventory number prints it blank
            Ok(i.data.read(f.inventory_number)?.unwrap_or_default())
        };
        if let Some(inventory) = card
            .data
            .inventory_number
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
        {
            let mut duplicate = None;
            for other in ctx.catalog_items(FIXED_ASSET, item.org.as_ref())? {
                if other.id != item.id && number(&other)?.trim() == inventory {
                    duplicate = Some(other);
                    break;
                }
            }
            if let Some(other) = duplicate {
                errors.push(data_error(
                    f.inventory_number,
                    format!("Інвентарний номер {inventory} уже має «{}»", other.name),
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TestApp;

    /// The base card works without mod-assets: the inventory number is unique within the
    /// organization (another organization may use it).
    #[test]
    fn the_inventory_number_is_unique_within_the_organization() {
        let mut t = TestApp::new();
        assert_eq!(
            t.app.catalog_meta(FIXED_ASSET).expect("card").module,
            "engine"
        );
        let org = t.org("ТОВ «Активи»");
        let other = t.org("ТОВ «Інші активи»");
        let data = |org| json!({"org": org, "inventoryNumber": "0001", "account": "104", "expense": {"account": "92"}});
        t.catalog(FIXED_ASSET, "Верстат", data(org));
        let e = t
            .call(
                "catalog.save",
                json!({"type": FIXED_ASSET, "item": {"name": "Прес", "data": data(org)}}),
            )
            .unwrap_err();
        assert!(
            format!("{e:?}").contains("Інвентарний номер 0001 уже має «Верстат»"),
            "{e:?}"
        );
        t.catalog(FIXED_ASSET, "Прес", data(other));
    }
}
