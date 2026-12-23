//! The module's seeder: the expense item «Комісійна винагорода» (рах. 93), the income item
//! «Відшкодування раніше списаних активів» (716) for claims on a shortage and the expense item of
//! the minimum VAT base (949, the core's `engine::vat::min_base::EXPENSE_ITEM`), each «create if
//! missing» (`engine::seeding`). The builder of the print samples is in [`samples`].

pub mod samples;

use engine::acc;
use engine::app::Seed;
use engine::core_catalogs::IncomeItem;
use engine::core_catalogs::{ExpenseItemData, ExpenseKind, IncomeItemData};
use engine::kinds::ExpenseItem;
use engine::prelude::*;
use engine::seeding::ensure_catalog_item;
use engine::typed::{FieldSet, Kind};

use crate::model::COMMISSION_FEE;

/// Builds a card's data: the structure written over an empty row.
fn data<D: FieldSet>(d: D) -> Value {
    let mut row = Row::new();
    d.write(&mut row);
    Value::Object(row)
}

/// Seeds the items the documents of the module default to.
fn seed(ctx: &mut WriteCtx<'_>) -> Result<()> {
    // Інструкція № 291, рах. 93: «комісійні продавцям, торговим агентам»
    ensure_catalog_item(
        ctx,
        ExpenseItem::CODE,
        COMMISSION_FEE.code(),
        "Комісійна винагорода",
        data(ExpenseItemData {
            account: Some(acc::SELLING_EXPENSES.account()),
            kind: Some(ExpenseKind::Selling),
            cost_element: None,
        }),
    )?;
    // Інструкція № 291, субрах. 716 is for recovering a loss from a culpable person.
    ensure_catalog_item(
        ctx,
        IncomeItem::CODE,
        IncomeItem::LOSS_RECOVERY.code(),
        "Відшкодування раніше списаних активів",
        data(IncomeItemData {
            account: Some(acc::WRITTEN_OFF_ASSETS_RECOVERED.account()),
        }),
    )?;
    // Creates the expense item for the liabilities on the minimum base of a transfer (п. 188.1 ПКУ,
    // 949).
    ensure_catalog_item(
        ctx,
        ExpenseItem::CODE,
        engine::vat::min_base::EXPENSE_ITEM,
        engine::vat::min_base::EXPENSE_ITEM_NAME,
        data(ExpenseItemData {
            account: Some(acc::OTHER_OPERATING_EXPENSE_ITEMS.account()),
            kind: Some(ExpenseKind::Other),
            cost_element: None,
        }),
    )?;
    Ok(())
}

/// Registers the seeder and the builder of the print samples.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<print::samples::Samples>(print::samples::sample(
        crate::documents::codes::TYPES,
        samples::build,
    ));
    m.predefined(
        ExpenseItem::CODE,
        [COMMISSION_FEE.code(), engine::vat::min_base::EXPENSE_ITEM],
    );
    m.predefined(IncomeItem::CODE, [IncomeItem::LOSS_RECOVERY.code()]);
    m.seed(Seed::run("consignment.items", seed));
}
