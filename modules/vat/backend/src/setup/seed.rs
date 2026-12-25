//! Seeders of the module: the norms of the legislation with their built-in versions (the data
//! file `norms/vat.yaml`) and the expense item of the compensating liabilities
//! (`vat.compensating`).

use engine::ModuleBuilder;
use engine::acc;
use engine::accounting::catalogs::{ExpenseItemData, ExpenseKind};
use engine::app::Seed;
use engine::kinds::ExpenseItem;
use engine::prelude::*;
use engine::typed::{Body, Kind};

use crate::invoices::queries::compensating::EXPENSE_ITEM;

/// Registers the seeders in the order of their run.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    // The whole-number parameters are checked when written (`norms.versions.set`).
    m.norms(crate::model::norms::NORM_DEFS);
    m.norms(crate::vat_return::documents::vat_correction::CORRECTION_NORM_DEFS);
    // Their built-in versions, compiled in.
    m.norm_data(engine::norm_data!("norms/vat.yaml"));
    // пп. «а» п. 198.5, ст. 199 ПКУ: the expense item of the compensating liabilities
    m.predefined(ExpenseItem::CODE, [EXPENSE_ITEM]);
    m.seed(Seed::run("vat.compensating", seed_compensating));
    crate::model::changed_rules::register(m);
}

/// Seeder `vat.compensating`: the expense item of the compensating liabilities (Dt 949, пп. «а»
/// п. 198.5, ст. 199 ПКУ).
pub fn seed_compensating(ctx: &mut WriteCtx<'_>) -> Result<()> {
    if ctx.app().catalog_meta(ExpenseItem::CODE).is_none() {
        return Ok(());
    }
    let f = ExpenseItemData::F;
    engine::seeding::ensure_catalog_item(
        ctx,
        ExpenseItem::CODE,
        EXPENSE_ITEM,
        "Податкові зобов'язання з ПДВ за п. 198.5, 199.1 ПКУ",
        Body::new()
            .set(f.account, acc::OTHER_OPERATING_EXPENSE_ITEMS.account())
            .set(f.kind, ExpenseKind::Other)
            .into(),
    )?;
    Ok(())
}
