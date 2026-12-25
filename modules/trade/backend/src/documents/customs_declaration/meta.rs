//! Metadata of «Митна декларація (імпорт)»: the header (the number, the customs and its contract,
//! the settlement account, the rate) and the goods, each with its receipt, customs value, duty,
//! excise and VAT.

use engine::core_catalogs::{ItemData, STOCK_ITEM_KINDS};
use engine::prelude::*;

use super::CUSTOMS_ACCOUNTS;
use super::model::{CustomsDeclarationHeader, CustomsDeclarationTables, CustomsTotals};
use crate::documents::codes::{CUSTOMS_DECLARATION, PURCHASE_RECEIPT};

pub(super) fn meta() -> DocumentTypeMeta {
    DocumentTypeMeta::of(
        CUSTOMS_DECLARATION,
        "Митна декларація (імпорт)",
        "Митні декларації (імпорт)"
    ).moves(&["stock", "trade.customs_vat"])
    .capability(Cap::CustomsImport)
    .number_prefix("МД-")
    .based_on(&[PURCHASE_RECEIPT])
    // An import declaration may be earlier than its receipt: the goods are cleared before ownership
    // passes (Incoterms), and the receipt is booked by the declaration. The duty and the excise
    // join the cost of the batch on the date of the receipt, when it is later (`posting`).
    .base_date(BaseDate::may_precede("the declaration of an import may be earlier than the receipt (the goods are cleared before the ownership passes): the tax credit is on the date of the declaration (п. 187.8, 198.2 ПКУ), the duty and the excise join the cost of the batch on the date of the receipt"))
    // The side of a declaration is the customs; the receipt it completes is the field «Надходження
    // товарів» of its rows (`goods.receipt`), which the posting, the cost and the customs VAT read.
    .base_side_none("the receipt only fills the goods and their field «Надходження товарів»; the posting, the cost of the batch and the customs VAT read that field of the rows, the side of the declaration is the customs")
    // Entered «на підставі» a receipt, the declaration takes the date of the receipt: the customs
    // value is at the NBU rate on the day the declaration is filed (Митний кодекс ст. 3¹ ч. 1; ПКУ
    // п. 39¹.1, 190.1), and imported goods are received on the day of customs clearance.
    .dated_by_base()
    // The total (the customs payments) is in hryvnias; only the invoice value of the rows is in the
    // contract's currency.
    .hryvnia_only()
    // The receipt is a field of the rows, so the command asks for it in its dialog.
    .command(
        DocumentCommand::new(crate::usecases::CUSTOMS_DECLARATION_FILL, "Заповнити за надходженням")
            .hint("Рядки — товари надходження, ще не оформлені іншими деклараціями, з кількістю, фактурною вартістю й ставкою ПДВ; рядки інших надходжень того самого договору лишаються (Alt+F)")
            .params(<super::CustomsFillParams as engine::typed::FieldSet>::field_metas()),
    )
    .header_of::<CustomsDeclarationHeader>()
    // Semantic groups; the declaration, the customs and the contract are the declaration itself.
    .facet("Облік", &["customsAccount", "warehouse"])
    .facet("Розрахунки", &["currency", "rate"])
    .tables_of::<CustomsDeclarationTables>()
    // The totals under the form (`Document.totals` of `fill`).
    .totals_of::<CustomsTotals>()
}

/// The receipt of a declaration: a posted one, for an import (a soft condition).
pub(super) fn posted_import_receipt(f: FieldMeta) -> FieldMeta {
    f.choice(
        ChoiceParam::values("$status", &["POSTED"]).message(
            "{value} не проведено. Проведіть надходження товарів, а потім митну декларацію.",
        ),
    )
    .choice(
        ChoiceParam::value("@foreignContract", json!(true))
            .soft()
            .message("{value}: договір у гривнях з постачальником-резидентом — це не імпорт"),
    )
}

/// The customs settlement account: 377, a leaf account.
pub(super) fn customs_account(f: FieldMeta) -> FieldMeta {
    f.choice(ChoiceParam::values("$account", CUSTOMS_ACCOUNTS).message(
        "Рахунок {value} не підходить для розрахунків з митницею: митні платежі обліковуються на 377 «Розрахунки з іншими дебіторами» (Інструкція № 291, субрах. 377; 371 — аванси постачальникам)",
    ))
    .choice(
        ChoiceParam::value("$leaf", json!(true))
            .message("Рахунок {value} має субрахунки — оберіть субрахунок"),
    )
}

/// A row's item: goods of the row's receipt (`@itemsOfDoc` by the field `receipt`, taken from the
/// row first, `engine::meta::choice`).
pub(super) fn goods_of_receipt(f: FieldMeta) -> FieldMeta {
    f.choice(
        // Any stock item (goods, materials, products) is imported with a declaration; a service is
        // not (Митний кодекс; ПКУ п. 190.1).
        ChoiceParam::values(ItemData::F.kind.name(), STOCK_ITEM_KINDS)
            .message("«{value}» — послуга; митна декларація оформлюється лише на товари"),
    )
    .choice(
        ChoiceParam::field("@itemsOfDoc", "receipt")
            .soft()
            .message("Товару «{value}» немає в документі-підставі"),
    )
}
