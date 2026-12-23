//! The contract flag «Безперервне або ритмічне постачання» (п. 201.4 ПКУ, п. 19 Порядку № 1307) on
//! the core card (`contract`, the extension `Of<Contract>`), used for the consolidated tax invoice
//! of a month ([`crate::invoices::documents::generator`]).

use engine::extension::{Extension, Of};
use engine::kinds::Contract;
use engine::typed::{CatalogFields, NoTables};

/// The field of the flag on the contract card.
pub const CONTINUOUS_SUPPLY: &str = VatOnContract::F.vat_continuous_supply.name();

/// The field the module adds to the card of a contract.
#[derive(CatalogFields, Debug, Clone, PartialEq)]
#[fields(classified)]
pub struct VatOnContract {
    // п. 201.4 ПКУ, п. 19 Порядку № 1307: the consolidated tax invoice of a month
    #[field(
        closing_input,
        label = "Безперервне або ритмічне постачання: зведена ПН за місяць",
        hint = "п. 201.4 ПКУ, п. 19 Порядку № 1307: одна ПН на всі постачання місяця (два і більше разів на місяць) датою останнього дня місяця",
        facet = "Податки"
    )]
    pub vat_continuous_supply: bool,
}

impl Extension for VatOnContract {
    type On = Of<Contract>;
    type Fields = Self;
    type Tables = NoTables;
}
