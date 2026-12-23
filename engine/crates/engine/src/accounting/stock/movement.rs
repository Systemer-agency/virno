//! The movement of the `stock` register at cost ([`StockMove`]): a receipt or an issue of an item
//! at a warehouse, by batch (the receipt document, that is the FIFO layer, НП(С)БО 9 п. 16). A
//! document posts the receipts it values itself (a purchase, a surplus, a production output); the
//! provider of the costing protocol writes the issues at cost from the document's
//! [`super::CostingRequest`]s.

use kernel::{Amount, Id, Qty};

use super::register::StockRecord;
use crate::kinds::{Item, Warehouse};
use crate::registers::RegMovement;
use crate::typed::{AnyDocRef, Ref, RegisterRecord};

/// A `stock` movement being built:
/// `StockMove::receipt(warehouse, item).batch(doc.id).qty(qty).amount(amount).movement()`; the
/// resulting [`RegMovement`] takes `.line(…)`, `.attrs(…)` and `.at(…)` as usual. It is a
/// [`StockRecord`] with its sign.
#[derive(Debug, Clone, PartialEq)]
pub struct StockMove {
    record: StockRecord,
    sign: i8,
}

impl StockMove {
    /// A movement with `sign` by the typed key.
    pub fn typed(
        sign: i8,
        warehouse: Option<Ref<Warehouse>>,
        item: Option<Ref<Item>>,
    ) -> StockMove {
        StockMove {
            record: StockRecord {
                warehouse,
                item,
                batch: None,
                qty: Qty::ZERO,
                amount: Amount::ZERO,
            },
            sign,
        }
    }

    /// A receipt of `item` at `warehouse`.
    pub fn receipt(warehouse: impl Into<Id>, item: impl Into<Id>) -> StockMove {
        Self::typed(
            1,
            Some(Ref::new(warehouse.into())),
            Some(Ref::new(item.into())),
        )
    }

    /// An issue of `item` from `warehouse`.
    pub fn issue(warehouse: impl Into<Id>, item: impl Into<Id>) -> StockMove {
        Self::typed(
            -1,
            Some(Ref::new(warehouse.into())),
            Some(Ref::new(item.into())),
        )
    }

    /// The batch: the document of the receipt.
    pub fn batch(self, batch: impl Into<Id>) -> StockMove {
        self.batch_opt(Some(batch.into()))
    }

    /// The batch, when there is one (the average cost method keeps no batches).
    pub fn batch_opt(mut self, batch: Option<Id>) -> StockMove {
        self.record.batch = batch.map(AnyDocRef);
        self
    }

    pub fn qty(mut self, qty: Qty) -> StockMove {
        self.record.qty = qty;
        self
    }

    pub fn amount(mut self, amount: Amount) -> StockMove {
        self.record.amount = amount;
        self
    }

    /// The register movement.
    pub fn movement(self) -> RegMovement {
        self.record.movement(self.sign)
    }
}

impl From<StockMove> for RegMovement {
    fn from(m: StockMove) -> RegMovement {
        m.movement()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::Id;

    #[test]
    fn a_stock_move_is_the_movement_of_the_stock_register() {
        let (wh, item, doc) = (Id::new(), Id::new(), Id::new());
        let m = StockMove::receipt(wh, item)
            .batch(doc)
            .qty(Qty::from_int(3))
            .amount(Amount::from_int(150))
            .movement()
            .line(2);
        let f = StockRecord::F;
        let expected = RegMovement::receipt(StockRecord::CODE)
            .dim(f.warehouse.name(), wh)
            .dim(f.item.name(), item)
            .dim(f.batch.name(), doc)
            .qty(f.qty.name(), Qty::from_int(3))
            .amount(f.amount.name(), Amount::from_int(150))
            .line(2);
        assert_eq!(m, expected);
        let side = StockMove::typed(-1, None, Some(Ref::new(item))).movement();
        assert_eq!(side.sign, -1);
        assert_eq!(
            side.dims,
            vec![(StockRecord::F.item.name().to_string(), item.to_string())]
        );
        assert_eq!(StockMove::issue(wh, item).movement().sign, -1);
    }
}
