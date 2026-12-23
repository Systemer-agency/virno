//! The mass of one unit of an item, on the core card (`item`, the extension `Of<Item>`), for the
//! gross weight of the goods of a consignment note (`trade.transport_note`, Закон № 2344-III ст. 48
//! ч. 3: «загальна вага, у тому числі з вантажем, та маса брутто»).

use engine::extension::{Extension, Of};
use engine::kinds::Item;
use engine::prelude::*;
use engine::typed::{CatalogFields, NoTables};

/// The fields the module adds to the card of an item.
#[derive(CatalogFields, Debug, Clone, PartialEq)]
#[fields(classified)]
pub struct TransportOnItem {
    // protected: «Заповнити» of a consignment note writes the mass into its line; the note posts
    // no entry and no movement
    #[field(
        protected,
        label = "Маса одиниці, кг",
        hint = "Для товарно-транспортної накладної: маса брутто рядка — кількість × маса одиниці"
    )]
    pub weight_kg: Option<Qty>,
}

impl Extension for TransportOnItem {
    type On = Of<Item>;
    type Fields = Self;
    type Tables = NoTables;
}
