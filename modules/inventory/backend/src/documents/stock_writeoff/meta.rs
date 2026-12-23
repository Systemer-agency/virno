//! The metadata of «Списання товарів»: the header and goods rows of the structures in
//! [`super::model`] (warehouse, reason, the conditional supply, the culpable person and the amount
//! to recover; the write-off account and its subconto).

use engine::accounting::registers::vat_events::VatEventRecord;
use engine::prelude::*;
use engine::stock::register::StockRecord;
use engine::typed::Kind;

use engine::assets::FixedAsset;
use engine::core_catalogs::{Division, Item, ItemData, ItemKind, Term};
use engine::kinds::ExpenseItem;

use super::model::{StockWriteoff, StockWriteoffHeader, StockWriteoffTables, WriteoffAccount};
use crate::documents::common::not_group;
use crate::documents::inventory_count::InventoryCount;

/// The metadata of the document type.
pub(super) fn meta() -> DocumentTypeMeta {
    DocumentTypeMeta::of(
        StockWriteoff::CODE,
        "Списання товарів",
        "Списання товарів")
.total_labels(&[engine::meta::total_labels::TOTAL]).moves(&[StockRecord::CODE, VatEventRecord::CODE])
    .number_prefix("СП-")
    .printable()
    .based_on_type::<InventoryCount>()
    // The count only fills the warehouse and the rows: it names no deal.
    .capability(engine::Cap::Basis(engine::caps::BasisDeal::Fills))
    // A shortage is written off after the count found it, not before it (Положення № 879 п. 6
    // розд. IV: the results of a count are booked in the period it was made).
    .base_date(BaseDate::consumes("списують нестачу, виявлену цією інвентаризацією"))
    // The same rule applies to the warehouse: a document «на підставі» an inventory count records
    // the results of that count, that is, of its warehouse (the closing check `inventory_*_open`
    // takes it as settling the count, and the print form names the count and its commission). The
    // field is read-only while the count is the base.
    .base_side(
        BaseSide::header(StockWriteoffHeader::F.warehouse)
            .fixed()
            .message("Документ введено на підставі «{base}» складу «{expected}»: він відображає нестачі саме цієї інвентаризації, а не складу «{value}»"),
    )
    .header_of::<StockWriteoffHeader>()
    .tables_of::<StockWriteoffTables>()
    // The cost written off by a posted document is that of its entries (a recalculation back in
    // time changes both).
    .cost_column(
        StockWriteoffTables::F.goods.name(),
        super::model::WriteoffLine::F.amount.name(),
        super::model::IssueTotals::F.total.name(),
        engine::stock::COSTING,
    )
}

/// «Адреса витрат» of a goods row: the account (one of [`WriteoffAccount`], a leaf); the expense
/// item (required where the account keeps it: all but 15x, 24, 47x), the division (23, 24, 91), the
/// product (23, 24: not a group, not a service), the object of capital investments (required on
/// 151–153) and the term of the provision (473, 474; blank means current). The analytics of the
/// account in the chart decide which parts a row shows and requires (Інструкція № 291).
pub(crate) fn writeoff_address(f: FieldMeta) -> FieldMeta {
    let accounts: Vec<&str> = WriteoffAccount::ALL.iter().map(|a| a.code()).collect();
    f.address_account(|a| {
        a.choice(ChoiceParam::values(engine::meta::ACCOUNT_PARAM, &accounts).message(
            "Рахунок {value} не підходить для списання запасів: оберіть 15х, 23, 24, 47х, 80х, 84, 91–93 або 94х",
        ))
        .choice(
            ChoiceParam::value(engine::meta::LEAF_PARAM, json!(true))
                .message("Рахунок {value} має субрахунки — оберіть субрахунок"),
        )
    })
    .address_part::<ExpenseItem>("Стаття витрат", |p| {
        p.required()
            .hint("Для всіх рахунків, крім 15х, 24 і 47х")
            .choice(not_group("«{value}» — група статей витрат, оберіть статтю"))
    })
    .address_part::<Division>("Підрозділ", |p| {
        p.hint("Для рахунків 23, 24 і 91: підрозділ, на який віднесено витрати")
    })
    .address_part::<Item>("Продукція", |p| {
        p.hint("Для рахунків 23 і 24: продукція, на собівартість якої (на брак якої) віднесено матеріали")
            .choice(not_group("«{value}» — група номенклатури; оберіть продукцію"))
            .choice(
                ChoiceParam::values(ItemData::F.kind.name(), &[ItemKind::Service.code()])
                    .negate()
                    .message("«{value}» — послуга; оберіть продукцію"),
            )
    })
    .address_part::<FixedAsset>("Об'єкт капітальних інвестицій", |p| {
        p.required().hint(
            "Для рахунків 151–153: об'єкт будівництва чи основний засіб, на який використано запаси",
        )
    })
    .address_part::<Term>("Строк забезпечення", |p| {
        p.hint("Для рахунків 473, 474; порожньо — поточне забезпечення")
    })
}
