//! Periodic information register `production.planned_cost` «Виробництво: планова собівартість»
//! (`InfoRegisterDef` for the report builder). The dimension is the item; the value is the article
//! list of the planned calculation (`model::plan` reads it; the module's own report shows it, so
//! only the item and the date are described).

use engine::info_meta::InfoRegisterDef;
use engine::kinds::Item;
use engine::typed::Kind;

/// The periodic register of planned costs (dimension: item id).
pub const PLANNED_COST: &str = "production.planned_cost";

/// The dimension of the register: the item that the calculation is for.
pub const PLANNED_ITEM: &str = "item";

pub fn def() -> InfoRegisterDef {
    InfoRegisterDef::new(
        PLANNED_COST,
        "Виробництво: планова собівартість",
        engine::Overlap::Exclusive,
        engine::typed::DataClass::ClosingInput,
    )
    .org_scoped()
    .dim(PLANNED_ITEM, "Продукція", Some(Item::CODE))
}
