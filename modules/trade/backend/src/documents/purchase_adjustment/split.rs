//! Splits the price change of a receipt row by where the goods of its batch are now, using the core
//! rule (`engine::stock::batch_split::follow`, shared with the transport costs of «Ручна
//! операція»): the stock in the receipt's warehouse and in the warehouses the goods were
//! transferred to, the cost of sales (a sale here is `trade.sales_invoice`), the account of any
//! other issue of the year, the goods gone in an earlier year, and what no account can take.

use engine::kinds::{Item, Warehouse};
use engine::prelude::*;
use engine::stock::batch_split::Judge;
pub use engine::stock::batch_split::Lies;
use engine::typed::Ref;

use crate::documents::codes::SALES_INVOICE;

/// Splits the change `change` for `qty` units of the receipt's `item` (its batch on `warehouse`),
/// as of the date of the adjustment `doc`, by where the goods are
/// ([`engine::stock::batch_split::follow`]). An issue to an account a register keeps (a return to
/// the supplier on 631) cannot take it.
#[expect(
    clippy::too_many_arguments,
    reason = "the row of the adjustment, its receipt, the method and the accounts of registers"
)]
pub fn follow(
    ctx: &dyn PostingReads,
    registers: &engine::register_side::RegisterAccounts,
    doc: &Document,
    receipt: &Document,
    method: InventoryMethod,
    warehouse: Ref<Warehouse>,
    item: Ref<Item>,
    qty: Qty,
    change: Amount,
) -> Result<Vec<Lies>> {
    engine::stock::batch_split::follow(
        ctx,
        doc,
        receipt,
        method,
        warehouse,
        item,
        qty,
        change,
        &Judge {
            is_sale: &|t| t == SALES_INVOICE,
            kept_by_register: &|a| registers.mirror(a).is_some(),
        },
    )
}
