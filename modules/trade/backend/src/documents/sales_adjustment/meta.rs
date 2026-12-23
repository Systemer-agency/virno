//! Metadata of «Коригування реалізації»: the header (the sale, the kind, the basis) and the tables
//! of the sale's rows with their quantities and prices before and after.

use engine::prelude::*;

use super::SALE;
use super::model::{SalesAdjustmentHeader, SalesAdjustmentTables};
use crate::documents::codes::{SALES_ADJUSTMENT, SALES_INVOICE};
use crate::documents::fields::{base_later_message, goods_item, service_item};
use crate::documents::model::TradeTotals;

pub(super) fn meta() -> DocumentTypeMeta {
    DocumentTypeMeta::of(
        SALES_ADJUSTMENT,
        "Коригування реалізації",
        "Коригування реалізації"
    )
.total_labels(&crate::documents::model::TradeTotals::LABELS).moves(&["settlements", "vat_events"])
    .number_prefix("КР-")
    .printable()
    .based_on(&[SALES_INVOICE])
    // An adjustment changes the price of its sale's deal.
    .capability(engine::Cap::Basis(engine::caps::BasisDeal::Sets))
    // A price change of a sale agreed after the supply (п. 192.1 ПКУ) is the source of the seller's
    // adjustment calculation.
    .capability(engine::Cap::SupplyPriceChange(engine::settlements::Side::Customer))
    // An adjustment changes the amounts of its sale, so it cannot be dated before the sale (ПКУ
    // п. 192.1: the adjustment of a supply made).
    .base_date(
        BaseDate::consumes("коригують суми цієї реалізації")
            .field(SALE)
            .message("Документ «{base}» пізніший за дату коригування {date}. Оберіть документ реалізації не пізніше {date} або змініть дату коригування."),
    )
    // The base document only fills the field «Реалізація» (`sale`). The buyer, the contract and the
    // VAT mode always come from that field (read-only), and the posting, the act and the VAT
    // adjustment read it. To find the invoices of the original supply, the VAT lookup takes only
    // those of the adjustment's own contract (`mod-vat` `lookup::invoices_for_decrease`).
    .base_side_none("the sale only fills the field «Реалізація»; the buyer, the contract and the VAT mode always come from that field (read-only), the posting, the act and the VAT adjustment read it, and the invoices of the adjustment are taken by its own contract")
    .command(
        DocumentCommand::new(crate::usecases::BASIS_FILL, "Заповнити за реалізацією")
            .hint("Рядки — рядки реалізації з кількістю й ціною до коригування (після попередніх коригувань і повернень); наявні рядки замінюються (Alt+F)")
            .needs(&[SALE]),
    )
    .header_of::<SalesAdjustmentHeader>()
    .tables_of::<SalesAdjustmentTables>()
    .totals_of::<TradeTotals>()
}

/// The sale of an adjustment: posted, and not later than the adjustment.
pub(super) fn posted_sale(f: FieldMeta) -> FieldMeta {
    f.choice(
        ChoiceParam::values("$status", &["POSTED"])
            .message("{value} не проведено: коригують лише проведену реалізацію"),
    )
    .choice(
        ChoiceParam::context("$dateBefore", ChoiceContextKey::Date)
            .message(&base_later_message("коригування", "реалізації")),
    )
}

/// Offers the items of the sale (a soft filter): a row added by hand takes the first free sale row
/// with its item (`fill`).
fn item_of_sale(f: FieldMeta) -> FieldMeta {
    f.choice(
        ChoiceParam::field("@itemsOfDoc", SALE)
            .soft()
            .message("«{value}» немає в реалізації, ціна якої коригується"),
    )
}

/// The item of an adjustment's goods row.
pub(super) fn goods_item_of_sale(f: FieldMeta) -> FieldMeta {
    item_of_sale(goods_item(f))
}

/// The item of an adjustment's service row.
pub(super) fn service_item_of_sale(f: FieldMeta) -> FieldMeta {
    item_of_sale(service_item(f))
}
