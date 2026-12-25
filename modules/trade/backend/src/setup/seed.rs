//! Seeders of the trade module.

use engine::acc;
use engine::accounting::catalogs::{ExpenseItemData, ExpenseKind, IncomeItem, IncomeItemData};
use engine::kinds::ExpenseItem;
use engine::prelude::*;
use engine::typed::{Account, Body, Kind};

/// Expense item of the loss on a return to a supplier below cost (account 949).
pub const RETURN_LOSS_ITEM: &str = "supplier_return_loss";
/// Income item of the gain on a return to a supplier above cost (account 719).
pub const RETURN_GAIN_ITEM: &str = "supplier_return_gain";

/// Income item for a supplier's discount on goods already sold (account 719, «Коригування
/// надходження»).
pub const SUPPLIER_DISCOUNT_ITEM: &str = "supplier_discount_gain";
/// Expense item for a supplier's price increase on goods already sold (account 949).
pub const SUPPLIER_MARKUP_ITEM: &str = "supplier_markup_loss";

/// The seeder `trade.return_items`: the expense and income items for the module's entries, namely
/// for returns to a supplier, for sales of materials and the minimum VAT base, and for price
/// adjustments of a receipt (in this order).
pub fn seed(ctx: &mut WriteCtx<'_>) -> Result<()> {
    seed_items(ctx)?;
    seed_sale_items(ctx)?;
    seed_adjustment_items(ctx)
}

/// Seeds the expense and income items of the price adjustments of a receipt.
fn seed_adjustment_items(ctx: &mut WriteCtx<'_>) -> Result<()> {
    engine::seeding::ensure_catalog_item(
        ctx,
        ExpenseItem::CODE,
        SUPPLIER_MARKUP_ITEM,
        "Збільшення ціни постачальником на вибулі товари",
        expense_data(acc::OTHER_OPERATING_EXPENSE_ITEMS.account()),
    )?;
    engine::seeding::ensure_catalog_item(
        ctx,
        IncomeItem::CODE,
        SUPPLIER_DISCOUNT_ITEM,
        "Знижки постачальників на вибулі товари",
        income_data(acc::OTHER_OPERATING_INCOME_ITEMS.account()),
    )?;
    Ok(())
}

/// Expense item of the tax liabilities of a service provided free of charge to promote sales
/// (account 93, НП(С)БО 16 п. 19).
pub const FREE_SERVICE_PROMOTION_ITEM: &str = "free_service_promotion";

/// Seeds the expense and income items used by supplier returns and free services.
fn seed_items(ctx: &mut WriteCtx<'_>) -> Result<()> {
    let f = ExpenseItemData::F;
    engine::seeding::ensure_catalog_item(
        ctx,
        ExpenseItem::CODE,
        FREE_SERVICE_PROMOTION_ITEM,
        "Безоплатні послуги для стимулювання збуту",
        Body::new()
            .set(f.account, acc::SELLING_EXPENSES.account())
            .set(f.kind, ExpenseKind::Selling)
            .into(),
    )?;
    engine::seeding::ensure_catalog_item(
        ctx,
        ExpenseItem::CODE,
        RETURN_LOSS_ITEM,
        "Різниця при поверненні товарів постачальнику",
        expense_data(acc::OTHER_OPERATING_EXPENSE_ITEMS.account()),
    )?;
    engine::seeding::ensure_catalog_item(
        ctx,
        IncomeItem::CODE,
        RETURN_GAIN_ITEM,
        "Дохід від повернення товарів постачальнику",
        income_data(acc::OTHER_OPERATING_INCOME_ITEMS.account()),
    )?;
    Ok(())
}

/// Income item of the difference of a price in the equivalent of a foreign currency (719).
pub const EQUIVALENT_GAIN_ITEM: &str = "price_equivalent_gain";
/// Expense item of the difference of a price in the equivalent of a foreign currency (949).
pub const EQUIVALENT_LOSS_ITEM: &str = "price_equivalent_loss";

/// The seeder `trade.price_equivalent_items`: the items of the difference between the shipment and
/// the payment of a price in the equivalent of a foreign currency. A seeder of its own: it runs on
/// the bases of the earlier releases too (`trade.return_items` has run there already).
pub fn seed_equivalent_items(ctx: &mut WriteCtx<'_>) -> Result<()> {
    const NAME: &str = "Різниця курсу еквівалента ціни";
    engine::seeding::ensure_catalog_item(
        ctx,
        ExpenseItem::CODE,
        EQUIVALENT_LOSS_ITEM,
        NAME,
        expense_data(acc::OTHER_OPERATING_EXPENSE_ITEMS.account()),
    )?;
    engine::seeding::ensure_catalog_item(
        ctx,
        IncomeItem::CODE,
        EQUIVALENT_GAIN_ITEM,
        NAME,
        income_data(acc::OTHER_OPERATING_INCOME_ITEMS.account()),
    )?;
    Ok(())
}

/// The card of an expense item of the module: its account and the kind «Інші» (in this order).
fn expense_data(account: Account) -> Value {
    let f = ExpenseItemData::F;
    Body::new()
        .set(f.account, account)
        .set(f.kind, ExpenseKind::Other)
        .into()
}

/// The card of an income item: its account.
fn income_data(account: Account) -> Value {
    Body::new().set(IncomeItemData::F.account, account).into()
}

/// Income item of sales of other current assets — materials and low-value items (account 712,
/// Інструкція 291: «Дохід від реалізації інших оборотних активів»).
pub const CURRENT_ASSETS_SALE_ITEM: &str = "current_assets_sale";
/// Expense item of the cost of other current assets sold (account 943, Інструкція 291:
/// «Собівартість реалізованих виробничих запасів»).
pub const CURRENT_ASSETS_COST_ITEM: &str = "current_assets_cost";
/// Expense item for the tax liabilities on the difference between the purchase price and a lower
/// sale price (п. 188.1 ПКУ; account 949). It comes from the core service `engine::vat::min_base`.
pub const MIN_BASE_VAT_ITEM: &str = engine::vat::min_base::EXPENSE_ITEM;

/// The predefined items the module seeds ([`seed`]): `(catalog, code)`.
pub fn predefined() -> [(&'static str, &'static str); 10] {
    [
        (ExpenseItem::CODE, SUPPLIER_MARKUP_ITEM),
        (IncomeItem::CODE, SUPPLIER_DISCOUNT_ITEM),
        (ExpenseItem::CODE, FREE_SERVICE_PROMOTION_ITEM),
        (ExpenseItem::CODE, RETURN_LOSS_ITEM),
        (IncomeItem::CODE, RETURN_GAIN_ITEM),
        (ExpenseItem::CODE, CURRENT_ASSETS_COST_ITEM),
        (ExpenseItem::CODE, MIN_BASE_VAT_ITEM),
        (IncomeItem::CODE, CURRENT_ASSETS_SALE_ITEM),
        (ExpenseItem::CODE, EQUIVALENT_LOSS_ITEM),
        (IncomeItem::CODE, EQUIVALENT_GAIN_ITEM),
    ]
}

/// Seeds the items for sales of materials and for the minimum VAT base.
fn seed_sale_items(ctx: &mut WriteCtx<'_>) -> Result<()> {
    let expense: [(&str, &str, Account); 2] = [
        (
            CURRENT_ASSETS_COST_ITEM,
            "Собівартість реалізованих виробничих запасів",
            acc::COST_OF_MATERIALS_SOLD.account(),
        ),
        (
            MIN_BASE_VAT_ITEM,
            engine::vat::min_base::EXPENSE_ITEM_NAME,
            acc::OTHER_OPERATING_EXPENSE_ITEMS.account(),
        ),
    ];
    for (code, name, account) in expense {
        engine::seeding::ensure_catalog_item(
            ctx,
            ExpenseItem::CODE,
            code,
            name,
            expense_data(account),
        )?;
    }
    engine::seeding::ensure_catalog_item(
        ctx,
        IncomeItem::CODE,
        CURRENT_ASSETS_SALE_ITEM,
        "Дохід від реалізації інших оборотних активів",
        income_data(acc::OTHER_CURRENT_ASSET_SALES_INCOME.account()),
    )?;
    Ok(())
}
