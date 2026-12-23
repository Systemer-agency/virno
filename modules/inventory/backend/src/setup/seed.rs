//! The module's seeders: the expense and income items of write-offs and of the write-down to net
//! realisable value. The cards are core structures (`ExpenseItemData`, `IncomeItemData`), and the
//! items are the predefined constants of [`crate::model::items`] and of the core.

use engine::acc;
use engine::core_catalogs::{ExpenseItemData, ExpenseKind, IncomeItem, IncomeItemData, Predefined};
use engine::kinds::ExpenseItem;
use engine::prelude::*;
use engine::seeding::ensure_catalog_item;
use engine::typed::{Account, FieldSet, Kind};

use crate::model::items;

/// Expense items the write-off reasons use besides the ones seeded by the engine:
/// `(item, name, account, kind)`.
const EXPENSE_ITEMS: &[(Predefined<ExpenseItem>, &str, acc::AnyAccount, ExpenseKind)] = &[
    (
        items::PRODUCTION_MATERIALS,
        "Матеріали, передані у виробництво",
        acc::PRODUCTION.any(),
        ExpenseKind::Direct,
    ),
    (
        items::OVERHEAD_MATERIALS,
        "Матеріали на загальновиробничі потреби",
        acc::OVERHEADS.any(),
        ExpenseKind::Overhead,
    ),
    // The reason «Природний убуток у межах норм» (947, no VAT liabilities). `mod-retail` seeds the
    // same item; its code is the core's.
    (
        ExpenseItem::NATURAL_LOSS,
        "Природний убуток у межах норм",
        acc::SHORTAGES_AND_SPOILAGE.any(),
        ExpenseKind::Other,
    ),
    // The goods destroyed by the hostilities (947), the free transfers (949).
    (
        items::MARTIAL_LOSS,
        "Втрати внаслідок воєнних дій",
        acc::SHORTAGES_AND_SPOILAGE.any(),
        ExpenseKind::Other,
    ),
    (
        items::DEFENSE_TRANSFER,
        "Безоплатна передача для потреб оборони",
        acc::OTHER_OPERATING_EXPENSE_ITEMS.any(),
        ExpenseKind::Other,
    ),
    (
        items::FREE_TRANSFER,
        "Безоплатна передача запасів",
        acc::OTHER_OPERATING_EXPENSE_ITEMS.any(),
        ExpenseKind::Other,
    ),
    // Bonus goods to a buyer are selling expenses (93; НП(С)БО 16 п. 19).
    (
        items::SALES_PROMOTION,
        "Безоплатна передача товарів для стимулювання збуту",
        acc::SELLING_EXPENSES.any(),
        ExpenseKind::Selling,
    ),
];

/// Income items the write-offs use besides the ones seeded by the engine:
/// `(item, name, account)`.
const INCOME_ITEMS: &[(Predefined<IncomeItem>, &str, acc::AnyAccount)] = &[
    (
        IncomeItem::LOSS_RECOVERY,
        "Відшкодування раніше списаних активів",
        acc::WRITTEN_OFF_ASSETS_RECOVERED.any(),
    ),
    // Stock received free of charge (НП(С)БО 9 п. 12).
    (
        items::FREE_RECEIPT,
        "Безоплатно отримані запаси",
        acc::DONATED_CURRENT_ASSETS_INCOME.any(),
    ),
];

/// The data of an expense item card: the account and the kind.
fn expense_data(account: Account, kind: ExpenseKind) -> Value {
    let mut row = Row::new();
    ExpenseItemData {
        account: Some(account),
        kind: Some(kind),
        cost_element: None,
    }
    .write(&mut row);
    Value::Object(row)
}

/// The data of an income item card: the account.
fn income_data(account: Account) -> Value {
    let mut row = Row::new();
    IncomeItemData {
        account: Some(account),
    }
    .write(&mut row);
    Value::Object(row)
}

/// The predefined items the module seeds ([`seed`]): `(catalog, code)`.
pub fn predefined() -> impl Iterator<Item = (&'static str, &'static str)> {
    let expense = EXPENSE_ITEMS
        .iter()
        .map(|(item, ..)| item.code())
        .chain([items::INVENTORY_WRITEDOWN.code()])
        .map(|code| (ExpenseItem::CODE, code));
    let income = INCOME_ITEMS
        .iter()
        .map(|(item, ..)| item.code())
        .chain([items::NRV_RESTORATION.code()])
        .map(|code| (IncomeItem::CODE, code));
    expense.chain(income)
}

/// Seeder `inventory.expense_items`: the expense items the write-off reasons use, the items of the
/// write-down to net realisable value and the income items of the write-offs (in this order).
pub fn seed(ctx: &mut WriteCtx<'_>) -> Result<()> {
    expense_items(ctx)?;
    nrv_items(ctx)?;
    income_items(ctx)
}

/// The expense items the write-off reasons use.
fn expense_items(ctx: &mut WriteCtx<'_>) -> Result<()> {
    for (item, name, account, kind) in EXPENSE_ITEMS {
        let data = expense_data(account.account(), *kind);
        ensure_catalog_item(ctx, ExpenseItem::CODE, item.code(), name, data)?;
    }
    Ok(())
}

/// Seeds the items for the write-down to net realisable value; the restoration goes to 719 (НП(С)БО
/// 9 п. 28: «інший операційний дохід»; МР № 2 п. 5.8 абз. 2: «за кредитом субрахунку 719»).
fn nrv_items(ctx: &mut WriteCtx<'_>) -> Result<()> {
    ensure_catalog_item(
        ctx,
        ExpenseItem::CODE,
        items::INVENTORY_WRITEDOWN.code(),
        "Уцінка запасів до чистої вартості реалізації",
        expense_data(acc::INVENTORY_IMPAIRMENT.account(), ExpenseKind::Other),
    )?;
    ensure_catalog_item(
        ctx,
        IncomeItem::CODE,
        items::NRV_RESTORATION.code(),
        "Відновлення вартості запасів у межах попередньої уцінки",
        income_data(acc::OTHER_OPERATING_INCOME_ITEMS.account()),
    )?;
    Ok(())
}

/// The income item of the recovered losses.
fn income_items(ctx: &mut WriteCtx<'_>) -> Result<()> {
    for (item, name, account) in INCOME_ITEMS {
        ensure_catalog_item(
            ctx,
            IncomeItem::CODE,
            item.code(),
            name,
            income_data(account.account()),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use engine::testing::TestApp;

    use super::*;

    #[test]
    fn module_seeds_its_expense_and_income_items() {
        let t = TestApp::builder().module(crate::InventoryModule).build();
        let prod = t.by_code(ExpenseItem::CODE, items::PRODUCTION_MATERIALS.code());
        let item = t.read(|ctx| ctx.catalog_item(&prod));
        assert_eq!(item.data["account"], "23");
        assert_eq!(item.data["kind"], "DIRECT");
        t.by_code(ExpenseItem::CODE, items::OVERHEAD_MATERIALS.code());
        let recovery = t.by_code(IncomeItem::CODE, IncomeItem::LOSS_RECOVERY.code());
        let item = t.read(|ctx| ctx.catalog_item(&recovery));
        assert_eq!(item.name, "Відшкодування раніше списаних активів");
        assert_eq!(item.data["account"], "716");
        // The restoration of a write-down goes to 719, not 716.
        let restoration = t.by_code(IncomeItem::CODE, items::NRV_RESTORATION.code());
        let item = t.read(|ctx| ctx.catalog_item(&restoration));
        assert_eq!(item.data["account"], "719");
    }
}
