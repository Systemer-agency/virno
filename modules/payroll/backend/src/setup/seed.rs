//! The module's `payroll.catalogs` seeder: the standard accrual kinds and positions, the
//! counterparty «Пенсійний фонд України», and the expense items for civil-law fees and for the Дія
//! Сіті surcharge of the PDFO. The built-in versions of the payroll norms are in the data file
//! `norms/payroll.yaml`.

use engine::acc;
use engine::accounting::catalogs::{
    CounterpartyData, CounterpartyKind, ExpenseItemData, ExpenseKind,
};
use engine::kinds::{Counterparty, ExpenseItem};
use engine::prelude::*;
use engine::typed::{Kind, TypedRow};

/// The `payroll.catalogs` seeder. It seeds in this order: the kinds and positions, «Пенсійний фонд
/// України», the item of the civil-law fees and the item of the Дія Сіті surcharge.
pub fn seed(ctx: &mut WriteCtx<'_>) -> Result<()> {
    crate::payroll::model::catalogs::accrual_kind::standard::seed(ctx)?;
    seed_pfu(ctx)?;
    seed_gph_item(ctx)?;
    crate::payroll::queries::diia::seed_items(ctx)
}

/// The expense item of the civil-law fees (`expense_item`): administrative expenses on 92.
fn seed_gph_item(ctx: &mut WriteCtx<'_>) -> Result<()> {
    let f = ExpenseItemData::F;
    let mut data = Row::new();
    data.write(f.account, acc::ADMINISTRATIVE_EXPENSES.account());
    data.write(f.kind, ExpenseKind::Admin);
    engine::seeding::ensure_catalog_item(
        ctx,
        ExpenseItem::CODE,
        crate::payroll::documents::gph_act::GPH_EXPENSE_ITEM,
        "Винагорода за договорами ЦПХ",
        Value::Object(data),
    )?;
    Ok(())
}

/// The counterparty «Пенсійний фонд України» (a legal entity) of the sick pay financed by the
/// Fund.
fn seed_pfu(ctx: &mut WriteCtx<'_>) -> Result<()> {
    let f = CounterpartyData::F;
    let mut data = Row::new();
    data.write(f.kind, CounterpartyKind::Legal);
    data.write(f.full_name, "Пенсійний фонд України".to_string());
    engine::seeding::ensure_catalog_item(
        ctx,
        Counterparty::CODE,
        crate::payroll::documents::payroll_accrual::PFU_CODE,
        "Пенсійний фонд України",
        Value::Object(data),
    )?;
    Ok(())
}
