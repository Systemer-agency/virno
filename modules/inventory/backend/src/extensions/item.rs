//! The regrading offset group on the card of a core item (`item`, the extension `Of<Item>`).
//!
//! Положення про інвентаризацію (наказ Мінфіну від 02.09.2014 № 879), розд. IV п. 5: the surpluses
//! and shortages of a regrading are offset «за умови, що … надлишок і нестача виникли в одного й
//! того самого матеріально відповідального особи, щодо запасів однакового найменування». Items that
//! the enterprise puts in one group may be offset in «Залік пересортиці»; an item without a group
//! is not offset.

use engine::extension::{Extension, Of};
use engine::kinds::Item;
use engine::prelude::*;
use engine::typed::{CatalogFields, NoTables};

/// The field that «Склад» adds to an item card.
#[derive(CatalogFields, Debug, Clone, PartialEq)]
#[fields(classified)]
pub struct RegradingOfItem {
    // posting_input: the offset of a regrading and the natural loss of a write-off group the
    // items by it (`regrading_offset`, `natural_loss`)
    #[field(
        posting_input,
        label = "Група заліку пересортиці",
        hint = "Склад: товари однакового найменування, лишки й нестачі яких можна зарахувати під час інвентаризації (Положення № 879, розд. IV п. 5) — однакова назва групи; порожньо — не зараховується"
    )]
    pub regrading_group: Option<String>,
}

impl Extension for RegradingOfItem {
    type On = Of<Item>;
    type Fields = Self;
    type Tables = NoTables;
}

/// The item's offset group (`None` if blank); a malformed value is the error of its field.
pub fn group_of(item: &CatalogItem) -> Result<Option<String>> {
    Ok(item
        .data_draft::<RegradingOfItem>()
        .strict()?
        .regrading_group
        .map(|g| g.trim().to_string())
        .filter(|g| !g.is_empty()))
}
