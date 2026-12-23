//! Fields shared by several documents of the module: the document's store ([`StoreField`], a header
//! block), the choices of a store row's item ([`store_item`]) and of the inventory count that a
//! write-off or a surplus is based on ([`inventory_choices`]).

use engine::core_catalogs::{ItemData, ItemKind};
use engine::prelude::*;
use engine::typed::{DocFields, FieldSet, Ref};

use crate::model::catalogs::RetailStore;

/// A retail document's store: one of the organization's stores (implicit), filled in if it is the
/// only one. It is the first header field of every document of the module.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct StoreField {
    #[field(key, label = "Магазин", auto_fill)]
    pub store: Ref<RetailStore>,
}

/// The store field of a document that books the store's goods at sale prices (282/285): the opening
/// balances of a store. It is the same field as [`StoreField`], but its picker offers only stores
/// at sale prices, by the same rule as the document's check ([`AT_COST_STORE`]), so the list offers
/// only what the save accepts.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct SalePriceStoreField {
    #[field(key, label = "Магазин", auto_fill, meta = sale_price_store)]
    pub store: Ref<RetailStore>,
}

/// Why a document for sale prices rejects a store at cost (рахунок 281): the goods of such a store
/// are an ordinary warehouse, and its balances are entered by «Введення залишків» (`{value}` is the
/// name of the store).
pub const AT_COST_STORE: &str = "Магазин «{value}» обліковується за собівартістю (рахунок 281): його залишки вводять документом «Введення залишків» на склад магазину. «Введення залишків роздробу» — для магазину в цінах продажу (282/285)";

/// Limits the choice to stores at sale prices, not stores at cost (a blank way of accounting is «at
/// sale prices», the default of the card).
pub fn sale_price_store(f: FieldMeta) -> FieldMeta {
    use crate::model::catalogs::{PriceAccounting, RetailStoreData};
    f.choice(
        ChoiceParam::values(
            <RetailStoreData as FieldSet>::F.price_accounting.name(),
            &[PriceAccounting::Cost.code()],
        )
        .negate()
        .message(AT_COST_STORE),
    )
}

/// A store row's item: goods only, not a group, a service, materials or own products (the texts are
/// in `common::check_store_item`).
pub fn store_item(f: FieldMeta) -> FieldMeta {
    let kind = <ItemData as FieldSet>::F.kind.name();
    f.choice(
        ChoiceParam::is_group(false)
            .message("«{value}» — група номенклатури, оберіть товар"),
    )
    .choice(
        ChoiceParam::values(kind, &[ItemKind::Service.code()])
            .negate()
            .message("«{value}» — послуга, її не обліковують у магазині"),
    )
    .choice(
        ChoiceParam::values(kind, &[ItemKind::Product.code(), ItemKind::Semi.code()])
            .negate()
            .message(
                "«{value}» — власна продукція. Облік власної продукції в магазині — у наступній версії",
            ),
    )
    .choice(
        ChoiceParam::values(kind, &[ItemKind::Goods.code()])
            .message("«{value}» — не товар (вид «{actual}»): у магазині обліковують лише товари"),
    )
}

/// An inventory count of the same store dated no later than the document (the texts of the module
/// checks: `other_store`, `later`). A count is not a posting document (`RetailInventoryType::meta`,
/// `not_postable`): saving it completes it, so its state is not a condition (a «… не проведено»
/// message would ask for an action that a count does not have). A count marked for deletion gets
/// the warning that every such reference gets (I5 of `engine::meta::choice`).
pub fn inventory_choices(f: FieldMeta, other_store: &str, later: &str) -> FieldMeta {
    let store = <StoreField as FieldSet>::F.store.name();
    f.choice(ChoiceParam::field(store, store).message(other_store))
        .choice(ChoiceParam::dated_before(ChoiceContextKey::Date).message(later))
}
