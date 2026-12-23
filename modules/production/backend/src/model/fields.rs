//! Field metadata shared by the module's documents, the `production.bom` catalog, the policy
//! section and the report parameters: the choice parameters with the texts of the checks in
//! `documents::common` (`check_product`, `check_division`, `check_materials`).
//!
//! The fields themselves are the document structures (`#[derive(DocFields)]`); these are the
//! refinements they share (`#[field(meta = …)]`): conditions on the kind of an item or a division,
//! and on a group.

use engine::core_catalogs::{DivisionData, DivisionKind, ItemData, ItemKind};
use engine::prelude::*;

/// The attribute «група» of a chosen catalog item (an attribute of the platform, not a field).
const IS_GROUP: &str = "$isGroup";
/// The attribute «організація» of a chosen catalog item.
const ORG: &str = "$org";

/// Item kinds of a production result: finished product, semi-finished, a work (service).
pub(crate) const OUTPUT_KINDS: &[ItemKind] =
    &[ItemKind::Product, ItemKind::Semi, ItemKind::Service];
/// Item kinds of a product kept in stock.
pub(crate) const PRODUCT_KINDS: &[ItemKind] = &[ItemKind::Product, ItemKind::Semi];
/// Item kinds of returnable waste.
pub(crate) const WASTE_KINDS: &[ItemKind] = &[ItemKind::Material, ItemKind::LowValue];
/// Item kinds of a by-product: a product, a semi, a material or a low-value item it is
/// valued as (НП(С)БО 16 п. 11).
pub(crate) const BYPRODUCT_KINDS: &[ItemKind] = &[
    ItemKind::Product,
    ItemKind::Semi,
    ItemKind::Material,
    ItemKind::LowValue,
];

/// The codes of item kinds (the values of a choice condition).
fn codes(kinds: &[ItemKind]) -> Vec<&'static str> {
    kinds.iter().map(|k| k.code()).collect()
}

/// The field «Вид» of an item (the attribute of a choice condition).
fn item_kind() -> &'static str {
    ItemData::F.kind.name()
}

pub(crate) fn not_group(text: &str) -> ChoiceParam {
    ChoiceParam::value(IS_GROUP, json!(false)).message(text)
}

/// «Not a group of items» with the text of `check_product`.
pub(crate) fn not_group_item() -> ChoiceParam {
    not_group("«{value}» — група номенклатури, оберіть позицію")
}

/// Text «тут допускається: …» of `check_product` for item kinds.
fn kinds_text(kinds: &[ItemKind]) -> String {
    kinds
        .iter()
        .map(|k| kind_label(*k))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The condition «the item is one of `kinds`», with the text of `check_product`.
pub(crate) fn kind_in(kinds: &[ItemKind]) -> ChoiceParam {
    ChoiceParam::values(item_kind(), &codes(kinds)).message(&format!(
        "«{{value}}» має вид «{{actual}}»; тут допускається: {}. Змініть вид номенклатури в довіднику",
        kinds_text(kinds)
    ))
}

/// Condition «the item is not of the kind» with a text.
pub(crate) fn kind_not(kind: ItemKind, text: &str) -> ChoiceParam {
    ChoiceParam::values(item_kind(), &[kind.code()])
        .negate()
        .message(text)
}

/// A product field: an item (not a group) of `kinds` (texts of `check_product`).
pub(crate) fn product_choices(f: FieldMeta, kinds: &[ItemKind]) -> FieldMeta {
    f.choice(not_group_item()).choice(kind_in(kinds))
}

/// Like [`product_choices`], the kind condition soft (fields the module does not check).
pub(crate) fn product_choices_soft(f: FieldMeta, kinds: &[ItemKind]) -> FieldMeta {
    f.choice(not_group_item()).choice(kind_in(kinds).soft())
}

/// A production product: a product, a semi-finished product or a service.
pub(crate) fn output_product(f: FieldMeta) -> FieldMeta {
    product_choices(f, OUTPUT_KINDS)
}

/// A production product, with a soft kind condition.
pub(crate) fn output_product_soft(f: FieldMeta) -> FieldMeta {
    product_choices_soft(f, OUTPUT_KINDS)
}

/// A product kept in stock: a product or a semi.
pub(crate) fn stock_product(f: FieldMeta) -> FieldMeta {
    product_choices(f, PRODUCT_KINDS)
}

/// A product kept in stock, the kind condition soft.
pub(crate) fn stock_product_soft(f: FieldMeta) -> FieldMeta {
    product_choices_soft(f, PRODUCT_KINDS)
}

/// Returnable waste: a material or a low-value item.
pub(crate) fn waste_item(f: FieldMeta) -> FieldMeta {
    product_choices(f, WASTE_KINDS)
}

/// Returnable waste of a specification: the kind condition soft.
pub(crate) fn waste_item_soft(f: FieldMeta) -> FieldMeta {
    product_choices_soft(f, WASTE_KINDS)
}

/// A production service.
pub(crate) fn service_item(f: FieldMeta) -> FieldMeta {
    product_choices(f, &[ItemKind::Service])
}

/// The item of a material row: materials, low-value items, semi-finished and finished products, but
/// not goods or services (texts of `check_materials`).
pub(crate) fn material_choices(f: FieldMeta) -> FieldMeta {
    f.choice(not_group("«{value}» — група номенклатури, оберіть позицію"))
        .choice(kind_not(
            ItemKind::Goods,
            "«{value}» — товар (281). Товари у виробництво передають документом «Списання товарів» з підставою «Передача у виробництво» або змінюють вид номенклатури на «Сировина й матеріали»",
        ))
        .choice(kind_not(
            ItemKind::Service,
            "«{value}» — послуга, її не відпускають зі складу",
        ))
}

/// A division of production: of the organization, not a group (texts of `check_division`), by
/// default a main or auxiliary one (soft: the module does not require the kind).
pub(crate) fn division_choices(f: FieldMeta) -> FieldMeta {
    f.choice(
        ChoiceParam::context(ORG, ChoiceContextKey::Org)
            .message("Підрозділ «{value}» належить іншій організації"),
    )
    .choice(not_group("«{value}» — група підрозділів, оберіть підрозділ"))
    .choice(
        ChoiceParam::values(
            DivisionData::F.kind.name(),
            &[DivisionKind::Main.code(), DivisionKind::Auxiliary.code()],
        )
        .soft()
        .message("Підрозділ «{value}» має вид «{actual}»: виробництво ведуть основні й допоміжні підрозділи"),
    )
}

/// An expense item (cost article) that is not a group.
pub(crate) fn article_choices(f: FieldMeta) -> FieldMeta {
    f.choice(not_group("«{value}» — група статей витрат, оберіть статтю"))
}

/// Ukrainian label of an item kind.
pub(crate) fn kind_label(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Goods => "товар",
        ItemKind::Material => "сировина й матеріали",
        ItemKind::LowValue => "МШП",
        ItemKind::Semi => "напівфабрикат",
        ItemKind::Product => "готова продукція",
        ItemKind::Service => "послуга",
    }
}
