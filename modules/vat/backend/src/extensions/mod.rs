//! What the module adds to core cards it does not own: one file per target, with its fields
//! together.
//!
//! * [`contract`] — the flag «Безперервне або ритмічне постачання» of a contract (п. 201.4 ПКУ);
//! * [`item`] — the ordinary price of an item (п. 188.1 ПКУ);
//! * [`purchase`] — «Вхідні податкові накладні» among the related objects of every purchase.

pub mod contract;
pub mod item;
pub mod purchase;

use engine::ModuleBuilder;

/// Registers the extensions of `contract`, `item` and the purchases (in this order).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.extend::<contract::VatOnContract>()
        .extend::<item::VatOnItem>()
        .extend::<purchase::IncomingInvoicesOfPurchase>();
}
