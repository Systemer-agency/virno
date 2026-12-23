//! The choices in the rows of «Додаткові витрати на придбання»: the receipt is a posted one, not
//! later than the document; the item is one of the goods of that receipt.

use engine::core_catalogs::{ItemData, STOCK_ITEM_KINDS};
use engine::prelude::*;

use super::R;
use crate::documents::fields::base_later_message;
use crate::model::choice::ITEMS_OF_DOC;

/// The system attribute of a document in a choice condition: its state.
const STATUS_PARAM: &str = "$status";
/// The system attribute of a document in a choice condition: its date not later than the value.
const DATE_BEFORE_PARAM: &str = "$dateBefore";

/// The receipt of a row: a posted one, not later than the costs.
pub(super) fn posted_receipt(f: FieldMeta) -> FieldMeta {
    f.choice(
        ChoiceParam::values(STATUS_PARAM, &[DocStatus::Posted.code()]).message(
            "{value} не проведено. Проведіть надходження товарів, а потім додаткові витрати.",
        ),
    )
    .choice(
        ChoiceParam::context(DATE_BEFORE_PARAM, ChoiceContextKey::Date)
            .message(&base_later_message("додаткових витрат", "надходження")),
    )
}

/// A row's item: stock (not a service) from the row's receipt.
pub(super) fn goods_of_receipt(f: FieldMeta) -> FieldMeta {
    f.choice(
        ChoiceParam::values(ItemData::F.kind.name(), STOCK_ITEM_KINDS)
            .message("«{value}» — послуга; додаткові витрати відносять лише на запаси"),
    )
    .choice(
        ChoiceParam::field(&format!("@{}", ITEMS_OF_DOC.code), R.receipt.name())
            .soft()
            .message("Товару «{value}» немає в надходженні рядка"),
    )
}
