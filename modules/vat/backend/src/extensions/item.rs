//! The ordinary price of an item (п. 188.1 ПКУ: the base of the supply of own products is not lower
//! than the ordinary price, пп. 14.1.71 ПКУ) on the core card (`item`, the extension `Of<Item>`).
//! It holds: the fields that the core's minimum base reads, declared by the core
//! (`engine::vat::min_base::OrdinaryPrice`, read typed) and placed here as a block; the basis of
//! the price; and the excise good flag (пп. «і» п. 201.1 ПКУ: its УКТ ЗЕД code is given in full in
//! the tax invoice).

use engine::extension::{Extension, Of};
use engine::kinds::Item;
use engine::prelude::*;
use engine::typed::{CatalogFields, NoTables};
use engine::vat::min_base::OrdinaryPrice;

/// The fields the module adds to the card of an item.
#[derive(CatalogFields, Debug, Clone, PartialEq)]
#[fields(classified)]
pub struct VatOnItem {
    // п. 188.1 ПКУ (пп. 14.1.71 ПКУ): the ordinary price and its date. The minimum base of the core
    // reads these fields, so the core declares them (`engine::vat::min_base::OrdinaryPrice`) and
    // reads them typed; here they stand on the card, in their place.
    #[field(flatten)]
    pub ordinary: OrdinaryPrice,
    // protected: the basis of the price is a detail for the inspector; no posting reads it.
    #[field(
        protected,
        label = "Звичайна ціна: підстава",
        hint = "Прайс-лист, наказ, дані про ціни (пп. 14.1.71 ПКУ)",
        facet = "Ціни"
    )]
    pub ordinary_price_basis: Option<String>,
    // пп. «і» п. 201.1 ПКУ: the code of an excise good is given in the tax invoice in full;
    // posting_input: the lines of a tax invoice read it (`mod-vat` rows)
    #[field(
        posting_input,
        label = "Підакцизний товар",
        default_value(json!(false)),
        hint = "Для підакцизного товару (ст. 215 ПКУ) код УКТ ЗЕД у податковій накладній зазначається повністю, 10 знаків (пп. «і» п. 201.1 ПКУ)"
    )]
    pub excise_goods: bool,
}

impl Extension for VatOnItem {
    type On = Of<Item>;
    type Fields = Self;
    type Tables = NoTables;
}
