//! Reports: `inventory.stock_balance` (quantity and cost by warehouse and item, optionally by batch),
//! `inventory.stock_card` (movements with a running balance), with drill-down
//! `inventory.stock_balance` → `inventory.stock_card` → document, and `inventory.writedowns` (write-downs to net
//! realisable value and restorations by document, drill-down to the document). The parameters
//! and the columns are structures (`#[derive(ReportParams)]`, `#[derive(ReportRow)]`).

mod inventory_writedowns;
mod stock_balance;
mod stock_card;

pub use inventory_writedowns::{WRITEDOWNS_REPORT, WritedownsReport};
pub use stock_balance::{STOCK_BALANCE, StockBalance};
pub use stock_card::{STOCK_CARD, StockCard, StockCardParams, card_params};

use engine::app::{ItemRef, Menu};
use engine::core_catalogs::{Item, ItemData, STOCK_ITEM_KINDS, Warehouse};
use engine::prelude::*;
use engine::stock::register::StockRecord;
use engine::typed::Ref;

/// Registers the reports.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.report(StockBalance);
    m.report(StockCard);
    m.report(WritedownsReport);
    for p in inventory_writedowns::placements() {
        m.menu(Menu::place(ItemRef::report(WRITEDOWNS_REPORT), p));
    }
    // The card of an item in a warehouse the reports of other modules open (`engine::stock::card`).
    m.contribute::<engine::stock::StockCard>(engine::stock::StockCardDrill(stock_card::card_drill));
}

/// The choice of the item parameter of a stock report: goods, not services (a soft one).
fn stock_item_param(f: FieldMeta) -> FieldMeta {
    f.choice(
        ChoiceParam::values(ItemData::F.kind.name(), STOCK_ITEM_KINDS)
            .soft()
            .message("«{value}» — послуга, її не обліковують на складі"),
    )
}

/// The filter of the `stock` register by the optional warehouse and item of the parameters.
fn stock_filter(warehouse: Option<Ref<Warehouse>>, item: Option<Ref<Item>>) -> DimFilter {
    let f = StockRecord::F;
    DimFilter::new()
        .dim_opt(f.warehouse, warehouse.as_ref())
        .dim_opt(f.item, item.as_ref())
}

/// A flow cell: a zero amount or quantity is blank (`ReportRow::amount`, `ReportRow::qty`).
fn flow<T: PartialEq + Default>(v: T) -> Option<T> {
    (v != T::default()).then_some(v)
}
